//! 音の書き出し ([`crate::Request::Export`]) の、注文と結果。

use std::path::PathBuf;

use aoto_core::{ClipRef, SceneRef, SongPosition, TrackId, TrackRef};
use serde::{Deserialize, Serialize};

use crate::SampleState;

/// 書き出しの注文。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExportOrder {
    /// 書き出す先 (WAV)。あれば置き換える。`stems` なら、新しく作るフォルダ (何かあれば断る)。
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub out: PathBuf,
    pub what: ExportWhat,
    /// 終わりのあとに足すもの。省くと、終わりちょうどで切る。
    #[serde(default, skip_serializing_if = "ExportTail::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<ExportTail>", optional))]
    pub tail: ExportTail,
    /// メトロノームを入れるか。
    #[serde(default)]
    pub click: bool,
    /// フォローアクションの選び方の種。省くと、`playing` ではアプリの種、ほかでは 0。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub seed: Option<u32>,
    pub sample_rate: u32,
    pub format: ExportFormat,
    /// ミックスのほかに、トラック (リターンとグループも) を 1 本ずつのファイルにするか。
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub stems: bool,
    /// ミックスのサンプルのピークを、この大きさ (-60〜0 dBFS) にする。`lufs`・`true_peak` もあれば、どれも超えない、いちばん大きいゲインを
    /// 掛ける。ステムにも、同じゲインを掛ける。どれも省くと、大きさを変えない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub normalize: Option<f64>,
    /// ミックスの聞こえる大きさを、この大きさ (-60〜0 LUFS) にする。測れなければ (短すぎるか無音)、変えない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lufs: Option<f64>,
    /// ミックスの True Peak を、この大きさ (-60〜0 dBTP) にする。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub true_peak: Option<f64>,
    /// `i24`・`i16` への丸めに、ディザー (TPDF) を掛けるか。`f32` では断る。
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub dither: bool,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde の skip_serializing_if が参照を渡す"
)]
const fn is_false(own: &bool) -> bool {
    !*own
}

/// 何を、どれだけ鳴らすか。長さの `bars` は、プロジェクトの拍子の小節。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ExportWhat {
    /// 頼まれたときに、このまま待てば鳴るもの (いま鳴っているものと、待っているもの) を、頭から。
    Playing { bars: f64 },
    /// 何も鳴っていないところから、シーンとクリップを、この順に起動したもの。
    Launched {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        scene: Option<SceneRef>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ExportClip>>", optional))]
        clips: Vec<ExportClip>,
        bars: f64,
    },
    /// 曲の、`from` から `to` の手前まで。省くと、曲の頭から、最後の配置の終わりまで。頭から鳴らして切り出すので、
    /// 全部を書き出して切ったものと同じ音になる。
    Song {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        from: Option<SongPosition>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        to: Option<SongPosition>,
    },
}

impl ExportWhat {
    /// 曲の全部。
    pub const SONG: Self = Self::Song {
        from: None,
        to: None,
    };
}

/// 終わりのあとに足すもの。何か足すなら、終わりですべてのトラックを止める (`track-stop-now` と同じ): そのあとに始まるものは、入らない。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ExportTail {
    /// ちょうどこの長さ (秒)。
    Seconds { seconds: f64 },
    /// 余韻が鳴り終わるまで。鳴りやまなければ、`limit` 秒で切る。
    Silent { limit: f64 },
}

impl ExportTail {
    /// 何も足さない。
    pub const NONE: Self = Self::Seconds { seconds: 0.0 };
    /// 鳴り終わるのを待つ長さの、ふつうの上限 (秒)。トラック 1 つの余韻は、長くても 30 秒あまりで消える。
    pub const LIMIT_SECONDS: f64 = 60.0;

    /// 何も足さないか。
    #[must_use]
    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }
}

impl Default for ExportTail {
    fn default() -> Self {
        Self::NONE
    }
}

/// 起動するクリップ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExportClip {
    pub track: TrackRef,
    pub scene: ClipRef,
}

/// WAV の中の、1 つの値の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ExportFormat {
    /// 32-bit float。0 dB を超える値も、そのまま残る。
    F32,
    I24,
    I16,
}

/// 書き出した結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExportReport {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    pub seconds: f64,
    /// いちばん大きい値 (dBFS)。無音なら null。`rms_db` も。
    pub peak_db: Option<f64>,
    pub rms_db: Option<f64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples_over_0db: u64,
    /// 聞こえる大きさ (ITU-R BS.1770 の LUFS)。ファイルに入れた全部を測る。0.4 秒より短いか、無音に近ければ (-70 LUFS 以下) null。
    pub lufs: Option<f64>,
    /// 大きさの幅 (EBU Tech 3342 の LU)。3 秒より短いか、無音に近ければ null。
    pub loudness_range: Option<f64>,
    /// サンプルのあいだまで見たピーク (dBTP)。`peak_db` より小さくはならない。無音なら null。
    pub true_peak_db: Option<f64>,
    /// 曲か、余韻を付けた書き出しが、音の途中で切れているとき: 終わりのピーク (dBFS)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cut_off_db: Option<f64>,
    /// サンプラーとオーディオクリップが使っている音の状態。`ready` でも `streamed` でもない音は、無音で書き出してある。
    /// `streamed` は、画面では「上限を超えた」と言って鳴らないのに、書き出しには入っている音 (#143 の途中)。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleState>>", optional))]
    pub samples: Vec<SampleState>,
    /// 大きさをそろえるために掛けたゲイン (dB)。頼んだとき ([`ExportOrder::normalize`] など) だけ。大きさの値は、どれも、これを掛けたあとのもの。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub gain_db: Option<f64>,
    /// 頼まれた LUFS ([`ExportOrder::lufs`]) に、ピークのほうが先に届いたので、何 LU 足りないか。届いていれば省く。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub short_lu: Option<f64>,
    /// トラックごとのファイル。頼んだとき ([`ExportOrder::stems`]) だけ。上の値は、ミックスのもの。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stems: Option<StemsReport>,
}

/// 書き出したステム。どれも、ミックスと同じ長さで、曲の同じところから始まる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StemsReport {
    /// フォルダの中の、ミックスのファイル。
    pub mix: String,
    /// プロジェクトのトラックの並び順。
    pub files: Vec<StemReport>,
    /// マスターの音量かデバイスか、曲の時間の線か、LFO が音を変えるので、ステムを足しても、ミックスとは同じにならない。
    pub mastered: bool,
}

/// ステム 1 つ。音量は、量子化する前のもの。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StemReport {
    /// フォルダの中の名前。
    pub file: String,
    pub track: TrackId,
    /// 出力の先のグループ。その音は、グループのステムにも入っている。省けば、マスター: 足すとマスターに入る音になる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group: Option<TrackId>,
    /// 聞こえるとおりに書き出したので、無音なわけ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub silenced: Option<StemSilence>,
    pub peak_db: Option<f64>,
    pub rms_db: Option<f64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples_over_0db: u64,
    /// ミックスのもの ([`ExportReport::lufs`] など) と同じ測り方。
    pub lufs: Option<f64>,
    pub loudness_range: Option<f64>,
    pub true_peak_db: Option<f64>,
    /// [`ExportReport::cut_off_db`] と同じ。`silent` の余韻はミックスで終わりを決めるので、ミックスで打ち消し合う音は、ここだけに残りうる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cut_off_db: Option<f64>,
}

/// トラックの出力が閉じているわけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StemSilence {
    /// ミュートしてある。
    Muted,
    /// トラックか、入っているグループがオフ。
    Off,
    /// ほかのトラックがソロ。
    Solo,
}
