//! 版 36 → 版 37: トラックを動かす段 (`track_moved`) が、履歴に入る。
//!
//! トラックそのものの形は同じなので、書き換えるところはない。版 36 にない形が、Undo か Redo にあれば断る。複製する段は、前からある形
//! (`track_added`) で、前の版も読める: 途中に入るトラックも、消したものの Undo で前からあった。
//!
//! 並びが ID の順でなくなるのは、この版から。エンジンは ID の順に足し合わせるので、前の版の aoto で開いたら、音の最後のビットが違いうる。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 36,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    for side in ["undo", "redo"] {
        let entries = session
            .pointer(&format!("/history/{side}"))
            .and_then(Value::as_array);
        for (entry_index, entry) in entries.into_iter().flatten().enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let kind = change.get("type").and_then(Value::as_str);
                if kind == Some("track_moved") {
                    return Err(Refusal::Shape(format!(
                        "/history/{side}/{entry_index}/changes/{index} is a track_moved, which that version cannot do"
                    )));
                }
            }
        }
    }
    Ok(())
}
