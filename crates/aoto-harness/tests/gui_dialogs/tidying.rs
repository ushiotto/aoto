//! 音声ファイルの片づけの台本: 使われていないファイルを調べる・隔離する・戻すと、保存が写せなかったファイル。
//! 日付は、隔離した時刻で決まるので、決まった日に置き換え、画面の時計も、その少しあとに合わせる (`now`)。

use std::path::{Path, PathBuf};

use super::{
    beat, expecting, json, run, sounding_and, step, App, Command, Fate, Identify, Identity, Place,
    Request, Value, NOW, SAMPLE_BUDGET_BYTES,
};

/// 台本に出す、いま隔離した日と、とうに期限の過ぎた日。
const TODAY: &str = "2026-12-24";
const LONG_AGO: &str = "2026-10-01";
/// 画面の時計: 2026-12-26 21:30 (UTC)。
const LOOKED_AT_MS: u64 = 1_798_320_600_000;
/// どのサンプラーも使っていない音の、大きさ (`beat`)。
const SPARE: i32 = 9;

fn unused() -> Request {
    Request::AssetUnused {}
}
fn purge(app: &App) -> Request {
    Request::AssetPurge {
        expected: expecting(&app.view()),
    }
}

/// 使っていない音のファイルを、曲のアセットのフォルダに置く。
fn spare(place: &mut Place, loudness: i32) {
    let bytes = beat(loudness, 48_000);
    let content = Identity::of(&bytes);
    place.sounds.push(content);
    let folder = place.song().with_file_name("night drive.aoto.assets");
    let name = aoto_core::asset_file_name(&content);
    std::fs::write(folder.join(name), bytes).expect("write");
}

/// 隔離のフォルダ `folder` を、[`LONG_AGO`] に隔離したことにする。
fn aged(place: &Place, folder: &str) {
    let dir = place.song().with_file_name("night drive.aoto.assets");
    let old = dir.join(format!("quarantine-{LONG_AGO}"));
    std::fs::rename(dir.join(folder), &old).expect("rename");
    let manifest = std::fs::read_dir(&old)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").path())
        .find(|path| path.extension().is_some_and(|kind| kind == "json"))
        .expect("the manifest");
    let mut text: Value =
        serde_json::from_slice(&std::fs::read(&manifest).expect("read")).expect("json");
    text["quarantined_at"] = json!(format!("{LONG_AGO}T21:30:00Z"));
    text["quarantined_ms"] = json!(1_790_890_200_000_u64);
    std::fs::write(&manifest, text.to_string()).expect("write");
}

/// 曲の画面が、順に送るもの。`old` なら、期限の過ぎた隔離がある。
fn tidying(old: bool, ask: impl FnOnce(&mut Place, &mut App) -> Vec<Value>) -> Value {
    const FILES: [&str; 2] = ["Break 174 bpm (resampled, long take).wav", "kick 909.wav"];
    let choose = Command::TrackSetSample {
        track: 1.into(),
        asset: 2.into(),
    };
    let rename = Command::TrackRename {
        track: 1.into(),
        name: "Break".to_owned(),
    };
    let mut script = sounding_and(
        &FILES,
        &[rename, choose],
        Fate::Kept,
        SAMPLE_BUDGET_BYTES,
        |place, app| {
            if old {
                spare(place, SPARE + 1);
                let request = purge(app);
                let report = run(app, &request).asset_report.expect("a report");
                aged(place, &report.moved_to.expect("a folder"));
            }
            spare(place, SPARE);
            ask(place, app)
        },
    );
    script["now"] = json!(LOOKED_AT_MS);
    dated(script)
}

/// 毎回変わる日付を、[`TODAY`] に置き換える。
fn dated(mut script: Value) -> Value {
    let mut real = Vec::new();
    for step in script["steps"].as_array().into_iter().flatten() {
        let batches = step["view"]["asset_report"]["quarantine"].as_array();
        for at in batches
            .into_iter()
            .flatten()
            .filter_map(|it| it["at"].as_str())
        {
            if !at.starts_with(LONG_AGO) {
                real.push(at.to_owned());
            }
        }
    }
    for at in real {
        let (day, _) = at.split_once('T').expect("a time");
        let text = script
            .to_string()
            .replace(&at, &format!("{TODAY}T21:30:00Z"))
            .replace(&format!("quarantine-{day}"), &format!("quarantine-{TODAY}"));
        script = serde_json::from_str(&text).expect("json");
    }
    script
}

/// 調べて、隔離する。
fn put_away(place: &mut Place, app: &mut App) -> Vec<Value> {
    let looked = step(place, app, &unused());
    let request = purge(app);
    vec![looked, step(place, app, &request)]
}

/// `dir` の下の、名前が `name` のファイル。
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        if path.is_dir() {
            return find(&path, name);
        }
        (entry.file_name() == name).then_some(path)
    })
}

/// まだ保存していない曲に取り込んだ音が、保存する前に、なくなっている。
fn left_behind() -> Value {
    let mut place = Place::new("left-behind");
    let mut app = place.start(NOW);
    let path = place.root.join("kick 909.wav");
    let bytes = beat(1, 48_000);
    let content = Identity::of(&bytes);
    std::fs::write(&path, bytes).expect("write");
    let import = Request::AssetImport {
        path,
        into: None,
        seen: None,
        expected: expecting(&app.view()),
    };
    run(&mut app, &import);
    place.sounds.push(content);
    let kept = find(&place.root, &aoto_core::asset_file_name(&content)).expect("the import");
    std::fs::remove_file(kept).expect("remove");
    let start = app.view();
    let save = Request::Save {
        path: Some(place.song().with_file_name("untitled.aoto")),
        overwrite: None,
        expected: expecting(&start),
    };
    let saved = step(&mut place, &mut app, &save);
    assert!(
        saved["view"]["left_behind"].is_object(),
        "保存が、写せなかったファイルを言っていません: {saved}"
    );
    json!({ "start": place.settle(&super::whole(&start)), "steps": [saved] })
}

pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    vec![
        ("tidying", tidying(false, put_away)),
        ("tidying_due", tidying(true, put_away)),
        ("left_behind", left_behind()),
    ]
}
