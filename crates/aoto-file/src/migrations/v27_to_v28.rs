//! 版 27 → 版 28: トラックとマスターが、ラック (`racks`) を持てる。
//!
//! ラックのないチェーンの形は変わらない (項目ごと書かない) ので、書き換えるところはない: 前の版のファイルは、ラックなしで開く。版 27 にない形
//! (`racks` と、その変更) が、いまの状態・Undo・Redo のどこかにあれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 27,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、ラックか、その変更があるか。
fn racked(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.contains_key("racks")
                || fields.get("type").and_then(Value::as_str) == Some("racks")
                || fields.values().any(racked)
        }
        Value::Array(items) => items.iter().any(racked),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if racked(session) {
        return Err(Refusal::Shape(
            "a device chain has a rack, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
