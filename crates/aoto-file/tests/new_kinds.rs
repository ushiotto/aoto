//! デバイスの種類が増えた版 (8: EQ とサチュレーター、14: ディレイとリバーブ、15: コンプレッサーとリミッター、
//! 20: スケールとコードとアルペジエーター、26: コーラス) と、その前の版のファイルの関係。

#![cfg(test)]

use aoto_file::format::decode;
use serde_json::{json, Value};

const V7: &str = include_str!("fixtures/v7-history.aoto");
const V8: &str = include_str!("fixtures/v8-devices.aoto");
const V13: &str = include_str!("fixtures/v13-history.aoto");
const V14: &str = include_str!("fixtures/v14-echoes.aoto");
const V15: &str = include_str!("fixtures/v15-dynamics.aoto");
const V20: &str = include_str!("fixtures/v20-notes.aoto");
const V26: &str = include_str!("fixtures/v26-chorus.aoto");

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

/// 版 7 のファイルは、版の番号のほかは何も変わらずに版 8 になる。
#[test]
fn a_version_7_file_is_a_version_8_file_as_it_is() {
    let mut relabelled = json_of(V7);
    relabelled["version"] = json!(8);
    assert_eq!(
        decode(V7).expect("version 7"),
        decode(&relabelled.to_string()).expect("version 8")
    );
}

/// 版 13 の見本も (サンプラーを使うものも)、版の番号のほかは何も変わらずに版 14 になる。
#[test]
fn a_version_13_file_is_a_version_14_file_as_it_is() {
    for (old, new) in [
        (V13, include_str!("fixtures/v14-history.aoto")),
        (
            include_str!("fixtures/v13-sampler.aoto"),
            include_str!("fixtures/v14-sampler.aoto"),
        ),
        (
            include_str!("fixtures/v13-routing.aoto"),
            include_str!("fixtures/v14-routing.aoto"),
        ),
        (
            include_str!("fixtures/v13-follow.aoto"),
            include_str!("fixtures/v14-follow.aoto"),
        ),
    ] {
        assert_eq!(old.replacen("\"version\":13", "\"version\":14", 1), new);
        assert_eq!(
            decode(old).expect("version 13"),
            decode(new).expect("version 14")
        );
    }
}

/// 版 14 の見本も (ディレイとリバーブを使うものも)、版の番号のほかは何も変わらずに版 15 になる。
#[test]
fn a_version_14_file_is_a_version_15_file_as_it_is() {
    for (old, new) in [
        (V14, include_str!("fixtures/v15-echoes.aoto")),
        (
            include_str!("fixtures/v14-history.aoto"),
            include_str!("fixtures/v15-history.aoto"),
        ),
        (
            include_str!("fixtures/v14-sampler.aoto"),
            include_str!("fixtures/v15-sampler.aoto"),
        ),
        (
            include_str!("fixtures/v14-routing.aoto"),
            include_str!("fixtures/v15-routing.aoto"),
        ),
    ] {
        assert_eq!(old.replacen("\"version\":14", "\"version\":15", 1), new);
        assert_eq!(
            decode(old).expect("version 14"),
            decode(new).expect("version 15")
        );
    }
}

/// 版 19 の見本も (割り当てやオーディオクリップを使うものも)、版の番号のほかは何も変わらずに版 20 になる。
#[test]
fn a_version_19_file_is_a_version_20_file_as_it_is() {
    for (old, new) in [
        (
            include_str!("fixtures/v19-history.aoto"),
            include_str!("fixtures/v20-history.aoto"),
        ),
        (
            include_str!("fixtures/v19-clips.aoto"),
            include_str!("fixtures/v20-clips.aoto"),
        ),
        (
            include_str!("fixtures/v19-mapping.aoto"),
            include_str!("fixtures/v20-mapping.aoto"),
        ),
        (
            include_str!("fixtures/v19-routing.aoto"),
            include_str!("fixtures/v20-routing.aoto"),
        ),
        (
            include_str!("fixtures/v19-master.aoto"),
            include_str!("fixtures/v20-master.aoto"),
        ),
    ] {
        assert_eq!(old.replacen("\"version\":19", "\"version\":20", 1), new);
        assert_eq!(
            decode(old).expect("version 18"),
            decode(new).expect("version 20")
        );
    }
}

/// 版 25 の見本も (LFO やワープを使うものも)、版の番号のほかは何も変わらずに版 26 になる。
#[test]
fn a_version_25_file_is_a_version_26_file_as_it_is() {
    for (old, new) in [
        (
            include_str!("fixtures/v25-history.aoto"),
            include_str!("fixtures/v26-history.aoto"),
        ),
        (
            include_str!("fixtures/v25-lfo.aoto"),
            include_str!("fixtures/v26-lfo.aoto"),
        ),
        (
            include_str!("fixtures/v25-warp.aoto"),
            include_str!("fixtures/v26-warp.aoto"),
        ),
        (
            include_str!("fixtures/v25-echoes.aoto"),
            include_str!("fixtures/v26-echoes.aoto"),
        ),
        (
            include_str!("fixtures/v25-master.aoto"),
            include_str!("fixtures/v26-master.aoto"),
        ),
    ] {
        assert_eq!(old.replacen("\"version\":25", "\"version\":26", 1), new);
        assert_eq!(
            decode(old).expect("version 25"),
            decode(new).expect("version 26")
        );
    }
}

/// ノートのデバイスが音源のあとにある・音源より前にエフェクトがある・リターンかマスターにあるファイルは、断る。
#[test]
fn a_file_whose_chain_is_out_of_order_is_refused() {
    // ファイルを開くときと同じ 2 段: 読んで、検査する。
    let open = |file: &Value| {
        let session = decode(&file.to_string()).expect("the shape is right");
        aoto_file::validation::validate(&session).map_err(|error| error.to_string())
    };
    let refused = |edit: &dyn Fn(&mut Value)| {
        let mut file = json_of(V20);
        edit(&mut file["payload"]["project"]["tracks"][0]["devices"]);
        open(&file).expect_err("chain")
    };
    let move_to = |from: usize, to: usize| {
        move |devices: &mut Value| {
            let devices = devices.as_array_mut().expect("devices");
            let device = devices.remove(from);
            devices.insert(to, device);
        }
    };
    open(&json_of(V20)).expect("the sample itself");
    // 音源は 4 番め (スケール・コード・アルペジエーターのあと)。
    for (from, to) in [(0, 3), (2, 7), (4, 3), (7, 0)] {
        let error = refused(&move_to(from, to));
        assert!(
            error.contains("note devices, then the instrument"),
            "{error}"
        );
    }

    // 音源のないリターンには、ノートのデバイスの場所もない。
    let mut file = json_of(include_str!("fixtures/v20-routing.aoto"));
    let mut chord = json_of(V20)["payload"]["project"]["tracks"][0]["devices"][0].clone();
    chord["id"] = file["payload"]["next_id"].clone();
    file["payload"]["next_id"] = json!(chord["id"].as_u64().expect("next_id") + 1);
    let tracks = file["payload"]["project"]["tracks"].as_array_mut();
    let returns = tracks.expect("tracks").iter_mut();
    let mut returns = returns.filter(|track| track["role"] == "return");
    let own = &mut returns.next().expect("a return")["devices"];
    own.as_array_mut().expect("devices").insert(0, chord);
    let error = open(&file).expect_err("return");
    assert!(error.contains("no place for a note device"), "{error}");

    // マスターにも。
    let mut file = json_of(include_str!("fixtures/v20-master.aoto"));
    let mut chord = json_of(V20)["payload"]["project"]["tracks"][0]["devices"][0].clone();
    chord["id"] = file["payload"]["next_id"].clone();
    file["payload"]["next_id"] = json!(chord["id"].as_u64().expect("next_id") + 1);
    let own = &mut file["payload"]["project"]["master"]["devices"];
    own.as_array_mut().expect("devices").insert(0, chord);
    let error = open(&file).expect_err("the master");
    assert!(error.contains("no place for a note device"), "{error}");
}

/// 鍵は、いまのチェーンにも、履歴の書き換え (付ける・替える・外す・トラックを消して外れる) にもあり、読み書きで残る。
#[test]
fn the_keys_of_the_compressors_survive_the_file() {
    let file = json_of(V15);
    let changes = |side: &str| count(&file["payload"]["history"][side], "type", "key");
    assert!(changes("undo") >= 3 && changes("redo") >= 1);
    let session = decode(V15).expect("version 15");
    let tracks = &session.project().tracks;
    let keys = tracks.iter().flat_map(|track| &track.devices);
    let keys: Vec<_> = keys.filter_map(|device| device.settings.key()).collect();
    assert_eq!(keys, [tracks[1].id, tracks[2].id]);
}

/// 前の版の番号が書いてあるのに、新しい種類のデバイスを持つファイルは断る。いまのチェーンにあっても、
/// 履歴の中 (足した・消したデバイス、足した・消したトラック) にだけあっても。
#[test]
fn a_file_labelled_with_an_older_version_that_holds_a_new_kind_is_refused_wherever_it_is() {
    refused_wherever_it_is(V8, V7, 7, ["eq", "saturator"]);
    refused_wherever_it_is(V14, V13, 13, ["delay", "reverb"]);
    let before = include_str!("fixtures/v14-history.aoto");
    refused_wherever_it_is(V15, before, 14, ["compressor", "limiter"]);
    let before = include_str!("fixtures/v19-history.aoto");
    refused_wherever_it_is(V20, before, 19, ["scale", "chord", "arpeggiator"]);
    let before = include_str!("fixtures/v25-history.aoto");
    refused_wherever_it_is(V26, before, 25, ["chorus"]);
}

/// `sample` は `kinds` を持つ見本、`before` は版 `version` の見本。
fn refused_wherever_it_is<const N: usize>(
    sample: &str,
    before: &str,
    version: u32,
    kinds: [&str; N],
) {
    decode(sample).expect("the sample itself");
    let mut file = json_of(sample);
    file["version"] = json!(version);
    let error = decode(&file.to_string()).expect_err("chain").to_string();
    assert!(error.contains("/project/tracks/0/devices/"), "{error}");
    assert!(
        error.contains("which that version does not have"),
        "{error}"
    );

    // マスターだけにある。
    let device = file["payload"]["project"]["tracks"][0]["devices"]
        .as_array()
        .and_then(|devices| {
            let mut new = devices.iter();
            new.find(|device| kinds.iter().any(|kind| device["kind"] == *kind))
        });
    let mut file_with_master = json_of(before);
    let mut devices = file_with_master["payload"]["project"]["tracks"][0]["devices"].clone();
    devices[0] = device.expect("a new kind").clone();
    file_with_master["payload"]["project"]["master"]["devices"] = json!([devices[0]]);
    let error = decode(&file_with_master.to_string())
        .expect_err("master")
        .to_string();
    // マスターのチェーンがまだない版では、項目そのものが断られる。
    assert!(error.contains("/project/master/devices"), "{error}");

    // 前の版のファイルの履歴に、1 つずつ入れる。
    let mut holding = Vec::new();
    for side in ["undo", "redo"] {
        for entry in file["payload"]["history"][side].as_array().expect(side) {
            for change in entry["changes"].as_array().expect("changes") {
                if kinds.iter().any(|kind| count(change, "kind", kind) > 0) {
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
            let mut file = json_of(before);
            file["payload"]["history"][side][0]["changes"][0] = change.clone();
            let error = decode(&file.to_string()).expect_err("history").to_string();
            let at = format!("/history/{side}/0/changes/0/value");
            assert!(error.contains(&at), "{error}");
        }
    }
}
