//! 版 22 → 版 23: トラックのストリップに、入力の音を聞くか (`monitor`) を足す。
//!
//! 版 22 までの aoto は、入力の音をスピーカーに出さない。どのトラックも `off` にする: 古いファイルを開いて、マイクの音が
//! 出ることはない。トラックは、いまのプロジェクトのものも、履歴が持つものも、同じように補う。ほかは 1 つも書き換えない。
//!
//! 書き換える前に ([`check`])、版 22 にない形 (`monitor` と、その変更) があれば断る: 値を上書きして開かない。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 22,
    check: Some(check),
    run: |session| {
        strips(session, &mut |strip| {
            strip.insert("monitor".to_owned(), json!("off"));
        });
    },
};

type Fields = serde_json::Map<String, Value>;

/// `value` の中の、トラックのストリップすべて (いまのもの、履歴が持つもの) に `each` をする。
fn strips(value: &mut Value, each: &mut impl FnMut(&mut Fields)) {
    match value {
        Value::Object(fields) => {
            if let Some(Value::Object(strip)) = fields.get_mut("strip") {
                each(strip);
            }
            fields.values_mut().for_each(|field| strips(field, each));
        }
        Value::Array(items) => items.iter_mut().for_each(|item| strips(item, each)),
        _ => {}
    }
}

/// `value` の中に、版 23 で増えたものがあるか。
fn monitors(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let strip = fields.get("strip").and_then(Value::as_object);
            strip.is_some_and(|strip| strip.contains_key("monitor"))
                || fields.get("type").and_then(Value::as_str) == Some("strip_monitor")
                || fields.values().any(monitors)
        }
        Value::Array(items) => items.iter().any(monitors),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if monitors(session) {
        return Err(Refusal::Shape(
            "a track monitors an input, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{check, STEP};

    #[test]
    fn every_track_starts_without_monitoring_also_in_the_history() {
        let track = |monitor: Option<&str>| {
            let mut strip = json!({"volume_db": 0.0, "armed": true});
            if let Some(monitor) = monitor {
                strip["monitor"] = json!(monitor);
            }
            json!({"id": 1, "strip": strip})
        };
        let session = |monitor| {
            json!({
                "project": {"tracks": [track(monitor)]},
                "history": {"undo": [{"changes": [{"type": "track_removed", "value": track(monitor)}]}]},
            })
        };
        let mut old = session(None);
        check(&old).expect("an old file");
        (STEP.run)(&mut old);
        assert_eq!(old, session(Some("off")));
        check(&session(Some("off"))).expect_err("already has it");
        let change = json!({"history": {"redo": [{"changes": [{"type": "strip_monitor"}]}]}});
        check(&change).expect_err("a change of the new version");
    }
}
