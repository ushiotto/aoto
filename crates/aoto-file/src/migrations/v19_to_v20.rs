//! 版 19 → 版 20: オーディオトラックを、録音待ち (アーム) にできるようになった。
//!
//! 中身は 1 つも書き換えない。版 19 の aoto は、アームしたオーディオトラックのあるファイルを断るので、版の番号だけを分ける:
//! 「壊れている」ではなく「新しい aoto のファイル」と言えるように。
//!
//! 運ぶ前に ([`check`])、版 19 にない形 (アームしたオーディオトラックと、その変更) がないことを確かめる。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 19,
    check: Some(check),
    run: |_| {},
};

/// `value` の中の、オーディオトラックすべて (いまのもの、履歴が持つもの)。
fn audio_tracks<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(fields) => {
            if fields.get("role").and_then(Value::as_str) == Some("audio") {
                found.push(value);
            }
            fields.values().for_each(|field| audio_tracks(field, found));
        }
        Value::Array(items) => items.iter().for_each(|item| audio_tracks(item, found)),
        _ => {}
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    let newer = |what: String| {
        Err(Refusal::Shape(format!(
            "{what} arms an audio track, which that version cannot do"
        )))
    };
    let mut tracks = Vec::new();
    audio_tracks(session, &mut tracks);
    let armed = |track: &&&Value| track.pointer("/strip/armed") == Some(&Value::Bool(true));
    if let Some(track) = tracks.iter().find(armed) {
        return newer(format!("track {}", track.get("id").unwrap_or(&Value::Null)));
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry_index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                let arms = change.get("switch").and_then(Value::as_str) == Some("armed");
                let id = change.get("track_id");
                if arms && id.is_some() && tracks.iter().any(|track| track.get("id") == id) {
                    return newer(format!("/history/{side}/{entry_index}/changes/{index}"));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::check;

    fn session() -> Value {
        let track = |id: u32, role: &str, armed: bool| json!({"id": id, "role": role, "strip": {"armed": armed}});
        json!({
            "project": {"tracks": [track(1, "track", true), track(2, "audio", false)]},
            "history": {
                "undo": [{"position": 1, "changes": [
                    {"type": "strip_switch", "track_id": 1, "switch": "armed", "before": false, "after": true},
                    {"type": "strip_switch", "track_id": 2, "switch": "muted", "before": false, "after": true},
                ]}],
                "redo": [{"position": 2, "changes": [
                    {"type": "track_removed", "track": 3, "value": track(3, "audio", false)},
                ]}],
            },
        })
    }

    #[test]
    fn an_armed_audio_track_is_newer_than_version_19_wherever_it_is() {
        assert_eq!(check(&session()), Ok(()));
        for (at, value) in [
            ("/project/tracks/1/strip/armed", json!(true)),
            ("/history/redo/0/changes/0/value/strip/armed", json!(true)),
            ("/history/undo/0/changes/1/switch", json!("armed")),
            ("/history/undo/0/changes/0/track_id", json!(3)),
        ] {
            let mut newer = session();
            *newer.pointer_mut(at).expect(at) = value;
            assert!(check(&newer).is_err(), "{at}");
        }
    }
}
