//! 音声デバイスのスレッドで動くもの: データのコールバックの中身 ([`Renderer::fill`]) と、エラーのコールバックの中身
//! ([`Faults::record`])。
//!
//! ```text
//!  制御側 (audio_control::Controller。App の Mutex の中)        音声デバイスのコールバック
//!
//!  Planner::plan ── 計画を作る (確保はここ)
//!  Sender::send ──────────▶ exchange ──────────▶ Renderer::fill
//!  (戻ってきた古い計画を解放) ◀───────────────────  Receiver::latest ─▶ Engine::render
//!                                                 (古い計画を返す。解放しない)
//!  Link::position (止まったと確かめてから読む) ◀──  再生位置を書く (フレームと拍)
//!  Link::ask_to_stop ───────────────────────────▶ 次のコールバックが、持っているものを返して、答える
//!  Returned::reclaim (エンジンと受け口を解放) ◀───  handback ── Link::stopped
//!                                               エラーのコールバック
//!  Faults::take (刻みで読む) ◀──────────────────  Faults::record (種類ごとに数えるだけ)
//!                              ◀──────────────────  Faults::refuse (鳴らせなかったノートを数えるだけ。Renderer::fill から)
//! ```
//!
//! どちらも、待たず、確保せず、解放せず、書式化も I/O もしない (`tests.rs` と `audio_control` のテストが、
//! `assert_no_alloc` の中で呼んで確かめる。流れを開き直したあとのものも、止めるときのものも)。
//!
//! # 流れを止めるとき
//!
//! デバイスの層は、流れの取っ手を捨てても、コールバックをすぐ壊すとは限らない (cpal は、既定の出力を見張るスレッドが
//! 流れの最後の参照を持っていることがあり、そのあいだ、コールバックは呼ばれ続け、あとでそのスレッドが壊す)。
//! だから、「取っ手を捨てた」を「止まった」とは見なさない:
//!
//! 1. 制御側が、止めるよう頼む ([`Link::ask_to_stop`])。
//! 2. コールバックは、頼まれたあとの最初の呼び出しで、持っているもの (エンジン、計画の受け口) を制御側へ返し
//!    ([`aoto_engine::exchange::handback`])、止まったと答える。そのあとは、無音を書くだけ。コールバックが呼ばれないまま
//!    壊されるときは、壊されるとき ([`Renderer`] の `Drop`) に、同じことをする。
//! 3. 制御側は、答えを確かめてから ([`Link::stopped`])、返ってきたものを自分で解放し ([`Returned::reclaim`])、
//!    再生位置を読む。次の流れを開くのは、そのあと。
//!
//! 答えたあとのコールバックは、何も持っていない: デバイスの層が、いつ・どのスレッドで壊しても、そこでは確保も解放も
//! 起きない (制御側が [`Link`] と [`Returned`] を、デバイスの層が手放すまで持っておく)。
//!
//! 流れ 1 つにつき、受け渡しの対 (`exchange`)・エンジン・[`Link`] を 1 組作る。流れを止めたら、どれも使い回さない
//! (`aoto_engine::exchange` の先頭のコメント「終わるとき」)。

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use aoto_core::{BeatPosition, Beats, SampleFrame};
use aoto_engine::exchange::{handback, Giver, Receiver, Taker};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

/// 1 回の render に渡す最大フレーム数 (作業用バッファの大きさ)。
pub const MAX_BLOCK_FRAMES: usize = 4096;

/// 時計がまだない (拍が決まっていない) ことを表す、[`Position`] の拍の値。
const NO_CLOCK: u64 = u64::MAX;

/// 再生位置。音声スレッドがコールバックのたびに書き、制御側が、流れが止まったと確かめたあとで読む
/// (止まったあとは、もう書かれない)。
#[derive(Debug)]
struct Position {
    /// 次のブロックの先頭のフレーム。
    frame: AtomicU64,
    /// 次のブロックの先頭の拍 (tick)。エンジンの時計がまだなければ [`NO_CLOCK`]。
    ticks: AtomicU64,
    /// 次のブロックの先頭の拍の、tick に満たない端数 ([`BeatPosition::fraction`])。
    fraction: AtomicU64,
}

/// 読み出した再生位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Located {
    pub frame: SampleFrame,
    /// 拍 (tick に満たない端数まで)。これより前の拍のイベントは、もう起きている。
    /// エンジンがまだ 1 度も鳴らしていなければ `None` (拍は、鳴らし始めるときのテンポで、頭から数える)。
    pub position: Option<BeatPosition>,
}

impl Position {
    fn at(located: Located) -> Self {
        let position = located.position;
        Self {
            frame: AtomicU64::new(located.frame.get()),
            ticks: AtomicU64::new(position.map_or(NO_CLOCK, |position| position.beats().ticks())),
            fraction: AtomicU64::new(position.map_or(0, BeatPosition::fraction)),
        }
    }

    /// 音声スレッドが書く。待たず、確保しない。
    fn store(&self, located: Located) {
        let position = located.position;
        self.frame.store(located.frame.get(), Ordering::Release);
        self.fraction.store(
            position.map_or(0, BeatPosition::fraction),
            Ordering::Release,
        );
        self.ticks.store(
            position.map_or(NO_CLOCK, |position| position.beats().ticks()),
            Ordering::Release,
        );
    }

    fn read(&self) -> Located {
        let ticks = self.ticks.load(Ordering::Acquire);
        let fraction = self.fraction.load(Ordering::Acquire);
        Located {
            frame: SampleFrame::new(self.frame.load(Ordering::Acquire)),
            position: (ticks != NO_CLOCK)
                .then(|| BeatPosition::new(Beats::from_ticks(ticks), fraction)),
        }
    }
}

/// 流れ 1 つの、制御側と音声デバイスのスレッドが分け合うもの: 知らせ、再生位置、止める合図と、その答え。
/// どれも、数を読み書きするだけ (待たない)。
#[derive(Debug)]
pub struct Link {
    /// 流れから届いた知らせ。エラーのコールバックが数え、制御側が刻みで読む。
    pub faults: Faults,
    position: Position,
    /// 画面に見せる再生位置: 次のブロックの先頭の拍 (tick)。まだ決まっていなければ [`NO_CLOCK`]。
    /// 数 1 つなので、流れが動いている最中に読んでも、書きかけを読むことがない。
    heard: AtomicU64,
    /// 曲が動いているか。
    rolling: AtomicBool,
    /// 数えているカウントインの残り (tick)。数えていなければ [`NO_CLOCK`]。
    count_in_left: AtomicU64,
    /// 制御側が、止めるよう頼んだ。
    asked_to_stop: AtomicBool,
    /// コールバックが、持っていたものを返した: もう鳴らさず、位置も書かない。
    stopped: AtomicBool,
}

impl Link {
    /// `located` から鳴らし始める流れのもの。
    #[must_use]
    pub fn at(located: Located) -> Self {
        Self {
            faults: Faults::default(),
            position: Position::at(located),
            heard: AtomicU64::new(
                located
                    .position
                    .map_or(NO_CLOCK, |position| position.beats().ticks()),
            ),
            rolling: AtomicBool::new(false),
            count_in_left: AtomicU64::new(NO_CLOCK),
            asked_to_stop: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        }
    }

    /// 最後に書かれた再生位置。[`stopped`](Self::stopped) を確かめたあとで読めば、止まった位置
    /// (確かめる前は、コールバックが書いている最中かもしれない)。
    #[must_use]
    pub fn position(&self) -> Located {
        self.position.read()
    }

    /// 音声スレッドが最後に書いた、画面に見せる再生位置: 拍 (tick 未満は切り捨て)、曲が動いているか、
    /// 数えているカウントインの残り。位置がまだ決まっていなければ `None`。流れが動いている最中に読んでよい (待たない)。
    /// 3 つの数は別々に読むので、コールバックの前後のものが混ざることがある (画面が次の答えで直す、1 ブロックぶんのずれ)。
    #[must_use]
    pub fn heard(&self) -> Option<(Beats, bool, Option<Beats>)> {
        let ticks = self.heard.load(Ordering::Acquire);
        let rolling = self.rolling.load(Ordering::Acquire);
        let left = self.count_in_left.load(Ordering::Acquire);
        (ticks != NO_CLOCK).then(|| {
            (
                Beats::from_ticks(ticks),
                rolling,
                (left != NO_CLOCK).then(|| Beats::from_ticks(left)),
            )
        })
    }

    /// 止めるよう頼む (制御側)。コールバックは、次の呼び出しで、持っているものを返して答える。
    pub fn ask_to_stop(&self) {
        self.asked_to_stop.store(true, Ordering::Release);
    }

    /// コールバックが、止まったと答えたか: 持っていたものを返し終え、もう鳴らさず、位置も書かない。
    /// コールバックが 1 度も呼ばれないまま壊されたときも、真になる。
    #[must_use]
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

/// コールバックが持っているもののうち、解放に手間のかかるもの。流れを止めるとき、制御側へ返す。
struct Core {
    receiver: Receiver<RenderPlan>,
    engine: Engine,
    /// エンジンが書くステレオの作業用バッファ ([`MAX_BLOCK_FRAMES`] ぶん)。
    stereo: Vec<f32>,
}

/// コールバックが返してくるものの、制御側の口。
pub struct Returned {
    taker: Taker<Core>,
}

impl Returned {
    /// 返ってきたもの (エンジンと、計画の受け口) を受け取って、ここ (呼んだスレッド) で解放する。受け口は、解放されるときに、
    /// 持っていた計画を帰りの列へ入れる (そのあとの `Sender::reclaim` が解放する)。まだ返ってきていなければ、何もしない。
    pub fn reclaim(&mut self) {
        drop(self.taker.take());
    }

    /// コールバックが、もう壊されたか。真なら、これを捨てるスレッドが、返す口の枠を解放する
    /// (偽のうちに捨てると、解放するのは、あとでコールバックを壊すスレッドになる)。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.taker.is_released()
    }
}

/// デバイスのデータのコールバックの中身。音声デバイスのスレッドで動く。
pub struct Renderer {
    /// 鳴らすのに使うもの。止まったと答えたあとは `None` (制御側へ返した)。
    core: Option<Core>,
    /// `core` を制御側へ返す口。
    back: Giver<Core>,
    /// デバイスのチャンネル数 (1 以上)。
    channels: usize,
    link: Arc<Link>,
    /// エンジンが数えた「鳴らせなかったノート」のうち、もう知らせたぶん。
    refused: u64,
}

impl Renderer {
    /// `sample_rate` Hz・`channels` チャンネルのデバイスのためのもの。`link` が指す位置から鳴らし始める。
    /// 確保は、ここ (制御側) で済ませる。返すのは、コールバックの中身と、それが止まるときに返してくるものの口。
    #[must_use]
    pub fn new(
        receiver: Receiver<RenderPlan>,
        sample_rate: u32,
        channels: usize,
        link: Arc<Link>,
    ) -> (Self, Returned) {
        let mut engine = Engine::new(sample_rate);
        let start = link.position();
        match start.position {
            Some(position) => engine.locate_beats(start.frame, position),
            None => engine.locate(start.frame),
        }
        let (back, taker) = handback();
        let renderer = Self {
            core: Some(Core {
                receiver,
                engine,
                stereo: vec![0.0; MAX_BLOCK_FRAMES * 2],
            }),
            back,
            channels: channels.max(1),
            link,
            refused: 0,
        };
        (renderer, Returned { taker })
    }

    /// 次のコールバックで鳴らす計画 (テスト用: デバイスを開かずに、届いたものを見る)。
    #[cfg(test)]
    pub fn latest(&mut self) -> Option<&RenderPlan> {
        self.core.as_mut()?.receiver.latest()
    }

    /// 持っているものを制御側へ返して、止まったと答える。待たず、確保せず、解放しない。2 度めからは、何もしない。
    fn retire(&mut self) {
        if let Some(core) = self.core.take() {
            // 返す口の枠は 1 つで、返すのは 1 度だけなので、必ず入る。入らなければ、持ち続けて、答えない。
            if let Err(core) = self.back.give(core) {
                self.core = Some(core);
                return;
            }
        }
        self.link.stopped.store(true, Ordering::Release);
    }

    /// `data` (デバイスのチャンネル数で interleaved) を、次のフレームで埋める。
    ///
    /// 届いているうちでいちばん新しい計画を借りて鳴らす。待たず、確保せず、解放しない (古い計画は制御側へ返る)。
    /// まだ計画が 1 つも届いていなければ無音。`data` が [`MAX_BLOCK_FRAMES`] より長ければ、分けて書く
    /// (エンジンの出力は、ブロックの切り方によらない)。終わりに、再生位置を [`Link`] に書く。
    /// エンジンが鳴らせなかったノート (横取りが続きすぎたとき) があれば、その数を [`Faults::refuse`] で知らせる。
    ///
    /// 止めるよう頼まれていたら ([`Link::ask_to_stop`])、持っているものを制御側へ返して、止まったと答え、無音を書く。
    /// そのあとの呼び出しも、無音を書くだけ。
    ///
    /// チャンネルの割り当て: 1 チャンネルなら左右の平均、2 チャンネル以上なら先頭の 2 つが左右で、残りは無音。
    pub fn fill(&mut self, data: &mut [f32]) {
        if self.link.asked_to_stop.load(Ordering::Acquire) {
            self.retire();
        }
        let Some(core) = &mut self.core else {
            data.fill(0.0);
            return;
        };
        let channels = self.channels;
        let plan = core.receiver.latest();
        for block in data.chunks_mut(MAX_BLOCK_FRAMES * channels) {
            let frames = block.len() / channels;
            // block は MAX_BLOCK_FRAMES 以下に切ってあるので、必ず取れる。
            let (Some(plan), Some(buf)) = (plan, core.stereo.get_mut(..frames * 2)) else {
                block.fill(0.0);
                continue;
            };
            core.engine.render(plan, buf);
            for (src, dst) in buf
                .as_chunks::<2>()
                .0
                .iter()
                .zip(block.chunks_exact_mut(channels))
            {
                for (c, sample) in dst.iter_mut().enumerate() {
                    *sample = if channels == 1 {
                        f32::midpoint(src[0], src[1])
                    } else {
                        src.get(c).copied().unwrap_or(0.0)
                    };
                }
            }
        }
        if let Some(plan) = plan {
            let position = core.engine.beat_position();
            self.link.position.store(Located {
                frame: core.engine.position(),
                position,
            });
            let ticks = position.map_or(NO_CLOCK, |position| position.beats().ticks());
            self.link.heard.store(ticks, Ordering::Release);
            self.link
                .rolling
                .store(core.engine.is_rolling(), Ordering::Release);
            let left = core.engine.counted().map_or(NO_CLOCK, |counted| {
                let whole = plan.transport().count_in;
                whole.checked_sub(counted).map_or(0, Beats::ticks)
            });
            self.link.count_in_left.store(left, Ordering::Release);
        }
        let refused = core.engine.census().rejected;
        if refused != self.refused {
            self.link.faults.refuse(refused.wrapping_sub(self.refused));
            self.refused = refused;
        }
    }
}

impl Drop for Renderer {
    /// コールバックが壊されるとき (デバイスの層が決めるスレッドで)。まだ返していなければ、持っているものを制御側へ返す:
    /// ここでは解放しない。
    fn drop(&mut self) {
        self.retire();
    }
}

/// 音声の流れから届く知らせの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// 処理が間に合わなかった。
    Xrun,
    /// デバイスがいなくなった。
    DeviceLost,
    /// 流れの設定が無効になった (デバイスのサンプルレートが外から変えられた)。開き直しが要る。
    ConfigChanged,
    /// システムの既定の出力が替わった (既定についていく流れにだけ届く)。
    DefaultChanged,
    /// OS が、音声デバイスを使うことを許可していない。
    PermissionDenied,
    /// そのほか。
    Other,
}

/// 数える枠の並び。
const FAULTS: [Fault; 6] = [
    Fault::Xrun,
    Fault::DeviceLost,
    Fault::ConfigChanged,
    Fault::DefaultChanged,
    Fault::PermissionDenied,
    Fault::Other,
];

/// 前に読んでからたまった知らせ: 種類ごとの、届いた数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Signals {
    pub xruns: u32,
    pub lost: u32,
    pub config_changed: u32,
    pub default_changed: u32,
    pub permission_denied: u32,
    pub other: u32,
    /// エンジンが鳴らせなかったノートの数 (1 ms のあいだに、1 つのトラックで、鳴っている発音の横取りが
    /// `VOICES_PER_TRACK` 回を超えて続いた)。
    pub refused: u64,
}

/// 音声の流れの知らせを、起きたスレッドでは数えるだけにして、あとで制御側が読むための置き場。
///
/// デバイスの層は、エラーのコールバックを音声デバイスのスレッドから呼ぶことがある (処理が間に合わなかった知らせ)。
/// そこで文を組み立てたり、流れを開き直したりすると、音声スレッドが止まる。だから、コールバックがするのは
/// 種類ごとの数を 1 つ足すことだけ。何をするかは、制御側の刻み (`audio_control::Controller::tick`) が決める。
#[derive(Debug, Default)]
pub struct Faults {
    /// [`FAULTS`] と同じ並びの、まだ読んでいない知らせの数。
    counts: [AtomicU32; FAULTS.len()],
    /// まだ読んでいない、鳴らせなかったノートの数。
    refused: AtomicU64,
}

impl Faults {
    /// エラーのコールバックの中身。待たず、確保せず、解放せず、書式化も I/O もしない。
    pub fn record(&self, fault: Fault) {
        let index = FAULTS.iter().position(|known| *known == fault);
        if let Some(count) = index.and_then(|index| self.counts.get(index)) {
            count.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// データのコールバックの中から: エンジンが、ノートを `count` 個鳴らせなかった。数えるだけ
    /// (待たず、確保せず、解放せず、書式化も I/O もしない)。
    pub fn refuse(&self, count: u64) {
        self.refused.fetch_add(count, Ordering::Relaxed);
    }

    /// 前に呼んでからたまった知らせ (制御側で呼ぶ)。読んだぶんは消えるので、同じ知らせを 2 度読むことはない。
    #[must_use]
    pub fn take(&self) -> Signals {
        let mut taken = [0u32; FAULTS.len()];
        for (slot, count) in taken.iter_mut().zip(&self.counts) {
            *slot = count.swap(0, Ordering::Relaxed);
        }
        let [xruns, lost, config_changed, default_changed, permission_denied, other] = taken;
        Signals {
            xruns,
            lost,
            config_changed,
            default_changed,
            permission_denied,
            other,
            refused: self.refused.swap(0, Ordering::Relaxed),
        }
    }
}
