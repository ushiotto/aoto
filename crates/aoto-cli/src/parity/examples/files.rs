//! MIDI ファイルと、音声の取り込み。

use super::*;

pub(crate) fn files() -> Vec<(Request, bool)> {
    let loops = 4.into();
    vec![
        // MIDI ファイル。足したトラックごと戻す。
        (
            Request::MidiRead {
                path: PathBuf::from(TUNE),
            },
            true,
        ),
        ok(Command::TrackAdd {
            name: "Tune".to_owned(),
        }),
        (midi_import(1, Some(2)), false),
        (midi_import(2, None), false),
        (midi_import(1, Some(1)), true),
        (midi_import(1, None), false),
        (
            midi_export(MidiWhat::Clip {
                track: 4.into(),
                scene: aoto_core::ClipRef::from(1),
            }),
            true,
        ),
        (
            midi_export(MidiWhat::Clip {
                track: 4.into(),
                scene: aoto_core::ClipRef::from(2),
            }),
            false,
        ),
        ok(Command::Undo),
        (midi_import(1, None), true),
        ok(Command::Undo),
        (midi_import_paced(aoto_core::SongPosition::START), true),
        ok(Command::Undo),
        (
            midi_import_paced(aoto_core::SongPosition::Bar {
                bar: 3,
                beat: 1,
                tick: 0,
            }),
            true,
        ),
        ok(Command::Undo),
        (
            midi_import_paced(aoto_core::SongPosition::Beats(-1.0)),
            false,
        ),
        ok(Command::Undo),
        // オーディオクリップ。足したトラックごと消して、はじめに戻す。
        ok(Command::AssetAdd {
            source: Box::new(nowhere()),
        }),
        ok(Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        }),
        // 行き先つき。Undo 1 回で、どれも元に戻る。
        (import_into(HAT, new_track(1)), true),
        ok(Command::Undo),
        (import_into(HAT, new_track(99)), false),
        (
            import_into(HAT, sliced(1, SliceBy::At { frames: vec![10] })),
            true,
        ),
        ok(Command::Undo),
        (
            import_into(HAT, sliced(1, SliceBy::Grid { beats: 0.0 })),
            false,
        ),
        // 打音のない音。
        (import_into(HAT, sliced(1, SliceBy::Hits)), false),
        (import_into(HAT, sampler(1)), true),
        ok(Command::Undo),
        (import_into(HAT, sampler(99)), false),
        (import_into(HAT, wave_table(1)), true),
        ok(Command::Undo),
        (import_into(HAT, wave_table(99)), false),
        // まとめて。Undo 1 回で、どれも元に戻る。
        (together(&[HAT, HAT], None), true),
        ok(Command::Undo),
        (together(&[HAT], Some(down(loops))), true),
        ok(Command::Undo),
        (together(&[HAT, HAT], Some(up(36))), true),
        ok(Command::Undo),
        (together(&[HAT, TUNE], None), false),
        (together(&[HAT, HAT], Some(up(127))), false),
    ]
}

pub(crate) fn audio_clips() -> Vec<(Request, bool)> {
    let loops = 4.into();
    let at = ClipRef::from(1);
    vec![
        ok(Command::TrackSetMonitor {
            track: loops,
            monitor: aoto_core::Monitor::Auto,
        }),
        ok(Command::ClipSetAudio {
            track: loops,
            scene: 1.into(),
            asset: 1.into(),
            name: Some("Break".to_owned()),
        }),
        no(Command::ClipSetAudio {
            track: loops,
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        }),
        ok(Command::ClipSetRegion {
            track: loops,
            scene: at,
            start: 1,
            end: 3,
        }),
        no(Command::ClipSetRegion {
            track: loops,
            scene: at,
            start: 1,
            end: 1_000_000,
        }),
        ok(Command::ClipSetStart {
            track: loops,
            scene: at,
            frame: 2,
        }),
        no(Command::ClipSetStart {
            track: loops,
            scene: at,
            frame: 1_000_000,
        }),
        ok(Command::ClipSetLoop {
            track: loops,
            scene: at,
            start: 0,
            end: 2,
        }),
        no(Command::ClipSetLoop {
            track: loops,
            scene: at,
            start: 2,
            end: 2,
        }),
        ok(Command::ClipSetLoopEnabled {
            track: loops,
            scene: at,
            enabled: true,
        }),
        ok(Command::ClipSetSound {
            track: loops,
            scene: at,
            param: ClipParam::Transpose,
            value: -12.0,
        }),
        no(Command::ClipSetSound {
            track: loops,
            scene: at,
            param: ClipParam::Transpose,
            value: 49.0,
        }),
        no(Command::ClipSetWarp {
            track: loops,
            scene: at,
            enabled: true,
        }),
        // 鳴らす区間は 2 フレームしかない。
        ok(Command::ClipSetWarpBars {
            track: loops,
            scene: at,
            bars: 0.000_02,
        }),
        ok(Command::ClipSetWarpTempo {
            track: loops,
            scene: at,
            bpm: 100.0,
        }),
        ok(Command::ClipScaleWarp {
            track: loops,
            scene: at,
            by: aoto_core::WarpScale::Double,
        }),
        ok(Command::WarpMarkerAdd {
            track: loops,
            scene: at,
            frame: 2,
            beat: None,
        }),
        ok(Command::WarpMarkerMove {
            track: loops,
            scene: at,
            marker: 1,
            frame: 0,
            beat: -0.000_1,
        }),
        no(Command::WarpMarkerMove {
            track: loops,
            scene: at,
            marker: 1,
            frame: 2,
            beat: -0.000_1,
        }),
        ok(Command::WarpMarkerRemove {
            track: loops,
            scene: at,
            marker: 2,
        }),
        no(Command::WarpMarkerRemove {
            track: loops,
            scene: at,
            marker: 1,
        }),
        ok(Command::ClipSetWarp {
            track: loops,
            scene: at,
            enabled: false,
        }),
    ]
}

/// オーディオクリップを曲に置いて、両端にフェードを付ける。[`audio_clips`] の続きで、使ったトラックを片づける。
pub(crate) fn audio_fades() -> Vec<(Request, bool)> {
    let loops = 4.into();
    let at = ClipRef::from(1);
    vec![
        ok(Command::ArrangeAdd {
            track: loops,
            scene: at,
            start: 0.0.into(),
            length: Some(4.0),
        }),
        ok(Command::ArrangeFade {
            track: loops,
            placement: 1.into(),
            fade_in: Some(1.0),
            fade_out: Some(0.5),
        }),
        ok(Command::ArrangeFade {
            track: loops,
            placement: 1.into(),
            fade_in: None,
            fade_out: Some(0.0),
        }),
        no(Command::ArrangeFade {
            track: loops,
            placement: 1.into(),
            fade_in: Some(4.5),
            fade_out: None,
        }),
        no(Command::ArrangeFade {
            track: loops,
            placement: 1.into(),
            fade_in: None,
            fade_out: None,
        }),
        no(Command::NotesClear {
            track: loops,
            scene: at,
        }),
        no(Command::AssetRemove { asset: 1.into() }),
        ok(Command::TrackRemove { track: loops }),
        ok(Command::AssetRemove { asset: 1.into() }),
    ]
}
