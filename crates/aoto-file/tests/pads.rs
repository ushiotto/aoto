//! ドラムのパッドのあるプロジェクトファイルの形 (#47)。何をしたあとでも同じものとして開くことは、`format.rs` の性質テストが見る。

#![cfg(test)]

mod common;

use std::path::Path;

use aoto_core::{Command, Instrument, ParamId, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

/// パッドが入った版の、1 つ前。
const BEFORE: u64 = 33;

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

fn json_of(session: &Session) -> Value {
    serde_json::from_str(&encode(session).expect("encode")).expect("json")
}

fn sample() -> Value {
    serde_json::from_str(&fixture(&format!("v{}-pads.aoto", BEFORE + 1))).expect("json")
}

/// 履歴のない、`file` の写し。
fn without_history(file: &Value) -> Value {
    let mut bare = file.clone();
    for side in ["undo", "redo"] {
        bare["payload"]["history"][side] = json!([]);
    }
    bare
}

/// 1 つ前の版のどの見本も、番号のほかは変わらずに開く: パッドのない文書に、新しい項目は現れない。
#[test]
fn files_of_the_version_before_only_change_their_number() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_owned();
        if !name.starts_with(&format!("v{BEFORE}-")) {
            continue;
        }
        let old = fixture(&name);
        let saved =
            common::without_synths(&encode(&decode(&old).expect("an old file")).expect("save"));
        let now = format!("\"version\":{}", aoto_file::CURRENT_VERSION);
        let old = old.replacen(&format!("\"version\":{BEFORE}"), &now, 1);
        assert_eq!(saved.trim_end(), old.trim_end(), "{name}");
        seen += 1;
    }
    assert!(seen > 20, "{seen}");
}

/// パッドかドラムの音源が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、前の版とは名乗れない。
#[test]
fn a_pad_or_the_drums_need_the_new_version() {
    let refused = |mut file: Value, at: &str| {
        file["version"] = json!(BEFORE);
        let error = opens(&file).expect_err("refused");
        assert!(error.contains(at), "{at}: {error}");
    };
    let sample = sample();
    let bare = without_history(&sample);
    refused(bare.clone(), "/project/tracks/0/pads");

    let mut undone = opens(&sample).expect("open");
    while undone.dispatch(&Command::Undo).is_ok() {}
    refused(json_of(&undone), "/history/redo/");

    // トラックごと消した段は、消したトラックの中に持つ。
    let mut gone = opens(&bare).expect("open");
    for track in (1..=gone.project().tracks.len()).rev() {
        let track = track.into();
        gone.dispatch(&Command::TrackRemove { track })
            .expect("remove");
    }
    refused(json_of(&gone), "/value/pads");

    // いまの状態にはなく、隠れていたパッドを消した段だけにある。
    let mut hidden = opens(&bare).expect("open");
    let mut dispatch = |command: Command| hidden.dispatch(&command).expect("edit");
    for track in (2..=bare["payload"]["project"]["tracks"]
        .as_array()
        .map_or(0, Vec::len))
        .rev()
    {
        dispatch(Command::TrackRemove {
            track: track.into(),
        });
    }
    dispatch(Command::tune(1, ParamId::Instrument, Instrument::Saw));
    let mut hidden = opens(&without_history(&json_of(&hidden))).expect("open");
    let track = 1.into();
    hidden
        .dispatch(&Command::PadsClear { track })
        .expect("clear");
    refused(json_of(&hidden), "edits a pad");

    // パッドはなく、音源だけ。いまの状態と、選び直した段。
    let mut only = Session::default();
    let name = "drums".to_owned();
    only.dispatch(&Command::TrackAdd { name }).expect("track");
    let choose = |own: Instrument| Command::tune(1, ParamId::Instrument, own);
    only.dispatch(&choose(Instrument::Drums)).expect("drums");
    refused(without_history(&json_of(&only)), "/devices/0/instrument");
    only.dispatch(&choose(Instrument::Saw)).expect("saw");
    refused(json_of(&only), "/history/undo/");
}

/// drums という名前は、音源ではない: 付けても、付け替えても、前の版のファイルのまま。
#[test]
fn a_name_that_reads_drums_is_not_the_instrument() {
    let mut session = Session::default();
    let name = || "drums".to_owned();
    for command in [
        Command::TrackAdd { name: name() },
        Command::TrackRename {
            track: 1.into(),
            name: "x".to_owned(),
        },
        Command::TrackRename {
            track: 1.into(),
            name: name(),
        },
    ] {
        session.dispatch(&command).expect("edit");
    }
    let saved = common::without_synths(&encode(&session).expect("save"));
    let mut file: Value = serde_json::from_str(&saved).expect("json");
    file["version"] = json!(BEFORE);
    opens(&file).expect("an old file");
}

/// コマンドでは作れない表と、状態と合わない履歴は断る。
#[test]
fn a_broken_table_or_a_step_that_does_not_fit_is_refused() {
    let sample = without_history(&sample());
    opens(&sample).expect("open");
    let broken = |edit: &dyn Fn(&mut Value)| {
        let mut file = sample.clone();
        edit(&mut file["payload"]["project"]["tracks"][0]["pads"]);
        opens(&file).expect_err("refused")
    };
    broken(&|pads| pads[0]["pad_pan"] = json!(1.5));
    broken(&|pads| pads[0]["pad_choke"] = json!(0.5));
    broken(&|pads| pads[0]["smp_start"] = json!(-0.1));
    broken(&|pads| pads[0]["note"] = json!(128));
    broken(&|pads| pads[0]["low"] = json!(0));
    broken(&|pads| pads[0]["high"] = json!(127));
    broken(&|pads| pads[0]["name"] = json!("x".repeat(256)));
    broken(&|pads| pads[0]["sample"] = json!(9_999));
    broken(&|pads| pads[0]["id"] = pads[1]["id"].clone());
    broken(&|pads| pads[0]["more"] = json!(1));
    broken(&|pads| pads.as_array_mut().expect("pads").reverse());
    broken(&|pads| {
        pads[0].as_object_mut().expect("a pad").remove("pad_mute");
    });

    let mut session = opens(&sample).expect("open");
    let gone = Command::PadRemove {
        track: 1.into(),
        pad: 1.into(),
    };
    session.dispatch(&gone).expect("a step");
    let file = json_of(&session);
    opens(&file).expect("open");
    let at = "/payload/history/undo/0/changes/0/before";
    for (field, value) in [
        ("note", json!(42)),
        ("id", json!(1)),
        ("sample", json!(9_999)),
        ("pad_pan", json!(3.0)),
    ] {
        let mut file = file.clone();
        file.pointer_mut(at).expect("the pad")[field] = value;
        opens(&file).expect_err(field);
    }
}
