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
//!  Link::progress ◀─────────────────────────────  進み具合を書く (当てた計画の印、位置、数えた拍: 1 組)
//!  Link::route ─────────────────────────────────▶ 次のコールバックから、左右を出す組 (数 1 つ)
//!  Link::ask_to_stop ───────────────────────────▶ 次のコールバックが、持っているものを返して、答える
//!  Returned::reclaim (エンジンと受け口を解放) ◀───  handback ── Link::stopped
//!                                               エラーのコールバック
//!  Faults::take (刻みで読む) ◀──────────────────  Faults::record (種類ごとに数えるだけ)
//!  Desk::begin / stop / release (録音) ─────────▶ 次のコールバックの頭で受け取る
//!  Desk::reclaim ◀──────────────────────────────  使い終わった録音の側を返す
//!  Desk::listen (入力を聞く) ───────────────────▶ 次のコールバックの頭で受け取る。通らなくなったら (Watch)、下げきってから返す (Desk::returned)
//!  Booth::play / stop (試し聞き) ───────────────▶ エンジンの出力のあとで足す (Stage::mix。曲のメーターには入らない)
//!  Booth::reclaim ◀─────────────────────────────  終わった試し聞きを返す
//!  Link::meters (読みたいときに) ◀────────────────  Engine::publish_meters (直近 0.4 秒の大きさ)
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
//!    続けるのに要るもの ([`Resume`]) を読む。次の流れを開くのは、そのあと。
//!
//! 答えたあとのコールバックは、何も持っていない: デバイスの層が、いつ・どのスレッドで壊しても、そこでは確保も解放も
//! 起きない (制御側が [`Link`] と [`Returned`] を、デバイスの層が手放すまで持っておく)。
//!
//! 流れ 1 つにつき、受け渡しの対 (`exchange`)・エンジン・[`Link`] を 1 組作る。流れを止めたら、どれも使い回さない
//! (`aoto_engine::exchange` の先頭のコメント「終わるとき」)。

use std::sync::atomic::{fence, AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use aoto_core::{BeatPosition, Beats, Generation, SampleFrame, SampleRate};
use aoto_engine::exchange::{handback, Giver, Receiver, Taker};
use aoto_engine::jot::{Jot, JotOrder};
use aoto_engine::larder::Larder;
use aoto_engine::launch::{Launches, LAUNCH_WORDS};
use aoto_engine::live::LiveEvent;
use aoto_engine::loudness::heard::Hop;
use aoto_engine::marks::PlayedMark;
use aoto_engine::meters::Board as MeterBoard;
use aoto_engine::monitor::Ear;
use aoto_engine::plan::{RenderPlan, Stamp};
use aoto_engine::preview::{preview, Booth, Stage};
use aoto_engine::record::{AskedAt, RecordOrder};
use aoto_engine::transport::{Applied, Resume};
use aoto_engine::{Engine, Play};
use aoto_ipc::ChannelPair;
use aoto_recording::{OutputSide, Speaker};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::consent::{Consent, Watch};
use crate::live::{Inbox, Moment, CAPACITY};
use crate::scroll::{Borrowed, Loan, Scroll};

/// 1 回の render に渡す最大フレーム数 (作業用バッファの大きさ)。
pub const MAX_BLOCK_FRAMES: usize = 4096;

/// 数えているカウントインがないことを表す、[`Progress`] の数。
const NONE: u64 = u64::MAX;

/// 音声スレッドが、コールバックの終わりに書く進み具合。どれも、同じコールバックの終わりのもの。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// 最後に当てた計画。これより新しい計画の中身は、まだ下の値に入っていない。
    pub adopted: Stamp,
    /// 次のエンジンが、ここから続けるのに要るもの (次のブロックの先頭の位置を含む)。
    pub resume: Resume,
    /// 曲が動いているか。
    pub rolling: bool,
    /// 数えているカウントインの残り。数えていなければ `None`。
    pub count_in_left: Option<Beats>,
    /// 再生を始めてから鳴らした秒 ([`Engine::played_seconds`])。
    pub played_seconds: f64,
    /// 弾いた鍵を書き取っている最中なら、`resume` の位置の、印の拍 ([`Engine::jotting_at`])。
    pub jotting: Option<Beats>,
}

/// [`Progress`] を数にしたもの: 位置などの [`HEAD`] 個と、起動の状態。
pub(crate) type Words = [u64; HEAD + LAUNCH_WORDS];

const HEAD: usize = 14;

impl Progress {
    fn to_words(self) -> Words {
        let Resume {
            frame,
            position,
            counted,
            document,
            applied,
            launches,
        } = self.resume;
        let head: [u64; HEAD] = [
            self.adopted.to_raw(),
            frame.get(),
            position.beats().ticks(),
            position.fraction(),
            counted.map_or(NONE, |counted| counted.beats().ticks()),
            counted.map_or(0, BeatPosition::fraction),
            document.get(),
            applied.starts,
            applied.seeks,
            applied.stops,
            u64::from(applied.playing) | u64::from(self.rolling) << 1,
            self.count_in_left.map_or(NONE, Beats::ticks),
            self.played_seconds.to_bits(),
            self.jotting.map_or(NONE, Beats::ticks),
        ];
        let mut words = [0; HEAD + LAUNCH_WORDS];
        for (place, word) in words
            .iter_mut()
            .zip(head.into_iter().chain(launches.to_words()))
        {
            *place = word;
        }
        words
    }

    fn from_words(words: &Words) -> Self {
        let [adopted, frame, ticks, fraction, counted, counted_fraction, document, starts, seeks, stops, flags, left, played, jotting, launches @ ..] =
            *words;
        let some = |ticks: u64| (ticks != NONE).then(|| Beats::from_ticks(ticks));
        Self {
            adopted: Stamp::from_raw(adopted),
            resume: Resume {
                frame: SampleFrame::new(frame),
                position: BeatPosition::new(Beats::from_ticks(ticks), fraction),
                counted: some(counted).map(|beats| BeatPosition::new(beats, counted_fraction)),
                document: Generation::from_raw(document),
                applied: Applied {
                    playing: flags & 1 != 0,
                    starts,
                    seeks,
                    stops,
                },
                launches: Launches::from_words(&launches),
            },
            rolling: flags & 2 != 0,
            count_in_left: some(left),
            played_seconds: f64::from_bits(played),
            jotting: some(jotting),
        }
    }
}

/// [`Progress`] の置き場: 書くのは音声スレッド 1 つ、読むのは制御側。
///
/// 書き始めに番号を奇数に、書き終わりに偶数にする。読む側は、読む前と後の番号が同じ偶数なら、1 組として受け取り、
/// 違えば読み直す: 別々のコールバックの数が混ざらない。書く側は、待たず、確保しない。
#[derive(Debug)]
pub(crate) struct Board {
    version: AtomicU64,
    words: [AtomicU64; HEAD + LAUNCH_WORDS],
}

impl Default for Board {
    fn default() -> Self {
        Self {
            version: AtomicU64::new(0),
            words: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
}

impl Board {
    /// 読み直す回数の上限 (書くのは数が数百個ぶんで、コールバックに 1 度なので、ふつうは 1 度で読める)。
    const TRIES: u32 = 10_000;

    pub(crate) fn write(&self, words: &Words) {
        let version = self.version.load(Ordering::Relaxed);
        self.version
            .store(version.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (place, word) in self.words.iter().zip(words) {
            place.store(*word, Ordering::Relaxed);
        }
        self.version
            .store(version.wrapping_add(2), Ordering::Release);
    }

    /// 最後に書かれた 1 組。まだ 1 度も書かれていなければ (か、書いている最中のまま、上限まで読み直しても終わらなければ) `None`。
    pub(crate) fn read(&self) -> Option<Words> {
        for _ in 0..Self::TRIES {
            let version = self.version.load(Ordering::Acquire);
            if version == 0 {
                return None;
            }
            let words = std::array::from_fn(|index| {
                self.words
                    .get(index)
                    .map_or(0, |word| word.load(Ordering::Relaxed))
            });
            fence(Ordering::Acquire);
            if version.is_multiple_of(2) && self.version.load(Ordering::Relaxed) == version {
                return Some(words);
            }
            std::hint::spin_loop();
        }
        None
    }
}

/// 流れ 1 つの、制御側と音声デバイスのスレッドが分け合うもの: 知らせ、進み具合、左右を出す組、止める合図と、その答え。
/// どれも、数を読み書きするだけ (待たない)。
#[derive(Debug)]
pub struct Link {
    /// 流れから届いた知らせ。エラーのコールバックが数え、制御側が刻みで読む。
    pub faults: Faults,
    /// メーター。コールバックのたびに書かれる。書くのは、この流れのエンジンだけ。読むのは、いつ・何度でもよい。
    pub meters: MeterBoard,
    /// どこから続けるか。`None` なら、文書をはじめから鳴らす。
    start: Option<Resume>,
    progress: Board,
    /// 左を出すチャンネルの、フレームの中での位置 ([`ChannelPair::offset`])。右は、その次。
    left: AtomicU16,
    /// 最後のコールバックのフレーム数。
    block: AtomicU32,
    /// 制御側が、止めるよう頼んだ。
    asked_to_stop: AtomicBool,
    /// コールバックが、持っていたものを返した: もう鳴らさず、位置も書かない。
    stopped: AtomicBool,
}

impl Link {
    /// `start` から続け、左右を `pair` に出す流れのもの。
    #[must_use]
    pub fn from(start: Option<&Resume>, pair: ChannelPair) -> Self {
        Self {
            faults: Faults::default(),
            meters: MeterBoard::default(),
            start: start.copied(),
            progress: Board::default(),
            left: AtomicU16::new(pair.offset()),
            block: AtomicU32::new(0),
            asked_to_stop: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        }
    }

    /// コールバックが最後に書いた進み具合。計画をまだ 1 つも当てていなければ `None`。
    /// 流れが動いている最中に読んでよい。[`stopped`](Self::stopped) を確かめたあとで読めば、止まったところ。
    #[must_use]
    pub fn progress(&self) -> Option<Progress> {
        self.progress.read().as_ref().map(Progress::from_words)
    }

    /// 最後のコールバックのフレーム数: 位置は、この粒でしか進まない。まだ 1 度も呼ばれていなければ 0。
    #[must_use]
    pub fn block_frames(&self) -> u32 {
        self.block.load(Ordering::Relaxed)
    }

    /// 左右を出す組を替える (制御側)。流れは止めない: 次のコールバックが、頭から新しい組に書く。
    pub fn route(&self, pair: ChannelPair) {
        self.left.store(pair.offset(), Ordering::Relaxed);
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

/// 録音について、制御側がコールバックに頼むこと。
enum Errand {
    Begin(RecordOrder, OutputSide),
    /// 次の境で終える。
    Stop,
    /// 録音は終わった: 持っていれば返す。
    Release,
    /// この番号が通るあいだ、入力の音を聞く。やめる頼みは、ない: 通らなくなったことは、自分で見る ([`Watch`])。
    Listen(Consent, Ear),
    /// 演奏の印を、この列に書く。終わりの印を書いたら、返す。
    Mark(AskedAt, Scroll<PlayedMark>),
    /// 演奏の印をやめて、列を返す。終わりの印は書かない。
    CancelMarking,
    /// 弾いた鍵の印を、この列に書く。終わりの印を書いたら、返す。
    Jot(JotOrder, Scroll<Jot>),
    /// 弾いた鍵の印を、終えるところで終える。
    StopJotting,
    /// 弾いた鍵の印をやめて、列を返す。終わりの印は書かない。
    CancelJotting,
}

/// 1 度の録音で送る頼みの数 (始める・終える・返す) と、1 度聞くあいだに送る数 (聞く)。終える・返すを送るのは、始めるを送った
/// 録音だけで、返ってくるまで、次の録音も、次に聞くのも始まらないので、列はあふれない。演奏の印も同じ: 返ってくるまで次は始めず、
/// 送るのは、多くて 2 つ (始める・やめる)。弾いた鍵の印は、多くて 3 つ (始める・終える・やめる)。
const ERRANDS: usize = 9;

/// 録音とモニターの、制御側の口。流れ 1 つに 1 つ。
pub struct Desk {
    errands: Producer<Errand>,
    sides: Consumer<OutputSide>,
    ears: Consumer<Ear>,
    marking: Loan<PlayedMark>,
    jotting: Loan<Jot>,
}

impl Desk {
    /// 演奏の印を頼む。前の列が返ってきていないか、送れなければ `false` (何も頼んでいない)。
    #[must_use]
    pub fn mark(&mut self, asked: AskedAt, scroll: Scroll<PlayedMark>) -> bool {
        let sent = self.marking.is_free() && self.errands.push(Errand::Mark(asked, scroll)).is_ok();
        if sent {
            self.marking.lend();
        }
        sent
    }

    pub fn cancel_marking(&mut self) {
        if self.marking.cancel() {
            let _ = self.errands.push(Errand::CancelMarking);
        }
    }

    /// 弾いた鍵の印を頼む。前の列が返ってきていないか、送れなければ `false` (何も頼んでいない)。
    #[must_use]
    pub fn jot(&mut self, order: JotOrder, scroll: Scroll<Jot>) -> bool {
        let sent = self.jotting.is_free() && self.errands.push(Errand::Jot(order, scroll)).is_ok();
        if sent {
            self.jotting.lend();
        }
        sent
    }

    /// 弾いた鍵の印を、終えるところで終える。終わりの印が届く。
    pub fn stop_jotting(&mut self) {
        if self.jotting.stop() {
            let _ = self.errands.push(Errand::StopJotting);
        }
    }

    pub fn cancel_jotting(&mut self) {
        if self.jotting.cancel() {
            let _ = self.errands.push(Errand::CancelJotting);
        }
    }

    /// 返ってきた印の列を、ここで解放する。
    pub fn reclaim_scrolls(&mut self) {
        self.marking.reclaim();
        self.jotting.reclaim();
    }

    /// 録音を頼む。
    ///
    /// # Errors
    ///
    /// 送れなければ、そのまま返す。
    pub fn begin(&mut self, order: RecordOrder, side: OutputSide) -> Result<(), OutputSide> {
        match self.errands.push(Errand::Begin(order, side)) {
            Err(rtrb::PushError::Full(Errand::Begin(_, side))) => Err(side),
            Err(rtrb::PushError::Full(_)) | Ok(()) => Ok(()),
        }
    }

    pub fn stop(&mut self) {
        let _ = self.errands.push(Errand::Stop);
    }

    pub fn release(&mut self) {
        let _ = self.errands.push(Errand::Release);
    }

    /// `consent` が通るあいだ、入力の音を聞くよう頼む。通らなくなったら、下げきって返ってくる ([`returned`](Self::returned))。
    ///
    /// # Errors
    ///
    /// 送れなければ、そのまま返す。
    pub fn listen(&mut self, consent: Consent, ear: Ear) -> Result<(), Box<Ear>> {
        match self.errands.push(Errand::Listen(consent, ear)) {
            Err(rtrb::PushError::Full(Errand::Listen(_, ear))) => Err(Box::new(ear)),
            Err(rtrb::PushError::Full(_)) | Ok(()) => Ok(()),
        }
    }

    /// 聞くのに使っていたものが返ってきていれば、受け取る。
    pub fn returned(&mut self) -> Option<Ear> {
        self.ears.pop().ok()
    }

    /// 返ってきたものを、ここで解放する。
    pub fn reclaim(&mut self) {
        while let Ok(side) = self.sides.pop() {
            drop(side);
        }
    }
}

/// 録音とモニターの、コールバックの側。
struct Tap {
    errands: Consumer<Errand>,
    side: Option<OutputSide>,
    back: Producer<OutputSide>,
    /// 聞いているもの。
    ear: Option<(Consent, Ear)>,
    /// いま通る番号。
    watch: Watch,
    ears: Producer<Ear>,
    /// 演奏の印を書く列。
    marks: Borrowed<PlayedMark>,
    /// 弾いた鍵の印を書く列。
    jots: Borrowed<Jot>,
}

impl Tap {
    /// 頼まれたことをする。計画を受け取ったあとで呼ぶ: 計画より先に送られた頼みは、必ずここで見える。
    fn obey(&mut self, engine: &mut Engine) {
        while let Ok(errand) = self.errands.peek() {
            // 前のものを返せていないうちは、受け取らない (ここでは解放できない)。
            let held = match errand {
                Errand::Begin(..) => self.side.is_some(),
                Errand::Listen(..) => self.ear.is_some(),
                Errand::Mark(..) => self.marks.is_held(),
                Errand::Jot(..) => self.jots.is_held(),
                Errand::Stop
                | Errand::Release
                | Errand::CancelMarking
                | Errand::StopJotting
                | Errand::CancelJotting => false,
            };
            if held {
                return;
            }
            match self.errands.pop() {
                Ok(Errand::Begin(order, side)) => {
                    engine.record(order);
                    self.side = Some(side);
                }
                Ok(Errand::Stop) => engine.stop_recording(),
                Ok(Errand::Release) => {
                    // 終わりの印が出ないまま終わった (入力が止まった、書けなかった) なら、エンジンはまだ録るつもりでいる。
                    engine.cancel_recording();
                    self.give_back();
                }
                Ok(Errand::Listen(consent, ear)) => self.ear = Some((consent, ear)),
                Ok(Errand::Mark(asked, scroll)) => {
                    engine.mark_played(asked);
                    self.marks.take(scroll);
                }
                Ok(Errand::CancelMarking) => {
                    engine.cancel_marking();
                    self.marks.give_back();
                }
                Ok(Errand::Jot(order, scroll)) => {
                    engine.jot_down(order);
                    self.jots.take(scroll);
                }
                Ok(Errand::StopJotting) => engine.stop_jotting(),
                Ok(Errand::CancelJotting) => {
                    engine.cancel_jotting();
                    self.jots.give_back();
                }
                Err(_) => return,
            }
        }
    }

    /// 聞いてよいかを、いま見る。よくなければ、下げ始める。
    fn mind(&mut self) {
        if let Some((_, ear)) = self.ear.as_mut().filter(|(it, _)| !self.watch.allows(*it)) {
            ear.leave();
        }
    }

    /// 聞き終えて、下がりきっていたら返す。
    fn let_go(&mut self) {
        if let Some((consent, ear)) = self.ear.take_if(|(_, ear)| ear.has_left()) {
            if let Err(rtrb::PushError::Full(ear)) = self.ears.push(ear) {
                self.ear = Some((consent, ear));
            }
        }
    }

    /// コールバックが止まったあと: 聞いていたか、まだ受け取っていなかったもの。
    fn into_ear(mut self) -> Option<Ear> {
        let mut held = self.ear.take().map(|(_, ear)| ear);
        while let Ok(errand) = self.errands.pop() {
            if let Errand::Listen(_, ear) = errand {
                held = Some(ear);
            }
        }
        held
    }

    /// 最後のブロックの印を、列に書く。終わったら返す。
    fn write_marks(&mut self, engine: &mut Engine) {
        // 列が足りなくて終えたときは、エンジンはまだ続けるつもりでいる。
        if self.marks.write(engine.played_marks()) {
            engine.cancel_marking();
        }
        if self.jots.write(engine.jots()) {
            engine.cancel_jotting();
        }
    }

    /// 持っていたものを返す。
    fn give_back(&mut self) {
        if let Some(side) = self.side.take() {
            if let Err(rtrb::PushError::Full(side)) = self.back.push(side) {
                self.side = Some(side);
            }
        }
    }

    /// 頼みと、返す枠を作る。
    fn new(watch: Watch) -> (Self, Desk) {
        let (errands, received) = RingBuffer::new(ERRANDS);
        let (back, sides) = RingBuffer::new(1);
        let (ears, left) = RingBuffer::new(1);
        let (marks, marking) = Borrowed::pair();
        let (jots, jotting) = Borrowed::pair();
        let tap = Self {
            errands: received,
            side: None,
            back,
            ear: None,
            watch,
            ears,
            marks,
            jots,
        };
        let desk = Desk {
            errands,
            sides,
            ears: left,
            marking,
            jotting,
        };
        (tap, desk)
    }
}

/// コールバックが持っているもののうち、解放に手間のかかるもの。流れを止めるとき、制御側へ返す。
struct Core {
    /// 測った大きさを渡す列。いっぱいなら捨てる: 番号が飛ぶので、読む側に分かる。
    hops: Producer<Hop>,
    receiver: Receiver<RenderPlan>,
    engine: Engine,
    /// エンジンが書くステレオの作業用バッファ ([`MAX_BLOCK_FRAMES`] ぶん)。
    stereo: Vec<f32>,
    /// 弾いた音の受け口。
    inbox: Inbox,
    /// 1 度のコールバックで鳴らす、弾いた音 (列の大きさと、すべてを離す 1 つぶん)。
    events: Vec<LiveEvent>,
    /// 録音とモニター。
    tap: Tap,
    /// 聞いている入力の音の、作業用バッファ ([`MAX_BLOCK_FRAMES`] ぶん)。
    heard: Vec<[f64; 2]>,
    /// 取り込む前に聞く音。
    stage: Stage,
    sample_rate: u32,
}

/// コールバックが返してくるものの、制御側の口。
pub struct Returned {
    taker: Taker<Core>,
    /// 録音の口。コールバックが止まって、持っていたものを引き取ったら `None`。
    desk: Option<Desk>,
    /// 試し聞きの口。同じく、引き取ったら `None`。
    booth: Option<Booth>,
    /// 鳴らしながら測った大きさの口。
    measured: Consumer<Hop>,
}

impl Returned {
    /// 届いている、100 ms ごとの大きさ (古い順)。読んだものは、列から消える。
    pub fn measured(&mut self) -> impl Iterator<Item = Hop> + '_ {
        std::iter::from_fn(|| self.measured.pop().ok())
    }

    /// 返ってきたもの (エンジンと、計画の受け口) を受け取って、ここ (呼んだスレッド) で解放する。受け口は、解放されるときに、
    /// 持っていた計画を帰りの列へ入れる (そのあとの `Sender::reclaim` が解放する)。まだ返ってきていなければ、何もしない。
    ///
    /// 入力を聞くのに使っていたものは、解放せずに返す: 入力のコールバックが壊れるまで、持っていてもらう。
    #[must_use]
    pub fn reclaim(&mut self) -> Option<Ear> {
        let core = self.taker.take()?;
        let left = self.desk.as_mut().and_then(Desk::returned);
        let held = core.tap.into_ear();
        // 受け取られなかった頼みは、列と一緒に、ここで解放する。
        (self.desk, self.booth) = (None, None);
        held.or(left)
    }

    /// 録音の口。
    pub const fn desk(&mut self) -> Option<&mut Desk> {
        self.desk.as_mut()
    }

    /// 試し聞きの口。
    pub const fn booth(&mut self) -> Option<&mut Booth> {
        self.booth.as_mut()
    }

    /// コールバックが、もう壊されたか。真なら、これを捨てるスレッドが、返す口の枠を解放する
    /// (偽のうちに捨てると、解放するのは、あとでコールバックを壊すスレッドになる)。
    #[must_use]
    pub fn is_released(&self) -> bool {
        self.taker.is_released()
    }
}

/// 測った大きさの列の長さ (100 ms ごとに 1 つ。約 100 秒ぶん)。制御側は、刻みのたびに空ける。
const HOPS: usize = 1_024;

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
    /// 同じく、有限でない値を消したフレームの数。
    broken: u64,
}

impl Renderer {
    /// `sample_rate` Hz・`channels` チャンネルのデバイスのためのもの。`link` が指すところから続ける。
    /// 確保は、ここ (制御側) で済ませる。返すのは、コールバックの中身と、それが止まるときに返してくるものの口。
    #[must_use]
    pub fn new(
        receiver: Receiver<RenderPlan>,
        inbox: Inbox,
        sample_rate: u32,
        channels: usize,
        link: Arc<Link>,
        watch: Watch,
    ) -> (Self, Returned) {
        let mut engine = Engine::playing(sample_rate, Play::Song).with_loudness();
        if let Some(start) = &link.start {
            engine.resume(start);
        }
        let (back, taker) = handback();
        let (tap, desk) = Tap::new(watch);
        let (booth, stage) = preview(SampleRate::clamped(sample_rate));
        let (hops, measured) = RingBuffer::new(HOPS);
        let renderer = Self {
            core: Some(Core {
                hops,
                receiver,
                engine,
                stereo: vec![0.0; MAX_BLOCK_FRAMES * 2],
                inbox,
                events: Vec::with_capacity(CAPACITY + 1),
                tap,
                heard: vec![[0.0; 2]; MAX_BLOCK_FRAMES],
                stage,
                sample_rate,
            }),
            back,
            channels: channels.max(1),
            link,
            refused: 0,
            broken: 0,
        };
        let returned = Returned {
            taker,
            desk: Some(desk),
            booth: Some(booth),
            measured,
        };
        (renderer, returned)
    }

    /// 少しずつ読む音の塊を、`larder` から借りて鳴らす。流れを開く前に呼ぶ。
    #[must_use]
    pub fn stocked(mut self, larder: Larder) -> Self {
        if let Some(core) = &mut self.core {
            core.engine.stock(larder);
        }
        self
    }

    /// 次のコールバックで鳴らす計画 (テスト用: デバイスを開かずに、届いたものを見る)。
    #[cfg(test)]
    pub fn latest(&mut self) -> Option<&RenderPlan> {
        self.core.as_mut()?.receiver.latest()
    }

    /// エンジンが、まだ録るつもりでいるか。
    #[cfg(test)]
    pub fn is_recording(&self) -> bool {
        (self.core.as_ref()).is_some_and(|core| core.engine.is_recording())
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
    /// (エンジンの出力は、ブロックの切り方によらない)。終わりに、進み具合 ([`Progress`]) を [`Link`] に書く。
    /// エンジンが鳴らせなかったノート (横取りが続きすぎたとき) があれば、その数を [`Faults::refuse`] で知らせる。
    ///
    /// 止めるよう頼まれていたら ([`Link::ask_to_stop`])、持っているものを制御側へ返して、止まったと答え、無音を書く。
    /// そのあとの呼び出しも、無音を書くだけ。
    ///
    /// チャンネルの割り当て: 1 チャンネルなら左右の平均。2 チャンネル以上なら、選んである組 ([`Link::route`]) が左右で、
    /// 残りは無音 (0.0)。組は、呼ばれるたびに頭で 1 度だけ読む: 1 度の呼び出しの途中では替わらない。
    ///
    /// 弾いた音は、`moment` (いまのホストの時計) から、届いた間隔のまま並べる ([`crate::live`])。`None` なら、すべて頭で鳴らす。
    ///
    /// 試し聞き ([`Stage`]) は、エンジンの出力のあとで足す: 曲の音も、曲のメーターも、変えない。鳴らしていなければ、1 ビットも触らない。
    ///
    /// `speaker` は、`data` の頭がスピーカーから出る時刻。録音しているときだけ使う: 録った音が曲のどこかを、これで決める。
    /// 録音していなければ、録音のためにすることは、頼みの列を 1 度のぞくことだけ。
    pub fn fill(&mut self, data: &mut [f32], moment: Option<Moment>, speaker: Option<Speaker>) {
        if self.link.asked_to_stop.load(Ordering::Acquire) {
            self.retire();
        }
        data.fill(0.0);
        let Some(core) = &mut self.core else {
            return;
        };
        let channels = self.channels;
        let left = usize::from(self.link.left.load(Ordering::Relaxed));
        let whole = u32::try_from(data.len() / channels).unwrap_or(u32::MAX);
        self.link.block.store(whole, Ordering::Relaxed);
        let plan = core.receiver.latest();
        core.tap.obey(&mut core.engine);
        core.tap.mind();
        // 弾いた音は、ここで 1 度だけ受け取る。計画がなければ鳴らせないので、列に残しておく。
        core.events.clear();
        if plan.is_some() {
            let frames = data.len() / channels;
            core.inbox
                .collect(moment, core.sample_rate, frames, &mut core.events);
        }
        core.engine.hear_at(moment.map(|moment| moment.output));
        if let (Some(_), Some((_, ear))) = (plan, &mut core.tap.ear) {
            ear.begin(data.len() / channels, speaker.map(Speaker::nanos));
        }
        let mut live = &mut core.events[..];
        let mut start = 0;
        for block in data.chunks_mut(MAX_BLOCK_FRAMES * channels) {
            let frames = block.len() / channels;
            // block は MAX_BLOCK_FRAMES 以下に切ってあるので、必ず取れる。
            let (Some(plan), Some(buf)) = (plan, core.stereo.get_mut(..frames * 2)) else {
                continue;
            };
            // このブロックで起きるぶんを切り出し、位置をブロックの頭からに直す。
            let count = live.partition_point(|event| event.offset < start + frames);
            let (events, later) = std::mem::take(&mut live).split_at_mut(count);
            for event in &mut *events {
                event.offset -= start;
            }
            live = later;
            if let (Some(side), Some(speaker)) = (&mut core.tap.side, speaker) {
                let position = core.engine.beat_position();
                side.clock(
                    core.engine.position().get(),
                    speaker.later(start, core.sample_rate),
                    position.map_or(Beats::ZERO, BeatPosition::beats),
                );
            }
            start += frames;
            // 聞くのは、頼まれた文書を鳴らしているあいだだけ: 別の文書に替わったコールバックから、1 フレームも出さない。
            let heard = match (&mut core.tap.ear, core.heard.get_mut(..frames)) {
                (Some((consent, ear)), Some(heard)) => {
                    ear.read(heard);
                    (consent.document() == plan.generation()).then_some(&*heard)
                }
                _ => None,
            };
            // 試し聞きが待つ境界は、エンジンが知っている。来たら、そのフレームから足す。
            let awaited = core.stage.awaits(plan.generation());
            core.engine.listen_for(awaited);
            if let Some(grid) = awaited {
                core.stage.expect(core.engine.boundary_ahead(plan, grid));
            }
            (core.engine).render_heard(plan, events, heard.unwrap_or_default(), buf);
            if let Some(reached) = core.engine.reached() {
                core.stage.reach(reached.offset);
            }
            for hop in core.engine.loudness_hops() {
                // 捨てても、解放するものはない。
                let _ = core.hops.push(*hop);
            }
            core.stage.mix(plan.generation(), buf);
            if let Some(side) = &mut core.tap.side {
                for edge in core.engine.record_edges() {
                    side.edge(edge);
                }
            }
            core.tap.write_marks(&mut core.engine);
            for (src, dst) in buf
                .as_chunks::<2>()
                .0
                .iter()
                .zip(block.chunks_exact_mut(channels))
            {
                if let [mono] = dst {
                    *mono = f32::midpoint(src[0], src[1]);
                } else if let Some(pair) = dst.get_mut(left..left + 2) {
                    pair.copy_from_slice(src);
                }
            }
        }
        core.tap.let_go();
        if let (Some(plan), Some(adopted), Some(resume)) =
            (plan, core.engine.adopted(), core.engine.resume_point())
        {
            let progress = Progress {
                adopted,
                resume,
                rolling: core.engine.is_rolling(),
                count_in_left: core.engine.count_in_left(plan),
                played_seconds: core.engine.played_seconds(),
                jotting: core.engine.jotting_at(),
            };
            self.link.progress.write(&progress.to_words());
        }
        if plan.is_some() {
            core.engine.publish_meters(&self.link.meters);
        }
        let refused = core.engine.census().rejected;
        if refused != self.refused {
            self.link.faults.refuse(refused.wrapping_sub(self.refused));
            self.refused = refused;
        }
        let broken = core.engine.broken();
        if broken != self.broken {
            self.link.faults.mend(broken.wrapping_sub(self.broken));
            self.broken = broken;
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
    /// エンジンが、有限でない値を 0 にしたフレームの数 ([`aoto_engine::Engine::broken`])。
    pub broken: u64,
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
    /// まだ読んでいない、有限でない値を消したフレームの数。
    broken: AtomicU64,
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

    /// データのコールバックの中から: エンジンが、有限でない値を `frames` フレームで 0 にした。[`Self::refuse`] と同じに、数えるだけ。
    pub fn mend(&self, frames: u64) {
        self.broken.fetch_add(frames, Ordering::Relaxed);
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
            broken: self.broken.swap(0, Ordering::Relaxed),
        }
    }
}
