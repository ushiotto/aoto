//! 曲の途中の拍子の変化の、プロジェクトファイルの形 (版 49)。

#![cfg(test)]

use aoto_cases::stored::fixture;
use aoto_core::{Command, Session, MAX_SIGNATURE_CHANGES};
use aoto_file::format::{decode, encode};
use proptest::prelude::*;
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v49-signatures.aoto")).expect("json")
}

/// 読んで、中身の決まりまで確かめる (アプリや CLI が開くときと同じ)。
fn opened(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}

fn set(at: f64, numerator: u8) -> Command {
    Command::SignatureChangeSet {
        at: at.into(),
        numerator,
        denominator: 4,
    }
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
    assert_ne!(first.fields().signatures, []);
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

/// 変化が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 48 とは名乗れない。ない曲は、版 48 のまま読める。
#[test]
fn an_older_version_has_no_changes() {
    let plain = written(&[]);
    let mut old = plain.clone();
    let project = old["payload"]["project"].as_object_mut();
    let own = project.expect("a project").remove("signatures");
    assert_eq!(own, Some(json!([])));
    old["version"] = json!(48);
    let read = opened(&old).expect("a file of version 48");
    assert_eq!(read.project(), opened(&plain).expect("open").project());

    let refused = |file: &Value, what: &str| {
        let error = opened(file).expect_err(what);
        assert!(error.contains("signature changes"), "{what}: {error}");
    };
    let sample = sample();
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = old.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        refused(&file, &at);
    }
    let mut file = old.clone();
    file["payload"]["project"]["signatures"] = json!([]);
    refused(&file, "an empty list");
}

/// 版 49 のファイルには、並びがいつもある。
#[test]
fn a_file_without_its_list_is_refused() {
    let mut file = written(&[]);
    let project = file["payload"]["project"].as_object_mut();
    project.expect("a project").remove("signatures");
    let error = opened(&file).expect_err("no list");
    assert!(error.contains("signatures"), "{error}");
}

/// 断るときは、どれが悪いかを言う。
#[test]
fn a_refused_list_says_what_is_wrong() {
    let good = written(&[set(4.0, 3), set(7.0, 5)]);
    opened(&good).expect("open");
    let list = |file: &Value| file["payload"]["project"]["signatures"].clone();
    let one = list(&good)[0].clone();
    let two = list(&good)[1].clone();
    let with = |list: Value| {
        let mut file = written(&[]);
        file["payload"]["project"]["signatures"] = list;
        opened(&file).expect_err("refused")
    };
    for (list, wanted) in [
        (json!([two, one]), "signature change 2 does not start after"),
        (json!([one, one]), "signature change 2 does not start after"),
        (
            json!([{"at": 0, "signature": one["signature"]}]),
            "time-signature-set",
        ),
        (
            json!([{"at": u64::MAX, "signature": one["signature"]}]),
            "1000000 beats",
        ),
        (
            json!([{"at": one["at"], "signature": {"numerator": 3, "denominator": 5}}]),
            "power of two",
        ),
    ] {
        let error = with(list);
        assert!(error.contains(wanted), "{error:?} lacks {wanted:?}");
    }
    let step = one["at"].as_u64().expect("ticks");
    let many = (1..=MAX_SIGNATURE_CHANGES as u64 + 1)
        .map(|at| json!({"at": at * step, "signature": one["signature"]}));
    let error = with(many.collect());
    assert!(error.contains("at most"), "{error}");
}

/// 履歴の中の並びも、同じ決まりで断る。
#[test]
fn a_bad_list_in_the_history_is_refused() {
    let mut file = written(&[set(4.0, 3), set(7.0, 5)]);
    let turned = |value: &mut Value| value.as_array_mut().expect("a list").reverse();
    let changes = "/payload/history/undo/1/changes/0";
    let kind = file.pointer(changes).expect("the change")["type"].clone();
    assert_eq!(kind, "signatures");
    turned(
        file.pointer_mut(&format!("{changes}/after"))
            .expect("a list"),
    );
    turned(&mut file["payload"]["project"]["signatures"]);
    // いまの状態だけを直しても、履歴が合わない。
    opened(&file).expect_err("both are out of order");
    turned(&mut file["payload"]["project"]["signatures"]);
    opened(&file).expect_err("the history is out of order");
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// どんな並びも、置ける形 (頭より先、始まる順、同じところに 2 つない、曲の終わりまで、拍子として正しい) のときだけ開き、
    /// そのまま保存できる。
    #[test]
    fn a_random_list_opens_only_when_commands_could_have_made_it(
        mut list in prop::collection::vec(
            (
                prop_oneof![1 => Just(0_u64), 12 => 1..40_u64, 1 => Just(1_000_000), 1 => Just(1_000_001)],
                prop_oneof![1 => Just(0_u8), 12 => 1..65_u8, 1 => Just(65)],
                prop_oneof![1 => Just(0_u8), 1 => Just(3), 1 => Just(128), 20 => prop::sample::select(&[1_u8, 2, 4, 8, 16, 32, 64][..])],
            ),
            0..5,
        ),
        sorted in any::<bool>(),
    ) {
        if sorted {
            list.sort_unstable();
            list.dedup_by_key(|own| own.0);
        }
        let beat = aoto_core::Beats::from_f64(1.0).expect("a beat").ticks();
        let good = list.iter().all(|(at, numerator, denominator)| {
            (1..=1_000_000).contains(at)
                && (1..=64).contains(numerator)
                && [1, 2, 4, 8, 16, 32, 64].contains(denominator)
        }) && list.windows(2).all(|pair| pair[0].0 < pair[1].0);
        let mut file = written(&[]);
        file["payload"]["project"]["signatures"] = list
            .iter()
            .map(|(at, numerator, denominator)| json!({
                "at": at * beat,
                "signature": {"numerator": numerator, "denominator": denominator},
            }))
            .collect();
        let read = opened(&file);
        prop_assert_eq!(read.is_ok(), good, "{:?}: {:?}", list, read.err());
        if let Ok(session) = read {
            let again: Value = serde_json::from_str(&encode(&session).expect("save")).expect("json");
            prop_assert_eq!(&again["payload"], &file["payload"]);
        }
    }
}
