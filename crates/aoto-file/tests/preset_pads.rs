//! ドラムのキットのプリセットの形 (版 5)。どの値も、書いて読めば同じに戻り、決まりに合わない表は、理由を言って断る。

#![cfg(test)]

use aoto_core::strategies::param_value;
use aoto_core::{
    AssetSource, DeviceKind, DeviceSettings, Instrument, Pad, PadError, PadPlan, ParamId,
    ParamValue, MAX_PADS_PER_TRACK, MAX_PAD_NAME_BYTES,
};
use aoto_file::presets::{
    decode, encode, Preset, PresetDevice, PresetError, PresetPad, MAX_PRESET_BYTES,
};
use proptest::prelude::*;
use serde_json::{json, Value};

fn sound(number: usize) -> AssetSource {
    // 名前は、指紋の頭の 8 桁から作られる。
    let content = format!("sha256:{number:08x}{:056x}:{}", 0, 1_000_000 + number);
    AssetSource {
        name: format!("sound-{number:08x}.wav"),
        content: content.parse().expect("content"),
        channels: 2,
        sample_rate: 192_000,
        frames: 1_000,
    }
}

fn kit(pads: Vec<PresetPad>) -> Preset {
    let mut settings = DeviceSettings::default_of(DeviceKind::Instrument);
    let drums = ParamValue::Instrument(Instrument::Drums);
    settings.set(ParamId::Instrument, drums).expect("drums");
    Preset::Device(Box::new(PresetDevice {
        bypassed: false,
        settings,
        sound: None,
        table: None,
        key_left_out: false,
        pads,
    }))
}

/// `note` の、どの値もランダムなパッド。
fn pad(note: u8) -> impl Strategy<Value = PresetPad> {
    let values: Vec<_> = Pad::params()
        .map(|param| param_value(param).prop_map(move |value| (param, value)))
        .collect();
    let split = prop_oneof![Just((1, 127)), (1..=64_u8, 64..=127_u8)];
    (".{0,12}", split, values, proptest::option::of(0..4_usize)).prop_map(
        move |(name, strengths, values, own)| {
            let mut plan = PadPlan::new(name, note, strengths);
            for (param, value) in values {
                // 範囲の外の値は、断られて、もとのまま。
                let _ = plan.set(param, param.descriptor().canonical(value));
            }
            PresetPad {
                plan,
                sound: own.map(sound),
                chain: None,
            }
        },
    )
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn a_kit_comes_back_bit_for_bit(
        pads in (0..=120_u8).prop_flat_map(|first| (first..first + 6).map(pad).collect::<Vec<_>>()),
    ) {
        let preset = kit(pads);
        let text = encode(&preset);
        prop_assert!(text.contains("\"version\":5"));
        let back = decode(&text).expect("read back");
        prop_assert_eq!(&back, &preset);
        prop_assert_eq!(encode(&back), text);
        let mut contents: Vec<_> = preset.sounds().iter().map(|own| own.content).collect();
        let found = contents.len();
        contents.sort_unstable();
        contents.dedup();
        prop_assert_eq!(contents.len(), found, "each sound once");
    }
}

/// いちばん大きいキットでも、読む大きさの上限に収まる。
#[test]
fn the_largest_kit_fits_in_a_preset() {
    // JSON で 1 文字が 6 バイトになる名前と、桁のいちばん多い値。
    let name = "\u{1}".repeat(MAX_PAD_NAME_BYTES);
    let pads = (0..MAX_PADS_PER_TRACK).map(|index| {
        let note = 64 + u8::try_from(index).expect("few") % 64;
        let mut plan = PadPlan::new(name.clone(), note, (100, 127));
        for param in Pad::params() {
            let _ = plan.set(param, ParamValue::Number(-0.123_456_79));
            let _ = plan.set(param, ParamValue::Number(0.123_456_79));
        }
        PresetPad {
            plan,
            sound: Some(sound(index)),
            chain: None,
        }
    });
    let preset = kit(pads.collect());
    let text = encode(&preset);
    println!("the largest kit: {} bytes", text.len());
    assert!((text.len() as u64) < MAX_PRESET_BYTES, "{}", text.len());
    assert_eq!(decode(&text).expect("read back"), preset);
}

fn file(version: u32, device: &Value) -> String {
    json!({
        "format": "aoto-preset",
        "version": version,
        "payload": { "kind": "device", "devices": [device] },
    })
    .to_string()
}

fn drums(pads: &Value) -> Value {
    json!({ "kind": "instrument", "bypassed": false, "params": { "instrument": "drums" }, "pads": pads })
}

fn one(note: u32, low: u32, high: u32) -> Value {
    json!({ "name": "p", "note": note, "low": low, "high": high, "params": {} })
}

#[test]
fn a_table_against_the_rules_is_refused_with_its_reason() {
    let refused = |version: u32, device: &Value| decode(&file(version, device)).expect_err("no");
    assert!(decode(&file(5, &drums(&json!([one(36, 1, 127)])))).is_ok());
    let error = refused(4, &drums(&json!([one(36, 1, 127)])));
    assert!(error.to_string().contains("unknown field"), "{error}");
    let rules = [
        (
            json!([one(36, 1, 64), one(36, 64, 127)]),
            "pad 1 plays strengths 1-64",
        ),
        (
            json!([one(38, 1, 127), one(36, 1, 127)]),
            "pad 2 is listed after",
        ),
        (json!([one(128, 1, 127)]), "note of pad 1"),
        (json!([one(36, 0, 127)]), "strengths of pad 1"),
    ];
    for (pads, reason) in rules {
        let error = refused(5, &drums(&pads));
        assert!(matches!(error, PresetError::Pads(_)), "{error}");
        assert!(error.to_string().contains(reason), "{error}");
    }
    let many: Vec<_> = (0..=64).map(|note| one(note, 1, 127)).collect();
    let error = refused(5, &drums(&json!(many)));
    assert_eq!(error, PresetError::Pads(PadError::TooMany));
    let saw =
        json!({ "kind": "instrument", "bypassed": false, "params": {}, "pads": [one(36, 1, 127)] });
    assert!(matches!(refused(5, &saw), PresetError::Broken(_)));
    assert!(matches!(
        refused(5, &drums(&json!([]))),
        PresetError::Broken(_)
    ));
    let mut later = one(36, 1, 127);
    later["params"] = json!({ "pad_of_tomorrow": 1.0 });
    assert!(matches!(
        refused(5, &drums(&json!([later]))),
        PresetError::Newer(_)
    ));
    let mut wild = one(36, 1, 127);
    wild["params"] = json!({ "smp_gain_db": 1_000.0 });
    assert!(matches!(
        refused(5, &drums(&json!([wild]))),
        PresetError::Value(_)
    ));
}

/// ドラムと、そのすぐうしろの、チェーン 2 本のラックの、チェーン全体のプリセット。パッドは `chain` を名指しする。
fn chained(version: u32, chain: &Value, rack: &Value) -> String {
    let mut pad = one(36, 1, 127);
    pad["chain"] = chain.clone();
    let gain = json!({ "kind": "gain", "bypassed": false, "params": {} });
    json!({
        "format": "aoto-preset",
        "version": version,
        "payload": {
            "kind": "chain",
            "devices": [drums(&json!([pad])), gain, gain],
            "racks": [{ "chains": [
                { "name": "", "gain_db": 0.0, "muted": false, "devices": rack },
                { "name": "", "gain_db": 0.0, "muted": true, "devices": [] },
            ] }],
        },
    })
    .to_string()
}

#[test]
fn a_pad_names_a_chain_of_the_rack_right_behind_the_drums() {
    for chain in [1, 2] {
        let text = chained(6, &json!(chain), &json!([2]));
        let preset = decode(&text).expect("a preset");
        assert_eq!(preset.pads()[0].chain, Some(chain));
        let written = encode(&preset);
        assert!(written.contains("\"version\":6"));
        assert_eq!(decode(&written).expect("read back"), preset);
    }
    let refused = |version, chain: Value, rack: Value| {
        let error = decode(&chained(version, &chain, &rack)).expect_err("refused");
        error.to_string()
    };
    assert!(refused(5, json!(1), json!([2])).contains("unknown field"));
    for chain in [json!(0), json!(3)] {
        assert!(refused(6, chain, json!([2])).contains("behind the instrument"));
    }
    // ラックは、音源のすぐうしろではない。
    assert!(refused(6, json!(1), json!([3])).contains("behind the instrument"));
    for chain in [json!(-1), json!(1.5), json!("2"), json!(null)] {
        assert!(refused(6, chain, json!([2])).contains("the chain of a pad"));
    }
    // 音源だけのプリセットに、ラックはない。
    let mut pad = one(36, 1, 127);
    pad["chain"] = json!(1);
    assert!(decode(&file(6, &drums(&json!([pad])))).is_err());
}
