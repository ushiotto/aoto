//! 版 7 → 版 8: デバイスの種類に、EQ (`eq`) とサチュレーター (`saturator`) が増えた。
//!
//! 版 7 のファイルは、そのまま版 8 のファイルでもあるので、何も書き換えない。版を上げるのは、逆向きのため: 新しい種類の
//! デバイスを持つファイルを、版 7 までの aoto が「知らない版」として断れるように (版が同じだと、壊れたファイルに見える)。
//!
//! 版 7 と書いてあるのに新しい種類のデバイスがあれば ([`check`])、版 7 の aoto が書いたものではないので断る。

use serde_json::Value;

use super::{Refusal, Step};

pub const STEP: Step = Step {
    from: 7,
    check: Some(check),
    run: |_| {},
};

/// 版 8 で増えた、デバイスの種類。
const NEW_KINDS: [&str; 2] = ["eq", "saturator"];

fn is_new(device: &Value) -> Option<&str> {
    let kind = device.get("kind").and_then(Value::as_str)?;
    NEW_KINDS.contains(&kind).then_some(kind)
}

/// `at` にあるデバイスの並びに、新しい種類がないか。
fn check_devices(devices: Option<&Value>, at: &str) -> Result<(), Refusal> {
    let devices = devices.and_then(Value::as_array).into_iter().flatten();
    for (index, device) in devices.enumerate() {
        check_device(device, &format!("{at}/{index}"))?;
    }
    Ok(())
}

fn check_device(device: &Value, at: &str) -> Result<(), Refusal> {
    is_new(device).map_or(Ok(()), |kind| {
        Err(Refusal::Shape(format!(
            "{at} is a {kind} device, which that version does not have"
        )))
    })
}

fn check(session: &Value) -> Result<(), Refusal> {
    let tracks = session.pointer("/project/tracks").and_then(Value::as_array);
    for (index, track) in tracks.into_iter().flatten().enumerate() {
        check_devices(
            track.get("devices"),
            &format!("/project/tracks/{index}/devices"),
        )?;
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
                check_device(value, &at)?;
                check_devices(value.get("devices"), &format!("{at}/devices"))?;
            }
        }
    }
    Ok(())
}
