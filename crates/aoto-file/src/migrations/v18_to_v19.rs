//! 版 18 → 版 19: 1 つの編集の中で、クリップが別のトラックへ移れるようになった (`clip-move`)。
//!
//! 項目は 1 つも増えていないので、版 18 のファイルは、そのまま版 19 のファイルでもある。何も書き換えない。版を上げるのは、
//! 版 18 の aoto が、そういう履歴のあるファイルを「履歴が合わない」壊れたファイルと言わずに、「新しすぎる」と断れるように。
//!
//! 版 18 と書いてあるのに、クリップが別のトラックへ移る編集があるファイルは断る: その版の aoto も断る (クリップの親が変わる)。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 18,
    check: Some(check),
    run: |_| {},
};

/// トラックごと消えたクリップが、いたところ。どのトラックの位置 (1 始まり) とも合わない。
const GONE: u64 = 0;

fn clip_in(change: &Value, side: &str) -> Option<u64> {
    change.get(side)?.get("id")?.as_u64()
}

/// 1 つの編集の中で、スロットから出たクリップと、そのときのトラックの位置。位置は、トラックが増えたり消えたりすれば、ずらす。
#[derive(Default)]
struct Left(Vec<(u64, u64)>);

impl Left {
    /// `change` を追う。別のトラックから出たクリップが入ってきたら false。
    fn follow(&mut self, change: &Value) -> bool {
        let kind = change.get("type").and_then(Value::as_str);
        let Some(track) = change.get("track").and_then(Value::as_u64) else {
            return true;
        };
        match kind {
            Some("slot") => {
                let (before, after) = (clip_in(change, "before"), clip_in(change, "after"));
                if before == after {
                    return true;
                }
                let known = |id| self.0.iter().rev().find(|(left, _)| Some(*left) == id);
                let stays = known(after).is_none_or(|(_, from)| *from == track);
                self.0.extend(before.map(|id| (id, track)));
                stays
            }
            Some("track_added") => {
                for (_, from) in &mut self.0 {
                    if *from != GONE && *from >= track {
                        *from = from.saturating_add(1);
                    }
                }
                true
            }
            Some("track_removed") => {
                for (_, from) in &mut self.0 {
                    if *from == track {
                        *from = GONE;
                    } else if *from > track {
                        *from = from.saturating_sub(1);
                    }
                }
                let clips = change.pointer("/value/clips").and_then(Value::as_array);
                let clips = clips.into_iter().flatten();
                let ids = clips.filter_map(|clip| clip.get("id")?.as_u64());
                self.0.extend(ids.map(|id| (id, GONE)));
                true
            }
            _ => true,
        }
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry, held) in entries.enumerate() {
            let mut left = Left::default();
            let changes = held.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                if !left.follow(change) {
                    return Err(Refusal::Shape(format!(
                        "/history/{side}/{entry}/changes/{index} moves a clip to another track, which that version does not have"
                    )));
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

    fn slot(track: u64, before: Option<u64>, after: Option<u64>) -> Value {
        let clip = |id: Option<u64>| id.map(|id| json!({ "id": id }));
        json!({"type": "slot", "track": track, "scene": 1, "before": clip(before), "after": clip(after)})
    }

    fn accepts(changes: &[Value]) -> bool {
        ["undo", "redo"]
            .map(|side| check(&json!({"history": {side: [{"changes": changes}]}})).is_ok())
            == [true, true]
    }

    #[test]
    fn only_a_clip_that_changes_its_track_within_one_edit_is_refused() {
        assert!(!accepts(&[slot(2, Some(7), None), slot(1, None, Some(7))]));
        // 同じトラックの中、別のクリップ、同じクリップの書き換えは、版 18 でも作れるか、開けた。
        assert!(accepts(&[slot(2, Some(7), None), slot(2, None, Some(7))]));
        assert!(accepts(&[slot(2, Some(7), None), slot(1, None, Some(8))]));
        assert!(accepts(&[
            slot(2, Some(7), Some(7)),
            slot(1, Some(7), Some(7))
        ]));
        let apart = json!({"history": {"undo": [
            {"changes": [slot(2, Some(7), None)]}, {"changes": [slot(1, None, Some(7))]},
        ]}});
        assert_eq!(check(&apart), Ok(()), "あとの検査が、消えた ID として断る");
    }

    #[test]
    fn the_tracks_are_followed_when_their_numbers_shift() {
        let gone = |track: u64, clips: Value| json!({"type": "track_removed", "track": track, "value": {"clips": clips}});
        let added = |track: u64| json!({"type": "track_added", "track": track, "value": {}});
        let out = slot(2, Some(7), None);
        for (between, same, other) in [
            (gone(1, json!([])), 1, 2),
            (gone(3, json!([])), 2, 1),
            (added(1), 3, 2),
            (added(2), 3, 2),
            (added(3), 2, 3),
        ] {
            let ends = |track| accepts(&[out.clone(), between.clone(), slot(track, None, Some(7))]);
            assert_eq!((ends(same), ends(other)), (true, false), "{between}");
        }
        // トラックごと消えたクリップは、どのトラックにも戻れない。
        assert!(!accepts(&[
            gone(2, json!([null, {"id": 7}])),
            slot(2, None, Some(7))
        ]));
        assert!(!accepts(&[out, gone(2, json!([])), slot(2, None, Some(7))]));
    }
}
