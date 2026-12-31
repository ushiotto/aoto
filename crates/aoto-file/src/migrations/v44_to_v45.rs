//! 版 44 → 版 45: 配置を分けた右のノートが、もとのノートの ID (`stem`) を持つ。
//!
//! ハットの雑音はノートの名前で決まるので、名前のない右は、左がなくなってから開き直すと、違う雑音になっていた。
//!
//! 前の版のファイルで、もとが分かるのは 2 通り。どちらでもないものは、項目のないまま (前の版が、開き直したときに鳴らしていた音のまま):
//!
//! - 分けた段が、履歴に残っている: その変更が置いた、同じ株・同じ頭・同じ中身の、すぐ左のもの。
//! - 左が、同じ中身のまま、まだ同じトラックにある。
//!
//! 名前は ID ごとに 1 つに決め、いまの状態にも履歴にも、同じ ID のノートすべてに書く: Undo と Redo が、書いてある状態に戻る。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 44,
    check: Some(check),
    run: name_the_notes,
};

/// 版 44 の、1 拍の tick の数。
const TICKS_PER_BEAT: f64 = 9_676_800.0;

fn is_note(fields: &serde_json::Map<String, Value>) -> bool {
    fields.contains_key("pitch") && fields.contains_key("velocity")
}

fn has_named_notes(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            (is_note(fields) && fields.contains_key("stem")) || fields.values().any(has_named_notes)
        }
        Value::Array(items) => items.iter().any(has_named_notes),
        _ => false,
    }
}

fn check(session: &Value) -> Result<(), Refusal> {
    if has_named_notes(session) {
        return Err(Refusal::Shape(
            "a note says which note it was split from, which that version cannot do".to_owned(),
        ));
    }
    Ok(())
}

fn id_of(value: &Value) -> Option<u64> {
    value.get("id")?.as_u64()
}

/// 分けた配置の仲間: 株と、頭の位置 (tick)。分けていないものには、ない。
fn family(placement: &Value) -> Option<(u64, i64)> {
    let ticks = |key: &str| {
        let beats = placement.get(key)?.as_f64()?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "ちょうどの tick の拍だけが、この版のファイルに書ける"
        )]
        Some((beats * TICKS_PER_BEAT).round() as i64)
    };
    let head = ticks("start")?.saturating_sub(ticks("offset")?);
    Some((placement.get("stem")?.as_u64()?, head))
}

/// 2 つのクリップの、同じ中身のノートの組。中身が違えば、ない。
fn twins(right: &Value, left: &Value) -> Option<Vec<(u64, u64)>> {
    let notes = |clip: &Value| clip.get("notes").and_then(Value::as_array).cloned();
    let bits = |value: &Value, key: &str| Some(value.get(key)?.as_f64()?.to_bits());
    let (own, other) = (notes(right)?, notes(left)?);
    if own.len() != other.len() || bits(right, "length_beats")? != bits(left, "length_beats")? {
        return None;
    }
    let pairs = own.iter().zip(&other);
    pairs
        .map(|(own, other)| {
            let same = |key: &str| Some(bits(own, key)? == bits(other, key)?);
            let same = same("pitch")? && same("velocity")? && same("start")? && same("length")?;
            same.then_some((id_of(own)?, id_of(other)?))
        })
        .collect()
}

/// 右のノートの ID から、左のノートの ID へ。
#[derive(Default)]
struct Names {
    left: BTreeMap<u64, u64>,
    /// 分けたところを見たクリップ。
    seen: BTreeSet<u64>,
}

impl Names {
    /// `placements` (始まりの順) のうち、`old` にないクリップを、すぐ左の仲間と組にする。
    fn pair(&mut self, placements: &[Value], old: &BTreeSet<u64>) {
        let mut kin: BTreeMap<(u64, i64), &Value> = BTreeMap::new();
        for own in placements {
            let Some((family, clip)) = family(own).zip(own.get("clip")) else {
                continue;
            };
            let left = kin.insert(family, clip);
            let Some((left, id)) = left.zip(id_of(clip)) else {
                continue;
            };
            if id == family.0 || old.contains(&id) || self.seen.contains(&id) {
                continue;
            }
            if let Some(pairs) = twins(clip, left) {
                self.seen.insert(id);
                self.left.extend(pairs);
            }
        }
    }

    /// 履歴の変更 1 つが分けたもの。
    fn read_change(&mut self, change: &Value) {
        let list = |key: &str| change.get(key).and_then(Value::as_array);
        if let Some((removed, added)) = list("removed").zip(list("added")) {
            let old = removed.iter().filter_map(|own| id_of(own.get("clip")?));
            self.pair(added, &old.collect());
        }
    }

    /// `value` の中の、トラックの曲すべて。
    fn read_songs(&mut self, value: &Value) {
        match value {
            Value::Object(fields) => {
                if let Some(song) = fields.get("song").and_then(Value::as_array) {
                    self.pair(song, &BTreeSet::new());
                }
                fields.values().for_each(|own| self.read_songs(own));
            }
            Value::Array(items) => items.iter().for_each(|own| self.read_songs(own)),
            _ => {}
        }
    }

    /// いちばんもとのノート。
    fn of(&self, note: u64) -> Option<u64> {
        let mut origin = *self.left.get(&note)?;
        let mut passed = BTreeSet::from([note]);
        while let Some(left) = self.left.get(&origin) {
            // 手で書いたファイルの輪。もとは決まらない。
            if !passed.insert(origin) {
                return None;
            }
            origin = *left;
        }
        Some(origin)
    }

    fn write(&self, value: &mut Value) {
        match value {
            Value::Object(fields) => {
                if is_note(fields) {
                    let id = fields.get("id").and_then(Value::as_u64);
                    if let Some(origin) = id.and_then(|id| self.of(id)) {
                        fields.insert("stem".to_owned(), origin.into());
                    }
                    return;
                }
                fields.values_mut().for_each(|own| self.write(own));
            }
            Value::Array(items) => items.iter_mut().for_each(|own| self.write(own)),
            _ => {}
        }
    }
}

fn name_the_notes(session: &mut Value) {
    let mut names = Names::default();
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        let changes = entries.filter_map(|entry| entry.get("changes")?.as_array());
        changes.flatten().for_each(|own| names.read_change(own));
    }
    names.read_songs(session);
    if !names.left.is_empty() {
        names.write(session);
    }
}
