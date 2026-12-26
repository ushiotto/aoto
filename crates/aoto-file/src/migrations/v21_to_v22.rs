//! 版 21 → 版 22: クリップがエンベロープ (`envelopes`) を持てるようになった。
//!
//! 版 21 のファイルは、そのまま版 22 のファイルでもあるので、何も書き換えない (エンベロープのないクリップは、項目ごと書かない)。
//! 版 21 と書いてあるのに、エンベロープのあるクリップか、エンベロープの履歴があるファイルは断る: その版の aoto も断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 21,
    check: Some(check),
    run: |_| {},
};

fn refuse(clip: Option<&Value>, at: &str) -> Result<(), Refusal> {
    match clip.and_then(|clip| clip.get("envelopes")) {
        None => Ok(()),
        Some(_) => Err(Refusal::UnknownField(format!("{at}/envelopes"))),
    }
}

fn refuse_in(track: Option<&Value>, at: &str) -> Result<(), Refusal> {
    let clips = track.and_then(|track| track.get("clips"));
    let clips = clips.and_then(Value::as_array).into_iter().flatten();
    for (scene, clip) in clips.enumerate() {
        refuse(Some(clip), &format!("{at}/clips/{scene}"))?;
    }
    Ok(())
}

fn check(session: &Value) -> Result<(), Refusal> {
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    for (index, track) in tracks.into_iter().flatten().enumerate() {
        refuse_in(Some(track), &format!("/project/tracks/{index}"))?;
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry_index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let at = format!("/history/{side}/{entry_index}/changes/{index}");
                if change.get("type").and_then(Value::as_str) == Some("envelope") {
                    return Err(Refusal::Shape(format!(
                        "{at} edits an envelope, which that version does not have"
                    )));
                }
                refuse(change.get("before"), &format!("{at}/before"))?;
                refuse(change.get("after"), &format!("{at}/after"))?;
                refuse_in(change.get("value"), &format!("{at}/value"))?;
            }
        }
    }
    Ok(())
}
