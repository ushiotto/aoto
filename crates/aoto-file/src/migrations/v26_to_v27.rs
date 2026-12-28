//! 版 26 → 版 27: トラックが曲 (`song`) を持てる。
//!
//! 曲のないトラックの形は変わらない (項目ごと書かない) ので、書き換えるところはない: 前の版のファイルは、空の曲として開く。版 26 にない形
//! (`song` と、その変更、曲の上のクリップを直す変更) が、いまの状態・Undo・Redo のどこかにあれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 26,
    check: Some(check),
    run: |_| {},
};

/// 中身を直す変更のうち、版 27 から、宛先に曲の上のクリップ (`clip`) も書けるもの。
const EDITS: [&str; 5] = [
    "clip_length",
    "clip_audio",
    "note_added",
    "note_removed",
    "note",
];

/// `value` の中に、版 27 で増えたものがあるか。
fn arranged(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let change = fields.get("type").and_then(Value::as_str);
            fields.contains_key("song")
                || change == Some("song")
                || change.is_some_and(|own| EDITS.contains(&own) && fields.contains_key("clip"))
                || fields.values().any(arranged)
        }
        Value::Array(items) => items.iter().any(arranged),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if arranged(session) {
        return Err(Refusal::Shape(
            "a track has a song, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
