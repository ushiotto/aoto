//! プリセットの中のラック。書いて読めば同じに戻り、決まりに合わないものは、読むところで断る。ラックのないものは、前の版のまま。

#![cfg(test)]

use aoto_core::{
    DeviceKind, DeviceSettings, RackLane, RackPlan, MAX_CHAINS_PER_RACK, MAX_CHAIN_NAME_BYTES,
    MAX_RACKS_PER_HOST,
};
use aoto_file::presets::{decode, encode, Preset, PresetDevice, PresetError, MAX_PRESET_BYTES};
use serde_json::{json, Value};

const SAMPLE: &str = include_str!("fixtures/presets/racks.v3.aotopreset");

fn lane(name: &str, gain_db: f32, muted: bool, devices: &[usize]) -> RackLane {
    RackLane {
        name: name.to_owned(),
        gain_db,
        muted,
        devices: devices.to_vec(),
    }
}

/// 見本を `change` で書き換えたもの。
fn changed(change: impl FnOnce(&mut Value)) -> String {
    let mut file: Value = serde_json::from_str(SAMPLE).expect("json");
    change(&mut file);
    file.to_string()
}

fn reason(change: impl FnOnce(&mut Value)) -> String {
    let error = decode(&changed(change)).expect_err("refused");
    assert!(!matches!(error, PresetError::Newer(_)), "{error}");
    error.to_string()
}

/// 版 3 の見本。出したあとは書き換えない。
#[test]
fn the_version_3_sample_with_racks_opens_and_comes_back() {
    let preset = decode(SAMPLE).expect("open");
    let expected = [
        RackPlan {
            bypassed: false,
            macros: Vec::new(),
            chains: vec![
                lane("Dry", 0.0, false, &[]),
                lane("Dirt", -9.5, true, &[2, 3]),
            ],
        },
        RackPlan {
            bypassed: false,
            macros: Vec::new(),
            chains: vec![lane("", 6.0, false, &[4])],
        },
    ];
    assert_eq!(preset.racks(), expected);
    let written = encode(&preset);
    assert_eq!(decode(&written).expect("read back"), preset);
    let written: Value = serde_json::from_str(&written).expect("json");
    let sample: Value = serde_json::from_str(SAMPLE).expect("json");
    assert_eq!(written["version"], 3);
    assert_eq!(written["payload"]["racks"], sample["payload"]["racks"]);
}

/// ラックがなくなれば、版 2 で書く。前の版を名乗るファイルにラックがあれば、壊れている。
#[test]
fn only_a_preset_with_racks_needs_the_new_version() {
    let Preset::Chain { devices, lfos, .. } = decode(SAMPLE).expect("open") else {
        panic!("a chain");
    };
    let racks = Vec::new();
    let plain = encode(&Preset::Chain {
        devices,
        lfos,
        racks,
    });
    let plain: Value = serde_json::from_str(&plain).expect("json");
    assert_eq!(plain["version"], 2);
    assert_eq!(plain["payload"].get("racks"), None);
    for version in [1, 2] {
        let why = reason(|file| file["version"] = json!(version));
        assert!(why.contains("an unknown field \"racks\""), "{why}");
    }
}

/// どの決まりも、プロジェクトのラックと同じ理由で断る。番号は、プリセットの中で数えたもの。
#[test]
fn racks_that_break_a_rule_are_refused_when_read() {
    let rack = |devices: Value| json!({"chains": [{"name": "", "gain_db": 0.0, "muted": false, "devices": devices}]});
    let with = |racks: Value| reason(|file| file["payload"]["racks"] = racks);
    let first = |key: &str, value: Value| {
        reason(|file| file["payload"]["racks"][0]["chains"][1][key] = value)
    };
    for (why, words) in [
        (
            first("devices", json!([2, 2])),
            "device 2 is in rack 1 and in another place",
        ),
        (
            with(json!([rack(json!([2])), rack(json!([2]))])),
            "device 2 is in rack 2 and in another place",
        ),
        (
            first("devices", json!([3, 2])),
            "device 2 is not where rack 1 has it",
        ),
        (first("devices", json!([5])), "rack 1 holds device 5"),
        (first("devices", json!([0])), "rack 1 holds device 0"),
        (first("devices", json!([])), "rack 1 has no device"),
        (
            with(json!([rack(json!([4])), rack(json!([2]))])),
            "rack 2 is listed after a rack",
        ),
        (with(json!([{"chains": []}])), "rack 1 has no device"),
        (
            with(json!(vec![rack(json!([2])); MAX_RACKS_PER_HOST + 1])),
            "at most 4 racks",
        ),
        (
            with(
                json!([{"chains": vec![rack(json!([]))["chains"][0].clone(); MAX_CHAINS_PER_RACK + 1]}]),
            ),
            "rack 1 has too many chains",
        ),
        (
            first("gain_db", json!(6.1)),
            "the gain of rack chain 2 is out of range",
        ),
        // ラックのチェーンは、ラックをまたいで数える。
        (
            reason(|file| file["payload"]["racks"][1]["chains"][0]["gain_db"] = json!(-70.5)),
            "the gain of rack chain 3 is out of range: it must be between -70 and 6 dB (chains are counted across all racks)",
        ),
        (
            first("name", json!("x".repeat(MAX_CHAIN_NAME_BYTES + 1))),
            "bytes (chains are counted across all racks)",
        ),
        (
            first("devices", json!([-1])),
            "the devices of a chain of a rack",
        ),
        (first("muted", json!(1)), "the muted of a chain of a rack"),
        (with(json!({})), "the racks are not a list"),
        (with(json!([[]])), "a rack is not a JSON object"),
        // ラックの中のラックは、書きようがない。
        (
            first("racks", json!([])),
            "a chain of a rack has an unknown field \"racks\"",
        ),
        (
            reason(|file| file["payload"]["racks"][0]["name"] = json!("x")),
            "a rack has an unknown field \"name\"",
        ),
        // 鍵のあるコンプレッサーは、ラックの外にだけある。
        (
            with(json!([rack(json!([1]))])),
            "a compressor in a rack has no key",
        ),
        (
            reason(|file| {
                file["payload"]["devices"][1] =
                    json!({"kind": "instrument", "bypassed": false, "params": {}});
                file["payload"]["devices"][0] =
                    json!({"kind": "scale", "bypassed": false, "params": {}});
            }),
            "only an effect can be in a rack",
        ),
        (
            reason(|file| {
                file["payload"]["kind"] = json!("device");
                file["payload"]["devices"] = json!([file["payload"]["devices"][1]]);
            }),
            "a device preset has no racks",
        ),
    ] {
        assert!(
            why.contains(words) && !why.contains("id:"),
            "{words}: {why}"
        );
    }
}

/// いちばん大きい表 (名前は、どの文字も JSON でいちばん長くなるもの) でも、読む大きさの上限に、デバイスの分を残して収まる。
#[test]
fn the_largest_racks_leave_room_for_the_devices() {
    let name = "\u{1}".repeat(MAX_CHAIN_NAME_BYTES);
    let gain = DeviceSettings::default_of(DeviceKind::Gain);
    let device = PresetDevice {
        bypassed: false,
        settings: gain,
        sound: None,
        table: None,
        key_left_out: false,
        pads: Vec::new(),
    };
    let places = MAX_RACKS_PER_HOST * 3;
    let rack = |rack: usize| RackPlan {
        bypassed: false,
        macros: Vec::new(),
        chains: (0..MAX_CHAINS_PER_RACK)
            .map(|at| match at {
                0 => lane(&name, -69.999_99, false, &[]),
                _ => lane(&name, -69.999_99, false, &[rack * 3 + at]),
            })
            .collect(),
    };
    let preset = Preset::Chain {
        devices: vec![device; places],
        lfos: Vec::new(),
        racks: (0..MAX_RACKS_PER_HOST).map(rack).collect(),
    };
    let written = encode(&preset);
    assert_eq!(decode(&written).expect("read back"), preset);
    assert!(
        (written.len() as u64) * 4 < MAX_PRESET_BYTES,
        "{}",
        written.len()
    );
}

/// 見本の 1 つめのラックだけのもの。
fn alone() -> Value {
    let mut file: Value = serde_json::from_str(SAMPLE).expect("json");
    let payload = &mut file["payload"];
    payload["kind"] = json!("rack");
    let devices = [1, 2].map(|at: usize| payload["devices"][at].clone());
    payload["devices"] = json!(devices);
    let mut rack = payload["racks"][0].clone();
    rack["chains"][1]["devices"] = json!([1, 2]);
    payload["racks"] = json!([rack]);
    if let Some(fields) = payload.as_object_mut() {
        fields.remove("lfos");
    }
    file
}

/// ラック 1 つのプリセットは、書いて読めば同じに戻る。版は、ラックのあるチェーンと同じ。
#[test]
fn a_preset_of_one_rack_comes_back() {
    let preset = decode(&alone().to_string()).expect("open");
    let Preset::Rack {
        devices,
        lfos,
        rack,
    } = &preset
    else {
        panic!("a rack");
    };
    assert_eq!((devices.len(), lfos.len()), (2, 0));
    assert_eq!(rack.chains[1], lane("Dirt", -9.5, true, &[1, 2]));
    let written = encode(&preset);
    assert_eq!(decode(&written).expect("read back"), preset);
    let written: Value = serde_json::from_str(&written).expect("json");
    assert_eq!(written["payload"]["kind"], "rack");
    assert_eq!(written["version"], 3);
}

/// ラックは、ちょうど 1 つ。中のデバイスは、どれもラックの中で、どれもエフェクト。
#[test]
fn a_preset_of_one_rack_holds_that_rack_and_nothing_else() {
    let refused = |change: &dyn Fn(&mut Value)| {
        let mut file = alone();
        change(&mut file["payload"]);
        let error = decode(&file.to_string()).expect_err("refused");
        assert!(!matches!(error, PresetError::Newer(_)), "{error}");
        error.to_string()
    };
    let one = "holds exactly one rack";
    for (why, words) in [
        (refused(&|own| own["racks"] = json!([])), one),
        (
            refused(&|own| {
                own.as_object_mut().expect("fields").remove("racks");
            }),
            one,
        ),
        (
            refused(&|own| own["racks"] = json!([own["racks"][0], own["racks"][0]])),
            one,
        ),
        (
            refused(&|own| own["racks"][0]["chains"][1]["devices"] = json!([1])),
            "a device outside its rack",
        ),
        (
            refused(&|own| {
                own["devices"][0] = json!({"kind": "instrument", "bypassed": false, "params": {}});
            }),
            "only an effect can be in a rack",
        ),
    ] {
        assert!(why.contains(words), "{why:?} does not say {words:?}");
    }
}

/// 切ったラックだけが、版 9 を要る。切っていなければ、前と同じ形で、同じ版。版 8 までを名乗るファイルに項目があれば、壊れている。
#[test]
fn only_a_preset_with_a_bypassed_rack_needs_version_9() {
    let bypassed = changed(|file| {
        file["version"] = json!(9);
        file["payload"]["racks"][1]["bypassed"] = json!(true);
    });
    let preset = decode(&bypassed).expect("open");
    let off: Vec<bool> = preset.racks().iter().map(|own| own.bypassed).collect();
    assert_eq!(off, [false, true]);
    let written = encode(&preset);
    assert_eq!(decode(&written).expect("read back"), preset);
    let written: Value = serde_json::from_str(&written).expect("json");
    assert_eq!(written["version"], 9);
    assert_eq!(written["payload"]["racks"][0].get("bypassed"), None);
    for version in 3..9 {
        let why = reason(|file| {
            file["version"] = json!(version);
            file["payload"]["racks"][1]["bypassed"] = json!(false);
        });
        assert!(
            why.contains("an unknown field \"bypassed\""),
            "{version}: {why}"
        );
    }
    let why = reason(|file| {
        file["version"] = json!(9);
        file["payload"]["racks"][1]["bypassed"] = json!(1);
    });
    assert!(why.contains("the bypassed of a rack"), "{why}");
}
