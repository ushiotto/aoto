//! 版 53 → 版 54: MIDI の割り当ての出どころに、CC の別の送り方がある (`cc14`・`cc_twos`・`cc_sign`・`cc_offset`)。
//!
//! いままでの出どころ (`cc`・`note`) の形は変わらないので、書き換えるところはない。版 53 にない送り方が、いまの状態・Undo・Redo のどこかに
//! あれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 53,
    check: Some(check),
    run: |_| {},
};

const WAYS: [&str; 4] = ["cc14", "cc_twos", "cc_sign", "cc_offset"];

/// `value` の中に、新しい送り方の出どころがあるか。
fn has_a_way(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let control = fields.get("control").and_then(Value::as_object);
            control.is_some_and(|control| WAYS.iter().any(|way| control.contains_key(*way)))
                || fields.values().any(has_a_way)
        }
        Value::Array(items) => items.iter().any(has_a_way),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_a_way(session) {
        return Err(Refusal::Shape(
            "a MIDI mapping reads a 14-bit control or a relative encoder, which that version cannot do"
                .to_owned(),
        ));
    }
    Ok(())
}
