//! 版 8 → 版 9: プロジェクトとクリップに、起動の設定 (`launch`) を足す。
//!
//! 版 9 のプロジェクトは、起動が待つ境界と、シーンの空きスロットの扱いを持つ (`aoto_core::LaunchSettings`)。クリップは、
//! もう一度起動したときの動きと、クリップごとの境界を持つ (`aoto_core::ClipLaunchSettings`)。版 8 までのファイルには、ない。
//!
//! # 手順
//!
//! 0. 書き換える前に ([`check`]): 版 8 にない `launch` が、プロジェクトにもクリップ (履歴の中のものも) にもないこと、
//!    履歴に起動の設定の変更がないことを確かめる (版 9 の形の中身に版 8 と書いたファイルを、黙って通さない)。
//! 1. プロジェクトに、既定の設定を書き込む: 1 小節にそろえ、空きスロットは止める。
//! 2. すべてのクリップに、既定の設定を書き込む: 頭から鳴らし直し、境界はプロジェクトに従う。クリップがあるのは、
//!    いまのトラックのスロット、履歴のスロットの書き換え (前とあと)、足した・消したトラックのスロット。
//!
//! 書き出し (`aoto render`) の音は変わらない。`revision` と `next_id` も変えない。入力だけで結果が決まり、
//! もう一度通しても変わらない。

use serde_json::{json, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 8,
    check: Some(check),
    run: migrate,
};

/// 履歴の変更のうち、トラックを丸ごと持つもの。
const TRACKS: [&str; 2] = ["track_added", "track_removed"];

/// トラック 1 つの、すべてのクリップ。
fn each_clip_of(track: &mut Value, at: &str, visit: &mut dyn FnMut(String, &mut Value)) {
    let clips = track.get_mut("clips").and_then(Value::as_array_mut);
    for (slot, clip) in clips.into_iter().flatten().enumerate() {
        if clip.is_object() {
            visit(format!("{at}/clips/{slot}"), clip);
        }
    }
}

/// すべてのクリップ (空きスロットの null は除く) に、場所と一緒に `visit` を呼ぶ。
fn each_clip(session: &mut Value, visit: &mut dyn FnMut(String, &mut Value)) {
    let tracks = session.pointer_mut("/project/tracks");
    let tracks = tracks.and_then(Value::as_array_mut).into_iter().flatten();
    for (index, track) in tracks.enumerate() {
        each_clip_of(track, &format!("/project/tracks/{index}"), visit);
    }
    each_change(session, &mut |at, change| {
        let kind = change.get("type").and_then(Value::as_str);
        if kind.is_some_and(|kind| TRACKS.contains(&kind)) {
            if let Some(track) = change.get_mut("value") {
                each_clip_of(track, &format!("{at}/value"), visit);
            }
        } else if kind == Some("slot") {
            for side in ["before", "after"] {
                if let Some(clip) = change.get_mut(side).filter(|clip| clip.is_object()) {
                    visit(format!("{at}/{side}"), clip);
                }
            }
        }
    });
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

/// 版 8 のファイルに、版 9 の項目が紛れ込んでいないか。
fn check(session: &Value) -> Result<(), Refusal> {
    if session.pointer("/project/launch").is_some() {
        return Err(Refusal::UnknownField("/project/launch".to_owned()));
    }
    let mut found = None;
    let mut session = session.clone();
    each_change(&mut session, &mut |at, change| {
        let kind = change.get("type").and_then(Value::as_str);
        if let Some(kind @ ("launch" | "clip_launch")) = kind {
            let refusal = Refusal::Invalid(format!("{at}: version 8 has no {kind} change"));
            found.get_or_insert(refusal);
        }
    });
    each_clip(&mut session, &mut |at, clip| {
        if clip.get("launch").is_some() {
            found.get_or_insert(Refusal::UnknownField(format!("{at}/launch")));
        }
    });
    found.map_or(Ok(()), Err)
}

fn migrate(session: &mut Value) {
    let project = session.get_mut("project").and_then(Value::as_object_mut);
    if let Some(project) = project {
        project
            .entry("launch")
            .or_insert_with(|| json!({"quantize": "bar", "empty_slots": "stop"}));
    }
    each_clip(session, &mut |_, clip| {
        if let Some(clip) = clip.as_object_mut() {
            clip.entry("launch")
                .or_insert_with(|| json!({"mode": "trigger", "quantize": null}));
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::{check, migrate};

    fn session() -> Value {
        let clip = || json!({"id": 9, "name": "c", "length_beats": 4.0, "notes": []});
        json!({
            "project": {"tempo": 120.0, "tracks": [{"clips": [null, clip()]}], "scenes": []},
            "history": {
                "undo": [
                    {"position": 1, "changes": [{"type": "track_added", "track": 1, "value": {"clips": [clip()]}}]},
                    {"position": 2, "changes": [
                        {"type": "tempo", "before": 1.0, "after": 2.0},
                        {"type": "slot", "track": 1, "scene": 1, "before": clip(), "after": null},
                    ]},
                ],
                "redo": [
                    {"position": 3, "changes": [{"type": "track_removed", "track": 1, "value": {"clips": [clip()]}}]},
                    {"position": 4, "changes": [{"type": "slot", "track": 1, "scene": 1, "before": null, "after": clip()}]},
                ],
            },
        })
    }

    const CLIPS: [&str; 5] = [
        "/project/tracks/0/clips/1",
        "/history/undo/0/changes/0/value/clips/0",
        "/history/undo/1/changes/1/before",
        "/history/redo/0/changes/0/value/clips/0",
        "/history/redo/1/changes/0/after",
    ];

    /// 書き込む既定値は、`aoto_core` の既定の設定そのもの (片方だけを変えると、ここで落ちる)。どの場所のクリップにも入る。
    #[test]
    fn the_defaults_written_are_the_defaults_of_the_core_in_every_clip() {
        let mut upgraded = session();
        assert_eq!(check(&upgraded), Ok(()));
        migrate(&mut upgraded);
        let project = serde_json::to_value(aoto_core::LaunchSettings::default()).expect("json");
        let clip = serde_json::to_value(aoto_core::ClipLaunchSettings::default()).expect("json");
        let mut expected = session();
        expected["project"]["launch"] = project;
        for at in CLIPS {
            expected.pointer_mut(at).expect(at)["launch"] = clip.clone();
        }
        assert_eq!(upgraded, expected);
        migrate(&mut upgraded);
        assert_eq!(upgraded, expected, "もう一度通しても変わらない");
    }

    #[test]
    fn a_version_8_file_that_already_has_launch_settings_is_refused() {
        let mut project = session();
        project["project"]["launch"] = json!({});
        assert!(check(&project).is_err());
        for at in CLIPS {
            let mut clip = session();
            clip.pointer_mut(at).expect(at)["launch"] = json!({});
            assert!(check(&clip).is_err(), "{at}");
        }
        for kind in ["launch", "clip_launch"] {
            let mut change = session();
            change["history"]["undo"][1]["changes"][0]["type"] = json!(kind);
            assert!(check(&change).is_err(), "{kind}");
        }
    }
}
