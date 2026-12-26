//! 版 15 → 版 16: プロジェクトが、MIDI の割り当ての表 (`mappings`) を持てるようになった。
//!
//! 表が空なら、ファイルには何も書かれない。だから、版 15 の中身は、そのまま版 16 の中身になる (書き換えるものはない)。
//! それでも版を上げるのは、割り当てのあるファイルを、版 15 までの aoto が「知らない項目」ではなく「新しい版」として断れるように。
//!
//! 版 15 にない形 (`mappings`、割り当ての変更) が入っていれば断る: 版 16 の中身に版 15 と書いたファイルを開かない。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 15,
    check: Some(check),
    run: |_| {},
};

/// 版 16 で増えた、履歴の変更の種類。
const NEW_CHANGES: [&str; 3] = ["mapping_added", "mapping_removed", "mapping_changed"];

fn check(session: &Value) -> Result<(), Refusal> {
    if session.pointer("/project/mappings").is_some() {
        return Err(Refusal::UnknownField("/project/mappings".to_owned()));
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
