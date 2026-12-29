//! 版 29 → 版 30: 履歴の段が、マクロの位置だけの書き換え (`macro_value`) を持てる。
//!
//! いまの状態の形も、ほかの段の形も変わらないので、書き換えるところはない。版 29 にない形の段が、Undo か Redo にあれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 29,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    let steps = ["undo", "redo"].into_iter();
    let steps = steps.filter_map(|side| session.get("history")?.get(side)?.as_array());
    let changes = steps
        .flatten()
        .filter_map(|step| step.get("changes")?.as_array());
    let turned = |change: &Value| change.get("type").and_then(Value::as_str) == Some("macro_value");
    if changes.flatten().any(turned) {
        return Err(Refusal::Shape(
            "a step turns a macro, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
