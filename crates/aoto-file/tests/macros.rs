//! マクロのあるプロジェクトファイルの形 (#40)。何をしたあとでも同じものとして開くことは、`racks.rs` の性質テストが、マクロのあるラックで見る。

#![cfg(test)]

mod common;

use std::path::Path;

use aoto_core::{Command, HostRef, Macro, Project, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use aoto_file::CURRENT_VERSION;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

/// 開くときの検査をすべて通るか。だめなら、その文。
fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

fn sample() -> Value {
    serde_json::from_str(&fixture("v29-macros.aoto")).expect("json")
}

fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

fn macros(project: &Project) -> Vec<&Macro> {
    let racks = project.racks().flat_map(|(_, racks)| racks);
    racks.flat_map(|rack| &rack.macros).collect()
}

/// 履歴のない、`file` の写し。
fn without_history(file: &Value) -> Value {
    let mut bare = file.clone();
    for side in ["undo", "redo"] {
        bare["payload"]["history"][side] = json!([]);
    }
    bare
}

/// 版 `version` のどの見本も、番号のほかは変わらずに開き、次の版の見本とも、番号しか違わない。
fn only_the_number_changes(version: u64) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let numbered = |text: &str, to: u64| {
        let (old, new) = (
            format!("\"version\":{version}"),
            format!("\"version\":{to}"),
        );
        text.replacen(&old, &new, 1).trim_end().to_owned()
    };
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        let Some(rest) = name.strip_prefix(&format!("v{version}-")) else {
            continue;
        };
        let old = fixture(&name);
        let session = decode(&old).expect("an old file");
        if version == 28 {
            assert_eq!(macros(session.project()), Vec::<&Macro>::new());
        }
        let saved = common::without_synths(&encode(&session).expect("save"));
        assert_eq!(saved.trim_end(), numbered(&old, CURRENT_VERSION), "{name}");
        let next = fixture(&format!("v{}-{rest}", version + 1));
        assert_eq!(next.trim_end(), numbered(&old, version + 1), "{name}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

/// 版 28 はマクロなしで開き、版 29 はマクロを、版 31 はマクロを回した段も、そのまま持つ (版 30 は `tests/song_moved.rs`)。
#[test]
fn files_of_versions_28_29_and_31_only_change_their_number() {
    [28, 29, 31].into_iter().for_each(only_the_number_changes);
}

#[test]
fn the_sample_holds_macros_in_the_project_and_on_both_sides_of_the_history() {
    let file = sample();
    let mut session = opens(&file).expect("open");
    assert_eq!(macros(session.project()).len(), 6);
    for side in ["undo", "redo"] {
        let side = file["payload"]["history"][side].to_string();
        assert!(side.contains("\"macros\""), "{side}");
    }
    // 端から端まで取り消してやり直しても、同じファイルになる。
    while session.dispatch(&Command::Redo).is_ok() {}
    let last = json_of(&session)["payload"]["project"].clone();
    while session.dispatch(&Command::Undo).is_ok() {}
    assert_eq!(macros(session.project()).len(), 0);
    while session.dispatch(&Command::Redo).is_ok() {}
    assert_eq!(json_of(&session)["payload"]["project"], last);
}

/// 版 28 (か、それより前) と名乗るファイルにマクロがあれば断る: トラックだけ、マスターだけ、Undo だけ、Redo だけ、消えたトラックの中だけのどれでも。
#[test]
fn an_older_file_with_a_macro_is_refused_wherever_the_macro_is() {
    let refused = |mut file: Value, what: &str| {
        assert!(file.to_string().contains("\"macros\""), "{what}");
        opens(&file).unwrap_or_else(|error| panic!("{what}: {error}"));
        file["version"] = json!(28);
        let error = opens(&file).expect_err("版 28 にはない形");
        assert!(error.contains("a rack has macros"), "{what}: {error}");
        file["version"] = json!(27);
        assert!(opens(&file).is_err(), "{what}");
    };
    let bare = without_history(&sample());
    let drop_racks = |host: &mut Value| {
        host.as_object_mut().expect("object").remove("racks");
    };
    let mut on_the_master = bare.clone();
    drop_racks(&mut on_the_master["payload"]["project"]["tracks"][0]);
    refused(on_the_master, "master");
    let mut on_a_track = bare.clone();
    drop_racks(&mut on_a_track["payload"]["project"]["master"]);
    refused(on_a_track.clone(), "track");

    let mut session = opens(&sample()).expect("open");
    while session.dispatch(&Command::Undo).is_ok() {}
    refused(json_of(&session), "redo");
    let mut session = opens(&bare).expect("open");
    for track in [HostRef::from(1), HostRef::Master] {
        let rack = 1.into();
        let command = Command::RackRemove { track, rack };
        session.dispatch(&command).expect("remove");
    }
    assert_eq!(macros(session.project()).len(), 0);
    refused(json_of(&session), "undo");
    let mut session = opens(&on_a_track).expect("open");
    let command = Command::TrackRemove { track: 1.into() };
    session.dispatch(&command).expect("remove");
    refused(json_of(&session), "a removed track");
}

/// `macros` という名前は、中身ではない。
#[test]
fn a_track_named_macros_does_not_make_an_older_file_newer() {
    let old = fixture("v28-racks.aoto").replace("\"Keys\"", "\"macros\"");
    let session = decode(&old).expect("28");
    assert_eq!(session.project().tracks[0].name, "macros");
}

/// マクロを回した段が、Undo だけにあっても Redo だけにあっても、版 29 とは名乗れない。壊れた段は、断る。
#[test]
fn a_turn_in_the_history_needs_version_30_and_fits_the_macro() {
    let sample: Value = serde_json::from_str(&fixture("v30-turns.aoto")).expect("json");
    let session = opens(&sample).expect("open");
    let turns = |file: &Value, side: &str| {
        let side = file["payload"]["history"][side].to_string();
        side.matches("\"macro_value\"").count()
    };
    assert_eq!([turns(&sample, "undo"), turns(&sample, "redo")], [4, 2]);
    let (mut undone, mut done) = (session.clone(), session);
    while undone.dispatch(&Command::Undo).is_ok() {}
    while done.dispatch(&Command::Redo).is_ok() {}
    for (session, empty) in [(&undone, "undo"), (&done, "redo")] {
        let mut file = json_of(session);
        assert_eq!(turns(&file, empty), 0);
        assert_eq!(file["payload"]["history"][empty], json!([]));
        opens(&file).expect("30");
        for version in [29, 28] {
            file["version"] = json!(version);
            let error = opens(&file).expect_err("ない形");
            let macros = "a rack has macros";
            assert!(
                error.contains("a step turns a macro") || version < 29 && error.contains(macros),
                "{version}: {error}"
            );
        }
    }
    let damages: [(&str, &str, Value); 5] = [
        ("another macro", "macro_id", json!(9_999)),
        ("another host", "track_id", json!("master")),
        ("not where it was", "before", json!(0.875)),
        ("not where it is", "after", json!(0.875)),
        ("outside", "after", json!(1.5)),
    ];
    let file = json_of(&done);
    for (name, field, value) in damages {
        let mut broken = file.clone();
        broken["payload"]["next_id"] = json!(10_000);
        let steps = broken["payload"]["history"]["undo"].as_array_mut();
        let changes = steps.expect("steps").iter_mut().rev();
        let mut changes = changes.flat_map(|own| own["changes"].as_array_mut().expect("changes"));
        let turn = changes.find(|own| own["type"] == "macro_value");
        turn.expect("a turn")[field] = value;
        assert!(opens(&broken).is_err(), "{name}");
    }
    // 前とも後とも合っている、途中だけの位置。範囲の中なら通り、外なら断る。
    let host = file["payload"]["project"]["tracks"][0]["id"].clone();
    let own = &file["payload"]["project"]["tracks"][0]["racks"][0]["macros"][1];
    let next = file["payload"]["history"]["next_position"].as_u64();
    let next = next.expect("a number");
    let through = |value: f64| {
        let mut passing = file.clone();
        let step = |position: u64, before: &Value, after: &Value| {
            json!({ "position": position, "changes": [{ "type": "macro_value", "track_id": host,
                "macro_id": own["id"], "before": before, "after": after }] })
        };
        let (now, value) = (&own["value"], json!(value));
        let steps = passing["payload"]["history"]["undo"].as_array_mut();
        steps
            .expect("steps")
            .extend([step(next, now, &value), step(next + 1, &value, now)]);
        passing["payload"]["history"]["next_position"] = json!(next + 2);
        opens(&passing).map(drop)
    };
    assert_eq!(through(0.75), Ok(()));
    for value in [1.5, -0.25] {
        let error = through(value).expect_err("outside");
        assert!(error.contains("must be between 0 and 1"), "{error}");
    }
}

type Damage = fn(&mut Value);

/// ラック 1 つの壊し方。
const DAMAGES: [(&str, Damage); 19] = [
    ("nine", |rack| {
        let own = rack["macros"].as_array_mut().expect("macros");
        for id in 900..906 {
            own.push(json!({ "id": id, "name": "", "value": 0.0, "targets": [] }));
        }
    }),
    ("nine targets", |rack| {
        let own = rack["macros"][0]["targets"][0].clone();
        rack["macros"][0]["targets"] = json!(vec![own; 9]);
    }),
    ("a long name", |rack| {
        rack["macros"][0]["name"] = json!("x".repeat(256));
    }),
    ("below", |rack| rack["macros"][0]["value"] = json!(-0.01)),
    ("above", |rack| rack["macros"][0]["value"] = json!(1.01)),
    ("infinite", |rack| rack["macros"][0]["value"] = json!(1e300)),
    ("no number", |rack| rack["macros"][0]["value"] = json!(null)),
    ("elsewhere", |rack| {
        rack["macros"][0]["targets"][0]["device"] = json!(2);
    }),
    ("nobody", |rack| {
        rack["macros"][0]["targets"][0]["device"] = json!(9_999);
    }),
    ("not its parameter", |rack| {
        rack["macros"][0]["targets"][0]["param"] = json!("eq_bell1_db");
    }),
    ("a choice", |rack| {
        rack["macros"][1]["targets"][0]["param"] = json!("filter");
    }),
    ("out of range", |rack| {
        rack["macros"][0]["targets"][0]["to"] = json!(20_001.0);
    }),
    ("the order", |rack| {
        let own = rack["macros"][0]["targets"].as_array_mut();
        own.expect("targets").reverse();
    }),
    ("two macros", |rack| {
        rack["macros"][2]["targets"] = rack["macros"][1]["targets"].clone();
    }),
    ("the id of a chain", |rack| {
        rack["macros"][0]["id"] = rack["chains"][0]["id"].clone();
    }),
    ("the same id", |rack| {
        rack["macros"][0]["id"] = rack["macros"][1]["id"].clone();
    }),
    ("not given out yet", |rack| {
        rack["macros"][0]["id"] = json!(99_999);
    }),
    ("an empty table", |rack| rack["macros"] = json!([])),
    ("an unknown field", |rack| {
        rack["macros"][0]["targets"][0]["curve"] = json!(1);
    }),
];

/// 壊れた表は、いまの状態でも、履歴のどちらの側でも断る。
#[test]
fn a_damaged_macro_is_refused_in_the_project_and_in_the_history() {
    let roomy = |mut file: Value| {
        file["payload"]["next_id"] = json!(10_000);
        file
    };
    let bare = roomy(without_history(&sample()));
    opens(&bare).expect("the sample itself");
    // ラックを消した段を取り消すと、Redo が表を覚えている。
    let mut session = opens(&bare).expect("open");
    let (track, rack) = (HostRef::from(1), 1.into());
    let command = Command::RackRemove { track, rack };
    session.dispatch(&command).expect("remove");
    let undo = json_of(&session);
    session.dispatch(&Command::Undo).expect("undo");
    let redo = json_of(&session);
    let table = |file: &mut Value, side: &str, damage: Damage| {
        let changes = file["payload"]["history"][side][0]["changes"].as_array_mut();
        let mut own = changes.expect("changes").iter_mut();
        let own = own.find(|own| own["type"] == "racks").expect("racks");
        damage(&mut own["before"][0]);
    };
    for (name, damage) in DAMAGES {
        let mut broken = bare.clone();
        damage(&mut broken["payload"]["project"]["tracks"][0]["racks"][0]);
        assert!(opens(&broken).is_err(), "project: {name}");
        let mut broken = redo.clone();
        damage(&mut broken["payload"]["project"]["tracks"][0]["racks"][0]);
        table(&mut broken, "redo", damage);
        assert!(opens(&broken).is_err(), "redo: {name}");
        let mut broken = undo.clone();
        table(&mut broken, "undo", damage);
        assert!(opens(&broken).is_err(), "undo: {name}");
    }
}

/// マクロは、履歴を通って別のラックのものにならず、消えた ID は戻らない。
#[test]
fn the_id_of_a_macro_names_one_thing_through_the_history() {
    let mut file = without_history(&sample());
    file["payload"]["next_id"] = json!(10_000);
    let project = &file["payload"]["project"]["tracks"][0];
    let (host, table) = (project["id"].clone(), project["racks"].clone());
    let step = |position: u64, before: &Value, after: &Value| {
        json!({ "position": position, "changes": [{ "type": "racks", "track_id": host,
            "before": before, "after": after }] })
    };
    let next = file["payload"]["history"]["next_position"].as_u64();
    let next = next.expect("a number");
    // Redo は、最後のものが先。
    let with = |steps: Vec<Value>| {
        let mut own = file.clone();
        own["payload"]["history"]["next_position"] = json!(next + 9);
        own["payload"]["history"]["redo"] = json!(steps);
        opens(&own).map(drop)
    };
    let mut fewer = table.clone();
    let gone = fewer[0]["macros"].as_array_mut().expect("macros").remove(2);
    with(vec![step(next, &table, &fewer)]).expect("a macro goes");
    let back = [step(next + 1, &fewer, &table), step(next, &table, &fewer)];
    let error = with(back.to_vec()).expect_err("the same macro again");
    assert!(error.contains("never used again"), "{error}");
    let mut other = fewer.clone();
    other[0]["id"] = json!(9_000);
    for (at, own) in other[0]["chains"]
        .as_array_mut()
        .expect("chains")
        .iter_mut()
        .enumerate()
    {
        own["id"] = json!(9_001 + at);
    }
    other[0]["macros"] = json!([gone]);
    let error = with(vec![step(next, &table, &other)]).expect_err("another rack");
    assert!(error.contains("belonged to"), "{error}");
}

/// マクロを指す割り当てが、いまの表・Undo・Redo のどれか 1 つにだけあっても、版 30 とは名乗れない。先のない割り当ては、断る。
#[test]
fn a_mapping_to_a_macro_needs_version_32_and_an_own_macro() {
    let sample: Value = serde_json::from_str(&fixture("v32-controls.aoto")).expect("json");
    let session = opens(&sample).expect("open");
    let count = |file: &Value, part: &str| {
        // 割り当てが 1 つもなければ、項目ごとない。
        let part = file.pointer(part).map_or_default(Value::to_string);
        part.matches("\"type\":\"macro\"").count()
    };
    let parts = [
        "/payload/project/mappings",
        "/payload/history/undo",
        "/payload/history/redo",
    ];
    let refused = |mut file: Value, only: &str| {
        for part in parts {
            assert_eq!(count(&file, part) > 0, part == only, "{part} {only}");
        }
        file["version"] = 31.into();
        let error = opens(&file).expect_err("refused");
        assert!(error.contains("a MIDI mapping turns a macro"), "{error}");
    };
    refused(without_history(&sample), parts[0]);
    let mut undone = session;
    while undone.dispatch(&Command::Undo).is_ok() {}
    refused(json_of(&undone), parts[2]);
    let mut removed = opens(&without_history(&sample)).expect("open");
    for track in [HostRef::from(1), HostRef::Master] {
        let rack = 1.into();
        let command = Command::RackUngroup { track, rack };
        removed.dispatch(&command).expect("ungroup");
    }
    refused(json_of(&removed), parts[1]);

    let mut broken = without_history(&sample);
    let mappings = &mut broken["payload"]["project"]["mappings"];
    let mut own = mappings.as_array_mut().expect("mappings").iter_mut();
    let own = own.find(|own| own["target"]["type"] == "macro");
    own.expect("a mapping")["target"]["macro"] = 9_999.into();
    assert!(opens(&broken).is_err());
}
