//! 版 40 → 版 41: 線 (クリップのエンベロープと曲の線) と LFO が、FM の比・ずれ・深さを動かせるようになった。
//!
//! 版 40 のファイルは、そのまま版 41 のファイルでもある。版 40 と書いてあるのに、いまの状態・Undo・Redo のどこかに、それを指す線か LFO が
//! あるファイルは断る: その版の aoto も断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 40,
    check: Some(check),
    run: |_| {},
};

/// 版 41 で、線と LFO の先になったもの。
const MOVES: [&str; 3] = ["fm_ratio", "fm_fine", "fm_index"];

fn check(session: &Value) -> Result<(), Refusal> {
    find(session, "").map_or(Ok(()), |at| {
        Err(Refusal::Shape(format!(
            "{at} moves a value of the FM synth, which that version cannot do"
        )))
    })
}

/// 音源の値を指す、線か LFO の先のあるところ。つまみの割り当て (`mapping`) も同じ形で指すが、いつもトラックを言う。
fn find(value: &Value, at: &str) -> Option<String> {
    match value {
        Value::Object(fields) => {
            let is = |key: &str, own: &dyn Fn(&str) -> bool| {
                fields.get(key).and_then(Value::as_str).is_some_and(own)
            };
            let moved = is("type", &|own| own == "device_param")
                && is("param", &|own| MOVES.contains(&own))
                && !fields.contains_key("track");
            if moved {
                return Some(at.to_owned());
            }
            let mut fields = fields.iter();
            fields.find_map(|(key, own)| find(own, &format!("{at}/{key}")))
        }
        Value::Array(items) => {
            let mut items = items.iter().enumerate();
            items.find_map(|(index, own)| find(own, &format!("{at}/{index}")))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::{check, Refusal};

    /// 先を、ファイルのどこかに置く。
    type Place = fn(Value) -> Value;

    /// どこに置いても見つかり、ほかの値と、つまみの割り当ては、版 40 のもの。
    #[test]
    fn a_version_40_file_that_moves_the_fm_synth_is_refused_wherever_it_is() {
        let target = |param: &str| json!({"type": "device_param", "device": 5, "param": param});
        let places: [(&str, Place); 4] = [
            (
                "/project/tracks/0/lines/0/target",
                |own| json!({"project": {"tracks": [{"lines": [{"target": own}]}]}}),
            ),
            (
                "/project/tracks/0/lfos/0/targets/0/target",
                |own| json!({"project": {"tracks": [{"lfos": [{"targets": [{"target": own}]}]}]}}),
            ),
            (
                "/history/undo/0/changes/0/target",
                |own| json!({"history": {"undo": [{"changes": [{"target": own}]}]}}),
            ),
            (
                "/history/redo/0/changes/0/after/target",
                |own| json!({"history": {"redo": [{"changes": [{"after": {"target": own}}]}]}}),
            ),
        ];
        for (at, place) in places {
            for param in super::MOVES {
                let refused = check(&place(target(param)));
                assert!(matches!(refused, Err(Refusal::Shape(why)) if why.starts_with(at)));
            }
            assert_eq!(check(&place(target("cutoff_hz"))), Ok(()));
            let mut mapped = target("fm_index");
            mapped["track"] = json!(1);
            assert_eq!(check(&place(mapped)), Ok(()));
        }
    }
}
