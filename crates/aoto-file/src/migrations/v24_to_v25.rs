//! 版 24 → 版 25: トラックが LFO (`lfos`) を持てる。
//!
//! LFO のないトラックの形は変わらない (項目ごと書かない) ので、書き換えるところはない。版 24 にない形 (`lfos` と、その変更) が
//! あれば断る: 読み飛ばすと、書いた人の聞いた音と違う音になる。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 24,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、版 25 で増えたものがあるか。
fn sways(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.contains_key("lfos")
                || fields.get("type").and_then(Value::as_str) == Some("lfo")
                || fields.values().any(sways)
        }
        Value::Array(items) => items.iter().any(sways),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if sways(session) {
        return Err(Refusal::Shape(
            "a track has an LFO, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
