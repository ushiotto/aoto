//! 版 51 → 版 52: ラックを、まるごとバイパスできる (ラックの `bypassed`)。
//!
//! バイパスしていないラックの形は変わらない (項目ごと書かない) ので、書き換えるところはない。版 51 にない形 (`chains` と並ぶ `bypassed`) が、
//! いまの状態・Undo・Redo のどこかにあれば断る: 読み飛ばすと、切ってあった音が鳴る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 51,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、バイパスの項目を持つラックがあるか。デバイスの `bypassed` は、前からある。
fn has_bypass(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            (fields.contains_key("chains") && fields.contains_key("bypassed"))
                || fields.values().any(has_bypass)
        }
        Value::Array(items) => items.iter().any(has_bypass),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_bypass(session) {
        return Err(Refusal::Shape(
            "a rack can be bypassed, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
