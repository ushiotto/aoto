//! ドラムのパッド。

use super::*;

pub(crate) fn pads() -> Vec<(Request, bool)> {
    let track: TrackRef = 1.into();
    vec![
        // ドラムのパッド。
        ok(Command::PadAdd {
            track,
            note: 38,
            asset: Some(1.into()),
            low: None,
            high: None,
            name: None,
        }),
        ok(Command::PadAdd {
            track,
            note: 36,
            asset: None,
            low: Some(1),
            high: Some(80),
            name: Some("-soft kick".to_owned()),
        }),
        no(Command::PadAdd {
            track,
            note: 36,
            asset: None,
            low: Some(80),
            high: None,
            name: None,
        }),
        ok(Command::PadSetKeys {
            track,
            pad: 1.into(),
            note: 40,
            low: None,
            high: Some(127),
        }),
        ok(Command::PadSetKeys {
            track,
            pad: 1.into(),
            note: 41,
            low: None,
            high: None,
        }),
        ok(Command::PadRename {
            track,
            pad: 2.into(),
            name: "kick".to_owned(),
        }),
        // やめるだけなら、ラックがなくても通る。
        ok(Command::PadSetChain {
            track,
            pad: 2.into(),
            chain: None,
        }),
        no(Command::PadSetChain {
            track,
            pad: 2.into(),
            chain: Some(9.into()),
        }),
        // 音源のうしろのラックの、どのチェーンへ出すか。
        ok(Command::RackGroup {
            track: track.into(),
            first: 2.into(),
            last: 2.into(),
        }),
        ok(Command::RackChainAdd {
            track: track.into(),
            rack: 1.into(),
            name: None,
        }),
        ok(Command::PadSetChain {
            track,
            pad: 2.into(),
            chain: Some(1.into()),
        }),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::Undo),
        ok(Command::PadSetSample {
            track,
            pad: 2.into(),
            asset: Some(1.into()),
        }),
        (pad_play(track, 2, 100), true),
        (pad_play(track, 2, 128), false),
        ok(Command::PadSetSample {
            track,
            pad: 2.into(),
            asset: None,
        }),
        // 音のないパッド。
        (pad_play(track, 2, 100), false),
        ok(Command::DeviceSetParam {
            track: track.into(),
            device: aoto_core::PadRef::Position(2).into(),
            param: ParamId::PadPan,
            value: (-0.5).into(),
        }),
        no(Command::DeviceSetParam {
            track: track.into(),
            device: aoto_core::PadRef::Position(3).into(),
            param: ParamId::PadPan,
            value: (-0.5).into(),
        }),
        ok(Command::PadRemove {
            track,
            pad: 2.into(),
        }),
        ok(Command::PadsClear { track }),
        no(Command::PadRemove {
            track,
            pad: 1.into(),
        }),
        ok(Command::AssetRemove { asset: 1.into() }),
        no(Command::Redo),
        ok(Command::TrackRename {
            track,
            name: "Sub".to_owned(),
        }),
        ok(Command::tune(track, ParamId::GainDb, -3.0)),
        ok(Command::tune(track, ParamId::DriveDb, 6.0)),
        ok(Command::tune(
            track,
            ParamId::Instrument,
            last(Instrument::value_variants()),
        )),
        ok(Command::tune(
            track,
            ParamId::Distortion,
            last(Distortion::value_variants()),
        )),
        ok(Command::tune(track, ParamId::CrushBits, 8)),
        ok(Command::tune(track, ParamId::CrushRateHz, 8000.0)),
        ok(Command::tune(
            track,
            ParamId::Filter,
            last(Filter::value_variants()),
        )),
        ok(Command::tune(track, ParamId::CutoffHz, 800.0)),
        ok(Command::tune(track, ParamId::Resonance, 0.5)),
    ]
}
