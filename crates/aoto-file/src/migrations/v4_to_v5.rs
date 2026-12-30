//! 版 4 → 版 5: トラックの音作りの項目を、デバイスチェーンに移す。
//!
//! 版 4 までは、トラックが音源・歪み・ビットクラッシャー・フィルター・音量を項目として持っていた
//! (`instrument`、`drive_db`、`distortion`、`crush_bits`、`crush_rate_hz`、`filter`、`cutoff_hz`、`resonance`、`gain_db`)。
//! 版 5 では、トラックは `devices` (デバイスの並び) を持ち、値はデバイスの設定値になる。
//!
//! # 手順
//!
//! 0. 書き換える前に ([`check`]): ペイロードを版 4 の型で読み、版 4 の aoto と同じ検査を通す ([`crate::v4`])。
//!    版 4 の aoto が断るファイル (版 4 にない項目、範囲の外の値、その時点の状態に合わない履歴、版 5 の形の中身) は、ここで断る。
//!    デバイスに付ける ID が足りることも、ここで確かめる ([`DeviceIds::plan`])。
//! 1. **トラック** (いまのプロジェクトと、履歴の `track_added` / `track_removed` が持つトラック) の 9 つの項目を消し、
//!    `devices` に、エンジンが加工していた順の 5 つのデバイスを置く: 音源、歪み、クラッシャー、フィルター、音量。
//!    値は、項目にあった JSON の値をそのまま移す (数を読み直さないので、1 ビットも変わらない)。バイパスはしていない。
//! 2. **デバイスの ID**。同じトラック (同じ `id`) には、ファイルのどこに現れても同じ 5 つの ID を付ける。
//!    配る順は、いまのプロジェクトのトラックの並び順、それから履歴 (`undo` の先頭から、`redo` の先頭から) に現れた順。
//!    - ふつうは `next_id` から続けて配り、`next_id` は配ったぶんだけ進む。
//!    - それでは `next_id` が上限 ([`aoto_core::MAX_COUNTER`] の次) を超えるとき (版 4 の aoto は、`next_id` が上限いっぱいの
//!      ファイルも開けた) は、**ファイルのどこにも現れない ID** を、小さいほうから配る。`next_id` は進めない。
//!      プロジェクトにも履歴にもない ID なので、どれとも重ならず、履歴をたどっても「消えた ID が戻る」ことにならない
//!      (`next_id` より小さいので、「まだ配っていない ID」にもならない)。
//! 3. **履歴の `track_settings`** (トラックの設定値の、前とあとの丸ごとの写し) は、違っていた項目ごとの変更にする:
//!    名前は `track_name`、音作りの項目は `param` (トラックの ID、デバイスの ID、パラメータの名前、前とあとの値)。
//!    版 4 の変更はトラックを位置で指すので、履歴を古い順にたどって、その時点でその位置にいたトラックの ID を引く。
//!    違いは、JSON に書いたときの違いで見る (-0.0 と 0.0 は違う値)。何も違わなければ、名前を同じ名前にする `track_name` 1 つにする
//!    (段の数と位置の番号を変えない)。前とあとが同じ項目は変更にならないが、その値が版 4 の範囲に入っていることと、
//!    その時点の状態と合っていることは、手順 0 が確かめてある。
//!
//! 入力だけで結果が決まる。足し算は、あふれない (あふれる `next_id` は、手順 0 が断る)。

use std::collections::{BTreeMap, BTreeSet};

use aoto_core::MAX_COUNTER;
use serde_json::{json, Map, Value};

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 4,
    check: Some(check),
    run: migrate,
};

/// 版 4 のファイルとして正しく、デバイスの ID が配れるか。
fn check(session: &Value) -> Result<(), Refusal> {
    crate::v4::check(session)?;
    DeviceIds::plan(session).map(drop)
}

/// 版 4 の音作りの項目と、それを持つデバイス: (項目の名前, チェーンの中のデバイスの番号)。
/// 名前は、版 5 のパラメータの名前でもある。並びは、デバイスの順。
const PARAMS: &[(&str, usize)] = &[
    ("instrument", 1),
    ("drive_db", 2),
    ("distortion", 2),
    ("crush_bits", 3),
    ("crush_rate_hz", 3),
    ("filter", 4),
    ("cutoff_hz", 4),
    ("resonance", 4),
    ("gain_db", 5),
];

/// チェーンのデバイスの種類 (番号の順)。
const KINDS: [&str; 5] = ["instrument", "drive", "crush", "filter", "gain"];

/// 2 つの値が、JSON に書いたときまで同じか (-0.0 と 0.0 は違う)。
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let negative = |n: &serde_json::Number| n.as_f64().map(f64::is_sign_negative);
            x == y && negative(x) == negative(y)
        }
        _ => a == b,
    }
}

/// 履歴の段 (`undo` の先頭から、`redo` の先頭から) の、変更の並び。
fn entries(session: &Value) -> impl Iterator<Item = &Vec<Value>> {
    ["undo", "redo"].into_iter().flat_map(move |side| {
        let entries = session
            .pointer(&format!("/history/{side}"))
            .and_then(Value::as_array);
        let entries = entries.into_iter().flatten();
        entries.filter_map(|entry| entry.get("changes").and_then(Value::as_array))
    })
}

/// 履歴の変更が持つトラック (`track_added` / `track_removed` の `value`)。
fn track_in(change: &Value) -> Option<&Value> {
    let kind = change.get("type").and_then(Value::as_str);
    matches!(kind, Some("track_added" | "track_removed"))
        .then(|| change.get("value"))
        .flatten()
}

fn id_of(item: &Value) -> Option<u64> {
    item.get("id").and_then(Value::as_u64)
}

/// `value` の中の ID すべて (版 4 のペイロードでは、`id` という項目は、どれも何かの ID)。
fn collect_ids(value: &Value, out: &mut BTreeSet<u64>) {
    match value {
        Value::Object(fields) => {
            out.extend(fields.get("id").and_then(Value::as_u64));
            fields.values().for_each(|field| collect_ids(field, out));
        }
        Value::Array(items) => items.iter().for_each(|item| collect_ids(item, out)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// トラックの ID から、そのチェーンのデバイスに付ける ID (デバイスの順)。
struct DeviceIds {
    /// 手順のあとの `next_id`。
    next: u64,
    of: BTreeMap<u64, [u64; KINDS.len()]>,
}

impl DeviceIds {
    /// ファイルに現れるトラックすべてに、デバイスの ID を決める (モジュールの説明の手順 2)。
    ///
    /// # Errors
    ///
    /// `next_id` から続けて配ると上限を超え、しかも、ファイルに現れない ID が `next_id` より下に足りないとき
    /// (ID が 2^53 個ちかく入ったファイル。大きさの上限があるので、実際には作れない)。
    fn plan(session: &Value) -> Result<Self, Refusal> {
        let exhausted = || {
            Refusal::Invalid(
                "this project has run out of ids: its tracks cannot be given device ids".to_owned(),
            )
        };
        let next = session.get("next_id").and_then(Value::as_u64);
        let next =
            next.ok_or_else(|| Refusal::Shape("next_id is not a whole number".to_owned()))?;
        // 現れた順のトラック (同じトラックは 1 度だけ)。
        let current = session.pointer("/project/tracks").and_then(Value::as_array);
        let current = current.into_iter().flatten();
        let recorded = entries(session).flatten().filter_map(track_in);
        let mut tracks = Vec::new();
        for id in current.chain(recorded).filter_map(id_of) {
            if !tracks.contains(&id) {
                tracks.push(id);
            }
        }
        let per_track = u64::try_from(KINDS.len()).map_err(|_| exhausted())?;
        let needed = u64::try_from(tracks.len())
            .ok()
            .and_then(|count| count.checked_mul(per_track))
            .ok_or_else(exhausted)?;
        let limit = MAX_COUNTER + 1;
        let after = next.checked_add(needed).filter(|after| *after <= limit);
        // 続けて配れるなら `next_id` から。配れないなら、ファイルのどこにも現れない ID を、小さいほうから。
        let (mut fresh, next): (Box<dyn Iterator<Item = u64>>, u64) = if let Some(after) = after {
            (Box::new(next..after), after)
        } else {
            let mut used = BTreeSet::new();
            collect_ids(session, &mut used);
            let unused = (1..next).filter(move |id| !used.contains(id));
            (Box::new(unused), next)
        };
        let mut of = BTreeMap::new();
        for track in tracks {
            let mut ids = [0; KINDS.len()];
            for id in &mut ids {
                *id = fresh.next().ok_or_else(exhausted)?;
            }
            of.insert(track, ids);
        }
        Ok(Self { next, of })
    }

    /// トラック `track` の、`device` 番め (1 始まり) のデバイスの ID。
    fn device(&self, track: u64, device: usize) -> Option<u64> {
        let ids = self.of.get(&track)?;
        ids.get(device.checked_sub(1)?).copied()
    }
}

/// 版 4 のトラックを、版 5 の形にする。
fn convert_track(track: &mut Value, ids: &DeviceIds) {
    let Some(chain) = id_of(track).and_then(|id| ids.of.get(&id)) else {
        return;
    };
    let Some(fields) = track.as_object_mut() else {
        return;
    };
    let mut devices: Vec<Map<String, Value>> = chain
        .iter()
        .zip(KINDS)
        .map(|(id, kind)| {
            let device = json!({"id": id, "bypassed": false, "kind": kind});
            device.as_object().cloned().unwrap_or_default()
        })
        .collect();
    for (name, device) in PARAMS {
        let value = fields.remove(*name);
        let device = device.checked_sub(1).and_then(|i| devices.get_mut(i));
        if let (Some(value), Some(device)) = (value, device) {
            device.insert((*name).to_owned(), value);
        }
    }
    let devices = devices.into_iter().map(Value::Object).collect();
    fields.insert("devices".to_owned(), Value::Array(devices));
}

/// `track_settings` の変更を、違っていた項目ごとの変更にする。`track_id` は、その時点でその位置にいるトラックの ID。
/// 形が合わなければ `None` (触らない)。
fn split_settings(change: &Value, track_id: u64, ids: &DeviceIds) -> Option<Vec<Value>> {
    let track = change.get("track")?;
    let before = change.get("before")?.as_object()?;
    let after = change.get("after")?.as_object()?;
    let (name_before, name_after) = (before.get("name")?, after.get("name")?);
    let mut changes = Vec::new();
    if !same(name_before, name_after) {
        changes.push(json!({
            "type": "track_name", "track": track, "before": name_before, "after": name_after,
        }));
    }
    for (param, device) in PARAMS {
        let (from, to) = (before.get(*param)?, after.get(*param)?);
        if !same(from, to) {
            changes.push(json!({
                "type": "param", "track_id": track_id, "device_id": ids.device(track_id, *device)?,
                "param": param, "before": from, "after": to,
            }));
        }
    }
    if changes.is_empty() {
        changes.push(json!({
            "type": "track_name", "track": track, "before": name_before, "after": name_after,
        }));
    }
    Some(changes)
}

/// 変更がトラックを足す・消すものなら、(足すか, 位置 (0 始まり), そのトラックの ID)。
fn track_edit(change: &Value) -> Option<(bool, usize, u64)> {
    let added = match change.get("type").and_then(Value::as_str) {
        Some("track_added") => true,
        Some("track_removed") => false,
        _ => return None,
    };
    let position = change.get("track").and_then(Value::as_u64)?;
    let index = usize::try_from(position).ok()?.checked_sub(1)?;
    Some((added, index, id_of(change.get("value")?)?))
}

/// トラックの並び (ID) に、変更 1 つを適用する。`forward` でなければ、取り消す。
fn follow(order: &mut Vec<u64>, change: &Value, forward: bool) {
    let Some((added, index, id)) = track_edit(change) else {
        return;
    };
    if added == forward {
        if index <= order.len() {
            order.insert(index, id);
        }
    } else if index < order.len() {
        order.remove(index);
    }
}

/// 履歴の段 1 つの変更の並びを、版 5 の形にする。`order` は、この段の前のトラックの並び (ID) で、段のあとの並びに進む。
fn convert_changes(changes: &mut Vec<Value>, order: &mut Vec<u64>, ids: &DeviceIds) {
    let mut converted = Vec::with_capacity(changes.len());
    for mut change in changes.drain(..) {
        follow(order, &change, true);
        let kind = change.get("type").and_then(Value::as_str);
        if kind == Some("track_settings") {
            let position = change.get("track").and_then(Value::as_u64);
            let index =
                position.and_then(|position| usize::try_from(position).ok()?.checked_sub(1));
            let track_id = index.and_then(|index| order.get(index));
            match track_id.and_then(|track_id| split_settings(&change, *track_id, ids)) {
                Some(split) => converted.extend(split),
                None => converted.push(change),
            }
            continue;
        }
        if matches!(kind, Some("track_added" | "track_removed")) {
            if let Some(track) = change.get_mut("value") {
                convert_track(track, ids);
            }
        }
        converted.push(change);
    }
    *changes = converted;
}

fn changes_mut(entry: &mut Value) -> Option<&mut Vec<Value>> {
    entry.get_mut("changes").and_then(Value::as_array_mut)
}

fn migrate(session: &mut Value) {
    // 手順 0 ([`check`]) が同じ計画を立てて、通してある。
    let Ok(ids) = DeviceIds::plan(session) else {
        return;
    };
    let tracks = session
        .pointer_mut("/project/tracks")
        .and_then(Value::as_array_mut);
    let mut order = Vec::new();
    for track in tracks.into_iter().flatten() {
        order.extend(id_of(track));
        convert_track(track, &ids);
    }
    // いまの並びから、いちばん古い状態の並びまで戻る (`undo` を、新しい段から、段の中も逆順に取り消す)。
    for changes in entries(session)
        .take(undo_len(session))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        for change in changes.iter().rev() {
            follow(&mut order, change, false);
        }
    }
    // そこから、古い順に進みながら書き換える: `undo` の先頭から、次に `redo` の末尾 (すぐやり直す段) から。
    let history = session.get_mut("history").and_then(Value::as_object_mut);
    let Some(history) = history else {
        return;
    };
    let undo = history.get_mut("undo").and_then(Value::as_array_mut);
    for changes in undo.into_iter().flatten().filter_map(changes_mut) {
        convert_changes(changes, &mut order, &ids);
    }
    let redo = history.get_mut("redo").and_then(Value::as_array_mut);
    for changes in redo.into_iter().flatten().rev().filter_map(changes_mut) {
        convert_changes(changes, &mut order, &ids);
    }
    if let Some(next_id) = session.get_mut("next_id") {
        *next_id = json!(ids.next);
    }
}

/// `undo` の段の数。
fn undo_len(session: &Value) -> usize {
    let undo = session.pointer("/history/undo").and_then(Value::as_array);
    undo.map_or(0, Vec::len)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 履歴の中でトラックが前に入り、後ろから抜けても、音作りの変更は、そのときその位置にいたトラックを指す。
    #[test]
    fn a_setting_belongs_to_the_track_that_stood_there_at_that_step() {
        let track = |id: u64| {
            let mut track = json!({"id": id, "name": "x"});
            for (param, _) in PARAMS {
                track[*param] = json!(0.0);
            }
            track
        };
        let moved = |kind: &str, at: u64, id: u64| json!({"changes": [{"type": kind, "track": at, "value": track(id)}]});
        let louder = |at: u64| {
            let (before, mut after) = (track(0), track(0));
            after["gain_db"] = json!(1.0);
            let change =
                json!({"type": "track_settings", "track": at, "before": before, "after": after});
            json!({"changes": [change]})
        };
        // はじめは B (11) だけ。その前に A (10) が入り、後ろで C (12) が入って抜ける。やり直すと、A が抜ける。
        let undo = [
            louder(1),
            moved("track_added", 1, 10),
            louder(2),
            moved("track_added", 3, 12),
            louder(3),
            moved("track_removed", 3, 12),
        ];
        let redo = [louder(1), moved("track_removed", 1, 10)];
        let mut session = json!({
            "next_id": 100,
            "project": {"tracks": [track(10), track(11)]},
            "history": {"undo": undo, "redo": redo},
        });
        migrate(&mut session);
        let changes = entries(&session).flatten();
        let settings = changes.filter(|change| change["type"] == "param");
        let of: Vec<_> = settings.map(|change| change["track_id"].as_u64()).collect();
        assert_eq!(of, [11, 11, 12, 11].map(Some));
    }
}
