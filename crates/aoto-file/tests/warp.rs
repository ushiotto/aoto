//! ワープを持つプロジェクトファイルの形。

#![cfg(test)]

use std::path::Path;

use aoto_core::{Command, Session, Warp, WarpError};
use aoto_file::format::{decode, encode};
use aoto_file::validation::validate;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read_to_string(dir.join(name)).expect("fixture")
}

fn warps(session: &Session) -> Vec<Warp> {
    let clips = session.project().tracks.iter().flat_map(|it| &it.clips);
    let audio = clips.flatten().filter_map(|clip| clip.audio());
    audio.filter_map(|audio| audio.warp.clone()).collect()
}

/// 前の版のファイルは、番号のほかは変わらない。
#[test]
fn a_version_23_file_is_a_version_24_file() {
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
    ];
    for name in names {
        let old = fixture(&format!("v23-{name}.aoto"));
        let new = fixture(&format!("v24-{name}.aoto"));
        let session = decode(&old).expect("23");
        assert_eq!(session, decode(&new).expect("24"), "{name}");
        assert_eq!(warps(&session), []);
        let mut new: Value = serde_json::from_str(&new).expect("json");
        new["version"] = json!(23);
        let old: Value = serde_json::from_str(&old).expect("json");
        assert_eq!(new, old, "{name}");
    }
}

/// 保存しても、履歴の端まで行って戻っても同じ。
#[test]
fn warps_and_their_history_survive_the_file() {
    let mut session = decode(&fixture("v24-warp.aoto")).expect("decode");
    let again = decode(&encode(&session).expect("encode")).expect("decode again");
    assert_eq!(session, again);
    let found = warps(&session);
    assert_eq!(
        found.iter().map(|it| it.enabled).collect::<Vec<_>>(),
        [true, false]
    );
    let markers = found[0].markers.iter();
    let markers: Vec<_> = markers.map(|it| (it.frame, it.beat)).collect();
    assert_eq!(
        markers,
        [(0, 0.0), (48_000, 2.0625), (96_500, 4.125), (192_000, 8.0)]
    );
    let project = session.project().clone();
    let mut steps = 0;
    while session.dispatch(&Command::Undo).is_ok() {
        steps += 1;
    }
    for _ in 0..steps {
        session.dispatch(&Command::Redo).expect("redo");
    }
    assert_eq!(session.project(), &project);
}

/// 前の版の番号なら、ワープがいまのクリップにあっても、履歴だけにあっても断る。
#[test]
fn an_older_number_is_refused_wherever_the_warp_is() {
    let text = fixture("v24-warp.aoto");
    let mut older: Value = serde_json::from_str(&text).expect("json");
    older["version"] = json!(23);
    let refused = |file: &Value| decode(&file.to_string()).expect_err("版 23 にはない形");
    let error = refused(&older).to_string();
    assert!(error.contains("warp"), "{error}");
    for track in older["payload"]["project"]["tracks"]
        .as_array_mut()
        .expect("tracks")
    {
        for clip in track["clips"].as_array_mut().expect("clips") {
            if let Some(audio) = clip.pointer_mut("/audio").and_then(Value::as_object_mut) {
                assert!(audio.remove("warp").is_some());
            }
        }
    }
    let error = refused(&older).to_string();
    assert!(
        error.contains("history") && error.contains("warp"),
        "{error}"
    );
}

/// 決まりに合わないワープは、読み込めない。鳴らすと数でない値になる並びも、いまのクリップにあっても履歴だけにあっても。
#[test]
fn a_broken_map_is_refused() {
    let text = fixture("v24-warp.aoto");
    let file: Value = serde_json::from_str(&text).expect("json");
    let broken = |edit: &dyn Fn(&mut Value)| {
        let mut file = file.clone();
        let warp = file
            .pointer_mut("/payload/project/tracks/1/clips/0/audio/warp")
            .expect("the warp");
        edit(warp);
        decode(&file.to_string()).map_err(|error| error.to_string())
    };
    assert_eq!(validate(&broken(&|_| {}).expect("form")).err(), None);
    let marker = |frame: u64, beat: f64| json!({ "frame": frame, "beat": beat });
    let invalid = |markers: Vec<Value>| {
        broken(&|warp| warp["markers"] = json!(markers)).expect_err("the map is wrong")
    };
    let few = invalid(vec![marker(0, 0.0)]);
    assert!(few.contains(&WarpError::TooFewMarkers.to_string()), "{few}");
    let last = [0, 48_000, 96_500].map(|frame| marker(frame, frame as f64 / 24_000.0));
    let order = invalid([&last[..], &[marker(192_000, 4.0)]].concat());
    assert!(order.contains("must go forward"), "{order}");
    let huge = (0..1_025u32).map(|n| marker(u64::from(n) * 24_000, f64::from(n)));
    let huge = invalid(huge.collect());
    assert!(huge.contains("at most 1024"), "{huge}");
    let far = invalid(vec![marker(0, 0.0), marker(24_000, 1e300)]);
    assert!(far.contains("must be between beat"), "{far}");
    for (frame, beat) in [
        (48_000, 1e-310),
        (48_000, f64::MIN_POSITIVE),
        (48_000, 0.02),
        (1, 1.0),
        (479, 1.0),
        (2_304_001, 1.0),
    ] {
        let steep = invalid(vec![marker(0, 0.0), marker(frame, beat)]);
        assert!(steep.contains("frames apart per beat"), "{steep}");
    }
    for (frame, beat) in [(481, 1.0), (2_304_000, 1.0)] {
        let map = json!([marker(0, 0.0), marker(frame, beat)]);
        let session = broken(&|warp| warp["markers"] = map.clone()).expect("fine");
        assert!(warps(&session)[0].frame_at(0.5).is_finite());
    }
    // 同じ値を、履歴の中まで。
    assert!(decode(&text.replace("2.0625", "1e-310")).is_err());
    let mut past = file.clone();
    let history = past["payload"]["history"].to_string();
    past["payload"]["history"] =
        serde_json::from_str(&history.replace("2.0625", "1e-310")).expect("json");
    assert_ne!(past, file);
    assert!(decode(&past.to_string()).is_err());
    for edit in [
        &(|warp: &mut Value| warp["mode"] = json!("tones")) as &dyn Fn(&mut Value),
        &|warp| warp["markers"][0]["bend"] = json!(1),
        &|warp| warp["quality"] = json!(1),
    ] {
        assert!(broken(edit).is_err());
    }
}
