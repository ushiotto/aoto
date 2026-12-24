//! 音声エンジン。[`Engine::render`] は音声スレッドから呼ばれるので、
//! メモリの確保と解放・ロック・I/O をしてはいけない (tests/realtime.rs が検査する)。
//!
//! 鳴らすものは、制御側が前もって作った計画 ([`plan::RenderPlan`]) で受け取る。
//! 計画を音声スレッドに渡し、古いものを制御側に返す口は [`exchange`]。
//!
//! 内部は 32-bit float で、0 dBFS を超えても止めない。リミッターは入れていない。
//!
//! 時計は整数のフレーム。ノートの発音と消音のフレームは [`timeline`] が決める。

pub mod dsp;
pub mod exchange;
pub mod plan;
#[cfg(feature = "reference")]
pub mod reference;
pub mod synth;
pub mod timeline;

use aoto_core::{
    Bpm, Distortion, Filter, FrameRange, Generation, Instrument, Note, Project, Runtime,
    SampleFrame, SampleRate, Track, TrackId, MAX_NOTES_PER_CLIP, MAX_TRACKS,
};
use plan::{ClipPlan, EventList, RenderPlan, TrackPlan};
use serde::Serialize;
use timeline::{Event, EventKind, SoundingNote, Timeline};

/// 1 度に処理するフレーム数の上限。これより長いブロックは、この長さに切って処理する
/// (どこで切っても出力は同じ)。
const CHUNK_FRAMES: usize = timeline::TABLE_FRAMES;

const ATTACK_SECONDS: f64 = 0.002;
const RELEASE_SECONDS: f64 = 0.005;
/// ノート 1 つ (velocity 127) のピーク振幅。和音を重ねる前提で小さめ。
const VOICE_AMP: f64 = 0.2;
const KICK_AMP: f64 = 0.8;
const HAT_AMP: f64 = 0.3;

/// キックの音程が落ちる速さと、音量が減る速さ (秒)。
const KICK_SWEEP_SECONDS: f64 = 0.025;
const KICK_DECAY_SECONDS: f64 = 0.18;
/// 叩いた瞬間は基音の何倍の高さから落ちてくるか (基音に足す分)。
const KICK_SWEEP_RATIO: f64 = 4.0;
/// ハットの金属音を作る矩形波の周波数 (Hz、ノート 60 のとき)。互いに倍音関係にない。
const HAT_PARTIALS: [f64; 6] = [2490.0, 3170.0, 4150.0, 5230.0, 6540.0, 8150.0];

/// トラックごとに持ち越す状態 (フィルターとサンプルホールド)。
#[derive(Clone, Copy)]
struct TrackState {
    ic1: f64,
    ic2: f64,
    hold_phase: f64,
    held: f64,
}

impl TrackState {
    // hold_phase が 1 から始まるので、最初のサンプルは必ず取り込まれる。
    const CLEAN: Self = Self {
        ic1: 0.0,
        ic2: 0.0,
        hold_phase: 1.0,
        held: 0.0,
    };
}

/// トラック 1 つぶんの状態の置き場。`owner` が、いまこの状態を使っているトラック。
#[derive(Clone, Copy)]
struct Slot {
    owner: Option<TrackId>,
    state: TrackState,
}

impl Slot {
    const FREE: Self = Self {
        owner: None,
        state: TrackState::CLEAN,
    };
}

/// 鳴っているノート 1 つ。`frame` の時点で、発音から `age` フレームたっている。
#[derive(Clone, Copy)]
struct Sounding {
    frame: SampleFrame,
    age: u64,
    /// 消音するフレーム。
    until: SampleFrame,
}

impl Sounding {
    const SILENT: Self = Self {
        frame: SampleFrame::ZERO,
        age: 0,
        until: SampleFrame::ZERO,
    };
}

/// いま処理しているトラックの、鳴っているノートの集合。ノートの並び順 (クリップ内の添字) で引く。
/// ブロックをまたいで持ち越さない: 処理する範囲の先頭で [`ClipPlan::fill_sounding`] から作り直し、
/// 範囲の中のイベントで更新する。だから、クリップを編集しても、鳴りっぱなしのノートは残らない。
struct Voices {
    /// 添字のノートが鳴っているなら、そのビットが 1。
    mask: Vec<u64>,
    notes: Vec<Sounding>,
}

impl Voices {
    fn new() -> Self {
        Self {
            mask: vec![0; MAX_NOTES_PER_CLIP.div_ceil(64)],
            notes: vec![Sounding::SILENT; MAX_NOTES_PER_CLIP],
        }
    }

    fn clear(&mut self) {
        self.mask.fill(0);
    }

    fn start(&mut self, note: usize, sounding: Sounding) {
        if let (Some(word), Some(slot)) = (self.mask.get_mut(note / 64), self.notes.get_mut(note)) {
            *word |= 1 << (note % 64);
            *slot = sounding;
        }
    }

    fn stop(&mut self, note: usize) {
        if let Some(word) = self.mask.get_mut(note / 64) {
            *word &= !(1 << (note % 64));
        }
    }

    /// 鳴っているノートを、並び順に。
    fn sounding(&self) -> impl Iterator<Item = (usize, Sounding)> + '_ {
        self.mask
            .iter()
            .enumerate()
            .filter(|(_, word)| **word != 0)
            .flat_map(|(index, word)| {
                (0..64usize)
                    .filter(move |bit| word >> bit & 1 == 1)
                    .map(move |bit| index * 64 + bit)
            })
            .filter_map(|note| Some((note, *self.notes.get(note)?)))
    }
}

pub struct Engine {
    sample_rate: f64,
    /// 再生を始めてからの位置 (フレーム)。拍は `timeline` がここから求める。
    frame: SampleFrame,
    rate: SampleRate,
    /// 時計。`None` のあいだは、頭 (フレーム 0 が拍 0) から数える: 次の `render` が、そのときのテンポで作る。
    timeline: Option<Timeline>,
    /// `slots` が、どの文書のトラックの状態か。
    generation: Generation,
    /// トラックごとの状態。並び順ではなくトラックの ID に結びつくので、トラックを消したり並べ替えたりしても、
    /// 残ったトラックは自分の状態を使い続ける。render 中に確保しないよう、上限ぶんを最初に用意する。
    /// 上限を超えたトラック (コマンドでは作れない) は鳴らさない。
    slots: Vec<Slot>,
    /// 処理中のトラックの、エフェクトに入る前の音 (`CHUNK_FRAMES` ぶん)。
    dry: Vec<f64>,
    events: EventList,
    voices: Voices,
    #[cfg(feature = "reference")]
    scanned: timeline::EventBuffer,
}

impl Engine {
    /// `sample_rate` が対応する範囲 (`aoto_core::MIN_SAMPLE_RATE_HZ` 以上 `MAX_SAMPLE_RATE_HZ` 以下) の外なら、
    /// 近いほうの端として扱う。
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        let rate = SampleRate::clamped(sample_rate);
        Self {
            sample_rate: f64::from(rate.hz()),
            frame: SampleFrame::ZERO,
            rate,
            timeline: None,
            generation: Generation::FIRST,
            slots: vec![Slot::FREE; MAX_TRACKS],
            dry: vec![0.0; CHUNK_FRAMES],
            events: EventList::new(),
            voices: Voices::new(),
            #[cfg(feature = "reference")]
            scanned: timeline::EventBuffer::new(),
        }
    }

    /// 再生を頭に戻し、トラックごとの状態を捨てる。
    pub fn reset(&mut self) {
        self.locate(SampleFrame::ZERO);
        self.slots.fill(Slot::FREE);
    }

    /// 次の `render` が書くブロックの先頭の位置 (再生を始めてからのフレーム数)。
    #[must_use]
    pub const fn position(&self) -> SampleFrame {
        self.frame
    }

    /// 再生位置を `frame` に移す。拍は、次の `render` のテンポで頭から数えた位置になる (テンポを変えた履歴は捨てる)。
    /// トラックごとの状態 (フィルターなど) は捨てない。
    pub fn locate(&mut self, frame: SampleFrame) {
        self.frame = frame;
        self.timeline = None;
    }

    /// `out` (ステレオ interleaved) を次のブロックで上書きする。
    /// 同じ入力ならブロックの切り方によらず同じ出力になる。
    ///
    /// 何をどう鳴らすかは `plan` がすべて決める (読むだけ)。確保も解放もしない。
    /// `plan` は、前のブロックと別のものでよい。持ち越す状態 (トラックごとのフィルターなど、再生位置、時計の起点) は
    /// エンジンが持っていて、計画を取り替えても途切れない: 中身が同じ計画に取り替えても、出力は 1 ビットも変わらない。
    ///
    /// - 世代 ([`RenderPlan::generation`]) が前のブロックと違えば、別のプロジェクトに切り替わったので、
    ///   トラックごとの状態をすべて捨てる (別のプロジェクトの同じ数の `TrackId` は、別のトラック)。再生位置は続ける。
    /// - テンポが前のブロックと違えば、このブロックの先頭で時計を付け替える (位置は途切れない)。
    /// - 計画のサンプルレートがエンジンのものと違えば、このブロックは無音にする (位置は進める)。
    ///   違うレートのために作った係数と索引で鳴らすと、高さも長さも違う音になるため。
    ///
    /// 時計は整数のフレームで、ノートの発音と消音は [`timeline`] が決めたフレームちょうどで起きる。
    pub fn render(&mut self, plan: &RenderPlan, out: &mut [f32]) {
        out.fill(0.0);
        let frames = u64::try_from(out.len() / 2).unwrap_or(u64::MAX);
        if plan.sample_rate() != self.rate {
            self.frame = self.frame.saturating_add(frames);
            return;
        }
        self.settle(plan.generation(), |owner| {
            plan.tracks().iter().any(|track| track.id == owner)
        });
        let timeline = clock(&mut self.timeline, self.rate, self.frame, plan.bpm());

        for track in plan.tracks() {
            let Some(state) = state_of(&mut self.slots, track.id) else {
                continue;
            };
            let Some(clip) = track.clip.as_deref() else {
                // 止めたトラックは、次に鳴らすとき前の残響を引きずらない。
                *state = TrackState::CLEAN;
                continue;
            };
            let mut start = self.frame;
            for chunk in out.chunks_mut(CHUNK_FRAMES * 2) {
                let block = FrameRange::block(start, chunk.len() / 2);
                start = block.end();
                let Some(dry) = self.dry.get_mut(..chunk.len() / 2) else {
                    continue;
                };
                Voicing {
                    timeline,
                    source: Indexed {
                        clip,
                        list: &mut self.events,
                    },
                    voices: &mut self.voices,
                    instrument: track.instrument,
                    sample_rate: self.sample_rate,
                }
                .render(block, dry);
                track.shape(state, dry, chunk);
            }
        }

        self.frame = self.frame.saturating_add(frames);
    }

    /// ブロックの先頭で、トラックごとの状態を片づける: 世代が変わっていたらすべて捨て、
    /// いなくなったトラック (`remains` が偽) の置き場を空ける。
    fn settle(&mut self, generation: Generation, remains: impl Fn(TrackId) -> bool) {
        if generation != self.generation {
            self.generation = generation;
            self.slots.fill(Slot::FREE);
        }
        // 空けてから割り当てるので、上限ぶんのトラックには必ず置き場がある。
        for slot in &mut self.slots {
            if !slot.owner.is_some_and(&remains) {
                *slot = Slot::FREE;
            }
        }
    }

    /// `project` を `runtime` が鳴らしているもので鳴らす計画を作って、[`render`](Self::render) する。
    ///
    /// 計画を作るので確保する。テストやオフラインの書き出しのように、1 ブロックだけ書きたいときのためのもの。
    /// 音声スレッドでは、前もって作った計画を `render` に渡す。
    pub fn render_project(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        out: &mut [f32],
    ) {
        let plan = RenderPlan::new(generation, project, runtime, self.rate.hz());
        self.render(&plan, out);
    }
}

/// このブロックの時計。まだなければ頭から数えるものを作り、テンポが変わっていたら `frame` で付け替える。
fn clock(
    timeline: &mut Option<Timeline>,
    rate: SampleRate,
    frame: SampleFrame,
    bpm: Bpm,
) -> &Timeline {
    let timeline = timeline.get_or_insert_with(|| Timeline::new(rate, bpm));
    if bpm != timeline.bpm() {
        timeline.retempo(frame, bpm);
    }
    timeline
}

impl TrackPlan {
    /// エフェクトに入る前の音 `dry` を、このトラックの設定で加工して `chunk` (ステレオ) に足す。
    fn shape(&self, state: &mut TrackState, dry: &[f64], chunk: &mut [f32]) {
        for (frame, x) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(dry.iter()) {
            let mut x = *x;
            if let Some(drive) = self.drive {
                x = match drive.distortion {
                    Distortion::Fold => fold(x * drive.gain),
                    Distortion::Clip => (x * drive.gain).clamp(-1.0, 1.0),
                };
            }
            if self.hold_per_sample > 0.0 {
                if state.hold_phase >= 1.0 {
                    state.hold_phase -= state.hold_phase.floor();
                    state.held = x;
                }
                state.hold_phase += self.hold_per_sample;
                x = state.held;
            }
            if let Some(step) = self.crush_step {
                x = (x / step).round() * step;
            }
            if let Some(svf) = &self.svf {
                x = svf.tick(x, state);
            }
            let s = to_sample(x * self.gain);
            frame[0] += s;
            frame[1] += s;
        }
    }
}

/// ノート 1 つの、音を決める値。
#[derive(Clone, Copy)]
pub(crate) struct Tone {
    pub(crate) pitch: u8,
    pub(crate) velocity: u8,
}

impl Tone {
    const fn of(note: &Note) -> Self {
        Self {
            pitch: note.pitch,
            velocity: note.velocity,
        }
    }
}

/// [`Voicing`] が、鳴らすノートと、そのイベントを受け取る口。
trait Source {
    /// 添字 `note` のノート。
    fn tone(&self, note: usize) -> Option<Tone>;
    /// `range` の中の音になるイベントを用意し、埋めた範囲を返す。`with_sounding` なら、先頭で鳴っているノートも。
    fn fill(&mut self, timeline: &Timeline, range: FrameRange, with_sounding: bool) -> FrameRange;
    fn sounding(&self) -> &[SoundingNote];
    fn events(&self) -> &[Event];
}

/// 計画の索引から引く。
struct Indexed<'a> {
    clip: &'a ClipPlan,
    list: &'a mut EventList,
}

impl Source for Indexed<'_> {
    fn tone(&self, note: usize) -> Option<Tone> {
        self.clip.tone(note)
    }

    fn fill(&mut self, timeline: &Timeline, range: FrameRange, with_sounding: bool) -> FrameRange {
        let filled = if with_sounding {
            self.clip.fill_sounding(timeline, range, self.list)
        } else {
            self.clip.fill_audible(timeline, range, self.list)
        };
        // 引けない索引 (別のテンポのために作ったもの) は、鳴らさない。エンジンは、計画のテンポで時計を作るので、ここには来ない。
        filled.unwrap_or(range)
    }

    fn sounding(&self) -> &[SoundingNote] {
        self.list.sounding()
    }

    fn events(&self) -> &[Event] {
        self.list.events()
    }
}

/// トラック 1 つの、エフェクトに入る前の音を作る。
struct Voicing<'a, S> {
    timeline: &'a Timeline,
    source: S,
    voices: &'a mut Voices,
    instrument: Instrument,
    sample_rate: f64,
}

impl<S: Source> Voicing<'_, S> {
    /// `block` のぶんの音を `dry` (同じ長さ) に書く。
    ///
    /// 先頭で鳴っているノートを作り、音になるイベントのフレームで
    /// 区切りながら進む。区切りの間は、鳴っているノートの集合が変わらない。
    fn render(mut self, block: FrameRange, dry: &mut [f64]) {
        dry.fill(0.0);
        self.voices.clear();
        let mut position = block.start();
        while position < block.end() {
            let Ok(rest) = FrameRange::new(position, block.end()) else {
                return;
            };
            let at_start = position == block.start();
            let filled = self.source.fill(self.timeline, rest, at_start);
            if at_start {
                for note in self.source.sounding() {
                    self.voices.start(
                        note.note,
                        Sounding {
                            frame: block.start(),
                            age: note.age,
                            until: note.until,
                        },
                    );
                }
            }
            for event in self.source.events() {
                voice(
                    &self.source,
                    self.voices,
                    self.instrument,
                    self.sample_rate,
                    block,
                    position,
                    event.frame,
                    dry,
                );
                position = event.frame;
                match event.kind {
                    EventKind::On { until } => self.voices.start(
                        event.note,
                        Sounding {
                            frame: event.frame,
                            age: 0,
                            until,
                        },
                    ),
                    EventKind::Off => self.voices.stop(event.note),
                }
            }
            voice(
                &self.source,
                self.voices,
                self.instrument,
                self.sample_rate,
                block,
                position,
                filled.end(),
                dry,
            );
            position = filled.end();
        }
    }
}

/// `[from, to)` のフレームに、いま鳴っているノートを足す。
/// ノートの並び順に足すので、どのフレームも、区切り方によらず同じ順で合計される。
#[expect(
    clippy::too_many_arguments,
    reason = "Voicing の項目を、イベントを読んでいる最中に 1 つずつ借りる (まとめて借りると、鳴っているノートを書き換えられない)"
)]
fn voice(
    source: &impl Source,
    voices: &Voices,
    instrument: Instrument,
    sample_rate: f64,
    block: FrameRange,
    from: SampleFrame,
    to: SampleFrame,
    dry: &mut [f64],
) {
    let offset = |frame: SampleFrame| {
        usize::try_from(frame.frames_since(block.start()).unwrap_or(0)).unwrap_or(usize::MAX)
    };
    let Some(dry) = dry.get_mut(offset(from)..offset(to)) else {
        return;
    };
    // 同じフレームにイベントが重なると、区切りの間が空になる。鳴っているノートを数えるまでもない。
    if dry.is_empty() {
        return;
    }
    for (index, sounding) in voices.sounding() {
        let Some(tone) = source.tone(index) else {
            continue;
        };
        let age = sounding
            .age
            .saturating_add(from.frames_since(sounding.frame).unwrap_or(0));
        let left = sounding.until.frames_since(from).unwrap_or(0);
        let velocity = f64::from(tone.velocity) / 127.0;
        for (step, x) in (0u64..).zip(dry.iter_mut()) {
            let age = age + step;
            let left = left.saturating_sub(step);
            let t = age as f64 / sample_rate;
            let release = (left as f64 / sample_rate / RELEASE_SECONDS).min(1.0);
            *x += release
                * velocity
                * match instrument {
                    Instrument::Saw => saw(tone.pitch, t, sample_rate),
                    Instrument::Kick => kick(tone.pitch, t),
                    Instrument::Hat => {
                        let length = (age + left) as f64 / sample_rate;
                        hat(tone.pitch, index, t, age, length)
                    }
                };
        }
    }
}

/// `track` の状態。まだ置き場がなければ、空いているところをまっさらな状態で割り当てる。
fn state_of(slots: &mut [Slot], track: TrackId) -> Option<&mut TrackState> {
    let index = slots
        .iter()
        .position(|slot| slot.owner == Some(track))
        .or_else(|| slots.iter().position(|slot| slot.owner.is_none()))?;
    let slot = slots.get_mut(index)?;
    slot.owner = Some(track);
    Some(&mut slot.state)
}

/// 出力形式の 32-bit float にする。大きさは止めない (0 dBFS を超えてもそのまま)。
#[expect(
    clippy::cast_possible_truncation,
    reason = "出力は f32 と決まっている。ここで桁を落とすのがこの関数の役目"
)]
fn to_sample(x: f64) -> f32 {
    x as f32
}

pub(crate) fn db_to_gain(db: f32) -> f64 {
    10f64.powf(f64::from(db) / 20.0)
}

/// [-1, 1] をはみ出した分を折り返す。|x| <= 1 では何もしない。
fn fold(x: f64) -> f64 {
    1.0 - 4.0 * ((x + 1.0).rem_euclid(4.0) / 4.0 - 0.5).abs()
}

/// ステートバリアブルフィルター (台形積分)。カットオフやレゾナンスをどう動かしても発散しない。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Svf {
    kind: Filter,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
}

impl Svf {
    pub(crate) fn new(track: &Track, sample_rate: f64) -> Option<Self> {
        if track.filter == Filter::Off {
            return None;
        }
        let cutoff = f64::from(track.cutoff_hz).clamp(1.0, sample_rate * 0.49);
        let g = (std::f64::consts::PI * cutoff / sample_rate).tan();
        // レゾナンス 0 で Q = 0.5 (山なし)、1 で Q = 25。
        let k = 2.0 - 1.96 * f64::from(track.resonance).clamp(0.0, 1.0);
        let a1 = 1.0 / (1.0 + g * (g + k));
        Some(Self {
            kind: track.filter,
            k,
            a1,
            a2: g * a1,
            a3: g * g * a1,
        })
    }

    fn tick(&self, x: f64, state: &mut TrackState) -> f64 {
        let v3 = x - state.ic2;
        let v1 = self.a1 * state.ic1 + self.a2 * v3;
        let v2 = state.ic2 + self.a2 * state.ic1 + self.a3 * v3;
        state.ic1 = 2.0 * v1 - state.ic1;
        state.ic2 = 2.0 * v2 - state.ic2;
        match self.kind {
            Filter::Off => x,
            Filter::Lowpass => v2,
            Filter::Bandpass => v1,
            Filter::Highpass => x - self.k * v1 - v2,
        }
    }
}

fn note_hz(pitch: u8) -> f64 {
    440.0 * 2f64.powf((f64::from(pitch) - 69.0) / 12.0)
}

/// ノコギリ波。段差を `PolyBLEP` でならして、折り返し雑音 (エイリアシング) を抑える。
fn saw(pitch: u8, t: f64, sample_rate: f64) -> f64 {
    let freq = note_hz(pitch);
    let phase = (t * freq).fract();
    // 1 サンプルで進む位相。段差の前後 1 サンプルだけ補正する。
    let dt = (freq / sample_rate).min(0.5);
    let blep = if phase < dt {
        let x = phase / dt;
        2.0 * x - x * x - 1.0
    } else if phase > 1.0 - dt {
        let x = (phase - 1.0) / dt;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    };
    let attack = (t / ATTACK_SECONDS).min(1.0);
    (2.0 * phase - 1.0 - blep) * attack * VOICE_AMP
}

/// キック。高いところから基音 (ノートの高さ) まで一気に落ちるサイン波。
fn kick(pitch: u8, t: f64) -> f64 {
    let base = note_hz(pitch);
    // 周波数 base * (1 + R * exp(-t / S)) を積分したもの (周回数)。
    let cycles = base
        * (t + KICK_SWEEP_RATIO * KICK_SWEEP_SECONDS * (1.0 - (-t / KICK_SWEEP_SECONDS).exp()));
    (std::f64::consts::TAU * cycles).sin() * (-t / KICK_DECAY_SECONDS).exp() * KICK_AMP
}

/// ハイハット。倍音関係にない矩形波 6 本 (金属音) と高域の雑音を混ぜる。
/// 音量の減り方はノートの長さに比例するので、長いノートほど開いた音になる。
/// `n` は、発音してから何フレームめか (`t` と同じ時刻)。
fn hat(pitch: u8, index: usize, t: f64, n: u64, length_seconds: f64) -> f64 {
    let scale = 2f64.powf((f64::from(pitch) - 60.0) / 12.0);
    let mut metal = 0.0;
    for partial in HAT_PARTIALS {
        metal += if (t * partial * scale).fract() < 0.5 {
            1.0
        } else {
            -1.0
        };
    }
    // 隣り合うサンプルの差を取ると低域が消える。
    let seed = index as u64;
    let hiss = (white(n, seed) - white(n.wrapping_sub(1), seed)) * 0.5;
    let decay = (length_seconds / 4.0).clamp(0.005, 0.5);
    (metal / HAT_PARTIALS.len() as f64 * 0.5 + hiss * 0.5) * (-t / decay).exp() * HAT_AMP
}

/// 位置 `n` だけで決まる白色雑音 (-1..1)。状態を持たない (splitmix64)。
fn white(n: u64, seed: u64) -> f64 {
    let mut z = n
        .wrapping_add(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

/// 書き出した音の要約。AI が音を「数値で」確認するために使う。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stats {
    pub frames: usize,
    pub seconds: f64,
    /// ピーク (dBFS)。0 を超えていれば割れている。無音は null。
    pub peak_db: Option<f64>,
    /// RMS (dBFS)。無音は null。
    pub rms_db: Option<f64>,
    /// 0 dBFS を超えたサンプル数。
    pub samples_over_0db: usize,
}

#[must_use]
pub fn analyze(samples: &[f32], sample_rate: u32) -> Stats {
    let mut levels = Levels::default();
    levels.add(samples);
    levels.stats(sample_rate)
}

#[derive(Default)]
struct Levels {
    peak: f64,
    sum_sq: f64,
    over: usize,
    count: usize,
}

impl Levels {
    fn add(&mut self, samples: &[f32]) {
        self.count += samples.len();
        for s in samples {
            let a = f64::from(s.abs());
            self.peak = self.peak.max(a);
            self.sum_sq += a * a;
            self.over += usize::from(a > 1.);
        }
    }
    fn stats(self, sample_rate: u32) -> Stats {
        let Self {
            peak,
            sum_sq,
            over,
            count,
        } = self;
        let to_db = |v: f64| (v > 0.0).then(|| 20.0 * v.log10());
        let rms = if count == 0 {
            0.0
        } else {
            (sum_sq / count as f64).sqrt()
        };
        let frames = count / 2;
        Stats {
            frames,
            seconds: frames as f64 / f64::from(sample_rate),
            peak_db: to_db(peak),
            rms_db: to_db(rms),
            samples_over_0db: over,
        }
    }
}

/// `runtime` が鳴らしているクリップを、先頭から一定長ずつ渡し、量子化前の音量を返す。
/// # Errors
/// 受け取り側のエラーで即座に中断する。
pub fn render_blocks<E>(
    project: &Project,
    runtime: &Runtime,
    sample_rate: u32,
    frames: usize,
    mut emit: impl FnMut(&[f32]) -> Result<(), E>,
) -> Result<Stats, E> {
    let mut engine = Engine::new(sample_rate);
    let plan = RenderPlan::new(Generation::FIRST, project, runtime, sample_rate);
    let mut levels = Levels::default();
    let mut block = [0.; 4096];
    let mut remaining = frames;
    while remaining > 0 {
        let n = remaining.min(block.len() / 2);
        let (samples, _) = block.split_at_mut(n * 2);
        engine.render(&plan, samples);
        levels.add(samples);
        emit(samples)?;
        remaining -= n;
    }
    Ok(levels.stats(sample_rate))
}

/// `runtime` が鳴らしているクリップを、先頭から `frames` フレームぶん書き出す (オフライン)。
#[must_use]
pub fn render_offline(
    project: &Project,
    runtime: &Runtime,
    sample_rate: u32,
    frames: usize,
) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    let plan = RenderPlan::new(Generation::FIRST, project, runtime, sample_rate);
    Engine::new(sample_rate).render(&plan, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn fold_is_identity_inside_and_bounded_outside() {
        for i in -100..=100 {
            let x = f64::from(i) / 100.0;
            assert!((fold(x) - x).abs() < 1e-12);
        }
        for i in -1000..=1000 {
            assert!(fold(f64::from(i) / 50.0).abs() <= 1.0 + 1e-12);
        }
        assert!((fold(1.5) - 0.5).abs() < 1e-12);
    }
}
