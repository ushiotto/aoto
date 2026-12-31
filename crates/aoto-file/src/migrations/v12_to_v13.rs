//! 版 12 → 版 13: 音源のデバイスに、サンプラーの設定 (`sample` と `smp_*`) が増えた。
//!
//! 音源の種類 (`instrument`) に `sampler` が、履歴の変更にサンプルの書き換え (`sample`) が増えた。音源のデバイスは、
//! どの種類を選んでいても、サンプラーの設定を持つ (選び直しても、値が残るように)。版 12 までのファイルには、ない。
//!
//! # 手順
//!
//! 0. 書き換える前に ([`check`]): 版 12 にない項目・音源・変更が、いまのチェーンにも履歴にもないことを確かめる。
//! 1. すべての音源のデバイスに、サンプルなしと既定の設定を書き込む。音源のデバイスがあるのは、いまのトラック、履歴の
//!    足した・消したトラックとデバイス。
//!
//! 音は変わらない。`revision` と `next_id` も変えない。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 12,
    check: Some(check),
    run: migrate,
};

/// 版 13 で増えた項目と、書き込む値。
fn added() -> [(&'static str, Value); 16] {
    [
        ("sample", Value::Null),
        ("smp_start", json!(0.0)),
        ("smp_end", json!(1.0)),
        ("smp_root", json!(60.0)),
        ("smp_fine", json!(0.0)),
        ("smp_mode", json!("gated")),
        ("smp_reverse", json!("disabled")),
        ("smp_loop", json!("disabled")),
        ("smp_loop_start", json!(0.0)),
        ("smp_loop_end", json!(1.0)),
        ("smp_loop_fade_ms", json!(10.0)),
        ("smp_attack_ms", json!(0.0)),
        ("smp_decay_ms", json!(500.0)),
        ("smp_sustain", json!(1.0)),
        ("smp_release_ms", json!(10.0)),
        ("smp_gain_db", json!(0.0)),
    ]
}

/// 履歴のすべての変更に、場所と一緒に `visit` を呼ぶ。
pub(super) fn each_change(session: &mut Value, visit: &mut dyn FnMut(String, &mut Value)) {
    for side in ["undo", "redo"] {
        let entries = session.pointer_mut(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array_mut).into_iter().flatten();
        for (index, entry) in entries.enumerate() {
            let changes = entry.get_mut("changes").and_then(Value::as_array_mut);
            for (change, value) in changes.into_iter().flatten().enumerate() {
                visit(format!("/history/{side}/{index}/changes/{change}"), value);
            }
        }
    }
}

/// `holder` (トラック) のデバイスか、`holder` そのもの (デバイス) のうち、音源のものに `visit` を呼ぶ。
fn each_source_of(holder: &mut Value, at: &str, visit: &mut dyn FnMut(String, &mut Value)) {
    let is_source = |device: &Value| device.get("kind").is_some_and(|kind| kind == "instrument");
    if is_source(holder) {
        visit(at.to_owned(), holder);
        return;
    }
    let devices = holder.get_mut("devices").and_then(Value::as_array_mut);
    for (index, device) in devices.into_iter().flatten().enumerate() {
        if is_source(device) {
            visit(format!("{at}/devices/{index}"), device);
        }
    }
}

/// すべての音源のデバイスに、場所と一緒に `visit` を呼ぶ。
pub(super) fn each_source(session: &mut Value, visit: &mut dyn FnMut(String, &mut Value)) {
    let tracks = session.pointer_mut("/project/tracks");
    let tracks = tracks.and_then(Value::as_array_mut).into_iter().flatten();
    for (index, track) in tracks.enumerate() {
        each_source_of(track, &format!("/project/tracks/{index}"), visit);
    }
    each_change(session, &mut |at, change| {
        if let Some(value) = change.get_mut("value") {
            each_source_of(value, &format!("{at}/value"), visit);
        }
    });
}

/// 版 12 のファイルに、版 13 のものが紛れ込んでいないか。
fn check(session: &Value) -> Result<(), Refusal> {
    let mut found = None;
    let mut session = session.clone();
    let absent = |at: &str, what: &str| {
        Refusal::Shape(format!("{at} has {what}, which that version does not have"))
    };
    each_source(&mut session, &mut |at, device| {
        for (name, _) in added() {
            if device.get(name).is_some() {
                found.get_or_insert(Refusal::UnknownField(format!("{at}/{name}")));
            }
        }
        if device.get("instrument").is_some_and(|x| x == "sampler") {
            found.get_or_insert(absent(&at, "the sampler"));
        }
    });
    each_change(&mut session, &mut |at, change| {
        let is = |key: &str, name: &str| change.get(key).is_some_and(|found| found == name);
        // `before` と `after` は、名前の書き換えにもある。名前は、何と付けてあってもよい。
        let instrument = is("param", "instrument");
        let param = change.get("param").and_then(Value::as_str);
        if is("type", "sample") {
            found.get_or_insert(absent(&at, "a change of the sample"));
        } else if param.is_some_and(|param| param.starts_with("smp_")) {
            found.get_or_insert(absent(&at, "a parameter of the sampler"));
        } else if instrument && (is("before", "sampler") || is("after", "sampler")) {
            found.get_or_insert(absent(&at, "the sampler"));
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

    use super::{check, migrate, Refusal};

    fn session() -> Value {
        let source = || json!({"id": 2, "kind": "instrument", "instrument": "saw"});
        let gain = || json!({"id": 3, "kind": "gain", "gain_db": 0.0});
        let track = || json!({"id": 1, "devices": [source(), gain()]});
        let param = |before: &str, after: &str| json!({"type": "param", "param": "instrument", "before": before, "after": after});
        json!({
            "project": {"tracks": [track(), {"id": 9, "devices": [gain(), source()]}]},
            "history": {
                "undo": [
                    {"position": 1, "changes": [{"type": "track_added", "value": track()}]},
                    {"position": 2, "changes": [
                        param("saw", "kick"),
                        {"type": "device_added", "value": source()},
                    ]},
                ],
                "redo": [
                    {"position": 3, "changes": [{"type": "track_removed", "value": track()}]},
                    {"position": 4, "changes": [{"type": "device_removed", "value": source()}, param("hat", "saw")]},
                ],
            },
        })
    }

    const SOURCES: [&str; 6] = [
        "/project/tracks/0/devices/0",
        "/project/tracks/1/devices/1",
        "/history/undo/0/changes/0/value/devices/0",
        "/history/undo/1/changes/1/value",
        "/history/redo/0/changes/0/value/devices/0",
        "/history/redo/1/changes/0/value",
    ];

    /// 書き込む値は、コアの既定の設定そのもの (片方だけを変えると、ここで落ちる)。どの場所の音源にも入り、
    /// ほかのところは何も変わらない。
    #[test]
    fn the_defaults_of_the_core_are_written_into_every_source_and_nowhere_else() {
        let mut migrated = session();
        migrate(&mut migrated);
        for at in SOURCES {
            let device = migrated.pointer(at).expect(at).clone();
            let mut expected =
                serde_json::to_value(DeviceSettings::default_of(DeviceKind::Instrument))
                    .expect("json");
            expected["id"] = json!(2);
            // FM の設定は版 39 で、ウェーブテーブルの設定は版 42 で、アナログの設定は版 43 で、表にする音は版 48 で入る。
            let fields = expected.as_object_mut().expect("a device");
            fields.remove("table");
            fields.retain(|name, _| {
                !["fm_", "wt_", "an_"]
                    .iter()
                    .any(|own| name.starts_with(own))
            });
            assert_eq!(device, expected, "{at}");
        }
        let mut again = migrated.clone();
        migrate(&mut again);
        assert_eq!(again, migrated);
        for at in SOURCES {
            *migrated.pointer_mut(at).expect(at) = session().pointer(at).expect(at).clone();
        }
        assert_eq!(migrated, session());
    }

    #[test]
    fn a_version_12_file_with_anything_of_the_sampler_is_refused_wherever_it_is() {
        assert_eq!(check(&session()), Ok(()));
        for at in SOURCES {
            for (name, value) in super::added() {
                let mut file = session();
                file.pointer_mut(at).expect(at)[name] = value;
                let refused = Err(Refusal::UnknownField(format!("{at}/{name}")));
                assert_eq!(check(&file), refused);
            }
            let mut file = session();
            file.pointer_mut(at).expect(at)["instrument"] = json!("sampler");
            assert!(matches!(check(&file), Err(Refusal::Shape(why)) if why.contains(at)));
        }
        for (side, entry, change) in [("undo", 1, 0), ("redo", 1, 1)] {
            let at = format!("/history/{side}/{entry}/changes/{change}");
            for (key, value) in [
                ("type", "sample"),
                ("param", "smp_start"),
                ("before", "sampler"),
                ("after", "sampler"),
            ] {
                let mut file = session();
                file.pointer_mut(&at).expect("change")[key] = json!(value);
                assert!(matches!(check(&file), Err(Refusal::Shape(why)) if why.contains(&at)));
            }
        }
    }

    /// 名前は自由な文字列: `sampler` という名前のトラックやクリップは、版 12 にもある。
    #[test]
    fn a_name_that_reads_sampler_is_not_the_instrument() {
        for (before, after) in [("sampler", "Reese"), ("Reese", "sampler")] {
            for kind in ["track_name", "scene_name", "clip_name"] {
                for side in ["undo", "redo"] {
                    let mut file = session();
                    file["project"]["tracks"][0]["name"] = json!(after);
                    let rename = json!({"type": kind, "before": before, "after": after});
                    file["history"][side][1]["changes"][0] = rename;
                    assert_eq!(check(&file), Ok(()), "{kind} {side} {before} {after}");
                }
            }
        }
    }
}
