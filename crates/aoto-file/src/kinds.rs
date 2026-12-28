//! デバイスの種類が増えた版への手順が使う検査: 前の版のファイルに、その版にない種類のデバイスがないか。

use serde_json::Value;

use crate::migrations::Refusal;

fn is_new<'a>(device: &'a Value, kinds: &[&str]) -> Option<&'a str> {
    let kind = device.get("kind").and_then(Value::as_str)?;
    kinds.contains(&kind).then_some(kind)
}

/// `at` にあるデバイスの並びに、新しい種類がないか。
fn check_devices(devices: Option<&Value>, kinds: &[&str], at: &str) -> Result<(), Refusal> {
    let devices = devices.and_then(Value::as_array).into_iter().flatten();
    for (index, device) in devices.enumerate() {
        check_device(device, kinds, &format!("{at}/{index}"))?;
    }
    Ok(())
}

fn check_device(device: &Value, kinds: &[&str], at: &str) -> Result<(), Refusal> {
    is_new(device, kinds).map_or(Ok(()), |kind| {
        Err(Refusal::Shape(format!(
            "{at} is a {kind} device, which that version does not have"
        )))
    })
}

/// 現在の、デバイスの並びを持つものすべて (トラックとマスター) と、その場所。
fn hosts(session: &Value) -> impl Iterator<Item = (String, &Value)> {
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    let tracks = tracks.into_iter().flatten().enumerate();
    let tracks = tracks.map(|(index, track)| (format!("/project/tracks/{index}"), track));
    let master = session.pointer("/project/master");
    tracks.chain(master.map(|master| ("/project/master".to_owned(), master)))
}

/// 現在のチェーンにも、履歴 (足した・消したデバイスとトラック) にも、`kinds` のデバイスがないか。
pub fn refuse(session: &Value, kinds: &[&str]) -> Result<(), Refusal> {
    for (at, host) in hosts(session) {
        check_devices(host.get("devices"), kinds, &format!("{at}/devices"))?;
    }
    for side in ["undo", "redo"] {
        let entries = session.pointer(&format!("/history/{side}"));
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        for (entry_index, entry) in entries.enumerate() {
            let changes = entry.get("changes").and_then(Value::as_array);
            for (index, change) in changes.into_iter().flatten().enumerate() {
                // 足した・消したトラック (デバイスの並びを持つ) か、足した・消したデバイスそのもの。
                let at = format!("/history/{side}/{entry_index}/changes/{index}/value");
                let Some(value) = change.get("value") else {
                    continue;
                };
                check_device(value, kinds, &at)?;
                check_devices(value.get("devices"), kinds, &format!("{at}/devices"))?;
            }
        }
    }
    Ok(())
}
