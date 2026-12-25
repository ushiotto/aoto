//! 音声エンジン。[`Engine::render`] は音声スレッドから呼ばれるので、
//! メモリの確保と解放・ロック・I/O をしてはいけない (tests/realtime.rs が検査する)。
//!
//! 鳴らすものは、制御側が前もって作った計画 ([`plan::RenderPlan`]) で受け取る。
//! 計画を音声スレッドに渡し、古いものを制御側に返す口は [`exchange`]。
//!
//! 音を作るのは、トラックごとの発音プール ([`voices`])。計画の索引から、ブロックの中の発音と消音を
//! 起きるフレームの順に取り出し ([`scheduler`])、そのフレームちょうどで発音に当てる。
//! 1 ブロックの仕事は、鳴っている発音の数と、そのブロックのイベントの数で決まる ([`Engine::work`])。
//!
//! 内部は 64-bit float、出力は 32-bit float で、0 dBFS を超えても止めない。リミッターは入れていない。
//!
//! 時計は整数のフレーム。ノートの発音と消音のフレームは [`timeline`] が決める。

pub mod chain;
pub mod dsp;
pub mod exchange;
pub mod meters;
pub mod plan;
pub mod scheduler;
pub mod strip;
pub mod synth;
pub mod timeline;
pub mod voices;

use aoto_core::{
    BeatPosition, Beats, Bpm, ClipId, FrameRange, Generation, Instrument, NoteId, Project, Runtime,
    SampleFrame, SampleRate, TrackId, MAX_TRACKS,
};
use chain::{Chain, Frame, Tables};
use meters::{Board, Window};
use plan::{ClipPlan, RenderPlan, Stamp};
use scheduler::Sink;
use serde::Serialize;
use strip::{Master, Strip};
use timeline::Timeline;
use voices::{Census, Pool, Tuning};

/// 1 度に処理するフレーム数の上限。これより長いブロックは、この長さに切って処理する
/// (どこで切っても出力は同じ)。
const CHUNK_FRAMES: usize = timeline::TABLE_FRAMES;

/// フィルターの積分器は、これより小さくなったら 0 にする (-1200 dB)。入力が止まったあとの余韻が、
/// 非正規化数 (denormal) のまま残り続けないようにする。出力は、その前に 0 になっている ([`to_sample`])。
pub(crate) const QUIET: f64 = 1e-60;

/// トラックとマスターの出力の、大きさの上限 (約 +720 dB)。上限の数のトラックを足しても、32-bit float に入る。
const LOUDEST: f64 = 1e36;

/// 計画のトラックに、置き場がないときの印。
const NO_SLOT: usize = usize::MAX;

/// トラックごとの状態の置き場 ([`MAX_TRACKS`] 個。`Engine::new` が確保し、増えも減りもしない)。
///
/// 持ち主の表 (`owners`) と中身 (`pools` など) を分けてある: 中身は 1 つが数 KB ある。
/// エフェクトの置き場は、ここにはない: 大きさがデバイスで決まるので、計画が持ってくる ([`chain`])。
struct Slots {
    /// 置き場ごとの、いまそこを使っているトラック。
    owners: Vec<Option<TrackId>>,
    /// 置き場ごとの、そのトラックのストリップ。
    strips: Vec<Strip>,
    /// 置き場ごとの、そのトラックのメーター。
    windows: Vec<Window>,
    /// 置き場ごとの、そのトラックの発音。
    pools: Vec<Pool>,
    /// 最後に合わせた計画のトラック (並び順) ごとの、置き場の番号。
    route: Vec<usize>,
}

impl Slots {
    fn new() -> Self {
        Self {
            owners: vec![None; MAX_TRACKS],
            strips: vec![Strip::FREE; MAX_TRACKS],
            windows: vec![Window::CLEAR; MAX_TRACKS],
            pools: (0..MAX_TRACKS).map(|_| Pool::new()).collect(),
            route: vec![NO_SLOT; MAX_TRACKS],
        }
    }

    /// 持ち主が `leaves` に当てはまる置き場を空ける。鳴っている発音は、その場で捨てる。
    fn free(&mut self, leaves: impl Fn(TrackId) -> bool) {
        let levels = self.strips.iter_mut().zip(&mut self.windows);
        let states = levels.zip(&mut self.pools);
        for (owner, ((strip, window), pool)) in self.owners.iter_mut().zip(states) {
            if owner.is_some_and(&leaves) {
                *owner = None;
                strip.clear();
                *window = Window::CLEAR;
                pool.clear();
            }
        }
    }

    /// 置き場を、新しい計画 `plan` に合わせる: いなくなったトラックの置き場を空け、新しいトラックに割り当て、
    /// ストリップと、押さえている発音を、計画に合わせ、鳴るトラックのチェーンを起こす (`chains` は計画の並び順。
    /// 鳴らないトラックのチェーンは、まっさらに戻す)。`frame` は、次に書くフレーム (`timeline` は、その時計)。
    ///
    /// クリップに入ったトラック (起動した、別のクリップに替えた、再生位置を移した、鳴らせる計画がはじめて届いた) では、
    /// `frame` で鳴っている途中のノートを、途中から鳴らし始める ([`voices`] の「途中から鳴らす」)。
    /// 読んだノートの数を `index_reads` に足す。
    ///
    /// 同じ中身の計画で 2 度呼んでも、1 度と同じ。
    fn adopt(
        &mut self,
        plan: &RenderPlan,
        (timeline, frame): (&Timeline, SampleFrame),
        tuning: &Tuning,
        chains: &mut [Chain],
        index_reads: &mut u64,
    ) {
        let position = timeline.beats_at(frame).ticks();
        let next = timeline.beats_at(frame.saturating_add(1)).ticks();
        // 空けてから割り当てるので、上限ぶんのトラックには必ず置き場がある。
        self.free(|owner| !plan.tracks().iter().any(|track| track.id == owner));
        self.route.fill(NO_SLOT);
        let tracks = plan.tracks().iter().zip(chains);
        for ((track, chain), route) in tracks.zip(&mut self.route) {
            let owners = &mut self.owners;
            let Some(index) = owners
                .iter()
                .position(|owner| *owner == Some(track.id))
                .or_else(|| owners.iter().position(Option::is_none))
            else {
                continue;
            };
            let (Some(owner), Some(strip), Some(pool)) = (
                owners.get_mut(index),
                self.strips.get_mut(index),
                self.pools.get_mut(index),
            ) else {
                continue;
            };
            *owner = Some(track.id);
            *route = index;
            let clip = track.clip.as_deref();
            let entered = pool.reconcile(clip, position, tuning);
            if let Some(clip) =
                clip.filter(|clip| entered && clip.fits(timeline.whole_ticks_per_frame()))
            {
                let limit = voices::VOICES_PER_TRACK;
                clip.under_way(position, next, limit, index_reads, |index, note, on| {
                    let age = timeline.frames_since(Beats::from_ticks(on), frame);
                    pool.resume(index, note, track.instrument, tuning, age);
                });
            }
            // 止まっていて、余韻もないトラックは、次に鳴らすとき、まっさらから始まる。
            if track.clip.is_some() || !pool.is_idle() || chain.owes() {
                chain.wake();
                strip.settle(&track.strip, plan.sample_rate());
            } else {
                chain.clear();
                strip.clear();
            }
        }
    }
}

/// [`Engine::render`] 1 回の仕事を数えたもの。鳴っている発音の数と、ブロックの中のイベントの数で決まり、
/// プロジェクトのノートの数には比例しない (`tests/voices.rs` が上限をかけている)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    /// 索引から読んだノートの数 (上限は [`scheduler`] の「仕事の量」)。
    pub index_reads: u64,
    /// 発音に当てた、発音と消音の数。
    pub events: u64,
    /// 発音を見た回数: イベントで区切った区間ごとに、鳴っている発音と、横取りされて消えていく発音 1 つにつき 1 回。
    /// 計画が替わったブロックでは、押さえている発音 1 つにつき、もう 1 回。
    pub voice_visits: u64,
    /// チェーンとストリップを通し、測って、足したフレームの数 (トラックごとに数える)。無音と決まっている区間は通さない。
    pub mixed_frames: u64,
}

pub struct Engine {
    /// 再生を始めてからの位置 (フレーム)。拍は `timeline` がここから求める。
    frame: SampleFrame,
    rate: SampleRate,
    /// 時計。`None` のあいだは、次の `render` が、そのときのテンポで作る: `anchor` があれば、いまのフレームの頭が
    /// その位置の時計を。なければ、頭 (フレーム 0 が拍 0) から数える時計を。
    timeline: Option<Timeline>,
    /// [`locate_beats`](Self::locate_beats) で決めた、次の `render` が書くブロックの先頭の位置。
    anchor: Option<BeatPosition>,
    /// `slots` が、どの文書のトラックの状態か。
    generation: Generation,
    /// `slots` を最後に合わせた計画の印。同じ印の計画が続くあいだ、合わせ直さない。
    adopted: Option<Stamp>,
    /// トラックごとの状態。並び順ではなくトラックの ID に結びつくので、トラックを消したり並べ替えたりしても、
    /// 残ったトラックは自分の状態を使い続ける。
    /// render 中に確保しないよう、上限ぶん (トラックの数 × 発音の数) を最初に用意する。
    /// 上限を超えたトラック (コマンドでは作れない) は鳴らさない。
    slots: Slots,
    /// 最後に受け取った計画の、トラックごとのエフェクトの状態 (計画の並び順)。その中のデバイスの状態は、デバイスの ID に
    /// 結びつく。置き場は計画が持ってくる: render 中に確保も解放もしない ([`chain`])。
    chains: Vec<Chain>,
    /// `chains` がどの計画のものか。
    housed: Option<Stamp>,
    /// サチュレーターのフィルターのタップ。
    tables: Tables,
    /// 発音を作るのに使う、サンプルレートとテンポで決まる値。
    tuning: Tuning,
    /// マスターの音量。
    master: Master,
    /// 処理中のトラックの、音源の音 (モノラル。`CHUNK_FRAMES` ぶん)。
    dry: Vec<f64>,
    /// 処理中のトラックの、チェーンとストリップを通る音 (ステレオ。`CHUNK_FRAMES` ぶん)。
    wet: Vec<Frame>,
    /// マスターのメーター。
    window: Window,
    /// メーターの時計。再生位置と違って、戻らない。
    meter_clock: meters::Clock,
    /// 同じフレームのイベントを、いくつからまとめて受け取るか ([`scheduler`] の「まとまり」)。
    /// いつも [`voices::VOICES_PER_TRACK`]。テストだけが、まとめない経路 (`usize::MAX`) と比べるために変える。
    burst: usize,
    /// 無音と決まっている区間の、加工と計測と足し算を省くか。いつも真。テストだけが、省かない経路と比べるために変える。
    rests: bool,
    work: Work,
}

impl Engine {
    /// `sample_rate` が対応する範囲 (`aoto_core::MIN_SAMPLE_RATE_HZ` 以上 `MAX_SAMPLE_RATE_HZ` 以下) の外なら、
    /// 近いほうの端として扱う。
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        let rate = SampleRate::clamped(sample_rate);
        Self {
            frame: SampleFrame::ZERO,
            rate,
            timeline: None,
            anchor: None,
            generation: Generation::FIRST,
            adopted: None,
            slots: Slots::new(),
            chains: Vec::new(),
            housed: None,
            tables: Tables::new(),
            tuning: Tuning::new(rate),
            master: Master::FREE,
            dry: vec![0.0; CHUNK_FRAMES],
            wet: vec![[0.0; 2]; CHUNK_FRAMES],
            window: Window::CLEAR,
            meter_clock: meters::Clock::new(rate.hz()),
            burst: voices::VOICES_PER_TRACK,
            rests: true,
            work: Work::default(),
        }
    }

    /// 再生を頭に戻し、トラックごとの状態を捨てる (鳴っている発音も、余韻も)。
    pub fn reset(&mut self) {
        self.frame = SampleFrame::ZERO;
        self.timeline = None;
        self.clear_tracks();
        self.master.clear();
        self.adopted = None;
    }

    /// トラックごとの状態をすべて捨てる。
    fn clear_tracks(&mut self) {
        self.slots.free(|_| true);
        self.chains.iter_mut().for_each(Chain::clear);
    }

    /// 鳴っているものがないか (発音も、消えていく発音も、エフェクトの余韻も)。フレームごとの状態だけで決まり、
    /// ブロックの切り方によらない。
    fn is_silent(&self) -> bool {
        self.slots.pools.iter().all(Pool::is_idle) && self.chains.iter().all(Chain::is_at_rest)
    }

    /// `plan` が持ってきたエフェクトの置き場を、自分のものにする。続けて鳴るデバイスの状態は引き継ぎ、それまでの置き場は
    /// 計画に預ける (制御側が、計画と一緒に解放する)。確保も解放もしない。
    ///
    /// 置き場は 1 度しか受け取れない。ほかのエンジンが受け取ったあとの計画なら偽 ([`RenderPlan`] の写しを渡す)。
    fn house(&mut self, plan: &RenderPlan) -> bool {
        if self.housed == Some(plan.stamp()) {
            return true;
        }
        let Some(mut chains) = plan.racks().take() else {
            return false;
        };
        for chain in &mut chains {
            let old = self.chains.iter_mut();
            if let Some(old) = old.into_iter().find(|old| old.track() == chain.track()) {
                chain.follow(old);
            }
        }
        plan.racks()
            .give_back(std::mem::replace(&mut self.chains, chains));
        self.housed = Some(plan.stamp());
        true
    }

    /// 次の `render` が書くブロックの先頭の位置 (再生を始めてからのフレーム数)。
    #[must_use]
    pub const fn position(&self) -> SampleFrame {
        self.frame
    }

    /// 次の `render` が書くブロックの先頭の位置 (拍。tick に満たない端数まで)。これより前の拍のイベントは、もう起きている。
    ///
    /// 時計がまだないとき (1 度も鳴らしていない、[`locate`](Self::locate) の直後) は `None`: 拍は、次の `render` の
    /// テンポで、頭から [`position`](Self::position) まで数えた位置になる。[`locate_beats`](Self::locate_beats) の
    /// あとなら、1 度も鳴らしていなくても、そこで決めた位置。
    ///
    /// 別のサンプルレートのエンジンで同じ位置から続けるときに読む (音声デバイスを開き直すとき)。確保しない。
    #[must_use]
    pub fn beat_position(&self) -> Option<BeatPosition> {
        self.timeline
            .as_ref()
            .map(|timeline| timeline.position_at(self.frame))
            .or(self.anchor)
    }

    /// 再生位置を `frame` に移す。拍は、次の `render` のテンポで頭から数えた位置になる (テンポを変えた履歴は捨てる)。
    /// 押さえている発音は離す (余韻は鳴る)。移った先で鳴っている途中のノートは、次の `render` の先頭から、途中から鳴る。
    /// トラックごとのエフェクトの状態 (フィルターなど) は捨てない。
    pub fn locate(&mut self, frame: SampleFrame) {
        self.frame = frame;
        self.timeline = None;
        self.anchor = None;
        self.adopted = None;
        for pool in &mut self.slots.pools {
            pool.release_all(&self.tuning);
        }
    }

    /// 再生位置を、フレーム `frame`・拍 `position` に移す: 次の `render` が書くブロックの先頭が `position` で、
    /// そこから、そのときのテンポで進む (次の `render` までにテンポが変わっても、位置は動かない)。
    /// `position` より前の拍のイベントは、もう起きたものとして扱う: 発音し直さない (鳴っている途中のノートは、
    /// 途中から鳴る)。押さえている発音は離す ([`locate`](Self::locate) と同じ)。トラックごとの状態 (フィルターなど) は捨てない。
    ///
    /// 別のサンプルレートのエンジンが止まった位置 ([`beat_position`](Self::beat_position)) から続けるときに使う。
    pub fn locate_beats(&mut self, frame: SampleFrame, position: BeatPosition) {
        self.locate(frame);
        self.anchor = Some(position);
    }

    /// 発音の出入りを数えたもの (すべてのトラックの合計。[`Engine::new`] から)。
    #[must_use]
    pub fn census(&self) -> Census {
        let pools = self.slots.pools.iter().map(Pool::census);
        pools.fold(Census::default(), Census::plus)
    }

    /// いま押さえている発音の、トラック・クリップ・ノート。
    pub fn held(&self) -> impl Iterator<Item = (TrackId, ClipId, NoteId)> + '_ {
        let pools = self.slots.owners.iter().zip(&self.slots.pools);
        pools.flat_map(|(owner, pool)| {
            let held = owner.map(|track| pool.held().map(move |(clip, note)| (track, clip, note)));
            held.into_iter().flatten()
        })
    }

    /// 最後の [`render`](Self::render) の仕事。
    #[must_use]
    pub const fn work(&self) -> Work {
        self.work
    }

    /// `out` (ステレオ interleaved) を次のブロックで上書きする。
    /// 同じ入力ならブロックの切り方によらず同じ出力になる。
    ///
    /// 何をどう鳴らすかは `plan` がすべて決める (読むだけ)。確保も解放もしない。
    /// `plan` は、前のブロックと別のものでよい。持ち越す状態 (鳴っている発音、トラックごとのフィルターなど、
    /// 再生位置、時計の起点) はエンジンが持っていて、計画を取り替えても途切れない: 中身が同じ計画に取り替えても、
    /// 出力は 1 ビットも変わらない。
    ///
    /// - 計画が前のブロックと違えば、このブロックの先頭で、鳴っている発音を新しい計画に合わせる ([`voices`])。
    ///   新しい計画のノートは、このブロックの先頭のフレームから効く。
    /// - 世代 ([`RenderPlan::generation`]) が前のブロックと違えば、別のプロジェクトに切り替わったので、
    ///   トラックごとの状態をすべて捨てる (別のプロジェクトの同じ数の `TrackId` は、別のトラック)。再生位置は続ける。
    /// - テンポが前のブロックと違えば、このブロックの先頭で時計を付け替える (位置は途切れない)。
    /// - 止めたトラックは、余韻が鳴り終わったフレームで、エフェクトの状態を捨てる。
    /// - 計画のサンプルレートがエンジンのものと違えば、このブロックは無音にする (位置は進める)。
    ///   違うレートのために作った係数と索引で鳴らすと、高さも長さも違う音になるため。
    ///   鳴っていた発音とエフェクトの状態は、そこで捨てる (余韻もない)。合う計画に戻ると、そのフレームで鳴っている途中の
    ///   ノートは、途中から鳴る ([`voices`] の「途中から鳴らす」)。
    /// - 計画が持ってきたエフェクトの置き場を、ほかのエンジンが先に受け取っていたら ([`chain`])、このブロックは同じように無音にする。
    ///   1 つの計画を 2 つのエンジンで鳴らすときや、前に鳴らした計画に戻すときは、計画の写し ([`Clone`]) を渡す。
    ///
    /// 時計は整数のフレームで、ノートの発音と消音は [`timeline`] が決めたフレームちょうどで起きる。
    pub fn render(&mut self, plan: &RenderPlan, out: &mut [f32]) {
        out.fill(0.0);
        self.work = Work::default();
        let frames = u64::try_from(out.len() / 2).unwrap_or(u64::MAX);
        let changed = self.adopted != Some(plan.stamp());
        if changed && plan.generation() != self.generation && plan.sample_rate() == self.rate {
            // 別のプロジェクトの同じ ID は、別のもの。置き場を受け取る前に、まっさらにしておく。
            self.generation = plan.generation();
            self.clear_tracks();
            self.master.clear();
            self.window = Window::CLEAR;
        }
        let silent = changed && self.is_silent();
        if plan.sample_rate() != self.rate || (changed && !self.house(plan)) {
            // 鳴らさないあいだに過ぎたイベントは、当てられない。押さえたままの発音を残さないよう、ここで捨てて、
            // 合う計画が来たら (同じ印でも) 合わせ直す。
            if self.adopted.take().is_some() {
                self.clear_tracks();
                self.master.clear();
            }
            self.meter_clock.advance(frames);
            self.frame = self.frame.saturating_add(frames);
            return;
        }
        let timeline = clock(
            &mut self.timeline,
            self.anchor,
            self.rate,
            self.frame,
            plan.bpm(),
        );
        if changed {
            self.adopted = Some(plan.stamp());
            self.tuning.set_tempo(plan.bpm().get());
            self.slots.adopt(
                plan,
                (timeline, self.frame),
                &self.tuning,
                &mut self.chains,
                &mut self.work.index_reads,
            );
            self.master.settle(plan.master_db(), self.rate, silent);
        }

        let Slots {
            strips,
            windows,
            pools,
            route,
            owners: _,
        } = &mut self.slots;
        let tracks = plan.tracks().iter().zip(&mut self.chains);
        for ((track, chain), route) in tracks.zip(route.iter()) {
            let (Some(strip), Some(window), Some(pool)) = (
                strips.get_mut(*route),
                windows.get_mut(*route),
                pools.get_mut(*route),
            ) else {
                continue;
            };
            let clip = track.clip.as_deref();
            let mut start = self.frame;
            let mut offset = 0;
            for chunk in out.chunks_mut(CHUNK_FRAMES * 2) {
                if clip.is_none() && pool.is_idle() && !chain.owes() {
                    // 止めたトラックは、次に鳴らすとき前の残響を引きずらない。
                    chain.clear();
                    strip.clear();
                    break;
                }
                let block = FrameRange::block(start, chunk.len() / 2);
                start = block.end();
                let Some(dry) = self.dry.get_mut(..chunk.len() / 2) else {
                    continue;
                };
                dry.fill(0.0);
                let mut stage = Stage {
                    pool,
                    dry,
                    block,
                    done: 0,
                    lived: 0,
                    clip,
                    instrument: track.instrument,
                    tuning: &self.tuning,
                    burst: self.burst,
                    events: 0,
                };
                if let Some(clip) = clip {
                    // 引けない索引 (別のテンポのために作ったもの) は、鳴らさない。エンジンは、計画のテンポで時計を作るので、
                    // ここで断られることはない。
                    clip.schedule(timeline, block, &mut self.work.index_reads, &mut stage);
                }
                stage.advance(block.end());
                self.work.events += stage.events;
                if clip.is_some() || stage.lived > 0 {
                    chain.owe();
                }
                if self.rests
                    && clip.is_some()
                    && stage.lived == 0
                    && chain.is_at_rest()
                    && !chain.ramping()
                    && !strip.ramping()
                {
                    // 発音も余韻もなく、向かう途中の値もない: 通しても、足すのは 0。時計だけを進める
                    // (メーターの区切りは、書いたフレームの数で決まるので、測らなければ無音)。
                    chain.rest(dry.len());
                    offset += dry.len();
                    continue;
                }
                // 止めたトラックは、余韻が鳴り終わったフレームと、そのあとの、エフェクトの遅れのぶんまでを通す。
                let lived = if clip.is_some() {
                    dry.len()
                } else if stage.pool.is_idle() {
                    stage.lived + chain.pay(stage.dry.len() - stage.lived)
                } else {
                    stage.lived
                };
                let Some(wet) = self.wet.get_mut(..lived) else {
                    continue;
                };
                for (frame, x) in wet.iter_mut().zip(dry.iter()) {
                    *frame = [*x; 2];
                }
                chain.process(&self.tables, wet);
                strip.process(wet);
                window.add(&self.meter_clock, offset, wet);
                offset += chunk.len() / 2;
                mix(wet, chunk);
                self.work.mixed_frames += lived as u64;
                if clip.is_none() && pool.is_idle() && !chain.owes() {
                    // 余韻の最後のフレームで捨てる (次のブロックの先頭まで持ち越さない): 止めているあいだを
                    // どこで切っても、次に鳴らすときのエフェクトの状態は同じ。
                    chain.clear();
                    strip.clear();
                    break;
                }
            }
            self.work.voice_visits += pool.take_work();
        }
        self.master.process(out);
        if plan.tracks().iter().all(|track| track.clip.is_none())
            && pools.iter().all(Pool::is_idle)
            && !self.chains.iter().any(Chain::owes)
        {
            // すべて鳴り終わった。次に鳴らすのは新しい計画なので、その値から始める (ストリップと同じ)。
            self.master.clear();
        }
        self.window
            .add(&self.meter_clock, 0, out.as_chunks::<2>().0);
        self.meter_clock.advance(frames);

        self.frame = self.frame.saturating_add(frames);
    }

    /// いまのメーターの値を `board` に書く。待たず、確保しない。書くのは 1 つのエンジンだけ ([`meters`])。
    pub fn publish_meters(&self, board: &Board) {
        let tracks = self.slots.owners.iter().zip(&self.slots.windows);
        let tracks = tracks.filter_map(|(owner, window)| owner.map(|track| (track, window)));
        board.write(self.generation, &self.meter_clock, tracks, &self.window);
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

/// このブロックの時計。まだなければ作り (`anchor` があれば、`frame` の頭がその位置のものを。なければ、頭から数えるものを)、
/// テンポが変わっていたら `frame` で付け替える。
fn clock(
    timeline: &mut Option<Timeline>,
    anchor: Option<BeatPosition>,
    rate: SampleRate,
    frame: SampleFrame,
    bpm: Bpm,
) -> &Timeline {
    let timeline = timeline.get_or_insert_with(|| {
        anchor.map_or_else(
            || Timeline::new(rate, bpm),
            |position| Timeline::anchored(rate, bpm, frame, position),
        )
    });
    if bpm != timeline.bpm() {
        timeline.retempo(frame, bpm);
    }
    timeline
}

/// トラック 1 つの、エフェクトに入る前の音を、ブロック 1 つぶん作る。イベントを受け取るたびに、
/// そのフレームの手前までを書いてから、発音に当てる。
struct Stage<'a> {
    pool: &'a mut Pool,
    /// `block` のぶんの音 (同じ長さ。0 で埋めてある)。
    dry: &'a mut [f64],
    block: FrameRange,
    /// `dry` の、ここまで書いた。
    done: usize,
    /// `dry` の、ここまで発音が鳴っていた (これより後は、足していない)。
    lived: usize,
    clip: Option<&'a ClipPlan>,
    instrument: Instrument,
    tuning: &'a Tuning,
    burst: usize,
    events: u64,
}

impl Stage<'_> {
    /// `frame` の手前までを書く。
    fn advance(&mut self, frame: SampleFrame) {
        let offset = frame.frames_since(self.block.start()).unwrap_or(0);
        let to = usize::try_from(offset).map_or(self.dry.len(), |to| to.min(self.dry.len()));
        if to <= self.done {
            return;
        }
        if let Some(segment) = self.dry.get_mut(self.done..to) {
            let lived = self.pool.render(segment);
            if lived > 0 {
                self.lived = self.done + lived;
            }
        }
        self.done = to;
    }
}

impl Sink for Stage<'_> {
    fn burst(&self) -> usize {
        self.burst
    }

    fn note_offs(&mut self, frame: SampleFrame, first: (u64, usize), last: (u64, usize)) {
        self.advance(frame);
        if let Some(clip) = self.clip {
            self.events += self.pool.note_offs(clip, first, last, self.tuning);
        }
    }

    fn note_ons_skipped(&mut self, frame: SampleFrame, count: usize) {
        self.advance(frame);
        self.pool.note_ons_skipped(count);
    }

    fn note_off(&mut self, frame: SampleFrame, note: usize) {
        self.advance(frame);
        self.events += 1;
        self.pool.note_off(note, self.tuning);
    }

    fn note_on(&mut self, frame: SampleFrame, note: usize, _: u64) {
        self.advance(frame);
        self.events += 1;
        if let Some(planned) = self.clip.and_then(|clip| clip.note(note)) {
            self.pool
                .note_on(note, planned, self.instrument, self.tuning);
        }
    }
}

/// トラックの音 `wet` を、`chunk` に足す。
fn mix(wet: &[Frame], chunk: &mut [f32]) {
    for (frame, [left, right]) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(wet) {
        frame[0] += to_sample(*left);
        frame[1] += to_sample(*right);
    }
}

/// 出力形式の 32-bit float にする。大きさは止めない (0 dBFS を超えてもそのまま)。
/// 32-bit float の非正規化数 (約 1.2e-38 より小さい、-758 dB) になる値は、0 にする: 余韻が消えたあとの出力は、ちょうど 0。
/// [`LOUDEST`] を超える値は、そこに寄せる: 上限いっぱいの EQ を何段も重ねると 32-bit float に入らない大きさになり、
/// 無限大どうしの和は数でなくなる。
#[expect(
    clippy::cast_possible_truncation,
    reason = "出力は f32 と決まっている。ここで桁を落とすのがこの関数の役目"
)]
fn to_sample(x: f64) -> f32 {
    let sample = x.clamp(-LOUDEST, LOUDEST) as f32;
    if sample.is_subnormal() {
        return 0.0;
    }
    sample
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
    use aoto_core::{Command, Filter, Instrument, MixParam, ParamId, Session};
    use proptest::prelude::*;

    use super::{Board, Engine, Generation, RenderPlan};

    const SR: u32 = 48_000;

    /// 1 トラックに 1 クリップを置いて鳴らす。`notes` は (位置, 長さ)。
    fn session(instrument: Instrument, length: f64, notes: &[(f64, f64)]) -> Session {
        let mut commands = vec![
            Command::TrackAdd {
                name: "Voice".to_owned(),
            },
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "Clip".to_owned(),
            },
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: length,
            },
            Command::tune(1, ParamId::Instrument, instrument),
        ];
        for (index, (start, length)) in notes.iter().enumerate() {
            commands.push(Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: 30 + u8::try_from(index % 60).expect("pitch"),
                start: *start,
                length: *length,
                velocity: 100,
            });
        }
        commands.push(Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        });
        let mut session = Session::default();
        for command in &commands {
            session.dispatch(command).expect("setup");
        }
        session
    }

    /// 音と、トラックのチェーン・ストリップ・マスターを動かすもの。
    fn edit() -> impl Strategy<Value = Command> {
        prop_oneof![
            2 => prop::sample::select(&[0.0f32, 300.0, 7_001.0, 44_100.0][..])
                .prop_map(|hz| Command::tune(1, ParamId::CrushRateHz, hz)),
            2 => (200.0f32..9_000.0).prop_map(|hz| Command::tune(1, ParamId::CutoffHz, hz)),
            1 => (0.0f32..1.0).prop_map(|q| Command::tune(1, ParamId::Resonance, q)),
            1 => prop::sample::select(&[Filter::Off, Filter::Lowpass, Filter::Highpass][..])
                .prop_map(|filter| Command::tune(1, ParamId::Filter, filter)),
            1 => (0.0f32..24.0).prop_map(|db| Command::tune(1, ParamId::DriveDb, db)),
            1 => prop::sample::select(&[0u8, 4, 12][..])
                .prop_map(|bits| Command::tune(1, ParamId::CrushBits, bits)),
            2 => (-1.0f32..1.0).prop_map(|value| Command::TrackSetMix {
                track: 1.into(),
                param: MixParam::Pan,
                value,
            }),
            1 => any::<bool>().prop_map(|muted| Command::TrackSetMute { track: 1.into(), muted }),
            1 => (-20.0f32..6.0).prop_map(|volume_db| Command::MasterSetVolume { volume_db }),
            1 => Just(Command::TrackStop { track: 1.into() }),
            2 => Just(Command::ClipLaunch { track: 1.into(), scene: 1.into() }),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        /// 無音の区間を省いても、省かなかったときと、音もメーターも 1 ビットも変わらない。
        /// クラッシャーの位相、フィルターの余韻、値の動かしかけ、途中で鳴り始めるノートを通る。
        #[test]
        fn resting_through_silence_changes_neither_the_sound_nor_the_meters(
            steps in prop::collection::vec((edit(), 1usize..9_000), 1..16),
            instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat][..]),
        ) {
            let mut session = session(instrument, 2.0, &[(0.05, 0.02), (0.9, 0.1), (0.903, 0.1)]);
            let mut resting = Engine::new(SR);
            let mut full = Engine::new(SR);
            full.rests = false;
            for (command, frames) in steps {
                let _ = session.dispatch(&command);
                let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
                let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
                let mut read = Vec::new();
                let plans = [plan.clone(), plan];
                let engines = [&mut resting, &mut full].into_iter().zip(&plans);
                for ((engine, plan), out) in engines.zip(&mut heard) {
                    // 省く区間は、ブロックで決まる: 細かく切って、鳴る区間のすぐ隣まで省かせる。
                    for block in out.chunks_mut(200) {
                        engine.render(plan, block);
                    }
                    let board = Board::default();
                    engine.publish_meters(&board);
                    read.push(board.read().expect("a reading"));
                }
                prop_assert!(resting.work().mixed_frames <= full.work().mixed_frames);
                let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
                prop_assert!(bits(&heard[0]) == bits(&heard[1]), "{:?} のあと", command);
                prop_assert_eq!(&read[0], &read[1]);
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// 同じフレームに来たイベントをまとめて受け取っても (消音は押さえている発音のぶんだけ、発音は置き場を 1 周する
        /// ぶんを飛ばす)、1 つずつ受け取ったときと、音は 1 ビットも変わらず、数えたものも、押さえている発音も同じ。
        /// 同じ拍に何十・何百と重なるノート、短いループ (折り返しで、消音と発音が同じフレームに来る)、
        /// 余韻や消えていく発音が残っているところへの発音、断られる発音を含む。
        #[test]
        fn taking_same_frame_events_in_bulk_changes_nothing(
            groups in prop::collection::vec(
                (
                    // 位置 (ループの中の割合)、長さ (拍)、重ねる数。
                    prop::sample::select(&[0.0, 0.0, 0.25, 0.251, 0.252, 0.5, 0.9][..]),
                    prop::sample::select(&[0.000_5, 0.002, 0.01, 0.05, 8.0][..]),
                    prop::sample::select(&[1usize, 3, 31, 32, 33, 63, 64, 65, 97, 200, 500][..]),
                ),
                1..6,
            ),
            length in prop::sample::select(&[0.002, 0.01, 0.04, 0.25][..]),
            instrument in prop::sample::select(&[Instrument::Saw, Instrument::Kick, Instrument::Hat][..]),
            blocks in prop::collection::vec(1usize..700, 1..8),
        ) {
            let notes: Vec<(f64, f64)> = groups
                .iter()
                .flat_map(|(at, long, count)| std::iter::repeat_n((at * length, *long), *count))
                .take(aoto_core::MAX_NOTES_PER_CLIP)
                .collect();
            let session = session(instrument, length, &notes);
            let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
            let same = plan.clone();
            let mut bulk = Engine::new(SR);
            let mut single = Engine::new(SR);
            single.burst = usize::MAX;
            let mut most = 0;
            for frames in blocks {
                let mut heard = [vec![0.0f32; frames * 2], vec![0.0f32; frames * 2]];
                bulk.render(&plan, &mut heard[0]);
                single.render(&same, &mut heard[1]);
                let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
                prop_assert_eq!(bits(&heard[0]), bits(&heard[1]));
                prop_assert_eq!(bulk.census(), single.census());
                prop_assert_eq!(bulk.held().collect::<Vec<_>>(), single.held().collect::<Vec<_>>());
                prop_assert!(bulk.work().events <= single.work().events);
                most = most.max(single.work().events);
            }
            // まとめる数に届く例を、実際に通っている (届かない例も混ざる)。
            prop_assume!(most > 0);
        }
    }
}
