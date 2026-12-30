//! どの音声ファイルが、どのトラックに使われているか。

use aoto_core::{
    Command, CommandError, Host, Instrument, Location, ParamId, ParamValue, Session, SongPosition,
};
use serde_json::json;

use super::{add_asset, after, lines, name_of, run, shown, Row};

const ASSETS: u8 = 8;

fn instrument(session: &mut Session, track: usize, instrument: Instrument) {
    let source = session.project().tracks[track - 1].source();
    let device = source.expect("an instrument").id.into();
    run(
        session,
        Command::DeviceSetParam {
            track: Host::Track(track.into()),
            device,
            param: ParamId::Instrument,
            value: ParamValue::Instrument(instrument),
        },
    );
}

/// 音声ファイル 8 つ。1〜6 は、それぞれ 1 か所だけで使われている: サンプラー、ほかの音源を選んだあとのサンプラー、ドラムのパッド、ほかの音源の
/// うしろに隠れたパッド、スロット、曲。7 は、トラックごと消えた。8 は、どこにも使われたことがない。
fn stage() -> Session {
    let mut session = Session::default();
    for number in 1..=ASSETS {
        add_asset(&mut session, number);
    }
    for track in 1..=4 {
        run(
            &mut session,
            Command::TrackAdd {
                name: track.to_string(),
            },
        );
    }
    for name in ["Slot", "Song", "Gone"] {
        run(
            &mut session,
            Command::AudioTrackAdd {
                name: name.to_owned(),
            },
        );
    }
    run(
        &mut session,
        Command::SceneAdd {
            name: "A".to_owned(),
        },
    );
    for asset in [1, 2] {
        run(
            &mut session,
            Command::TrackSetSample {
                track: asset.into(),
                asset: asset.into(),
            },
        );
    }
    for asset in [3, 4] {
        run(
            &mut session,
            Command::PadAdd {
                track: asset.into(),
                note: 36,
                asset: Some(asset.into()),
                low: None,
                high: None,
                name: None,
            },
        );
    }
    for asset in [5, 6, 7] {
        run(
            &mut session,
            Command::ClipSetAudio {
                track: asset.into(),
                scene: 1.into(),
                asset: asset.into(),
                name: None,
            },
        );
    }
    instrument(&mut session, 2, Instrument::Saw);
    instrument(&mut session, 4, Instrument::Saw);
    for command in [
        Command::ArrangeAdd {
            track: 6.into(),
            scene: 1.into(),
            start: SongPosition::from(0.0),
            length: None,
        },
        Command::ClipClear {
            track: 6.into(),
            scene: 1.into(),
        },
        Command::TrackRemove { track: 7.into() },
    ] {
        run(&mut session, command);
    }
    session
}

fn user(session: &Session, by: Location) -> serde_json::Value {
    let place = match by {
        Location::Device {
            track: Host::Track(track),
            ..
        }
        | Location::Pad { track, .. }
        | Location::Slot { track, .. }
        | Location::Placement { track, .. } => track,
        other => panic!("{other}"),
    };
    json!(session.project().tracks[place - 1].id)
}

pub fn table() -> (&'static str, String, Vec<Row>) {
    let session = stage();
    let rows: Vec<Row> = session
        .project()
        .assets
        .iter()
        .map(|own| {
            let error = after(
                &session,
                &Command::AssetRemove {
                    asset: own.id.into(),
                },
            )
            .err();
            let by = error.as_ref().map(|error| match error {
                CommandError::AssetInUse { by, .. } => user(&session, *by),
                other => panic!("{other}"),
            });
            Row {
                rule: "remove",
                refused: error.as_ref().map(name_of),
                told: json!({ "asset": own.id, "user": by }),
            }
        })
        .collect();
    // 使う場所の種類ごとに 1 つずつある。
    assert_eq!(rows.iter().filter(|own| own.refused.is_some()).count(), 6);
    let text = format!(
        "import type {{ AssetId, Project, TrackId }} from \"../../types\";\n\n\
         export const PROJECT: Project = {};\n\n\
         /** `asset` を使っているトラック。外せるなら null。 */\n\
         export const ASSET_USES: readonly {{ asset: AssetId; user: TrackId | null }}[] = [\n{}];\n",
        shown(&session),
        lines(&rows)
    );
    ("assetUses.ts", text, rows)
}
