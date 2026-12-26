//! 版 17 → 版 18: マスターが、デバイスのチェーン (`devices`) を持てるようになった。
//!
//! # 手順
//!
//! 0. 書き換える前に ([`check`]): 版 17 にない形 (マスターの `devices`、マスターを指すデバイスの変更と割り当て) がないことを
//!    確かめる。版 18 の中身に版 17 と書いたファイルを、黙って通さない。
//! 1. マスターに、空のチェーンを書き込む。
//!
//! 空のチェーンは音に触らないので、音は 1 ビットも変わらない。`revision` と `next_id` も変えない。入力だけで結果が決まり、もう一度
//! 通しても変わらない。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 17,
    check: Some(check),
    run: migrate,
};

/// チェーンの持ち主としての、マスターの書き方。
const MASTER: &str = "master";

/// `value` の `pointer` が、マスターを指しているか。
fn is_master(value: &Value, pointer: &str) -> bool {
    value.pointer(pointer).and_then(Value::as_str) == Some(MASTER)
}

fn check(session: &Value) -> Result<(), Refusal> {
    if session.pointer("/project/master/devices").is_some() {
        return Err(Refusal::UnknownField("/project/master/devices".to_owned()));
    }
    let newer = |at: String| {
        Err(Refusal::Shape(format!(
            "{at} is about a device on the master, which that version does not have"
        )))
    };
    let mappings = session.pointer("/project/mappings");
    let mappings = mappings.and_then(Value::as_array).into_iter().flatten();
    for (index, mapping) in mappings.enumerate() {
        if is_master(mapping, "/target/track") {
            return newer(format!("/project/mappings/{index}"));
        }
    }
    // デバイスの変更の持ち主 (位置か ID) と、割り当ての変更の先。
    let places = [
        "/track",
        "/track_id",
        "/value/target/track",
        "/before/target/track",
        "/after/target/track",
    ];
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry_index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                if places.iter().any(|place| is_master(change, place)) {
                    return newer(format!("/history/{side}/{entry_index}/changes/{index}"));
                }
            }
        }
    }
    Ok(())
}

fn migrate(session: &mut Value) {
    let master = session.pointer_mut("/project/master");
    if let Some(master) = master.and_then(Value::as_object_mut) {
        master.entry("devices").or_insert(json!([]));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::{check, migrate};

    fn session() -> Value {
        json!({
            "project": {
                "master": {"volume_db": -3.0},
                "mappings": [{"id": 9, "target": {"type": "device_param", "track": 1, "device": 2}}],
            },
            "history": {
                "undo": [{"position": 1, "changes": [
                    {"type": "device_bypass", "track_id": 1, "device_id": 2},
                    {"type": "track_name", "track": 1, "before": "master", "after": "a"},
                ]}],
                "redo": [{"position": 2, "changes": [{"type": "device_removed", "track": 1}]}],
            },
        })
    }

    #[test]
    fn the_master_gets_an_empty_chain_and_nothing_else_changes() {
        let mut upgraded = session();
        assert_eq!(check(&upgraded), Ok(()));
        migrate(&mut upgraded);
        let mut expected = session();
        expected["project"]["master"]["devices"] = json!([]);
        assert_eq!(upgraded, expected);
        migrate(&mut upgraded);
        assert_eq!(upgraded, expected, "もう一度通しても変わらない");
    }

    #[test]
    fn a_version_17_file_that_already_has_a_device_on_the_master_is_refused() {
        let mut held = session();
        held["project"]["master"]["devices"] = json!([]);
        assert!(check(&held).is_err());
        let target = json!({"target": {"type": "device_param", "track": "master"}});
        for (at, value) in [
            ("/project/mappings/0", target.clone()),
            (
                "/history/undo/0/changes/0",
                json!({"type": "device_bypass", "track_id": "master"}),
            ),
            (
                "/history/redo/0/changes/0",
                json!({"type": "device_added", "track": "master"}),
            ),
            (
                "/history/undo/0/changes/1",
                json!({"type": "mapping_removed", "value": target}),
            ),
            (
                "/history/undo/0/changes/1",
                json!({"type": "mapping_changed", "before": target}),
            ),
            (
                "/history/redo/0/changes/0",
                json!({"type": "mapping_changed", "after": target}),
            ),
        ] {
            let mut newer = session();
            *newer.pointer_mut(at).expect(at) = value;
            assert!(check(&newer).is_err(), "{at}: {newer}");
        }
    }
}
