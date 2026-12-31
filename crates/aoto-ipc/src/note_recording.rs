//! 手で弾いた音をノートに録っていることと、その結果。

use aoto_core::{ClipId, CommandError, NewNote, Revision, SceneId, TakeEnd, TrackId};
use serde::{Deserialize, Serialize};

use crate::DocumentId;

/// 弾いた音をノートに録っている。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NoteRecording {
    /// どの録音か。アプリが起きてからの番号つきの名前 (`notes-1`)。
    pub take: String,
    pub document: DocumentId,
    pub track: TrackId,
    pub scene: SceneId,
    /// もうあるクリップに重ねているか。
    pub over: bool,
    /// もう始まっているか。まだなら、曲が動き出すか、境界か、重ねるクリップが鳴り始めるのを待っている。
    pub begun: bool,
    /// 弾いた音の数。
    pub notes: usize,
    /// 終えるよう頼まれて、終わる境界を待っている。
    pub stopping: bool,
}

/// 弾いた音をノートに録った結果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NoteRecorded {
    /// どの録音か ([`NoteRecording::take`])。
    pub take: String,
    pub document: DocumentId,
    pub track: TrackId,
    /// 終わった理由。
    pub end: TakeEnd,
    /// クリップのある行 (1 始まり)。何も置かなかったら null: 何も弾かなかったか、置けなかった (`problem`)。
    pub scene: Option<usize>,
    /// クリップに入ったノートの数。ループの継ぎ目を越えて押さえた鍵は、2 つになる。
    pub notes: usize,
    /// 頼まれたスロット (か、重ねていたクリップ) に入ったか。偽なら、録っているあいだに埋まったか消えたので、`scene` の行に置いた。
    pub as_asked: bool,
    /// 置くために、シーンを足したか。
    pub new_scene: bool,
    /// 弾いたのに入れなかった数: ループの範囲より前か、縮めたクリップの終わりより後ろ、文書の上限。
    pub left_out: usize,
    /// 録っているあいだに、多すぎて音にならなかった鍵の動きの数。
    pub lost: u32,
    /// ベンドを使ったか。ノートには入らない。
    pub bent: bool,
    /// 終わったときの revision。[`View::revision`](crate::View::revision) がこれより進んでいたら、いま Undo で戻るのは、別の編集。
    pub revision: Revision,
    /// 置けなかった理由。何も変わっていない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
    /// 置けなかった理由の、データ。`problem` は、これを英語にしたもの。コマンドの断りでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<Box<CommandError>>,
}

/// 重ねて録っているクリップに、弾き終えたノート (文書には、まだない)。いま終えたら置くところにある。画面だけが受け取る。鍵を離したときにだけ届く。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OverdubChange {
    pub document: DocumentId,
    /// どの録音か ([`NoteRecording::take`])。
    pub take: String,
    pub clip: ClipId,
    /// この録音の、何番めの知らせか (1 始まり)。飛んでいたら、画面は全体を頼み直す。
    pub number: u32,
    /// 全体か。違えば、`notes` は前の知らせから離した鍵のものだけ。
    pub whole: bool,
    pub notes: Vec<NewNote>,
}
