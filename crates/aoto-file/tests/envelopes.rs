//! 版 22 (クリップのエンベロープ) と、その前の版のファイルの関係。壊れたエンベロープを、場所つきで断ること。

#![cfg(test)]

use aoto_core::{Command, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

const SAMPLE: &str = include_str!("fixtures/v22-envelopes.aoto");

/// ファイルの壊し方。
type Damage = Box<dyn Fn(&mut Value)>;

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("json")
}

fn refusal(file: &Value) -> String {
    let read = decode(&file.to_string()).map_err(|error| error.to_string());
    let checked = read.and_then(|session| validate(&session).map_err(|error| error.to_string()));
    checked.expect_err("refused")
}

/// 版 21 の見本は、どれも、版の番号のほかは何も変わらずに版 22 になる。
#[test]
fn a_version_21_file_is_a_version_22_file_as_it_is() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("fixtures") {
        let path = entry.expect("entry").path();
        let name = path.file_name().and_then(|name| name.to_str());
        let Some(name) = name.and_then(|name| name.strip_prefix("v21-")) else {
            continue;
        };
        let old = std::fs::read_to_string(&path).expect("old");
        let new = std::fs::read_to_string(format!("{dir}/v22-{name}")).expect("new");
        assert_eq!(old.replacen("\"version\":21", "\"version\":22", 1), new);
        let (old, new) = (decode(&old).expect("21"), decode(&new).expect("22"));
        assert_eq!(old, new, "{name}");
        seen += 1;
    }
    assert_eq!(seen, 18);
}

#[test]
fn the_history_of_envelopes_walks_the_same_way_after_the_file() {
    let mut kept = decode(SAMPLE).expect("decode");
    validate(&kept).expect("valid");
    let again = |session: &Session| {
        let read = decode(&encode(session).expect("encode")).expect("decode");
        validate(&read).expect("valid");
        read
    };
    let mut read = again(&kept);
    let mut steps = 0;
    for step in [Command::Undo, Command::Redo] {
        while kept.dispatch(&step).is_ok() {
            read.dispatch(&step).expect("from the file");
            read = again(&read);
            assert_eq!(kept.project(), read.project());
            steps += 1;
        }
    }
    assert!(steps > 40, "{steps}");
}

/// 版 21 と書いてあるのに、エンベロープがあるファイルは断る。いまのクリップにあっても、履歴の中にだけあっても。
#[test]
fn a_version_21_file_with_envelopes_is_refused_wherever_they_are() {
    let mut file = json_of(SAMPLE);
    file["version"] = json!(21);
    let error = refusal(&file);
    assert!(
        error.contains("/project/tracks/0/clips/0/envelopes"),
        "{error}"
    );

    let holds = |change: &Value| change.to_string().contains("\"envelope");
    let mut kinds = std::collections::BTreeSet::new();
    let entries = ["undo", "redo"].map(|side| file["payload"]["history"][side].clone());
    let entries = entries
        .iter()
        .flat_map(|own| own.as_array().expect("entries"));
    for change in entries.flat_map(|own| own["changes"].as_array().expect("changes")) {
        if !holds(change) {
            continue;
        }
        kinds.insert(change["type"].as_str().expect("type").to_owned());
        for side in ["undo", "redo"] {
            let mut old = json_of(include_str!("fixtures/v21-history.aoto"));
            old["payload"]["history"][side][0]["changes"][0] = change.clone();
            let error = refusal(&old);
            let at = format!("/history/{side}/0/changes/0");
            assert!(error.contains(&at), "{error}");
        }
    }
    let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
    assert_eq!(kinds, ["envelope", "slot", "track_removed"]);
}

/// 手で書き換えた (壊れた) エンベロープは、読み込みの検査が断る。
#[test]
fn a_broken_envelope_is_refused() {
    let file = json_of(SAMPLE);
    let clip = "/payload/project/tracks/0/clips/0";
    let sound = file
        .pointer(&format!("{clip}/envelopes"))
        .expect("envelopes");
    let number = |target: &str| {
        let own = sound.as_array().expect("list").iter();
        let own = own
            .clone()
            .position(|own| own["target"].to_string().contains(target));
        own.expect("an envelope for it")
    };
    let cutoff = number("cutoff_hz");
    let broken: Vec<(&str, Damage)> = vec![
        (
            "must be between 20 and 20000",
            Box::new(move |list| {
                list[cutoff]["points"][0]["value"] = json!(5.0);
            }),
        ),
        (
            "must be between beat 0 and 1024",
            Box::new(move |list| {
                list[cutoff]["points"][0]["beat"] = json!(-1.0);
            }),
        ),
        (
            "in order",
            Box::new(move |list| {
                let first = list[cutoff]["points"][0].clone();
                list[cutoff]["points"]
                    .as_array_mut()
                    .expect("points")
                    .insert(1, first);
            }),
        ),
        (
            "at least one point",
            Box::new(move |list| list[cutoff]["points"] = json!([])),
        ),
        (
            "two envelopes",
            Box::new(move |list| {
                let twice = list[cutoff].clone();
                list.as_array_mut().expect("list").insert(cutoff, twice);
            }),
        ),
        (
            "not in their order",
            Box::new(|list| list.as_array_mut().expect("list").reverse()),
        ),
        (
            "nothing to move on this track",
            Box::new(move |list| {
                list[cutoff]["target"]["device"] = json!(1);
            }),
        ),
        (
            "steps",
            Box::new({
                let filter = number("\"filter\"");
                move |list| list[filter]["points"][0]["shape"] = json!("linear")
            }),
        ),
    ];
    for (what, edit) in broken {
        let mut own = file.clone();
        // 履歴は、いまの状態からたどれないと断られる。エンベロープの検査だけを見る。
        own["payload"]["history"]["undo"] = json!([]);
        own["payload"]["history"]["redo"] = json!([]);
        validate(&decode(&own.to_string()).expect("decode")).expect("valid");
        edit(
            own.pointer_mut(&format!("{clip}/envelopes"))
                .expect("envelopes"),
        );
        let error = refusal(&own);
        assert!(error.contains(what), "{what}: {error}");
    }
    // 知らない項目も。
    let mut own = file.clone();
    own.pointer_mut(&format!("{clip}/envelopes/0"))
        .expect("envelope")["curve"] = json!(1);
    assert!(refusal(&own).contains("curve"));
}
