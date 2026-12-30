//! トラックを動かしたあとの並びと、複製の入るところ。

use aoto_core::{Command, Session, TrackId};
use serde_json::{json, Value};

use super::{after, lines, name_of, run, Row};

/// トラックを `groups.len()` 本。グループでなければ `None`。`inside` は `(中身, グループ)`。番号は 1 始まり。
fn stage(groups: &[bool], inside: &[(usize, usize)]) -> Session {
    let mut session = Session::default();
    for (at, is_group) in groups.iter().enumerate() {
        let name = (at + 1).to_string();
        let add = if *is_group {
            Command::GroupAdd { name }
        } else {
            Command::TrackAdd { name }
        };
        run(&mut session, add);
    }
    for (track, group) in inside {
        run(
            &mut session,
            Command::TrackSetOutput {
                track: (*track).into(),
                group: Some((*group).into()),
            },
        );
    }
    session
}

/// 平らな並び、中身の並んだグループ、中身の離れたグループ、入れ子で離れたグループ。
fn stages() -> Vec<Session> {
    vec![
        stage(&[false; 3], &[]),
        stage(&[false, true, false, false, false], &[(3, 2), (4, 2)]),
        stage(&[false, false, true, false, false], &[(1, 3), (5, 3)]),
        stage(
            &[false, false, true, false, true, false],
            &[(1, 5), (3, 5), (6, 3)],
        ),
    ]
}

fn order(session: &Session) -> Vec<TrackId> {
    session.project().tracks.iter().map(|own| own.id).collect()
}

/// 画面の式が読むもの: 並びと、出力の先。
fn flow(session: &Session) -> Value {
    let tracks = session.project().tracks.iter();
    let tracks = tracks.map(|own| json!({ "id": own.id, "output": own.output }));
    tracks.collect()
}

pub fn table() -> (&'static str, String, Vec<Row>) {
    let mut moves = Vec::new();
    let mut copies = Vec::new();
    for session in stages() {
        let tracks = flow(&session);
        for track in order(&session) {
            for position in 1..=order(&session).len() + 1 {
                let command = Command::TrackMove {
                    track: track.into(),
                    position,
                };
                let found = after(&session, &command);
                let row = json!({
                    "tracks": tracks, "track": track, "position": position,
                    "to": found.as_ref().ok().map(order),
                });
                moves.push(Row {
                    rule: "move",
                    refused: found.err().as_ref().map(name_of),
                    row,
                });
            }
            let command = Command::TrackDuplicate {
                track: track.into(),
            };
            let doubled = after(&session, &command).expect("a copy");
            let was = order(&session);
            // 写しの頭は、同じ名前の、前になかったトラック。
            let project = doubled.project();
            let named = |id| project.tracks.iter().find(|own| own.id == id);
            let name = named(track).map(|own| &own.name);
            let copy = project
                .tracks
                .iter()
                .find(|own| Some(&own.name) == name && !was.contains(&own.id));
            let copy = copy.expect("the copy").id;
            copies.push(json!({ "tracks": flow(&doubled), "track": track, "copy": copy }));
        }
    }
    let copies: String = copies.iter().map(|own| format!("  {own},\n")).collect();
    let text = format!(
        "import type {{ TrackId }} from \"../../types\";\n\n\
         /** 並びと、出力の入るグループ。 */\n\
         type Flow = readonly {{ id: TrackId; output: TrackId | null }}[];\n\n\
         /** `track` を `position` (1 始まり) へ動かしたあとの並び。断られるなら null。 */\n\
         export const TRACK_MOVES: readonly {{\n  tracks: Flow;\n  track: TrackId;\n  position: number;\n  \
         to: readonly TrackId[] | null;\n}}[] = [\n{}];\n\n\
         /** `track` を複製したあとの並び `tracks` と、`track` の写し `copy`。 */\n\
         export const TRACK_COPIES: readonly {{ tracks: Flow; track: TrackId; copy: TrackId }}[] = [\n{copies}];\n",
        lines(&moves)
    );
    ("trackMoves.ts", text, moves)
}
