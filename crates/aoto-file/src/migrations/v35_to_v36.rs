//! 版 35 → 版 36: シーンの名前を変える段 (`scene_name`) と、シーンを動かす段 (`scene_moved`) が、履歴に入る。
//!
//! シーンそのものの形は同じなので、書き換えるところはない。版 35 にない形が、Undo か Redo にあれば断る。途中に挿す・消す・複製する段は、
//! 前からある形 (`scene_added`・`scene_removed`・`slot`) で、前の版も読める。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 35,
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
                if let Some(kind @ ("scene_name" | "scene_moved")) = kind {
                    return Err(Refusal::Shape(format!(
                        "/history/{side}/{entry_index}/changes/{index} is a {kind}, which that version cannot do"
                    )));
                }
            }
        }
    }
    Ok(())
}
