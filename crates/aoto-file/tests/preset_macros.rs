//! プリセットの中の、ラックのマクロ。書いて読めば同じに戻り、決まりに合わないものは、わけを言って断る。マクロのないものは、前の版のまま。

#![cfg(test)]

use aoto_core::{
    DeviceKind, DeviceSettings, MacroAim, MacroPlan, ParamId, RackLane, RackPlan,
    MAX_CHAINS_PER_RACK, MAX_CHAIN_NAME_BYTES, MAX_MACROS_PER_RACK, MAX_MACRO_NAME_BYTES,
    MAX_MACRO_TARGETS, MAX_RACKS_PER_HOST,
};
use aoto_file::presets::{decode, encode, Preset, PresetDevice, PresetError, MAX_PRESET_BYTES};
use serde_json::{json, Value};

const SAMPLE: &str = include_str!("fixtures/presets/macros.v4.aotopreset");

fn aim(device: usize, param: ParamId, from: f32, to: f32) -> MacroAim {
    MacroAim {
        device,
        param,
        from,
        to,
    }
}

fn knob(name: &str, value: f32, targets: Vec<MacroAim>) -> MacroPlan {
    MacroPlan {
        name: name.to_owned(),
        value,
        targets,
    }
}

/// 見本を `change` で書き換えたものを、読めないわけ。
fn refused(change: impl FnOnce(&mut Value)) -> PresetError {
    let mut file: Value = serde_json::from_str(SAMPLE).expect("json");
    change(&mut file);
    decode(&file.to_string()).expect_err("refused")
}

/// 版 4 の見本。出したあとは書き換えない。
#[test]
fn the_version_4_sample_with_macros_opens_and_comes_back() {
    let preset = decode(SAMPLE).expect("open");
    let macros: Vec<_> = preset
        .racks()
        .iter()
        .map(|own| own.macros.clone())
        .collect();
    let first = vec![
        knob(
            "Push",
            0.25,
            vec![
                aim(2, ParamId::DriveDb, 0.0, 24.0),
                aim(3, ParamId::CrushRateHz, 20_000.0, 2_000.0),
            ],
        ),
        knob("", 1.0, Vec::new()),
    ];
    let second = vec![knob(
        "Level",
        0.5,
        vec![aim(4, ParamId::GainDb, -12.0, 0.0)],
    )];
    assert_eq!(macros, [first, second]);
    let written = encode(&preset);
    assert_eq!(decode(&written).expect("read back"), preset);
    let written: Value = serde_json::from_str(&written).expect("json");
    let sample: Value = serde_json::from_str(SAMPLE).expect("json");
    assert_eq!(written["version"], 4);
    assert_eq!(written["payload"]["racks"], sample["payload"]["racks"]);
}

/// マクロがなくなれば、版 3 の見本と同じものになる。前の版を名乗るファイルにマクロがあれば、先がなくても、壊れている。
#[test]
fn only_a_preset_with_macros_needs_version_4() {
    let Preset::Chain {
        devices,
        lfos,
        mut racks,
    } = decode(SAMPLE).expect("open")
    else {
        panic!("a chain");
    };
    for own in &mut racks {
        own.macros.clear();
    }
    let plain = Preset::Chain {
        devices,
        lfos,
        racks,
    };
    let old = decode(include_str!("fixtures/presets/racks.v3.aotopreset")).expect("version 3");
    assert_eq!(plain, old);
    let written: Value = serde_json::from_str(&encode(&plain)).expect("json");
    assert_eq!(written["version"], 3);
    assert!(!written.to_string().contains("macros"));
    for left in [
        json!([]),
        json!([{"name": "", "value": 0.0, "targets": []}]),
    ] {
        let why = refused(|file| {
            file["version"] = json!(3);
            file["payload"]["racks"][0]["macros"] = json!([]);
            file["payload"]["racks"][1]["macros"] = left;
        });
        assert!(matches!(why, PresetError::Broken(_)), "{why}");
        assert!(
            why.to_string().contains("unknown field \"macros\""),
            "{why}"
        );
    }
}

/// どの決まりも、プロジェクトのマクロと同じ理由で断る。黙って落とす先はない。
#[test]
fn macros_that_break_a_rule_are_refused_with_the_reason() {
    let own = |key: &str, value: Value| {
        refused(|file| file["payload"]["racks"][1]["macros"][0][key] = value).to_string()
    };
    let target = |key: &str, value: Value| {
        refused(|file| file["payload"]["racks"][1]["macros"][0]["targets"][0][key] = value)
            .to_string()
    };
    let level = json!({"name": "", "value": 0.5, "targets": [{"device": 4, "param": "gain_db", "from": 0.0, "to": 1.0}]});
    let macros =
        |value: Value| refused(|file| file["payload"]["racks"][1]["macros"] = value).to_string();
    for (why, words) in [
        // マクロは、ラックをまたいで数える。
        (
            own("value", json!(1.5)),
            "the value of macro 3 must be between 0 and 1 (macros are counted across all racks)",
        ),
        (
            own("name", json!("x".repeat(MAX_MACRO_NAME_BYTES + 1))),
            "the name of macro 3 is too long",
        ),
        (own("name", json!(1)), "the name of a macro"),
        (
            own("color", json!(1)),
            "a macro has an unknown field \"color\"",
        ),
        (
            own("targets", json!({})),
            "the targets of a macro are not a list",
        ),
        (
            own("targets", json!([[]])),
            "a target of a macro is not a JSON object",
        ),
        // チェーンにはいるが、ラックの外か、別のラックの中。
        (
            refused(|file| {
                file["payload"]["racks"][1]["macros"][0]["targets"][0] =
                    json!({"device": 2, "param": "drive_db", "from": 0.0, "to": 1.0});
            })
            .to_string(),
            "macro 3 turns device 2, which is not in rack 2",
        ),
        (
            target("device", json!(5)),
            "a macro turns a device that is not in the chain",
        ),
        (
            target("device", json!(0)),
            "a macro turns a device that is not in the chain",
        ),
        (
            target("from", json!(-70.5)),
            "the range of gain_db in macro 3 must stay between",
        ),
        (target("to", json!("high")), "the to of a macro"),
        (
            target("depth", json!(1)),
            "a target of a macro has an unknown field \"depth\"",
        ),
        (
            refused(|file| {
                file["payload"]["racks"][0]["macros"][0]["targets"][0]["param"] =
                    json!("distortion");
            })
            .to_string(),
            "distortion",
        ),
        (
            refused(|file| {
                let targets = &mut file["payload"]["racks"][0]["macros"][0]["targets"];
                targets.as_array_mut().expect("targets").reverse();
            })
            .to_string(),
            "macro 1",
        ),
        (
            macros(json!([level, level])),
            "gain_db of device 4 is turned by two macros",
        ),
        (
            macros(json!(vec![
                json!({"name": "", "value": 0.0, "targets": []});
                MAX_MACROS_PER_RACK + 1
            ])),
            "rack 2 has too many macros",
        ),
        (macros(json!({})), "the macros of a rack are not a list"),
    ] {
        assert!(
            why.contains(words) && !why.contains("id:") && !why.contains("newer aoto"),
            "{words}: {why}"
        );
    }
}

/// 知らないパラメータは、壊れているのではなく、新しい aoto のもの。
#[test]
fn a_target_this_version_does_not_know_is_from_a_newer_aoto() {
    let why = refused(|file| {
        file["payload"]["racks"][1]["macros"][0]["targets"][0]["param"] = json!("warmth");
    });
    assert!(matches!(why, PresetError::Newer(_)), "{why}");
    assert!(
        why.to_string().contains("\"warmth\" of the device gain"),
        "{why}"
    );
}

/// いちばん大きい表 (名前は、どの文字も JSON でいちばん長くなるもの) でも、読む大きさの上限の半分に収まる。
#[test]
fn the_largest_macros_stay_well_under_the_limit_of_the_file() {
    let name = "\u{1}".repeat(MAX_CHAIN_NAME_BYTES);
    let filter = DeviceSettings::default_of(DeviceKind::Eq);
    let device = PresetDevice {
        bypassed: false,
        settings: filter,
        sound: None,
        table: None,
        key_left_out: false,
        pads: Vec::new(),
    };
    let linear = |param: &&ParamId| param.descriptor().automation == aoto_core::Automation::Linear;
    let mut params: Vec<ParamId> = DeviceKind::Eq
        .params()
        .iter()
        .filter(linear)
        .copied()
        .collect();
    params.sort_by_key(|own| own.name());
    let macros = |place: usize| -> Vec<MacroPlan> {
        let mut free = (0..3).flat_map(|at| params.iter().map(move |param| (place + at, *param)));
        let own = |_| {
            let targets = free.by_ref().take(MAX_MACRO_TARGETS);
            let targets = targets.map(|(device, param)| match param.descriptor().range {
                aoto_core::Range::Number { min, max, .. } => aim(device, param, min, max),
                aoto_core::Range::Choice { .. } => panic!("{param}"),
            });
            knob(&name, 0.333_333_34, targets.collect())
        };
        (0..MAX_MACROS_PER_RACK).map(own).collect()
    };
    let rack = |rack: usize| RackPlan {
        bypassed: false,
        chains: (0..MAX_CHAINS_PER_RACK)
            .map(|at| RackLane {
                name: name.clone(),
                gain_db: -69.999_99,
                muted: false,
                devices: (at != 0).then_some(rack * 3 + at).into_iter().collect(),
            })
            .collect(),
        macros: macros(rack * 3 + 1),
    };
    let preset = Preset::Chain {
        devices: vec![device; MAX_RACKS_PER_HOST * 3],
        lfos: Vec::new(),
        racks: (0..MAX_RACKS_PER_HOST).map(rack).collect(),
    };
    let turned = preset.racks().iter().flat_map(|own| &own.macros);
    let turned: usize = turned.map(|own| own.targets.len()).sum();
    println!("{turned} targets, {} bytes", encode(&preset).len());
    let written = encode(&preset);
    assert_eq!(decode(&written).expect("read back"), preset);
    assert!(
        (written.len() as u64) * 2 < MAX_PRESET_BYTES,
        "{}",
        written.len()
    );
}
