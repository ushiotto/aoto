//! 版 45 → 版 46: 曲の音の配置が、両端のフェード (`fade_in`・`fade_out`) を持てる。
//!
//! フェードのない配置には、項目を書かないので、版 45 のファイルは、そのまま版 46 のファイルでもある。版 45 と書いてあるのに、いまの状態・
//! Undo・Redo のどこかにフェードがあるファイルは断る: 読み飛ばすと、書いた人の聞いた音と違う音になる。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 45,
    check: Some(check),
    run: |_| {},
};

/// `value` の中に、フェードのある配置か、その場所があるか。どちらも `start`・`end`・`offset` を持つ。
fn has_fades(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            let has = |key: &str| fields.contains_key(key);
            (has("offset") && has("end") && (has("fade_in") || has("fade_out")))
                || fields.values().any(has_fades)
        }
        Value::Array(items) => items.iter().any(has_fades),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_fades(session) {
        return Err(Refusal::Shape(
            "a placement of the song has a fade, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
