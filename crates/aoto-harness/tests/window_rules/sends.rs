//! センドの量に書ける値。

use aoto_core::{Command, Session};
use serde_json::json;

use super::{lines, refusal, run, Row};

const LEVELS: &[f32] = &[-200.0, -70.1, -70.0, -12.5, 0.0, 6.0, 6.1, 24.0];

pub fn table() -> (&'static str, String, Vec<Row>) {
    let mut session = Session::default();
    let name = |text: &str| text.to_owned();
    run(&mut session, Command::TrackAdd { name: name("Lead") });
    run(&mut session, Command::ReturnAdd { name: name("Room") });
    let row = |level: &f32| {
        let send = Command::SendSet {
            track: 1.into(),
            to: 2.into(),
            level_db: *level,
        };
        let refused = refusal(&session, &send);
        Row {
            rule: "level",
            told: json!({"level_db": level, "refused": refused}),
            refused,
        }
    };
    let rows: Vec<_> = LEVELS.iter().map(row).collect();
    let text = format!(
        "/** センドの量を `level_db` にするとどうなるか。`refused` は、断られた理由の名前。 */\n\
         export const SEND_LEVELS: readonly {{ level_db: number; refused: string | null }}[] = [\n{}];\n",
        lines(&rows),
    );
    ("sendLevels.ts", text, rows)
}
