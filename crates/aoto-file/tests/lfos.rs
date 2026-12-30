//! LFO のあるトラックを持つプロジェクトファイルの形。

#![cfg(test)]

mod common;

use std::path::Path;

use aoto_core::{Command, LfoRate, LfoShape, Session};
use aoto_file::format::{decode, encode, CURRENT_VERSION};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

/// 前の版のファイルは、番号のほかは変わらない。
#[test]
fn a_version_24_file_only_changes_its_number() {
    let names = [
        "early",
        "history",
        "mixer",
        "transport",
        "devices",
        "launch",
        "assets",
        "routing",
        "follow",
        "sampler",
        "echoes",
        "dynamics",
        "mapping",
        "clips",
        "master",
        "moves",
        "notes",
        "arm",
        "envelopes",
        "monitor",
        "warp",
    ];
    for name in names {
        let old = fixture(&format!("v24-{name}.aoto"));
        let session = decode(&old).expect("24");
        assert!(session
            .project()
            .tracks
            .iter()
            .all(|own| own.lfos.is_empty()));
        assert_eq!(
            common::without_synths(&encode(&session).expect("save")).trim_end(),
            old.trim_end().replacen(
                "\"version\":24",
                &format!("\"version\":{CURRENT_VERSION}"),
                1
            ),
            "{name}"
        );
        assert_eq!(
            old.trim_end()
                .replacen("\"version\":24", "\"version\":25", 1),
            fixture(&format!("v25-{name}.aoto")).trim_end(),
            "{name}"
        );
    }
}

/// いまの状態にも、Undo と Redo にも LFO があり、端まで戻してやり直しても同じところへ来る。
#[test]
fn the_sample_holds_lfos_in_the_project_and_on_both_sides_of_the_history() {
    let text = fixture("v25-lfo.aoto");
    let mut session = decode(&text).expect("open");
    validate(&session).expect("valid");
    let project = session.project().clone();
    let own = &project.tracks[0].lfos;
    assert_eq!(own.len(), 2);
    assert_eq!(
        (own[0].shape, own[0].rate),
        (LfoShape::Triangle, LfoRate::Beats(4.0))
    );
    assert_eq!(
        (own[1].shape, own[1].rate),
        (LfoShape::SampleHold, LfoRate::Hz(0.5))
    );
    assert_eq!((own[0].targets.len(), own[1].targets.len()), (2, 1));
    let file: Value = serde_json::from_str(&text).expect("json");
    for side in ["undo", "redo"] {
        let side = &file["payload"]["history"][side];
        assert!(side.to_string().contains("\"type\":\"lfo\""), "{side}");
    }
    let mut steps = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        steps += 1;
    }
    for _ in 0..steps {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project(), &project);
    let mut older = file;
    older["version"] = json!(24);
    let error = decode(&older.to_string()).expect_err("版 24 にはない形");
    assert!(error.to_string().contains("has an LFO"), "{error}");
    // 履歴になく、いまのトラックだけにあっても。
    for side in ["undo", "redo"] {
        older["payload"]["history"][side] = json!([]);
    }
    let error = decode(&older.to_string()).expect_err("版 24 にはない形");
    assert!(error.to_string().contains("has an LFO"), "{error}");
}

/// 範囲の外の値、同じトラックにない先、知らない形は、直さずに断る。
#[test]
fn a_broken_lfo_is_refused() {
    let file: Value = serde_json::from_str(&fixture("v25-lfo.aoto")).expect("json");
    let opens = |change: &dyn Fn(&mut Value)| {
        let mut file = file.clone();
        change(&mut file["payload"]["project"]["tracks"][0]["lfos"][0]);
        let session: Option<Session> = decode(&file.to_string()).ok();
        session.is_some_and(|session| validate(&session).is_ok())
    };
    assert!(opens(&|_| {}));
    let broken: [&dyn Fn(&mut Value); 9] = [
        &|own| own["rate"] = json!({"hz": 100.0}),
        &|own| own["rate"] = json!({"bars": 1.0}),
        &|own| own["shape"] = json!("wobble"),
        &|own| own["phase"] = json!(1.5),
        &|own| own["seed"] = json!(-1),
        &|own| own["more"] = json!(1),
        &|own| own["targets"][0]["depth"] = json!(2.0),
        &|own| own["targets"][0]["target"]["device"] = json!(9_999),
        &|own| own["id"] = json!(1),
    ];
    for (at, change) in broken.iter().enumerate() {
        assert!(!opens(change), "{at}");
    }
}

/// 同じファイルのほかのトラックの先、2 度めの先、多すぎる LFO、数でない値も、いまの状態にあっても履歴にあっても断る。
#[test]
fn a_broken_lfo_is_refused_in_the_project_and_in_the_history() {
    let file: Value = serde_json::from_str(&fixture("v25-lfo.aoto")).expect("json");
    let opens = |text: &str| decode(text).is_ok_and(|session| validate(&session).is_ok());
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut file = file.clone();
        change(&mut file["payload"]);
        assert_ne!(file["payload"], Value::Null);
        file.to_string()
    };
    // フィルター (5) は、リターンではなくトラック 1 のもの。
    let foreign = json!({"type": "device_param", "device": 5, "param": "cutoff_hz"});
    let tracks: [&dyn Fn(&mut Value); 4] = [
        &|own| own[1]["lfos"][0]["targets"][0]["target"] = foreign.clone(),
        &|own| {
            let again = own[0]["lfos"][0]["targets"][1].clone();
            let targets = own[0]["lfos"][0]["targets"].as_array_mut();
            targets.expect("targets").push(again);
        },
        &|own| {
            let first = own[0]["lfos"][0].clone();
            let lfos = own[0]["lfos"].as_array_mut().expect("lfos");
            for id in 900..907 {
                let mut more = first.clone();
                more["id"] = json!(id);
                lfos.push(more);
            }
            assert_eq!(lfos.len(), 9);
        },
        // 先のないセンド (いまは、自分から自分へ)。
        &|own| own[0]["lfos"][1]["targets"][0]["target"]["to"] = json!(1),
    ];
    assert!(opens(&changed(&|_| {})));
    for (at, change) in tracks.iter().enumerate() {
        assert!(
            !opens(&changed(&|own| change(&mut own["project"]["tracks"]))),
            "{at}"
        );
    }
    // 数でないもの。JSON の数に収まらないものも。
    for wrong in ["null", "\"0.5\"", "NaN", "1e999", "[]"] {
        for field in ["phase", "depth", "beats"] {
            for side in ["project", "history"] {
                let mut file = file.clone();
                let payload = &mut file["payload"];
                let lfo = if side == "project" {
                    &mut payload["project"]["tracks"][0]["lfos"][0]
                } else {
                    let undo = payload["history"]["undo"].as_array_mut().expect("undo");
                    let mut steps = undo.iter_mut().rev();
                    let step = steps.find(|step| {
                        let after = &step["changes"][0]["after"];
                        after["targets"]
                            .as_array()
                            .is_some_and(|own| !own.is_empty())
                    });
                    &mut step.expect("step")["changes"][0]["after"]
                };
                let place = match field {
                    "phase" => &mut lfo["phase"],
                    "depth" => &mut lfo["targets"][0]["depth"],
                    _ => &mut lfo["rate"],
                };
                *place = json!("@");
                let wrong = if field == "beats" {
                    format!("{{\"beats\":{wrong}}}")
                } else {
                    wrong.into()
                };
                let text = file.to_string().replace("\"@\"", &wrong);
                assert!(!opens(&text), "{side} {field} {wrong}");
            }
        }
    }
    // 履歴のほう: 戻すか、やり直すと、決まりに合わない状態になるもの。
    let histories: [&dyn Fn(&mut Value); 3] = [
        &|after| after["targets"][0]["target"]["device"] = json!(9_999),
        &|after| {
            let again = after["targets"][0].clone();
            after["targets"]
                .as_array_mut()
                .expect("targets")
                .push(again);
        },
        &|after| after["phase"] = json!(1.5),
    ];
    for (at, change) in histories.iter().enumerate() {
        let text = changed(&|own| {
            let undo = own["history"]["undo"].as_array_mut().expect("undo");
            let mut steps = undo.iter_mut().rev();
            let step = steps.find(|step| {
                let after = &step["changes"][0]["after"];
                after["targets"]
                    .as_array()
                    .is_some_and(|own| !own.is_empty())
            });
            change(&mut step.expect("step")["changes"][0]["after"]);
        });
        assert!(!opens(&text), "history {at}");
    }
}
