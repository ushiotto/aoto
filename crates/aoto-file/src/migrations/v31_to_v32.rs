//! 版 31 → 版 32: MIDI の割り当てが、ラックのマクロを指せる (`macro`)。
//!
//! いまの状態の形も、ほかの割り当ての形も変わらないので、書き換えるところはない。版 31 にない先が、いまの状態・Undo・Redo のどこかにあれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 31,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、マクロを指す割り当てがあるか。種類は `type` に書いてあるので、`macro` という名前のトラックには当たらない。
fn turns_a_macro(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.get("type").and_then(Value::as_str) == Some("macro")
                || fields.values().any(turns_a_macro)
        }
        Value::Array(items) => items.iter().any(turns_a_macro),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if turns_a_macro(session) {
        return Err(Refusal::Shape(
            "a MIDI mapping turns a macro, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
