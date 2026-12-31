//! 入力: 開いて、届いたものを録音とモニターに渡して、閉じる。デバイスの側だけ。
//!
//! ```text
//!  Inputs::start ── 開いていなければ、開き始める (待たない)   入力のコールバック  Listener::fill ─┬▶ InputSide (録音)
//!  Inputs::tend  ── 入力が届いた ─▶ Desk::begin ──────────▶ 出力のコールバック  OutputSide      └▶ Feed (モニター)
//!                ├─ 聞きたい ─▶ 開く ─▶ Desk::listen ─────▶ 出力のコールバック  Ear ◀────────────── 列
//!                └─ 入力の知らせ ─▶ Line::input_closed   (`audio.rs`)
//!  Inputs::end   ── 録音の側を返してもらうか、聞いていなければ入力ごと閉じる。コールバックが手放すまで、残りを持っておく
//! ```
//!
//! - **録音がどこまで進んだかは、ここでは決めない** (決めるのは `aoto_app` の録音。持ち主は 1 つ)。ここが知っているのは、
//!   入力を開いたか、エンジンに頼んだか、だけ。何が起きても、することは、録音の口 ([`Line`]) に「入力が止まった」
//!   「出力が止まった」と言うことだけ。
//! - **入力の流れは 1 つまで。録音とモニターで分け合う。** 前の入力の残りを両方のコールバックが手放すまで、次は開かない。
//!   聞きながら録り始めても、録り終えても、入力は開き直さない: 聞こえている音は途切れない。
//! - **録る音は、聞いていても変わらない。** 録音には、デバイスが渡したビットをそのまま渡す。モニターは、その写しを別の列で運ぶ。
//! - **入力が届いてから、エンジンに頼む。** OS がマイクを使ってよいかを尋ねているあいだに、曲の頭が過ぎてしまわないように。
//! - **開くのは、録音を頼まれたときと、聞くよう頼まれたときだけ。** 一覧を調べても、設定を選んでも、聞くことにしてある曲を
//!   開いても、入力は開かない (許可も求めない)。聞くよう頼まれたかを覚えているのは `audio_control::Controller`。

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use aoto_app::{Document, InputEnd};
use aoto_core::{Generation, Grid, PunchWindow, TakeEnd};
use aoto_engine::meters::{Board, Follower, Gauge, Level, Missing, Reading};
use aoto_engine::monitor::{monitor, Dial, Ear, Feed, Shape};
use aoto_engine::record::RecordOrder;
use aoto_ipc::{
    AudioFailure, AudioRefusal, AudioRefusalReason, DeviceChoice, InputDevice, InputSettings,
};
use aoto_recording::{
    record, Format, Husk, InputSide, Line, Microphone, OutputSide, Pick, Reel, Stage,
};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::audio::{Desk, Faults};
use crate::audio_devices::{Backend, OpenError};
use crate::consent::{Consent, Consents};

/// OS がマイクを使わせていないときに、することを言う文。
const ALLOW: &str =
    "allow aoto in System Settings > Privacy & Security > Microphone, then record again";

fn refusal(reason: AudioRefusalReason, message: String) -> AudioRefusal {
    AudioRefusal { reason, message }
}

/// 開く入力の流れ。レートとチャンネル数は、いつもデバイスのいまのもの (録るために、デバイスの設定を変えない)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputConfig {
    pub device: String,
    pub sample_rate: u32,
    pub channels: u16,
}

/// 入力の流れ 1 つの、制御側と、開くスレッドと、コールバックが分け合うもの。
#[derive(Debug, Default)]
pub struct InputLink {
    /// 流れから届いた知らせ (出力の [`crate::audio::Link`] と同じ)。
    pub faults: Faults,
    /// 1 度でも届いたか。
    heard: AtomicBool,
    /// 音が届き始めた録音の数。
    begun: AtomicU32,
    /// ここより前の番号の録音の側は、返す。書くのは制御側だけで、戻さない: 受け取るのと頼むのが行き違っても、失われない。
    release: AtomicU32,
    /// 開いた結果。決めるのは、開くスレッドだけで、1 度だけ ([`Opening`])。
    opened: OnceLock<Result<(), OpenError>>,
    /// 録るチャンネルに届いている音の大きさ。書くのは、入力のコールバックだけ。
    level: Board,
}

/// 入力を開いている人の持ち物。結果を言わずに捨てても (スレッドを作れない・中で壊れた)、開けなかったと決まる: 録音は、
/// 結果が決まるまで終わらないので、決めずにいなくなることができない。
pub struct Opening(Arc<InputLink>);

impl Opening {
    pub const fn new(link: Arc<InputLink>) -> Self {
        Self(link)
    }

    pub fn settle(self, opened: Result<(), OpenError>) {
        let _ = self.0.opened.set(opened);
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        // もう決まっていれば、何もしない。
        let _ = self.0.opened.set(Err(OpenError::new(
            AudioFailure::OpenFailed,
            "it stopped before it said why",
        )));
    }
}

/// 入力のコールバックの中身。待たず、確保せず、解放しない。壊されるときも同じ (置き場は、[`Inputs`] が持っている)。
pub struct Listener {
    side: Option<InputSide>,
    /// `side` の番号。
    number: u32,
    /// 途中から始まる録音の側が届く列と、終わった録音の側を返す列。
    sides: Consumer<InputSide>,
    back: Producer<InputSide>,
    feed: Feed,
    link: Arc<InputLink>,
    scale: Scale,
}

/// 届いたもののうち、録るチャンネルだけを測る。
struct Scale {
    gauge: Gauge,
    channels: usize,
    pick: Pick,
    document: Generation,
}

/// 1 度に並べ直して測るフレーム数。置き場はスタックにあり、確保しない。
const MEASURED_AT_ONCE: usize = 256;

impl Scale {
    fn measure(&mut self, data: &[f32], board: &Board) {
        let first = usize::from(self.pick.first);
        let stereo = self.pick.count > 1;
        let mut frames = [[0.0f32; 2]; MEASURED_AT_ONCE];
        for part in data.chunks(self.channels.max(1) * MEASURED_AT_ONCE) {
            let mut count = 0;
            for (frame, sound) in frames
                .iter_mut()
                .zip(part.chunks_exact(self.channels.max(1)))
            {
                let side = |place: usize| sound.get(place).copied().unwrap_or(0.0);
                *frame = [side(first), if stereo { side(first + 1) } else { 0.0 }];
                count += 1;
            }
            self.gauge.measure(frames.get(..count).unwrap_or_default());
        }
        self.gauge.publish(board, self.document);
    }
}

impl Listener {
    /// 途中から始まる録音の側が届いていれば、受け取る。
    fn take_in(&mut self) {
        if self.side.is_none() {
            if let Ok(side) = self.sides.pop() {
                self.side = Some(side);
                self.number = self.link.begun.fetch_add(1, Ordering::Release) + 1;
            }
        }
    }

    /// 持っている録音の側が、もう終わったものなら、返す。
    fn hand_back(&mut self) {
        if self.number < self.link.release.load(Ordering::Acquire) {
            if let Some(side) = self.side.take() {
                // 枠は 1 つで、前のものを受け取るまで、次の録音は始まらないので、必ず入る。入らなければ、次に返す。
                if let Err(rtrb::PushError::Full(side)) = self.back.push(side) {
                    self.side = Some(side);
                }
            }
        }
    }

    /// デバイスが渡してきた `data` (デバイスのチャンネル数で interleaved)。`at` は、その頭がマイクに届いた時刻。
    pub fn fill(&mut self, data: &[f32], at: Microphone) {
        self.take_in();
        self.hand_back();
        if let Some(side) = &mut self.side {
            side.fill(data, at);
        }
        self.feed.fill(data, at.nanos());
        self.scale.measure(data, &self.link.level);
        self.link.heard.store(true, Ordering::Release);
    }
}

/// 開いた (か、開いている途中の) 入力の取っ手。捨てると、閉じるよう頼んだことになる。
pub trait InputStream: Send {}

/// `settings` の入力を、いまの一覧 `devices` から選ぶ。
///
/// # Errors
///
/// 入力デバイスがない、選んだものがつながっていない、選んだチャンネルがない、ずらしが大きすぎる。
pub fn resolve(
    settings: &InputSettings,
    devices: &[InputDevice],
) -> Result<InputConfig, AudioRefusal> {
    check_offset(settings)?;
    let device = match &settings.device {
        DeviceChoice::Default => {
            devices
                .iter()
                .find(|device| device.is_default)
                .ok_or_else(|| {
                    refusal(
                AudioRefusalReason::NoDevice,
                "there is no default input device: connect a microphone or an audio interface"
                    .to_owned(),
            )
                })?
        }
        DeviceChoice::Id(id) => {
            devices
                .iter()
                .find(|device| device.id == *id)
                .ok_or_else(|| {
                    refusal(
                        AudioRefusalReason::UnknownDevice,
                        format!(
                    "there is no input device \"{id}\" (it may have been unplugged): list the \
                     devices again with audio-devices"
                ),
                    )
                })?
        }
    };
    if !settings.channels.is_on(device.channels) {
        return Err(refusal(
            AudioRefusalReason::UnsupportedInput,
            format!(
                "\"{}\" has no input {} (it has {} input channels): choose with --input-channels",
                device.name, settings.channels, device.channels
            ),
        ));
    }
    Ok(InputConfig {
        device: device.id.clone(),
        sample_rate: device.sample_rate,
        channels: device.channels,
    })
}

/// ずらしが、上限に収まっているか。
///
/// # Errors
///
/// 超えているとき。
pub fn check_offset(settings: &InputSettings) -> Result<(), AudioRefusal> {
    let most = InputSettings::MAX_OFFSET_FRAMES;
    if (-most..=most).contains(&settings.offset_frames) {
        return Ok(());
    }
    Err(refusal(
        AudioRefusalReason::BadOffset,
        format!(
            "a recording offset is between -{most} and {most} frames, not {}",
            settings.offset_frames
        ),
    ))
}

/// 開けなかった理由を、断りにする。
fn refused(error: &OpenError) -> AudioRefusal {
    let OpenError { failure, detail } = error;
    match failure {
        AudioFailure::PermissionDenied => refusal(
            AudioRefusalReason::PermissionDenied,
            format!("macOS does not let aoto use the microphone ({detail}): {ALLOW}"),
        ),
        AudioFailure::DeviceLost => refusal(
            AudioRefusalReason::InputLost,
            format!("the input device went away before it opened ({detail})"),
        ),
        _ => refusal(
            AudioRefusalReason::OpenFailed,
            format!("the input did not open ({detail})"),
        ),
    }
}

/// `document` の録音を、いつ始めて、いつ終えるか。
///
/// 曲が動いていれば、起動と同じ境界で始める。動いていなければ、動き出した最初のフレームから
/// (カウントインのあいだも、曲はまだ動いていない)。
pub(crate) fn order(document: &Document, rolling: bool) -> RecordOrder {
    let session = document.session();
    let project = session.project();
    let state = session.runtime().transport();
    let grid = project.launch.quantize.grid();
    RecordOrder {
        document: document.generation(),
        starts: state.starts(),
        seeks: state.seeks(),
        stops: state.stops(),
        start: if rolling { grid } else { Grid::None },
        stop: grid,
        punch: PunchWindow::of(&project.transport).map(PunchWindow::range),
    }
}

/// 開いている入力を使っている録音。
struct Take {
    line: Line,
    /// 録音を頼まれた文書。
    document: Generation,
    /// 出力のコールバックに渡すもの。渡したら `None`。
    side: Option<OutputSide>,
    /// `side` を、いま動いている出力に渡した。渡していなければ、終えることも、返すことも頼まない。
    sent: bool,
    /// 終えるよう頼まれた。
    stopping: bool,
    /// 入力を使えなかった理由。最初のもの。
    trouble: Option<AudioRefusal>,
    /// 録っているあいだに流れが知らせた、取りこぼしの回数。
    xruns: u32,
    /// 何も届かないうちに、間違いを知らせた。
    ailing: bool,
    /// この録音の音が届いたとき、[`InputLink::begun`] がなっている数。
    number: u32,
}

/// 聞くのに使うものが、いまどこにあるか。
enum Hearing {
    /// 手もと。
    Here(Box<Ear>),
    /// 出力のコールバック。この番号が通らなくなったか、入力がなくなったら、下げきって返ってくる。頼まなくてよい。
    There(Consent),
}

impl Hearing {
    /// 入力のコールバックが、もう壊れて、手もとにあるか。
    fn is_released(&self, dial: &Dial) -> bool {
        matches!(self, Self::Here(ear) if ear.is_released(dial))
    }
}

/// 開いたときの、設定と、それで決まったもの。
#[derive(Debug, Clone)]
struct Tuned {
    settings: InputSettings,
    config: InputConfig,
    output_rate: u32,
    document: Generation,
}

impl Tuned {
    const fn pick(&self) -> Pick {
        Pick {
            first: self.settings.channels.offset(),
            count: self.settings.channels.count(),
        }
    }

    /// 開いたままで、`wish` に使えるか。設定だけを比べる: デバイスの一覧は調べない (既定の入力が替わっても、いま聞こえて
    /// いるデバイスのまま)。ずらしは、録音ごとに見る。
    fn suits(&self, wish: Wish<'_>) -> bool {
        self.settings.device == wish.settings.device
            && self.settings.channels == wish.settings.channels
            && self.output_rate == wish.output_rate
            && self.document == wish.document
    }
}

/// 開いた (か、開いている途中の) 入力。
struct Intake {
    /// 捨てると、閉じるよう頼んだことになる。閉じたら `None`。
    stream: Option<Box<dyn InputStream>>,
    link: Arc<InputLink>,
    tuned: Tuned,
    take: Option<Take>,
    /// これまでに録音に渡した数。
    takes: u32,
    sides: Producer<InputSide>,
    back: Consumer<InputSide>,
    /// 終わった録音の残り。入力のコールバックが手放すまで。
    husk: Option<Husk>,
    hearing: Hearing,
    dial: Dial,
    /// 出力の流れが替わった: 聞くのには、もう使えない。
    stale: bool,
    /// [`InputLink::level`] を読み続ける人。
    meter: Follower,
}

impl Intake {
    /// 入力から届いた知らせを読む。使えなくなっていたら、閉じて、録音に言い、聞くよう頼まれたことも消す。知らせは読むと
    /// なくなるので、消すのは、読んだここ: 誰が先に気づいても、頼み直されるまで開かない。
    fn check(&mut self, consents: &mut Consents) {
        if self.stream.is_none() {
            return;
        }
        let signals = self.link.faults.take();
        let heard = self.link.heard.load(Ordering::Acquire);
        if signals.other > 0 {
            crate::report(format_args!("audio input error ({} times)", signals.other));
        }
        if let Some(take) = &mut self.take {
            take.xruns = take.xruns.saturating_add(signals.xruns);
            if signals.other > 0 && !heard {
                take.ailing = true;
                take.line.input_ailing();
            }
        }
        let trouble = if let Some(Err(error)) = self.link.opened.get() {
            refused(error)
        } else if signals.permission_denied > 0 {
            refused(&OpenError::new(
                AudioFailure::PermissionDenied,
                "the stream was stopped",
            ))
        } else if signals.lost > 0 {
            refusal(
                AudioRefusalReason::InputLost,
                "the input device went away while it was in use".to_owned(),
            )
        } else if signals.config_changed > 0 {
            refusal(
                AudioRefusalReason::InputLost,
                "the input device changed its sample rate or its channels while it was in use"
                    .to_owned(),
            )
        } else if signals.other > 0 && !heard && self.take.is_none() {
            // 録音なら、しばらく待つ ([`Line::input_ailing`])。聞くだけなら、もう 1 度頼めばよい。
            refused(&OpenError::new(
                AudioFailure::OpenFailed,
                "the stream reported an error before any sound came",
            ))
        } else {
            return;
        };
        self.stream = None;
        consents.lose(&trouble);
        if let Some(take) = &mut self.take {
            take.trouble.get_or_insert(trouble);
            take.side = None;
            take.line.input_closed();
        }
    }

    /// 返ってきた録音の側を解放し、手放された残りを捨てる。
    fn settle(&mut self) {
        while let Ok(side) = self.back.pop() {
            drop(side);
        }
        drop(self.husk.take_if(|husk| husk.is_released()));
    }

    /// 聞くのに使っていたものが返ってきた。
    fn regain(&mut self, ear: Ear) {
        let mut ear = Box::new(ear);
        ear.stay();
        self.hearing = Hearing::Here(ear);
    }

    /// 入力を閉じる。残るのは、コールバックが手放すまで持っておくもの。
    fn close(self) -> Spent {
        let Self {
            stream,
            link,
            sides,
            back,
            husk,
            hearing,
            dial,
            ..
        } = self;
        // 残りを持ってから閉じる: コールバックを壊すスレッドに、置き場を解放させない。
        let spent = Spent {
            link,
            sides: Some(sides),
            back,
            husk,
            hearing,
            dial,
        };
        drop(stream);
        spent
    }
}

/// 閉じた入力の残り。どのコールバックも手放すまで、ここで持っておく: 先に捨てると、置き場を解放するのが
/// デバイスのスレッドになる。
struct Spent {
    link: Arc<InputLink>,
    /// 入力のコールバックが壊れたら、残っていた録音の側ごと、先に解放する (`husk` は、それを待っている)。
    sides: Option<Producer<InputSide>>,
    back: Consumer<InputSide>,
    husk: Option<Husk>,
    hearing: Hearing,
    dial: Dial,
}

impl Spent {
    /// 返ってきていた・受け取られなかった録音の側を解放する。
    fn settle(&mut self) {
        while let Ok(side) = self.back.pop() {
            drop(side);
        }
        drop(self.sides.take_if(|sides| sides.is_abandoned()));
    }

    fn is_released(&self) -> bool {
        Arc::strong_count(&self.link) == 1
            && self.sides.is_none()
            && self.back.is_abandoned()
            && self.husk.as_ref().is_none_or(Husk::is_released)
            && self.hearing.is_released(&self.dial)
    }
}

/// 入力を、どの設定で、どの文書のあいだ使うか。
#[derive(Debug, Clone, Copy)]
pub struct Wish<'a> {
    pub settings: &'a InputSettings,
    pub output_rate: u32,
    pub document: Generation,
}

/// 入力の持ち主。
#[derive(Default)]
pub struct Inputs {
    intake: Option<Intake>,
    spent: Option<Spent>,
    /// 最後に世話をしたとき、聞くよう頼まれていて、聞くトラックもあった。
    wanted: bool,
}

impl Inputs {
    /// `tuned` の入力を開く。`side` は、いっしょに始める録音。
    fn open(backend: &mut dyn Backend, tuned: Tuned, side: Option<InputSide>) -> Intake {
        let link = Arc::new(InputLink::default());
        let (config, pick) = (&tuned.config, tuned.pick());
        let (feed, ear, dial) = monitor(Shape {
            channels: config.channels,
            first: pick.first,
            count: pick.count,
            input_rate: config.sample_rate,
            output_rate: tuned.output_rate,
        });
        let (sides, arriving) = RingBuffer::new(1);
        let (leaving, back) = RingBuffer::new(1);
        let listener = Listener {
            side,
            number: 0,
            sides: arriving,
            back: leaving,
            feed,
            link: Arc::clone(&link),
            scale: Scale {
                gauge: Gauge::new(config.sample_rate),
                channels: usize::from(config.channels),
                pick,
                document: tuned.document,
            },
        };
        let stream = backend.open_input(config, listener, Arc::clone(&link));
        Intake {
            stream: Some(stream),
            link,
            tuned,
            take: None,
            takes: 0,
            sides,
            back,
            husk: None,
            hearing: Hearing::Here(Box::new(ear)),
            dial,
            stale: false,
            meter: Follower::default(),
        }
    }

    fn tune(backend: &mut dyn Backend, wish: Wish<'_>) -> Result<Tuned, AudioRefusal> {
        Ok(Tuned {
            config: resolve(wish.settings, &list(backend)?)?,
            settings: wish.settings.clone(),
            output_rate: wish.output_rate,
            document: wish.document,
        })
    }

    /// 録音を始める。聞くために開いている入力が使えれば、それを使う。開いていなければ、開き始める。
    ///
    /// # Errors
    ///
    /// 前の入力が閉じきっていない、入力デバイスを決められない。何も変えていない。
    pub fn start(
        &mut self,
        backend: &mut dyn Backend,
        consents: &mut Consents,
        wish: Wish<'_>,
    ) -> Result<Reel, AudioRefusal> {
        self.settle(None);
        let busy = || {
            refusal(
                AudioRefusalReason::InputBusy,
                "the input of the previous recording has not closed yet (macOS may still be asking \
                 whether aoto may use the microphone): try again in a moment"
                    .to_owned(),
            )
        };
        if self.spent.is_some() {
            return Err(busy());
        }
        if let Some(intake) = &mut self.intake {
            // 前の知らせは、これからの録音のものではない。使えなくなっていれば、次の刻みが片づける。
            intake.check(consents);
            let broken = intake.stream.is_none() || intake.stale;
            // 設定が替わったばかりなら、開き直されるのを待つ。
            let used = intake.take.is_some() || intake.husk.is_some();
            if broken || used || !intake.tuned.suits(wish) {
                return Err(busy());
            }
        }
        // 聞くために開いてあれば、聞こえているものを録る。
        let tuned = match &self.intake {
            Some(intake) => intake.tuned.clone(),
            None => Self::tune(backend, wish)?,
        };
        let (input, side, reel) = record(Format {
            channels: tuned.config.channels,
            pick: tuned.pick(),
            input_rate: tuned.config.sample_rate,
            output_rate: tuned.output_rate,
            offset: wish.settings.offset_frames,
        });
        let intake = if let Some(intake) = &mut self.intake {
            // 前の録音は返ってきているので、必ず入る。
            if intake.sides.push(input).is_err() {
                return Err(busy());
            }
            intake.takes = intake.takes.wrapping_add(1);
            intake
        } else {
            self.intake.insert(Self::open(backend, tuned, Some(input)))
        };
        intake.take = Some(Take {
            line: reel.line(),
            document: wish.document,
            side: Some(side),
            sent: false,
            stopping: false,
            trouble: None,
            xruns: 0,
            ailing: false,
            number: intake.takes,
        });
        Ok(reel)
    }

    /// 開いている入力に、いま届いている音の大きさ。開いていないか、まだ何も届いていなければ `None`。
    ///
    /// # Errors
    ///
    /// 書き手と重なって読めず、前に読めた値もないとき。
    pub fn level(&mut self) -> Result<Option<Level>, Missing> {
        let Some(intake) = self
            .intake
            .as_mut()
            .filter(|intake| intake.stream.is_some())
        else {
            return Ok(None);
        };
        let reading = intake
            .meter
            .read(&intake.link.level, intake.tuned.document)?;
        Ok(reading.map(Reading::master))
    }

    /// 刻みと、計画を送る前に: 入力が届いていたら、エンジンに頼む。使えなくなっていたら、録音に言う。
    ///
    /// 計画より先に頼みを送るので、「録音を始めてから再生」の再生が、頼みを追い越すことはない。
    ///
    /// `heard` があれば、聞く: 要れば入力を開き、届いていたら出力のコールバックに渡す。なければ、録音が使っていないかぎり、
    /// **その場で**入力を閉じる。出力のコールバックの返事は待たない。
    pub fn tend(
        &mut self,
        backend: &mut dyn Backend,
        consents: &mut Consents,
        mut desk: Option<&mut Desk>,
        (document, rolling): (&Document, bool),
        heard: Option<(Consent, Wish<'_>)>,
    ) {
        self.wanted = heard.is_some();
        self.settle(desk.as_deref_mut());
        if let Some(intake) = &mut self.intake {
            intake.check(consents);
            let arrived = intake.link.heard.load(Ordering::Acquire);
            let begun = intake.link.begun.load(Ordering::Acquire);
            if let Some(take) = &mut intake.take {
                let wanted = !take.stopping
                    && take.document == document.generation()
                    && take.line.stage() < Stage::Over
                    && arrived
                    && begun >= take.number;
                if let Some(desk) = desk.as_deref_mut().filter(|_| wanted) {
                    if let Some(side) = take.side.take() {
                        take.side = desk.begin(order(document, rolling), side).err();
                        take.sent = take.side.is_none();
                    }
                }
            }
        }
        // いま入力を失っていたら、もう通らない: すぐ開き直さない。
        let heard = heard.filter(|(consent, _)| consents.now() == Some(*consent));
        if let Err(trouble) = self.hear(backend, desk, heard) {
            consents.lose(&trouble);
        }
    }

    /// 聞くところを、`heard` に合わせる。
    fn hear(
        &mut self,
        backend: &mut dyn Backend,
        desk: Option<&mut Desk>,
        heard: Option<(Consent, Wish<'_>)>,
    ) -> Result<(), AudioRefusal> {
        let Some(intake) = &mut self.intake else {
            if let (Some((_, wish)), Some(_), None) = (heard, desk, &self.spent) {
                let tuned = Self::tune(backend, wish)?;
                self.intake = Some(Self::open(backend, tuned, None));
            }
            return Ok(());
        };
        let recording = intake.take.is_some();
        let fitting = heard.filter(|(_, wish)| {
            // 録っている入力は、設定が替わっても、録り終えるまでそのまま: 聞くのも、録っている音。
            let suits = if recording {
                wish.document == intake.tuned.document
            } else {
                intake.tuned.suits(*wish)
            };
            suits && !intake.stale && intake.stream.is_some()
        });
        let Some((consent, _)) = fitting else {
            if !recording {
                self.close();
            }
            return Ok(());
        };
        if !intake.link.heard.load(Ordering::Acquire) {
            return Ok(());
        }
        if let (Hearing::Here(_), Some(desk)) = (&intake.hearing, desk) {
            let there = Hearing::There(consent);
            if let Hearing::Here(ear) = std::mem::replace(&mut intake.hearing, there) {
                if let Err(ear) = desk.listen(consent, *ear) {
                    intake.hearing = Hearing::Here(ear);
                }
            }
        }
        Ok(())
    }

    /// 入力を閉じる。要るのは制御側だけ。聞くのに使っていたものは、出力のコールバックが、残りで下げきってから返してくる。
    fn close(&mut self) {
        if let Some(intake) = self.intake.take() {
            self.spent = Some(intake.close());
            self.settle(None);
        }
    }

    /// 聞くよう頼まれていて、聞くトラックもあるか。
    pub const fn is_wanted(&self) -> bool {
        self.wanted
    }

    /// 入力の音を、`consent` で出力のコールバックに渡してあるか。渡した先の出力が止まっていれば、聞こえていない。
    pub fn is_heard(&self, consent: Consent) -> bool {
        self.intake.as_ref().is_some_and(|intake| {
            !intake.stale && matches!(intake.hearing, Hearing::There(given) if given == consent)
        })
    }

    /// 聞いているものの、遅れと、途切れた・捨てた回数。
    pub fn dial(&self) -> Option<&Dial> {
        self.intake.as_ref().map(|intake| &intake.dial)
    }

    /// 次の境で終えるよう頼む。まだエンジンに頼んでいなければ、もう頼まない (録音は、始まらずに終わる)。
    pub fn stop(&mut self, desk: Option<&mut Desk>) {
        let take = self.intake.as_mut().and_then(|it| it.take.as_mut());
        let Some(take) = take else {
            return;
        };
        if std::mem::replace(&mut take.stopping, true) {
            return;
        }
        drop(take.side.take());
        if take.sent {
            if let Some(desk) = desk {
                desk.stop();
            }
        }
    }

    /// 出力の流れが止まる (開き直すときも)。曲の位置を決める時計がなくなるので、録音はそこで終わる。
    pub fn output_closed(&mut self) {
        let Some(intake) = &mut self.intake else {
            return;
        };
        intake.stale = true;
        if let Some(take) = &mut intake.take {
            // 切り離すと、すぐ終わることがある: どこまで進んでいたかは、その前に見る。
            let begun = take.line.stage() >= Stage::Recording;
            take.line.cut(TakeEnd::OutputLost);
            drop(take.side.take());
            take.sent = false;
            // エンジンに頼んであっても、始まる境が来ていなければ同じ。書く側が始まりをまだ見ていないだけなら、音が残っているので、
            // この理由は使われない (`aoto_app` の録音)。
            if !begun && !take.stopping {
                take.trouble.get_or_insert_with(|| {
                    refusal(
                        AudioRefusalReason::NotPlaying,
                        "the audio output stopped or was reopened before the recording began: \
                         record again"
                            .to_owned(),
                    )
                });
            }
        }
    }

    /// 止まった出力の流れが、聞くのに使っていたものを返した。
    pub fn regain(&mut self, ear: Ear) {
        if let Some(intake) = &mut self.intake {
            intake.regain(ear);
        } else if let Some(spent) = &mut self.spent {
            spent.hearing = Hearing::Here(Box::new(ear));
        }
    }

    /// 録音は終わった。聞くよう頼まれていれば、入力は開けたまま、録音の側だけを返してもらう。そうでなければ、閉じる。
    pub fn end(
        &mut self,
        consents: &mut Consents,
        mut desk: Option<&mut Desk>,
        husk: Husk,
    ) -> InputEnd {
        let Some(intake) = &mut self.intake else {
            return InputEnd::default();
        };
        intake.check(consents);
        let Some(mut take) = intake.take.take() else {
            return InputEnd::default();
        };
        if take.ailing && !take.stopping && !intake.link.heard.load(Ordering::Acquire) {
            take.trouble.get_or_insert_with(|| {
                refused(&OpenError::new(
                    AudioFailure::OpenFailed,
                    "the stream reported an error, and no sound came after it",
                ))
            });
        }
        intake.husk = Some(husk);
        drop(take.side);
        intake
            .link
            .release
            .store(take.number + 1, Ordering::Release);
        if let Some(desk) = desk.as_deref_mut().filter(|_| take.sent) {
            desk.release();
        }
        // まだ何も届いていない入力 (許可を尋ねているあいだ) は、録音のために開いたもの: 閉じて、聞くなら開き直す。
        let shared = intake.stream.is_some()
            && !intake.stale
            && intake.link.heard.load(Ordering::Acquire)
            && (consents.now()).is_some_and(|it| it.document() == intake.tuned.document);
        if !shared {
            self.close();
        }
        self.settle(desk);
        InputEnd {
            refusal: take.trouble,
            xruns: take.xruns,
        }
    }

    /// 返ってきたものを受け取り、どのコールバックも手放した残りを捨てる。
    fn settle(&mut self, desk: Option<&mut Desk>) {
        if let Some(desk) = desk {
            desk.reclaim();
            if let Some(ear) = desk.returned() {
                self.regain(ear);
            }
        }
        if let Some(intake) = &mut self.intake {
            intake.settle();
        }
        if let Some(spent) = &mut self.spent {
            spent.settle();
        }
        drop(self.spent.take_if(|spent| spent.is_released()));
    }

    /// 入力を持っていないか、もう片づいたか (テストが見る)。
    #[cfg(test)]
    pub const fn is_idle(&self) -> bool {
        self.intake.is_none() && self.spent.is_none()
    }
}

/// いまの入力デバイスの一覧。
///
/// # Errors
///
/// 取れないとき。
pub fn list(backend: &mut dyn Backend) -> Result<Vec<InputDevice>, AudioRefusal> {
    backend.input_devices().map_err(|detail| {
        refusal(
            AudioRefusalReason::DevicesUnavailable,
            format!("cannot list the input devices: {detail}"),
        )
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    use aoto_core::Generation;
    use aoto_engine::meters::Gauge;
    use aoto_engine::monitor::{monitor, Shape};
    use aoto_recording::{record, Format, Microphone, Pick};
    use rtrb::RingBuffer;

    use super::{InputLink, Listener, Scale};

    /// 入力のコールバックが「届いた録音」を見たすぐあとに、録音が届き、その場で終わる。終わりの頼みは消えず、次に回ったとき返す。
    #[test]
    fn a_take_that_comes_and_ends_between_two_looks_is_given_back() {
        let pick = Pick { first: 0, count: 1 };
        let link = Arc::new(InputLink::default());
        let (feed, _ear, _dial) = monitor(Shape {
            channels: 1,
            first: 0,
            count: 1,
            input_rate: 48_000,
            output_rate: 48_000,
        });
        let (mut sides, arriving) = RingBuffer::new(1);
        let (leaving, mut back) = RingBuffer::new(1);
        let mut listener = Listener {
            side: None,
            number: 0,
            sides: arriving,
            back: leaving,
            feed,
            link: Arc::clone(&link),
            scale: Scale {
                gauge: Gauge::new(48_000),
                channels: 1,
                pick,
                document: Generation::FIRST,
            },
        };
        for number in 1..=3 {
            let format = Format {
                channels: 1,
                pick,
                input_rate: 48_000,
                output_rate: 48_000,
                offset: 0,
            };
            let (input, _output, _reel) = record(format);
            listener.take_in();
            assert!(sides.push(input).is_ok());
            link.release.store(number + 1, Ordering::Release);
            listener.hand_back();
            assert!(back.pop().is_err(), "まだ受け取っていない");
            listener.fill(&[0.5; 64], Microphone::reached_at(0));
            assert!(back.pop().is_ok(), "{number} 番めの録音が返らない");
        }
    }
}
