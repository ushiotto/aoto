//! 音声ファイル。

use super::*;

pub(crate) fn assets() -> Vec<(Request, bool)> {
    let elsewhere = Expected {
        document: Some(ANOTHER_DOCUMENT),
        revision: None,
    };
    let track: TrackRef = 1.into();
    vec![
        // 音声ファイル。まだ保存していないので、復旧用の記録の隣に置かれる。
        (import(KICK), true),
        (import("garbage.aoto"), false),
        (import("no-such-folder/c.wav"), false),
        (locate(1, KICK, false), true),
        (locate(1, HAT, false), false),
        (locate(1, HAT, true), true),
        (locate(2, HAT, true), false),
        (Request::AssetVerify, true),
        (Request::AssetUnused, true),
        // この側は、音を読み込まない (読み込んだ音の絵は `the_outline_of_a_loaded_sound_is_printed`)。
        (
            Request::SampleOutline {
                asset: 1.into(),
                part: None,
            },
            false,
        ),
        (Request::TableOutline { asset: 1.into() }, false),
        (
            Request::ClipTempo {
                track: 1.into(),
                scene: 1.into(),
            },
            false,
        ),
        (
            Request::ClipDetail {
                track: 1.into(),
                scene: 99.into(),
            },
            false,
        ),
        // 仕事は、始めたコマンドが終わりまで待つ。だから、次のコマンドのときには、進んでいるものはない。
        (Request::JobCancel { job: None }, false),
        (Request::JobStatus { job: some_job() }, false),
        ok(Command::AssetRemove { asset: 1.into() }),
        no(Command::AssetRemove { asset: 1.into() }),
        ok(Command::AssetAdd {
            source: Box::new(nowhere()),
        }),
        ok(Command::AssetReplace {
            asset: 1.into(),
            source: Box::new(nowhere()),
        }),
        no(Command::AssetReplace {
            asset: 2.into(),
            source: Box::new(nowhere()),
        }),
        ok(Command::AssetRemove { asset: 1.into() }),
        (purge(), true),
        (expecting(purge(), elsewhere), false),
        (restore(None), true),
        (restore(Some("quarantine-2000-01-01")), false),
        (collect(FOUND), true),
        (collect("no-such-folder"), false),
        ok(bass()),
        // サンプラーの音。
        ok(Command::AssetAdd {
            source: Box::new(nowhere()),
        }),
        ok(Command::TrackSetSample {
            track,
            asset: 1.into(),
        }),
        // 別の音に選び直す。
        ok(Command::AssetAdd {
            source: Box::new(aoto_core::AssetSource {
                name: "other.wav".to_owned(),
                ..nowhere()
            }),
        }),
        ok(Command::TrackSetSample {
            track,
            asset: 2.into(),
        }),
        ok(Command::Undo),
        ok(Command::Undo),
        no(Command::TrackSetSample {
            track,
            asset: 2.into(),
        }),
        // 使っている音声ファイルは、外すまで消せない。
        no(Command::AssetRemove { asset: 1.into() }),
        ok(Command::TrackClearSample { track }),
        // ウェーブテーブルの表にする音。長さの合わないものは選べない。
        no(Command::TrackSetTable {
            track,
            asset: 1.into(),
        }),
        ok(Command::AssetAdd {
            source: Box::new(aoto_core::AssetSource {
                name: "cycle.wav".to_owned(),
                frames: 16,
                channels: 1,
                ..nowhere()
            }),
        }),
        ok(Command::AssetAdd {
            source: Box::new(aoto_core::AssetSource {
                name: "other cycle.wav".to_owned(),
                frames: 20,
                channels: 1,
                ..nowhere()
            }),
        }),
        ok(Command::TrackSetTable {
            track,
            asset: 2.into(),
        }),
        ok(Command::TrackSetTable {
            track,
            asset: 3.into(),
        }),
        no(Command::AssetRemove { asset: 3.into() }),
        ok(Command::TrackClearTable { track }),
        ok(Command::AssetRemove { asset: 3.into() }),
        ok(Command::AssetRemove { asset: 2.into() }),
    ]
}
