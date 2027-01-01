//! 利用者の音のフォルダ: 見るフォルダの一覧と、索引から見つけた音。
//!
//! ここにあるのは型だけ。フォルダを読むのも、探すのも、`aoto_file::sounds`。

use aoto_core::Bpm;
use serde::{Deserialize, Serialize};

use crate::{DiskRefusal, SoundTempo};

/// 音のフォルダの依頼 (`sound_*`) への答え。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundReport {
    /// 見るフォルダ。足した順。
    pub folders: Vec<SoundFolder>,
    pub index: SoundIndex,
    /// `sound_scan` の答え: 開いてヘッダーを読んだ音の数。前に調べたときと見た目の同じものは、開かない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub opened: Option<u64>,
    /// `sound_search` の答え。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub page: Option<SoundPage>,
    /// `sound_outline` の答え。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub outline: Option<SoundOutline>,
    /// `sound_tempo` の答え。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub tempo: Option<SoundTempo>,
}

/// 見つけた音 1 つの、波形の絵。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundOutline {
    /// 頼まれた音。
    pub path: String,
    pub seen: SoundSeen,
    pub shape: SoundShape,
    /// 長さを等分した区間ごとの `[最小, 最大]`。[`crate::SampleOutline::points`] と同じもの。
    pub points: Vec<[i16; 2]>,
    /// 絵を控えられなかったなら、その理由。次に頼まれたときも、音を終わりまで読む。控えてあれば、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub not_kept: Option<String>,
}

/// 索引を使えるか。`ready` でなければ、どの理由でも `sound_scan` で直る。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SoundIndex {
    /// 使える。`sounds` は、入っている音の数。
    Ready {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        sounds: u64,
    },
    /// まだ調べていない。
    Missing,
    /// 壊れている・読めない。
    Damaged { problem: String },
    /// 別の版の aoto が書いた。
    OtherVersion,
}

/// 見るフォルダ 1 つ。最後に調べたときのことで、いまのディスクは見ていない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundFolder {
    /// `sound_folder_remove` に、そのまま書く場所。
    pub path: String,
    pub state: SoundFolderState,
    /// 調べられなかったなら、その理由。音は、その前に調べたときのものが残る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
    /// OS が断ったなら、その種類。画面は、これで言い分ける。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<DiskRefusal>,
    /// 調べて数えたもの。まだ調べていなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub found: Option<SoundCount>,
}

/// 見るフォルダを、調べてあるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SoundFolderState {
    Unscanned,
    Scanned,
    /// 最後に調べたとき、読めなかった (外したディスクなど)。
    Missing,
}

/// 1 つのフォルダを調べて数えたもの。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundCount {
    /// 索引に入れた音。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub sounds: u64,
    /// そのうち、取り込めないもの ([`SoundEntry::problem`])。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unusable: u64,
    /// そのうち、ヘッダーが長すぎて、調べるのをあきらめたもの。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub gave_up: u64,
    /// 索引に入れなかったもの。なければ、空。
    pub left_out: Vec<SoundLeftOut>,
    /// 読めなかったところの、はじめのいくつか (フォルダからの場所)。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub unreadable: Vec<String>,
}

/// 索引に入れなかったものの、理由と数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundLeftOut {
    pub why: SoundSkip,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: u64,
}

/// 索引に入れなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SoundSkip {
    /// aoto が読めない形式の音 (AIFF・MP3 など)。
    OtherAudio,
    /// シンボリックリンク。
    Link,
    Hidden,
    /// 1 つのファイルに見えるフォルダ (アプリ、ほかの DAW のプロジェクトなど)。
    Package,
    /// iCloud などにあって、この Mac にないもの。
    NotDownloaded,
    /// 中にある、別のボリューム。見るなら、それ自身を足す。
    OtherVolume,
    /// aoto が中身から名前を付けた音 (プロジェクトとライブラリのもの)。
    Own,
    /// 名前を、文字として読めない。
    BadName,
    /// 入れ子が深すぎるフォルダ。
    TooDeep,
    Unreadable,
    /// 索引の上限を超えた。
    OverLimit,
    /// 名前の数の上限に達したので、残りを見ていない (数は、いつも 1)。
    CutShort,
}

/// 並べた音のしるし: どの場所の、どのファイルの、いつの中身か。比べるだけのもの。
///
/// 取り込む依頼 ([`crate::Request::AssetImport`]) に、そのまま添える。アプリは、開いたファイルと比べ、違えば取り込まない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(transparent)]
pub struct SoundSeen(pub String);

/// 続きのページの印。中身は決めていない: 前のページの答えのものを、そのまま送る。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(transparent)]
pub struct SoundCursor(pub String);

macro_rules! text {
    ($name:ident) => {
        impl From<String> for $name {
            fn from(text: String) -> Self {
                Self(text)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

text!(SoundSeen);
text!(SoundCursor);

/// 音の探し方。省いた条件では、絞らない。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default, deny_unknown_fields)]
pub struct SoundQuery {
    /// 空白で分けた言葉。フォルダと名前のどこかに、どれも含むもの。大文字と小文字、文字の合成のしかたは区別しない。
    #[serde(skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub words: String,
    /// 長さ (秒)。端を含む。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub min_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub max_seconds: Option<f64>,
    /// サンプリングレート (Hz)。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub channels: Option<u16>,
}

/// 見つけた音の、1 ページ。名前の順。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundPage {
    pub sounds: Vec<SoundEntry>,
    /// すべてのページを合わせた数。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub matched: u64,
    /// 続きの印。最後のページなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub next: Option<SoundCursor>,
}

/// 見つけた音 1 つ。最後に調べたときのもの。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundEntry {
    /// `asset_import` に、`seen` と一緒に、そのまま書く場所。
    pub path: String,
    /// どの見るフォルダの中か ([`SoundFolder::path`])。
    pub folder: String,
    pub seen: SoundSeen,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// 音の形。取り込めないものには、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub shape: Option<SoundShape>,
    /// 名前に書いてあるテンポ ([`Bpm::in_file_name`])。音は聞いていない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub named_bpm: Option<Bpm>,
    /// 取り込めないなら、その理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<SoundProblem>,
    /// フォルダが、最後に調べたとき読めなかった。偽なら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub missing: bool,
}

/// 音の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundShape {
    pub channels: u16,
    pub sample_rate: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
}

/// 音として取り込めない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SoundProblem {
    /// WAV ではない・途中で切れている。
    Broken,
    /// aoto が読めない符号化。
    Unsupported,
    /// 大きさ・チャンネル数・レート・長さが、aoto の範囲の外。
    OutOfRange,
    Unreadable,
    /// ヘッダーが長すぎて、調べるのをあきらめた。取り込めるかもしれない。
    GaveUp,
}
