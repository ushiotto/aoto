//! キーの割り当て: 一覧のどの行も、画面と同じだけ CLI で替えられる。

use super::*;
use aoto_file::KeyHome;
use serde_json::{json, Value};

/// `aoto keys` の言う「替えられる操作」のどれにも、キーを付け、なくし、既定に戻せる。替えられない操作は、どれも断る。
#[test]
fn every_operation_the_list_names_can_be_given_a_key_lose_it_and_go_back() {
    let dir = temp("every-key");
    let setting = dir.join("keys.json");
    let run = |args: &[&str]| {
        let homes = Homes {
            library: Err("this is a test".to_owned()),
            sounds: Err("this is a test".to_owned()),
            keys: Ok(KeyHome::at(&setting)),
        };
        let cli = Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
            .map_err(|error| error.to_string())?;
        let output = run_in(&cli, &dir.join("no-app.sock"), homes).map_err(|e| e.to_string())?;
        serde_json::from_str::<Value>(&output).map_err(|error| error.to_string())
    };
    let keys_of = |answer: &Value, operation: &str| {
        let rows = answer["operations"].as_array().expect("operations");
        let row = rows.iter().find(|row| row["operation"] == operation);
        row.expect("the operation")["keys"].clone()
    };
    let listed = run(&["keys"]).expect("keys");
    let rows = listed["operations"].as_array().expect("operations");
    let wanted = "cmd+alt+shift+f12";
    let mut changed = 0;
    for row in rows {
        let operation = row["operation"].as_str().expect("a name");
        let given = run(&["keys-set", operation, wanted]);
        if row["fixed"].is_string() {
            given.expect_err("a fixed key");
            continue;
        }
        assert_eq!(keys_of(&given.expect("set"), operation), json!([wanted]));
        let cleared = run(&["keys-clear", operation]).expect("clear");
        assert_eq!(keys_of(&cleared, operation), json!([]), "{operation}");
        let back = run(&["keys-reset", operation]).expect("reset");
        assert_eq!(keys_of(&back, operation), row["default"], "{operation}");
        changed += 1;
    }
    assert!(changed > 100, "{changed}");
}
