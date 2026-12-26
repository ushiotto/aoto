//! 版 15 → 版 16: クリップの中身に、オーディオ (`audio`) が増えた。それを置くトラックの役割 (`audio`) も。
//!
//! 版 15 のファイルは、そのまま版 16 のファイルでもある (ノートのクリップの書き方は変わらない) ので、何も書き換えない。版を上げるのは、
//! オーディオクリップのあるファイルを、それを知らない版の aoto が「壊れたファイル」と言わずに、「新しすぎる」と断れるように。
//!
//! 版 15 と書いてあるのに、オーディオのトラック・クリップ・その変更 (`clip_audio`) があるファイルは断る: その版の aoto が書いた
//! ものではないので、黙って通すと、書いた側の間違いが見えなくなる。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 15,
    check: Some(check),
    run: |_| {},
};

const NEW: &str = "which that version does not have";

fn check_clip(clip: &Value, at: &str) -> Result<(), Refusal> {
    match clip.get("audio") {
        Some(_) => Err(Refusal::Shape(format!("{at} is an audio clip, {NEW}"))),
        None => Ok(()),
    }
}

fn check_track(track: &Value, at: &str) -> Result<(), Refusal> {
    if track.get("role").is_some_and(|role| role == "audio") {
        return Err(Refusal::Shape(format!("{at} is an audio track, {NEW}")));
    }
    let clips = track.get("clips").and_then(Value::as_array);
    for (index, clip) in clips.into_iter().flatten().enumerate() {
        check_clip(clip, &format!("{at}/clips/{index}"))?;
    }
    Ok(())
}

/// 変更が持つもの: 足した・消したトラックは `value`、スロットの前後は `before` と `after`。
fn check_change(change: &Value, at: &str) -> Result<(), Refusal> {
    if change.get("type").is_some_and(|kind| kind == "clip_audio") {
        return Err(Refusal::Shape(format!(
            "{at} is a clip_audio change, {NEW}"
        )));
    }
    for side in ["value", "before", "after"] {
        if let Some(held) = change.get(side) {
            let at = format!("{at}/{side}");
            check_track(held, &at)?;
            check_clip(held, &at)?;
        }
    }
    Ok(())
}

fn check(session: &Value) -> Result<(), Refusal> {
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    for (index, track) in tracks.into_iter().flatten().enumerate() {
        check_track(track, &format!("/project/tracks/{index}"))?;
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry, held) in entries.enumerate() {
            let changes = held.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let at = format!("/history/{side}/{entry}/changes/{index}");
                check_change(change, &at)?;
            }
        }
    }
    Ok(())
}
