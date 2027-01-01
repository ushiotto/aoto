//! キーの割り当て。

use aoto_ipc::{Expected, Request};
use clap::Subcommand;

/// キーの割り当て。別の型なのは、[`super::take::TakeAction`] と同じ理由。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum KeyAction {
    /// 画面のキーを JSON で並べる ("operations" の "operation" が名前、"keys" がいまのキー、"default" が既定、"fixed" があれば替えられない)。
    /// 使っていない割り当ては "skipped"、ファイルごと読めないなら "unreadable"。プロジェクトは読まない
    #[command(name = "keys")]
    Show,
    /// 操作のキーを替える (アプリと CLI で同じ設定。プロジェクトにも Undo にも入らない)。書いたキーが、いまのキーに代わる。
    /// ほかの操作が持っているキーは断り、どの操作のものかを言う。開いているアプリには、`--live` を付けて送ると、すぐ効く
    #[command(name = "keys-set")]
    Set {
        /// 操作 (keys の "operation")
        operation: String,
        /// キー。`cmd+shift+s`、`alt+f2`、`r`、`cmd+?`。cmd・alt・shift と、文字・記号・数字・left・pageup・f1 など。
        /// 記号と数字には shift を書かない (どの記号に要るかは、キーボードで違う)。いくつ書いてもよい
        #[arg(required = true, value_name = "KEY")]
        keys: Vec<String>,
        /// ほかの操作が持っているキーなら、そこから外して、ここに付ける
        #[arg(long)]
        take: bool,
    },
    /// 操作のキーをなくす
    #[command(name = "keys-clear")]
    Clear {
        /// 操作 (keys の "operation")
        operation: String,
    },
    /// 操作のキーを既定に戻す。操作を省くと、すべて。すべて戻すのは、割り当てのファイルが読めなくても通り、そのファイルは別の名前で残す ("kept")
    #[command(name = "keys-reset")]
    Reset {
        /// 操作 (keys の "operation")
        operation: Option<String>,
        /// 既定のキーを、いまはほかの操作が持っているなら、そこから外して戻す
        #[arg(long, requires = "operation")]
        take: bool,
    },
}

impl KeyAction {
    pub(crate) fn request(&self, expected: Expected) -> Request {
        match self {
            Self::Show => Request::Keys,
            Self::Set {
                operation,
                keys,
                take,
            } => Request::KeysSet {
                operation: operation.clone(),
                keys: keys.clone(),
                take: *take,
                expected,
            },
            Self::Clear { operation } => Request::KeysSet {
                operation: operation.clone(),
                keys: Vec::new(),
                take: false,
                expected,
            },
            Self::Reset { operation, take } => Request::KeysReset {
                operation: operation.clone(),
                take: *take,
                expected,
            },
        }
    }
}
