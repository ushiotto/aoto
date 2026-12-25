//! 版 5 → 版 6: トラックにチャンネルストリップ (`strip`)、プロジェクトにマスター (`master`) を足す。
//!
//! 版 5 までは、トラックの音はチェーンを出たあと、そのまま左右に同じだけ足されていた。それと同じ音になる値を置く:
//! 音量 0 dB・中央・ミュートもソロもアームもなし、マスター 0 dB。トラックは、いまのプロジェクトのものも、
//! 履歴の `track_added` / `track_removed` が持つものも、同じように補う。ほかは 1 つも書き換えない。
//!
//! ここに書く数は、版 6 の既定値の写しで、あとの版で既定値が変わっても変えない (古いファイルの音が変わってしまう)。
//!
//! 書き換える前に ([`check`])、版 5 にない形 (`strip`、`master`、版 6 の変更) があれば断る: 版 6 の中身に版 5 と書いた
//! ファイルを、値を上書きして開かない。ほかの中身は書き換えずに運ぶので、いまの版の検査がそのまま見る。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 5,
    check: Some(check),
    run: migrate,
};

/// 版 6 で増えた、履歴の変更の種類。
const NEW_CHANGES: [&str; 3] = ["strip_value", "strip_switch", "master_volume"];

fn strip() -> Value {
    json!({"volume_db": 0.0, "pan": 0.0, "muted": false, "soloed": false, "armed": false})
}

fn check(session: &Value) -> Result<(), Refusal> {
    let unknown = |at: String| Err(Refusal::UnknownField(at));
    if session.pointer("/project/master").is_some() {
        return unknown("/project/master".to_owned());
    }
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    for (index, track) in tracks.into_iter().flatten().enumerate() {
        if track.get("strip").is_some() {
            return unknown(format!("/project/tracks/{index}/strip"));
        }
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry_index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let at = format!("/history/{side}/{entry_index}/changes/{index}");
                let kind = change.get("type").and_then(Value::as_str);
                if let Some(kind) = kind.filter(|kind| NEW_CHANGES.contains(kind)) {
                    return Err(Refusal::Shape(format!(
                        "{at} is a {kind} change, which that version does not have"
                    )));
                }
                if change.pointer("/value/strip").is_some() {
                    return unknown(format!("{at}/value/strip"));
                }
            }
        }
    }
    Ok(())
}

fn migrate(session: &mut Value) {
    if let Some(project) = session.get_mut("project").and_then(Value::as_object_mut) {
        project.insert("master".to_owned(), json!({"volume_db": 0.0}));
        let tracks = project.get_mut("tracks").and_then(Value::as_array_mut);
        tracks.into_iter().flatten().for_each(add_strip);
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer_mut(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array_mut).into_iter().flatten();
        let changes = entries.filter_map(|entry| entry.get_mut("changes")?.as_array_mut());
        for change in changes.flatten() {
            let kind = change.get("type").and_then(Value::as_str);
            if matches!(kind, Some("track_added" | "track_removed")) {
                change.get_mut("value").into_iter().for_each(add_strip);
            }
        }
    }
}

fn add_strip(track: &mut Value) {
    if let Some(fields) = track.as_object_mut() {
        fields.insert("strip".to_owned(), strip());
    }
}
