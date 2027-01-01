//! 点のあいだの曲がった線の、プロジェクトファイルの形 (版 50)。

#![cfg(test)]

use aoto_cases::stored::fixture;
use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode};
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v50-curves.aoto")).expect("json")
}

/// 読んで、中身の決まりまで確かめる (アプリや CLI が開くときと同じ)。
fn opened(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

/// `shape` の書いてあるところすべてに、`change` をする。
fn shapes(value: &mut Value, change: &mut impl FnMut(&mut Value)) {
    match value {
        Value::Object(fields) => {
            for (name, own) in fields {
                if name == "shape" {
                    change(own);
                } else {
                    shapes(own, change);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|own| shapes(own, change)),
        _ => {}
    }
}

/// 曲の線を 1 つ書いた、履歴のないファイル。線は、点 `first` から 4 拍目の段まで。
fn lined(first: &str) -> Value {
    let mut session = Session::demo().without_history();
    let line = Command::EnvelopeSet {
        track: 1.into(),
        scene: aoto_core::LineHome::Song,
        target: "track_mix/volume_db".parse().expect("a target"),
        points: [first, "4:0:hold"]
            .map(|own| own.parse().expect("a point"))
            .into(),
    };
    session.dispatch(&line).expect("a line");
    serde_json::from_str(&encode(&session.without_history()).expect("save")).expect("json")
}

/// いまの曲がりも、取り消したものも、やり直すものも、保存して開いて、そのまま。
#[test]
fn the_curves_and_their_history_survive_saving_and_opening() {
    let mut session = opened(&sample()).expect("open");
    let mut states = vec![session.project().clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(session.project().clone());
    }
    let text = encode(&session).expect("save");
    let mut back = decode(&text).expect("open");
    for wanted in states.iter().rev().skip(1) {
        back.dispatch(&Command::Redo).expect("redo");
        assert_eq!(back.project(), wanted);
    }
}

/// 曲がりが、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 49 とは名乗れない。どれもまっすぐなら、版 49 のまま読める。
#[test]
fn an_older_version_has_no_curves() {
    let sample = sample();
    for kept in ["project", "history/undo", "history/redo"] {
        let mut file = sample.clone();
        file["version"] = json!(49);
        // 途中のテンポの変化は、版 51 から。
        let project = file["payload"]["project"].as_object_mut();
        project.expect("a project").remove("tempos");
        let mut curves = 0;
        for at in ["project", "history/undo", "history/redo"] {
            let part = file.pointer_mut(&format!("/payload/{at}")).expect("a part");
            shapes(part, &mut |own| {
                if own.is_object() {
                    curves += usize::from(at == kept);
                    if at != kept {
                        *own = json!("linear");
                    }
                }
            });
        }
        assert!(curves > 0, "{kept}");
        let error = opened(&file).expect_err(kept);
        assert!(
            error.contains("a curve between two points"),
            "{kept}: {error}"
        );
    }
    let mut old = lined("0:-12");
    let now = opened(&old).expect("version 50");
    old["version"] = json!(49);
    let project = old["payload"]["project"].as_object_mut();
    project.expect("a project").remove("tempos");
    let read = opened(&old).expect("version 49");
    assert_eq!(read.project(), now.project());
}

/// 範囲の外の曲がりは、断って、いくつだったかを言う。0 の曲がりは、まっすぐな線として書き戻す。
#[test]
fn a_bend_out_of_range_is_refused_and_none_is_straight() {
    let with = |bend: f64| {
        let mut file = lined("0:-12:0.5");
        let mut curves = 0;
        shapes(&mut file["payload"]["project"], &mut |own| {
            if own.is_object() {
                *own = json!({ "curve": bend });
                curves += 1;
            }
        });
        assert_eq!(curves, 1);
        opened(&file)
    };
    for bend in [1.5, -1.000_001] {
        let error = with(bend).expect_err("refused");
        let wanted = format!("between -1 and 1, found {bend}");
        assert!(error.contains(&wanted), "{error}");
    }
    // ファイルの書き方は 1 つだけ: 曲がらない線は `linear`。CLI で 0 と書いても、そう書く。
    let error = with(0.0).expect_err("another spelling");
    assert!(error.contains(r#"must be written as "linear""#), "{error}");
    assert_eq!(lined("0:-12:0"), lined("0:-12:linear"));
    assert_eq!(lined("0:-12:-0"), lined("0:-12"));
}
