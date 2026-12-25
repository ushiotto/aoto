//! 版 9 → 版 10: プロジェクトが、使う音声ファイルの表 (`assets`) を持てるようになった。
//!
//! 表が空なら、ファイルには何も書かれない。だから、版 9 の中身は、そのまま版 10 の中身になる (書き換えるものはない)。
//! それでも版を上げるのは、アセットのあるファイルを、版 9 までの aoto が「知らない項目」ではなく「新しい版」として断れるように。
//!
//! 版 9 にない形 (`assets`、アセットの変更) が入っていれば断る: 版 10 の中身に版 9 と書いたファイルを開かない。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 9,
    check: Some(check),
    run: |_| {},
};

/// 版 10 で増えた、履歴の変更の種類。
const NEW_CHANGES: [&str; 3] = ["asset_added", "asset_removed", "asset_replaced"];

fn check(session: &Value) -> Result<(), Refusal> {
    if session.pointer("/project/assets").is_some() {
        return Err(Refusal::UnknownField("/project/assets".to_owned()));
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry_index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let kind = change.get("type").and_then(Value::as_str);
                if let Some(kind) = kind.filter(|kind| NEW_CHANGES.contains(kind)) {
                    return Err(Refusal::Shape(format!(
                        "/history/{side}/{entry_index}/changes/{index} is a {kind} change, \
                         which that version does not have"
                    )));
                }
            }
        }
    }
    Ok(())
}
