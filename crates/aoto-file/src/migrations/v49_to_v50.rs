//! 版 49 → 版 50: 点から次の点までの線が、曲がれる (`"shape": {"curve": 0.5}`)。
//!
//! 版 49 までの形は `"hold"` と `"linear"` だけで、そのまま版 50 の形でもある: 1 つも書き換えない。
//!
//! 上げる前に ([`check`])、曲がった線があれば断る: その版の aoto は書けなかったもので、版の番号が違っている。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 49,
    check: Some(check),
    run: |_| {},
};

fn has_curves(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let shape = fields.get("shape").and_then(Value::as_object);
            shape.is_some_and(|own| own.contains_key("curve")) || fields.values().any(has_curves)
        }
        Value::Array(items) => items.iter().any(has_curves),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_curves(session) {
        return Err(Refusal::Shape(
            "a curve between two points, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
