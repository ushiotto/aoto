//! 保存していない編集の守りと、前の起動が残した作業。

use aoto_core::CommandError;
use serde::{Deserialize, Serialize};

use crate::decimal;
use crate::DocumentId;

#[cfg(doc)]
use crate::{Request, View};

/// 保存していない編集が、アプリが落ちても取り戻せるように書き留められているか。
///
/// `Protected` 以外は、**いま落ちると、保存していない編集を失いうる**。1 度そうなったら、記録が働いていると確かめ直せるまで
/// (いまの状態を、記録として新しく書き、ディスクに届かせるまで) 戻らない: 次の何かがたまたま通っただけでは、戻さない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Protection {
    /// 通った編集は、どれも記録に書き留めてある。
    Protected,
    /// 記録のフォルダはあるが、書き留められていない編集がある (書けなかった: 空きがない、など。
    /// 前の起動の記録が上限を超えていて、新しく書き始められない)。`reason` は、その理由。
    Degraded { reason: String },
    /// このアプリは、書き留めていない (記録のフォルダを決められない・使えない、ほかのアプリが使っている)。
    Off { reason: String },
}

/// 取り戻した作業 ([`Request::Recover`]) が、どの記録の、どこまでか。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecoveredWork {
    /// 取り戻した記録の名前。
    pub journal: DocumentId,
    /// 記録から当て直した編集の数。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub entries: u64,
    /// 記録の最後の行が欠けていたので、落としたか (書いている途中で落ちた、答える前の編集 1 つぶん)。
    /// 真なら、落ちる直前の編集 1 つは、取り戻せていないかもしれない。
    pub dropped_last_entry: bool,
    /// 演奏を曲に録っている途中で落ちていたら、その演奏。編集を当て直したあとの曲に、Undo の 1 段として並べてある。
    /// 落ちる直前の部分は、入っていない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub performance: Option<RecoveredPerformance>,
    /// 弾いた音をノートに録っている途中で落ちていたら、そのノート。Undo の 1 段として置いてある。落ちる直前の部分は、入っていない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub notes: Option<RecoveredNotes>,
}

/// 取り戻した、録っている途中のノート。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecoveredNotes {
    /// クリップに入れたノートの数。
    pub notes: usize,
    /// クリップのある行 (1 始まり)。置けなければ null。
    pub scene: Option<usize>,
    /// 置けなかった理由。編集は、すべて取り戻してある。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
    /// 置けなかった理由の、データ。`problem` は、これを英語にしたもの。コマンドの断りでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<Box<CommandError>>,
}

/// 取り戻した、録っている途中の演奏。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecoveredPerformance {
    /// 曲に置いた配置の数。
    pub placed: usize,
    /// 曲の線にした、つまみの数。
    pub knobs: usize,
    /// 先がもうないか、曲に入らないので、書かなかったつまみの数。
    pub knobs_left_out: usize,
    /// 並べられなかった理由。編集は、すべて取り戻してある。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
    /// 並べられなかった理由の、データ。`problem` は、これを英語にしたもの。コマンドの断りでなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<Box<CommandError>>,
}

/// 前の起動が残した、保存していない作業 1 つ (復旧用の記録 1 つ)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Recoverable {
    /// 記録の名前。取り戻す・捨てる依頼に書く。
    pub journal: DocumentId,
    /// その作業をしていた文書のファイル。まだどこにも保存していなかった文書なら null。
    pub path: Option<String>,
    /// いま開いている文書の作業か (同じファイル。どちらもまだ保存していない文書なら、それも真)。
    pub current: bool,
    /// 記録のファイルの大きさ (バイト)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// 記録に最後に書いた時刻 (1970-01-01 UTC からのミリ秒)。分からなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub modified_ms: Option<u64>,
    /// この作業に入っている編集の依頼の数。記録が読めなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub edits: Option<EditCount>,
    /// 記録が読めないときの理由。読めない記録は取り戻せないが、捨てられる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

/// 前の起動が残した作業に入っている、編集の依頼の数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditCount {
    /// 少なくともこの数: 長い作業では、記録をいまの状態から始め直すことがあり、その前の編集は (中身は入っているが) 数えられない。
    AtLeast {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        count: u64,
    },
    /// 数えていない: 記録が大きいか、残っている記録が多く、起動のときに読む量の上限を超えた。取り戻すことも、捨てることもできる。
    Unknown,
}

/// 依頼なしで守りの状態が変わったことを、画面に知らせるイベント (書き留めた編集の書き出しだけが失敗した、など)。
/// 変わったときに 1 度だけ届く。
///
/// `document` と `sequence` は、変わったのを見たときの [`View`] のもの。画面は、これより新しい表示が出ていれば使わない
/// (その表示が、あとの状態を運んできている)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProtectionChange {
    pub document: DocumentId,
    #[serde(with = "decimal")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub sequence: u64,
    pub protection: Protection,
}
