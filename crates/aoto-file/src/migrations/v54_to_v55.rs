//! 版 54 → 版 55: 音のクリップの長さの上限が、1,024 拍から 16,384 拍になる。クリップの線の点も、そこまで置ける。
//!
//! 前からあるクリップの長さは変えない (置いたときに 1,024 拍で切られたのか、人が決めたのか、見分けられない)。1,024 拍を超える長さか、
//! 超えるところの点が、いまの状態・Undo・Redo のどこかにあれば断る: 版 54 の aoto は、それを書けない。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 54,
    check: Some(check),
    run: |_| {},
};

const MOST: f64 = 1_024.0;

fn is_past(beat: Option<&Value>) -> bool {
    beat.and_then(Value::as_f64).is_some_and(|own| own > MOST)
}

/// 線 1 つに、上限の先の点があるか。
fn reaches_past(line: &Value) -> bool {
    let points = line.get("points").and_then(Value::as_array);
    points.is_some_and(|all| all.iter().any(|own| is_past(own.get("beat"))))
}

/// `value` の中に、長すぎるクリップか、クリップの線の遠すぎる点があるか。曲の線 (`lines`・`song_line`) は、前から遠くまで置ける。
fn is_long(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let lines = fields.get("envelopes").and_then(Value::as_array);
            let pair = ["before", "after"].map(|side| fields.get(side));
            let pair = pair.into_iter().flatten();
            let changed = match fields.get("type").and_then(Value::as_str) {
                Some("clip_length") => pair.into_iter().any(|own| is_past(Some(own))),
                Some("envelope") => pair.into_iter().any(reaches_past),
                _ => false,
            };
            changed
                || is_past(fields.get("length_beats"))
                || lines.is_some_and(|all| all.iter().any(reaches_past))
                || fields.values().any(is_long)
        }
        Value::Array(items) => items.iter().any(is_long),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if is_long(session) {
        return Err(Refusal::Shape(
            "a clip or its line is longer than 1024 beats, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
