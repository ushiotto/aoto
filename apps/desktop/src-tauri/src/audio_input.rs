//! 録音の入力: 開いて、届いたものを録音に渡して、閉じる。デバイスの側だけ。
//!
//! ```text
//!  Inputs::start ── 入力を開き始める (待たない)         入力のコールバック  Listener::fill ─▶ InputSide
//!  Inputs::tend  ── 入力が届いた ─▶ Desk::begin ───────▶ 出力のコールバック  Renderer::fill ─▶ OutputSide
//!                └─ 入力の知らせ ─▶ Line::input_closed   (`audio.rs`)
//!  Inputs::end   ── 入力を閉じ、Desk::release。両方のコールバックが手放すまで、残りを持っておく
//! ```
//!
//! - **録音がどこまで進んだかは、ここでは決めない** (決めるのは `aoto_app` の録音。持ち主は 1 つ)。ここが知っているのは、
//!   入力を開いたか、エンジンに頼んだか、だけ。何が起きても、することは、録音の口 ([`Line`]) に「入力が止まった」
//!   「出力が止まった」と言うことだけ。
//! - **入力の流れは 1 つまで。** 前の録音の残りを両方のコールバックが手放すまで、次は開かない。
//! - **入力が届いてから、エンジンに頼む。** OS がマイクを使ってよいかを尋ねているあいだに、曲の頭が過ぎてしまわないように。
//! - **開くのは、録音を頼まれたときだけ。** 一覧を調べても、設定を選んでも、入力は開かない (許可も求めない)。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use aoto_app::{Document, InputEnd};
use aoto_core::{Generation, Grid, PunchWindow, TakeEnd};
use aoto_engine::meters::{Board, Follower, Gauge, Level, Missing, Reading};
use aoto_engine::record::RecordOrder;
use aoto_ipc::{
    AudioFailure, AudioRefusal, AudioRefusalReason, DeviceChoice, InputDevice, InputSettings,
};
use aoto_recording::{
    record, Format, Husk, InputSide, Line, Microphone, OutputSide, Pick, Reel, Stage,
};

use crate::audio::{Desk, Faults};
use crate::audio_devices::{Backend, OpenError};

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
    side: InputSide,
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
    /// デバイスが渡してきた `data` (デバイスのチャンネル数で interleaved)。`at` は、その頭がマイクに届いた時刻。
    pub fn fill(&mut self, data: &[f32], at: Microphone) {
        self.side.fill(data, at);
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
fn order(document: &Document, rolling: bool) -> RecordOrder {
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

/// 進んでいる録音の、デバイスの側。
struct Intake {
    /// 捨てると、閉じるよう頼んだことになる。閉じたら `None`。
    stream: Option<Box<dyn InputStream>>,
    link: Arc<InputLink>,
    line: Line,
    /// 録音を頼まれた文書。
    document: Generation,
    /// 出力のコールバックに渡すもの。渡したら `None`。
    side: Option<OutputSide>,
    /// 終えるよう頼まれた。
    stopping: bool,
    /// 入力を使えなかった理由。最初のもの。
    trouble: Option<AudioRefusal>,
    /// 流れが知らせた、取りこぼしの回数。
    xruns: u32,
    /// 何も届かないうちに、間違いを知らせた。
    ailing: bool,
    /// [`InputLink::level`] を読み続ける人。
    meter: Follower,
}

impl Intake {
    /// 入力から届いた知らせを読む。使えなくなっていたら、閉じて、録音に言う。
    fn check(&mut self) {
        let signals = self.link.faults.take();
        if signals.other > 0 {
            crate::report(format_args!("audio input error ({} times)", signals.other));
            if !self.link.heard.load(Ordering::Acquire) {
                self.ailing = true;
                self.line.input_ailing();
            }
        }
        self.xruns = self.xruns.saturating_add(signals.xruns);
        let trouble = if let Some(Err(error)) = self.link.opened.get() {
            Some(refused(error))
        } else if signals.permission_denied > 0 {
            Some(refused(&OpenError::new(
                AudioFailure::PermissionDenied,
                "the stream was stopped",
            )))
        } else if signals.lost > 0 {
            Some(refusal(
                AudioRefusalReason::InputLost,
                "the input device went away during the recording".to_owned(),
            ))
        } else if signals.config_changed > 0 {
            Some(refusal(
                AudioRefusalReason::InputLost,
                "the input device changed its sample rate or its channels during the recording"
                    .to_owned(),
            ))
        } else {
            None
        };
        if trouble.is_some() && self.trouble.is_none() {
            self.trouble = trouble;
            self.stream = None;
            self.side = None;
            self.line.input_closed();
        }
    }
}

/// 終わった録音の残り。どのコールバックも手放すまで、ここで持っておく: 先に捨てると、置き場を解放するのが
/// デバイスのスレッドになる。
struct Spent {
    husk: Husk,
    link: Arc<InputLink>,
}

impl Spent {
    fn is_released(&self) -> bool {
        self.husk.is_released() && Arc::strong_count(&self.link) == 1
    }
}

/// 録音の入力の持ち主。
#[derive(Default)]
pub struct Inputs {
    intake: Option<Intake>,
    spent: Option<Spent>,
}

impl Inputs {
    /// 入力を開き始める。
    ///
    /// # Errors
    ///
    /// 前の入力が閉じきっていない、入力デバイスを決められない。何も開いていない。
    pub fn start(
        &mut self,
        backend: &mut dyn Backend,
        settings: &InputSettings,
        output_rate: u32,
        document: &Document,
    ) -> Result<Reel, AudioRefusal> {
        self.settle(None);
        if self.intake.is_some() || self.spent.is_some() {
            return Err(refusal(
                AudioRefusalReason::InputBusy,
                "the input of the previous recording has not closed yet (macOS may still be asking \
                 whether aoto may use the microphone): try again in a moment"
                    .to_owned(),
            ));
        }
        let config = resolve(settings, &list(backend)?)?;
        let link = Arc::new(InputLink::default());
        let pick = Pick {
            first: settings.channels.offset(),
            count: settings.channels.count(),
        };
        let (input, side, reel) = record(Format {
            channels: config.channels,
            pick,
            input_rate: config.sample_rate,
            output_rate,
            offset: settings.offset_frames,
        });
        let listener = Listener {
            side: input,
            link: Arc::clone(&link),
            scale: Scale {
                gauge: Gauge::new(config.sample_rate),
                channels: usize::from(config.channels),
                pick,
                document: document.generation(),
            },
        };
        let stream = backend.open_input(&config, listener, Arc::clone(&link));
        self.intake = Some(Intake {
            stream: Some(stream),
            link,
            line: reel.line(),
            document: document.generation(),
            side: Some(side),
            stopping: false,
            trouble: None,
            xruns: 0,
            ailing: false,
            meter: Follower::default(),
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
        let reading = intake.meter.read(&intake.link.level, intake.document)?;
        Ok(reading.map(Reading::master))
    }

    /// 刻みと、計画を送る前に: 入力が届いていたら、エンジンに頼む。使えなくなっていたら、録音に言う。
    ///
    /// 計画より先に頼みを送るので、「録音を始めてから再生」の再生が、頼みを追い越すことはない。
    pub fn tend(&mut self, desk: Option<&mut Desk>, document: &Document, rolling: bool) {
        let Some(intake) = &mut self.intake else {
            self.settle(desk);
            return;
        };
        intake.check();
        let wanted = !intake.stopping
            && intake.document == document.generation()
            && intake.line.stage() < Stage::Over
            && intake.link.heard.load(Ordering::Acquire);
        if let Some(desk) = desk.filter(|_| wanted) {
            if let Some(side) = intake.side.take() {
                intake.side = desk.begin(order(document, rolling), side).err();
            }
        }
    }

    /// 次の境で終えるよう頼む。まだエンジンに頼んでいなければ、もう頼まない (録音は、始まらずに終わる)。
    pub fn stop(&mut self, desk: Option<&mut Desk>) {
        let Some(intake) = &mut self.intake else {
            return;
        };
        if std::mem::replace(&mut intake.stopping, true) {
            return;
        }
        if intake.side.take().is_none() {
            if let Some(desk) = desk {
                desk.stop();
            }
        }
    }

    /// 出力の流れが止まる (開き直すときも)。曲の位置を決める時計がなくなるので、録音はそこで終わる。
    pub fn output_closed(&mut self) {
        if let Some(intake) = &mut self.intake {
            // 切り離すと、すぐ終わることがある: どこまで進んでいたかは、その前に見る。
            let begun = intake.line.stage() >= Stage::Recording;
            intake.line.cut(TakeEnd::OutputLost);
            drop(intake.side.take());
            // エンジンに頼んであっても、始まる境が来ていなければ同じ。書く側が始まりをまだ見ていないだけなら、音が残っているので、
            // この理由は使われない (`aoto_app` の録音)。
            if !begun && !intake.stopping {
                intake.trouble.get_or_insert_with(|| {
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

    /// 録音は終わった。入力を閉じて、残りを持っておく。
    pub fn end(&mut self, desk: Option<&mut Desk>, husk: Husk) -> InputEnd {
        let Some(mut intake) = self.intake.take() else {
            return InputEnd::default();
        };
        intake.check();
        if intake.ailing && !intake.stopping && !intake.link.heard.load(Ordering::Acquire) {
            intake.trouble.get_or_insert_with(|| {
                refused(&OpenError::new(
                    AudioFailure::OpenFailed,
                    "the stream reported an error, and no sound came after it",
                ))
            });
        }
        let Intake {
            stream,
            link,
            trouble: refusal,
            xruns,
            side,
            ..
        } = intake;
        self.spent = Some(Spent { husk, link });
        // 残りを持ってから閉じる: コールバックを壊すスレッドに、置き場を解放させない。
        drop((stream, side));
        if let Some(desk) = desk {
            desk.release();
            self.settle(Some(desk));
        } else {
            self.settle(None);
        }
        InputEnd { refusal, xruns }
    }

    /// 返ってきたものを解放し、どのコールバックも手放した残りを捨てる。
    fn settle(&mut self, desk: Option<&mut Desk>) {
        if let Some(desk) = desk {
            desk.reclaim();
        }
        drop(self.spent.take_if(|spent| spent.is_released()));
    }

    /// 入力を持っているか、まだ片づいていないか (テストが見る)。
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
