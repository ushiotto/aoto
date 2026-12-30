use crate::assets::Asset;
use crate::audio_clip::AudioClip;
use crate::command::CommandError;
use crate::devices::{ChainPart, Device, DeviceSettings, LEGACY_CHAIN};
use crate::envelope::Envelope;
use crate::ids::{AssetId, ClipId, DeviceId, Host, IdAllocator, NoteId, Raw, SceneId, TrackId};
use crate::launch::{ClipLaunchSettings, LaunchSettings};
use crate::lfo::Lfo;
use crate::mapping::Mapping;
use crate::mixer::{Master, Strip};
use crate::pads::Pad;
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::racks::Rack;
use crate::routing::{TrackRole, TrackSend};
use crate::scene_follow::SceneFollow;
use crate::song::Placement;
use crate::transport::TransportSettings;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod checks;
mod demo;
mod find;
mod plan;
mod validate;

pub use checks::check_velocity;
pub(crate) use checks::{
    check_clip, check_clip_length, check_devices, check_follows, check_note, check_note_count,
    check_tempo, check_track_count,
};
pub(crate) use find::Chain;
pub(crate) use validate::Spot;
pub use validate::{InvalidProject, Location};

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
}
