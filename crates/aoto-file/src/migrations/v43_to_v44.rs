//! 版 43 → 版 44: マスターも LFO (`lfos`) を持てるようになった。
//!
//! LFO のないマスターは、項目ごと書かないので、版 43 のファイルは、そのまま版 44 のファイルでもある。版 43 と書いてあるのに、いまの状態・
//! Undo・Redo のどこかに、マスターの LFO があるファイルは断る: 読み飛ばすと、書いた人の聞いた音と違う音になる。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 43,
    check: Some(check),
    run: |_| {},
};

fn check(session: &Value) -> Result<(), Refusal> {
    let at = "/project/master/lfos";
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
                if text("type") == Some("lfo") && text("track_id") == Some("master") {
                    return Err(Refusal::Shape(format!(
                        "/history/{side}/{entry_index}/changes/{index} edits an LFO of the master, which that version does not have"
                    )));
                }
            }
        }
    }
    Ok(())
}
