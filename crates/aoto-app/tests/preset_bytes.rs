//! ラックのないプリセットのファイルは、ラックを入れられるようになる前 (#279) の aoto が書いたものと、1 バイトも違わない。
//! だから、古い aoto でもそのまま読める。

#![cfg(test)]

use std::path::Path;

use aoto_app::{App, LibraryHome};
use aoto_core::{
    Command, DeviceKind, EnvelopeTargetRef, HostRef, LfoRate, LfoShape, ParamId, ParamValue,
    Session,
};
use aoto_ipc::{Expected, Request};

const TRACK: usize = 1;

fn insert(track: HostRef, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    }
}

/// 鍵のあるコンプレッサー、ノートのデバイス、バイパス、LFO のあるトラック 1 と、リミッターで終わるマスター。
fn scene() -> Vec<Command> {
    let track = HostRef::from(TRACK);
    let end = Session::demo().project().tracks[0].devices.len() + 1;
    vec![
        insert(track, end, DeviceKind::Compressor),
        Command::DeviceSetKey {
            track,
            device: end.into(),
            source: Some(2.into()),
        },
        insert(track, 1, DeviceKind::Scale),
        insert(track, end + 2, DeviceKind::Filter),
        Command::DeviceSetBypass {
            track,
            device: (end + 2).into(),
            bypassed: true,
        },
        Command::LfoAdd {
            track: TRACK.into(),
            shape: LfoShape::Triangle,
            rate: LfoRate::Beats(4.0),
        },
        Command::LfoSetDepth {
            track: TRACK.into(),
            lfo: 1.into(),
            target: EnvelopeTargetRef::DeviceParam {
                device: (end + 2).into(),
                param: ParamId::CutoffHz,
            },
            depth: -0.3,
        },
        insert(HostRef::Master, 1, DeviceKind::Gain),
        Command::DeviceSetParam {
            track: HostRef::Master,
            device: 1.into(),
            param: ParamId::GainDb,
            value: ParamValue::Number(-3.7),
        },
        insert(HostRef::Master, 2, DeviceKind::Limiter),
    ]
}

/// 見本は、あとから作り直さない。デバイスにパラメータを足したときだけは、その項目を見本に書き足す (版は上げない)。
#[test]
fn a_preset_without_racks_is_written_byte_for_byte_as_before_racks() {
    let dir = std::env::temp_dir().join(format!("aoto-preset-bytes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let home = LibraryHome::chosen_in(&dir.join("library.json"), dir.join("library"));
    let mut app =
        App::with_recovery(Session::demo(), &dir.join("recovery"), |_| {}).with_library(Ok(home));
    for command in scene() {
        app.execute(&Request::dispatch(command)).expect("edit");
    }
    let compressor = Session::demo().project().tracks[0].devices.len() + 2;
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/presets");
    for (name, track, device) in [
        ("track", TRACK.into(), None),
        ("keyed", TRACK.into(), Some(compressor)),
        ("master", HostRef::Master, None),
        ("source", 2.into(), Some(1)),
    ] {
        let save = Request::PresetSave {
            name: name.to_owned(),
            track,
            device: device.map(Into::into),
            rack: None,
            overwrite: None,
            expected: Expected::NOTHING,
        };
        app.execute(&save).expect("save");
        let file = format!("{name}.aotopreset");
        let written = std::fs::read(dir.join("library/presets").join(&file)).expect("written");
        let sample = samples.join(format!("{name}.v2.aotopreset"));
        let sample = std::fs::read(sample).expect("sample");
        assert!(
            written == sample,
            "{name}: {}",
            String::from_utf8_lossy(&written)
        );
    }
    std::fs::remove_dir_all(&dir).expect("clean");
}
