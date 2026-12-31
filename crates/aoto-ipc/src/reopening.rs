//! 前回のプロジェクトを、起動のときに開き直せなかったこと。

use serde::{Deserialize, Serialize};

/// 起動のときに開き直せなかった、前回のプロジェクト。いまの文書が別のものに替わる (新規・開く・取り戻す) か、保存されるまで出る。
/// ファイルには触っていない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NotReopened {
    /// そのファイル。
    pub path: String,
    pub why: WhyNotReopened,
}

/// 開き直せなかった理由。読む側は、種類で言い方を選ぶ。`detail` は、下の層の言ったこと (英語)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WhyNotReopened {
    /// ファイルがない (外したディスクの上のものも)。
    Missing,
    /// 読めないか、開けるプロジェクトではない。
    Unreadable { detail: String },
    /// 前の起動が、このファイルを開いている途中で終わった。また落ちるといけないので、開いてみていない。
    Interrupted,
    /// 開くより先に、だれかが編集していた。その編集を残した。
    Edited,
    /// 「開いている途中」と書き留められなかった。落ちても次の起動で分からないので、開いてみていない。
    Unmarked { detail: String },
}
