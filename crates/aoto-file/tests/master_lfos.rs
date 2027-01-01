//! マスターの LFO のあるプロジェクトファイルの形 (#351)。LFO の決まりは `lfos.rs` と同じで、ここで見るのは、版と、マスターにないもの。

#![cfg(test)]

mod common;

use aoto_cases::stored::{files, fixture};

use aoto_core::{Command, Host, Session};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

const LFOS: &str = "/payload/project/master/lfos";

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
    serde_json::from_str(&fixture("v44-swaying.aoto")).expect("json")
}

/// 履歴のない、`file` の写し。
fn without_history(file: &Value) -> Value {
    let mut bare = file.clone();
    for side in ["undo", "redo"] {
        bare["payload"]["history"][side] = json!([]);
    }
    bare
}

/// 版 43 のどの見本も、番号のほかは変わらずに開く: マスターの LFO のない文書に、新しい項目は現れない。
#[test]
fn files_of_version_43_only_change_their_number() {
    let mut seen = 0;
    for name in files() {
        if !name.starts_with("v43-") {
            continue;
        }
        let old = fixture(&name);
        let saved = encode(&decode(&old).expect("an old file")).expect("save");
        let now = format!("\"version\":{}", aoto_file::CURRENT_VERSION);
        let old = old.replacen("\"version\":43", &now, 1);
        let [saved, old] = [saved, old].map(|own| common::without_synths(&own));
        assert_eq!(saved.trim_end(), old.trim_end(), "{name}");
        seen += 1;
    }
    assert!(seen > 30, "{seen}");
}

/// マスターの LFO が、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 43 とは名乗れない。トラックの LFO だけなら、名乗れる。
#[test]
fn an_lfo_on_the_master_needs_version_44() {
    let refused = |mut file: Value, at: &str| {
        file["version"] = json!(43);
        let error = opens(&file).expect_err("refused");
        assert!(error.contains(at), "{error}");
    };
    let sample = sample();
    refused(without_history(&sample), "/project/master/lfos");

    let mut undone = opens(&sample).expect("open");
    while undone.dispatch(&Command::Undo).is_ok() {}
    let file = json_of(&undone);
    assert_eq!(file.pointer(LFOS), None);
    refused(file, "/history/redo/");

    let mut cleared = opens(&without_history(&sample)).expect("open");
    while !cleared.project().master.lfos.is_empty() {
        let remove = Command::LfoRemove {
            track: Host::Master,
            lfo: 1.into(),
        };
        cleared.dispatch(&remove).expect("remove");
    }
    let file = json_of(&cleared);
    refused(file.clone(), "/history/undo/");
    // 版 47 から 49 で足した項目は、外す。
    let bare = without_history(&file)
        .to_string()
        .replace(",\"off\":false", "")
        .replace(",\"table\":null", "")
        .replace(",\"signatures\":[]", "")
        .replace(",\"tempos\":[]", "");
    let mut bare: Value = serde_json::from_str(&bare).expect("json");
    assert!(bare.pointer("/payload/project/tracks/0/lfos").is_some());
    bare["version"] = json!(43);
    opens(&bare).expect("LFOs of tracks alone");
}

/// マスターにない先と、デバイスのない先、多すぎる LFO は断る。
#[test]
fn an_lfo_that_moves_nothing_of_the_master_is_refused() {
    let sample = without_history(&sample());
    opens(&sample).expect("open");
    for target in [
        json!({"type": "track_mix", "param": "pan"}),
        json!({"type": "send_level", "to": 1}),
        json!({"type": "device_param", "device": 9999, "param": "gain_db"}),
    ] {
        let mut file = sample.clone();
        file.pointer_mut(LFOS).expect("the LFOs")[0]["targets"] =
            json!([{"target": target, "depth": 0.5}]);
        let error = opens(&file).expect_err("refused");
        assert!(error.contains("master: LFO 1"), "{error}");
    }
    // トラックの LFO と同じ ID は、持てない。
    let mut file = sample.clone();
    let taken = file.pointer("/payload/project/tracks/0/lfos/0/id").cloned();
    file.pointer_mut(LFOS).expect("the LFOs")[0]["id"] = taken.expect("the LFO of the track");
    let error = opens(&file).expect_err("refused");
    assert!(error.contains("is used more than once"), "{error}");
    let mut file = sample.clone();
    let lfos = file.pointer_mut(LFOS).expect("the LFOs");
    let own = lfos[0].clone();
    *lfos = (0..=aoto_core::MAX_LFOS_PER_TRACK)
        .map(|_| own.clone())
        .collect();
    let error = opens(&file).expect_err("refused");
    assert!(error.contains("LFO"), "{error}");
}
