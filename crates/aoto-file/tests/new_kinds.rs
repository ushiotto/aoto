//! 版 7 で増えたデバイスの種類 (EQ とサチュレーター) と、版 6 のファイルの関係。

#![cfg(test)]

use aoto_file::format::decode;
use serde_json::{json, Value};

const V6: &str = include_str!("fixtures/v6-history.aoto");
const V7: &str = include_str!("fixtures/v7-devices.aoto");

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("json")
}

/// `value` の中の、`key` が `name` のものを数える。
fn count(value: &Value, key: &str, name: &str) -> usize {
    match value {
        Value::Object(fields) => {
            let own = usize::from(fields.get(key).is_some_and(|x| x == name));
            own + fields.values().map(|x| count(x, key, name)).sum::<usize>()
        }
        Value::Array(items) => items.iter().map(|x| count(x, key, name)).sum(),
        _ => 0,
    }
}

/// 版 6 のファイルは、版の番号のほかは何も変わらずに版 7 になる。
#[test]
fn a_version_6_file_is_a_version_7_file_as_it_is() {
    let mut relabelled = json_of(V6);
    relabelled["version"] = json!(7);
    assert_eq!(
        decode(V6).expect("version 6"),
        decode(&relabelled.to_string()).expect("version 7")
    );
}

/// 版 6 と書いてあるのに、新しい種類のデバイスを持つファイルは断る。いまのチェーンにあっても、
/// 履歴の中 (足した・消したデバイス、足した・消したトラック) にだけあっても。
#[test]
fn a_file_labelled_version_6_that_holds_a_new_kind_of_device_is_refused_wherever_it_is() {
    decode(V7).expect("the sample itself");
    let mut file = json_of(V7);
    file["version"] = json!(6);
    let error = decode(&file.to_string()).expect_err("chain").to_string();
    assert!(error.contains("/project/tracks/0/devices/"), "{error}");
    assert!(
        error.contains("which that version does not have"),
        "{error}"
    );

    // 版 6 のファイルの履歴に、1 つずつ入れる。
    let mut holding = Vec::new();
    for side in ["undo", "redo"] {
        for entry in file["payload"]["history"][side].as_array().expect(side) {
            for change in entry["changes"].as_array().expect("changes") {
                if ["eq", "saturator"]
                    .iter()
                    .any(|kind| count(change, "kind", kind) > 0)
                {
                    holding.push(change.clone());
                }
            }
        }
    }
    let of = |kind: &str| {
        holding
            .iter()
            .filter(|change| change["type"] == kind)
            .count()
    };
    assert!(of("device_added") > 0 && of("device_removed") > 0 && of("track_removed") > 0);
    for change in holding {
        for side in ["undo", "redo"] {
            let mut file = json_of(V6);
            file["payload"]["history"][side][0]["changes"][0] = change.clone();
            let error = decode(&file.to_string()).expect_err("history").to_string();
            let at = format!("/history/{side}/0/changes/0/value");
            assert!(error.contains(&at), "{error}");
        }
    }
}
