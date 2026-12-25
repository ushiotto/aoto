//! 音声デバイスの設定と状態。依頼 ([`crate::Request`] の `audio_*`) と、その答え ([`AudioReport`]) の型。
//!
//! 音声デバイスの設定は、アプリの設定 ([`crate::RequestClass::Settings`]): プロジェクトにも Undo の履歴にも入らず、
//! プロジェクトの revision を進めない。覚えておく場所は、アプリの設定ファイル (アプリ本体が決める)。
//!
//! ここにあるのは型だけ。何を開くか・どう立て直すかを決めるのは、アプリ本体 (`apps/desktop/src-tauri`)。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::meters::Meters;

/// 「デバイスに任せる」と書くときの言葉 (CLI の引数と、設定ファイル)。
const DEFAULT: &str = "default";

/// どの出力デバイスを使うか。
///
/// JSON では `"default"` か `{"id":"…"}`。CLI では `default` か、デバイスの `id` (`audio-devices` が返す)。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DeviceChoice {
    /// システムの既定の出力についていく (既定が替わったら、そちらへ移る)。
    #[default]
    Default,
    /// このデバイスに固定する。いなくなっても、ほかのデバイスへは移らない。
    Id(String),
}

/// サンプルレート。JSON では `"default"` か `{"hz":48000}`。CLI では `default` か数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RateChoice {
    /// デバイスのいまのレート。
    #[default]
    Default,
    Hz(u32),
}

/// バッファの大きさ (フレーム数)。JSON では `"default"` か `{"frames":256}`。CLI では `default` か数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum BufferChoice {
    /// デバイスの既定の大きさ。
    #[default]
    Default,
    Frames(u32),
}

impl fmt::Display for DeviceChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str(DEFAULT),
            Self::Id(id) => f.write_str(id),
        }
    }
}

impl FromStr for DeviceChoice {
    type Err = std::convert::Infallible;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Ok(if text == DEFAULT {
            Self::Default
        } else {
            Self::Id(text.to_owned())
        })
    }
}

impl fmt::Display for RateChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str(DEFAULT),
            Self::Hz(hz) => write!(f, "{hz}"),
        }
    }
}

impl FromStr for RateChoice {
    type Err = std::num::ParseIntError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == DEFAULT {
            Ok(Self::Default)
        } else {
            text.parse().map(Self::Hz)
        }
    }
}

impl fmt::Display for BufferChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str(DEFAULT),
            Self::Frames(frames) => write!(f, "{frames}"),
        }
    }
}

impl FromStr for BufferChoice {
    type Err = std::num::ParseIntError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == DEFAULT {
            Ok(Self::Default)
        } else {
            text.parse().map(Self::Frames)
        }
    }
}

/// 音声の設定 (選んだもの)。実際に開いているものは [`AudioStream`]。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct AudioSettings {
    pub device: DeviceChoice,
    pub sample_rate: RateChoice,
    pub buffer: BufferChoice,
}

/// 設定のうち、変えるものだけ (`audio_set`)。書かなかった項目は、いまのまま。
///
/// 変えたあとの組み合わせをデバイスが受け付けなければ、何も変えずに断る ([`AudioRefusal`])。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub device: Option<DeviceChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_rate: Option<RateChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub buffer: Option<BufferChoice>,
}

impl AudioChange {
    /// 何も変えない依頼か。
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.device.is_none() && self.sample_rate.is_none() && self.buffer.is_none()
    }

    /// `settings` に、この変更を当てたもの。
    #[must_use]
    pub fn applied_to(&self, settings: &AudioSettings) -> AudioSettings {
        AudioSettings {
            device: self
                .device
                .clone()
                .unwrap_or_else(|| settings.device.clone()),
            sample_rate: self.sample_rate.unwrap_or(settings.sample_rate),
            buffer: self.buffer.unwrap_or(settings.buffer),
        }
    }
}

/// バッファの大きさの範囲 (フレーム数。両端を含む)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BufferRange {
    pub min: u32,
    pub max: u32,
}

/// 出力デバイス 1 つと、選べるもの (`audio_devices` の答え)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioDevice {
    /// `audio_set` の `device` に書く名前。つなぎ直しても、起動し直しても変わらない。
    pub id: String,
    /// 人が読む名前。
    pub name: String,
    /// いま、システムの既定の出力か。
    pub is_default: bool,
    /// 出力のチャンネル数。
    pub channels: u16,
    /// いまのサンプルレート (Hz)。`sample_rate` を `default` にすると、これで開く。
    pub sample_rate: u32,
    /// 選べるサンプルレート (Hz。小さい順)。
    pub sample_rates: Vec<u32>,
    /// 選べるバッファの大きさ。デバイスが言わなければ null (`default` だけが選べる)。
    pub buffer_frames: Option<BufferRange>,
}

/// 音声の流れが動いていない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AudioFailure {
    /// 使っていたデバイス (か、固定したデバイス) がいない。
    DeviceLost,
    /// 出力デバイスが 1 つもない。
    NoDevice,
    /// デバイスが、aoto の出す形 (32-bit float、対応する範囲のサンプルレート) を受け付けない。
    Unsupported,
    /// デバイスを開けなかった (ほかのアプリが占有している、など)。
    OpenFailed,
    /// OS が、音声デバイスを使うことを許可していない (システム設定のプライバシーの設定)。
    PermissionDenied,
    /// 前の流れが止まったと確かめられないので、次の流れを開いていない (2 つの流れが同時に鳴らないようにしている)。
    /// 止まったと確かめられしだい、開き直す。
    NotStopped,
    /// 流れの設定が無効になった (デバイスのレートが外から変えられた、既定の出力が替わった)。開き直している。
    Invalidated,
}

/// 音声の流れの状態。JSON では `{"state":"running"}`、`{"state":"failed","reason":"device_lost"}`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AudioState {
    /// まだ始めていない。編集はでき、始めたときに、いまの文書が鳴る。
    Stopped,
    /// 流れが 1 つ動いている ([`AudioStatus::stream`])。
    Running,
    /// 動いていない。編集はでき、立て直せたときに、いまの文書が鳴る。
    Failed { reason: AudioFailure },
}

/// 開いている流れ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioStream {
    /// デバイスの `id`。
    pub device: String,
    /// デバイスの、人が読む名前。
    pub name: String,
    /// システムの既定の出力として開いたか ([`DeviceChoice::Default`])。
    pub follows_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
    /// バッファの大きさ (フレーム数)。デバイスに任せていて、分からなければ null。
    pub buffer_frames: Option<u32>,
}

/// 開き直しの予定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioRetry {
    /// 次が何度めか (1 から)。
    pub attempt: u32,
    /// 何度までやるか。使い切ったら、`audio_restart` を待つ。
    pub attempts: u32,
}

/// 起きたことの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AudioEventKind {
    /// 起動して、流れを開いた。
    Started,
    /// `audio_set` で、別の設定の流れに替えた。
    Reconfigured,
    /// `audio_restart` で、開き直した。
    Restarted,
    /// デバイスがいなくなった。
    DeviceLost,
    /// システムの既定の出力が替わった。
    DefaultChanged,
    /// デバイスのサンプルレートが、外から変えられた。
    RateChanged,
    /// 自分で立て直した (既定の出力へ移った、新しいレートで開き直した、戻ってきたデバイスを開いた)。
    Recovered,
    /// 選んであるレートかバッファを、いまのデバイスが受け付けないので、デバイスの既定で開いた (設定は変えていない)。
    SettingUnavailable,
    /// 開こうとして、開けなかった。
    OpenFailed,
    /// `audio_set` の設定で開けなかったので、前の設定のままにした (設定は変えていない。流れは 1 度止めたので、
    /// 前の設定で開き直した。それも開けなければ、止まっている)。
    Reverted,
    /// OS が、音声デバイスを使うことを許可していない。
    PermissionDenied,
    /// 開き直しを使い切った。`audio_restart` を待つ。
    GaveUp,
    /// 設定ファイルが読めない (壊れている、知らない版) ので、既定の設定で始めた。
    PreferencesReset,
    /// 設定ファイルに書けなかった。設定は、アプリを終えるまで効く。
    PreferencesNotSaved,
}

/// 起きたこと 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioEvent {
    /// そのあとの状態の番号 ([`AudioStatus::serial`])。
    pub serial: u32,
    pub kind: AudioEventKind,
}

/// 解決するまで出し続ける注意。出来事 ([`AudioEvent`]) と違って、あとから起きたことに押し出されない。
/// 設定ファイルに書けたときに、どちらも消える。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AudioWarning {
    /// 設定ファイルが読めない (壊れている、知らない版) ので、既定の設定で始めた。ファイルは、次に設定を書くまで、そのまま。
    PreferencesReset,
    /// 設定ファイルに書けなかった。設定は、アプリを終えるまでしか効かない。
    PreferencesNotSaved,
}

/// 音声の状態 (`audio_status` の答え。画面には、変わるたびに届く)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioStatus {
    /// 状態が変わるたびに増える番号。大きいほうが新しい。アプリを起動するたびに 0 から。
    pub serial: u32,
    #[serde(flatten)]
    pub state: AudioState,
    /// 選んである設定。
    pub settings: AudioSettings,
    /// 開いている流れ。動いていなければ null。
    pub stream: Option<AudioStream>,
    /// 起動してから、処理が間に合わなかった回数。
    pub xruns: u32,
    /// 開き直しの予定。なければ null。
    pub retry: Option<AudioRetry>,
    /// 最近起きたこと (古い順。[`AudioStatus::EVENTS`] 個まで)。
    pub events: Vec<AudioEvent>,
    /// 解決していない注意 (決まった順。無ければ空)。
    pub warnings: Vec<AudioWarning>,
}

impl AudioStatus {
    /// 覚えておく出来事の数。
    pub const EVENTS: usize = 16;
}

/// `audio_set` が受け付けられたあと、どうなったか。受け付けられなかった依頼は、答えではなく断り ([`AudioRefusal`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AudioOutcome {
    /// 頼んだ設定になった。
    Applied,
    /// 検査は通ったが、その設定ではデバイスが開かなかった。**設定は変えていない**。動いていた流れは 1 度止めたので、
    /// 何も変わっていないわけではない: 前の設定で開き直した (音は 1 度切れた)。それも開けなければ、止まっていて、
    /// 開き直しを予定してある (`status.state` が `failed`)。
    Reverted,
}

/// 音声の依頼への答え。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioReport {
    /// `audio_set` が、どうなったか。ほかの依頼への答えには無い。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub outcome: Option<AudioOutcome>,
    pub status: AudioStatus,
    /// 出力デバイスの一覧。`audio_devices` への答えにだけ入る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub devices: Option<Vec<AudioDevice>>,
    /// いま出ている音の大きさ。`meters` への答えにだけ入る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub meters: Option<Meters>,
}

/// 音声の依頼を断った理由の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AudioRefusalReason {
    /// 音声デバイスを持つのは、起動中のアプリだけ (プロジェクトファイルに対しては実行できない)。
    NeedsApp,
    /// `audio_set` に、変えるものが 1 つもない。
    EmptyChange,
    /// その `id` のデバイスは、いまはいない (一覧を見たあとで抜かれた、など)。
    UnknownDevice,
    /// 出力デバイスが 1 つもない。
    NoDevice,
    /// そのデバイスは、そのサンプルレートを受け付けない。
    UnsupportedSampleRate,
    /// そのデバイスは、その大きさのバッファを受け付けない。
    UnsupportedBuffer,
    /// デバイスの一覧を取れなかった。
    DevicesUnavailable,
    /// `meters`: 音は出ているが、読むたびに音声スレッドの書き込みと重なって、大きさを読めなかった (無音ではない)。
    MetersBusy,
    /// 検査は通ったが、デバイスを開けなかった (止めた流れは無い: 音声が動いていないときの `audio_set`)。
    OpenFailed,
    /// 音声の依頼に、文書の前提 (`expected_document` / `expected_revision`) が付いていた。音声の設定は文書の外に
    /// あるので、前提にできない (黙って読み飛ばさない)。
    Precondition,
}

/// 音声の依頼を断った。何も変わっていない (設定も、設定ファイルも。動いていた流れは、動いたまま)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct AudioRefusal {
    pub reason: AudioRefusalReason,
    pub message: String,
}

impl AudioRefusal {
    /// 文書の前提が付いていた。
    #[must_use]
    pub fn precondition() -> Self {
        Self {
            reason: AudioRefusalReason::Precondition,
            message: "audio settings are not part of a document: send audio_set / audio_restart \
                      without expected_document and expected_revision"
                .to_owned(),
        }
    }

    /// 起動中のアプリが要る。
    #[must_use]
    pub fn needs_app() -> Self {
        Self {
            reason: AudioRefusalReason::NeedsApp,
            message: "audio devices belong to the running app, not to a project file: use --live"
                .to_owned(),
        }
    }
}
