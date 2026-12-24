//! 音声エンジン。[`Engine::render`] は音声スレッドから呼ばれるので、
//! メモリ確保・ロック・I/O をしてはいけない (tests/realtime.rs が検査する)。
//!
//! 内部は 32-bit float で、0 dBFS を超えても止めない。リミッターは入れていない。

pub mod dsp;
pub mod synth;

use aoto_core::{
    Clip, Distortion, Filter, Generation, Instrument, Note, Project, Runtime, Track, TrackId,
    MAX_TRACKS,
};
use serde::Serialize;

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

pub struct Engine {
    sample_rate: f64,
    /// 再生開始からの位置 (拍)。
    beat: f64,
    /// `slots` が、どの文書のトラックの状態か。
    generation: Generation,
    /// トラックごとの状態。並び順ではなくトラックの ID に結びつくので、トラックを消したり並べ替えたりしても、
    /// 残ったトラックは自分の状態を使い続ける。render 中に確保しないよう、上限ぶんを最初に用意する。
    /// 上限を超えたトラック (コマンドでは作れない) は鳴らさない。
    slots: Vec<Slot>,
}

impl Engine {
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate),
            beat: 0.0,
            generation: Generation::FIRST,
            slots: vec![Slot::FREE; MAX_TRACKS],
        }
    }

    pub fn reset(&mut self) {
        self.beat = 0.0;
        self.slots.fill(Slot::FREE);
    }

    /// `out` (ステレオ interleaved) を次のブロックで上書きする。
    /// 同じ入力ならブロックの切り方によらず同じ出力になる。
    ///
    /// 何を鳴らすかは `runtime` (どのトラックがどのクリップを鳴らしているか)、どう鳴るかは `project` が決める。
    /// どちらも読むだけ。`runtime` が指すクリップが `project` になければ、そのトラックは鳴らない。
    ///
    /// `generation` は、`project` がどの文書のものか。前のブロックと違えば、別のプロジェクトに切り替わったので、
    /// トラックごとの状態をすべて捨てる (別のプロジェクトの同じ数の `TrackId` は、別のトラック)。再生位置は続ける。
    pub fn render(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        out: &mut [f32],
    ) {
        out.fill(0.0);
        if generation != self.generation {
            self.generation = generation;
            self.slots.fill(Slot::FREE);
        }
        let beats_per_sample = project.tempo / 60.0 / self.sample_rate;
        let seconds_per_beat = 60.0 / project.tempo;

        // いなくなったトラックの置き場を空ける。空けてから割り当てるので、上限ぶんのトラックには必ず置き場がある。
        let tracks = project.tracks.get(..MAX_TRACKS).unwrap_or(&project.tracks);
        for slot in &mut self.slots {
            if !tracks.iter().any(|track| slot.owner == Some(track.id)) {
                *slot = Slot::FREE;
            }
        }

        for track in tracks {
            let Some(state) = state_of(&mut self.slots, track.id) else {
                continue;
            };
            let Some(clip) = runtime.playing_clip(track) else {
                // 止めたトラックは、次に鳴らすとき前の残響を引きずらない。
                *state = TrackState::CLEAN;
                continue;
            };
            let drive = db_to_gain(track.drive_db);
            let gain = db_to_gain(track.gain_db);
            let crush_step =
                (track.crush_bits > 0).then(|| 2.0 / f64::from(1u32 << track.crush_bits));
            let hold_per_sample = f64::from(track.crush_rate_hz) / self.sample_rate;
            let svf = Svf::new(track, self.sample_rate);
            let mut beat = self.beat;
            for frame in out.as_chunks_mut::<2>().0 {
                let mut x = voice_sum(
                    track.instrument,
                    clip,
                    beat,
                    seconds_per_beat,
                    self.sample_rate,
                );
                if track.drive_db > 0.0 {
                    x = match track.distortion {
                        Distortion::Fold => fold(x * drive),
                        Distortion::Clip => (x * drive).clamp(-1.0, 1.0),
                    };
                }
                if hold_per_sample > 0.0 {
                    if state.hold_phase >= 1.0 {
                        state.hold_phase -= state.hold_phase.floor();
                        state.held = x;
                    }
                    state.hold_phase += hold_per_sample;
                    x = state.held;
                }
                if let Some(step) = crush_step {
                    x = (x / step).round() * step;
                }
                if let Some(svf) = &svf {
                    x = svf.tick(x, state);
                }
                let s = to_sample(x * gain);
                frame[0] += s;
                frame[1] += s;
                beat += beats_per_sample;
            }
        }

        for _ in 0..out.len() / 2 {
            self.beat += beats_per_sample;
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

/// ノート先頭からの経過時間 `t` (0 以上、秒) が何サンプルめか。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "t は 0 以上で、クリップの長さの上限からサンプル番号は u64 に収まる"
)]
fn sample_index(t: f64, sample_rate: f64) -> u64 {
    (t * sample_rate) as u64
}

fn db_to_gain(db: f32) -> f64 {
    10f64.powf(f64::from(db) / 20.0)
}

/// [-1, 1] をはみ出した分を折り返す。|x| <= 1 では何もしない。
fn fold(x: f64) -> f64 {
    1.0 - 4.0 * ((x + 1.0).rem_euclid(4.0) / 4.0 - 0.5).abs()
}

/// ステートバリアブルフィルター (台形積分)。カットオフやレゾナンスをどう動かしても発散しない。
struct Svf {
    kind: Filter,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
}

impl Svf {
    fn new(track: &Track, sample_rate: f64) -> Option<Self> {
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

/// クリップ内の、いま鳴っているノートすべての合計。
/// 波形をノート先頭からの経過時間だけで決めるので、状態を持たない。
fn voice_sum(
    instrument: Instrument,
    clip: &Clip,
    beat: f64,
    seconds_per_beat: f64,
    sample_rate: f64,
) -> f64 {
    let pos = beat.rem_euclid(clip.length_beats);
    let mut sum = 0.0;
    for (index, note) in clip.notes.iter().enumerate() {
        let end = (note.start + note.length).min(clip.length_beats);
        if pos < note.start || pos >= end {
            continue;
        }
        let t = (pos - note.start) * seconds_per_beat;
        let release = ((end - pos) * seconds_per_beat / RELEASE_SECONDS).min(1.0);
        let level = release * f64::from(note.velocity) / 127.0;
        sum += level
            * match instrument {
                Instrument::Saw => saw(note, t, sample_rate),
                Instrument::Kick => kick(note, t),
                Instrument::Hat => {
                    let length = (end - note.start) * seconds_per_beat;
                    hat(note, index, t, length, sample_rate)
                }
            };
    }
    sum
}

fn note_hz(note: &Note) -> f64 {
    440.0 * 2f64.powf((f64::from(note.pitch) - 69.0) / 12.0)
}

/// ノコギリ波。段差を `PolyBLEP` でならして、折り返し雑音 (エイリアシング) を抑える。
fn saw(note: &Note, t: f64, sample_rate: f64) -> f64 {
    let freq = note_hz(note);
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
fn kick(note: &Note, t: f64) -> f64 {
    let base = note_hz(note);
    // 周波数 base * (1 + R * exp(-t / S)) を積分したもの (周回数)。
    let cycles = base
        * (t + KICK_SWEEP_RATIO * KICK_SWEEP_SECONDS * (1.0 - (-t / KICK_SWEEP_SECONDS).exp()));
    (std::f64::consts::TAU * cycles).sin() * (-t / KICK_DECAY_SECONDS).exp() * KICK_AMP
}

/// ハイハット。倍音関係にない矩形波 6 本 (金属音) と高域の雑音を混ぜる。
/// 音量の減り方はノートの長さに比例するので、長いノートほど開いた音になる。
fn hat(note: &Note, index: usize, t: f64, length_seconds: f64, sample_rate: f64) -> f64 {
    let scale = 2f64.powf((f64::from(note.pitch) - 60.0) / 12.0);
    let mut metal = 0.0;
    for partial in HAT_PARTIALS {
        metal += if (t * partial * scale).fract() < 0.5 {
            1.0
        } else {
            -1.0
        };
    }
    // 隣り合うサンプルの差を取ると低域が消える。
    let n = sample_index(t, sample_rate);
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
    let mut levels = Levels::default();
    let mut block = [0.; 4096];
    let mut remaining = frames;
    while remaining > 0 {
        let n = remaining.min(block.len() / 2);
        let (samples, _) = block.split_at_mut(n * 2);
        engine.render(Generation::FIRST, project, runtime, samples);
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
    Engine::new(sample_rate).render(Generation::FIRST, project, runtime, &mut out);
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
