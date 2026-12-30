//! クリップを、どのスロットへ移せるか・写せるか。

use aoto_core::{Command, Session};
use serde_json::json;

use super::{add_asset, lines, refusal, run, shown, Row};

const SCENES: usize = 3;

/// ノートのトラック 2 本、オーディオトラック 2 本、リターンとグループ。シーン 1 にはどのトラックにも、シーン 2 には 1 本おきに、クリップがある。
fn stage() -> Session {
    let mut session = Session::default();
    let name = |text: &str| text.to_owned();
    for command in [
        Command::TrackAdd { name: name("Lead") },
        Command::TrackAdd { name: name("Bass") },
        Command::AudioTrackAdd { name: name("Loop") },
        Command::AudioTrackAdd {
            name: name("Voice"),
        },
        Command::ReturnAdd { name: name("Room") },
        Command::GroupAdd { name: name("Band") },
    ] {
        run(&mut session, command);
    }
    for scene in 1..=SCENES {
        run(
            &mut session,
            Command::SceneAdd {
                name: scene.to_string(),
            },
        );
    }
    add_asset(&mut session, 1);
    for (track, scene) in [(1, 1), (2, 1), (1, 2)] {
        run(
            &mut session,
            Command::ClipSet {
                track: track.into(),
                scene: scene.into(),
                name: name("Notes"),
            },
        );
    }
    for (track, scene) in [(3, 1), (4, 1), (3, 2)] {
        run(
            &mut session,
            Command::ClipSetAudio {
                track: track.into(),
                scene: scene.into(),
                asset: 1.into(),
                name: None,
            },
        );
    }
    session
}

fn rows(session: &Session) -> Vec<Row> {
    let project = session.project();
    let mut rows = Vec::new();
    for from in &project.tracks {
        for (scene, clip) in project.scenes.iter().zip(&from.clips) {
            let Some(clip) = clip else { continue };
            for to in &project.tracks {
                // 自分のいるスロットの上では、画面は行き先を見せない。
                let others = project.scenes.iter();
                for at in others.filter(|at| (to.id, at.id) != (from.id, scene.id)) {
                    let (track, scene) = (from.id.into(), clip.id.into());
                    let (to_track, to_scene) = (to.id.into(), at.id.into());
                    let commands = [
                        (
                            "move",
                            Command::ClipMove {
                                track,
                                scene,
                                to_track,
                                to_scene,
                            },
                        ),
                        (
                            "copy",
                            Command::ClipCopy {
                                track,
                                scene,
                                to_track,
                                to_scene,
                            },
                        ),
                    ];
                    rows.extend(commands.into_iter().map(|(rule, command)| {
                        let refused = refusal(session, &command);
                        let row = json!({
                            "way": rule, "clip": clip.id, "to": { "track": to.id, "scene": at.id },
                            "refused": refused,
                        });
                        Row {
                            rule,
                            refused,
                            told: row,
                        }
                    }));
                }
            }
        }
    }
    rows
}

pub fn table() -> (&'static str, String, Vec<Row>) {
    let session = stage();
    let rows = rows(&session);
    let text = format!(
        "import type {{ ClipId, Project, SceneId, TrackId }} from \"../../types\";\n\n\
         export const PROJECT: Project = {};\n\n\
         /** `clip` を `to` へ移す・写すとどうなるか。`refused` は、断られた理由の名前。 */\n\
         export const CLIP_PLACES: readonly {{\n  way: \"move\" | \"copy\";\n  clip: ClipId;\n  \
         to: {{ track: TrackId; scene: SceneId }};\n  refused: string | null;\n}}[] = [\n{}];\n",
        shown(&session),
        lines(&rows)
    );
    ("clipPlaces.ts", text, rows)
}
