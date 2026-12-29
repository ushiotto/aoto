//! 版 32 → 版 33: トラックが、曲の時間に沿った線 (`lines`) を持てるようになった。
//!
//! 線のないトラックは、項目ごと書かないので、版 32 のファイルは、そのまま版 33 のファイルでもある。版 32 と書いてあるのに、いまの状態・
//! Undo・Redo のどこかに、曲の時間の線があるファイルは断る: その版の aoto も断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 32,
    check: Some(check),
    run: |_| {},
};

fn refuse(track: Option<&Value>, at: &str) -> Result<(), Refusal> {
    match track.and_then(|track| track.get("lines")) {
        None => Ok(()),
        Some(_) => Err(Refusal::UnknownField(format!("{at}/lines"))),
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    for (index, track) in tracks.into_iter().flatten().enumerate() {
        refuse(Some(track), &format!("/project/tracks/{index}"))?;
    }
    for side in ["undo", "redo"] {
        let entries = session
            .pointer(&format!("/history/{side}"))
            .and_then(Value::as_array);
        for (entry_index, entry) in entries.into_iter().flatten().enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let at = format!("/history/{side}/{entry_index}/changes/{index}");
                if change.get("type").and_then(Value::as_str) == Some("song_line") {
                    return Err(Refusal::Shape(format!(
                        "{at} edits an envelope along the song, which that version does not have"
                    )));
                }
                // 足した・消したトラックは、`value` に丸ごとある。
                refuse(change.get("value"), &format!("{at}/value"))?;
            }
        }
    }
    Ok(())
}
