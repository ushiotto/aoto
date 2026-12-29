//! 版 30 → 版 31: 曲の配置を動かす段が、中身を持たない変更 (`song_moved`) になる。
//!
//! 前の版の段 (`song` で、中身ごと外して置く) は、そのまま読めるので、書き換えるところはない。版 30 にない形 (`song_moved`) が、Undo か
//! Redo にあれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 30,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、場所だけの変更があるか。
fn has_moves(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.get("type").and_then(Value::as_str) == Some("song_moved")
                || fields.values().any(has_moves)
        }
        Value::Array(items) => items.iter().any(has_moves),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_moves(session) {
        return Err(Refusal::Shape(
            "a step only moves placements of the song, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
