//! 音から表を切る欄の台本。切るところを答えるのは、本物の `App`。切ったあとは撮らない (できた表の指紋は、計算機の算術で違いうる)。

use aoto_audiofile::{Format, WavWriter};
use aoto_core::{Instrument, ParamId, WaveTable};
use aoto_ipc::{TableCutOrder, TableCycle, TableSource};

use serde_json::json;

use super::{expecting, sounding_and, step, Command, Fate, Request, Value, SAMPLE_BUDGET_BYTES};

pub(super) const GROWL: &str = "growl (one take).wav";
pub(super) const ANY_GROWL: &str = "<sound>.wav";

/// 1 秒: 高さの上がっていくのこぎり波、まんなかだけは高さのない雑音。
pub(super) fn growl() -> Vec<u8> {
    let (mut phase, mut noise) = (0.0_f32, 0x2545_f491_u32);
    let samples: Vec<f32> = (0..48_000_u16)
        .map(|frame| {
            let at = f32::from(frame) / 48_000.0;
            phase = (phase + (55.0 + 110.0 * at) / 48_000.0).fract();
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let hiss = u16::try_from(noise >> 16).expect("16 bits");
            let hiss = f32::from(hiss) / 32_768.0 - 1.0;
            if (0.4..0.6).contains(&at) {
                hiss * 0.6
            } else {
                (phase * 2.0 - 1.0) * (1.0 - 0.5 * at)
            }
        })
        .collect();
    let file = std::io::Cursor::new(Vec::new());
    let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("a header");
    writer.write(&samples).expect("samples");
    writer.finish().expect("the end").into_inner()
}

/// 表をまだ選んでいないウェーブテーブルで、画面が送るもの: 切るところを尋ねる。
fn cutting(track: &str, file: &str) -> Value {
    let commands = [
        Command::TrackRename {
            track: 1.into(),
            name: track.to_owned(),
        },
        Command::tune(1, ParamId::Instrument, Instrument::Wavetable),
        Command::tune(1, ParamId::WtTable, WaveTable::Own),
    ];
    let budget = SAMPLE_BUDGET_BYTES;
    sounding_and(&[file], &commands, Fate::Kept, budget, |place, app| {
        let view = app.view();
        let asset = view.project.assets.first().expect("the sound").id;
        let order = TableCutOrder {
            source: TableSource::Asset {
                asset: asset.into(),
            },
            track: view.project.tracks.first().expect("a track").id.into(),
            start: None,
            end: None,
            cycle: TableCycle::Pitch,
            waves: 64,
            fade: 0.125,
            dry_run: true,
            outline: true,
        };
        let mut expected = expecting(&view);
        expected.revision = None;
        let mut asked = step(place, app, &Request::TableCut { order, expected });
        let waves = asked["view"]["table_cut"]["waves"].as_array_mut();
        for wave in waves.expect("the waves") {
            // はっきりさの下の桁は、計算機の算術 (FFT) で違いうる。画面には出ない。
            if let Some(clearness) = wave["clearness"].as_f64() {
                wave["clearness"] = json!((clearness * 100.0).round() / 100.0);
            }
        }
        vec![asked]
    })
}

pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    vec![
        ("cut_table", cutting("Growl", GROWL)),
        ("map_cut_table", cutting("<track>", ANY_GROWL)),
    ]
}
