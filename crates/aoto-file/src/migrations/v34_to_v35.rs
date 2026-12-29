//! 版 34 → 版 35: マスターも、曲の時間に沿った線 (`lines`) を持てるようになった。
//!
//! 線のないマスターは、項目ごと書かないので、版 34 のファイルは、そのまま版 35 のファイルでもある。版 34 と書いてあるのに、いまの状態・
//! Undo・Redo のどこかに、マスターの線があるファイルは断る: その版の aoto も断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 34,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    let at = "/project/master/lines";
    if session.pointer(at).is_some() {
        return Err(Refusal::UnknownField(at.to_owned()));
    }
    for side in ["undo", "redo"] {
        let entries = session
            .pointer(&format!("/history/{side}"))
            .and_then(Value::as_array);
        for (entry_index, entry) in entries.into_iter().flatten().enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let text = |key: &str| change.get(key).and_then(Value::as_str);
                if text("type") == Some("song_line") && text("track_id") == Some("master") {
                    return Err(Refusal::Shape(format!(
                        "/history/{side}/{entry_index}/changes/{index} edits an envelope of the master along the song, which that version does not have"
                    )));
                }
            }
        }
    }
    Ok(())
}
