//! 曲の途中のテンポの変化の、プロジェクトファイルの形 (版 51)。

#![cfg(test)]

use aoto_cases::stored::fixture;
use aoto_core::{Command, Session, MAX_TEMPO_CHANGES};
use aoto_file::format::{decode, encode};
use proptest::prelude::*;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v51-tempos.aoto")).expect("json")
}

/// 読んで、中身の決まりまで確かめる (アプリや CLI が開くときと同じ)。
fn opened(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

fn set(at: f64, bpm: f64) -> Command {
    Command::TempoChangeSet { at: at.into(), bpm }
}

/// `commands` のあとのファイル。
fn written(commands: &[Command]) -> Value {
    let mut session = Session::demo().without_history();
    for command in commands {
        session.dispatch(command).expect("command");
    }
    serde_json::from_str(&encode(&session).expect("save")).expect("json")
}

/// いまの変化も、取り消したものも、やり直すものも、保存して開いて、そのまま。
#[test]
fn the_changes_and_their_history_survive_saving_and_opening() {
    let mut session = opened(&sample()).expect("open");
    let first = session.project().clone();
    assert_ne!(first.fields().tempos, []);
    let mut states = vec![first];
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

/// 変化が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 50 とは名乗れない。ない曲は、版 50 のまま読める。
#[test]
fn an_older_version_has_no_changes() {
    let plain = written(&[]);
    let mut old = plain.clone();
    let project = old["payload"]["project"].as_object_mut();
    let own = project.expect("a project").remove("tempos");
    assert_eq!(own, Some(json!([])));
    old["version"] = json!(50);
    let read = opened(&old).expect("a file of version 50");
    assert_eq!(read.project(), opened(&plain).expect("open").project());

    let refused = |file: &Value, what: &str| {
        let error = opened(file).expect_err(what);
        assert!(error.contains("tempo changes"), "{what}: {error}");
    };
    let sample = sample();
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = old.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        refused(&file, &at);
    }
    let mut file = old.clone();
    file["payload"]["project"]["tempos"] = json!([]);
    refused(&file, "an empty list");
}

/// 版 51 のファイルには、並びがいつもある。
#[test]
fn a_file_without_its_list_is_refused() {
    let mut file = written(&[]);
    let project = file["payload"]["project"].as_object_mut();
    project.expect("a project").remove("tempos");
    let error = opened(&file).expect_err("no list");
    assert!(error.contains("tempos"), "{error}");
}

/// 断るときは、どれが悪いかを言う。
#[test]
fn a_refused_list_says_what_is_wrong() {
    let good = written(&[set(4.0, 90.0), set(7.0, 60.5)]);
    opened(&good).expect("open");
    let list = |file: &Value| file["payload"]["project"]["tempos"].clone();
    let one = list(&good)[0].clone();
    let two = list(&good)[1].clone();
    let with = |list: Value| {
        let mut file = written(&[]);
        file["payload"]["project"]["tempos"] = list;
        opened(&file).expect_err("refused")
    };
    for (list, wanted) in [
        (json!([two, one]), "tempo change 2 does not start after"),
        (json!([one, one]), "tempo change 2 does not start after"),
        (json!([{"at": 0, "bpm": one["bpm"]}]), "tempo-set"),
        (
            json!([{"at": 1_000_000.5, "bpm": one["bpm"]}]),
            "1000000 beats",
        ),
        (
            json!([one, {"at": 4.03125, "bpm": one["bpm"]}]),
            "less than 0.0625 beats",
        ),
        (
            json!([{"at": 0.03125, "bpm": 90.0}]),
            "less than 0.0625 beats",
        ),
        (json!([{"at": 4.0, "bpm": 1_000.0}]), "999"),
    ] {
        let error = with(list);
        assert!(error.contains(wanted), "{error:?} lacks {wanted:?}");
    }
    let many = (1..=MAX_TEMPO_CHANGES as u64 + 1).map(|at| json!({"at": at, "bpm": one["bpm"]}));
    let error = with(many.collect());
    assert!(error.contains("at most"), "{error}");
}

/// 履歴の中の並びも、同じ決まりで断る。
#[test]
fn a_bad_list_in_the_history_is_refused() {
    let mut file = written(&[set(4.0, 90.0), set(7.0, 60.5)]);
    let turned = |value: &mut Value| value.as_array_mut().expect("a list").reverse();
    let changes = "/payload/history/undo/1/changes/0";
    let kind = file.pointer(changes).expect("the change")["type"].clone();
    assert_eq!(kind, "tempos");
    turned(
        file.pointer_mut(&format!("{changes}/after"))
            .expect("a list"),
    );
    turned(&mut file["payload"]["project"]["tempos"]);
    // いまの状態だけを直しても、履歴が合わない。
    opened(&file).expect_err("both are out of order");
    turned(&mut file["payload"]["project"]["tempos"]);
    opened(&file).expect_err("the history is out of order");
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// どんな並びも、置ける形 (頭から、またとなりから 1/16 拍より離れ、始まる順、曲の終わりまで、範囲の中のテンポ) のときだけ開き、そのまま保存できる。
    #[test]
    fn a_random_list_opens_only_when_commands_could_have_made_it(
        mut list in prop::collection::vec(
            (
                prop_oneof![1 => Just(0_u32), 2 => 1..8_u32, 12 => 1..400_u32, 1 => Just(32_000_000), 1 => Just(32_000_001)],
                prop_oneof![1 => Just(19.5), 12 => 20.0..999.0_f64, 1 => Just(999.5)],
            ),
            0..5,
        ),
        sorted in any::<bool>(),
    ) {
        if sorted {
            list.sort_unstable_by_key(|own| own.0);
        }
        // 1/32 拍ずつ。となりとは、2 つ離れる。
        let mut last = 0;
        let good = list.iter().all(|(at, bpm)| {
            let far = *at >= last + 2;
            last = *at;
            far && *at <= 32_000_000 && (20.0..=999.0).contains(bpm)
        });
        let mut file = written(&[]);
        file["payload"]["project"]["tempos"] = list
            .iter()
            .map(|(at, bpm)| json!({"at": f64::from(*at) / 32.0, "bpm": (bpm * 1e3).round() / 1e3}))
            .collect();
        let read = opened(&file);
        prop_assert_eq!(read.is_ok(), good, "{:?}: {:?}", list, read.err());
        if let Ok(session) = read {
            let again: Value = serde_json::from_str(&encode(&session).expect("save")).expect("json");
            prop_assert_eq!(&again["payload"], &file["payload"]);
        }
    }
}
