//! MIDI の割り当て: どのつまみ・パッドが、プロジェクトの何を動かすか。
//!
//! # 置き場所
//!
//! 割り当ては **プロジェクトの一部** ([`crate::Project::mappings`])。編集で足し引きし、Undo で戻り、ファイルに残る。
//! 指す先が、どれもこのプロジェクトの ID (トラック、デバイス、シーン、マクロ) だから: アプリの設定に置くと、別の曲を開いたとたんに
//! 意味を失う。Ableton Live も、割り当てをセットに保存する。指す先が消えれば割り当ても一緒に消え、Undo で一緒に戻る。
//!
//! # 出どころ ([`MapSource`]) と先 ([`MapTarget`])
//!
//! | 先 | CC | ノート |
//! | --- | --- | --- |
//! | 値 (パラメータ、音量、パン、センド、マスター、ラックのマクロ) | 0 から 127 を、範囲 ([`MapRange`]) に広げる | 割り当てられない |
//! | 操作 (起動、停止、再生、アーム、ミュート、ソロ) | 64 以上になったとき | 押したとき |
//!
//! 出どころは、同じものをいくつの先に割り当ててもよい (1 つのつまみで 2 つを動かせる)。同じ組をもう 1 度は、断る。
//!
//! 7 bit の値の読み方は 1 つ ([`share_of`]): 0 が始まり、127 が終わり、**64 がちょうど真ん中** (パンの中央に止まれる)。

use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::change::Change;
use crate::command::{Command, CommandError};
use crate::ids::{
    driven_device, DeviceId, DeviceRef, Host, InvalidSelector, MacroId, MacroRef, MappingId,
    SceneId, SceneRef, TrackId, TrackRef,
};
use crate::midi::MidiMessage;
use crate::mixer::MixParam;
use crate::parameters::{ParamError, ParamId, ParamValue, Range, Scaling};
use crate::project::{Project, SameBits};
use crate::routing::RoutingError;
use crate::value_error::ValueError;

/// プロジェクト 1 つの割り当ての数の上限。
pub const MAX_MAPPINGS: usize = 512;
/// 入力の名前の長さの上限 (バイト)。
pub const MAX_INPUT_BYTES: usize = 128;
/// 割り当てられる CC の番号の上限。120 からは、値ではなく命令 (すべての音を切る、など)。
pub const MAX_MAPPED_CC: u8 = 119;
/// CC で操作を割り当てたとき、押したと数える値 (これ以上)。サステインペダルの決まりと同じ。
pub const PRESSED_FROM: u8 = 64;

/// つまみかパッドか。番号は、機器が送る数のまま (0 から)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum MapControl {
    /// コントロールチェンジ (つまみ、フェーダー、ボタン)。
    Cc(u8),
    /// ノート (パッド、鍵盤)。
    Note(u8),
}

/// 割り当ての出どころ。
///
/// CLI では `<チャンネル>/cc/<番号>` か `<チャンネル>/note/<番号>`。決まった入力だけにするなら、うしろに `/<入力の id>`
/// (`1/cc/74/101`)。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct MapSource {
    /// 入力の `id` (`midi-status` の。つなぎ直しても変わらない)。null なら、どの入力でも。
    pub input: Option<String>,
    /// チャンネル (1 から 16)。
    pub channel: u8,
    pub control: MapControl,
}

/// 値の範囲。`from` が 0、`to` が 127 のときの値。`from` のほうが大きければ、逆向き。
/// 単位は先のもの (dB、Hz)。選択肢のパラメータでは、選択肢の番号 (1 始まり)。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct MapRange {
    pub from: f32,
    pub to: f32,
}

impl PartialEq for MapRange {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self { from, to } = self;
        from.same_bits(&other.from) && to.same_bits(&other.to)
    }
}

/// 割り当ての先。`T` / `D` / `S` / `M` は、トラック・デバイス・シーン・マクロの指し方: プロジェクトの中では ID、コマンドでは番号か ID。
///
/// `/` で区切って書く (CLI): `device_param/1/3/cutoff_hz`、`device_param/master/1/lim_ceiling_db`、`track_mix/1/pan`、`send_level/1/7`、`master_volume`、
/// `clip_launch/1/2` (トラック / シーン)、`scene_launch/2`、`track_stop/1`、`play_stop`、`transport_start`、`transport_stop`、
/// `track_arm/1`、`track_mute/1`、`track_off/1`、`track_solo/1`、`macro/1/1.2` (ラック 1 のマクロ 2)、`macro/master/id:30`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum MapTarget<T, D, S, M> {
    /// デバイスのパラメータ。マスターのデバイスなら、`track` は `master`。
    DeviceParam {
        track: Host<T>,
        device: D,
        param: ParamId,
    },
    /// ストリップの音量・パン。
    TrackMix {
        track: T,
        param: MixParam,
    },
    /// センドの量 (もうあるセンドだけ)。
    SendLevel {
        track: T,
        to: T,
    },
    /// マスターの音量。
    MasterVolume,
    /// ラックのマクロの位置 (0 から 1)。回すと、`macro-set` と同じく、先のすべてが動く。先のないマクロにも割り当てられる。
    Macro {
        track: Host<T>,
        r#macro: M,
    },
    /// スロットのクリップの起動。クリップではなくスロットを指すので、クリップを置き換えても続く。空なら、トラックを止める
    /// (画面でスロットを押したのと同じ)。
    ClipLaunch {
        track: T,
        scene: S,
    },
    /// シーンの起動。
    SceneLaunch {
        scene: S,
    },
    /// トラックを、次の境界で止める。
    TrackStop {
        track: T,
    },
    /// 再生する・止める (切り替え)。
    PlayStop,
    TransportStart,
    TransportStop,
    /// 押すたびに、アームを切り替える。
    TrackArm {
        track: T,
    },
    /// 押すたびに、ミュートを切り替える。
    TrackMute {
        track: T,
    },
    /// 押すたびに、オフを切り替える。
    TrackOff {
        track: T,
    },
    /// 押すたびに、ソロを切り替える。
    TrackSolo {
        track: T,
    },
}

/// プロジェクトの中の割り当ての先 (ID で指す)。
pub type MappedTo = MapTarget<TrackId, DeviceId, SceneId, MacroId>;
/// コマンドの中の割り当ての先 (番号か ID で指す)。
pub type MapTargetRef = MapTarget<TrackRef, DeviceRef, SceneRef, MacroRef>;

/// 割り当て 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub id: MappingId,
    pub source: MapSource,
    pub target: MappedTo,
    /// 値の範囲。操作の割り当てでは null。
    pub range: Option<MapRange>,
}

// ---- 出どころ ----

impl MapSource {
    /// 番号が、範囲の中にあるか。
    ///
    /// # Errors
    ///
    /// チャンネル・番号・入力の名前の長さが、範囲の外のとき。
    pub fn check(&self) -> Result<(), CommandError> {
        let Self {
            input,
            channel,
            control,
        } = self;
        if !(1..=16).contains(channel) {
            return Err(ValueError::MidiChannel { found: *channel }.into());
        }
        if input
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > MAX_INPUT_BYTES)
        {
            return Err(ValueError::MidiInput.into());
        }
        match control {
            MapControl::Cc(number) if *number > MAX_MAPPED_CC => {
                Err(ValueError::MidiCc { found: *number }.into())
            }
            MapControl::Note(number) if *number > 127 => {
                Err(ValueError::MidiNote { found: *number }.into())
            }
            MapControl::Cc(_) | MapControl::Note(_) => Ok(()),
        }
    }

    /// 入力 `input` から届いた、チャンネル `channel` (1 始まり) の `control` が、この出どころか。
    #[must_use]
    pub fn matches(&self, input: Option<&str>, channel: u8, control: MapControl) -> bool {
        self.channel == channel
            && self.control == control
            && self.input.as_deref().is_none_or(|own| Some(own) == input)
    }

    /// 1 つのつまみが、2 つの出どころの両方に当たりうるか (同じ番号で、入力が同じか、片方が「どの入力でも」)。
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        let inputs = self.input.is_none() || other.input.is_none() || self.input == other.input;
        inputs && (self.channel, self.control) == (other.channel, other.control)
    }
}

/// MIDI のメッセージが動かすつまみかパッドと、その値 (ノートは強さ。離したら 0)。割り当てられないものは `None`。
#[must_use]
pub fn control_of(message: MidiMessage) -> Option<(u8, MapControl, u8)> {
    match message {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity,
        } => Some((channel + 1, MapControl::Note(key), velocity)),
        MidiMessage::NoteOff { channel, key } => Some((channel + 1, MapControl::Note(key), 0)),
        MidiMessage::Control {
            channel,
            controller,
            value,
        } if controller <= MAX_MAPPED_CC => Some((channel + 1, MapControl::Cc(controller), value)),
        MidiMessage::Control { .. } | MidiMessage::Bend { .. } => None,
    }
}

impl fmt::Display for MapSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, number) = match self.control {
            MapControl::Cc(number) => ("cc", number),
            MapControl::Note(number) => ("note", number),
        };
        write!(f, "{}/{kind}/{number}", self.channel)?;
        match &self.input {
            Some(input) => write!(f, "/{input}"),
            None => Ok(()),
        }
    }
}

impl FromStr for MapSource {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || {
            InvalidSelector::expected(
                "a control as <channel>/cc/<number> or <channel>/note/<number>, optionally followed by /<input id>",
                text,
            )
        };
        let mut words = text.splitn(4, '/');
        let mut word = || words.next();
        let (channel, kind, number) = (word(), word(), word());
        let input = word().map(str::to_owned);
        let read = |word: Option<&str>| word.and_then(|word| word.parse::<u8>().ok());
        let number = read(number).ok_or_else(wrong)?;
        Ok(Self {
            input,
            channel: read(channel).ok_or_else(wrong)?,
            control: match kind {
                Some("cc") => MapControl::Cc(number),
                Some("note") => MapControl::Note(number),
                _ => return Err(wrong()),
            },
        })
    }
}

// ---- 値 ----

/// 7 bit の値の、範囲の中の位置 (0 から 1)。0 が 0、64 がちょうど 1/2、127 が 1。
#[must_use]
pub fn share_of(value: u8) -> f64 {
    let value = f64::from(value.min(127));
    if value <= 64.0 {
        value / 128.0
    } else {
        0.5 + (value - 64.0) / 126.0
    }
}

/// 値の先の、値の決まり。デバイスのパラメータか、ストリップ (センドとマスターも、ストリップの音量と同じ) か、マクロの位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dial {
    Param(ParamId),
    Mix(MixParam),
    Macro,
}

impl Dial {
    /// 目盛り、端、整数だけか。選択肢は、番号 (1 始まり) の整数として数える。
    fn scale(self) -> (Scaling, MapRange, bool) {
        match self {
            Self::Mix(param) => {
                let descriptor = param.descriptor();
                let (from, to) = (descriptor.min, descriptor.max);
                (descriptor.scaling, MapRange { from, to }, false)
            }
            Self::Macro => (Scaling::Linear, MapRange { from: 0.0, to: 1.0 }, false),
            Self::Param(param) => {
                let descriptor = param.descriptor();
                let (from, to, whole) = match descriptor.range {
                    Range::Number {
                        min, max, integer, ..
                    } => (min, max, integer),
                    Range::Choice { choices } => {
                        let count = u8::try_from(choices.len()).unwrap_or(u8::MAX);
                        (1.0, f32::from(count), true)
                    }
                };
                (descriptor.scaling, MapRange { from, to }, whole)
            }
        }
    }

    /// 端から端まで。
    pub(crate) fn full(self) -> MapRange {
        self.scale().1
    }

    fn check(self, range: MapRange) -> Result<(), CommandError> {
        let (_, full, whole) = self.scale();
        for value in [range.from, range.to] {
            if !(full.from..=full.to).contains(&value) || (whole && value.fract() != 0.0) {
                return Err(ValueError::MapRange {
                    whole,
                    from: full.from,
                    to: full.to,
                    found: value,
                }
                .into());
            }
        }
        Ok(())
    }

    /// `range` の中の、位置 `share` (0 から 1) の値。
    pub(crate) fn at(self, range: MapRange, share: f64) -> f32 {
        let (scaling, _, whole) = self.scale();
        // 端は、書いてある値そのもの (計算の誤差を入れない)。
        if share <= 0.0 {
            return range.from;
        }
        if share >= 1.0 {
            return range.to;
        }
        let (from, to) = (f64::from(range.from), f64::from(range.to));
        let value = match scaling {
            Scaling::Logarithmic => from * (to / from).powf(share),
            Scaling::Linear | Scaling::Discrete => from + (to - from) * share,
        };
        let value = if whole { value.round() } else { value };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "範囲の中の値を f32 に丸めるだけ"
        )]
        let value = value as f32;
        value.clamp(range.from.min(range.to), range.from.max(range.to))
    }

    /// `value` の、`range` の中の位置 (0 から 1。外の値は、近いほうの端)。
    pub(crate) fn share(self, range: MapRange, value: f32) -> f64 {
        let (scaling, ..) = self.scale();
        let of = |value: f32| match scaling {
            Scaling::Logarithmic => f64::from(value).max(f64::MIN_POSITIVE).ln(),
            Scaling::Linear | Scaling::Discrete => f64::from(value),
        };
        let (from, to) = (of(range.from), of(range.to));
        if from.same_bits(&to) {
            return 0.0;
        }
        ((of(value) - from) / (to - from)).clamp(0.0, 1.0)
    }
}

// ---- 先 ----

impl<T, D, S, M> MapTarget<T, D, S, M> {
    fn dial(&self) -> Option<Dial> {
        match self {
            Self::DeviceParam { param, .. } => Some(Dial::Param(*param)),
            Self::TrackMix { param, .. } => Some(Dial::Mix(*param)),
            Self::SendLevel { .. } | Self::MasterVolume => Some(Dial::Mix(MixParam::VolumeDb)),
            Self::Macro { .. } => Some(Dial::Macro),
            Self::ClipLaunch { .. }
            | Self::SceneLaunch { .. }
            | Self::TrackStop { .. }
            | Self::PlayStop
            | Self::TransportStart
            | Self::TransportStop
            | Self::TrackArm { .. }
            | Self::TrackMute { .. }
            | Self::TrackOff { .. }
            | Self::TrackSolo { .. } => None,
        }
    }

    /// 動かせる範囲のすべて。操作なら `None`。
    #[must_use]
    pub fn full_range(&self) -> Option<MapRange> {
        self.dial().map(Dial::full)
    }

    /// 押したときのコマンド ([`Mapping::press`]) が、編集か。値の先と、再生の操作なら偽。
    #[must_use]
    pub const fn is_edit(&self) -> bool {
        match self {
            Self::TrackArm { .. }
            | Self::TrackMute { .. }
            | Self::TrackOff { .. }
            | Self::TrackSolo { .. } => true,
            Self::DeviceParam { .. }
            | Self::TrackMix { .. }
            | Self::SendLevel { .. }
            | Self::MasterVolume
            | Self::Macro { .. }
            | Self::ClipLaunch { .. }
            | Self::SceneLaunch { .. }
            | Self::TrackStop { .. }
            | Self::PlayStop
            | Self::TransportStart
            | Self::TransportStop => false,
        }
    }

    /// `control` を割り当てられるか。ノートは、操作にだけ。
    ///
    /// # Errors
    ///
    /// 値の先に、ノートを割り当てようとしたとき。
    pub fn accepts(&self, control: MapControl) -> Result<(), CommandError> {
        if self.dial().is_some() && matches!(control, MapControl::Note(_)) {
            return Err(ValueError::NoteSetsNoValue.into());
        }
        Ok(())
    }

    /// 指し方を読み替える。
    fn resolve<T2, D2, S2, M2, E>(
        self,
        track: impl Fn(T) -> Result<T2, E>,
        device: impl FnOnce(D) -> Result<D2, E>,
        scene: impl FnOnce(S) -> Result<S2, E>,
        knob: impl FnOnce(M) -> Result<M2, E>,
    ) -> Result<MapTarget<T2, D2, S2, M2>, E> {
        Ok(match self {
            Self::DeviceParam {
                track: on,
                device: of,
                param,
            } => MapTarget::DeviceParam {
                track: on.resolve(track)?,
                device: device(of)?,
                param,
            },
            Self::TrackMix { track: on, param } => MapTarget::TrackMix {
                track: track(on)?,
                param,
            },
            Self::SendLevel { track: on, to } => MapTarget::SendLevel {
                track: track(on)?,
                to: track(to)?,
            },
            Self::MasterVolume => MapTarget::MasterVolume,
            Self::Macro { track: on, r#macro } => MapTarget::Macro {
                track: on.resolve(track)?,
                r#macro: knob(r#macro)?,
            },
            Self::ClipLaunch {
                track: on,
                scene: at,
            } => MapTarget::ClipLaunch {
                track: track(on)?,
                scene: scene(at)?,
            },
            Self::SceneLaunch { scene: at } => MapTarget::SceneLaunch { scene: scene(at)? },
            Self::TrackStop { track: on } => MapTarget::TrackStop { track: track(on)? },
            Self::PlayStop => MapTarget::PlayStop,
            Self::TransportStart => MapTarget::TransportStart,
            Self::TransportStop => MapTarget::TransportStop,
            Self::TrackArm { track: on } => MapTarget::TrackArm { track: track(on)? },
            Self::TrackMute { track: on } => MapTarget::TrackMute { track: track(on)? },
            Self::TrackOff { track: on } => MapTarget::TrackOff { track: track(on)? },
            Self::TrackSolo { track: on } => MapTarget::TrackSolo { track: track(on)? },
        })
    }
}

impl MappedTo {
    /// 同じものを、コマンドの指し方で。
    #[must_use]
    pub fn by_id(self) -> MapTargetRef {
        let named: Result<MapTargetRef, std::convert::Infallible> = self.resolve(
            |id| Ok(id.into()),
            |id| Ok(id.into()),
            |id| Ok(id.into()),
            |id| Ok(MacroRef::Id { id }),
        );
        match named {
            Ok(named) => named,
        }
    }
}

impl Mapping {
    /// 7 bit の値 `value` のときに、先が取る値。操作の割り当てなら `None`。
    #[must_use]
    pub fn value_at(&self, value: u8) -> Option<ParamValue> {
        let (dial, range) = (self.target.dial()?, self.range?);
        let number = dial.at(range, share_of(value));
        let Dial::Param(param) = dial else {
            return Some(ParamValue::Number(number));
        };
        match param.descriptor().range {
            Range::Number { .. } => Some(ParamValue::Number(number)),
            Range::Choice { choices } => {
                let mut numbered = (1u8..).zip(choices);
                let found = numbered.find(|(index, _)| f32::from(*index) >= number);
                found.map(|(_, choice)| *choice)
            }
        }
    }

    /// 先のいまの値の、範囲の中の位置 (0 から 1。範囲の外の値は、近いほうの端)。操作の割り当てか、先がなければ `None`。
    #[must_use]
    pub fn place(&self, project: &Project) -> Option<f64> {
        let (dial, range) = (self.target.dial()?, self.range?);
        let current = self.current(project)?;
        let number = match (current, dial) {
            (ParamValue::Number(number), _) => number,
            (choice, Dial::Param(param)) => match param.descriptor().range {
                Range::Choice { choices } => {
                    let mut numbered = (1u8..).zip(choices);
                    f32::from(numbered.find(|(_, known)| **known == choice)?.0)
                }
                Range::Number { .. } => return None,
            },
            (_, Dial::Mix(_) | Dial::Macro) => return None,
        };
        Some(dial.share(range, number))
    }

    /// 先の、いまの値。操作の割り当てか、先がなければ `None`。
    #[must_use]
    pub fn current(&self, project: &Project) -> Option<ParamValue> {
        let track = |id: TrackId| project.tracks.iter().find(|track| track.id == id);
        match self.target {
            MapTarget::DeviceParam {
                track: on,
                device,
                param,
            } => {
                let chain = match on {
                    Host::Master => &project.master.devices,
                    Host::Track(on) => &track(on)?.devices,
                };
                let found = chain.iter().find(|own| own.id == device)?;
                found.settings.get(param)
            }
            MapTarget::TrackMix { track: on, param } => {
                Some(ParamValue::Number(track(on)?.strip.get(param)))
            }
            MapTarget::SendLevel { track: on, to } => {
                Some(ParamValue::Number(track(on)?.send_to(to)?.level_db))
            }
            MapTarget::MasterVolume => Some(ParamValue::Number(project.master.volume_db)),
            MapTarget::Macro {
                track: on,
                r#macro: id,
            } => {
                let found = project.find_macro(on.into(), MacroRef::Id { id }).ok()?;
                Some(ParamValue::Number(found.value))
            }
            _ => None,
        }
    }

    /// 先を `value` にするコマンド。画面のつまみが送るものと同じ。操作の割り当てなら `None`。
    #[must_use]
    pub fn set(&self, value: ParamValue) -> Option<Command> {
        let number = || value.number();
        Some(match self.target {
            MapTarget::DeviceParam {
                track,
                device,
                param,
            } => Command::DeviceSetParam {
                track: track.into(),
                device: device.into(),
                param,
                value,
            },
            MapTarget::TrackMix { track, param } => Command::TrackSetMix {
                track: track.into(),
                param,
                value: number()?,
            },
            MapTarget::SendLevel { track, to } => Command::SendSet {
                track: track.into(),
                to: to.into(),
                level_db: number()?,
            },
            MapTarget::MasterVolume => Command::MasterSetVolume {
                volume_db: number()?,
            },
            MapTarget::Macro { track, r#macro: id } => Command::MacroSet {
                track: track.into(),
                r#macro: MacroRef::Id { id },
                value: number()?,
            },
            _ => return None,
        })
    }

    /// 押したときのコマンド。画面のボタンが送るものと同じで、切り替えの向きは `project` のいまの状態から決まる。
    /// 値の割り当てか、先がなければ `None`。
    #[must_use]
    pub fn press(&self, project: &Project) -> Option<Command> {
        let strip = |id: TrackId| {
            let mut tracks = project.tracks.iter();
            tracks.find(|track| track.id == id).map(|track| track.strip)
        };
        Some(match self.target {
            MapTarget::ClipLaunch { track, scene } => {
                let row = project.scenes.iter().position(|own| own.id == scene)?;
                let mut tracks = project.tracks.iter();
                let slot = tracks.find(|own| own.id == track)?.clips.get(row)?;
                match slot {
                    // 画面のスロットと同じく、いま入っているクリップを指す。
                    Some(clip) => Command::ClipLaunch {
                        track: track.into(),
                        scene: clip.id.into(),
                    },
                    None => Command::TrackStop {
                        track: track.into(),
                    },
                }
            }
            MapTarget::SceneLaunch { scene } => Command::SceneLaunch {
                scene: scene.into(),
            },
            MapTarget::TrackStop { track } => Command::TrackStop {
                track: track.into(),
            },
            MapTarget::PlayStop => Command::TransportToggle,
            MapTarget::TransportStart => Command::TransportStart,
            MapTarget::TransportStop => Command::TransportStop,
            MapTarget::TrackArm { track } => Command::TrackSetArm {
                track: track.into(),
                armed: !strip(track)?.armed,
            },
            MapTarget::TrackMute { track } => Command::TrackSetMute {
                track: track.into(),
                muted: !strip(track)?.muted,
            },
            MapTarget::TrackOff { track } => Command::TrackSetOff {
                track: track.into(),
                off: !strip(track)?.off,
            },
            MapTarget::TrackSolo { track } => Command::TrackSetSolo {
                track: track.into(),
                soloed: !strip(track)?.soloed,
            },
            MapTarget::DeviceParam { .. }
            | MapTarget::TrackMix { .. }
            | MapTarget::SendLevel { .. }
            | MapTarget::MasterVolume
            | MapTarget::Macro { .. } => return None,
        })
    }

    /// 割り当てが `project` に合っているか (ほかの割り当てとの重なりは見ない)。
    fn check(&self, project: &Project) -> Result<(), CommandError> {
        self.source.check()?;
        self.target.accepts(self.source.control)?;
        project.map_target(self.target.by_id())?;
        match (self.target.dial(), self.range) {
            (Some(dial), Some(range)) => dial.check(range),
            (None, None) => Ok(()),
            (Some(_), None) => Err(ValueError::MappingWithoutRange.into()),
            (None, Some(_)) => Err(ValueError::MappingWithRange.into()),
        }
    }

    /// ヒープに持つ大きさ (バイト)。
    pub(crate) fn heap_bytes(&self) -> usize {
        self.source.input.as_ref().map_or(0, String::len)
    }
}

// ---- プロジェクトの中の割り当て ----

/// 先と一緒に消えた、MIDI の割り当て 1 つ。先はもうないので、名前はここにしかない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DroppedMapping {
    pub source: MapSource,
    pub target: MappedTo,
    /// 先のあったトラックの名前。マスターなら null。
    pub track: Option<String>,
    /// マクロなら、その名前 (なければ、画面と同じ `M2`)。センドなら、リターンの名前。ほかは null。
    pub name: Option<String>,
}

impl Project {
    /// `target` が指すものを ID にする。
    ///
    /// # Errors
    ///
    /// 指したものがない、そのトラックにはない操作 (リターンの起動など)、そのデバイスにはないパラメータのとき。
    pub fn map_target(&self, target: MapTargetRef) -> Result<MappedTo, CommandError> {
        let needs_clips = matches!(
            target,
            MapTarget::ClipLaunch { .. } | MapTarget::TrackStop { .. }
        );
        let track = |track: TrackRef| {
            let found = if matches!(target, MapTarget::TrackArm { .. }) {
                self.instrument_track(track)?
            } else if needs_clips {
                self.clip_track(track)?
            } else {
                self.track(track)?
            };
            Ok::<_, CommandError>(found.id)
        };
        let device = |device: DeviceRef| {
            let MapTarget::DeviceParam { track, param, .. } = target else {
                return Err(ValueError::TargetWithoutDevice.into());
            };
            let (_, _, found) = self.device_position(track, device)?;
            let missing = ParamError::NoSuchParam {
                device: found.kind(),
                param,
            };
            found.settings.get(param).ok_or(missing)?;
            Ok(found.id)
        };
        let scene = |scene: SceneRef| {
            let index = self.scene_index(scene)?;
            let found = self.scenes.get(index);
            Ok(found.ok_or(CommandError::NoSuchScene(scene))?.id)
        };
        let knob = |own: MacroRef| {
            let MapTarget::Macro { track, .. } = target else {
                return Err(ValueError::TargetWithoutMacro.into());
            };
            Ok(self.find_macro(track, own)?.id)
        };
        let resolved = target.resolve(track, device, scene, knob)?;
        if let MapTarget::SendLevel { track: from, to } = resolved {
            let sends = self.track(from.into())?.send_to(to);
            sends.ok_or(RoutingError::NoSuchSend { from, to })?;
        }
        Ok(resolved)
    }

    /// 割り当てが、どれも決まりどおりか。最初に見つけた 1 つを、番号 (1 始まり) つきで返す。
    pub(crate) fn check_mappings(&self) -> Result<(), (usize, CommandError)> {
        check_mapping_count(self.mappings.len()).map_err(|error| (MAX_MAPPINGS + 1, error))?;
        let mut seen = HashSet::new();
        for (number, mapping) in (1..).zip(&self.mappings) {
            mapping.check(self).map_err(|error| (number, error))?;
            if !seen.insert((&mapping.source, mapping.target)) {
                return Err((number, twice(&mapping.source)));
            }
        }
        Ok(())
    }

    /// `mapping` を足せるか・`mapping` に替えられるか (自分と同じ ID のものとは比べない)。
    pub(crate) fn check_mapping(&self, mapping: &Mapping) -> Result<(), CommandError> {
        mapping.check(self)?;
        let same = |own: &Mapping| {
            own.id != mapping.id && own.target == mapping.target && own.source == mapping.source
        };
        if self.mappings.iter().any(same) {
            return Err(twice(&mapping.source));
        }
        Ok(())
    }

    /// `command` の変更 `planned` が、先と一緒に消す割り当て。自分から消すもの (`mapping-remove`) は、入らない。いまの姿は、当てる前のもの。
    pub(crate) fn mappings_lost_by(
        &self,
        command: &Command,
        planned: &[Change],
    ) -> Vec<DroppedMapping> {
        if matches!(command, Command::MappingRemove { .. }) {
            return Vec::new();
        }
        let lost = planned.iter().filter_map(|change| match change {
            Change::MappingRemoved { value, .. } => Some(self.farewell(value)),
            _ => None,
        });
        lost.collect()
    }

    /// これから消える割り当て `mapping` を、名前と一緒に。
    fn farewell(&self, mapping: &Mapping) -> DroppedMapping {
        let track = |id: TrackId| self.track(id.into()).ok();
        let called = |id: TrackId| track(id).map(|own| own.name.clone());
        let host = |own: Host<TrackId>| own.track().and_then(called);
        let (on, name) = match mapping.target {
            MapTarget::DeviceParam { track, .. } => (host(track), None),
            MapTarget::Macro { track: on, r#macro } => {
                let racks = match on.track() {
                    Some(id) => track(id).map(|own| own.racks.as_slice()),
                    None => Some(self.master.racks.as_slice()),
                };
                let mut all = racks.unwrap_or_default().iter();
                (host(on), all.find_map(|rack| rack.caption(r#macro)))
            }
            MapTarget::SendLevel { track, to } => (called(track), called(to)),
            MapTarget::TrackMix { track, .. }
            | MapTarget::ClipLaunch { track, .. }
            | MapTarget::TrackStop { track }
            | MapTarget::TrackArm { track }
            | MapTarget::TrackMute { track }
            | MapTarget::TrackOff { track }
            | MapTarget::TrackSolo { track } => (called(track), None),
            MapTarget::MasterVolume
            | MapTarget::SceneLaunch { .. }
            | MapTarget::PlayStop
            | MapTarget::TransportStart
            | MapTarget::TransportStop => (None, None),
        };
        DroppedMapping {
            source: mapping.source.clone(),
            target: mapping.target,
            track: on,
            name,
        }
    }

    /// `gone` を指す割り当てを消す変更。指す先を消す変更の、前に並べる (Undo は逆順なので、先が戻ってから戻る)。
    pub(crate) fn unmapped(&self, gone: impl Fn(&MappedTo) -> bool) -> Vec<Change> {
        let doomed = (1..).zip(&self.mappings);
        let doomed = doomed.filter(|(_, mapping)| gone(&mapping.target));
        let removed = doomed.enumerate().map(|(before, (number, value))| {
            // 前のものを消したぶん、番号は詰まっている。
            Change::MappingRemoved {
                mapping: number - before,
                value: Box::new(value.clone()),
            }
        });
        removed.collect()
    }
}

fn twice(source: &MapSource) -> CommandError {
    ValueError::AlreadyMapped(source.clone()).into()
}

pub(crate) fn check_mapping_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_MAPPINGS {
        return Err(ValueError::TooManyMappings.into());
    }
    Ok(())
}

// ---- CLI の書き方 ----

const PARAM_FORMS: &str =
    "a parameter listed under \"parameters\" in `aoto show`; what a device takes from elsewhere, \
     like the key of a compressor or the sample of a sampler, is not a value a control can turn";

const TARGET_FORMS: &str = "a target like device_param/<track|master>/<device>/<param>, track_mix/<track>/<volume_db|pan>, \
     send_level/<track>/<to>, master_volume, clip_launch/<track>/<scene>, scene_launch/<scene>, track_stop/<track>, \
     play_stop, transport_start, transport_stop, track_arm/<track>, track_mute/<track>, track_solo/<track> \
     or macro/<track|master>/<rack>.<macro>";

impl fmt::Display for MapTargetRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceParam {
                track,
                device,
                param,
            } => write!(f, "device_param/{track}/{device}/{param}"),
            Self::TrackMix { track, param } => write!(f, "track_mix/{track}/{param}"),
            Self::SendLevel { track, to } => write!(f, "send_level/{track}/{to}"),
            Self::MasterVolume => f.write_str("master_volume"),
            Self::Macro { track, r#macro } => write!(f, "macro/{track}/{macro}"),
            Self::ClipLaunch { track, scene } => write!(f, "clip_launch/{track}/{scene}"),
            Self::SceneLaunch { scene } => write!(f, "scene_launch/{scene}"),
            Self::TrackStop { track } => write!(f, "track_stop/{track}"),
            Self::PlayStop => f.write_str("play_stop"),
            Self::TransportStart => f.write_str("transport_start"),
            Self::TransportStop => f.write_str("transport_stop"),
            Self::TrackArm { track } => write!(f, "track_arm/{track}"),
            Self::TrackMute { track } => write!(f, "track_mute/{track}"),
            Self::TrackOff { track } => write!(f, "track_off/{track}"),
            Self::TrackSolo { track } => write!(f, "track_solo/{track}"),
        }
    }
}

impl FromStr for MapTargetRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || InvalidSelector::expected(TARGET_FORMS, text);
        let words: Vec<&str> = text.split('/').collect();
        // 表にないもの (コンプレッサーの鍵、サンプラーの音) は、値ではないので、つまみでは動かせない。
        let param = |name: &str| {
            let found = ParamId::all().find(|param| param.name() == name);
            found.ok_or_else(|| InvalidSelector::expected(PARAM_FORMS, name))
        };
        let mix = |name: &str| MixParam::ALL.into_iter().find(|param| param.name() == name);
        Ok(match words.as_slice() {
            ["device_param", track, device, name] => Self::DeviceParam {
                track: track.parse()?,
                device: driven_device(device)?,
                param: param(name)?,
            },
            ["track_mix", track, name] => Self::TrackMix {
                track: track.parse()?,
                param: mix(name).ok_or_else(wrong)?,
            },
            ["send_level", track, to] => Self::SendLevel {
                track: track.parse()?,
                to: to.parse()?,
            },
            ["master_volume"] => Self::MasterVolume,
            ["macro", track, own] => Self::Macro {
                track: track.parse()?,
                r#macro: own.parse()?,
            },
            ["clip_launch", track, scene] => Self::ClipLaunch {
                track: track.parse()?,
                scene: scene.parse()?,
            },
            ["scene_launch", scene] => Self::SceneLaunch {
                scene: scene.parse()?,
            },
            ["track_stop", track] => Self::TrackStop {
                track: track.parse()?,
            },
            ["play_stop"] => Self::PlayStop,
            ["transport_start"] => Self::TransportStart,
            ["transport_stop"] => Self::TransportStop,
            ["track_arm", track] => Self::TrackArm {
                track: track.parse()?,
            },
            ["track_mute", track] => Self::TrackMute {
                track: track.parse()?,
            },
            ["track_off", track] => Self::TrackOff {
                track: track.parse()?,
            },
            ["track_solo", track] => Self::TrackSolo {
                track: track.parse()?,
            },
            _ => return Err(wrong()),
        })
    }
}
