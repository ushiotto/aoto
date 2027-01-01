//! 並び順に左右されない識別子 (ID) と、コマンドが対象を指すための selector、そして revision。
//!
//! # ID
//!
//! トラック・シーン・クリップ・ノートは、それぞれ自分の ID を持つ。ID は [`crate::Session`] が持つ
//! 1 つのカウンタから採番され、プロジェクトの中で 2 度使われることがない (Undo してもカウンタは戻らない)。
//! 並び順 (`Vec` の位置) は表示のためのもので、ID とは関係なく変わる。
//!
//! 種類ごとに別の型なので、取り違えるとコンパイルが通らない。
//!
//! ```compile_fail,E0308
//! use aoto_core::{Project, SceneId, TrackId};
//! let project = Project::demo();
//! let track: TrackId = project.tracks[0].id;
//! let scene: SceneId = track; // トラックの ID はシーンの ID ではない
//! ```
//!
//! ```compile_fail,E0277
//! use aoto_core::{Project, Ref, SceneId, TrackId};
//! let project = Project::demo();
//! let scene: Ref<SceneId> = Ref::from(project.tracks[0].id); // selector も種類ごとに別
//! ```
//!
//! ID は、モデルが採番したもの (プロジェクトの中にあるもの) を受け取って使う。数から作る手段は公開していない。
//!
//! ```compile_fail,E0423
//! let track = aoto_core::TrackId(1); // 中身は非公開
//! ```
//!
//! ```compile_fail,E0277
//! let track = aoto_core::TrackId::from(1u64); // 数からの変換はない
//! ```
//!
//! 上の 4 つが「別の理由で」コンパイルに失敗しているのではないことは、同じ形の正しい使い方が通ることで確かめる。
//!
//! ```
//! use aoto_core::{NoteId, Project, Ref, SceneId, TrackId};
//! let project = Project::demo();
//! let track: TrackId = project.tracks[0].id;
//! let scene: SceneId = project.scenes[0].id;
//! let by_id: Ref<SceneId> = Ref::from(scene);
//! let by_position: Ref<NoteId> = Ref::from(1);
//! assert_ne!(track.get(), scene.get());
//! assert_ne!(by_id.to_string(), by_position.to_string());
//! ```
//!
//! # selector
//!
//! コマンドは対象を、1 始まりの番号 (いまの並び順) か ID のどちらかで指す。
//!
//! | 指し方 | CLI | JSON |
//! | --- | --- | --- |
//! | 番号 (1 始まり) | `3` | `3` |
//! | ID | `id:17` | `{"id":17}` |
//! | クリップの ID (シーンか、曲の上の番号の代わりに) | `clip:17` | `{"clip":17}` |
//! | マスター (デバイスのチェーンの持ち主として、トラックの代わりに) | `master` | `"master"` |
//!
//! どちらも [`crate::Session::dispatch`] の中で 1 度だけ、そのときの状態に対して解決される。
//! 番号は並びが変われば別のものを指すが、ID は同じものを指し続け、消えたあとはエラーになる。
//!
//! # revision
//!
//! [`Revision`] は、成功したコマンド 1 つごとに 1 増える。詳しくは [`crate::Session::revision`]。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::command::{CommandError, Supply};

/// ID と revision の上限。JavaScript の数 (`Number.MAX_SAFE_INTEGER`) で正確に表せる範囲に収める。
pub const MAX_COUNTER: u64 = (1 << 53) - 1;

/// 数と行き来できるのはこのクレートの中だけ。
pub(crate) trait Raw: Copy {
    fn from_raw(raw: u64) -> Self;
    fn raw(self) -> u64;
}

/// CLI に書かれた selector が読めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidSelector(String);

impl InvalidSelector {
    /// `found` は、`forms` のどれでもない。
    pub(crate) fn expected(forms: &str, found: &str) -> Self {
        Self(format!("expected {forms}, found \"{found}\""))
    }

    /// 書き方は読めたが、そこには書けないもの。
    pub(crate) const fn because(why: String) -> Self {
        Self(why)
    }
}

/// 動かす先 (線・LFO・MIDI の割り当て) のデバイスを読む。パッドは、まだ動かす先にならない: デバイスの書き方の間違いではないので、そう言う。
pub(crate) fn driven_device(text: &str) -> Result<DeviceRef, InvalidSelector> {
    if text.starts_with("pad:") {
        return Err(InvalidSelector(format!(
            "{text} cannot be driven by an envelope, an LFO, a macro or a MIDI control: a pad is set with device-set-param"
        )));
    }
    text.parse()
}

/// `digits` (`whole` から `id:` などを除いた残り) を数として読む。`forms` は、その場所に書ける形の説明。
fn parse_number<T: FromStr>(digits: &str, whole: &str, forms: &str) -> Result<T, InvalidSelector> {
    digits
        .parse()
        .map_err(|_| InvalidSelector::expected(forms, whole))
}

macro_rules! entity_id {
    ($(#[$doc:meta])* $name:ident, $noun:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
        pub struct $name(u64);

        impl $name {
            /// ID の数。表示や、ID をキーにした対応表のためのもの。
            #[must_use]
            pub fn get(self) -> u64 {
                self.0
            }
        }

        impl Raw for $name {
            fn from_raw(raw: u64) -> Self {
                Self(raw)
            }

            fn raw(self) -> u64 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "id:{}", self.0)
            }
        }

        impl From<$name> for Ref<$name> {
            fn from(id: $name) -> Self {
                Self::Id { id }
            }
        }

        impl FromStr for Ref<$name> {
            type Err = InvalidSelector;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                let forms = concat!("a ", $noun, " as a 1-based number or id:<n>");
                match text.strip_prefix("id:") {
                    Some(id) => Ok(Self::Id {
                        id: $name(parse_number(id, text, forms)?),
                    }),
                    None => Ok(Self::Position(parse_number(text, text, forms)?)),
                }
            }
        }
    };
}

entity_id!(
    /// トラックの ID。
    TrackId,
    "track"
);
entity_id!(
    /// デバイスの ID。チェーンの中で並べ替えても変わらない。
    DeviceId,
    "device"
);
entity_id!(
    /// シーンの ID。
    SceneId,
    "scene"
);
entity_id!(
    /// クリップの ID。スロットのクリップを置き換える (`clip-set`) と、新しい ID になる。
    ClipId,
    "clip"
);
entity_id!(
    /// ノートの ID。
    NoteId,
    "note"
);
entity_id!(
    /// アセット (プロジェクトが使う音声ファイル) の ID。中身を差し替えても変わらない。
    AssetId,
    "asset"
);
entity_id!(
    /// LFO の ID。
    LfoId,
    "LFO"
);
entity_id!(
    /// MIDI の割り当ての ID。
    MappingId,
    "mapping"
);
entity_id!(
    /// ラック ([`crate::Rack`]) の ID。
    RackId,
    "rack"
);
entity_id!(
    /// ラックの、並列のチェーン 1 本の ID。
    RackChainId,
    "rack chain"
);
entity_id!(
    /// ラックのマクロ ([`crate::Macro`]) の ID。
    MacroId,
    "macro"
);
entity_id!(
    /// ドラムのパッド ([`crate::Pad`]) の ID。ノートを替えて並びが変わっても、変わらない。
    PadId,
    "pad"
);

impl TrackId {
    /// [`get`](Self::get) の逆。音声スレッドが、原子的な数で伝えたトラックを読み戻すためのもの (新しい ID は、これでは作らない)。
    #[must_use]
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
}

impl ClipId {
    /// [`get`](Self::get) の逆 ([`TrackId::from_number`] と同じ使いみち)。
    #[must_use]
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
}

impl SceneId {
    /// [`get`](Self::get) の逆 ([`TrackId::from_number`] と同じ使いみち)。
    #[must_use]
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
}

impl NoteId {
    /// どのクリップにもないノート (鍵盤で弾いた音) の印。ID は 1 から配るので、プロジェクトのノートとは重ならない。
    pub const PLAYED: Self = Self(0);

    /// まだ文書に置いていないノートの、仮の ID: 録っている `take` 度めの、`press` 番めに押した鍵の、クリップの終わりで分けた前
    /// (`second` なら後ろ)。配る ID ([`MAX_COUNTER`] まで) とは重ならない。鳴らすためだけのもので、文書には入れない。
    #[must_use]
    pub const fn passing(take: u32, press: u32, second: bool) -> Self {
        // 上から: 2^63、take が 30 bit、press が 32 bit、半分が 1 bit。
        let take = (take & 0x3fff_ffff) as u64;
        Self(1 << 63 | take << 33 | (press as u64) << 1 | second as u64)
    }
}

/// 対象の指し方: 1 始まりの番号 (いまの並び順) か、ID。
///
/// JSON では、番号はそのままの数、ID は `{"id": 17}`。CLI では `3` と `id:17`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "a 1-based number, or {\"id\": <n>} to select by id"
)]
pub enum Ref<I> {
    /// 1 始まりの番号。
    Position(usize),
    Id {
        id: I,
    },
}

impl<I> From<usize> for Ref<I> {
    fn from(position: usize) -> Self {
        Self::Position(position)
    }
}

impl<I: fmt::Display> fmt::Display for Ref<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Position(position) => write!(f, "{position}"),
            Self::Id { id } => write!(f, "{id}"),
        }
    }
}

/// トラックの指し方。
pub type TrackRef = Ref<TrackId>;
/// デバイスの指し方 (トラックのチェーンの中で)。
pub type DeviceRef = Ref<DeviceId>;
/// シーンの指し方。
pub type SceneRef = Ref<SceneId>;
/// アセットの指し方。
pub type AssetRef = Ref<AssetId>;
/// MIDI の割り当ての指し方。
pub type MappingRef = Ref<MappingId>;
/// LFO の指し方 (トラックの中で)。
pub type LfoRef = Ref<LfoId>;
/// ラックの指し方 (持ち主のチェーンの中で。番号は、チェーンの前から)。
pub type RackRef = Ref<RackId>;
/// ラックのチェーンの指し方 (ラックの中で)。
pub type RackChainRef = Ref<RackChainId>;
/// ノートの指し方 (クリップの中で)。
pub type NoteRef = Ref<NoteId>;
/// ドラムのパッドの指し方 (トラックの中で。番号は、ノートの順、同じノートなら弱いほうから)。
pub type PadRef = Ref<PadId>;

/// パラメータの持ち主の指し方 (チェーンの持ち主の中で): デバイスか、ドラムのパッド。
///
/// パッドは、デバイスの項目ではなく別の腕: デバイスのつもりで読むところが、パッドの頼みを、音源の同じ名前の値に当てられない。
///
/// JSON では `3`、`{"id": 4}`、パッドは `{"pad": 3}` か `{"pad": {"id": 41}}`。CLI では `3`、`id:4`、`pad:3`、`pad:id:41`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "a 1-based device number, {\"id\": <n>} for a device id, or {\"pad\": <pad>} for a pad of the drums"
)]
pub enum ParamHome {
    Device(DeviceRef),
    Pad { pad: PadRef },
}

impl From<usize> for ParamHome {
    fn from(position: usize) -> Self {
        Self::Device(position.into())
    }
}

impl From<DeviceRef> for ParamHome {
    fn from(device: DeviceRef) -> Self {
        Self::Device(device)
    }
}

impl From<DeviceId> for ParamHome {
    fn from(id: DeviceId) -> Self {
        Self::Device(id.into())
    }
}

impl From<PadRef> for ParamHome {
    fn from(pad: PadRef) -> Self {
        Self::Pad { pad }
    }
}

impl From<PadId> for ParamHome {
    fn from(id: PadId) -> Self {
        Self::Pad { pad: id.into() }
    }
}

impl fmt::Display for ParamHome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Device(device) => write!(f, "{device}"),
            Self::Pad { pad } => write!(f, "pad:{pad}"),
        }
    }
}

impl FromStr for ParamHome {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let forms =
            "a device as a 1-based number or id:<n>, or a pad as pad:<number> or pad:id:<n>";
        let wrong = |_| InvalidSelector::expected(forms, text);
        match text.strip_prefix("pad:") {
            Some(pad) => pad.parse().map(|pad| Self::Pad { pad }).map_err(wrong),
            None => text.parse().map(Self::Device).map_err(wrong),
        }
    }
}

/// クリップの指し方 (トラックの中で)。シーン (番号か ID) で「その行のスロット」を指すか、クリップの ID で直接指す。
///
/// シーンで指すと、スロットのクリップが置き換わったあとは新しいクリップを指す。
/// クリップの ID で指すと、そのクリップがなくなったあとはエラーになる。
///
/// JSON では `3`、`{"id": 9}` (シーンの ID)、`{"clip": 17}`。CLI では `3`、`id:9`、`clip:17`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "a 1-based scene number, {\"id\": <n>} for a scene id, or {\"clip\": <n>} for a clip id"
)]
pub enum ClipRef {
    Scene(SceneRef),
    Clip { clip: ClipId },
}

impl From<usize> for ClipRef {
    fn from(position: usize) -> Self {
        Self::Scene(Ref::Position(position))
    }
}

impl From<SceneRef> for ClipRef {
    fn from(scene: SceneRef) -> Self {
        Self::Scene(scene)
    }
}

impl From<SceneId> for ClipRef {
    fn from(id: SceneId) -> Self {
        Self::Scene(Ref::Id { id })
    }
}

impl From<ClipId> for ClipRef {
    fn from(clip: ClipId) -> Self {
        Self::Clip { clip }
    }
}

impl fmt::Display for ClipRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scene(scene) => write!(f, "{scene}"),
            Self::Clip { clip } => write!(f, "clip:{}", clip.0),
        }
    }
}

impl FromStr for ClipRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let forms = "a scene as a 1-based number or id:<n>, or a clip as clip:<n>";
        match (text.strip_prefix("id:"), text.strip_prefix("clip:")) {
            (Some(id), _) => Ok(Self::Scene(Ref::Id {
                id: SceneId(parse_number(id, text, forms)?),
            })),
            (_, Some(clip)) => Ok(Self::Clip {
                clip: ClipId(parse_number(clip, text, forms)?),
            }),
            _ => Ok(Self::Scene(Ref::Position(parse_number(text, text, forms)?))),
        }
    }
}

/// 曲の上の配置 ([`crate::Placement`]) の指し方 (トラックの中で): 始まりの順の番号 (1 始まり) か、中のクリップの ID。
///
/// JSON では `3` か `{"clip": 17}`、CLI では `3` か `clip:17`。番号は、配置が増えたり動いたりすれば別のものを指す。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "a 1-based number in the order of the song, or {\"clip\": <n>} for a clip id"
)]
pub enum PlacementRef {
    Position(usize),
    Clip { clip: ClipId },
}

impl From<usize> for PlacementRef {
    fn from(position: usize) -> Self {
        Self::Position(position)
    }
}

impl From<ClipId> for PlacementRef {
    fn from(clip: ClipId) -> Self {
        Self::Clip { clip }
    }
}

impl fmt::Display for PlacementRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Position(position) => write!(f, "{position}"),
            Self::Clip { clip } => write!(f, "clip:{}", clip.0),
        }
    }
}

impl FromStr for PlacementRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let forms = "a placement as a 1-based number, or as clip:<n>";
        match text.strip_prefix("clip:") {
            Some(clip) => Ok(Self::Clip {
                clip: ClipId(parse_number(clip, text, forms)?),
            }),
            None => Ok(Self::Position(parse_number(text, text, forms)?)),
        }
    }
}

/// デバイスを置く先の、ラックのチェーン。ラックの外 (`none`) か、ラックとそのチェーン。
///
/// JSON では `"none"` か `{"rack": 1, "chain": 2}`、CLI では `none` か `1.2` (`id:30.id:31`)。**書かないこと (いまいるチェーンのまま) と
/// `none` は、違う頼み**: 書かないことは [`Option`] が表し、`null` はどちらとも読まずに断る ([`ChainPlace::given`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "\"none\" for outside the racks, or {\"rack\": <rack>, \"chain\": <chain>}"
)]
pub enum ChainPlace {
    Outside(#[cfg_attr(feature = "ts", ts(type = "\"none\""))] Outside),
    Within { rack: RackRef, chain: RackChainRef },
}

/// [`ChainPlace::Outside`] の書き方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outside {
    #[serde(rename = "none")]
    None,
}

impl ChainPlace {
    /// ラックの外。
    pub const OUTSIDE: Self = Self::Outside(Outside::None);

    /// 書いてある値を読む。`null` は断る: 「書いていない」と同じに読むと、外へ出す頼みが、黙って別の頼みになる。
    ///
    /// # Errors
    ///
    /// 行き先として読めないとき。
    pub fn given<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Self>, D::Error> {
        Self::deserialize(from).map(Some)
    }
}

impl fmt::Display for ChainPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outside(Outside::None) => f.write_str("none"),
            Self::Within { rack, chain } => write!(f, "{rack}.{chain}"),
        }
    }
}

impl FromStr for ChainPlace {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "none" {
            return Ok(Self::OUTSIDE);
        }
        let forms = "a chain as <rack>.<chain> (1-based numbers or id:<n>), or none";
        let wrong = || InvalidSelector::expected(forms, text);
        let (rack, chain) = text.split_once('.').ok_or_else(wrong)?;
        Ok(Self::Within {
            rack: rack.parse().map_err(|_| wrong())?,
            chain: chain.parse().map_err(|_| wrong())?,
        })
    }
}

/// マクロの指し方 (持ち主のチェーンの中で): ラックとその中の番号か、マクロの ID。
///
/// JSON では `{"rack": 1, "macro": 2}` か `{"id": 30}`、CLI では `1.2` (`id:20.2`) か `id:30`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "{\"rack\": <rack>, \"macro\": <macro>} or {\"id\": <n>} for a macro id"
)]
pub enum MacroRef {
    Within {
        rack: RackRef,
        r#macro: Ref<MacroId>,
    },
    Id {
        id: MacroId,
    },
}

impl fmt::Display for MacroRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Within { rack, r#macro } => write!(f, "{rack}.{macro}"),
            Self::Id { id } => write!(f, "{id}"),
        }
    }
}

impl FromStr for MacroRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let forms = "a macro as <rack>.<macro> (1-based numbers or id:<n>), or id:<n>";
        let wrong = || InvalidSelector::expected(forms, text);
        if let Some((rack, own)) = text.split_once('.') {
            return Ok(Self::Within {
                rack: rack.parse().map_err(|_| wrong())?,
                r#macro: own.parse().map_err(|_| wrong())?,
            });
        }
        match text.parse().map_err(|_| wrong())? {
            Ref::Id { id } => Ok(Self::Id { id }),
            // 番号だけでは、どのラックのものか決まらない。
            Ref::Position(_) => Err(wrong()),
        }
    }
}

/// デバイスのチェーンの持ち主: トラック (リターン・グループも) か、マスター。`T` は、トラックの指し方。
///
/// デバイスのコマンドの `track` は、これで指す: マスターのための、もう 1 組のコマンドは要らない。JSON では `"master"` か、
/// トラックの指し方そのまま (`3`、`{"id": 17}`)。CLI では `master`、`3`、`id:17`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, type = "\"master\" | T", bound = "T: ts_rs::TS")
)]
pub enum Host<T> {
    Master,
    Track(T),
}

/// [`Host`] の、JSON での形。
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "a 1-based number, {\"id\": <n>} to select by id, or \"master\""
)]
enum HostForm<T> {
    /// `"master"`。ほかの綴り (`{"master": null}`) は受け取らない。
    Master(MasterWord),
    Track(T),
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct MasterWord;

impl TryFrom<String> for MasterWord {
    type Error = &'static str;

    fn try_from(word: String) -> Result<Self, Self::Error> {
        if word == "master" {
            Ok(Self)
        } else {
            Err("expected \"master\"")
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Host<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match HostForm::deserialize(deserializer)? {
            HostForm::Master(MasterWord) => Self::Master,
            HostForm::Track(track) => Self::Track(track),
        })
    }
}

impl<T: Serialize> Serialize for Host<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Master => serializer.serialize_str("master"),
            Self::Track(track) => track.serialize(serializer),
        }
    }
}

/// デバイスのチェーンの持ち主の指し方。
pub type HostRef = Host<TrackRef>;

impl<T> Host<T> {
    /// トラックの指し方を読み替える。マスターは、マスターのまま。
    ///
    /// # Errors
    ///
    /// `read` が断ったとき。
    pub(crate) fn resolve<U, E>(self, read: impl FnOnce(T) -> Result<U, E>) -> Result<Host<U>, E> {
        Ok(match self {
            Self::Master => Host::Master,
            Self::Track(track) => Host::Track(read(track)?),
        })
    }

    /// トラックなら、その指し方。
    pub fn track(self) -> Option<T> {
        match self {
            Self::Master => None,
            Self::Track(track) => Some(track),
        }
    }
}

impl<T: fmt::Display> Host<T> {
    /// 文の中での呼び方 (`track 3`、`the master`)。
    pub(crate) fn named(&self) -> String {
        match self {
            Self::Master => "the master".to_owned(),
            Self::Track(track) => format!("track {track}"),
        }
    }
}

impl<T: fmt::Display> fmt::Display for Host<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Master => f.write_str("master"),
            Self::Track(track) => write!(f, "{track}"),
        }
    }
}

impl From<usize> for HostRef {
    fn from(position: usize) -> Self {
        Self::Track(Ref::Position(position))
    }
}

impl From<TrackId> for HostRef {
    fn from(id: TrackId) -> Self {
        Self::Track(id.into())
    }
}

impl From<TrackRef> for HostRef {
    fn from(track: TrackRef) -> Self {
        Self::Track(track)
    }
}

impl From<Host<TrackId>> for HostRef {
    fn from(host: Host<TrackId>) -> Self {
        match host {
            Host::Master => Self::Master,
            Host::Track(id) => id.into(),
        }
    }
}

impl FromStr for HostRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "master" {
            return Ok(Self::Master);
        }
        let forms = "a track as a 1-based number or id:<n>, or master";
        let track = text.parse::<TrackRef>();
        track
            .map(Self::Track)
            .map_err(|_| InvalidSelector::expected(forms, text))
    }
}

/// 線 ([`crate::Envelope`]) の持ち主: トラックの曲の時間か、クリップ。`C` は、クリップの指し方。
///
/// 線のコマンドの `scene` だけが、これで指す: ほかのコマンドに `song` は書けない。JSON では `"song"` か、クリップの指し方そのまま
/// (`3`、`{"id": 9}`、`{"clip": 17}`)。CLI では `song`、`3`、`id:9`、`clip:17`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, type = "\"song\" | C", bound = "C: ts_rs::TS")
)]
pub enum LineHome<C> {
    /// 曲の時間 ([`crate::Track::lines`])。
    Song,
    Clip(C),
}

/// [`LineHome`] の、JSON での形。
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "\"song\", a 1-based scene number, {\"id\": <n>} for a scene id, or {\"clip\": <n>} for a clip id"
)]
enum LineHomeForm<C> {
    /// `"song"`。ほかの綴り (`{"song": null}`) は受け取らない。
    Song(SongWord),
    Clip(C),
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct SongWord;

impl TryFrom<String> for SongWord {
    type Error = &'static str;

    fn try_from(word: String) -> Result<Self, Self::Error> {
        if word == "song" {
            Ok(Self)
        } else {
            Err("expected \"song\"")
        }
    }
}

impl<'de, C: Deserialize<'de>> Deserialize<'de> for LineHome<C> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match LineHomeForm::deserialize(deserializer)? {
            LineHomeForm::Song(SongWord) => Self::Song,
            LineHomeForm::Clip(clip) => Self::Clip(clip),
        })
    }
}

impl<C: Serialize> Serialize for LineHome<C> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Song => serializer.serialize_str("song"),
            Self::Clip(clip) => clip.serialize(serializer),
        }
    }
}

/// 線の持ち主の指し方 (トラックの中で)。
pub type LineHomeRef = LineHome<ClipRef>;

impl<C> LineHome<C> {
    /// クリップなら、その指し方。
    pub fn clip(self) -> Option<C> {
        match self {
            Self::Song => None,
            Self::Clip(clip) => Some(clip),
        }
    }
}

impl<C: fmt::Display> fmt::Display for LineHome<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Song => f.write_str("song"),
            Self::Clip(clip) => write!(f, "{clip}"),
        }
    }
}

impl<T: Into<ClipRef>> From<T> for LineHomeRef {
    fn from(clip: T) -> Self {
        Self::Clip(clip.into())
    }
}

impl FromStr for LineHomeRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "song" {
            return Ok(Self::Song);
        }
        let forms = "a scene as a 1-based number or id:<n>, a clip as clip:<n>, or song";
        let clip = text.parse::<ClipRef>();
        clip.map(Self::Clip)
            .map_err(|_| InvalidSelector::expected(forms, text))
    }
}

/// 次に配る ID。[`crate::Session`] が 1 つだけ持ち、保存される。Undo しても戻らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IdAllocator(u64);

impl IdAllocator {
    /// `max` (いま使われている最大の ID) の次から配る。何もなければ 1 から。
    pub(crate) fn after(max: Option<u64>) -> Self {
        Self(max.map_or(1, |max| max.saturating_add(1)))
    }

    /// 次に配る数。これより小さい ID だけが採番済み。
    pub(crate) fn next(self) -> u64 {
        self.0
    }

    pub(crate) fn allocate<I: Raw>(&mut self) -> Result<I, CommandError> {
        if !(1..=MAX_COUNTER).contains(&self.0) {
            return Err(CommandError::Exhausted(Supply::Ids));
        }
        let id = I::from_raw(self.0);
        self.0 += 1;
        Ok(id)
    }
}

/// 再生する側 (エンジン) から見た、文書の世代。別のプロジェクトに切り替わる (新規・開く) たびに変わる。
///
/// ID は 1 つのプロジェクトの中でしか一意でないので、別のプロジェクトには同じ数の ID がある。
/// ID に結びつけて覚えているもの (トラックごとの音の状態など) は、世代が変わったら捨てる。
/// 保存はされない。開いているあいだだけのもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Generation(u64);

impl Generation {
    /// 最初の世代。
    pub const FIRST: Self = Self(0);

    /// 次の世代。
    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    /// 番号。音声スレッドが、どの文書の値かを原子的な数で伝えるためのもの。[`from_raw`](Self::from_raw) で戻る。
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

/// プロジェクトの版。成功したコマンド 1 つごとに 1 増える ([`crate::Session::revision`])。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
pub struct Revision(u64);

impl Revision {
    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }

    pub(crate) fn next(self) -> Result<Self, CommandError> {
        if self.0 >= MAX_COUNTER {
            return Err(CommandError::Exhausted(Supply::Revisions));
        }
        Ok(Self(self.0 + 1))
    }
}

impl From<u64> for Revision {
    fn from(revision: u64) -> Self {
        Self(revision)
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Revision {
    type Err = std::num::ParseIntError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Self)
    }
}
