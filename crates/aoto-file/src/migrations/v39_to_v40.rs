//! 版 39 → 版 40: ドラムのパッドが、出るラックのチェーンを名指しできる (パッドの `chain`)。
//!
//! 名指しのないパッドは、項目ごと書かないので、版 39 のファイルは、そのまま版 40 のファイルでもある。版 39 と書いてあるのに、いまの状態・
//! Undo・Redo のどこかに、名指しのあるパッドがあるファイルは断る: その版の aoto も断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 39,
    check: Some(check),
    run: |_| {},
};

fn refuse(pad: Option<&Value>, at: &str) -> Result<(), Refusal> {
    match pad.and_then(|own| own.get("chain")) {
        Some(_) => Err(Refusal::UnknownField(format!("{at}/chain"))),
        None => Ok(()),
    }
}

/// `track` のパッドの表。
fn refuse_all(track: Option<&Value>, at: &str) -> Result<(), Refusal> {
    let pads = track.and_then(|own| own.get("pads"));
    let pads = pads.and_then(Value::as_array).into_iter().flatten();
    for (index, pad) in pads.enumerate() {
        refuse(Some(pad), &format!("{at}/pads/{index}"))?;
    }
    Ok(())
}

fn check(session: &Value) -> Result<(), Refusal> {
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    for (index, track) in tracks.into_iter().flatten().enumerate() {
        refuse_all(Some(track), &format!("/project/tracks/{index}"))?;
    }
    for side in ["undo", "redo"] {
        let entries = session
            .pointer(&format!("/history/{side}"))
            .and_then(Value::as_array);
        for (entry_index, entry) in entries.into_iter().flatten().enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let at = format!("/history/{side}/{entry_index}/changes/{index}");
                if change.get("type").and_then(Value::as_str) == Some("pad") {
                    for end in ["before", "after"] {
                        refuse(change.get(end), &format!("{at}/{end}"))?;
                    }
                }
                // 足した・消したトラックは、`value` に丸ごとある。
                refuse_all(change.get("value"), &format!("{at}/value"))?;
            }
        }
    }
    Ok(())
}
