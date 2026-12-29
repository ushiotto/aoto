//! 版 33 → 版 34: 音源に、ドラム (`drums`) と、そのパッドの表 (トラックの `pads`) が増えた。
//!
//! パッドのないトラックは、項目ごと書かないので、版 33 のファイルは、そのまま版 34 のファイルでもある。版 33 と書いてあるのに、いまの状態・
//! Undo・Redo のどこかに、パッドかドラムの音源があるファイルは断る: その版の aoto も断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 33,
    check: Some(check),
    run: |_| {},
};

fn refuse_drums(own: Option<&Value>, at: &str) -> Result<(), Refusal> {
    if own.and_then(Value::as_str) == Some("drums") {
        return Err(Refusal::Shape(format!(
            "{at} is the instrument drums, which that version does not have"
        )));
    }
    Ok(())
}

/// `holder` はトラックか、デバイス。
fn refuse(holder: Option<&Value>, at: &str) -> Result<(), Refusal> {
    let Some(holder) = holder else {
        return Ok(());
    };
    if holder.get("pads").is_some() {
        return Err(Refusal::UnknownField(format!("{at}/pads")));
    }
    refuse_drums(holder.get("instrument"), &format!("{at}/instrument"))?;
    let devices = holder.get("devices").and_then(Value::as_array);
    for (index, device) in devices.into_iter().flatten().enumerate() {
        let at = format!("{at}/devices/{index}/instrument");
        refuse_drums(device.get("instrument"), &at)?;
    }
    Ok(())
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
                match change.get("type").and_then(Value::as_str) {
                    Some("pad" | "pad_param") => {
                        return Err(Refusal::Shape(format!(
                            "{at} edits a pad, which that version does not have"
                        )));
                    }
                    // 音源の選び直しだけ: 名前の書き換えも `before` と `after` を持ち、そこに drums と書いてあってよい。
                    Some("param") => {
                        for end in ["before", "after"] {
                            refuse_drums(change.get(end), &format!("{at}/{end}"))?;
                        }
                    }
                    _ => {}
                }
                // 足した・消したトラックとデバイスは、`value` に丸ごとある。
                refuse(change.get("value"), &format!("{at}/value"))?;
            }
        }
    }
    Ok(())
}
