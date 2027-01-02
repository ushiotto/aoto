//! 版 55 → 版 56: LFO が、ノート 1 つずつの頭から始められる (`start`)。
//!
//! トラックの時計で回る LFO には、項目を書かないので、版 55 のファイルは、そのまま版 56 のファイルでもある。版 55 と書いてあるのに、いまの
//! 状態・Undo・Redo のどこかの LFO に `start` があるファイルは断る: 版 55 の aoto は、それを書けない。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 55,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、`start` の書いてある LFO があるか。ノートや配置の `start` と見分けるために、LFO だけが持つ組 (速さと先) で探す。
fn starts(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let has = |key: &str| fields.contains_key(key);
            (has("start") && has("rate") && has("targets")) || fields.values().any(starts)
        }
        Value::Array(items) => items.iter().any(starts),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if starts(session) {
        return Err(Refusal::Shape(
            "an LFO has the field \"start\", which that version does not have".to_owned(),
        ));
    }
    Ok(())
}
