//! 版 45 → 版 46: トラックのストリップに、オフか (`off`) を足す。
//!
//! 版 45 までの aoto に、オフのトラックはない。いまのプロジェクトのトラックも、履歴が持つものも、オンにする。ほかは 1 つも書き換えない。
//!
//! 書き換える前に ([`check`])、版 45 にない形 (`off` と、その変更、その割り当て) があれば断る: 値を上書きして開かない。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 45,
    check: Some(check),
    run: |session| {
        strips(session, &mut |strip| {
            strip.insert("off".to_owned(), json!(false));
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

/// `value` の中に、版 46 で増えたものがあるか。
fn switches_off(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let strip = fields.get("strip").and_then(Value::as_object);
            strip.is_some_and(|strip| strip.contains_key("off"))
                || fields.get("switch").and_then(Value::as_str) == Some("off")
                || fields.get("type").and_then(Value::as_str) == Some("track_off")
                || fields.values().any(switches_off)
        }
        Value::Array(items) => items.iter().any(switches_off),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if switches_off(session) {
        return Err(Refusal::Shape(
            "a track is switched off, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{check, STEP};

    #[test]
    fn every_track_starts_switched_on_also_in_the_history() {
        let track = |off: Option<bool>| {
            let mut strip = json!({"volume_db": 0.0, "muted": true});
            if let Some(off) = off {
                strip["off"] = json!(off);
            }
            json!({"id": 1, "strip": strip})
        };
        let session = |off| {
            json!({
                "project": {"tracks": [track(off)]},
                "history": {"undo": [{"changes": [{"type": "track_removed", "value": track(off)}]}]},
            })
        };
        let mut old = session(None);
        check(&old).expect("an old file");
        (STEP.run)(&mut old);
        assert_eq!(old, session(Some(false)));
        check(&session(Some(false))).expect_err("already has it");
        let change = json!({"history": {"redo": [{"changes": [{"type": "strip_switch", "switch": "off"}]}]}});
        check(&change).expect_err("a change of the new version");
        let mapped =
            json!({"project": {"mappings": [{"target": {"type": "track_off", "track": 1}}]}});
        check(&mapped).expect_err("a target of the new version");
    }
}
