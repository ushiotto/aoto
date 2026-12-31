//! 版 48 → 版 49: 曲の途中の拍子の変化 (`signatures`) を足す。
//!
//! 版 48 までの曲は、頭の拍子のまま終わりまで続く。並びは空にする。ほかは 1 つも書き換えない。
//!
//! 書き換える前に ([`check`])、版 48 にない形 (`signatures` と、その変更) があれば断る: 読み飛ばすと、小節の頭が違う曲になる。

use serde_json::{Map, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 48,
    check: Some(check),
    run: |session| {
        if let Some(Value::Object(project)) = session.get_mut("project") {
            project.insert("signatures".to_owned(), Value::Array(Vec::new()));
        }
    },
};

/// 版 49 で増えたものを持つか。
fn is_new(fields: &Map<String, Value>) -> bool {
    fields.contains_key("signatures")
        || fields.get("type").and_then(Value::as_str) == Some("signatures")
}

fn has_changes(value: &Value) -> bool {
    match value {
        Value::Object(fields) => is_new(fields) || fields.values().any(has_changes),
        Value::Array(items) => items.iter().any(has_changes),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_changes(session) {
        return Err(Refusal::Shape(
            "the signature changes inside the song, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
