use serde::{Deserialize, Serialize};

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use crate::assets::{asset_uses, check_asset_count, check_unused, dangling, Asset, AssetSource};
use crate::audio_clip::{check_start_frame, natural_beats, AudioClip, FrameSpan};
use crate::command::{Command, CommandError};
use crate::devices::{
    check_chain, check_histories, check_place, check_room, places, ChainError, ChainPart, Device,
    DeviceKind, DeviceSettings, LEGACY_CHAIN, MAX_HISTORY_DEVICES,
};
use crate::envelope::{
    check_envelopes, check_song_lines, check_targets, line_to, with_point, without_point,
    Automated, Envelope, EnvelopeError, EnvelopePoint, EnvelopeTargetRef, MAX_ENVELOPES_PER_CLIP,
};
use crate::follow::FollowAction;
use crate::history::{line_change, Change};
use crate::ids::{
    AssetId, AssetRef, ChainPlace, ClipId, ClipRef, DeviceId, DeviceRef, Host, HostRef,
    IdAllocator, LfoId, LfoRef, LineHome, LineHomeRef, MacroId, MacroRef, MappingId, MappingRef,
    NoteId, NoteRef, ParamHome, RackChainId, RackChainRef, RackId, RackRef, Raw, Ref, SceneId,
    SceneRef, TrackId, TrackRef,
};
use crate::launch::{ClipLaunchSettings, LaunchSettings};
use crate::lfo::{check_lfos, Lfo, LfoError, MAX_LFOS_PER_TRACK};
use crate::macros::{self, Macro};
use crate::mapping::{check_mapping_count, MapRange, MapTarget, Mapping};
use crate::mixer::{Master, MixParam, Strip, Switch};
use crate::names::tidy_name;
use crate::notes::{louder, shifted, Quantize};
use crate::pads::{check_pad_chains, check_pads, NewPad, Pad};
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::placements::Shift;
use crate::racks::{self, check_outside, check_racks, Rack, RackChain, RackError, Room};
use crate::routing::{RoutingError, TrackRole, TrackSend};
use crate::scene_follow::SceneFollow;
use crate::song::{check_placement_count, check_song, ClipAt, Placement};
use crate::time::{Beats, Bpm, TimeSignature};
use crate::transport::{
    check_count_in, check_metronome_level, check_span, SongPosition, TransportSettings,
};
use crate::warp::{existing, Warp, WarpMarker};

pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 999.0;
pub const MAX_CLIP_BEATS: f64 = 1024.0;
pub const MAX_NOTES_PER_CLIP: usize = 4096;
pub const DEFAULT_CLIP_BEATS: f64 = 4.0;
/// トラック数の上限 (リターンとグループを含む)。エンジンがトラックごとの状態をあらかじめ確保するための値。
pub const MAX_TRACKS: usize = 64;

/// トラックの音源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Instrument {
    /// ノコギリ波シンセ
    #[default]
    Saw,
    /// キック。ノートの高さが基音になる
    Kick,
    /// ハイハット。ノートが長いほど開いた音になる
    Hat,
    /// サンプラー。トラックに選んだ音声ファイル (track-set-sample) を、ノートの高さに合わせた速さで鳴らす
    Sampler,
    /// ドラム。ノートごとに、別の音声ファイルを鳴らすパッド (pad-add) を並べる
    Drums,
    /// FM シンセ。サイン波の位相を、もう 1 つの波で揺らす (fm_* と、smp_ で始まる立ち上がり・減り方・音量)
    Fm,
    /// ウェーブテーブルシンセ。並んだ波形のあいだを動く (wt_* と、smp_ で始まる立ち上がり・減り方・音量)
    Wavetable,
    /// アナログシンセ。オシレーター 2 つと、動くフィルター (an_* と、smp_ で始まる立ち上がり・減り方・音量)
    Analog,
}

/// サンプラーの鳴らし方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum SampleMode {
    /// 鍵を離すと、リリースの長さで消える
    #[default]
    Gated,
    /// 鍵を離しても、区間の終わりまで鳴る
    OneShot,
}

impl SampleMode {
    pub const ALL: [Self; 2] = [Self::Gated, Self::OneShot];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gated => "gated",
            Self::OneShot => "one_shot",
        }
    }
}

/// FM の、変調する波の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum FmShape {
    /// サイン波
    #[default]
    Smooth,
    /// 矩形波。位相が、深さの分だけ行ったり来たり飛ぶ
    Square,
}

impl FmShape {
    pub const ALL: [Self; 2] = [Self::Smooth, Self::Square];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Square => "square",
        }
    }
}

/// ウェーブテーブルの表。どれも、aoto が式で作る、少しずつ変わる 16 の波形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum WaveTable {
    /// サイン → 三角 → ノコギリ → 矩形
    #[default]
    Shapes,
    /// 奇数の倍音だけが、下から順に開く
    Hollow,
    /// 1 周期の中で、ノコギリが 1 回から 9 回まで折り返す (ハードシンク)
    Sync,
    /// 声のような山が、母音から母音へ移る
    Vowel,
    /// 階段が、細かい段から 2 段まで粗くなる
    Steps,
    /// 櫛の歯のように離れた倍音が、上へ動く
    Comb,
    /// 隣り合う高い倍音の群れ。うなるような金属の音
    Clang,
    /// 雑音を 1 周期に切ったもの
    Static,
}

impl WaveTable {
    pub const ALL: [Self; 8] = [
        Self::Shapes,
        Self::Hollow,
        Self::Sync,
        Self::Vowel,
        Self::Steps,
        Self::Comb,
        Self::Clang,
        Self::Static,
    ];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shapes => "shapes",
            Self::Hollow => "hollow",
            Self::Sync => "sync",
            Self::Vowel => "vowel",
            Self::Steps => "steps",
            Self::Comb => "comb",
            Self::Clang => "clang",
            Self::Static => "static",
        }
    }
}

/// アナログシンセのオシレーターの波。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum AnalogWave {
    /// ノコギリ波
    #[default]
    Sawtooth,
    /// 矩形波。幅は `an_width`
    Pulse,
    /// 三角波。`an_width` で、頂点が前後へ寄る
    Triangle,
    /// サイン波
    SineWave,
}

impl AnalogWave {
    pub const ALL: [Self; 4] = [Self::Sawtooth, Self::Pulse, Self::Triangle, Self::SineWave];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sawtooth => "sawtooth",
            Self::Pulse => "pulse",
            Self::Triangle => "triangle",
            Self::SineWave => "sine_wave",
        }
    }
}

/// アナログシンセのフィルターの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum AnalogFilter {
    /// 高い音を削る (12 dB/oct)
    #[default]
    Lp12,
    /// カットオフのまわりだけを残す
    Bp12,
    /// 低い音を削る (12 dB/oct)
    Hp12,
    /// 高い音を削る (24 dB/oct)。`an_drive_db` で歪み、レゾナンスを上げきると、自分で鳴り出す
    Ladder,
}

impl AnalogFilter {
    pub const ALL: [Self; 4] = [Self::Lp12, Self::Bp12, Self::Hp12, Self::Ladder];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lp12 => "lp12",
            Self::Bp12 => "bp12",
            Self::Hp12 => "hp12",
            Self::Ladder => "ladder",
        }
    }
}

/// 歪みの種類。強さは `drive_db`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Distortion {
    /// ウェーブフォルダー (はみ出した分を折り返す)
    #[default]
    Fold,
    /// ハードクリップ (±1 で切る)
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    Off,
    Lowpass,
    Highpass,
    Bandpass,
}

/// 使うか (EQ のバンド、サンプラーのループと逆再生)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum BandSwitch {
    #[default]
    Disabled,
    Enabled,
}

/// サチュレーターの歪みの形。どれも 0 では 0 を出し、そこでの傾きは 1 (小さい音は、そのまま通る)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum SatShape {
    /// なめらかに ±1 へ近づく (奇数倍音)
    #[default]
    Tanh,
    /// ±1 で平らに切る (角の立った奇数倍音)
    Hard,
    /// 正弦で折り返す。押し込むほど何度も折り返す (金属的な倍音)
    Sine,
    /// 上は +1、下は -0.5 で頭打ちになる (偶数倍音。大きい音では直流も出る)
    Diode,
}

impl BandSwitch {
    pub const ALL: [Self; 2] = [Self::Disabled, Self::Enabled];

    #[must_use]
    pub const fn is_on(self) -> bool {
        matches!(self, Self::Enabled)
    }

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Enabled => "enabled",
        }
    }
}

impl SatShape {
    pub const ALL: [Self; 4] = [Self::Tanh, Self::Hard, Self::Sine, Self::Diode];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tanh => "tanh",
            Self::Hard => "hard",
            Self::Sine => "sine",
            Self::Diode => "diode",
        }
    }
}

impl Instrument {
    pub const ALL: [Self; 8] = [
        Self::Saw,
        Self::Kick,
        Self::Hat,
        Self::Sampler,
        Self::Drums,
        Self::Fm,
        Self::Wavetable,
        Self::Analog,
    ];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Saw => "saw",
            Self::Kick => "kick",
            Self::Hat => "hat",
            Self::Sampler => "sampler",
            Self::Drums => "drums",
            Self::Fm => "fm",
            Self::Wavetable => "wavetable",
            Self::Analog => "analog",
        }
    }
}

impl Distortion {
    pub const ALL: [Self; 2] = [Self::Fold, Self::Clip];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fold => "fold",
            Self::Clip => "clip",
        }
    }
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::Off, Self::Lowpass, Self::Highpass, Self::Bandpass];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Lowpass => "lowpass",
            Self::Highpass => "highpass",
            Self::Bandpass => "bandpass",
        }
    }
}

/// 小数をビットで比べる。`==` は -0.0 と 0.0 を同じとみなすが、JSON にすると `-0.0` と `0.0` で違う。
/// プロジェクトの「同じ」は「保存したバイトが同じ」なので、符号まで見る
/// (履歴の変更が、いまの状態に合うかどうかを確かめるのも、この比較)。
pub(crate) trait SameBits {
    fn same_bits(&self, other: &Self) -> bool;
}

impl SameBits for f32 {
    fn same_bits(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}

impl SameBits for f64 {
    fn same_bits(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}

// `==` は、小数をビットまで見る (`SameBits`)。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Note {
    pub id: NoteId,
    /// MIDI ノート番号 (0..=127)
    pub pitch: u8,
    /// クリップ先頭からの位置 (拍)
    pub start: f64,
    /// 長さ (拍)
    pub length: f64,
    /// 1..=127
    pub velocity: u8,
}

impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        // `..` を書かない: 項目を足すと、ここで比べ方を決めることになる。
        let Self {
            id,
            pitch,
            start,
            length,
            velocity,
        } = self;
        *id == other.id
            && *pitch == other.pitch
            && start.same_bits(&other.start)
            && length.same_bits(&other.length)
            && *velocity == other.velocity
    }
}

// `==` は、小数をビットまで見る (`SameBits`)。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Clip {
    pub id: ClipId,
    pub name: String,
    /// ループの長さ (拍)
    pub length_beats: f64,
    /// 起動の設定 (モードと、クオンタイズの上書き)。
    pub launch: ClipLaunchSettings,
    /// 何を鳴らすか。JSON では、クリップの項目として `notes` か `audio` の、どちらか 1 つが並ぶ。
    #[serde(flatten)]
    pub content: ClipContent,
    /// オートメーション ([`crate::Envelope`])。先ごとに 1 つで、先の順に並ぶ。なければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Envelope>>", optional))]
    pub envelopes: Vec<Envelope>,
}

/// クリップの中身。ノートか音の、どちらか 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ClipContent {
    /// ノートの並び。`Arc` で持つ: プロジェクトを写しても中身は分け合い、書き換えるときだけ写す
    /// (`Arc::make_mut`)。だから「同じ `Arc` なら、ノートは変わっていない」と言える。
    /// 計画を作る側 (`aoto-engine` の `Planner`) は、それで索引を使い回す。
    Notes(Arc<Vec<Note>>),
    /// アセットの音 ([`crate::audio_clip`])。
    Audio(AudioClip),
}

impl ClipContent {
    /// この中身のクリップを置けるトラックの役割。
    #[must_use]
    pub const fn role(&self) -> TrackRole {
        match self {
            Self::Notes(_) => TrackRole::Track,
            Self::Audio(_) => TrackRole::Audio,
        }
    }
}

impl PartialEq for Clip {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            name,
            length_beats,
            launch,
            content,
            envelopes,
        } = self;
        *id == other.id
            && *name == other.name
            && length_beats.same_bits(&other.length_beats)
            && *launch == other.launch
            && *content == other.content
            && *envelopes == other.envelopes
    }
}

impl Clip {
    #[must_use]
    pub fn empty(id: ClipId, name: &str) -> Self {
        Self {
            id,
            name: name.to_owned(),
            length_beats: DEFAULT_CLIP_BEATS,
            launch: ClipLaunchSettings::default(),
            content: ClipContent::Notes(Arc::default()),
            envelopes: Vec::new(),
        }
    }

    /// ノートの並び。オーディオのクリップなら、空。
    #[must_use]
    pub fn notes(&self) -> &[Note] {
        match &self.content {
            ClipContent::Notes(notes) => notes,
            ClipContent::Audio(_) => &[],
        }
    }

    /// 鳴らす音。ノートのクリップなら `None`。
    #[must_use]
    pub const fn audio(&self) -> Option<&AudioClip> {
        match &self.content {
            ClipContent::Notes(_) => None,
            ClipContent::Audio(audio) => Some(audio),
        }
    }

    /// 同じクリップの写し。クリップとノートに、新しい ID を振る。ほかは同じ。
    pub(crate) fn replica(&self, ids: &mut IdAllocator) -> Result<Self, CommandError> {
        let id = ids.allocate()?;
        let content = match &self.content {
            ClipContent::Notes(notes) => {
                // 履歴の大きさは中身で数えるので、中身より大きな容量を取らない。
                let mut own = Vec::with_capacity(notes.len());
                for note in notes.iter() {
                    own.push(Note {
                        id: ids.allocate()?,
                        ..note.clone()
                    });
                }
                ClipContent::Notes(Arc::new(own))
            }
            ClipContent::Audio(audio) => ClipContent::Audio(audio.clone()),
        };
        Ok(Self {
            id,
            name: self.name.clone(),
            length_beats: self.length_beats,
            launch: self.launch,
            content,
            envelopes: self.envelopes.clone(),
        })
    }

    /// 書き換えるノートの並び (分け合っていれば、ここで写す)。オーディオのクリップなら `None`。
    pub fn notes_mut(&mut self) -> Option<&mut Vec<Note>> {
        match &mut self.content {
            ClipContent::Notes(notes) => Some(Arc::make_mut(notes)),
            ClipContent::Audio(_) => None,
        }
    }
}

// `==` は、小数をビットまで見る (`SameBits`)。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Track {
    pub id: TrackId,
    pub name: String,
    /// 役割 (トラック・リターン・グループ)。作ったあとは変わらない ([`crate::routing`])。
    pub role: TrackRole,
    /// 出力が入るグループ。`None` ならマスター。
    pub output: Option<TrackId>,
    /// リターンへのセンド (宛先の ID の小さい順)。
    pub sends: Vec<TrackSend>,
    /// デバイスチェーン。ノートを加工するもの、音源、音を加工するものの順に並び (音源のない役割には、最後の部分だけ)、並んでいる順に通る ([`crate::devices`])。
    pub devices: Vec<Device>,
    /// チェーンの中のラック ([`crate::Rack`])。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Rack>>", optional))]
    pub racks: Vec<Rack>,
    /// ドラムのパッド ([`Pad`])。ノートの順、同じノートなら弱いほうから。別の音源を選んでいるあいだも、覚えている。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Pad>>", optional))]
    pub pads: Vec<Pad>,
    /// チャンネルストリップ (音量・パン・ミュート・ソロ・アーム)。チェーンを出た音が通る ([`crate::mixer`])。
    pub strip: Strip,
    /// シーンと同じ長さ。空スロットは `None`。リターンとグループでは、いつも空の並び。
    pub clips: Vec<Option<Clip>>,
    /// このトラックの値を揺らす LFO ([`crate::Lfo`])。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Lfo>>", optional))]
    pub lfos: Vec<Lfo>,
    /// 曲の上の配置 ([`Placement`])。始まりの順に並び、重ならない。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Placement>>", optional))]
    pub song: Vec<Placement>,
    /// 曲の時間に沿って、このトラックの値を動かす線 ([`crate::Envelope`])。拍は、曲の頭から。先ごとに 1 つで、先の順に並ぶ。配置とは
    /// 別のもので、配置を動かしても動かない。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Envelope>>", optional))]
    pub lines: Vec<Envelope>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Scene {
    pub id: SceneId,
    pub name: String,
    /// 起動した行が、決めた長さだけ鳴ったあとにすること。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub follow: Option<SceneFollow>,
}

impl Scene {
    pub(crate) const fn new(id: SceneId, name: String) -> Self {
        Self {
            id,
            name,
            follow: None,
        }
    }
}

// `==` は、小数をビットまで見る (`SameBits`)。2 つのプロジェクトが等しければ、JSON も 1 バイトも違わない。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Project {
    pub tempo: f64,
    /// 拍子、ループ、パンチ、メトロノーム (`docs/architecture.md` の「トランスポート」)。
    pub transport: TransportSettings,
    /// 起動のクオンタイズと、シーンの空きスロットの扱い。
    pub launch: LaunchSettings,
    /// マスター。すべてのトラックの和が通る。
    pub master: Master,
    pub tracks: Vec<Track>,
    pub scenes: Vec<Scene>,
    /// 使う音声ファイル ([`crate::Asset`])。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Asset>>", optional))]
    pub assets: Vec<Asset>,
    /// MIDI の割り当て ([`crate::Mapping`])。1 つもなければ、JSON には現れない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Mapping>>", optional))]
    pub mappings: Vec<Mapping>,
}

impl PartialEq for Track {
    fn eq(&self, other: &Self) -> bool {
        // `..` を書かない: 項目を足すと、ここで比べ方を決めることになる。
        let Self {
            id,
            name,
            role,
            output,
            sends,
            devices,
            racks,
            pads,
            strip,
            clips,
            lfos,
            song,
            lines,
        } = self;
        *id == other.id
            && *name == other.name
            && (*role, *output) == (other.role, other.output)
            && *sends == other.sends
            && *devices == other.devices
            && *racks == other.racks
            && *pads == other.pads
            && *strip == other.strip
            && *clips == other.clips
            && *lfos == other.lfos
            && *song == other.song
            && *lines == other.lines
    }
}

impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            tempo,
            transport,
            launch,
            master,
            tracks,
            scenes,
            assets,
            mappings,
        } = self;
        tempo.same_bits(&other.tempo)
            && *transport == other.transport
            && *launch == other.launch
            && *master == other.master
            && *tracks == other.tracks
            && *scenes == other.scenes
            && *assets == other.assets
            && *mappings == other.mappings
    }
}

impl Track {
    /// 既定のチェーン ([`LEGACY_CHAIN`]: ノコギリ波、歪みなし、クラッシャーなし、フィルターなし、0 dB) のトラック。
    /// `devices` は、チェーンのデバイスに並び順に付ける ID。
    #[must_use]
    pub fn new(
        id: TrackId,
        name: &str,
        scenes: usize,
        devices: [DeviceId; LEGACY_CHAIN.len()],
    ) -> Self {
        let chain = devices.into_iter().zip(LEGACY_CHAIN);
        Self {
            id,
            name: name.to_owned(),
            role: TrackRole::Track,
            output: None,
            sends: Vec::new(),
            lfos: Vec::new(),
            song: Vec::new(),
            lines: Vec::new(),
            devices: chain.map(|(id, kind)| Device::new(id, kind)).collect(),
            racks: Vec::new(),
            pads: Vec::new(),
            strip: Strip::default(),
            clips: vec![None; scenes],
        }
    }

    /// 何も挿していない、マスターへ出る、音源のないトラック (オーディオトラック・リターン・グループ)。
    #[must_use]
    pub(crate) fn bus(id: TrackId, name: &str, role: TrackRole, scenes: usize) -> Self {
        let mut bus = Self {
            id,
            name: name.to_owned(),
            role,
            output: None,
            sends: Vec::new(),
            lfos: Vec::new(),
            song: Vec::new(),
            lines: Vec::new(),
            devices: Vec::new(),
            racks: Vec::new(),
            pads: Vec::new(),
            strip: Strip::default(),
            clips: Vec::new(),
        };
        bus.clips = vec![None; bus.slots(scenes)];
        bus
    }

    /// シーンが `scenes` 個のときの、スロットの数。
    pub(crate) const fn slots(&self, scenes: usize) -> usize {
        if self.role.has_clips() {
            scenes
        } else {
            0
        }
    }

    /// チェーンの、`part` の部分 (並び順。なければ空)。
    #[must_use]
    pub fn part(&self, part: ChainPart) -> &[Device] {
        let end = |bound: &dyn Fn(ChainPart) -> bool| {
            self.devices.partition_point(|own| bound(own.kind().part()))
        };
        let range = end(&|own| own < part)..end(&|own| own <= part);
        self.devices.get(range).unwrap_or_default()
    }

    /// 音源のデバイス。リターンとグループにはない。
    #[must_use]
    pub fn source(&self) -> Option<&Device> {
        self.part(ChainPart::Instrument).first()
    }

    /// `param` を持つ最初のデバイスの、その値。なければ `None`。
    #[must_use]
    pub fn param(&self, param: ParamId) -> Option<ParamValue> {
        self.devices
            .iter()
            .find_map(|device| device.settings.get(param))
    }

    /// `param` を持つ最初のデバイスの、その値 (数のパラメータ)。なければ、数でなければ `None`。
    #[must_use]
    pub fn number(&self, param: ParamId) -> Option<f32> {
        self.param(param).and_then(ParamValue::number)
    }

    /// `param` を持つ最初のデバイスの値を書き換える (コマンドを通さずにプロジェクトを組み立てるテストや見本のためのもの)。
    ///
    /// # Errors
    ///
    /// `param` を持つデバイスがないとき、値が表の範囲に入らないとき。その場合、何も変わらない。
    pub fn tune(&mut self, param: ParamId, value: impl Into<ParamValue>) -> Result<(), ParamError> {
        let found = self
            .devices
            .iter_mut()
            .find(|device| device.settings.get(param).is_some());
        match found {
            Some(device) => device.settings.set(param, value.into()),
            None => Err(ParamError::NoSuchParam {
                device: param.device(),
                param,
            }),
        }
    }

    /// 音源の種類。音源がなければ、既定の音源。
    #[must_use]
    pub fn instrument(&self) -> Instrument {
        match self.source().map(|device| device.settings) {
            Some(DeviceSettings::Instrument { instrument, .. }) => instrument,
            _ => Instrument::default(),
        }
    }

    /// 鳴らすのに要るアセット: 音源の音 ([`Track::played`])、続いてオーディオクリップの音 (シーンの順、続いて曲の順)。
    /// 同じものが、何度も出ることがある。
    pub fn sounds(&self) -> impl Iterator<Item = AssetId> + '_ {
        let clips = self.every_clip();
        let clips = clips.filter_map(|clip| Some(clip.audio()?.asset));
        self.played().chain(clips)
    }

    /// 音源が鳴らすアセット: サンプラーの音か、ドラムのパッドの音 (パッドの順。ミュートしたものも: 外せば、すぐ鳴る)。
    pub fn played(&self) -> impl Iterator<Item = AssetId> + '_ {
        let drums = self.instrument() == Instrument::Drums;
        let pads = self.pads.iter().filter(move |_| drums);
        let pads = pads.filter_map(|pad| pad.sample);
        self.sample().into_iter().chain(pads)
    }

    /// サンプラーが鳴らすアセット。音源がサンプラーでなければ、選んであっても `None`。
    #[must_use]
    pub fn sample(&self) -> Option<AssetId> {
        match self.source().map(|device| device.settings) {
            Some(DeviceSettings::Instrument {
                instrument: Instrument::Sampler,
                sample,
                ..
            }) => sample,
            _ => None,
        }
    }
}

impl Track {
    /// `clip` のエンベロープのうち、先がこのトラックにあるもの。
    pub(crate) fn fitting(&self, clip: &Clip) -> Vec<Envelope> {
        let own = clip.envelopes.iter();
        let kept = own.filter(|own| self.stored(own.target).is_some());
        let mut kept: Vec<Envelope> = kept.cloned().collect();
        // 履歴の大きさは中身で数えるので、中身より大きな容量を取らない。
        kept.shrink_to_fit();
        kept
    }

    /// このトラックのクリップと、その場所: スロットのもの (シーンの順)、続いて曲のもの (始まりの順)。
    pub(crate) fn spots(&self) -> impl Iterator<Item = (Spot, &Clip)> {
        let slots = (1..).zip(&self.clips);
        let slots = slots.filter_map(|(scene, clip)| Some((Spot::Scene(scene), clip.as_ref()?)));
        let song = (1..).zip(&self.song);
        slots.chain(song.map(|(number, own)| (Spot::Placement(number), &own.clip)))
    }
}

impl Default for Project {
    fn default() -> Self {
        Self {
            tempo: 120.0,
            transport: TransportSettings::default(),
            launch: LaunchSettings::default(),
            master: Master::default(),
            tracks: Vec::new(),
            scenes: Vec::new(),
            assets: Vec::new(),
            mappings: Vec::new(),
        }
    }
}

impl Project {
    /// 画面確認用のデモプロジェクト。
    #[must_use]
    pub fn demo() -> Self {
        let scenes = ["Intro", "Build", "Drop", "Break", "Drop 2", "Outro"];
        let grid: [(&str, [&str; 6]); 6] = [
            (
                "Kick",
                [
                    "Kick 4x4",
                    "Kick 4x4",
                    "Kick Dist",
                    "",
                    "Kick Dist",
                    "Kick Out",
                ],
            ),
            (
                "Bass",
                ["", "Reese A", "Reese Fold", "Sub Only", "Reese Fold", ""],
            ),
            ("Lead", ["", "Arp Rise", "Saw Stab", "", "Saw Stab 2", ""]),
            (
                "Pad",
                [
                    "Glass Pad",
                    "Glass Pad",
                    "",
                    "Glass Wide",
                    "Glass Wide",
                    "Glass Pad",
                ],
            ),
            (
                "Hats",
                ["", "Hat 16th", "Hat Roll", "", "Hat Roll", "Hat 8th"],
            ),
            ("FX", ["Noise In", "Riser", "", "Tape Stop", "Impact", ""]),
        ];
        let mut last_id = 0;
        let scenes = scenes
            .iter()
            .map(|name| Scene::new(demo_id(&mut last_id), (*name).to_owned()))
            .collect();
        let mut rows = Vec::new();
        for (name, clips) in grid {
            let id: TrackId = demo_id(&mut last_id);
            let clips: Vec<Option<Clip>> = clips
                .iter()
                .map(|clip| (!clip.is_empty()).then(|| demo_clip(name, clip, &mut last_id)))
                .collect();
            rows.push((id, name, clips));
        }
        // デバイスの ID は、ほかのすべてのあとに振る (シーン、トラック、クリップ、ノートの ID は、デバイスができる前と同じ)。
        let mut tracks = Vec::new();
        for (id, name, clips) in rows {
            let mut track = Track::new(id, name, 0, [(); 5].map(|()| demo_id(&mut last_id)));
            let instrument = match name {
                "Kick" => Instrument::Kick,
                "Hats" => Instrument::Hat,
                _ => Instrument::Saw,
            };
            if let Some(DeviceSettings::Instrument {
                instrument: chosen, ..
            }) = track.devices.first_mut().map(|device| &mut device.settings)
            {
                *chosen = instrument;
            }
            track.clips = clips;
            tracks.push(track);
        }
        Self {
            tempo: 174.0,
            transport: TransportSettings::default(),
            launch: LaunchSettings::default(),
            master: Master::default(),
            tracks,
            scenes,
            assets: Vec::new(),
            mappings: Vec::new(),
        }
    }

    /// すべてのデバイスチェーンと、その持ち主 (トラックなら番号。1 始まり)。マスターが最後。
    ///
    /// チェーンを端から見るもの (検査、ID、デバイスの数) は、どれもここを通る: マスターだけを見落とさないため。
    pub fn chains(&self) -> impl Iterator<Item = (Host<usize>, &[Device])> {
        let tracks = (1..).zip(&self.tracks);
        let tracks = tracks.map(|(track, own)| (Host::Track(track), own.devices.as_slice()));
        tracks.chain([(Host::Master, self.master.devices.as_slice())])
    }

    /// このプロジェクトで使われている最大の ID。
    pub(crate) fn max_id(&self) -> Option<u64> {
        // 株は、もう消えたクリップの ID のことがある。それも、配り済みの ID。
        let song = self.tracks.iter().flat_map(|track| &track.song);
        let mut max = song.filter_map(|own| Some(own.stem?.raw())).max();
        self.for_each_id(|raw, _| {
            max = max.max(Some(raw));
            Ok(())
        })
        .ok()?;
        max
    }

    /// すべての ID を、場所つきで順にたどる。
    fn for_each_id(
        &self,
        mut visit: impl FnMut(u64, Location) -> Result<(), InvalidProject>,
    ) -> Result<(), InvalidProject> {
        for scene in &self.scenes {
            visit(scene.id.raw(), Location::Project)?;
        }
        for (index, asset) in self.assets.iter().enumerate() {
            visit(asset.id.raw(), Location::Asset(index + 1))?;
        }
        for (index, mapping) in self.mappings.iter().enumerate() {
            visit(mapping.id.raw(), Location::Mapping(index + 1))?;
        }
        for (track, found) in (1..).zip(&self.tracks) {
            visit(found.id.raw(), Location::Track(track))?;
            for (pad, own) in (1..).zip(&found.pads) {
                visit(own.id.raw(), Location::Pad { track, pad })?;
            }
        }
        for (track, chain) in self.chains() {
            for (device, found) in (1..).zip(chain) {
                visit(found.id.raw(), Location::Device { track, device })?;
            }
        }
        for (host, racks) in self.racks() {
            for rack in racks {
                visit(rack.id.raw(), Location::of(host))?;
                for chain in &rack.chains {
                    visit(chain.id.raw(), Location::of(host))?;
                }
                for own in &rack.macros {
                    visit(own.id.raw(), Location::of(host))?;
                }
            }
        }
        for (track_index, track) in self.tracks.iter().enumerate() {
            let track_number = track_index + 1;
            for (spot, clip) in track.spots() {
                visit(clip.id.raw(), spot.on(track_number))?;
                for (note, found) in (1..).zip(clip.notes()) {
                    visit(found.id.raw(), spot.note(track_number, note))?;
                }
            }
        }
        Ok(())
    }

    /// ソロのトラックが 1 本でもあるか (ミュートされているものも数える)。
    #[must_use]
    pub fn any_solo(&self) -> bool {
        self.tracks.iter().any(|track| track.strip.soloed)
    }

    /// コマンドだけで作れる状態かどうかを検査する。ファイルのように、コマンドを通らずに
    /// 入ってきたプロジェクトは、使う前に必ずこれを通す。
    /// 値の範囲はコマンドと同じ `check_*` で判定する。
    ///
    /// # Errors
    ///
    /// コマンドが断る値、シーン数と合わないスロット、
    /// 上限を超えるトラック数・ノート数、2 度使われている ID があるとき。最初に見つけた 1 つを、場所つきで返す。
    pub fn validate(&self) -> Result<(), InvalidProject> {
        let whole = Location::Project;
        located(whole, &self.tempo, check_tempo(self.tempo))?;
        located(whole, &"transport", self.transport.check())?;
        let volume = MixParam::VolumeDb.check(self.master.volume_db);
        volume.map_err(|error| InvalidProject {
            location: whole,
            problem: format!("master: {error}"),
        })?;
        check_chain(false, &self.master.devices).map_err(|(device, problem)| InvalidProject {
            location: Location::Device {
                track: Host::Master,
                device,
            },
            problem,
        })?;
        for ((host, devices), (_, racks)) in self.chains().zip(self.racks()) {
            check_racks(devices, racks).map_err(|error| InvalidProject {
                location: Location::of(host),
                problem: error.to_string(),
            })?;
        }
        self.master.check_lines().map_err(|error| InvalidProject {
            location: whole,
            problem: format!("master: the envelopes along the song: {error}"),
        })?;
        let count = self.tracks.len();
        located(whole, &count, check_track_count(count))?;
        let count = self.placements();
        located(whole, &count, check_placement_count(count))?;
        self.check_scene_follows()
            .map_err(|(scene, problem)| InvalidProject {
                location: whole,
                problem: format!("scene {scene}: {problem}"),
            })?;
        for (index, track) in self.tracks.iter().enumerate() {
            self.validate_track(index + 1, track)?;
        }
        self.check_routing()
            .map_err(|(host, error)| InvalidProject {
                location: Location::of(host),
                problem: error.to_string(),
            })?;
        self.check_histories()
            .map_err(|(host, error)| InvalidProject {
                location: Location::of(host),
                problem: error.to_string(),
            })?;
        let count = self.assets.len();
        located(whole, &count, check_asset_count(count))?;
        for (index, asset) in self.assets.iter().enumerate() {
            let here = Location::Asset(index + 1);
            located(here, &asset.source.content, asset.source.check())?;
        }
        if let Some((id, location)) = dangling(&self.assets, &asset_uses(self)) {
            return Err(InvalidProject {
                location,
                problem: format!("it uses asset {id}, which does not exist"),
            });
        }
        self.check_mappings()
            .map_err(|(mapping, error)| InvalidProject {
                location: Location::Mapping(mapping),
                problem: error.to_string(),
            })?;
        let mut seen = BTreeSet::new();
        self.for_each_id(|raw, location| {
            if seen.insert(raw) {
                return Ok(());
            }
            Err(InvalidProject {
                location,
                problem: format!(
                    "id {raw} is used more than once, but every track, device, rack, pad, scene, clip, note, asset and mapping needs its own id"
                ),
            })
        })
    }

    /// 長い履歴を持つデバイスが、多すぎないか ([`check_histories`])。
    pub(crate) fn check_histories(&self) -> Result<(), (Host<usize>, ChainError)> {
        check_histories(self.chains())
    }

    fn validate_track(&self, number: usize, track: &Track) -> Result<(), InvalidProject> {
        let here = Location::Track(number);
        let plays = track.role.has_instrument();
        check_chain(plays, &track.devices).map_err(|(device, problem)| InvalidProject {
            location: Location::Device {
                track: Host::Track(number),
                device,
            },
            problem,
        })?;
        check_pads(plays, &track.pads).map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
        check_pad_chains(&track.racks, &track.pads).map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
        track.strip.check().map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
        track
            .check_role(self.scenes.len())
            .map_err(|problem| InvalidProject {
                location: here,
                problem,
            })?;
        for (spot, clip) in track.spots() {
            validate_clip(number, spot, clip)?;
        }
        check_song(track).map_err(|(placement, problem)| InvalidProject {
            location: Location::Placement {
                track: number,
                placement,
            },
            problem,
        })?;
        check_follows(track).map_err(|(scene, problem)| InvalidProject {
            location: Location::Slot {
                track: number,
                scene,
            },
            problem,
        })?;
        check_targets(track).map_err(|(spot, error)| InvalidProject {
            location: spot.on(number),
            problem: error.to_string(),
        })?;
        check_song_lines(track).map_err(|error| InvalidProject {
            location: here,
            problem: format!("the envelopes along the song: {error}"),
        })?;
        check_lfos(track).map_err(|(lfo, error)| InvalidProject {
            location: here,
            problem: format!("LFO {lfo}: {error}"),
        })
    }

    // ここから clip_position までが、selector (番号か ID) を「いまの状態での位置」にする唯一の場所。

    pub(crate) fn track_index(&self, track: TrackRef) -> Result<usize, CommandError> {
        position_of(&self.tracks, track).ok_or(CommandError::NoSuchTrack(track))
    }

    pub(crate) fn scene_index(&self, scene: SceneRef) -> Result<usize, CommandError> {
        position_of(&self.scenes, scene).ok_or(CommandError::NoSuchScene(scene))
    }

    /// アセットと、その位置 (0 始まり)。
    pub(crate) fn asset_position(&self, asset: AssetRef) -> Result<(usize, &Asset), CommandError> {
        position_of(&self.assets, asset)
            .and_then(|index| Some((index, self.assets.get(index)?)))
            .ok_or(CommandError::NoSuchAsset(asset))
    }

    /// 割り当てと、その位置 (0 始まり)。
    fn mapping_position(&self, mapping: MappingRef) -> Result<(usize, &Mapping), CommandError> {
        position_of(&self.mappings, mapping)
            .and_then(|index| Some((index, self.mappings.get(index)?)))
            .ok_or(CommandError::NoSuchMapping(mapping))
    }

    /// 割り当て 1 つを `set` で書き換える変更。
    fn remap(
        &self,
        mapping: MappingRef,
        set: impl FnOnce(&mut Mapping),
    ) -> Result<Vec<Change>, CommandError> {
        let (index, before) = self.mapping_position(mapping)?;
        let mut after = before.clone();
        set(&mut after);
        self.check_mapping(&after)?;
        Ok(vec![Change::MappingChanged {
            mapping: index + 1,
            before: Box::new(before.clone()),
            after: Box::new(after),
        }])
    }

    /// `asset` が指すアセット。
    ///
    /// # Errors
    ///
    /// そのアセットがないとき。
    pub fn asset(&self, asset: AssetRef) -> Result<&Asset, CommandError> {
        self.asset_position(asset).map(|(_, asset)| asset)
    }

    /// アセットをもう 1 つ足せるか。ファイルを写す前に確かめるためのもの。
    ///
    /// # Errors
    ///
    /// 上限 ([`crate::MAX_ASSETS`]) まであるとき。
    pub fn check_room_for_asset(&self) -> Result<(), CommandError> {
        check_asset_count(self.assets.len() + 1)
    }

    /// サンプラーの音を選べるトラック ([`Command::TrackSetSample`])。
    ///
    /// # Errors
    ///
    /// ないとき、音源を持たないとき。
    pub fn sampler_track(&self, track: TrackRef) -> Result<TrackId, CommandError> {
        self.instrument_of(track).map(|(id, _)| id)
    }

    /// シーンの ID。
    ///
    /// # Errors
    ///
    /// シーンがないとき。
    pub fn scene_id(&self, scene: SceneRef) -> Result<SceneId, CommandError> {
        let found = self.scenes.get(self.scene_index(scene)?);
        found
            .map(|own| own.id)
            .ok_or(CommandError::NoSuchScene(scene))
    }

    /// オーディオトラックを 1 つ足して ([`Command::AudioTrackAdd`])、そのクリップを置けるシーン。
    ///
    /// # Errors
    ///
    /// シーンがないとき、もうトラックを足せないとき。
    pub fn scene_for_new_audio_track(&self, scene: SceneRef) -> Result<SceneId, CommandError> {
        let found = self.scene_id(scene)?;
        self.check_room(TrackRole::Audio)?;
        Ok(found)
    }

    /// 楽器のトラックを足して、そこにクリップを置けるシーンの ID。
    ///
    /// # Errors
    ///
    /// シーンがないとき、トラックをもう足せないとき。
    pub fn scene_for_new_instrument_track(&self, scene: SceneRef) -> Result<SceneId, CommandError> {
        let found = self.scene_id(scene)?;
        self.check_room(TrackRole::Track)?;
        Ok(found)
    }

    pub(crate) fn track(&self, track: TrackRef) -> Result<&Track, CommandError> {
        let index = self.track_index(track)?;
        self.tracks
            .get(index)
            .ok_or(CommandError::NoSuchTrack(track))
    }

    /// クリップを持つトラック。リターンとグループは断る。
    pub(crate) fn clip_track(&self, track: TrackRef) -> Result<&Track, CommandError> {
        let found = self.track(track)?;
        if found.role.has_clips() {
            return Ok(found);
        }
        Err(CommandError::NoClips {
            track,
            role: found.role,
        })
    }

    /// 音源のあるトラック。オーディオトラックは断る。
    pub(crate) fn instrument_track(&self, track: TrackRef) -> Result<&Track, CommandError> {
        let found = self.clip_track(track)?;
        if found.role.has_instrument() {
            return Ok(found);
        }
        Err(CommandError::NoInstrument { track })
    }

    /// `track` の音源のデバイスと、トラックの ID。
    pub(crate) fn instrument_of(
        &self,
        track: TrackRef,
    ) -> Result<(TrackId, &Device), CommandError> {
        let found = self.instrument_track(track)?;
        let device = found.source().ok_or(CommandError::NoSuchDevice {
            track: track.into(),
            device: Ref::Position(1),
        })?;
        Ok((found.id, device))
    }

    /// `track` から `to` へのセンドを、`edit` で書き換える変更。
    fn resend(
        &self,
        track: TrackRef,
        to: TrackRef,
        edit: impl FnOnce(Option<TrackSend>, TrackId) -> Result<Option<TrackSend>, CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (from, to) = (self.track(track)?, self.track(to)?.id);
        self.check_send(from, to)?;
        let before = from.send_to(to).copied();
        Ok(vec![Change::Send {
            track_id: from.id,
            to,
            before,
            after: edit(before, to)?,
        }])
    }

    /// 音源のないトラック (オーディオトラック・リターン・グループ) を、末尾に足す変更。
    fn add_bus(
        &self,
        name: &str,
        role: TrackRole,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        self.check_room(role)?;
        Ok(vec![Change::TrackAdded {
            track: self.tracks.len() + 1,
            value: Box::new(Track::bus(ids.allocate()?, name, role, self.scenes.len())),
        }])
    }

    /// トラックを消す変更: 中身 (グループなら) を中のものから順に。そこへのセンド (リターンなら) と、そこを指す鍵を、先に消す。
    fn removal(&self, track: TrackRef) -> Result<Vec<Change>, CommandError> {
        let target = self.track(track)?;
        let gone = self.with_members(target.id);
        let mut changes = self.unmapped(|mapped| match mapped {
            MapTarget::SendLevel { track, to } => gone.contains(track) || *to == target.id,
            MapTarget::DeviceParam { track, .. } | MapTarget::Macro { track, .. } => {
                track.track().is_some_and(|track| gone.contains(&track))
            }
            MapTarget::TrackMix { track, .. }
            | MapTarget::ClipLaunch { track, .. }
            | MapTarget::TrackStop { track }
            | MapTarget::TrackArm { track }
            | MapTarget::TrackMute { track }
            | MapTarget::TrackSolo { track } => gone.contains(track),
            MapTarget::MasterVolume
            | MapTarget::SceneLaunch { .. }
            | MapTarget::PlayStop
            | MapTarget::TransportStart
            | MapTarget::TransportStop => false,
        });
        for from in &self.tracks {
            let sent = Automated::SendLevel { to: target.id };
            changes.extend(self.unautomated(Host::Track(from.id), |own| own == sent));
            changes.extend(from.send_to(target.id).map(|send| Change::Send {
                track_id: from.id,
                to: target.id,
                before: Some(*send),
                after: None,
            }));
        }
        let mut left = self.tracks.clone();
        let mut master = self.master.devices.clone();
        let chains = left.iter_mut();
        let chains = chains.map(|track| (Host::Track(track.id), &mut track.devices));
        for (track_id, chain) in chains.chain([(Host::Master, &mut master)]) {
            for device in chain {
                let Some(key) = device.settings.key_mut() else {
                    continue;
                };
                if let Some(before) = key.take_if(|key| gone.contains(key)) {
                    changes.push(Change::Key {
                        track_id,
                        device_id: device.id,
                        before: Some(before),
                        after: None,
                    });
                }
            }
        }
        for id in gone {
            let index = left.iter().position(|track| track.id == id);
            let index = index.ok_or(CommandError::NoSuchTrack(track))?;
            changes.push(Change::TrackRemoved {
                track: index + 1,
                value: Box::new(left.remove(index)),
            });
        }
        Ok(changes)
    }

    /// クリップと、そのトラック。クリップの ID でなら、曲の上のものも指せる。
    ///
    /// # Errors
    ///
    /// トラックがない、そこにクリップがないとき。
    pub fn clip(&self, track: TrackRef, scene: ClipRef) -> Result<(&Track, &Clip), CommandError> {
        if let Some((track_index, id)) = self.in_the_song(track, scene)? {
            let own = self.tracks.get(track_index);
            let found = own.and_then(|own| Some((own, &own.placement(id)?.clip)));
            return found.ok_or(CommandError::NoSuchClip { track, clip: scene });
        }
        self.slot_clip(track, scene)
    }

    /// `clip` が、曲の上のクリップを指しているなら、トラックの位置 (0 始まり) とクリップの ID。
    fn in_the_song(
        &self,
        track: TrackRef,
        clip: ClipRef,
    ) -> Result<Option<(usize, ClipId)>, CommandError> {
        let index = self.track_index(track)?;
        let own = self.tracks.get(index);
        Ok(match clip {
            ClipRef::Clip { clip: id } if own.is_some_and(|own| own.placement(id).is_some()) => {
                Some((index, id))
            }
            ClipRef::Clip { .. } | ClipRef::Scene(_) => None,
        })
    }

    /// スロットのクリップと、そのトラック。起動するものは、これで探す: 曲の上のクリップは起動しない。
    pub(crate) fn slot_clip(
        &self,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<(&Track, &Clip), CommandError> {
        let (track_index, scene_index) = self.slot_index(track, scene)?;
        let found = self.tracks.get(track_index);
        found
            .and_then(|t| Some((t, t.clips.get(scene_index)?.as_ref()?)))
            .ok_or(CommandError::EmptySlot { track, scene })
    }

    /// トラックと、その中のスロットの位置 (0 始まりのシーン位置)。曲の上のクリップは断る。
    fn slot_index(&self, track: TrackRef, clip: ClipRef) -> Result<(usize, usize), CommandError> {
        let track_index = self.track_index(track)?;
        self.clip_track(track)?;
        let scene_index = match clip {
            ClipRef::Scene(scene) => self.scene_index(scene)?,
            ClipRef::Clip { clip: id } => self
                .tracks
                .get(track_index)
                .and_then(|t| {
                    t.clips
                        .iter()
                        .position(|slot| slot.as_ref().is_some_and(|c| c.id == id))
                })
                .ok_or_else(|| match self.in_the_song(track, clip) {
                    Ok(Some(_)) => CommandError::InTheSong { track, clip },
                    _ => CommandError::NoSuchClip { track, clip },
                })?,
        };
        Ok((track_index, scene_index))
    }

    /// オーディオクリップを置けるスロットの、トラックとシーン (並びが変わっても、同じスロットを指す)。
    ///
    /// # Errors
    ///
    /// トラックかシーンがない・オーディオトラックではない・もうクリップがあるとき。
    pub fn empty_audio_slot(
        &self,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(TrackId, SceneId), CommandError> {
        self.empty_slot(TrackRole::Audio, track, scene)
    }

    /// オーディオトラックの ID。
    ///
    /// # Errors
    ///
    /// トラックがないとき、オーディオトラックではないとき。
    pub fn audio_track(&self, track: TrackRef) -> Result<TrackId, CommandError> {
        self.track_holding(TrackRole::Audio, track)
            .map(|own| own.id)
    }

    /// ノートのクリップを置ける、空のスロット。
    ///
    /// # Errors
    ///
    /// トラックかシーンがない・ノートを鳴らすトラックではない・もうクリップがあるとき。
    pub fn empty_note_slot(
        &self,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(TrackId, SceneId), CommandError> {
        self.empty_slot(TrackRole::Track, track, scene)
    }

    fn empty_slot(
        &self,
        role: TrackRole,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(TrackId, SceneId), CommandError> {
        let (_, scene_index) = self.vacant(role, track, scene)?;
        let target = self.track(track)?;
        let row = self.scenes.get(scene_index);
        let row = row.ok_or(CommandError::EmptySlot {
            track,
            scene: scene.into(),
        })?;
        Ok((target.id, row.id))
    }

    /// `track` が、役割 `role` のトラックなら、それ。
    pub(crate) fn track_holding(
        &self,
        role: TrackRole,
        track: TrackRef,
    ) -> Result<&Track, CommandError> {
        let target = self.clip_track(track)?;
        if target.role == role {
            return Ok(target);
        }
        Err(match role {
            TrackRole::Audio => CommandError::NeedsAudioTrack { track },
            TrackRole::Track | TrackRole::Return | TrackRole::Group => {
                CommandError::NeedsInstrumentTrack { track }
            }
        })
    }

    /// 役割 `role` のトラックの、空いているスロットの位置 (0 始まりのトラック位置・シーン位置)。
    fn vacant(
        &self,
        role: TrackRole,
        track: TrackRef,
        scene: SceneRef,
    ) -> Result<(usize, usize), CommandError> {
        let (track_index, scene_index) = self.slot_index(track, ClipRef::Scene(scene))?;
        let target = self.track_holding(role, track)?;
        if target.clips.get(scene_index).is_some_and(Option::is_some) {
            return Err(CommandError::SlotTaken { track, scene });
        }
        Ok((track_index, scene_index))
    }

    /// 中身を直すクリップと、その場所 (トラックは 0 始まりの位置)。クリップの ID でなら、曲の上のものも指せる。
    fn clip_position(
        &self,
        track: TrackRef,
        clip: ClipRef,
    ) -> Result<(usize, ClipAt, &Clip), CommandError> {
        if let Some((index, id)) = self.in_the_song(track, clip)? {
            return Ok((index, ClipAt::Clip(id), self.clip(track, clip)?.1));
        }
        let (track, scene, found) = self.slot_position(track, clip)?;
        Ok((track, ClipAt::Scene(scene + 1), found))
    }

    /// スロットのクリップと、その位置 (0 始まりのトラック位置・シーン位置)。
    fn slot_position(
        &self,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<(usize, usize, &Clip), CommandError> {
        let (track_index, scene_index) = self.slot_index(track, scene)?;
        self.tracks
            .get(track_index)
            .and_then(|t| t.clips.get(scene_index))
            .and_then(Option::as_ref)
            .map(|clip| (track_index, scene_index, clip))
            .ok_or(CommandError::EmptySlot { track, scene })
    }

    /// ノートのクリップと、その位置と、ノートの並び。オーディオのクリップは断る。
    pub(crate) fn notes_position(
        &self,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<(usize, ClipAt, &Clip, &[Note]), CommandError> {
        let (track_index, at, clip) = self.clip_position(track, scene)?;
        match &clip.content {
            ClipContent::Notes(notes) => Ok((track_index, at, clip, notes)),
            ClipContent::Audio(_) => Err(CommandError::NotANoteClip { track, scene }),
        }
    }

    /// オーディオのクリップの中身を `edit` で書き換える変更。`edit` には、使っているアセットも渡す。ノートのクリップは断る。
    fn resound(
        &self,
        track: TrackRef,
        scene: ClipRef,
        edit: impl FnOnce(&mut AudioClip, &AssetSource) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, clip) = self.clip_position(track, scene)?;
        let before = clip
            .audio()
            .ok_or(CommandError::NotAnAudioClip { track, scene })?;
        let mut after = before.clone();
        edit(&mut after, &self.asset(before.asset.into())?.source)?;
        Ok(vec![Change::ClipAudio {
            track: track_index + 1,
            at,
            before: Box::new(before.clone()),
            after: Box::new(after),
        }])
    }

    /// オーディオのクリップのワープを、`edit` の答えに替える変更。
    fn rewarp(
        &self,
        track: TrackRef,
        scene: ClipRef,
        edit: impl FnOnce(&AudioClip, &AssetSource) -> Result<Warp, CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        self.resound(track, scene, |audio, source| {
            audio.warp = Some(edit(audio, source)?);
            Ok(())
        })
    }

    /// `host` のチェーン。
    pub(crate) fn chain(&self, host: HostRef) -> Result<Chain<'_>, CommandError> {
        Ok(match host {
            Host::Master => Chain {
                place: Host::Master,
                id: Host::Master,
                plays: false,
                devices: &self.master.devices,
                racks: &self.master.racks,
            },
            Host::Track(track) => {
                let found = self.track(track)?;
                Chain {
                    place: Host::Track(self.track_index(track)? + 1),
                    id: Host::Track(found.id),
                    plays: found.role.has_instrument(),
                    devices: &found.devices,
                    racks: &found.racks,
                }
            }
        })
    }

    /// `host` のチェーンと、その中のデバイスの位置 (0 始まり)、そのデバイス。
    pub(crate) fn device_position(
        &self,
        host: HostRef,
        device: DeviceRef,
    ) -> Result<(Chain<'_>, usize, &Device), CommandError> {
        let chain = self.chain(host)?;
        let missing = CommandError::NoSuchDevice {
            track: host,
            device,
        };
        let index = position_of(chain.devices, device).ok_or(missing.clone())?;
        let found = chain.devices.get(index).ok_or(missing)?;
        Ok((chain, index, found))
    }

    /// `host` のチェーンと、その中のラックの位置 (0 始まり)。
    fn rack_position(
        &self,
        track: HostRef,
        rack: RackRef,
    ) -> Result<(Chain<'_>, usize), CommandError> {
        let chain = self.chain(track)?;
        let missing = CommandError::NoSuchRack { track, rack };
        let index = position_of(chain.racks, rack).ok_or(missing)?;
        Ok((chain, index))
    }

    /// [`rack_position`](Self::rack_position) と、ラックの中のチェーンの位置 (0 始まり)。
    pub(crate) fn rack_chain_position(
        &self,
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
    ) -> Result<(Chain<'_>, usize, usize), CommandError> {
        let (own, index) = self.rack_position(track, rack)?;
        let chains = own.racks.get(index).map(|own| own.chains.as_slice());
        let at = position_of(chains.unwrap_or_default(), chain);
        let at = at.ok_or(CommandError::NoSuchRackChain { track, rack, chain })?;
        Ok((own, index, at))
    }

    /// `track` のラックのチェーン 1 本と、そこへ新しいデバイスを挿せる位置。
    ///
    /// # Errors
    ///
    /// 持ち主・ラック・チェーンのどれかがないとき。
    pub fn room_in_rack(
        &self,
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
    ) -> Result<Room, CommandError> {
        let (own, index, at) = self.rack_chain_position(track, rack, chain)?;
        let room = own.racks.get(index);
        let room = room.and_then(|rack| racks::room(own.devices, rack, at));
        room.ok_or(CommandError::NoSuchRackChain { track, rack, chain })
    }

    /// `track` のマクロの、ラックの指し方と、ラックの中の位置 (0 始まり)。
    fn macro_position(
        &self,
        track: HostRef,
        r#macro: MacroRef,
    ) -> Result<(RackRef, usize), CommandError> {
        let missing = CommandError::NoSuchMacro { track, r#macro };
        let (rack, at) = match r#macro {
            MacroRef::Within { rack, r#macro } => {
                let (chain, index) = self.rack_position(track, rack)?;
                let own = chain.racks.get(index);
                (own, own.and_then(|own| position_of(&own.macros, r#macro)))
            }
            MacroRef::Id { id } => {
                let place = |own: &Rack| own.macros.iter().position(|own| own.id == id);
                let mut racks = self.chain(track)?.racks.iter();
                let found = racks.find_map(|own| Some((own, place(own)?)));
                found.map_or((None, None), |(own, at)| (Some(own), Some(at)))
            }
        };
        let (rack, at) = rack.zip(at).ok_or(missing)?;
        Ok((Ref::Id { id: rack.id }, at))
    }

    /// マクロ 1 つを `edit` で書き換える変更。
    fn reknob(
        &self,
        track: HostRef,
        r#macro: MacroRef,
        edit: impl FnOnce(&mut Macro) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (rack, at) = self.macro_position(track, r#macro)?;
        self.rechain(track, rack, |own| {
            own.macros.get_mut(at).map_or(Ok(()), edit)
        })
    }

    /// マクロを `value` まで回す変更。先は、`device-set-param` で 1 つずつ回したのと同じ。値の同じ先も並べる: 続けて回した段が、いつも
    /// 同じつまみの集まりになって、まとまる。
    fn turn_macro(
        &self,
        track: HostRef,
        r#macro: MacroRef,
        value: f32,
    ) -> Result<Vec<Change>, CommandError> {
        let own = self.find_macro(track, r#macro)?;
        own.check_value(value)?;
        // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
        let after = value + 0.0;
        let mut changes = vec![Change::MacroValue {
            track_id: self.chain(track)?.id,
            macro_id: own.id,
            before: own.value,
            after,
        }];
        for target in &own.targets {
            let device = Ref::Id { id: target.device };
            let turned = ParamValue::Number(target.at(after));
            changes.extend(self.turn_param(track, device, target.param, turned)?);
        }
        Ok(changes)
    }

    /// `track` のマクロ 1 つ。
    pub(crate) fn find_macro(
        &self,
        track: HostRef,
        r#macro: MacroRef,
    ) -> Result<&Macro, CommandError> {
        let (rack, at) = self.macro_position(track, r#macro)?;
        let (chain, index) = self.rack_position(track, rack)?;
        let own = chain.racks.get(index).and_then(|own| own.macros.get(at));
        own.ok_or(CommandError::NoSuchMacro { track, r#macro })
    }

    /// デバイスのパラメータ 1 つを `value` にする変更。
    fn turn_param(
        &self,
        track: HostRef,
        device: DeviceRef,
        param: ParamId,
        value: ParamValue,
    ) -> Result<Vec<Change>, CommandError> {
        let (chain, _, found) = self.device_position(track, device)?;
        let missing = ParamError::NoSuchParam {
            device: found.kind(),
            param,
        };
        let before = found.settings.get(param).ok_or(missing)?;
        let descriptor = param.descriptor();
        descriptor.check(value)?;
        Ok(vec![Change::Param {
            track_id: chain.id,
            device_id: found.id,
            param,
            before,
            after: descriptor.canonical(value),
        }])
    }

    /// ラック 1 つを `edit` で書き換える変更。デバイスの並びは変えない。
    fn rechain(
        &self,
        track: HostRef,
        rack: RackRef,
        edit: impl FnOnce(&mut Rack) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (chain, index) = self.rack_position(track, rack)?;
        let mut after = chain.racks.to_vec();
        after.get_mut(index).map_or(Ok(()), edit)?;
        check_racks(chain.devices, &after)?;
        let mut changes = self.unmapped_with(&chain, &[], &after);
        changes.push(Change::Racks {
            track_id: chain.id,
            before: chain.racks.to_vec(),
            after,
        });
        Ok(changes)
    }

    /// ラックのチェーン 1 本の、名前・音量・ミュートを `edit` で書き換える変更。
    fn remix(
        &self,
        track: HostRef,
        rack: RackRef,
        chain: RackChainRef,
        edit: impl FnOnce(&mut RackChain),
    ) -> Result<Vec<Change>, CommandError> {
        let (_, _, at) = self.rack_chain_position(track, rack, chain)?;
        self.rechain(track, rack, |own| {
            own.chains.get_mut(at).map(edit);
            Ok(())
        })
    }

    /// `chain` からデバイス `gone` が抜け、ラックの表が `after` になるときに、先がいなくなる MIDI の割り当てを消し、
    /// なくなるチェーンを名指ししていたパッドを、名指しなしに戻す変更。
    fn unmapped_with(&self, chain: &Chain<'_>, gone: &[DeviceId], after: &[Rack]) -> Vec<Change> {
        let knobs = |racks: &[Rack]| -> HashSet<MacroId> {
            let all = racks.iter().flat_map(|rack| &rack.macros);
            all.map(|own| own.id).collect()
        };
        let (before, left) = (knobs(chain.racks), knobs(after));
        let mut changes = self.unmapped(|mapped| match mapped {
            MapTarget::DeviceParam { device, .. } => gone.contains(device),
            MapTarget::Macro { r#macro, .. } => before.contains(r#macro) && !left.contains(r#macro),
            _ => false,
        });
        changes.extend(self.pads_unchained(chain.id, chain.racks, after));
        changes
    }

    /// `chain` のラックの表を `after` にする変更。いなくなるマクロを指していた MIDI の割り当ても、同じ段で外す。
    fn rerack(&self, chain: &Chain<'_>, after: Vec<Rack>) -> Vec<Change> {
        let mut changes = self.unmapped_with(chain, &[], &after);
        changes.extend(chain.rerack(after));
        changes
    }

    /// `chain` のラック `index` (0 始まり) を、いちばん前のデバイスが `position` (1 始まり) に来るように、中の並びのまま動かす変更。
    fn move_rack(
        &self,
        chain: &Chain<'_>,
        index: usize,
        position: usize,
    ) -> Result<Vec<Change>, CommandError> {
        let inside: Vec<DeviceId> = chain
            .racks
            .get(index)
            .into_iter()
            .flat_map(Rack::devices)
            .collect();
        let own = |device: &Device| inside.contains(&device.id);
        let (block, others): (Vec<Device>, Vec<Device>) =
            chain.devices.iter().partition(|one| own(one));
        let from = chain.devices.iter().position(own);
        let (Some(from), Some(lead)) = (from.map(|at| at + 1), block.first()) else {
            return Ok(Vec::new());
        };
        check_place(chain.plays, &others, lead.kind(), position)?;
        racks::check_rack_outside(&others, chain.racks, position)?;
        let last = block.len() - 1;
        // うしろへは、いつも先頭のものを、入る範囲の末尾へ。前へは、順に 1 つずつ。どちらも、中の並びは変わらない。
        let steps = (0..block.len()).map(|step| {
            if position > from {
                (from, position + last)
            } else {
                (from + step, position + step)
            }
        });
        let mut changes: Vec<Change> = steps
            .map(|(from, to)| Change::DeviceMoved {
                track: chain.place,
                from,
                to,
            })
            .collect();
        let ahead = position - 1;
        let order: Vec<DeviceId> = (others.iter().take(ahead))
            .chain(&block)
            .chain(others.iter().skip(ahead))
            .map(|own| own.id)
            .collect();
        changes.extend(self.rerack(chain, racks::in_order(chain.racks, &order)));
        Ok(changes)
    }

    /// `chain` から、デバイス `gone` (チェーンの順) を抜き、ラックの表を `after` にする変更。抜けるデバイスを指していた MIDI の割り当て・
    /// エンベロープ・LFO の先も、同じ段で外す。
    fn emptied(&self, chain: &Chain<'_>, gone: &[DeviceId], after: Vec<Rack>) -> Vec<Change> {
        let mut changes = self.unmapped_with(chain, gone, &after);
        changes.extend(self.unautomated(
            chain.id,
            |target| matches!(target, Automated::DeviceParam { device, .. } if gone.contains(&device)),
        ));
        let found = (1..).zip(chain.devices);
        let found = found.filter(|(_, own)| gone.contains(&own.id));
        // 1 つ抜くたびに、うしろの番号は 1 つ減る。
        changes.extend(
            found
                .zip(0..)
                .map(|((device, own), out)| Change::DeviceRemoved {
                    track: chain.place,
                    device: device - out,
                    value: Box::new(*own),
                }),
        );
        changes.extend(chain.rerack(after));
        changes
    }

    /// ストリップの切り替え 1 つを `after` にする変更。
    fn switch(
        &self,
        track: TrackRef,
        switch: Switch,
        after: bool,
    ) -> Result<Vec<Change>, CommandError> {
        let target = self.track(track)?;
        Ok(vec![Change::StripSwitch {
            track_id: target.id,
            switch,
            before: target.strip.switch(switch),
            after,
        }])
    }

    /// エフェクトのデバイス (音源ではないもの) の位置。音源を指していたら断る。
    fn effect_position(
        &self,
        host: HostRef,
        device: DeviceRef,
    ) -> Result<(Chain<'_>, usize, &Device), CommandError> {
        let found = self.device_position(host, device)?;
        if found.2.kind() == DeviceKind::Instrument {
            return Err(ChainError::InstrumentIsFixed.into());
        }
        Ok(found)
    }

    /// ノート 1 つの値を `set` で書き換える変更。`check` は、ノートが見つかったあとに値を確かめる。
    fn renote(
        &self,
        (track, scene, note): (TrackRef, ClipRef, NoteRef),
        check: impl FnOnce(&Clip) -> Result<(), CommandError>,
        set: impl FnOnce(&mut Note),
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, clip, notes) = self.notes_position(track, scene)?;
        let index = note_index(notes, note)?;
        let before = notes.get(index).ok_or(CommandError::NoSuchNote(note))?;
        check(clip)?;
        let mut after = before.clone();
        set(&mut after);
        Ok(vec![Change::Note {
            track: track_index + 1,
            at,
            note: index + 1,
            before: before.clone(),
            after,
        }])
    }

    /// プロジェクトの起動の設定を `set` で書き換える変更。
    fn relaunch(&self, set: impl FnOnce(&mut LaunchSettings)) -> Vec<Change> {
        let mut after = self.launch;
        set(&mut after);
        vec![Change::Launch {
            before: self.launch,
            after,
        }]
    }

    /// クリップの起動の設定を `set` で書き換える変更。
    fn reclip(
        &self,
        track: TrackRef,
        scene: ClipRef,
        set: impl FnOnce(&mut ClipLaunchSettings),
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, scene_index, clip) = self.slot_position(track, scene)?;
        let mut after = clip.launch;
        set(&mut after);
        Ok(vec![Change::ClipLaunch {
            track: track_index + 1,
            scene: scene_index + 1,
            before: clip.launch,
            after,
        }])
    }

    /// スロットの中身を `after` にする変更。いまのクリップを名指ししているフォローアクションは、先に「何もしない」にする。
    fn reslot(&self, track: usize, scene: usize, after: Option<Clip>) -> Vec<Change> {
        let clips = self.tracks.get(track).map(|track| &track.clips);
        let before = clips.and_then(|clips| clips.get(scene)?.as_ref());
        let mut changes = Vec::new();
        for (index, clip) in clips.into_iter().flatten().enumerate() {
            let (Some(gone), Some(clip)) = (before, clip) else {
                continue;
            };
            let launch = ClipLaunchSettings {
                follow: clip.launch.follow.map(|follow| follow.without(gone.id)),
                ..clip.launch
            };
            if clip.id != gone.id && launch != clip.launch {
                changes.push(Change::ClipLaunch {
                    track: track + 1,
                    scene: index + 1,
                    before: clip.launch,
                    after: launch,
                });
            }
        }
        changes.push(Change::Slot {
            track: track + 1,
            scene: scene + 1,
            before: before.cloned().map(Box::new),
            after: after.map(Box::new),
        });
        changes
    }

    /// シーンの位置 (0 始まり) と中身。
    fn scene_position(&self, scene: SceneRef) -> Result<(usize, &Scene), CommandError> {
        let index = self.scene_index(scene)?;
        let own = self.scenes.get(index);
        Ok((index, own.ok_or(CommandError::NoSuchScene(scene))?))
    }

    /// シーンのフォローアクションを `after` にする変更。
    fn refollow(
        &self,
        scene: SceneRef,
        after: Option<SceneFollow>,
    ) -> Result<Vec<Change>, CommandError> {
        let (_, own) = self.scene_position(scene)?;
        Ok(vec![Change::SceneFollow {
            scene_id: own.id,
            before: own.follow,
            after,
        }])
    }

    /// シーンのフォローアクションが、どれも範囲の中の値で、いまあるシーンだけを名指ししているか。通らなければ、どのシーンの何が
    /// おかしいか。
    pub(crate) fn check_scene_follows(&self) -> Result<(), (SceneId, String)> {
        for own in &self.scenes {
            let Some(follow) = own.follow else { continue };
            follow
                .check()
                .map_err(|error| (own.id, error.to_string()))?;
            let here = |id| self.scenes.iter().any(|scene| scene.id == id);
            if let Some(target) = follow.targets().find(|target| !here(*target)) {
                return Err((
                    own.id,
                    format!("its follow action starts scene {target}, which does not exist"),
                ));
            }
        }
        Ok(())
    }

    /// シーンを消す変更: 指していた割り当て、その行のクリップ (と、それへの名指し)、行への名指し、シーンの順。
    fn scene_removal(&self, scene: SceneRef) -> Result<Vec<Change>, CommandError> {
        let (index, own) = self.scene_position(scene)?;
        let mut changes = self.unmapped(|mapped| match mapped {
            MapTarget::SceneLaunch { scene } | MapTarget::ClipLaunch { scene, .. } => {
                *scene == own.id
            }
            MapTarget::DeviceParam { .. }
            | MapTarget::TrackMix { .. }
            | MapTarget::SendLevel { .. }
            | MapTarget::MasterVolume
            | MapTarget::Macro { .. }
            | MapTarget::TrackStop { .. }
            | MapTarget::PlayStop
            | MapTarget::TransportStart
            | MapTarget::TransportStop
            | MapTarget::TrackArm { .. }
            | MapTarget::TrackMute { .. }
            | MapTarget::TrackSolo { .. } => false,
        });
        for (track, own) in self.tracks.iter().enumerate() {
            if own.clips.get(index).is_some_and(Option::is_some) {
                changes.extend(self.reslot(track, index, None));
            }
        }
        for other in self.scenes.iter().filter(|other| other.id != own.id) {
            let after = other
                .follow
                .map(|follow| follow.renamed(|scene| (scene != own.id).then_some(scene)));
            if after != other.follow {
                changes.push(Change::SceneFollow {
                    scene_id: other.id,
                    before: other.follow,
                    after,
                });
            }
        }
        changes.push(Change::SceneRemoved {
            scene: index + 1,
            value: own.clone(),
        });
        Ok(changes)
    }

    /// シーンを、すぐ下に、その行のクリップごと写す変更。
    fn duplicate_scene(
        &self,
        scene: SceneRef,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (index, own) = self.scene_position(scene)?;
        let below = index + 2;
        let copy = ids.allocate()?;
        let itself = |scene| Some(if scene == own.id { copy } else { scene });
        let mut changes = vec![Change::SceneAdded {
            scene: below,
            value: Scene {
                id: copy,
                name: own.name.clone(),
                follow: own.follow.map(|follow| follow.renamed(itself)),
            },
        }];
        for (track, own) in (1..).zip(&self.tracks) {
            let Some(clip) = own.clips.get(index).and_then(Option::as_ref) else {
                continue;
            };
            let mut copy = clip.replica(ids)?;
            copy.launch = clip.launch.renamed(clip.id, copy.id, true);
            // `reslot` は使えない: いまの並びの `below` には、まだ次のシーンのクリップがいる。
            changes.push(Change::Slot {
                track,
                scene: below,
                before: None,
                after: Some(Box::new(copy)),
            });
        }
        Ok(changes)
    }

    /// クリップを、空いているスロットへ移す変更。
    ///
    /// 同じトラックの中なら、クリップを名指しするフォローアクションはそのまま残す。途中の状態でも「いないクリップを
    /// 名指ししない」ように、消すときと同じく先に外し、移したあとに戻す。
    fn move_clip(
        &self,
        (track, scene): (TrackRef, ClipRef),
        (to_track, to_scene): (TrackRef, SceneRef),
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, scene_index, clip) = self.slot_position(track, scene)?;
        let (new_track, new_scene) = self.vacant(clip.content.role(), to_track, to_scene)?;
        let same_track = track_index == new_track;
        let mut changes = self.reslot(track_index, scene_index, None);
        let mut names = Vec::new();
        for change in &changes {
            if let Change::ClipLaunch {
                track,
                scene,
                before,
                after,
            } = change
            {
                names.push(Change::ClipLaunch {
                    track: *track,
                    scene: *scene,
                    before: *after,
                    after: *before,
                });
            }
        }
        let moved = Clip {
            launch: clip.launch.renamed(clip.id, clip.id, same_track),
            envelopes: self.fitting(clip, new_track),
            ..clip.clone()
        };
        changes.extend(self.reslot(new_track, new_scene, Some(moved)));
        if same_track {
            changes.extend(names);
        }
        Ok(changes)
    }

    /// `clip` のエンベロープのうち、トラック `to` (0 始まり) に先のあるもの。
    fn fitting(&self, clip: &Clip, to: usize) -> Vec<Envelope> {
        let to = self.tracks.get(to);
        to.map_or_else(Vec::new, |to| to.fitting(clip))
    }

    /// `host` の、`gone` を動かすエンベロープを消し、LFO が `gone` を動かすのをやめる変更。先を消す変更より前に並べる。
    fn unautomated(&self, host: Host<TrackId>, gone: impl Fn(Automated) -> bool) -> Vec<Change> {
        let mut tracks = self.tracks.iter();
        let track = tracks.find(|track| Host::Track(track.id) == host);
        let clips = track.into_iter().flat_map(Track::every_clip);
        let lfos = track.into_iter().flat_map(|track| (1..).zip(&track.lfos));
        let lfos = lfos.filter_map(|(number, lfo)| {
            let mut after = lfo.clone();
            let own = lfo.targets.iter().filter(|own| gone(own.target));
            own.for_each(|own| after.aim(own.target, None));
            let track_id = host.track()?;
            (after != *lfo).then(|| Change::Lfo {
                track_id,
                lfo: number,
                before: Some(Box::new(lfo.clone())),
                after: Some(Box::new(after)),
            })
        });
        let song = self.lines_of(host).unwrap_or_default().iter();
        let song = song.filter(|own| gone(own.target));
        let song = song.map(|own| line_change(host, own.target, Some(own), None));
        clips
            .flat_map(|clip| {
                let own = clip.envelopes.iter().filter(|own| gone(own.target));
                own.map(|own| Change::Envelope {
                    clip_id: clip.id,
                    target: own.target,
                    before: Some(own.clone()),
                    after: None,
                })
            })
            .chain(song)
            .chain(lfos)
            .collect()
    }

    /// トラック `track` の LFO `lfo` を `edit` で書き換える変更。
    fn retune(
        &self,
        track: TrackRef,
        lfo: LfoRef,
        edit: impl FnOnce(&mut Lfo) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let own = self.track(track)?;
        let (index, before) = lfo_position(own, track, lfo)?;
        let mut after = before.clone();
        edit(&mut after)?;
        after.check()?;
        Ok(vec![Change::Lfo {
            track_id: own.id,
            lfo: index + 1,
            before: Some(Box::new(before.clone())),
            after: Some(Box::new(after)),
        }])
    }

    /// エンベロープ 1 つを、`edit` で書き換える変更。`edit` は、先といまの点の並びを受け取り (なければ `None`)、あとの点の並びを返す
    /// (`None` なら、エンベロープを消す)。
    fn reshape(
        &self,
        (track, home): (HostRef, LineHomeRef),
        target: EnvelopeTargetRef,
        edit: impl FnOnce(
            Automated,
            Option<&[EnvelopePoint]>,
        ) -> Result<Option<Vec<EnvelopePoint>>, CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let own = self.chain(track)?.id;
        let (kind, clip) = match home {
            LineHome::Song => (LineHome::Song, None),
            LineHome::Clip(clip) => {
                let track = track.track().ok_or(EnvelopeError::OnMaster)?;
                (LineHome::Clip(()), Some(self.clip_position(track, clip)?.2))
            }
        };
        let lines = clip.map(|clip| clip.envelopes.as_slice());
        let lines = lines.or_else(|| self.lines_of(own)).unwrap_or_default();
        let target = self.line_target(track, target)?;
        let before = line_to(lines, target);
        let points = edit(target, before.map(|own| own.points.as_slice()))?;
        if before.is_none() && points.is_some() && lines.len() >= MAX_ENVELOPES_PER_CLIP {
            let found = lines.len() + 1;
            return Err(EnvelopeError::TooManyEnvelopes { found }.into());
        }
        let after = points.map(|points| Envelope::of(kind, target, &points));
        let after = after.transpose()?;
        Ok(match clip {
            Some(clip) => vec![Change::Envelope {
                clip_id: clip.id,
                target,
                before: before.cloned(),
                after,
            }],
            None => vec![line_change(own, target, before, after.as_ref())],
        })
    }

    /// `clip` の写しを、空いているスロット (0 始まりの `to_track` と `to_scene`) に置く変更。
    fn replicate(
        &self,
        clip: &Clip,
        same_track: bool,
        (to_track, to_scene): (usize, usize),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let mut copy = clip.replica(ids)?;
        copy.launch = clip.launch.renamed(clip.id, copy.id, same_track);
        copy.envelopes = self.fitting(clip, to_track);
        Ok(self.reslot(to_track, to_scene, Some(copy)))
    }

    /// 編集コマンドを、いまの状態に対する変更の並び ([`Change`]) にする。プロジェクトは変えない。
    /// 並びを順に適用すると、コマンドを実行したことになる。逆順に逆向きで適用すると、取り消したことになる。
    ///
    /// **`Command` に編集の variant を足したら、ここに腕を足して、取り消せるだけの中身を持つ変更を返す。**
    /// 「それ以外」の腕 (`_ =>`) は書けない (コンパイルが通らない) ので、変更を持たない編集は作れない。
    /// 新しく作るものの ID は `ids` から取る。`Undo` / `Redo` と再生のコマンドは [`crate::Session`] が処理し、ここへは来ない。
    #[deny(
        clippy::wildcard_enum_match_arm,
        clippy::match_wildcard_for_single_variants,
        reason = "Command に variant を足したら、その変更 (Undo で戻すための中身) をここで選ぶ"
    )]
    #[expect(clippy::too_many_lines, reason = "組ごとのファイルに分けるまで (#392)")]
    pub(crate) fn plan(
        &self,
        command: &Command,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Command::TrackAdd { name } => {
                self.check_room(TrackRole::Track)?;
                let id = ids.allocate()?;
                let mut devices = [DeviceId::from_raw(0); LEGACY_CHAIN.len()];
                for device in &mut devices {
                    *device = ids.allocate()?;
                }
                Ok(vec![Change::TrackAdded {
                    track: self.tracks.len() + 1,
                    value: Box::new(Track::new(id, name, self.scenes.len(), devices)),
                }])
            }
            Command::AudioTrackAdd { name } => self.add_bus(name, TrackRole::Audio, ids),
            Command::ReturnAdd { name } => self.add_bus(name, TrackRole::Return, ids),
            Command::GroupAdd { name } => self.add_bus(name, TrackRole::Group, ids),
            Command::TrackSetOutput { track, group } => {
                let target = self.track(*track)?;
                let after = group.map(|group| self.track(group)).transpose()?;
                let after = after.map(|group| group.id);
                self.check_output(target, after)?;
                Ok(vec![Change::Output {
                    track_id: target.id,
                    before: target.output,
                    after,
                }])
            }
            Command::SendSet {
                track,
                to,
                level_db,
            } => self.resend(*track, *to, |before, to| {
                let level_db = MixParam::VolumeDb.accept(*level_db)?;
                let pre = before.is_some_and(|send| send.pre);
                Ok(Some(TrackSend { to, level_db, pre }))
            }),
            Command::SendSetPre { track, to, pre } => {
                let from = self.track(*track)?.id;
                self.resend(*track, *to, |before, to| {
                    let before = before.ok_or(RoutingError::NoSuchSend { from, to })?;
                    Ok(Some(TrackSend {
                        pre: *pre,
                        ..before
                    }))
                })
            }
            Command::SendRemove { track, to } => {
                let from = self.track(*track)?.id;
                let removed = self.resend(*track, *to, |before, to| {
                    before.ok_or(RoutingError::NoSuchSend { from, to })?;
                    Ok(None)
                })?;
                let to = self.track(*to)?.id;
                let mut changes =
                    self.unmapped(|mapped| *mapped == MapTarget::SendLevel { track: from, to });
                let sent = Automated::SendLevel { to };
                changes.extend(self.unautomated(Host::Track(from), |target| target == sent));
                changes.extend(removed);
                Ok(changes)
            }
            Command::TrackRemove { track } => self.removal(*track),
            Command::TrackRename { track, name } => {
                let index = self.track_index(*track)?;
                Ok(vec![Change::TrackName {
                    track: index + 1,
                    before: self.track(*track)?.name.clone(),
                    after: name.clone(),
                }])
            }
            Command::TrackMove { track, position } => self.move_track(*track, *position),
            Command::TrackDuplicate { track } => self.duplicate_track(*track, ids),
            Command::DeviceInsert {
                track,
                position,
                kind,
                chain: into,
            } => {
                let chain = self.chain(*track)?;
                places(chain.plays, chain.devices, kind.part())?;
                check_room(chain.devices)?;
                let devices = self.chains().flat_map(|(_, chain)| chain);
                let histories = devices.filter(|device| device.kind().keeps_history());
                if kind.keeps_history() && histories.count() >= MAX_HISTORY_DEVICES {
                    return Err(ChainError::TooManyHistories.into());
                }
                check_place(chain.plays, chain.devices, *kind, *position)?;
                let id = ids.allocate()?;
                let after = match into {
                    Some(ChainPlace::Within { rack, chain: lane }) => {
                        let (_, rack, lane) = self.rack_chain_position(*track, *rack, *lane)?;
                        let new = (id, None);
                        racks::entered(chain.devices, chain.racks, new, (rack, lane), *position)?
                    }
                    Some(ChainPlace::Outside(_)) | None => {
                        check_outside(chain.devices, chain.racks, *position)?;
                        chain.racks.to_vec()
                    }
                };
                let added = Change::DeviceAdded {
                    track: chain.place,
                    device: *position,
                    value: Box::new(Device::new(id, *kind)),
                };
                let changes = self.rerack(&chain, after);
                Ok([added].into_iter().chain(changes).collect())
            }
            Command::DeviceRemove { track, device } => {
                let (chain, _, value) = self.effect_position(*track, *device)?;
                let after = racks::without(chain.racks, value.id);
                Ok(self.emptied(&chain, &[value.id], after))
            }
            Command::DeviceMove {
                track,
                device,
                position,
                chain: into,
            } => {
                let (chain, index, moved) = self.effect_position(*track, *device)?;
                let mut others = chain.devices.to_vec();
                others.retain(|own| own.id != moved.id);
                check_place(chain.plays, &others, moved.kind(), *position)?;
                let racks = match into {
                    Some(ChainPlace::Within { rack, chain: lane }) => {
                        let (_, rack, lane) = self.rack_chain_position(*track, *rack, *lane)?;
                        if moved.settings.key().is_some() {
                            return Err(RackError::KeyedAlready { device: moved.id }.into());
                        }
                        let own = (moved.id, Some(index));
                        let into = (rack, lane);
                        Some(racks::entered(&others, chain.racks, own, into, *position)?)
                    }
                    Some(ChainPlace::Outside(_)) => {
                        let after = racks::left(chain.racks, moved.id)?;
                        check_outside(&others, &after, *position)?;
                        Some(after)
                    }
                    None => {
                        let after = racks::moved(chain.devices, chain.racks, moved.id, *position)?;
                        if after.is_none() {
                            check_outside(&others, chain.racks, *position)?;
                        }
                        after
                    }
                };
                let mut changes = vec![Change::DeviceMoved {
                    track: chain.place,
                    from: index + 1,
                    to: *position,
                }];
                changes.extend(
                    racks
                        .into_iter()
                        .flat_map(|after| self.rerack(&chain, after)),
                );
                Ok(changes)
            }
            Command::DeviceSetBypass {
                track,
                device,
                bypassed,
            } => {
                let (chain, _, found) = self.effect_position(*track, *device)?;
                Ok(vec![Change::DeviceBypass {
                    track_id: chain.id,
                    device_id: found.id,
                    before: found.bypassed,
                    after: *bypassed,
                }])
            }
            Command::DeviceSetParam {
                track,
                device,
                param,
                value,
            } => match device {
                ParamHome::Device(device) => self.turn_param(*track, *device, *param, *value),
                ParamHome::Pad { pad } => self.turn_pad(*track, *pad, *param, *value),
            },
            Command::DeviceSetKey {
                track,
                device,
                source,
            } => {
                let (chain, _, found) = self.device_position(*track, *device)?;
                let source = source.map(|source| self.track(source)).transpose()?;
                let after = source.map(|source| source.id);
                self.check_key(chain.id, found, after)?;
                Ok(vec![Change::Key {
                    track_id: chain.id,
                    device_id: found.id,
                    before: found.settings.key(),
                    after,
                }])
            }
            Command::TrackSetSample { track, asset } => {
                let sample = Some(self.asset_position(*asset)?.1.id);
                let (track_id, device) = self.instrument_of(*track)?;
                let track_id = Host::Track(track_id);
                let chosen = |instrument| ParamValue::Instrument(instrument);
                Ok(vec![
                    Change::Param {
                        track_id,
                        device_id: device.id,
                        param: ParamId::Instrument,
                        before: chosen(self.track(*track)?.instrument()),
                        after: chosen(Instrument::Sampler),
                    },
                    Change::Sample {
                        track_id,
                        device_id: device.id,
                        before: device.settings.sample(),
                        after: sample,
                    },
                ])
            }
            Command::TrackClearSample { track } => {
                let (track_id, device) = self.instrument_of(*track)?;
                Ok(vec![Change::Sample {
                    track_id: Host::Track(track_id),
                    device_id: device.id,
                    before: device.settings.sample(),
                    after: None,
                }])
            }
            Command::PadAdd {
                track,
                note,
                asset,
                low,
                high,
                name,
            } => {
                let new = NewPad {
                    note: *note,
                    asset: *asset,
                    low: *low,
                    high: *high,
                    name: name.as_deref(),
                };
                self.pad_added(*track, new, ids)
            }
            Command::PadRemove { track, pad } => self.pad_removed(*track, *pad),
            Command::PadsClear { track } => self.pads_cleared(*track),
            Command::PadRename { track, pad, name } => {
                self.pad_edited(*track, *pad, |own| own.name.clone_from(name))
            }
            Command::PadSetKeys {
                track,
                pad,
                note,
                low,
                high,
            } => self.pad_edited(*track, *pad, |own| {
                own.note = *note;
                own.low = low.unwrap_or(own.low);
                own.high = high.unwrap_or(own.high);
            }),
            Command::PadSetSample { track, pad, asset } => {
                let asset = asset.map(|asset| self.asset(asset)).transpose()?;
                let sample = asset.map(|asset| asset.id);
                self.pad_edited(*track, *pad, |own| own.sample = sample)
            }
            Command::PadSetChain { track, pad, chain } => self.pad_chained(*track, *pad, *chain),
            Command::TrackSetMix {
                track,
                param,
                value,
            } => {
                let target = self.track(*track)?;
                Ok(vec![Change::StripValue {
                    track_id: target.id,
                    param: *param,
                    before: target.strip.get(*param),
                    after: param.accept(*value)?,
                }])
            }
            Command::TrackSetMute { track, muted } => self.switch(*track, Switch::Muted, *muted),
            Command::TrackSetSolo { track, soloed } => self.switch(*track, Switch::Soloed, *soloed),
            Command::TrackSetArm { track, armed } => {
                self.clip_track(*track)?;
                self.switch(*track, Switch::Armed, *armed)
            }
            Command::TrackSetMonitor { track, monitor } => {
                let target = self.clip_track(*track)?;
                if target.role != TrackRole::Audio {
                    return Err(CommandError::NothingToMonitor { track: *track });
                }
                Ok(vec![Change::StripMonitor {
                    track_id: target.id,
                    before: target.strip.monitor,
                    after: *monitor,
                }])
            }
            Command::MasterSetVolume { volume_db } => Ok(vec![Change::MasterVolume {
                before: self.master.volume_db,
                after: MixParam::VolumeDb.accept(*volume_db)?,
            }]),
            Command::SceneAdd { name } => Ok(vec![Change::SceneAdded {
                scene: self.scenes.len() + 1,
                value: Scene::new(ids.allocate()?, name.clone()),
            }]),
            Command::SceneInsert { position, name } => {
                check_scene_place(*position, self.scenes.len() + 1)?;
                Ok(vec![Change::SceneAdded {
                    scene: *position,
                    value: Scene::new(ids.allocate()?, name.clone()),
                }])
            }
            Command::SceneRename { scene, name } => {
                let (_, own) = self.scene_position(*scene)?;
                Ok(vec![Change::SceneName {
                    scene_id: own.id,
                    before: own.name.clone(),
                    after: name.clone(),
                }])
            }
            Command::SceneRemove { scene } => self.scene_removal(*scene),
            Command::SceneMove { scene, position } => {
                let (index, _) = self.scene_position(*scene)?;
                check_scene_place(*position, self.scenes.len())?;
                Ok(vec![Change::SceneMoved {
                    from: index + 1,
                    to: *position,
                }])
            }
            Command::SceneDuplicate { scene } => self.duplicate_scene(*scene, ids),
            Command::SceneSetFollow {
                scene,
                count,
                unit,
                a,
                chance_a,
                b,
                chance_b,
            } => {
                let find = |scene| self.scene_position(scene).map(|(_, own)| own.id);
                let follow = SceneFollow {
                    count: *count,
                    unit: *unit,
                    a: a.resolve(find)?,
                    chance_a: *chance_a,
                    b: b.resolve(find)?,
                    chance_b: *chance_b,
                };
                follow.check()?;
                self.refollow(*scene, Some(follow))
            }
            Command::SceneClearFollow { scene } => self.refollow(*scene, None),
            Command::ClipSet { track, scene, name } => {
                let (track_index, scene_index) = self.slot_index(*track, ClipRef::Scene(*scene))?;
                if self.track(*track)?.role == TrackRole::Audio {
                    return Err(CommandError::NeedsInstrumentTrack { track: *track });
                }
                let clip = Clip::empty(ids.allocate()?, name);
                Ok(self.reslot(track_index, scene_index, Some(clip)))
            }
            Command::ClipSetAudio {
                track,
                scene,
                asset,
                name,
            } => {
                self.empty_audio_slot(*track, *scene)?;
                let (track_index, scene_index) = self.slot_index(*track, ClipRef::Scene(*scene))?;
                let (_, Asset { id, source }) = self.asset_position(*asset)?;
                let clip = Clip {
                    id: ids.allocate()?,
                    name: (name.clone()).unwrap_or_else(|| tidy_name(&source.name, "")),
                    length_beats: natural_beats(source, self.tempo),
                    launch: ClipLaunchSettings::default(),
                    content: ClipContent::Audio(AudioClip::whole(*id, source)),
                    envelopes: Vec::new(),
                };
                Ok(self.reslot(track_index, scene_index, Some(clip)))
            }
            Command::ClipSetRegion {
                track,
                scene,
                start,
                end,
            } => self.resound(*track, *scene, |audio, source| {
                audio.region = FrameSpan {
                    start: *start,
                    end: *end,
                };
                audio.region.check(source.frames)
            }),
            Command::ClipSetStart {
                track,
                scene,
                frame,
            } => self.resound(*track, *scene, |audio, source| {
                audio.start = *frame;
                check_start_frame(*frame, source.frames)
            }),
            Command::ClipSetLoop {
                track,
                scene,
                start,
                end,
            } => self.resound(*track, *scene, |audio, source| {
                audio.loop_span = FrameSpan {
                    start: *start,
                    end: *end,
                };
                audio.loop_span.check(source.frames)
            }),
            Command::ClipSetLoopEnabled {
                track,
                scene,
                enabled,
            } => self.resound(*track, *scene, |audio, _| {
                audio.looping = *enabled;
                Ok(())
            }),
            Command::ClipSetSound {
                track,
                scene,
                param,
                value,
            } => self.resound(*track, *scene, |audio, _| {
                *audio.value_mut(*param) = param.accept(*value)?;
                Ok(())
            }),
            Command::ClipSetWarp {
                track,
                scene,
                enabled,
            } => self.rewarp(*track, *scene, |audio, _| {
                let mut warp = existing(audio.warp.as_ref())?.clone();
                warp.enabled = *enabled;
                Ok(warp)
            }),
            Command::ClipSetWarpTempo { track, scene, bpm } => {
                check_tempo(*bpm)?;
                let bpm = Bpm::clamped(*bpm);
                self.rewarp(*track, *scene, |audio, source| {
                    Ok(match &audio.warp {
                        Some(warp) => warp.at_tempo(bpm, source),
                        None => Warp::steady(audio.region, bpm, source),
                    }?)
                })
            }
            Command::ClipSetWarpBars { track, scene, bars } => {
                let length = (*bars, self.transport.time_signature);
                self.rewarp(*track, *scene, |audio, source| {
                    let before = audio.warp.as_ref();
                    Ok(Warp::of_bars(before, audio.region, length, source)?)
                })
            }
            Command::ClipScaleWarp { track, scene, by } => {
                self.rewarp(*track, *scene, |audio, source| {
                    Ok(existing(audio.warp.as_ref())?.scaled(*by, source)?)
                })
            }
            Command::WarpMarkerAdd {
                track,
                scene,
                frame,
                beat,
            } => self.rewarp(*track, *scene, |audio, source| {
                Ok(existing(audio.warp.as_ref())?.adding(*frame, *beat, source)?)
            }),
            Command::WarpMarkerMove {
                track,
                scene,
                marker,
                frame,
                beat,
            } => self.rewarp(*track, *scene, |audio, source| {
                let to = WarpMarker {
                    frame: *frame,
                    beat: *beat,
                };
                Ok(existing(audio.warp.as_ref())?.moving(*marker, to, source)?)
            }),
            Command::WarpMarkerRemove {
                track,
                scene,
                marker,
            } => self.rewarp(*track, *scene, |audio, source| {
                Ok(existing(audio.warp.as_ref())?.removing(*marker, source)?)
            }),
            Command::ClipClear { track, scene } => {
                let (track_index, scene_index) = self.slot_index(*track, *scene)?;
                Ok(self.reslot(track_index, scene_index, None))
            }
            Command::ClipMove {
                track,
                scene,
                to_track,
                to_scene,
            } => self.move_clip((*track, *scene), (*to_track, *to_scene)),
            Command::ClipCopy {
                track,
                scene,
                to_track,
                to_scene,
            } => {
                let (track_index, _, clip) = self.slot_position(*track, *scene)?;
                let to = self.vacant(clip.content.role(), *to_track, *to_scene)?;
                self.replicate(clip, track_index == to.0, to, ids)
            }
            Command::ClipDuplicate { track, scene } => {
                let (track_index, scene_index, clip) = self.slot_position(*track, *scene)?;
                let slots = self.track(*track)?.clips.iter().enumerate();
                let mut below = slots.skip(scene_index + 1);
                let empty = below.find(|(_, slot)| slot.is_none());
                let (free, _) = empty.ok_or(CommandError::NoEmptySlotBelow {
                    track: *track,
                    scene: *scene,
                })?;
                self.replicate(clip, true, (track_index, free), ids)
            }
            Command::ClipSetLength {
                track,
                scene,
                beats,
            } => {
                check_clip_length(*beats)?;
                let (track_index, at, clip) = self.clip_position(*track, *scene)?;
                let track = track_index + 1;
                // はみ出すノートを、後ろから順に消してから、長さを変える。
                let dropped = clip.notes().iter().enumerate().rev();
                let mut changes: Vec<Change> = dropped
                    .filter(|(_, note)| note.start >= *beats)
                    .map(|(index, note)| Change::NoteRemoved {
                        track,
                        at,
                        note: index + 1,
                        value: note.clone(),
                    })
                    .collect();
                changes.push(Change::ClipLength {
                    track,
                    at,
                    before: clip.length_beats,
                    after: *beats,
                });
                Ok(changes)
            }
            Command::NoteAdd {
                track,
                scene,
                pitch,
                start,
                length,
                velocity,
            } => {
                let (track_index, at, clip, notes) = self.notes_position(*track, *scene)?;
                check_pitch(*pitch)?;
                check_velocity(*velocity)?;
                check_start(*start, clip.length_beats)?;
                check_length(*length)?;
                check_note_count(notes.len() + 1)?;
                Ok(vec![Change::NoteAdded {
                    track: track_index + 1,
                    at,
                    note: notes.len() + 1,
                    value: Note {
                        id: ids.allocate()?,
                        pitch: *pitch,
                        start: *start,
                        length: *length,
                        velocity: *velocity,
                    },
                }])
            }
            Command::NoteRemove { track, scene, note } => {
                let (track_index, at, _, notes) = self.notes_position(*track, *scene)?;
                let index = note_index(notes, *note)?;
                let value = notes.get(index).ok_or(CommandError::NoSuchNote(*note))?;
                Ok(vec![Change::NoteRemoved {
                    track: track_index + 1,
                    at,
                    note: index + 1,
                    value: value.clone(),
                }])
            }
            Command::NoteMove {
                track,
                scene,
                note,
                pitch,
                start,
            } => self.renote(
                (*track, *scene, *note),
                |clip| {
                    check_pitch(*pitch)?;
                    check_start(*start, clip.length_beats)
                },
                |target| {
                    target.pitch = *pitch;
                    target.start = *start;
                },
            ),
            Command::NoteSetLength {
                track,
                scene,
                note,
                length,
            } => self.renote(
                (*track, *scene, *note),
                |_| check_length(*length),
                |target| target.length = *length,
            ),
            Command::NoteSetVelocity {
                track,
                scene,
                note,
                velocity,
            } => self.renote(
                (*track, *scene, *note),
                |_| check_velocity(*velocity),
                |target| target.velocity = *velocity,
            ),
            Command::NotesMove {
                track,
                scene,
                notes,
                beats,
                pitch,
            } => self.notes_edited((*track, *scene, notes), |note| {
                shifted(note, *beats, *pitch)
            }),
            Command::NotesStretch {
                track,
                scene,
                notes,
                beats,
            } => self.notes_edited((*track, *scene, notes), |note| Note {
                length: note.length + beats,
                ..note.clone()
            }),
            Command::NotesVelocity {
                track,
                scene,
                notes,
                by,
            } => self.notes_edited((*track, *scene, notes), |note| louder(note, *by)),
            Command::NotesRemove {
                track,
                scene,
                notes,
            } => self.notes_removed((*track, *scene, notes)),
            Command::NotesCopy {
                track,
                scene,
                notes,
                beats,
                pitch,
            } => self.notes_copied((*track, *scene, notes), (*beats, *pitch), ids),
            Command::NotesAdd {
                track,
                scene,
                notes,
            } => self.notes_added((*track, *scene), notes, ids),
            Command::NotesQuantize {
                track,
                scene,
                notes,
                grid,
                amount,
                ends,
            } => {
                let quantize = Quantize {
                    grid: *grid,
                    amount: *amount,
                    ends: *ends,
                };
                self.notes_quantized((*track, *scene, notes), quantize)
            }
            Command::NotesClear { track, scene } => {
                let (track_index, at, clip, _) = self.notes_position(*track, *scene)?;
                // ノートの並びを写してから空にすると、写した容量が残る (履歴の大きさに数えられないメモリになる)。
                let cleared = Clip {
                    id: clip.id,
                    name: clip.name.clone(),
                    length_beats: clip.length_beats,
                    launch: clip.launch,
                    content: ClipContent::Notes(Arc::default()),
                    envelopes: clip.envelopes.clone(),
                };
                Ok(vec![match at {
                    ClipAt::Scene(scene) => Change::Slot {
                        track: track_index + 1,
                        scene,
                        before: Some(Box::new(clip.clone())),
                        after: Some(Box::new(cleared)),
                    },
                    ClipAt::Clip(id) => self.arrange_replace(*track, id, cleared)?,
                }])
            }
            Command::EnvelopeSet {
                track,
                scene,
                target,
                points,
            } => self.reshape((*track, *scene), *target, |_, _| Ok(Some(points.clone()))),
            Command::EnvelopeClear {
                track,
                scene,
                target,
            } => self.reshape((*track, *scene), *target, |target, before| {
                before.ok_or(EnvelopeError::NoEnvelope { target })?;
                Ok(None)
            }),
            Command::EnvelopeSetPoint {
                track,
                scene,
                target,
                point,
            } => self.reshape((*track, *scene), *target, |_, before| {
                Ok(Some(with_point(before.unwrap_or_default(), *point)))
            }),
            Command::EnvelopeMovePoint {
                track,
                scene,
                target,
                point,
                beat,
                value,
            } => self.reshape((*track, *scene), *target, |named, before| {
                let (rest, own) = without_point(named, before, *point)?;
                if let Some(taken) = rest.iter().find(|own| own.beat == *beat) {
                    let found = taken.beat;
                    return Err(EnvelopeError::OutOfOrder {
                        found,
                        after: found,
                    }
                    .into());
                }
                let moved = EnvelopePoint {
                    beat: *beat,
                    value: *value,
                    ..own
                };
                Ok(Some(with_point(&rest, moved)))
            }),
            Command::EnvelopeRemovePoint {
                track,
                scene,
                target,
                point,
            } => self.reshape((*track, *scene), *target, |named, before| {
                Ok(Some(without_point(named, before, *point)?.0))
            }),
            Command::TempoSet { bpm } => {
                check_tempo(*bpm)?;
                Ok(vec![Change::Tempo {
                    before: self.tempo,
                    after: *bpm,
                }])
            }
            Command::AssetAdd { source } => {
                self.check_room_for_asset()?;
                source.check()?;
                Ok(vec![Change::AssetAdded {
                    asset: self.assets.len() + 1,
                    value: Box::new(Asset {
                        id: ids.allocate()?,
                        source: (**source).clone(),
                    }),
                }])
            }
            Command::AssetRemove { asset } => {
                let (index, value) = self.asset_position(*asset)?;
                check_unused(value.id, &asset_uses(self))?;
                Ok(vec![Change::AssetRemoved {
                    asset: index + 1,
                    value: Box::new(value.clone()),
                }])
            }
            Command::AssetReplace { asset, source } => {
                let (_, found) = self.asset_position(*asset)?;
                source.check()?;
                Ok(vec![Change::AssetReplaced {
                    asset_id: found.id,
                    before: Box::new(found.source.clone()),
                    after: source.clone(),
                }])
            }
            Command::TimeSignatureSet {
                numerator,
                denominator,
            } => {
                let time_signature = TimeSignature::new(*numerator, *denominator)
                    .map_err(|error| CommandError::InvalidValue(error.to_string()))?;
                Ok(self.retransport(|transport| transport.time_signature = time_signature))
            }
            Command::LoopSet { start, end } => {
                let (start, end) = self.span(*start, *end)?;
                Ok(self.retransport(|transport| {
                    transport.loop_range.start = start;
                    transport.loop_range.end = end;
                }))
            }
            Command::LoopSetEnabled { enabled } => {
                Ok(self.retransport(|transport| transport.loop_range.enabled = *enabled))
            }
            Command::PunchSet { start, end } => {
                let (start, end) = self.span(*start, *end)?;
                Ok(self.retransport(|transport| {
                    transport.punch.start = start;
                    transport.punch.end = end;
                }))
            }
            Command::PunchSetEnabled { enabled } => {
                Ok(self.retransport(|transport| transport.punch.enabled = *enabled))
            }
            Command::MetronomeSetEnabled { enabled } => {
                Ok(self.retransport(|transport| transport.metronome.enabled = *enabled))
            }
            Command::MetronomeSetLevel { db } => {
                check_metronome_level(*db)?;
                Ok(self.retransport(|transport| transport.metronome.level_db = *db))
            }
            Command::CountInSet { bars } => {
                check_count_in(*bars)?;
                Ok(self.retransport(|transport| transport.metronome.count_in_bars = *bars))
            }
            Command::LaunchSetQuantize { quantize } => {
                Ok(self.relaunch(|launch| launch.quantize = *quantize))
            }
            Command::LaunchSetEmptySlots { empty_slots } => {
                Ok(self.relaunch(|launch| launch.empty_slots = *empty_slots))
            }
            Command::ClipSetLaunchMode { track, scene, mode } => {
                self.reclip(*track, *scene, |launch| launch.mode = *mode)
            }
            Command::ClipSetLaunchQuantize {
                track,
                scene,
                quantize,
            } => self.reclip(*track, *scene, |launch| launch.quantize = *quantize),
            Command::ClipSetFollow {
                track,
                scene,
                count,
                unit,
                a,
                chance_a,
                b,
                chance_b,
            } => {
                let find = |clip| self.slot_position(*track, clip).map(|(_, _, clip)| clip.id);
                let follow = FollowAction {
                    count: *count,
                    unit: *unit,
                    a: a.resolve(find)?,
                    chance_a: *chance_a,
                    b: b.resolve(find)?,
                    chance_b: *chance_b,
                };
                follow.check()?;
                self.reclip(*track, *scene, |launch| launch.follow = Some(follow))
            }
            Command::ClipClearFollow { track, scene } => {
                self.reclip(*track, *scene, |launch| launch.follow = None)
            }
            Command::ArrangeAdd {
                track,
                scene,
                start,
                length,
            } => {
                let (own, clip) = self.slot_clip(*track, *scene)?;
                let length = length.map(beats_in_the_song).transpose()?;
                Self::arrange_add(own, clip, (self.beats_of(*start)?, length), ids)
            }
            Command::ArrangeRemove { track, placement } => self.arrange_remove(*track, *placement),
            Command::ArrangeMove {
                track,
                placement,
                start,
                to_track,
            } => self.arrange_move((*track, *placement), self.beats_of(*start)?, *to_track, ids),
            Command::PlacementsMove {
                placements,
                beats,
                tracks,
            } => {
                let (beats, tracks) = (*beats, *tracks);
                self.placements_moved(placements, Shift { beats, tracks }, ids)
            }
            Command::PlacementsCopy {
                placements,
                beats,
                tracks,
            } => {
                let (beats, tracks) = (*beats, *tracks);
                self.placements_copied(placements, Shift { beats, tracks }, ids)
            }
            Command::PlacementsRemove { placements } => self.placements_removed(placements),
            Command::ArrangeTrim {
                track,
                placement,
                start,
                end,
            } => {
                let span = (self.beats_of(*start)?, self.beats_of(*end)?);
                self.arrange_trim((*track, *placement), span, ids)
            }
            Command::ArrangeSplit {
                track,
                placement,
                at,
            } => self.arrange_split((*track, *placement), self.beats_of(*at)?, ids),
            Command::ArrangeDuplicate {
                track,
                placement,
                at,
            } => {
                let at = at.map(|at| self.beats_of(at)).transpose()?;
                self.arrange_duplicate((*track, *placement), at, ids)
            }
            Command::ArrangeOffset {
                track,
                placement,
                beats,
            } => self.arrange_offset(*track, *placement, beats_in_the_song(*beats)?, ids),
            Command::ArrangeScene {
                scene,
                start,
                length,
                rests,
            } => {
                let scene = self.scene_index(*scene)?;
                let length = length.map(beats_in_the_song).transpose()?;
                self.arrange_scene(scene, (self.beats_of(*start)?, length), *rests, ids)
            }
            Command::RackGroup { track, first, last } => {
                let (chain, first, _) = self.device_position(*track, *first)?;
                let (_, last, _) = self.device_position(*track, *last)?;
                let after = racks::grouped(chain.devices, chain.racks, (first, last), ids)?;
                Ok(self.rerack(&chain, after))
            }
            Command::RackUngroup { track, rack } => {
                let (chain, index) = self.rack_position(*track, *rack)?;
                let mut after = chain.racks.to_vec();
                racks::check_loose(&after.remove(index))?;
                Ok(self.rerack(&chain, after))
            }
            Command::RackRemove { track, rack } => {
                let (chain, index) = self.rack_position(*track, *rack)?;
                let mut after = chain.racks.to_vec();
                let gone: Vec<DeviceId> = after.remove(index).devices().collect();
                Ok(self.emptied(&chain, &gone, after))
            }
            Command::RackMove {
                track,
                rack,
                position,
            } => {
                let (chain, index) = self.rack_position(*track, *rack)?;
                self.move_rack(&chain, index, *position)
            }
            Command::RackChainAdd { track, rack, name } => {
                self.rechain(*track, *rack, |own| {
                    own.chains.push(RackChain {
                        id: ids.allocate()?,
                        name: name.clone().unwrap_or_default(),
                        gain_db: 0.0,
                        // 空のチェーンは、入った音をそのまま出す。開いて足すと、元の音が重なる。
                        muted: true,
                        devices: Vec::new(),
                    });
                    Ok(())
                })
            }
            Command::RackChainDuplicate { track, rack, chain } => {
                self.duplicate_chain(*track, *rack, *chain, ids)
            }
            Command::RackChainRemove { track, rack, chain } => {
                let (own, index, at) = self.rack_chain_position(*track, *rack, *chain)?;
                let mut after = own.racks.to_vec();
                let Some(within) = after.get_mut(index) else {
                    return Ok(Vec::new());
                };
                let gone = within.chains.get(at).cloned();
                let Some(gone) = gone else {
                    return Ok(Vec::new());
                };
                racks::check_spare(within, &gone)?;
                within.chains.remove(at);
                Ok(self.emptied(&own, &gone.devices, after))
            }
            Command::RackChainRename {
                track,
                rack,
                chain,
                name,
            } => self.remix(*track, *rack, *chain, |own| own.name.clone_from(name)),
            Command::RackChainSetGain {
                track,
                rack,
                chain,
                gain_db,
            } => self.remix(*track, *rack, *chain, |own| {
                // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
                own.gain_db = gain_db + 0.0;
            }),
            Command::RackChainSetMute {
                track,
                rack,
                chain,
                muted,
            } => self.remix(*track, *rack, *chain, |own| own.muted = *muted),
            Command::MacroAdd { track, rack, name } => self.rechain(*track, *rack, |own| {
                own.macros.push(Macro {
                    id: ids.allocate()?,
                    name: name.clone().unwrap_or_default(),
                    value: 0.0,
                    targets: Vec::new(),
                });
                Ok(())
            }),
            Command::MacroRemove { track, r#macro } => {
                let (rack, at) = self.macro_position(*track, *r#macro)?;
                self.rechain(*track, rack, |own| {
                    own.macros.remove(at);
                    Ok(())
                })
            }
            Command::MacroRename {
                track,
                r#macro,
                name,
            } => self.reknob(*track, *r#macro, |own| {
                own.name.clone_from(name);
                Ok(())
            }),
            Command::MacroMap {
                track,
                r#macro,
                device,
                param,
                from,
                to,
            } => {
                let (_, _, found) = self.device_position(*track, *device)?;
                self.reknob(*track, *r#macro, |own| {
                    own.map(found, *param, (*from, *to))?;
                    Ok(())
                })
            }
            Command::MacroUnmap {
                track,
                r#macro,
                device,
                param,
            } => {
                let (_, _, found) = self.device_position(*track, *device)?;
                self.reknob(*track, *r#macro, |own| {
                    own.unmap(found.id, *param)?;
                    Ok(())
                })
            }
            Command::MacroSet {
                track,
                r#macro,
                value,
            } => self.turn_macro(*track, *r#macro, *value),
            Command::LfoAdd { track, shape, rate } => {
                let own = self.track(*track)?;
                let found = own.lfos.len() + 1;
                if found > MAX_LFOS_PER_TRACK {
                    return Err(LfoError::TooMany { found }.into());
                }
                let id: LfoId = ids.allocate()?;
                let value = Lfo {
                    id,
                    shape: *shape,
                    rate: *rate,
                    phase: 0.0,
                    // 足すたびに違う、でたらめでない種。
                    seed: u32::try_from(id.get() & u64::from(u32::MAX)).unwrap_or(0),
                    targets: Vec::new(),
                };
                value.check()?;
                Ok(vec![Change::Lfo {
                    track_id: own.id,
                    lfo: found,
                    before: None,
                    after: Some(Box::new(value)),
                }])
            }
            Command::LfoRemove { track, lfo } => {
                let own = self.track(*track)?;
                let (index, value) = lfo_position(own, *track, *lfo)?;
                Ok(vec![Change::Lfo {
                    track_id: own.id,
                    lfo: index + 1,
                    before: Some(Box::new(value.clone())),
                    after: None,
                }])
            }
            Command::LfoSetShape { track, lfo, shape } => self.retune(*track, *lfo, |own| {
                own.shape = *shape;
                Ok(())
            }),
            Command::LfoSetRate { track, lfo, rate } => self.retune(*track, *lfo, |own| {
                own.rate = *rate;
                Ok(())
            }),
            Command::LfoSetPhase { track, lfo, phase } => self.retune(*track, *lfo, |own| {
                // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
                own.phase = phase + 0.0;
                Ok(())
            }),
            Command::LfoSetSeed { track, lfo, seed } => self.retune(*track, *lfo, |own| {
                own.seed = *seed;
                Ok(())
            }),
            Command::LfoSetDepth {
                track,
                lfo,
                target,
                depth,
            } => self.retune(*track, *lfo, |own| {
                let target = self.envelope_target(*track, *target)?;
                own.aim(target, Some(depth + 0.0));
                Ok(())
            }),
            Command::LfoClearTarget { track, lfo, target } => self.retune(*track, *lfo, |own| {
                let target = self.envelope_target(*track, *target)?;
                own.depth(target).ok_or(LfoError::NoTarget { target })?;
                own.aim(target, None);
                Ok(())
            }),
            Command::MappingAdd { source, target } => {
                check_mapping_count(self.mappings.len() + 1)?;
                let target = self.map_target(*target)?;
                let value = Mapping {
                    id: ids.allocate()?,
                    source: source.clone(),
                    target,
                    range: target.full_range(),
                };
                self.check_mapping(&value)?;
                Ok(vec![Change::MappingAdded {
                    mapping: self.mappings.len() + 1,
                    value: Box::new(value),
                }])
            }
            Command::MappingSetSource { mapping, source } => self.remap(*mapping, |mapping| {
                mapping.source.clone_from(source);
            }),
            Command::MappingSetRange { mapping, from, to } => {
                // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
                let clean = |value: f32| if value == 0.0 { 0.0 } else { value };
                let range = MapRange {
                    from: clean(*from),
                    to: clean(*to),
                };
                self.remap(*mapping, |mapping| mapping.range = Some(range))
            }
            Command::MappingRemove { mapping } => {
                let (index, value) = self.mapping_position(*mapping)?;
                Ok(vec![Change::MappingRemoved {
                    mapping: index + 1,
                    value: Box::new(value.clone()),
                }])
            }
            // 編集ではないコマンド。Session が、ここへは渡さずに処理する (`Command::route`)。
            Command::TrackStop { .. }
            | Command::TrackStopNow { .. }
            | Command::ArrangeReturn { .. }
            | Command::SceneLaunch { .. }
            | Command::ClipLaunch { .. }
            | Command::TransportStart
            | Command::TransportStop
            | Command::TransportToggle
            | Command::TransportSeek { .. }
            | Command::FollowSetSeed { .. }
            | Command::EnvelopeArm { .. }
            | Command::EnvelopeResume { .. }
            | Command::Undo
            | Command::Redo => Ok(Vec::new()),
        }
    }
}

/// デバイスのコマンドが指した、チェーン 1 本 ([`Project::chain`])。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Chain<'a> {
    /// 持ち主の、いまの番号 (1 始まり)。
    pub(crate) place: Host<usize>,
    /// 持ち主の ID。
    pub(crate) id: Host<TrackId>,
    /// 音源のあるチェーンか (トラックだけ)。
    plays: bool,
    pub(crate) devices: &'a [Device],
    pub(crate) racks: &'a [Rack],
}

impl Chain<'_> {
    /// ラックの表を `after` にする変更。変わらなければ `None`。ラックを出入りするものは、どれもここを通るので、いなくなったデバイスを
    /// 指すマクロの先も、ここで外す。
    pub(crate) fn rerack(&self, mut after: Vec<Rack>) -> Option<Change> {
        macros::release(&mut after);
        (after != self.racks).then(|| Change::Racks {
            track_id: self.id,
            before: self.racks.to_vec(),
            after,
        })
    }
}

/// プロジェクトの中の場所。番号は 1 始まり。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    Project,
    Asset(usize),
    Mapping(usize),
    Track(usize),
    Master,
    /// デバイス。`track` は、チェーンの持ち主。
    Device {
        track: Host<usize>,
        device: usize,
    },
    /// ドラムのパッド (ノートの順の番号)。
    Pad {
        track: usize,
        pad: usize,
    },
    Slot {
        track: usize,
        scene: usize,
    },
    Note {
        track: usize,
        scene: usize,
        note: usize,
    },
    /// 曲の上の配置 (始まりの順の番号)。
    Placement {
        track: usize,
        placement: usize,
    },
    PlacedNote {
        track: usize,
        placement: usize,
        note: usize,
    },
}

/// トラックの中のクリップの場所。番号は 1 始まり。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spot {
    Scene(usize),
    Placement(usize),
}

impl Spot {
    const fn on(self, track: usize) -> Location {
        match self {
            Self::Scene(scene) => Location::Slot { track, scene },
            Self::Placement(placement) => Location::Placement { track, placement },
        }
    }

    const fn note(self, track: usize, note: usize) -> Location {
        match self {
            Self::Scene(scene) => Location::Note { track, scene, note },
            Self::Placement(placement) => Location::PlacedNote {
                track,
                placement,
                note,
            },
        }
    }
}

impl std::fmt::Display for Spot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scene(scene) => write!(f, "scene {scene}"),
            Self::Placement(placement) => write!(f, "placement {placement}"),
        }
    }
}

impl Location {
    const fn of(host: Host<usize>) -> Self {
        match host {
            Host::Master => Self::Master,
            Host::Track(track) => Self::Track(track),
        }
    }
}

impl std::fmt::Display for Location {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Project => write!(f, "whole project"),
            Self::Asset(asset) => write!(f, "asset {asset}"),
            Self::Mapping(mapping) => write!(f, "MIDI mapping {mapping}"),
            Self::Track(track) => write!(f, "track {track}"),
            Self::Master => f.write_str("master"),
            Self::Device {
                track: Host::Master,
                device,
            } => write!(f, "master / device {device}"),
            Self::Device {
                track: Host::Track(track),
                device,
            } => write!(f, "track {track} / device {device}"),
            Self::Pad { track, pad } => write!(f, "track {track} / pad {pad}"),
            Self::Slot { track, scene } => write!(f, "track {track} / scene {scene}"),
            Self::Note { track, scene, note } => {
                write!(f, "track {track} / scene {scene} / note {note}")
            }
            Self::Placement { track, placement } => {
                write!(f, "track {track} / placement {placement}")
            }
            Self::PlacedNote {
                track,
                placement,
                note,
            } => write!(f, "track {track} / placement {placement} / note {note}"),
        }
    }
}

/// [`Project::validate`] が見つけた、コマンドでは作れない状態。どこの何がおかしいかを持つ。
#[derive(Debug, Clone, PartialEq)]
pub struct InvalidProject {
    pub location: Location,
    pub problem: String,
}

impl std::error::Error for InvalidProject {}

impl std::fmt::Display for InvalidProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.location {
            Location::Project => write!(f, "{}", self.problem),
            location => write!(f, "{location}: {}", self.problem),
        }
    }
}

/// `check_*` の結果に、場所と実際の値を添える。
fn located(
    location: Location,
    found: &dyn std::fmt::Display,
    result: Result<(), CommandError>,
) -> Result<(), InvalidProject> {
    result.map_err(|e| InvalidProject {
        location,
        problem: format!("{e} (found {found})"),
    })
}

fn validate_clip(track: usize, spot: Spot, clip: &Clip) -> Result<(), InvalidProject> {
    let here = spot.on(track);
    located(
        here,
        &clip.length_beats,
        check_clip_length(clip.length_beats),
    )?;
    if let Some(audio) = clip.audio() {
        audio.check().map_err(|error| InvalidProject {
            location: here,
            problem: error.to_string(),
        })?;
    }
    let count = clip.notes().len();
    located(here, &count, check_note_count(count))?;
    for (index, n) in clip.notes().iter().enumerate() {
        let here = spot.note(track, index + 1);
        located(here, &n.pitch, check_pitch(n.pitch))?;
        located(here, &n.velocity, check_velocity(n.velocity))?;
        located(here, &n.start, check_start(n.start, clip.length_beats))?;
        located(here, &n.length, check_length(n.length))?;
    }
    check_envelopes(LineHome::Clip(()), &clip.envelopes).map_err(|error| InvalidProject {
        location: here,
        problem: error.to_string(),
    })
}

/// ID を持つもの。[`position_of`] が、種類によらず同じやり方で探すためのもの。
trait Entity {
    type Id: PartialEq + Copy;
    fn id(&self) -> Self::Id;
}

impl Entity for Track {
    type Id = TrackId;
    fn id(&self) -> TrackId {
        self.id
    }
}

impl Entity for Device {
    type Id = DeviceId;
    fn id(&self) -> DeviceId {
        self.id
    }
}

impl Entity for Scene {
    type Id = SceneId;
    fn id(&self) -> SceneId {
        self.id
    }
}

impl Entity for Asset {
    type Id = AssetId;
    fn id(&self) -> AssetId {
        self.id
    }
}

impl Entity for Macro {
    type Id = MacroId;
    fn id(&self) -> MacroId {
        self.id
    }
}

impl Entity for Mapping {
    type Id = MappingId;
    fn id(&self) -> MappingId {
        self.id
    }
}

impl Entity for Rack {
    type Id = RackId;
    fn id(&self) -> RackId {
        self.id
    }
}

impl Entity for RackChain {
    type Id = RackChainId;
    fn id(&self) -> RackChainId {
        self.id
    }
}

impl Entity for Lfo {
    type Id = LfoId;
    fn id(&self) -> LfoId {
        self.id
    }
}

impl Entity for Note {
    type Id = NoteId;
    fn id(&self) -> NoteId {
        self.id
    }
}

/// selector が指すものの、いまの位置 (0 始まり)。番号は 1 始まりで読む。ID は、その ID を持つものだけを指す。
fn position_of<T: Entity>(items: &[T], selector: Ref<T::Id>) -> Option<usize> {
    match selector {
        Ref::Position(number) => number.checked_sub(1).filter(|index| *index < items.len()),
        Ref::Id { id } => items.iter().position(|item| item.id() == id),
    }
}

fn lfo_position(own: &Track, track: TrackRef, lfo: LfoRef) -> Result<(usize, &Lfo), CommandError> {
    position_of(&own.lfos, lfo)
        .and_then(|index| Some((index, own.lfos.get(index)?)))
        .ok_or(CommandError::NoSuchLfo { track, lfo })
}

fn note_index(notes: &[Note], note: NoteRef) -> Result<usize, CommandError> {
    position_of(notes, note).ok_or(CommandError::NoSuchNote(note))
}

// ここから下の check_* が値の範囲の唯一の定義。コマンド ([`Project::plan`]) と
// 読み込んだファイルの検査 ([`Project::validate`]) の両方がこれを呼ぶ。

impl Project {
    /// トランスポートの設定を `edit` で書き換える変更。
    fn retransport(&self, edit: impl FnOnce(&mut TransportSettings)) -> Vec<Change> {
        let mut after = self.transport;
        edit(&mut after);
        vec![Change::Transport {
            before: self.transport,
            after,
        }]
    }

    /// 曲の上の位置を、いまの拍子で tick に直す。
    fn beats_of(&self, position: SongPosition) -> Result<Beats, CommandError> {
        position.resolve(self.transport.time_signature)
    }

    /// 2 つの位置を、いまの拍子で拍に直し、範囲として通るかを確かめる。
    fn span(&self, start: SongPosition, end: SongPosition) -> Result<(f64, f64), CommandError> {
        let start = self.beats_of(start)?.to_f64();
        let end = self.beats_of(end)?.to_f64();
        check_span(start, end)?;
        Ok((start, end))
    }
}

/// シーンを置く位置 (1 始まり) が、`last` までか。
fn check_scene_place(position: usize, last: usize) -> Result<(), CommandError> {
    if (1..=last).contains(&position) {
        return Ok(());
    }
    Err(CommandError::NoSuchScenePlace { position, last })
}

pub(crate) fn check_track_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_TRACKS {
        return Err(CommandError::InvalidValue(format!(
            "a project holds at most {MAX_TRACKS} tracks"
        )));
    }
    Ok(())
}

pub(crate) fn check_tempo(bpm: f64) -> Result<(), CommandError> {
    if !bpm.is_finite() || !(MIN_BPM..=MAX_BPM).contains(&bpm) {
        return Err(CommandError::InvalidValue(format!(
            "tempo must be between {MIN_BPM} and {MAX_BPM} BPM"
        )));
    }
    Ok(())
}

pub(crate) fn check_clip_length(beats: f64) -> Result<(), CommandError> {
    if !beats.is_finite() || beats <= 0.0 || beats > MAX_CLIP_BEATS {
        return Err(CommandError::InvalidValue(format!(
            "clip length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
}

pub(crate) fn check_note_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_NOTES_PER_CLIP {
        return Err(CommandError::InvalidValue(format!(
            "a clip holds at most {MAX_NOTES_PER_CLIP} notes"
        )));
    }
    Ok(())
}

/// トラックのクリップのフォローアクションが、どれも範囲の中の値で、同じトラックのクリップだけを名指ししているか。
/// 通らなければ、何番めのスロットの、何がおかしいか。
pub(crate) fn check_follows(track: &Track) -> Result<(), (usize, String)> {
    for (clip, scene) in track.clips.iter().zip(1..) {
        let follow = clip.as_ref().and_then(|clip| clip.launch.follow);
        let Some(follow) = follow else { continue };
        follow.check().map_err(|error| (scene, error.to_string()))?;
        let here = |id| track.clips.iter().flatten().any(|clip| clip.id == id);
        if let Some(target) = follow.targets().find(|target| !here(*target)) {
            return Err((
                scene,
                format!("its follow action starts clip {target}, which is not on this track"),
            ));
        }
    }
    Ok(())
}

fn check_pitch(pitch: u8) -> Result<(), CommandError> {
    if pitch > 127 {
        return Err(CommandError::InvalidValue("pitch must be 0-127".to_owned()));
    }
    Ok(())
}

/// ノートとパッドの強さか。
///
/// # Errors
///
/// 1 から 127 でないとき。
pub fn check_velocity(velocity: u8) -> Result<(), CommandError> {
    if !(1..=127).contains(&velocity) {
        return Err(CommandError::InvalidValue(
            "velocity must be 1-127".to_owned(),
        ));
    }
    Ok(())
}

fn check_start(start: f64, length_beats: f64) -> Result<(), CommandError> {
    if !start.is_finite() || start < 0.0 || start >= length_beats {
        return Err(CommandError::InvalidValue(
            "note start must be inside the clip".to_owned(),
        ));
    }
    Ok(())
}

fn check_length(length: f64) -> Result<(), CommandError> {
    if !length.is_finite() || length <= 0.0 || length > MAX_CLIP_BEATS {
        return Err(CommandError::InvalidValue(format!(
            "note length must be above 0 and at most {MAX_CLIP_BEATS} beats"
        )));
    }
    Ok(())
}

/// トラックのチェーンが、決まり ([`crate::devices`]) どおりか。
pub(crate) fn check_devices(track: &Track) -> Result<(), CommandError> {
    check_chain(track.role.has_instrument(), &track.devices).map_err(|(device, problem)| {
        CommandError::BrokenHistory(format!("device {device}: {problem}"))
    })?;
    check_racks(&track.devices, &track.racks)
        .map_err(|error| CommandError::BrokenHistory(error.to_string()))
}

/// ノート 1 つが、長さ `clip_beats` のクリップに置ける値か。
pub(crate) fn check_note(note: &Note, clip_beats: f64) -> Result<(), CommandError> {
    check_pitch(note.pitch)?;
    check_velocity(note.velocity)?;
    check_start(note.start, clip_beats)?;
    check_length(note.length)
}

/// 曲の長さと `offset` に書かれた拍を、時計の tick に直す。
fn beats_in_the_song(beats: f64) -> Result<Beats, CommandError> {
    Beats::from_f64(beats).map_err(|error| CommandError::InvalidValue(error.to_string()))
}

/// クリップ 1 つ (長さ、ノートの数、ノートの値、音の区間と値) が、コマンドの範囲に収まっているか。
pub(crate) fn check_clip(clip: &Clip) -> Result<(), CommandError> {
    check_clip_length(clip.length_beats)?;
    check_envelopes(LineHome::Clip(()), &clip.envelopes)?;
    match &clip.content {
        ClipContent::Notes(notes) => {
            check_note_count(notes.len())?;
            let mut notes = notes.iter();
            notes.try_for_each(|note| check_note(note, clip.length_beats))
        }
        ClipContent::Audio(audio) => audio.check(),
    }
}

/// デモの ID。シーン、トラック、クリップ、ノートの順に 1 から振る。
fn demo_id<I: Raw>(last: &mut u64) -> I {
    *last += 1;
    I::from_raw(*last)
}

/// デモ用のパターン。トラック名ごとに決め打ち。
fn demo_clip(track: &str, name: &str, last_id: &mut u64) -> Clip {
    let shapes: Vec<(u8, f64, f64)> = match track {
        "Kick" => (0..4).map(|i| (33, f64::from(i), 0.75)).collect(),
        "Bass" => (0..8).map(|i| (41, f64::from(i) * 0.5, 0.4)).collect(),
        "Lead" => [65, 68, 72, 75]
            .iter()
            .cycle()
            .zip(0..16u8)
            .map(|(pitch, i)| (*pitch, f64::from(i) * 0.25, 0.2))
            .collect(),
        "Pad" => [53, 56, 60].iter().map(|p| (*p, 0.0, 4.0)).collect(),
        "Hats" => (0..4).map(|i| (60, f64::from(i) + 0.5, 0.25)).collect(),
        _ => vec![(84, 0.0, 2.0)],
    };
    let mut clip = Clip::empty(demo_id(last_id), name);
    let notes = shapes.into_iter().map(|(pitch, start, length)| Note {
        id: demo_id(last_id),
        pitch,
        start,
        length,
        velocity: 100,
    });
    clip.content = ClipContent::Notes(Arc::new(notes.collect()));
    clip
}
