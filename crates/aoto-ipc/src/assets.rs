//! 音声ファイル (アセット) の状態と、それを調べる・取り込む依頼の結果。

use aoto_core::{AssetId, PadId, SceneId, TrackId};
use serde::{Deserialize, Serialize};

use crate::DocumentId;

#[cfg(doc)]
use crate::ImportTarget;

/// アセット 1 つの、ディスクでの状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AssetState {
    pub asset: AssetId,
    /// アセットのフォルダ (`<プロジェクトのファイル名>.assets`) の中での名前。
    pub file: String,
    pub state: AssetStatus,
    /// `state` を、どこまで見て言っているか。
    pub checked: AssetDepth,
}

/// 画面に渡す、使っている音声ファイルのディスクでの状態。
///
/// 答えないドライブでは、見終わるのを待たずに答える。そのときは「まだ見ていない」で、「1 つもない」とは違う:
/// 見えたものは、あとから [`SoundsSeen`] で届く。CLI への答えは、いつも見終えてから返すので、ここを通らない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum OnDisk {
    /// まだ見ている途中。
    Looking {
        /// この答えを作るまでに、何回見はじめていたか。[`FilesSeen::look`] がこれより大きいものは、この答えより新しい。
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        after: u64,
    },
    Seen(FilesSeen),
}

/// 1 度に見た、使っている音声ファイルのすべて。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FilesSeen {
    /// アプリが始まってから、何回めに見はじめたものか。大きいほうが新しい: 届いた順は、見た順とは限らない。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub look: u64,
    /// `project.assets` と同じ順。
    pub files: Vec<AssetState>,
    /// 見たフォルダ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub folder: Option<String>,
    /// 足りないファイルがあるとき: 探したフォルダと、戻し方。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub help: Option<String>,
}

/// 「まだ見ている途中」と答えたあとで、見終えたことを画面に知らせるイベント。プロジェクトは運ばない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SoundsSeen {
    pub document: DocumentId,
    pub seen: FilesSeen,
}

/// 音声ファイルを、どこまで確かめたか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AssetDepth {
    /// あるかと、長さだけ。長さを変えずに書き換えられたことは分からない。
    Length,
    /// 中身をすべて読んだ。
    Content,
}

/// アセットのファイルが、使える状態か。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AssetStatus {
    Ok,
    /// ない。`asset_locate` で戻せる。
    Missing,
    /// その名前に、違うものがある。`asset_locate` で戻せる (あるものは、消さずによける)。
    Changed,
    /// 読めない (権限がない、フォルダがリンクになっている、など)。
    Unreadable,
}

/// 音声ファイル 1 つの、名前と長さ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AssetFile {
    pub file: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
}

/// 触らずに残したファイルと、その理由。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LeftAsset {
    pub file: String,
    pub reason: String,
}

/// 行き先に写せなかった音声ファイル。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LeftBehind {
    /// もとのフォルダ。
    pub from: String,
    pub files: Vec<LeftAsset>,
}

/// `asset_import` で取り込んだものと、入れたところ。入れたあとに見つけ直すのではなく、入れたときに決まったもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Imported {
    pub asset: AssetId,
    /// クリップか、サンプラーの音を入れたトラック (足したものも)。取り込んだだけなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub track: Option<TrackId>,
    /// クリップを置いたシーン。クリップでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub scene: Option<SceneId>,
    /// 音を入れたドラムのパッド (足したものも)。パッドでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pad: Option<PadId>,
    /// 切り分けたスライスの数 ([`ImportTarget::Sliced`])。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub slices: Option<usize>,
}

/// 音声ファイルについて、分かったことと、したこと。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AssetReport {
    /// どこからも使われていないファイル (中身まで読んで、名前と合うもの)。`asset_purge` なら、隔離に移したもの。
    pub unused: Vec<AssetFile>,
    /// `asset_purge` が移した先の、隔離のフォルダの名前 (`asset_restore` に渡せる)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub moved_to: Option<String>,
    /// `asset_restore` が、もとの場所に戻したもの。
    pub restored: Vec<AssetFile>,
    /// 隔離の期限 (30 日) が来ていたので、`asset_purge` が消したもの。これだけは、戻せない。
    pub removed: Vec<AssetFile>,
    /// `asset_verify` が、中身まで読んで確かめた結果 (そのときの `project.assets` の順)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub verified: Option<Vec<AssetState>>,
    /// aoto のアセットだと確かめられないので、触らなかったもの。
    pub left: Vec<LeftAsset>,
    /// いま隔離にあるもの。
    pub quarantine: Vec<QuarantinedAssets>,
}

/// 隔離のフォルダ 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct QuarantinedAssets {
    /// アセットのフォルダの中での名前。
    pub folder: String,
    /// 隔離した時刻 (UTC) と、理由。
    pub at: String,
    pub why: String,
    pub files: Vec<AssetFile>,
    /// 書き付けを読めない理由。読めないものは、期限が来ても消さない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}
