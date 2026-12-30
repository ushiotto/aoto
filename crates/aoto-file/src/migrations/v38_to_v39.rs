//! 版 38 → 版 39: 音源に FM (`fm`) と、その設定 (`fm_*`) が増えた。
//!
//! 音源のデバイスは、どの種類を選んでいても、FM の設定を持つ (選び直しても、値が残るように)。版 38 までのファイルには
//! ないので、いまのチェーンと履歴のすべての音源に、既定の設定を書き込む。版 38 にないものが先にあれば断る。
//!
//! 音は変わらない。`revision` と `next_id` も変えない。

use serde_json::{json, Value};

use super::v12_to_v13::{each_change, each_source};
use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 38,
    check: Some(check),
    run: migrate,
};

/// 版 39 で増えた項目と、書き込む値。
fn added() -> [(&'static str, Value); 7] {
    [
        ("fm_ratio", json!(1.0)),
        ("fm_fine", json!(0.0)),
        ("fm_index", json!(2.0)),
        ("fm_shape", json!("smooth")),
        ("fm_attack_ms", json!(0.0)),
        ("fm_decay_ms", json!(500.0)),
        ("fm_sustain", json!(1.0)),
    ]
}

fn check(session: &Value) -> Result<(), Refusal> {
    let mut found = None;
    let mut session = session.clone();
    let absent = |at: &str| {
        Refusal::Shape(format!(
            "{at} has the FM synth, which that version does not have"
        ))
    };
    each_source(&mut session, &mut |at, device| {
        for (name, _) in added() {
            if device.get(name).is_some() {
                found.get_or_insert(Refusal::UnknownField(format!("{at}/{name}")));
            }
        }
        if device.get("instrument").is_some_and(|own| own == "fm") {
            found.get_or_insert(absent(&at));
        }
    });
    each_change(&mut session, &mut |at, change| {
        let is = |key: &str, name: &str| change.get(key).is_some_and(|own| own == name);
        let param = change.get("param").and_then(Value::as_str);
        // `before` と `after` は、名前の書き換えにもある。名前は、何と付けてあってもよい。
        let chosen = param == Some("instrument") && (is("before", "fm") || is("after", "fm"));
        if chosen || param.is_some_and(|param| param.starts_with("fm_")) {
            found.get_or_insert(absent(&at));
        }
    });
    found.map_or(Ok(()), Err)
}

fn migrate(session: &mut Value) {
    each_source(session, &mut |_, device| {
        if let Some(device) = device.as_object_mut() {
            for (name, value) in added() {
                device.entry(name).or_insert(value);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings};
    use serde_json::{json, Value};

    use super::{added, check, migrate, Refusal};

    fn session() -> Value {
        let source = || json!({"id": 2, "kind": "instrument", "instrument": "saw"});
        let gain = || json!({"id": 3, "kind": "gain", "gain_db": 0.0});
        let track = || json!({"id": 1, "devices": [gain(), source()]});
        let param =
            json!({"type": "param", "param": "instrument", "before": "saw", "after": "kick"});
        json!({
            "project": {"tracks": [track()]},
            "history": {
                "undo": [{"position": 1, "changes": [{"type": "track_added", "value": track()}, param]}],
                "redo": [{"position": 2, "changes": [{"type": "device_removed", "value": source()}]}],
            },
        })
    }

    const SOURCES: [&str; 3] = [
        "/project/tracks/0/devices/1",
        "/history/undo/0/changes/0/value/devices/1",
        "/history/redo/0/changes/0/value",
    ];
    const PARAM: &str = "/history/undo/0/changes/1";

    /// 書き込む値は、コアの既定の設定そのもの (片方だけを変えると、ここで落ちる)。ほかのところは何も変わらない。
    #[test]
    fn the_defaults_of_the_core_are_written_into_every_source_and_nowhere_else() {
        let fresh = serde_json::to_value(DeviceSettings::default_of(DeviceKind::Instrument));
        let fresh = fresh.expect("json");
        let names: Vec<&str> = added().iter().map(|(name, _)| *name).collect();
        let own = fresh.as_object().expect("object").keys();
        let own: Vec<&String> = own.filter(|name| name.starts_with("fm_")).collect();
        assert_eq!(own.len(), names.len(), "{own:?}");
        let mut migrated = session();
        migrate(&mut migrated);
        for at in SOURCES {
            let device = migrated.pointer_mut(at).expect(at);
            for name in &names {
                assert_eq!(device[*name], fresh[*name], "{at} {name}");
                device.as_object_mut().expect("object").remove(*name);
            }
        }
        assert_eq!(migrated, session());
    }

    #[test]
    fn a_version_38_file_with_anything_of_the_fm_synth_is_refused_wherever_it_is() {
        assert_eq!(check(&session()), Ok(()));
        for at in SOURCES {
            for (name, value) in added() {
                let mut file = session();
                file.pointer_mut(at).expect(at)[name] = value;
                let refused = Err(Refusal::UnknownField(format!("{at}/{name}")));
                assert_eq!(check(&file), refused);
            }
            let mut file = session();
            file.pointer_mut(at).expect(at)["instrument"] = json!("fm");
            assert!(matches!(check(&file), Err(Refusal::Shape(why)) if why.contains(at)));
        }
        for (key, value) in [("param", "fm_index"), ("before", "fm"), ("after", "fm")] {
            let mut file = session();
            file.pointer_mut(PARAM).expect(PARAM)[key] = json!(value);
            assert!(matches!(check(&file), Err(Refusal::Shape(why)) if why.contains(PARAM)));
        }
        let mut named = session();
        named["history"]["undo"][0]["changes"][1] =
            json!({"type": "track_name", "before": "fm", "after": "saw"});
        assert_eq!(check(&named), Ok(()));
    }
}
