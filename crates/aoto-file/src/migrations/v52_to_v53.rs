//! 版 52 → 版 53: 線が、ラックのマクロを動かせる (`"target": {"type": "macro", "macro": 12}`)。
//!
//! ほかの先の形は変わらないので、書き換えるところはない。マクロの線が、いまの状態・Undo・Redo のどこかにあれば断る:
//! その版の aoto は書けなかったもので、版の番号が違っている。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 52,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、マクロを動かす線があるか。コントローラーの割り当ての先のマクロは、前からある (`track` と並ぶ)。
fn has_macro_line(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let target = fields.get("target").and_then(Value::as_object);
            target.is_some_and(|own| {
                own.get("type").and_then(Value::as_str) == Some("macro")
                    && !own.contains_key("track")
            }) || fields.values().any(has_macro_line)
        }
        Value::Array(items) => items.iter().any(has_macro_line),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_macro_line(session) {
        return Err(Refusal::Shape(
            "a line that moves a macro, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
