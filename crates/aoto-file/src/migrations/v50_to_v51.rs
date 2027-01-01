//! 版 50 → 版 51: 曲の途中のテンポの変化 (`tempos`) を足す。
//!
//! 版 50 までの曲は、頭のテンポのまま終わりまで続く。並びは空にする。ほかは 1 つも書き換えない。
//!
//! 書き換える前に ([`check`])、版 50 にない形 (`tempos` と、その変更) があれば断る: 読み飛ばすと、途中から違う速さの曲になる。

use serde_json::{Map, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 50,
    check: Some(check),
    run: |session| {
        if let Some(Value::Object(project)) = session.get_mut("project") {
            project.insert("tempos".to_owned(), Value::Array(Vec::new()));
        }
    },
};

/// 版 51 で増えたものを持つか。
fn is_new(fields: &Map<String, Value>) -> bool {
    fields.contains_key("tempos") || fields.get("type").and_then(Value::as_str) == Some("tempos")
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
            "the tempo changes inside the song, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}
