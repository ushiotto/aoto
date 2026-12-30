//! 版 37 → 版 38: シーンにフォローアクション (`follow`) が付き、それを替える段 (`scene_follow`) が、履歴に入る。
//!
//! 付いていなければ項目ごと書かないので、書き換えるところはない。版 37 にない形が、シーンか、Undo・Redo の段にあれば断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 37,
    check: Some(check),
    run: |_| {},
};

fn refused(place: &str) -> Refusal {
    Refusal::Shape(format!(
        "{place} is a follow action of a scene, which that version does not have"
    ))
}

fn check(session: &Value) -> Result<(), Refusal> {
    let scenes = session.pointer("/project/scenes").and_then(Value::as_array);
    for (index, scene) in scenes.into_iter().flatten().enumerate() {
        if scene.get("follow").is_some() {
            return Err(refused(&format!("/project/scenes/{index}/follow")));
        }
    }
    for side in ["undo", "redo"] {
        let entries = session
            .pointer(&format!("/history/{side}"))
            .and_then(Value::as_array);
        for (entry_index, entry) in entries.into_iter().flatten().enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let place = format!("/history/{side}/{entry_index}/changes/{index}");
                match change.get("type").and_then(Value::as_str) {
                    Some("scene_follow") => return Err(refused(&place)),
                    Some("scene_added" | "scene_removed")
                        if change.pointer("/value/follow").is_some() =>
                    {
                        return Err(refused(&format!("{place}/value/follow")));
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}
