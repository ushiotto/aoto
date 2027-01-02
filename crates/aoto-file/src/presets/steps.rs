//! 前の版のプリセットを、いまの版として読めるかを確かめる手順 ([`STEPS`])。

use serde_json::Value;

use super::{broken, PresetError};

/// 版 `n` (1 始まり) を `n + 1` として読めるか確かめる手順の並び。出したことのある手順は書き換えない。
pub(super) const STEPS: [Step; 9] = [
    without_lfos,
    without_racks,
    without_macros,
    without_pads,
    without_exits,
    without_moving_sources,
    without_own_tables,
    without_bypassed_racks,
    without_note_lfos,
];

pub(super) type Step = fn(&Value) -> Result<(), PresetError>;

/// 版 1 → 2: チェーンに LFO が入るようになった。書き換えるところはない。版 1 に LFO はないので、あれば壊れている。
fn without_lfos(payload: &Value) -> Result<(), PresetError> {
    match payload.get("lfos") {
        Some(_) => Err(broken("the payload has an unknown field \"lfos\"")),
        None => Ok(()),
    }
}

/// 版 2 → 3: チェーンにラックが入るようになった。書き換えるところはない。版 2 にラックはないので、あれば壊れている。
fn without_racks(payload: &Value) -> Result<(), PresetError> {
    match payload.get("racks") {
        Some(_) => Err(broken("the payload has an unknown field \"racks\"")),
        None => Ok(()),
    }
}

/// 版 3 → 4: ラックにマクロが入るようになった。書き換えるところはない。版 3 にマクロはないので、あれば壊れている。
fn without_macros(payload: &Value) -> Result<(), PresetError> {
    let racks = payload.get("racks").and_then(Value::as_array);
    let mut racks = racks.into_iter().flatten();
    if racks.any(|own| own.get("macros").is_some()) {
        return Err(broken("a rack has an unknown field \"macros\""));
    }
    Ok(())
}

/// 版 4 → 5: ドラムの音源にパッドが入るようになった。書き換えるところはない。版 4 にパッドはないので、あれば壊れている。
fn without_pads(payload: &Value) -> Result<(), PresetError> {
    let devices = payload.get("devices").and_then(Value::as_array);
    let mut devices = devices.into_iter().flatten();
    if devices.any(|own| own.get("pads").is_some()) {
        return Err(broken("a device has an unknown field \"pads\""));
    }
    Ok(())
}

/// 版 5 → 6: パッドが、出るチェーンを名指しできるようになった。書き換えるところはない。版 5 に名指しはないので、あれば壊れている。
fn without_exits(payload: &Value) -> Result<(), PresetError> {
    let devices = payload.get("devices").and_then(Value::as_array);
    let pads = devices
        .into_iter()
        .flatten()
        .filter_map(|own| own.get("pads"));
    let mut pads = pads.filter_map(Value::as_array).flatten();
    if pads.any(|own| own.get("chain").is_some()) {
        return Err(broken("a pad has an unknown field \"chain\""));
    }
    Ok(())
}

/// 版 6 → 7: LFO が、音源の値 (FM の比・ずれ・深さ) を動かせるようになった。書き換えるところはない。版 6 の LFO は音源を動かせないので、
/// あれば壊れている。
fn without_moving_sources(payload: &Value) -> Result<(), PresetError> {
    let list = |own: &Value, key: &str| own.get(key).and_then(Value::as_array).cloned();
    let devices = list(payload, "devices").unwrap_or_default();
    let is_source = |target: &Value| {
        let device = target.get("device").and_then(Value::as_u64);
        let index = device.and_then(|own| usize::try_from(own.checked_sub(1)?).ok());
        let device = index.and_then(|index| devices.get(index));
        device.is_some_and(|own| own.get("kind").is_some_and(|kind| kind == "instrument"))
    };
    let lfos = list(payload, "lfos").unwrap_or_default();
    let mut targets = lfos.iter().filter_map(|own| list(own, "targets")).flatten();
    if targets.any(|own| is_source(&own)) {
        return Err(broken("an LFO moves the instrument"));
    }
    Ok(())
}

/// 版 7 → 8: ウェーブテーブルが、音声ファイルから作った表を選べるようになった。書き換えるところはない。版 7 にはないので、あれば壊れている。
fn without_own_tables(payload: &Value) -> Result<(), PresetError> {
    let devices = payload.get("devices").and_then(Value::as_array);
    let own = |device: &Value| {
        let chosen = device.pointer("/params/wt_table");
        device.get("table").is_some() || chosen.is_some_and(|table| table == "own")
    };
    if devices.into_iter().flatten().any(own) {
        return Err(broken("a synth plays a wavetable made from a file"));
    }
    Ok(())
}

/// 版 8 → 9: ラックを、まるごとバイパスできるようになった。書き換えるところはない。版 8 にはないので、あれば壊れている。
fn without_bypassed_racks(payload: &Value) -> Result<(), PresetError> {
    let racks = payload.get("racks").and_then(Value::as_array);
    let mut racks = racks.into_iter().flatten();
    if racks.any(|own| own.get("bypassed").is_some()) {
        return Err(broken("a rack has an unknown field \"bypassed\""));
    }
    Ok(())
}

/// 版 9 → 10: LFO が、ノート 1 つずつの頭から始められるようになった。書き換えるところはない。版 9 にはないので、あれば壊れている。
fn without_note_lfos(payload: &Value) -> Result<(), PresetError> {
    let lfos = payload.get("lfos").and_then(Value::as_array);
    let mut lfos = lfos.into_iter().flatten();
    if lfos.any(|own| own.get("start").is_some()) {
        return Err(broken("an LFO has an unknown field \"start\""));
    }
    Ok(())
}
