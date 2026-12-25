//! 音声の流れの持ち主。何を開くか・開けなかったらどうするか・いつ開き直すか・何を知らせるかを、ここで決める。
//!
//! デバイスには [`Backend`] を通してしか触らないので、ここにあるものはすべて、デバイスなしで検査できる
//! (`audio_tests.rs` が、テスト用の層 `audio_devices::mock` と、にせの時計で動かす)。
//!
//! # 状態
//!
//! ```text
//!             launch / audio_restart / audio_set            流れが届けた知らせ (刻みで読む)
//!  stopped ─────────────────────────────▶ running ──────────────────────────────▶ failed(理由)
//!     │ audio_set (設定を覚えるだけ)        ▲   ▲   デバイスがいない → device_lost         │
//!     └────────────────────────────────────┘   │   レートが外から変わった・既定が替わった │
//!                                              │     → invalidated                      │
//!                                              └── 開き直し (1 度めはすぐ。だめなら 250 ms から倍々に待って、
//!                                                  合わせて MAX_ATTEMPTS 回。使い切ったら audio_restart を待つ)
//! ```
//!
//! - **流れは、いつも 1 つまで。** 新しい流れを開く前に、前の流れを止めて捨てる。`running` なのは、流れを
//!   持っているときだけ。
//! - **流れ 1 つに、受け渡しの対を 1 つ。** 止めるときは、流れ (コールバックごと) を捨ててから、送る口を捨てる。
//!   計画は、どれもここ (制御側) で解放される。開き直すたびに、新しい対・新しいエンジンを作り、いまの文書の計画を、
//!   開いたレートで作って渡す。
//! - **再生位置は、拍で引き継ぐ。** 止めた流れの拍 ([`Position`]) を読み、新しいレートで、その拍を含むフレームから
//!   鳴らし始める ([`carry_over`])。鳴っていた音は、流れを止めたところで切れる (フェードはしない)。新しいエンジンは、
//!   その拍で鳴っているはずのノートを途中から鳴らし、フィルターなどのデバイスの状態は、まっさらから始まる。
//! - **止まっているあいだも、編集はできる。** 流れがなければ、計画は作らない。開けたときに、そのときの文書を鳴らす。
//! - **立て直し。** デバイスがいなくなったら `failed(device_lost)`。設定が「既定についていく」なら、いまの既定の出力を開く。
//!   デバイスを固定してあれば、ほかへは移らず、同じデバイスが戻るのを待つ。既定についていく流れは、既定が替わったら
//!   そちらへ移る。レートが外から変えられたら、デバイスのいまのレートで開き直す (選んであるレートへ、勝手に戻さない)。
//!   選んであるレート・バッファを、移った先のデバイスが受け付けなければ、デバイスの既定で開く (設定は変えない)。
//! - **断った依頼は、何も変えない。** `audio_set` は、デバイスの一覧に照らして検査してから、流れに触る。
//!   検査を通ったのに開けなかったとき (ほかのアプリが占有している、など) だけは、流れを 1 度止めている: 前の設定で
//!   開き直し、設定は変えずに断る。
//!
//! どの移り変わりも、出来事 ([`AudioEvent`]) として状態に残り、画面には `notify` で、CLI には `audio-status` で届く。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use aoto_app::{AudioAsk, Document, Sound};
use aoto_core::{Bpm, SampleFrame, SampleRate, TempoClock};
use aoto_engine::exchange::{exchange, Capacity, Sender};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_ipc::{
    AudioDevice, AudioEvent, AudioEventKind, AudioFailure, AudioRefusal, AudioRefusalReason,
    AudioReport, AudioRetry, AudioSettings, AudioState, AudioStatus, AudioStream, BufferChoice,
    DeviceChoice, RateChoice,
};

use crate::audio::{Faults, Located, Position, Renderer};
use crate::audio_devices::{Backend, OpenConfig, OpenError, Stream};
use crate::preferences::Preferences;

/// 音声スレッドの手もとに同時に置ける計画の数。コールバック 1 回のあいだに通る依頼がこれより多いと、
/// あふれたぶんは制御側で待ち、いちばん新しいものだけが次に送られる。
const PLAN_CAPACITY: Capacity = Capacity::of::<16>();

/// まだ 1 度もデバイスを開いていないときに、計画を作る係が仮定するサンプルレート。
const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// 自分でやる開き直しの回数の上限 (1 度めは、すぐ)。使い切ったら、`audio_restart` を待つ。
pub const MAX_ATTEMPTS: u32 = 6;

/// 流れがこれだけ動き続けたら、開き直しの回数を数え直す (ミリ秒)。
/// これより短いあいだに知らせが続く (開いてはすぐ無効になる) ときは、回数を使い切って止まる。
pub const STABLE_MS: u64 = 5_000;

/// `attempt` 度めの開き直しの前に待つ時間 (ミリ秒)。1 度めはすぐ、2 度めから 250 ms、倍々に、4 秒まで。
/// [`MAX_ATTEMPTS`] を超えたら、もうやらない (`None`)。
#[must_use]
pub fn delay_before(attempt: u32) -> Option<u64> {
    match attempt {
        0 => None,
        1 => Some(0),
        attempt if attempt <= MAX_ATTEMPTS => {
            Some(250u64.saturating_mul(1 << (attempt - 2).min(4)).min(4_000))
        }
        _ => None,
    }
}

/// 設定を、デバイスにどこまで合わせてもらうか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// 利用者が選んだもの (`audio_set`): デバイスが受け付けないレート・バッファは断る。
    Exact,
    /// 起動と立て直し: デバイスが受け付けないレート・バッファは、デバイスの既定にする (デバイスは替えない)。
    BestEffort,
}

/// 開くと決めたもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub config: OpenConfig,
    /// デバイスの、人が読む名前。
    pub name: String,
    /// 選んであるレートかバッファを、デバイスの既定に替えたか ([`Fit::BestEffort`] のときだけ)。
    pub fell_back: bool,
}

fn refusal(reason: AudioRefusalReason, message: String) -> AudioRefusal {
    AudioRefusal { reason, message }
}

/// `settings` を、いまのデバイスの一覧 `devices` に照らして、開く流れにする。デバイスには触らない。
///
/// # Errors
///
/// 既定の出力がない、固定したデバイスがいない、([`Fit::Exact`] のとき) レートかバッファをデバイスが受け付けない。
pub fn resolve(
    settings: &AudioSettings,
    devices: &[AudioDevice],
    fit: Fit,
) -> Result<Resolved, AudioRefusal> {
    let device = match &settings.device {
        DeviceChoice::Default => {
            devices
                .iter()
                .find(|device| device.is_default)
                .ok_or_else(|| {
                    refusal(
                        AudioRefusalReason::NoDevice,
                        "there is no default output device".to_owned(),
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
                            "there is no output device \"{id}\" (it may have been unplugged): \
                     list the devices again with audio-devices"
                        ),
                    )
                })?
        }
    };
    let mut fell_back = false;
    let sample_rate = match settings.sample_rate {
        RateChoice::Default => device.sample_rate,
        RateChoice::Hz(hz) if device.sample_rates.contains(&hz) => hz,
        RateChoice::Hz(hz) => match fit {
            Fit::Exact => {
                return Err(refusal(
                    AudioRefusalReason::UnsupportedSampleRate,
                    format!(
                        "\"{}\" does not take {hz} Hz: it takes {:?}",
                        device.name, device.sample_rates
                    ),
                ));
            }
            Fit::BestEffort => {
                fell_back = true;
                device.sample_rate
            }
        },
    };
    let fits = |frames: u32| {
        device
            .buffer_frames
            .is_some_and(|range| (range.min..=range.max).contains(&frames))
    };
    let buffer = match settings.buffer {
        BufferChoice::Default => None,
        BufferChoice::Frames(frames) if fits(frames) => Some(frames),
        BufferChoice::Frames(frames) => match fit {
            Fit::Exact => {
                let takes = device.buffer_frames.map_or_else(
                    || "it only takes its default size".to_owned(),
                    |range| format!("it takes {} to {} frames", range.min, range.max),
                );
                return Err(refusal(
                    AudioRefusalReason::UnsupportedBuffer,
                    format!(
                        "\"{}\" does not take a buffer of {frames} frames: {takes}",
                        device.name
                    ),
                ));
            }
            Fit::BestEffort => {
                fell_back = true;
                None
            }
        },
    };
    Ok(Resolved {
        config: OpenConfig {
            device: device.id.clone(),
            as_default: settings.device == DeviceChoice::Default,
            sample_rate,
            channels: device.channels,
            buffer,
        },
        name: device.name.clone(),
        fell_back,
    })
}

/// 立て直しのときに、開く流れを決められなかった理由を、状態の理由にする。
const fn failure_of(reason: AudioRefusalReason) -> AudioFailure {
    match reason {
        AudioRefusalReason::UnknownDevice => AudioFailure::DeviceLost,
        AudioRefusalReason::NoDevice => AudioFailure::NoDevice,
        AudioRefusalReason::UnsupportedSampleRate | AudioRefusalReason::UnsupportedBuffer => {
            AudioFailure::Unsupported
        }
        AudioRefusalReason::NeedsApp
        | AudioRefusalReason::EmptyChange
        | AudioRefusalReason::DevicesUnavailable
        | AudioRefusalReason::OpenFailed => AudioFailure::OpenFailed,
    }
}

/// 止めた流れの位置 `located` (`from_rate` Hz のフレームと、その拍) を、`to_rate` Hz の流れが鳴らし始める位置にする。
///
/// 拍が分かっていれば、テンポ `bpm` で頭から数えて、その拍を含むフレーム (エンジンは、鳴らし始めるときのテンポで、
/// 頭からフレームを数えて拍にする。だから、同じ拍から続く。ずれは 1 フレーム未満)。
/// 拍がまだなければ (1 度も鳴らしていない)、フレームをレートの比で直す。
#[must_use]
pub fn carry_over(located: Located, from_rate: u32, bpm: Bpm, to_rate: u32) -> Located {
    let frame = if let Some(beats) = located.beats {
        TempoClock::constant(bpm, SampleRate::clamped(to_rate)).frame_at(beats)
    } else {
        let scaled =
            u128::from(located.frame.get()) * u128::from(to_rate) / u128::from(from_rate.max(1));
        SampleFrame::new(u64::try_from(scaled).unwrap_or(u64::MAX))
    };
    Located {
        frame,
        beats: located.beats,
    }
}

/// 動いている流れと、それに付くもの。流れ 1 つにつき 1 組で、使い回さない。
struct Live {
    /// 捨てると、流れが止まり、コールバックの中身 (受け口とエンジン) も捨てられる。
    stream: Box<dyn Stream>,
    /// 計画を送る口。流れを捨てたあとで、捨てる。
    sender: Sender<RenderPlan>,
    faults: Arc<Faults>,
    position: Arc<Position>,
    resolved: Resolved,
}

/// 自分でやる開き直しの勘定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Recovery {
    /// 数え直してから、やった回数。
    made: u32,
    /// 次にやる時刻 (ミリ秒)。予定がなければ `None`。
    due: Option<u64>,
    /// 流れがこの時刻まで動き続けたら、回数を数え直す。
    stable_at: Option<u64>,
}

/// 音声の流れの持ち主。`App` の `Mutex` の中から呼ぶ (文書を受け取るため)。
pub struct Controller {
    backend: Box<dyn Backend>,
    preferences: Preferences,
    /// いまの時刻 (ミリ秒。進むだけ)。
    clock: Box<dyn Fn() -> u64 + Send>,
    /// 状態が変わるたびに、変わったあとの状態を受け取る。
    notify: Box<dyn FnMut(&AudioStatus) + Send>,
    settings: AudioSettings,
    state: AudioState,
    /// 起動したか。する前は、設定を変えても流れを開かない。
    launched: bool,
    live: Option<Live>,
    planner: Planner,
    /// 最後に止めた流れの位置と、そのレート。
    resume: (Located, u32),
    recovery: Recovery,
    /// レートが外から変えられた: 立て直しでは、選んであるレートではなく、デバイスのいまのレートで開く。
    /// 利用者が設定し直すか、開き直すまで。
    follow_device_rate: bool,
    xruns: u32,
    serial: u32,
    events: VecDeque<AudioEvent>,
}

impl Controller {
    /// 設定ファイルを読んで、止まった状態から始める。読めなければ、既定の設定で始めて、出来事に残す。
    pub fn new(
        backend: impl Backend + 'static,
        preferences: Preferences,
        clock: impl Fn() -> u64 + Send + 'static,
    ) -> Self {
        let loaded = preferences.load();
        let mut controller = Self {
            backend: Box::new(backend),
            preferences,
            clock: Box::new(clock),
            notify: Box::new(|_| {}),
            settings: loaded.audio,
            state: AudioState::Stopped,
            launched: false,
            live: None,
            planner: Planner::new(DEFAULT_SAMPLE_RATE),
            resume: (
                Located {
                    frame: SampleFrame::ZERO,
                    beats: None,
                },
                DEFAULT_SAMPLE_RATE,
            ),
            recovery: Recovery::default(),
            follow_device_rate: false,
            xruns: 0,
            serial: 0,
            events: VecDeque::new(),
        };
        if let Some(warning) = loaded.warning {
            crate::report(format_args!("preferences reset to the defaults: {warning}"));
            controller.note(AudioEventKind::PreferencesReset);
        }
        controller
    }

    /// 状態が変わるたびに呼ぶもの (画面に知らせる)。`App` にもここにも戻らないこと。
    pub fn on_change(&mut self, notify: impl FnMut(&AudioStatus) + Send + 'static) {
        self.notify = Box::new(notify);
    }

    /// いまの状態。
    #[must_use]
    pub fn status(&self) -> AudioStatus {
        AudioStatus {
            serial: self.serial,
            state: self.state,
            settings: self.settings.clone(),
            stream: self.live.as_ref().map(|live| AudioStream {
                device: live.resolved.config.device.clone(),
                name: live.resolved.name.clone(),
                follows_default: live.resolved.config.as_default,
                sample_rate: live.resolved.config.sample_rate,
                channels: live.resolved.config.channels,
                buffer_frames: live.stream.buffer_frames(),
            }),
            xruns: self.xruns,
            retry: self.recovery.due.map(|_| AudioRetry {
                attempt: self.recovery.made.saturating_add(1),
                attempts: MAX_ATTEMPTS,
            }),
            events: self.events.iter().copied().collect(),
        }
    }

    /// 動いている流れが、次に鳴らす拍 (テストが、流れを止めずに見る)。
    #[cfg(test)]
    pub fn heard_beats(&self) -> Option<aoto_core::Beats> {
        self.live.as_ref()?.position.read().beats
    }

    /// 起動する: いまの設定で流れを開き、`document` を鳴らす。開けなければ `failed` になり、開き直しを予定する。
    pub fn launch(&mut self, document: &Document) {
        self.launched = true;
        self.restart(document, AudioEventKind::Started);
    }

    /// `document` のいまの状態を鳴らす計画を作って、音声スレッドへ送る。待たない。流れがなければ、何もしない
    /// (開けたときに、そのときの文書の計画を作る)。古い計画は、音声スレッドが手放したあと、ここで解放する。
    pub fn publish(&mut self, document: &Document) {
        if let Some(live) = &mut self.live {
            let session = document.session();
            let plan =
                self.planner
                    .plan(document.generation(), session.project(), session.runtime());
            live.sender.send(plan);
        }
    }

    /// 音声の依頼を実行する。
    ///
    /// # Errors
    ///
    /// 断るとき ([`AudioRefusal`])。設定も設定ファイルも変えない。
    pub fn request(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let mut devices = None;
        match ask {
            AudioAsk::Status => {}
            AudioAsk::Devices => devices = Some(self.list()?),
            AudioAsk::Set(change) => {
                if change.is_empty() {
                    return Err(refusal(
                        AudioRefusalReason::EmptyChange,
                        "audio-set needs something to change: --device, --sample-rate or --buffer"
                            .to_owned(),
                    ));
                }
                let wanted = change.applied_to(&self.settings);
                if wanted != self.settings {
                    self.reconfigure(wanted, document)?;
                }
            }
            AudioAsk::Restart => {
                self.launched = true;
                self.restart(document, AudioEventKind::Restarted);
            }
        }
        Ok(AudioReport {
            status: self.status(),
            devices,
        })
    }

    /// 片づけの刻み。待ちの計画を送り、戻ってきた計画を解放し、流れが届けた知らせを読んで、要れば立て直す。
    /// 予定した開き直しの時刻が来ていれば、やる。
    pub fn tick(&mut self, document: &Document) {
        let now = (self.clock)();
        let Some(live) = &mut self.live else {
            if self.recovery.due.is_some_and(|due| now >= due) {
                self.recovery.due = None;
                self.recover(document);
            }
            return;
        };
        live.sender.reclaim();
        let signals = live.faults.take();
        let follows_default = live.resolved.config.as_default;
        if signals.other > 0 {
            crate::report(format_args!("audio stream error ({} times)", signals.other));
        }
        if signals.xruns > 0 {
            self.xruns = self.xruns.saturating_add(signals.xruns);
            self.touch();
        }
        let cause = if signals.lost {
            Some((AudioEventKind::DeviceLost, AudioFailure::DeviceLost))
        } else if signals.config_changed {
            Some((AudioEventKind::RateChanged, AudioFailure::Invalidated))
        } else if signals.default_changed && follows_default {
            Some((AudioEventKind::DefaultChanged, AudioFailure::Invalidated))
        } else {
            None
        };
        // ここまで動き続けていたなら、回数を数え直す (この刻みで読んだ知らせにも、すぐ応じる)。
        if self.recovery.stable_at.is_some_and(|at| now >= at) {
            self.recovery = Recovery::default();
        }
        let Some((kind, reason)) = cause else {
            return;
        };
        self.close();
        self.state = AudioState::Failed { reason };
        if kind == AudioEventKind::RateChanged {
            self.follow_device_rate = true;
        }
        self.recovery.stable_at = None;
        self.note(kind);
        if self.recovery.made == 0 {
            self.recover(document);
        } else {
            self.schedule();
        }
    }

    /// いまの出力デバイスの一覧。
    fn list(&mut self) -> Result<Vec<AudioDevice>, AudioRefusal> {
        self.backend.devices().map_err(|detail| {
            refusal(
                AudioRefusalReason::DevicesUnavailable,
                format!("cannot list the output devices: {detail}"),
            )
        })
    }

    /// 設定を `wanted` に替える。検査を通らなければ、何にも触らずに断る。
    fn reconfigure(
        &mut self,
        wanted: AudioSettings,
        document: &Document,
    ) -> Result<(), AudioRefusal> {
        let devices = self.list()?;
        let resolved = resolve(&wanted, &devices, Fit::Exact)?;
        if !self.launched {
            // まだ始めていない: 設定を覚えるだけ。始めたときに、この設定で開く。
            self.adopt(wanted);
            self.note(AudioEventKind::Reconfigured);
            return Ok(());
        }
        let previous = self.live.as_ref().map(|live| live.resolved.clone());
        self.close();
        match self.open(&resolved, document) {
            Ok(()) => {
                self.state = AudioState::Running;
                self.follow_device_rate = false;
                self.settled();
                self.adopt(wanted);
                self.note(AudioEventKind::Reconfigured);
                Ok(())
            }
            Err(error) => {
                // 検査は通ったのに、開けなかった。前の流れに戻す (設定は変えない)。
                let restored =
                    previous.is_some_and(|previous| self.open(&previous, document).is_ok());
                if restored {
                    self.touch();
                } else {
                    self.failed(error.failure);
                }
                Err(refusal(
                    AudioRefusalReason::OpenFailed,
                    format!(
                        "the device did not open with these settings ({}): the settings were not changed",
                        error.detail
                    ),
                ))
            }
        }
    }

    /// 設定を替えて、設定ファイルに書く。書けなくても、設定は (アプリを終えるまで) 効く。
    fn adopt(&mut self, wanted: AudioSettings) {
        self.settings = wanted;
        if let Err(error) = self.preferences.save(&self.settings) {
            crate::report(format_args!("could not save the preferences: {error}"));
            self.note(AudioEventKind::PreferencesNotSaved);
        }
    }

    /// 流れを止めて、いまの設定で開き直す (起動と `audio_restart`)。成功したら `succeeded` を出来事に残す。
    fn restart(&mut self, document: &Document, succeeded: AudioEventKind) {
        self.follow_device_rate = false;
        self.recovery = Recovery::default();
        self.close();
        match self.attempt(document) {
            Ok(fell_back) => self.running(succeeded, fell_back),
            Err(failure) => self.failed(failure),
        }
    }

    /// 自分でやる開き直しを 1 度。
    fn recover(&mut self, document: &Document) {
        self.recovery.made = self.recovery.made.saturating_add(1);
        match self.attempt(document) {
            Ok(fell_back) => self.running(AudioEventKind::Recovered, fell_back),
            Err(failure) => {
                let known = self.state == AudioState::Failed { reason: failure };
                self.state = AudioState::Failed { reason: failure };
                if !known {
                    self.note(AudioEventKind::OpenFailed);
                }
                self.schedule();
            }
        }
    }

    /// 流れが開いた。
    fn running(&mut self, kind: AudioEventKind, fell_back: bool) {
        self.state = AudioState::Running;
        self.settled();
        self.note(kind);
        if fell_back {
            self.note(AudioEventKind::SettingUnavailable);
        }
    }

    /// 流れが開いたので、開き直しの予定を消し、動き続けたら回数を数え直す時刻を決める。
    fn settled(&mut self) {
        self.recovery.due = None;
        self.recovery.stable_at = Some((self.clock)().saturating_add(STABLE_MS));
    }

    /// 頼まれて開こうとして、開けなかった。それを 1 度めに数えて、開き直しを予定する。
    fn failed(&mut self, reason: AudioFailure) {
        self.state = AudioState::Failed { reason };
        self.recovery = Recovery {
            made: 1,
            ..Recovery::default()
        };
        self.note(AudioEventKind::OpenFailed);
        self.schedule();
    }

    /// 次の開き直しを予定する。回数を使い切っていたら、やめて、出来事に残す。
    fn schedule(&mut self) {
        let now = (self.clock)();
        if let Some(delay) = delay_before(self.recovery.made.saturating_add(1)) {
            self.recovery.due = Some(now.saturating_add(delay));
            self.touch();
        } else {
            self.recovery.due = None;
            self.note(AudioEventKind::GaveUp);
        }
    }

    /// いまの設定 (レートが外から変えられたあとは、デバイスのいまのレート) で、流れを開く。
    /// 返すのは、選んであるレートかバッファを、デバイスの既定に替えたか。
    fn attempt(&mut self, document: &Document) -> Result<bool, AudioFailure> {
        let devices = self
            .backend
            .devices()
            .map_err(|_| AudioFailure::OpenFailed)?;
        let mut settings = self.settings.clone();
        if self.follow_device_rate {
            settings.sample_rate = RateChoice::Default;
        }
        let resolved = resolve(&settings, &devices, Fit::BestEffort)
            .map_err(|refusal| failure_of(refusal.reason))?;
        self.open(&resolved, document)
            .map_err(|error| error.failure)?;
        Ok(resolved.fell_back)
    }

    /// `resolved` の流れを開く。新しい受け渡しの対とエンジンを作り、`document` の計画を、開くレートで作って渡しておく。
    /// 呼ぶ前に、前の流れを止めておくこと ([`close`](Self::close))。
    fn open(&mut self, resolved: &Resolved, document: &Document) -> Result<(), OpenError> {
        let config = &resolved.config;
        if self.planner.sample_rate() != SampleRate::clamped(config.sample_rate) {
            self.planner = Planner::new(config.sample_rate);
        }
        let session = document.session();
        let plan = self
            .planner
            .plan(document.generation(), session.project(), session.runtime());
        let (stopped, stopped_rate) = self.resume;
        let start = carry_over(stopped, stopped_rate, plan.bpm(), config.sample_rate);
        let position = Arc::new(Position::at(start));
        let faults = Arc::new(Faults::default());
        let (mut sender, receiver) = exchange(PLAN_CAPACITY);
        let renderer = Renderer::new(
            receiver,
            config.sample_rate,
            usize::from(config.channels),
            Arc::clone(&position),
        );
        // 最初のコールバックから鳴るよう、開く前に渡しておく。開けなければ、送る口ごとここで捨てる。
        sender.send(plan);
        let stream = self.backend.open(config, renderer, Arc::clone(&faults))?;
        self.live = Some(Live {
            stream,
            sender,
            faults,
            position,
            resolved: resolved.clone(),
        });
        Ok(())
    }

    /// 流れを止める。流れ (コールバックと、その中の受け口・エンジン) を捨ててから、送る口を捨てる: 計画は、
    /// どれもここで解放される。止まった位置を覚える。
    fn close(&mut self) {
        let Some(live) = self.live.take() else {
            return;
        };
        let Live {
            stream,
            mut sender,
            faults,
            position,
            resolved,
        } = live;
        drop(stream);
        sender.reclaim();
        drop(sender);
        self.resume = (position.read(), resolved.config.sample_rate);
        self.xruns = self.xruns.saturating_add(faults.take().xruns);
    }

    /// 出来事を残して、知らせる。状態の項目を変えたあとで呼ぶ。
    fn note(&mut self, kind: AudioEventKind) {
        self.serial = self.serial.saturating_add(1);
        if self.events.len() >= AudioStatus::EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(AudioEvent {
            serial: self.serial,
            kind,
        });
        let status = self.status();
        (self.notify)(&status);
    }

    /// 出来事にはしない変化 (間に合わなかった回数、開き直しの予定) を知らせる。
    fn touch(&mut self) {
        self.serial = self.serial.saturating_add(1);
        let status = self.status();
        (self.notify)(&status);
    }
}

/// [`Controller`] を、`App` につなぐ口 ([`Sound`])。`App` の `Mutex` を持ったまま、`Controller` の `Mutex` を取る
/// (順番は、いつもこの向き)。
pub struct Port(pub Arc<Mutex<Controller>>);

impl Sound for Port {
    fn publish(&mut self, document: &Document) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .publish(document);
    }

    fn audio(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .request(ask, document)
    }
}
