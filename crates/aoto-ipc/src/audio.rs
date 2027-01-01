//! 音声デバイスの設定と状態。依頼 ([`crate::Request`] の `audio_*`) と、その答え ([`AudioReport`]) の型。
//!
//! 音声デバイスの設定は、アプリの設定 ([`crate::RequestClass::Settings`]): プロジェクトにも Undo の履歴にも入らず、
//! プロジェクトの revision を進めない。覚えておく場所は、アプリの設定ファイル (アプリ本体が決める)。
//!
//! ここにあるのは型だけ。何を開くか・どう立て直すかを決めるのは、アプリ本体 (`apps/desktop/src-tauri`)。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::long_sounds::LongSounds;
use crate::meters::Meters;
use crate::midi::MidiStatus;
use crate::preview::Preview;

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

/// 左右を出す、出力チャンネルの組。`1/2`・`3/4`・`5/6` … (1 始まりの奇数と、その次)。
///
/// JSON・CLI・設定ファイルとも、`"3/4"` と書く。この形でない組 (`2/3`、`4/3`、`0/1`、`03/04`) は、読むときに断るので、
/// 値として存在しない。デバイスにその組があるかは、デバイスのチャンネル数で決まる ([`ChannelPair::is_on`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, type = "`${number}/${number}`")
)]
#[serde(try_from = "String", into = "String")]
pub struct ChannelPair {
    /// 左の番号 (1 始まりの奇数。[`u16::MAX`] より小さい)。
    left: u16,
}

impl ChannelPair {
    /// 最初の組。既定。
    pub const FIRST: Self = Self { left: 1 };

    /// `channels` チャンネルのデバイスにある組 (番号の順)。最後に 1 つ余るチャンネルは、組にならない。
    /// モノラルのデバイスには、1 つもない。
    pub fn all(channels: u16) -> impl Iterator<Item = Self> {
        (1..channels).step_by(2).map(|left| Self { left })
    }

    /// `channels` チャンネルのデバイスに、この組があるか。
    #[must_use]
    pub const fn is_on(self, channels: u16) -> bool {
        self.left < channels
    }

    /// 左のチャンネルの、フレームの中での位置 (0 始まり)。右は、その次。
    #[must_use]
    pub const fn offset(self) -> u16 {
        self.left - 1
    }
}

impl Default for ChannelPair {
    fn default() -> Self {
        Self::FIRST
    }
}

impl fmt::Display for ChannelPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.left, u32::from(self.left) + 1)
    }
}

/// 出力チャンネルの組として読めなかった。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("\"{0}\" is not a pair of output channels: write an odd channel and the next one, like 1/2 or 3/4")]
pub struct NotAPair(String);

impl FromStr for ChannelPair {
    type Err = NotAPair;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.split_once('/')
            .and_then(|(left, _)| left.parse().ok())
            .filter(|left: &u16| left % 2 == 1 && *left < u16::MAX)
            .map(|left| Self { left })
            // 書き方は 1 通り: 書き戻して同じにならないもの (`3/5`、`03/4`、`+3/4`) は、読まない。
            .filter(|pair| pair.to_string() == text)
            .ok_or_else(|| NotAPair(text.to_owned()))
    }
}

impl TryFrom<String> for ChannelPair {
    type Error = NotAPair;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ChannelPair> for String {
    fn from(pair: ChannelPair) -> Self {
        pair.to_string()
    }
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

/// 録音する入力チャンネル。`1`・`2` … (モノラル) か、隣り合う 2 つの `1/2`・`2/3` … (ステレオ)。
///
/// JSON・CLI・設定ファイルとも、この書き方の文字列。デバイスにそのチャンネルがあるかは、録音を始めるときと、選ぶときに確かめる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
#[serde(try_from = "String", into = "String")]
pub struct InputChannels {
    /// 最初の番号 (1 始まり)。
    first: u16,
    stereo: bool,
}

impl InputChannels {
    /// 最初のチャンネルだけ。既定: 入力が 1 つしかないマイクでも使える。
    pub const FIRST: Self = Self {
        first: 1,
        stereo: false,
    };

    /// フレームの中での、最初の位置 (0 始まり)。
    #[must_use]
    pub const fn offset(self) -> u16 {
        self.first - 1
    }

    /// 録るチャンネルの数 (1 か 2)。
    #[must_use]
    pub const fn count(self) -> u16 {
        if self.stereo {
            2
        } else {
            1
        }
    }

    /// `channels` チャンネルのデバイスに、全部あるか。
    #[must_use]
    pub const fn is_on(self, channels: u16) -> bool {
        self.offset() as u32 + self.count() as u32 <= channels as u32
    }
}

impl Default for InputChannels {
    fn default() -> Self {
        Self::FIRST
    }
}

impl fmt::Display for InputChannels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.first)?;
        if self.stereo {
            write!(f, "/{}", u32::from(self.first) + 1)?;
        }
        Ok(())
    }
}

/// 入力チャンネルとして読めなかった。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("\"{0}\" is not an input: write one channel, like 1, or two next to each other, like 1/2")]
pub struct NotAnInput(String);

impl FromStr for InputChannels {
    type Err = NotAnInput;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (first, stereo) = text
            .split_once('/')
            .map_or((text, false), |(first, _)| (first, true));
        first
            .parse()
            .ok()
            .filter(|first| (1..u16::MAX).contains(first))
            .map(|first| Self { first, stereo })
            // 書き方は 1 通り ([`ChannelPair`] と同じ)。
            .filter(|channels| channels.to_string() == text)
            .ok_or_else(|| NotAnInput(text.to_owned()))
    }
}

impl TryFrom<String> for InputChannels {
    type Error = NotAnInput;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<InputChannels> for String {
    fn from(channels: InputChannels) -> Self {
        channels.to_string()
    }
}

/// 録音に使う入力の設定。入力の流れが開くのは、録音のあいだだけ。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct InputSettings {
    /// 入力デバイス。`default` は、録音を始めるときの、システムの既定の入力。
    pub device: DeviceChoice,
    pub channels: InputChannels,
    /// デバイスの言う遅れだけでは残るずれの、手での直し (入力のフレーム)。正なら、録った音をそのぶん前に出す。
    pub offset_frames: i32,
}

impl InputSettings {
    /// ずらしの上限 (フレーム。どちらの向きも)。48 kHz で 1 秒: これより大きいずれは、デバイスの遅れではない。
    pub const MAX_OFFSET_FRAMES: i32 = 48_000;

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// [`InputSettings`] のうち、変えるものだけ。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct InputChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub device: Option<DeviceChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub channels: Option<InputChannels>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub offset_frames: Option<i32>,
}

impl InputChange {
    /// 何も変えないか。
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.device.is_none() && self.channels.is_none() && self.offset_frames.is_none()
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
    /// 左右を出す、出力チャンネルの組。これが無い (組を選べる前の) 設定ファイルは、`1/2`。
    #[serde(default)]
    pub pair: ChannelPair,
    /// 録音に使う入力。既定のままなら書かない: 選ばないうちは、前の aoto も設定ファイルを読める。
    #[serde(default, skip_serializing_if = "InputSettings::is_default")]
    #[cfg_attr(feature = "ts", ts(as = "Option<InputSettings>", optional))]
    pub input: InputSettings,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pair: Option<ChannelPair>,
    #[serde(default, skip_serializing_if = "InputChange::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<InputChange>", optional))]
    pub input: InputChange,
}

impl AudioChange {
    /// 何も変えない依頼か。
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.device.is_none()
            && self.sample_rate.is_none()
            && self.buffer.is_none()
            && self.pair.is_none()
            && self.input.is_empty()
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
            pair: self.pair.unwrap_or(settings.pair),
            input: InputSettings {
                device: (self.input.device.clone())
                    .unwrap_or_else(|| settings.input.device.clone()),
                channels: self.input.channels.unwrap_or(settings.input.channels),
                offset_frames: (self.input.offset_frames).unwrap_or(settings.input.offset_frames),
            },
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
    /// 出力のチャンネル数。選べる組 ([`ChannelPair`]) は、これで決まる。
    pub channels: u16,
    /// いまのサンプルレート (Hz)。`sample_rate` を `default` にすると、これで開く。
    pub sample_rate: u32,
    /// 選べるサンプルレート (Hz。小さい順)。
    pub sample_rates: Vec<u32>,
    /// 選べるバッファの大きさ。デバイスが言わなければ null (`default` だけが選べる)。
    pub buffer_frames: Option<BufferRange>,
}

/// 入力デバイス 1 つ (`audio_devices` の答え)。録るレートは、いつもデバイスのいまのレート。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InputDevice {
    /// `audio_set` の `input.device` に書く名前。
    pub id: String,
    pub name: String,
    /// いま、システムの既定の入力か。
    pub is_default: bool,
    pub channels: u16,
    pub sample_rate: u32,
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
    /// 流れの設定が無効になった (デバイスのレートかチャンネル数が外から変えられた、既定の出力が替わった)。開き直している。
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
    /// いま左右を出している組。選んである組 ([`AudioSettings::pair`]) がこのデバイスに無ければ、`1/2`。
    /// ほかのチャンネルは無音。モノラルのデバイスでは null (左右の平均を、その 1 チャンネルに出す)。
    pub pair: Option<ChannelPair>,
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
    /// デバイスのチャンネル数が、外から変えられた (機器セットの組み替えなど)。
    ChannelsChanged,
    /// 自分で立て直した (既定の出力へ移った、新しいレートで開き直した、戻ってきたデバイスを開いた)。
    Recovered,
    /// 選んであるレート・バッファ・出力チャンネルの組のどれかを、いまのデバイスが受け付けないので、デバイスの既定で開いた (設定は変えていない)。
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// 鳴らしながら少しずつ読む音の、うまくいっていないこと。
    #[serde(default)]
    pub long_sounds: LongSounds,
    /// 入力の音を聞いているか。
    pub monitoring: Monitoring,
    /// 試し聞き。
    pub preview: Preview,
}

/// 入力の音を聞いているか (`monitor_listen`)。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Monitoring {
    #[serde(flatten)]
    pub state: MonitorState,
    /// マイクからスピーカーまでの遅れ (ミリ秒。デバイスと、曲のデバイスの先読みも入れて)。聞いていないか、分からなければ null。
    pub latency_ms: Option<u32>,
    /// 聞き始めてから、入力が間に合わずに、音が途切れた回数。
    pub underruns: u32,
    /// 聞き始めてから、音がたまりすぎて、捨てた回数。
    pub overruns: u32,
    /// 頼まれるか、取り消されるたびに進む番号。聞き始めるよう頼むときに添える (`monitor_listen` の `turn`)。
    pub turn: u32,
}

/// [`Monitoring`] の、いま。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MonitorState {
    /// 頼まれていない。
    #[default]
    Off,
    /// 頼まれているが、聞くトラックがない。入力は、このために開いてはいない。
    Idle,
    /// 入力を開いている (macOS が、マイクを使ってよいかを尋ねていることもある)。
    Opening,
    /// 入力の音が、聞くトラックに届いている。
    On,
    /// 入力を使えなくなって、やめた。もう 1 度頼まれるまで、開かない。
    Failed { refusal: AudioRefusal },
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
    /// `sound_play` への答えにだけ入る: 起動中のアプリが、これから出力で鳴らす。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub audible: Option<bool>,
    pub status: AudioStatus,
    /// 出力デバイスの一覧。`audio_devices` への答えにだけ入る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub devices: Option<Vec<AudioDevice>>,
    /// 入力デバイスの一覧。`audio_devices` への答えにだけ入る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub inputs: Option<Vec<InputDevice>>,
    /// いま出ている音の大きさ。`meters` への答えにだけ入る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub meters: Option<Meters>,
    /// MIDI の入力の状態。`midi_*` への答えにだけ入る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub midi: Option<MidiStatus>,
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
    /// そのデバイスに、その出力チャンネルの組は無い。
    UnsupportedPair,
    /// デバイスの一覧を取れなかった。
    DevicesUnavailable,
    /// `meters`: 音は出ているが、読むたびに音声スレッドの書き込みと重なって、大きさを読めなかった (無音ではない)。
    MetersBusy,
    /// 検査は通ったが、デバイスを開けなかった (止めた流れは無い: 音声が動いていないときの `audio_set`)。
    OpenFailed,
    /// `midi_set`: その `id` の MIDI の入力は、いまはない。
    UnknownMidiInput,
    /// MIDI の入力の一覧を取れなかった。
    MidiUnavailable,
    /// `midi_send` のバイト列が、aoto の読む MIDI のメッセージの並びではない (1 つも流していない)。
    BadMidi,
    /// 録音: 出力の流れが動いていない (曲の位置を決める時計がない)。
    NotPlaying,
    /// 録音: 前の録音の入力が、まだ閉じきっていない。
    InputBusy,
    /// 選んだ入力チャンネルが、その入力デバイスに無い。
    UnsupportedInput,
    /// 録音のずらしが、上限を超えている。
    BadOffset,
    /// OS が、aoto にマイクを使うことを許可していない。システム設定で許可してから、もう 1 度録音する。
    PermissionDenied,
    /// 録音の途中で、入力デバイスがいなくなったか、形が変わった。
    InputLost,
    /// 音声の依頼に、文書の前提 (`expected_document` / `expected_revision`) が付いていた。音声の設定は文書の外に
    /// あるので、前提にできない (黙って読み飛ばさない)。
    Precondition,
    /// `monitor_listen` で聞き始める依頼に、文書 (`expected_document`) と番号 (`turn`) がないか、番号が古い: 頼んだあとで、聞くのを
    /// やめたか、入力を失った。遅れて届いた依頼で、マイクの音を出さないため。
    StaleListen,
    /// 試し聞き: 録音している (マイクに入り、弾いている人の邪魔になる)。
    Recording,
    /// 試し聞き: 前の音のディスクが、まだ答えない。答えるまで、次の音は読めない。
    SoundNotAnswering,
    /// 試し聞きの大きさが、選べる範囲 ([`crate::PreviewSettings::LEVELS`]) の外。
    BadLevel,
    /// `pad_play`: そのパッドは、いまは鳴らない (ミュート、音がない、読み込めていない、音源がドラムでない)。
    PadSilent,
}

/// 音声の依頼を断った。何も変わっていない (設定も、設定ファイルも。動いていた流れは、動いたまま)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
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
            message: "audio and MIDI are not part of a document: send audio_* / midi_* \
                      without expected_document and expected_revision"
                .to_owned(),
        }
    }

    /// 録音しているので、試し聞きを鳴らさない。
    #[must_use]
    pub fn recording() -> Self {
        Self {
            reason: AudioRefusalReason::Recording,
            message: "a recording is running, and a preview would be heard over it: stop the \
                      recording first"
                .to_owned(),
        }
    }

    /// 頼まれたパッドは、いまは鳴らない。`why` は、その理由と直し方。
    #[must_use]
    pub fn silent_pad(why: &str) -> Self {
        Self {
            reason: AudioRefusalReason::PadSilent,
            message: format!("the pad was not played: {why}"),
        }
    }

    /// 聞き始める依頼が、いまの状態を見て送られたものではない。`turn` は、いまの番号 (分かれば)。
    #[must_use]
    pub fn stale_listen(turn: Option<u32>) -> Self {
        let now = turn.map_or_else(String::new, |turn| format!(" (it is {turn} now)"));
        Self {
            reason: AudioRefusalReason::StaleListen,
            message: format!(
                "starting to hear the input needs --expected-document (\"document\" of show) and \
                 --turn (\"monitoring\".\"turn\" of audio-status){now}, so that a request that arrives \
                 late cannot open the microphone: read them again, then ask again"
            ),
        }
    }

    /// 起動中のアプリが要る。
    #[must_use]
    pub fn needs_app() -> Self {
        Self {
            reason: AudioRefusalReason::NeedsApp,
            message: "audio and MIDI devices belong to the running app, not to a project file: use --live"
                .to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_is_written_one_way_and_anything_else_is_not_a_pair() {
        for (text, offset) in [
            ("1/2", 0),
            ("3/4", 2),
            ("31/32", 30),
            ("65533/65534", 65_532),
        ] {
            let pair: ChannelPair = text.parse().expect(text);
            assert_eq!((pair.to_string().as_str(), pair.offset()), (text, offset));
            let json = serde_json::to_string(&pair).expect("json");
            assert_eq!(json, format!("\"{text}\""));
            assert_eq!(
                serde_json::from_str::<ChannelPair>(&json).expect("json"),
                pair
            );
        }
        for text in [
            "",
            "/",
            "1",
            "1/",
            "/2",
            "0/1",
            "2/3",
            "2/1",
            "1/1",
            "1/3",
            "3/5",
            "01/2",
            "1/02",
            "+1/2",
            "-1/0",
            " 1/2",
            "1/2 ",
            "1 / 2",
            "1/2/3",
            "1-2",
            "1.0/2",
            "default",
            "65535/65536",
            "65537/65538",
            "99999999999999999999/1",
            "１/２",
        ] {
            let error = text.parse::<ChannelPair>().expect_err(text);
            assert!(error.to_string().contains("like 1/2 or 3/4"), "{error}");
            let json = serde_json::to_string(text).expect("json");
            assert!(
                serde_json::from_str::<ChannelPair>(&json).is_err(),
                "{json}"
            );
        }
        for json in ["null", "1", "[1,2]", "{\"left\":2}", "true"] {
            assert!(serde_json::from_str::<ChannelPair>(json).is_err(), "{json}");
        }
    }

    #[test]
    fn the_pairs_of_a_device_come_from_its_channel_count_and_a_last_single_channel_is_not_one() {
        let pairs = |channels| {
            let pairs: Vec<String> = ChannelPair::all(channels).map(String::from).collect();
            pairs.join(" ")
        };
        assert_eq!(pairs(0), "");
        assert_eq!(pairs(1), "");
        assert_eq!(pairs(2), "1/2");
        assert_eq!(pairs(3), "1/2");
        assert_eq!(pairs(4), "1/2 3/4");
        assert_eq!(pairs(5), "1/2 3/4");
        assert_eq!(pairs(6), "1/2 3/4 5/6");
        assert_eq!(ChannelPair::all(32).count(), 16);
        for channels in (0..=40).chain([u16::MAX - 1, u16::MAX]) {
            let listed: Vec<ChannelPair> = ChannelPair::all(channels).collect();
            for pair in ChannelPair::all(u16::MAX).take(24) {
                assert_eq!(
                    pair.is_on(channels),
                    listed.contains(&pair),
                    "{pair} on {channels}"
                );
            }
            assert!(listed.iter().all(|pair| pair.is_on(channels)));
        }
    }
}
