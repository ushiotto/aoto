//! 版 10 → 版 11: トラックに、役割 (`role`)、出力の先 (`output`)、センド (`sends`) を足す。
//!
//! 版 11 のトラックは、リターンとグループにもなり、グループへ出力し、リターンへ送れる (`aoto_core::TrackRole`)。
//! 版 10 までのトラックは、どれもクリップを鳴らすトラックで、マスターへ出る。
//!
//! # 手順
//!
//! 0. 書き換える前に ([`check`]): 版 10 にない項目が、どのトラック (履歴の中のものも) にもないこと、履歴に出力とセンドの
//!    変更がないことを確かめる (版 11 の形の中身に版 10 と書いたファイルを、黙って通さない)。
//! 1. すべてのトラック (いまのものと、履歴で足した・消したもの) に、「トラックで、マスターへ出て、どこへも送らない」と書き込む。
//!
//! 音は 1 ビットも変わらない。`revision` と `next_id` も変えない。入力だけで結果が決まり、もう一度通しても変わらない。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 10,
    check: Some(check),
    run: migrate,
};

/// 足す項目と、その値。
fn fields() -> [(&'static str, Value); 3] {
    [
        ("role", json!("track")),
        ("output", Value::Null),
        ("sends", json!([])),
    ]
}

/// 履歴のすべての変更に、場所と一緒に `visit` を呼ぶ。
fn each_change(session: &mut Value, visit: &mut dyn FnMut(String, &mut Value)) {
    for side in ["undo", "redo"] {
        let entries = session.pointer_mut(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array_mut).into_iter().flatten();
        for (index, entry) in entries.enumerate() {
            let changes = entry.get_mut("changes").and_then(Value::as_array_mut);
            for (change, value) in changes.into_iter().flatten().enumerate() {
                visit(format!("/history/{side}/{index}/changes/{change}"), value);
            }
        }
    }
}

/// すべてのトラック (履歴で足した・消したものを含む) に、場所と一緒に `visit` を呼ぶ。
fn each_track(session: &mut Value, visit: &mut dyn FnMut(String, &mut Value)) {
    let tracks = session.pointer_mut("/project/tracks");
    let tracks = tracks.and_then(Value::as_array_mut).into_iter().flatten();
    for (index, track) in tracks.enumerate() {
        visit(format!("/project/tracks/{index}"), track);
    }
    each_change(session, &mut |at, change| {
        let kind = change.get("type").and_then(Value::as_str);
        if matches!(kind, Some("track_added" | "track_removed")) {
            if let Some(track) = change.get_mut("value") {
                visit(format!("{at}/value"), track);
            }
        }
    });
}

/// 版 10 のファイルに、版 11 の項目が紛れ込んでいないか。
fn check(session: &Value) -> Result<(), Refusal> {
    let mut found = None;
    let mut session = session.clone();
    each_change(&mut session, &mut |at, change| {
        let kind = change.get("type").and_then(Value::as_str);
        if let Some(kind @ ("output" | "send")) = kind {
            let refusal = Refusal::Invalid(format!("{at}: version 10 has no {kind} change"));
            found.get_or_insert(refusal);
        }
    });
    each_track(&mut session, &mut |at, track| {
        for (field, _) in fields() {
            if track.get(field).is_some() {
                found.get_or_insert(Refusal::UnknownField(format!("{at}/{field}")));
            }
        }
    });
    found.map_or(Ok(()), Err)
}

fn migrate(session: &mut Value) {
    each_track(session, &mut |_, track| {
        if let Some(track) = track.as_object_mut() {
            for (field, value) in fields() {
                track.entry(field).or_insert(value);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::{check, fields, migrate};

    fn session() -> Value {
        json!({
            "project": {"tracks": [{"id": 1}, {"id": 2}]},
            "history": {
                "undo": [{"position": 1, "changes": [
                    {"type": "tempo", "before": 1.0, "after": 2.0},
                    {"type": "track_added", "track": 1, "value": {"id": 1}},
                ]}],
                "redo": [{"position": 2, "changes": [{"type": "track_removed", "track": 1, "value": {"id": 1}}]}],
            },
        })
    }

    const TRACKS: [&str; 4] = [
        "/project/tracks/0",
        "/project/tracks/1",
        "/history/undo/0/changes/1/value",
        "/history/redo/0/changes/0/value",
    ];

    #[test]
    fn every_track_becomes_a_plain_track_into_the_master() {
        let mut upgraded = session();
        assert_eq!(check(&upgraded), Ok(()));
        migrate(&mut upgraded);
        let mut expected = session();
        for at in TRACKS {
            for (field, value) in fields() {
                expected.pointer_mut(at).expect(at)[field] = value;
            }
        }
        assert_eq!(upgraded, expected);
        migrate(&mut upgraded);
        assert_eq!(upgraded, expected, "もう一度通しても変わらない");
    }

    #[test]
    fn a_version_10_file_that_already_has_routing_is_refused() {
        for at in TRACKS {
            for (field, value) in fields() {
                let mut track = session();
                track.pointer_mut(at).expect(at)[field] = value;
                assert!(check(&track).is_err(), "{at}/{field}");
            }
        }
        for kind in ["output", "send"] {
            let mut change = session();
            change["history"]["undo"][0]["changes"][0]["type"] = json!(kind);
            assert!(check(&change).is_err(), "{kind}");
        }
    }
}
