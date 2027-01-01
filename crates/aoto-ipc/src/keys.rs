//! キーの割り当て: いまのキーと、替えられなかった理由。
//!
//! ここにあるのは型だけ。決まりとファイルの読み書きは `aoto_file::keys`。

use serde::{Deserialize, Serialize};

/// キーの依頼 (`keys_*`) への答え。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KeyReport {
    /// 割り当てを書くファイル。まだなくてもよい。
    pub path: String,
    /// キーの付けられる操作すべて。画面の一覧と同じ順。
    pub operations: Vec<KeyRow>,
    /// ファイルにあるが、使っていないもの。消さずに残してある。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<KeySkipped>>", optional))]
    pub skipped: Vec<KeySkipped>,
    /// ファイルごと読めないなら、その理由。そのとき、どの操作も既定のキーで、`keys_reset` (すべて) のほかは断る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unreadable: Option<String>,
    /// すべてを既定に戻したときに、読めなかったファイルを残した場所。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub kept: Option<String>,
}

/// 操作 1 つの、いまのキー。書き方は `cmd+shift+s`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KeyRow {
    pub operation: String,
    /// 日本語の呼び名。
    pub label: String,
    /// いまのキー。空なら、キーなし。
    pub keys: Vec<String>,
    /// 既定のキー。
    pub default: Vec<String>,
    /// 効く場所。`global` は、ダイアログのほかのどこでも。
    pub areas: Vec<String>,
    /// 替えられないなら、その理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fixed: Option<KeyFixed>,
    /// 人がほかの操作に付けたので、なくした既定のキー。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<KeyLost>>", optional))]
    pub lost: Vec<KeyLost>,
}

/// なくした既定のキーと、いま持っている操作。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KeyLost {
    pub key: String,
    pub to: String,
}

/// 使っていない割り当て 1 つと、その理由。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KeySkipped {
    pub operation: String,
    pub why: String,
}

/// 操作のキーを替えられない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum KeyFixed {
    /// 押した矢印の向きで、することが変わる。
    Direction,
    /// macOS のメニューに、同じキーがある。
    Menu,
    /// ダイアログか、文字を打つ欄が要る。
    Dialog,
}

/// キーとして使えない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum KeyFault {
    Unknown,
    /// Control は使えない。
    Control,
    /// Option と文字の組は、別の文字になる。
    OptionWithCharacter,
    /// 記号と数字には、`shift` を書かない。
    ShiftWithSign,
}

/// 頼まれたキーを、もう持っている操作。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KeyHolder {
    pub operation: String,
    /// 日本語の呼び名。
    pub label: String,
    /// どちらの操作も効く場所。
    pub area: String,
    /// この操作からは外せないなら、その理由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fixed: Option<KeyFixed>,
}
