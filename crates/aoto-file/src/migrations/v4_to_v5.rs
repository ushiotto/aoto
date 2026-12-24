//! 版 4 → 版 5: トラックの音作りの項目を、デバイスチェーンに移す。
//!
//! 版 4 までは、トラックが音源・歪み・ビットクラッシャー・フィルター・音量を項目として持っていた
//! (`instrument`、`drive_db`、`distortion`、`crush_bits`、`crush_rate_hz`、`filter`、`cutoff_hz`、`resonance`、`gain_db`)。
//! 版 5 では、トラックは `devices` (デバイスの並び) を持ち、値はデバイスの設定値になる。
//!
//! # 手順
//!
//! 0. 書き換える前に: 履歴の `track_settings` の変更に版 4 にない項目があれば、断る ([`unknown_fields`])。
//! 1. **トラック** (いまのプロジェクトと、履歴の `track_added` / `track_removed` が持つトラック) の 9 つの項目を消し、
//!    `devices` に、エンジンが加工していた順の 5 つのデバイスを置く: 音源、歪み、クラッシャー、フィルター、音量。
//!    値は、項目にあった JSON の値をそのまま移す (数を読み直さないので、1 ビットも変わらない)。バイパスはしていない。
//! 2. **デバイスの ID** は `next_id` から配る。同じトラック (同じ `id`) には、ファイルのどこに現れても同じ 5 つの ID を付ける。
//!    配る順は、いまのプロジェクトのトラックの並び順、それから履歴 (`undo` の先頭から、`redo` の先頭から) に現れた順。
//!    `next_id` は、配ったぶんだけ進む。
//! 3. **履歴の `track_settings`** (トラックの設定値の、前とあとの丸ごとの写し) は、違っていた項目ごとの変更にする:
//!    名前は `track_name`、音作りの項目は `param` (トラックの番号、チェーンの中のデバイスの番号、パラメータの名前、前とあとの値)。
//!    違いは、JSON に書いたときの違いで見る (-0.0 と 0.0 は違う値)。何も違わなければ、名前を同じ名前にする `track_name` 1 つにする
//!    (段の数と位置の番号を変えない)。
//!
//! 形が合わない (オブジェクトや配列のはずのところが違う、項目が足りない) ところは、触らずに残す
//! (あとの型つきの読み取りが、場所つきで断る)。`devices` をすでに持つトラックは、版 5 の形なので触らない。
//! 入力だけで結果が決まり、もう一度通しても変わらない。

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use super::Step;

pub const STEP: Step = Step {
    from: 4,
    check: Some(unknown_fields),
    run: migrate,
};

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

/// 版 4 の `track_settings` の変更と、その中の設定値の項目。
const CHANGE: &[&str] = &["type", "track", "before", "after"];
const SETTINGS: &[&str] = &[
    "name",
    "gain_db",
    "drive_db",
    "instrument",
    "distortion",
    "crush_bits",
    "crush_rate_hz",
    "filter",
    "cutoff_hz",
    "resonance",
];

/// 履歴の段 (`undo` と `redo`) を、場所 (JSON pointer) つきで順に。
fn entries(session: &Value) -> impl Iterator<Item = (String, &Value)> {
    ["undo", "redo"].into_iter().flat_map(move |side| {
        let entries = session
            .pointer(&format!("/history/{side}"))
            .and_then(Value::as_array);
        let entries = entries.into_iter().flatten().enumerate();
        entries.map(move |(index, entry)| (format!("/history/{side}/{index}"), entry))
    })
}

/// 履歴の `track_settings` に、版 4 にない項目があれば、その場所を返す。
///
/// `track_settings` は項目ごとの変更に作り直すので、そこにだけある知らない項目は、あとの検査まで届かずに黙って消える。
/// トラックそのものは、知っている項目だけを動かす (知らない項目は残り、型つきの読み取りが断る)。
fn unknown_fields(session: &Value) -> Result<(), String> {
    for (at, entry) in entries(session) {
        let changes = entry.get("changes").and_then(Value::as_array);
        for (index, change) in changes.into_iter().flatten().enumerate() {
            if change.get("type").and_then(Value::as_str) != Some("track_settings") {
                continue;
            }
            let at = format!("{at}/changes/{index}");
            only(change, CHANGE, &at)?;
            for side in ["before", "after"] {
                if let Some(settings) = change.get(side) {
                    only(settings, SETTINGS, &format!("{at}/{side}"))?;
                }
            }
        }
    }
    Ok(())
}

/// `value` がオブジェクトなら、`known` にない項目を探す。
fn only(value: &Value, known: &[&str], at: &str) -> Result<(), String> {
    let unknown = value
        .as_object()
        .and_then(|fields| fields.keys().find(|key| !known.contains(&key.as_str())));
    match unknown {
        Some(key) => Err(format!("{at}/{key}")),
        None => Ok(()),
    }
}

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

/// トラックの ID から、そのチェーンのデバイスに付ける最初の ID。
struct DeviceIds {
    next: u64,
    first: BTreeMap<u64, u64>,
}

impl DeviceIds {
    /// トラック `track` の、最初のデバイスの ID。はじめて見るトラックなら、5 つぶんを配る。
    fn of(&mut self, track: u64) -> u64 {
        *self.first.entry(track).or_insert_with(|| {
            let first = self.next;
            self.next = self.next.saturating_add(KINDS.len() as u64);
            first
        })
    }
}

/// 版 4 のトラックを、版 5 の形にする。項目が足りない・すでに `devices` があるなら、触らない。
fn convert_track(track: &mut Value, ids: &mut DeviceIds) {
    let Some(fields) = track.as_object_mut() else {
        return;
    };
    let complete = PARAMS.iter().all(|(name, _)| fields.contains_key(*name));
    let Some(id) = fields.get("id").and_then(Value::as_u64) else {
        return;
    };
    if fields.contains_key("devices") || !complete {
        return;
    }
    let first = ids.of(id);
    let mut devices: Vec<Map<String, Value>> = (first..)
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

/// `track_settings` の変更を、違っていた項目ごとの変更にする。形が合わなければ `None` (触らない)。
fn split_settings(change: &Value) -> Option<Vec<Value>> {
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
                "type": "param", "track": track, "device": device, "param": param,
                "before": from, "after": to,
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

/// 履歴の段 1 つの変更の並びを、版 5 の形にする。
fn convert_changes(changes: &mut Vec<Value>, ids: &mut DeviceIds) {
    let mut converted = Vec::with_capacity(changes.len());
    for mut change in changes.drain(..) {
        match change.get("type").and_then(Value::as_str) {
            Some("track_added" | "track_removed") => {
                if let Some(track) = change.get_mut("value") {
                    convert_track(track, ids);
                }
                converted.push(change);
            }
            Some("track_settings") => match split_settings(&change) {
                Some(split) => converted.extend(split),
                None => converted.push(change),
            },
            _ => converted.push(change),
        }
    }
    *changes = converted;
}

fn migrate(session: &mut Value) {
    let Some(next) = session.get("next_id").and_then(Value::as_u64) else {
        return;
    };
    let mut ids = DeviceIds {
        next,
        first: BTreeMap::new(),
    };
    let tracks = session
        .pointer_mut("/project/tracks")
        .and_then(Value::as_array_mut);
    for track in tracks.into_iter().flatten() {
        convert_track(track, &mut ids);
    }
    for side in ["undo", "redo"] {
        let entries = session
            .pointer_mut(&format!("/history/{side}"))
            .and_then(Value::as_array_mut);
        for entry in entries.into_iter().flatten() {
            let changes = entry.get_mut("changes").and_then(Value::as_array_mut);
            if let Some(changes) = changes {
                convert_changes(changes, &mut ids);
            }
        }
    }
    if let Some(next_id) = session.get_mut("next_id") {
        *next_id = json!(ids.next);
    }
}
