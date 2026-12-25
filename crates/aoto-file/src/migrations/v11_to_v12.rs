//! 版 11 → 版 12: クリップの起動の設定 (`launch`) が、フォローアクション (`follow`) を持てるようになった。
//!
//! フォローアクションのないクリップには、何も書かれない。だから、版 11 の中身は、そのまま版 12 の中身になる
//! (書き換えるものはない)。それでも版を上げるのは、フォローアクションのあるファイルを、版 11 までの aoto が
//! 「知らない項目」ではなく「新しい版」として断れるように。
//!
//! 版 11 にない `follow` が、いまのクリップか、履歴の中のクリップと起動の設定にあれば断る:
//! 版 12 の中身に版 11 と書いたファイルを開かない。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 11,
    check: Some(check),
    run: |_| {},
};

/// 起動の設定 `launch` に、版 12 の項目があれば断る。
fn plain(at: &str, launch: Option<&Value>) -> Result<(), Refusal> {
    match launch.and_then(|launch| launch.get("follow")) {
        Some(_) => Err(Refusal::UnknownField(format!("{at}/follow"))),
        None => Ok(()),
    }
}

/// `track` のクリップ。
fn check_track(at: &str, track: &Value) -> Result<(), Refusal> {
    let clips = track.get("clips").and_then(Value::as_array);
    for (index, clip) in clips.into_iter().flatten().enumerate() {
        plain(&format!("{at}/clips/{index}/launch"), clip.get("launch"))?;
    }
    Ok(())
}

fn check_change(at: &str, change: &Value) -> Result<(), Refusal> {
    match change.get("type").and_then(Value::as_str) {
        Some("track_added" | "track_removed") => change
            .get("value")
            .map_or(Ok(()), |track| check_track(&format!("{at}/value"), track)),
        Some("slot") => ["before", "after"].iter().try_for_each(|side| {
            let clip = change.get(side);
            let launch = clip.and_then(|clip| clip.get("launch"));
            plain(&format!("{at}/{side}/launch"), launch)
        }),
        Some("clip_launch") => ["before", "after"]
            .iter()
            .try_for_each(|side| plain(&format!("{at}/{side}"), change.get(side))),
        _ => Ok(()),
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    for (index, track) in tracks.into_iter().flatten().enumerate() {
        check_track(&format!("/project/tracks/{index}"), track)?;
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry_index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                check_change(
                    &format!("/history/{side}/{entry_index}/changes/{index}"),
                    change,
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::{check, Refusal};

    fn session() -> Value {
        let launch = json!({"mode": "trigger", "quantize": null});
        let clip = json!({"id": 5, "launch": launch});
        let track = json!({"id": 1, "clips": [null, clip]});
        json!({
            "project": {"tracks": [track]},
            "history": {
                "undo": [{"position": 1, "changes": [
                    {"type": "track_added", "track": 1, "value": track},
                    {"type": "slot", "track": 1, "scene": 1, "before": clip, "after": clip},
                ]}],
                "redo": [{"position": 2, "changes": [
                    {"type": "clip_launch", "clip_id": 5, "before": launch, "after": launch},
                    {"type": "track_removed", "track": 1, "value": track},
                    {"type": "slot", "track": 1, "scene": 1, "before": null, "after": null},
                ]}],
            },
        })
    }

    #[test]
    fn a_version_11_file_with_a_follow_action_anywhere_is_refused() {
        assert_eq!(check(&session()), Ok(()));
        for at in [
            "/project/tracks/0/clips/1/launch",
            "/history/undo/0/changes/0/value/clips/1/launch",
            "/history/undo/0/changes/1/before/launch",
            "/history/undo/0/changes/1/after/launch",
            "/history/redo/0/changes/0/before",
            "/history/redo/0/changes/0/after",
            "/history/redo/0/changes/1/value/clips/1/launch",
        ] {
            for value in [json!({"count": 1}), Value::Null] {
                let mut file = session();
                file.pointer_mut(at).expect(at)["follow"] = value;
                let refused = Err(Refusal::UnknownField(format!("{at}/follow")));
                assert_eq!(check(&file), refused);
            }
        }
    }
}
