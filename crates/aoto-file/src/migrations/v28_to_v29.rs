//! 版 28 → 版 29: ラックが、マクロ (`macros`) を持てる。
//!
//! マクロのないラックの形は変わらない (項目ごと書かない) ので、書き換えるところはない。版 28 にない形 (`macros`) が、いまの状態・Undo・Redo の
//! どこかにあれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 28,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、マクロのあるラックがあるか。名前は値なので、`macros` という名前のトラックには当たらない。
fn has_macros(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.contains_key("macros") || fields.values().any(has_macros),
        Value::Array(items) => items.iter().any(has_macros),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_macros(session) {
        return Err(Refusal::Shape(
            "a rack has macros, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
