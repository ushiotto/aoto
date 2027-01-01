//! 音声ファイルから作った表を選んだウェーブテーブルの、プロジェクトファイルの形 (版 48) と、プリセットの形 (版 8)。

#![cfg(test)]

use aoto_cases::stored::fixture;
use aoto_core::{
    AssetSlot, AssetSource, Command, DeviceKind, DeviceSettings, Identity, Instrument, ParamId,
    Session, WaveTable,
};
use aoto_file::format::{decode, encode};
use aoto_file::presets::{self, Preset, PresetDevice};
use serde_json::{json, Value};

fn sample() -> Value {
    serde_json::from_str(&fixture("v48-own_table.aoto")).expect("json")
}

fn source(digest: u8, frames: u64) -> AssetSource {
    AssetSource {
        name: "table.wav".to_owned(),
        content: Identity::from_digest(1 << 20, [digest; 32]),
        channels: 1,
        sample_rate: 44_100,
        frames,
    }
}

/// 見本を開くと、表にする音も、サンプラーの音も、選んだまま。
#[test]
fn the_sample_opens_with_its_tables() {
    let session = decode(&sample().to_string()).expect("open");
    let tables: Vec<_> = (session.project().tracks.iter())
        .map(|track| {
            let settings = track.source().expect("a source").settings;
            let own = |slot| settings.asset(slot).is_some();
            let kinds = (track.instrument(), settings.get(ParamId::WtTable));
            (own(AssetSlot::Table), own(AssetSlot::Sample), kinds)
        })
        .collect();
    let heard = (Instrument::Wavetable, Some(WaveTable::Own.into()));
    assert_eq!(
        tables,
        [
            (true, true, heard),
            (true, true, heard),
            (false, false, heard)
        ]
    );
}

/// どの場所のアセットも、保存して開いても、選んだまま。取り消してから保存しても、やり直せる。
#[test]
fn every_slot_survives_saving_and_opening() {
    for slot in AssetSlot::ALL {
        let mut session = Session::default();
        let choose = match slot {
            AssetSlot::Sample => Command::TrackSetSample {
                track: 1.into(),
                asset: 1.into(),
            },
            AssetSlot::Table => Command::TrackSetTable {
                track: 1.into(),
                asset: 1.into(),
            },
        };
        for command in [
            Command::TrackAdd {
                name: "T".to_owned(),
            },
            Command::AssetAdd {
                source: Box::new(source(1, 4_096)),
            },
            choose,
        ] {
            session.dispatch(&command).expect("command");
        }
        let opened = |session: &Session| decode(&encode(session).expect("save")).expect("open");
        assert_eq!(opened(&session).project(), session.project(), "{slot:?}");
        let chosen = session.project().clone();
        session.dispatch(&Command::Undo).expect("undo");
        let mut back = opened(&session);
        back.dispatch(&Command::Redo).expect("redo");
        assert_eq!(*back.project(), chosen, "{slot:?}");
    }
}

/// 表も、それを選んだことも、いまの状態・Undo・Redo のどれか 1 つにだけあっても、版 47 とは名乗れない。
#[test]
fn an_older_version_has_no_table_of_its_own() {
    let mut plain = Session::default();
    let track = Command::TrackAdd {
        name: "own".to_owned(),
    };
    plain.dispatch(&track).expect("a track");
    let written = encode(&plain).expect("save");
    let mut old: Value = serde_json::from_str(
        &written
            .replace(",\"table\":null", "")
            .replace(",\"signatures\":[]", "")
            .replace(",\"tempos\":[]", ""),
    )
    .expect("json");
    old["version"] = json!(47);
    assert_eq!(
        decode(&old.to_string())
            .expect("a file of version 47")
            .project(),
        plain.project()
    );

    let refused = |file: &Value, what: &str| {
        let error = decode(&file.to_string()).expect_err(what).to_string();
        assert!(
            error.contains("wavetable made from a file"),
            "{what}: {error}"
        );
    };
    let sample = sample();
    for at in ["project", "history/undo", "history/redo"] {
        let at = format!("/payload/{at}");
        let mut file = old.clone();
        *file.pointer_mut(&at).expect("a place") = sample.pointer(&at).expect("a part").clone();
        refused(&file, &at);
    }
    let device = "/payload/project/tracks/0/devices/0";
    for (key, value) in [("wt_table", json!("own")), ("table", json!(null))] {
        let mut file = old.clone();
        file.pointer_mut(device).expect("a device")[key] = value;
        refused(&file, key);
    }
}

/// 読んで、中身の決まりまで確かめる (アプリや CLI が開くときと同じ)。
fn opened(file: &Value) -> Result<(), String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    aoto_file::validation::validate(&session).map_err(|error| error.to_string())
}

/// 長さの合わない音が表になっているファイルは、開かない。
#[test]
fn a_file_whose_table_has_a_wrong_length_is_refused() {
    let mut file = sample();
    for side in ["undo", "redo"] {
        file["payload"]["history"][side] = json!([]);
    }
    opened(&file).expect("the sample without its history");
    file["payload"]["project"]["assets"][1]["source"]["frames"] = json!(601);
    opened(&file).expect("another single cycle");
    file["payload"]["project"]["assets"][1]["source"]["channels"] = json!(1);
    file["payload"]["project"]["assets"][1]["source"]["frames"] = json!(15);
    let error = opened(&file).expect_err("too short");
    assert!(error.contains("15 frames"), "{error}");
}

fn synth(table: WaveTable, sound: Option<AssetSource>) -> PresetDevice {
    let mut settings = DeviceSettings::default_of(DeviceKind::Instrument);
    for (param, value) in [
        (ParamId::Instrument, Instrument::Wavetable.into()),
        (ParamId::WtTable, table.into()),
    ] {
        settings.set(param, value).expect("a value");
    }
    PresetDevice {
        bypassed: false,
        settings,
        sound: None,
        table: sound,
        key_left_out: false,
        pads: Vec::new(),
    }
}

/// `own` を選んだプリセットだけが版 8。ほかは、前の版のまま、前と同じ形。
#[test]
fn only_a_preset_with_its_own_table_needs_the_new_version() {
    let written = |device: PresetDevice| {
        let text = presets::encode(&Preset::Device(Box::new(device)));
        serde_json::from_str::<Value>(&text).expect("json")
    };
    let read = |file: &Value| presets::decode(&file.to_string());
    let plain = written(synth(WaveTable::Comb, None));
    assert_eq!(plain["version"], 2);
    assert!(!plain.to_string().contains("\"table\""), "{plain}");

    for sound in [None, Some(source(1, 4_096))] {
        let own = written(synth(WaveTable::Own, sound.clone()));
        assert_eq!(own["version"], 8);
        let back = read(&own).expect("read");
        let found = back.table().map(|table| (table.content, table.frames));
        assert_eq!(found, sound.map(|sound| (sound.content, sound.frames)));
        assert_eq!(back.sounds().len(), usize::from(found.is_some()));
        // 中身の名前は、持ち出さない。
        assert!(!own.to_string().contains("table.wav"));
        let mut older = own.clone();
        older["version"] = json!(7);
        read(&older).expect_err("version 7 has no such table");
    }

    // `own` を選んでいないのに表があるもの、長さの合わないもの。
    let mut stray = written(synth(WaveTable::Own, Some(source(1, 4_096))));
    stray["payload"]["devices"][0]["params"]["wt_table"] = json!("comb");
    read(&stray).expect_err("a table nobody plays");
    let error = read(&written(synth(WaveTable::Own, Some(source(1, 5_000)))));
    let error = error.expect_err("a wrong length").to_string();
    assert!(error.contains("5000 frames"), "{error}");
}
