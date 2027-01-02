//! プリセットのファイルの形。どの種類のデバイスも、どの設定値も、書いて読めば同じに戻り、
//! 形の違うもの・新しい aoto のもの・悪意のあるものは、種類の分かる理由で断る。

#![cfg(test)]

use aoto_core::strategies::param_value;
use aoto_core::{
    Automation, ChainPart, DeviceKind, DeviceSettings, LfoRate, LfoShape, LfoStart, ParamId,
    ParamValue,
};
use aoto_file::presets::{
    decode, encode, Preset, PresetDevice, PresetError, PresetLfo, PresetPull, CURRENT_VERSION,
    FACTORY_PRESETS, MAX_PRESET_BYTES,
};
use proptest::prelude::*;
use serde_json::{json, Value};

fn plain(settings: DeviceSettings) -> PresetDevice {
    PresetDevice {
        bypassed: false,
        settings,
        sound: None,
        table: None,
        key_left_out: false,
        pads: Vec::new(),
    }
}

fn one(settings: DeviceSettings) -> Preset {
    Preset::Device(Box::new(plain(settings)))
}

fn file(kind: &str, devices: &Value) -> String {
    json!({
        "format": "aoto-preset",
        "version": 1,
        "payload": { "kind": kind, "devices": devices },
    })
    .to_string()
}

fn device(kind: &str, params: &Value) -> Value {
    json!({ "kind": kind, "bypassed": false, "params": params })
}

fn refusal(text: &str) -> PresetError {
    decode(text).expect_err("refused")
}

/// `kind` のデバイスの、ランダムな設定値。
fn settings(kind: DeviceKind) -> impl Strategy<Value = DeviceSettings> {
    let values: Vec<_> = kind
        .params()
        .iter()
        .map(|param| param_value(*param))
        .collect();
    values.prop_map(move |values| {
        let mut settings = DeviceSettings::default_of(kind);
        for (param, value) in kind.params().iter().zip(values) {
            // 範囲の外の値は、断られて既定値のまま。-0.0 は、コマンドと同じく 0.0 になる。
            let _ = settings.set(*param, param.descriptor().canonical(value));
        }
        settings
    })
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn every_kind_of_device_comes_back_bit_for_bit(
        all in DeviceKind::ALL.map(settings),
        bypassed: bool,
    ) {
        for settings in all {
            let device = PresetDevice {
                bypassed: bypassed && settings.kind() != DeviceKind::Instrument,
                table: None,
                key_left_out: settings.kind() == DeviceKind::Compressor,
                ..plain(settings)
            };
            let preset = Preset::Device(Box::new(device));
            prop_assert_eq!(decode(&encode(&preset)).expect("read back"), preset);
        }
        let mut chain: Vec<_> = all.into_iter().map(plain).collect();
        chain.sort_by_key(|own| own.settings.kind().part());
        let first = |index: usize| {
            let own: &PresetDevice = &chain[index];
            let mut params = own.settings.kind().params().iter().copied();
            params.find(|param| param.descriptor().automation == Automation::Linear)
        };
        let pulls = (0..chain.len()).filter_map(|index| {
            Some(PresetPull { device: index + 1, param: first(index)?, depth: -0.1 })
        });
        let lfo = |shape, rate| PresetLfo {
            shape,
            rate,
            start: LfoStart::Track,
            phase: 0.3,
            seed: u32::MAX,
            targets: pulls.clone().take(8).collect(),
        };
        let lfos = vec![
            lfo(LfoShape::SampleHold, LfoRate::Hz(0.01)),
            lfo(LfoShape::SawUp, LfoRate::Beats(1.0 / 3.0)),
        ];
        let chain = Preset::Chain { devices: chain, lfos, racks: Vec::new() };
        prop_assert_eq!(decode(&encode(&chain)).expect("read back"), chain);
    }

    /// 切れたもの・1 文字違うものは、読めるか、理由つきで断られるか。落ちない。
    #[test]
    fn damaged_text_never_panics(cut in 0usize..4_000, at in 0usize..4_000, with in "[ -~]") {
        let text = include_str!("fixtures/presets/every-kind.v1.aotopreset");
        let cut: String = text.chars().take(cut).collect();
        if cut.trim_end().len() < text.trim_end().len() {
            prop_assert!(decode(&cut).is_err());
        }
        let mut damaged = text.to_owned();
        let at = at.min(text.len() - 1);
        damaged.replace_range(at..=at, &with);
        let _ = decode(&damaged);
    }
}

/// 版 1 の見本。出したあとは書き換えない: いつまでも、同じ中身として読める。
#[test]
fn the_version_1_sample_of_every_kind_still_opens() {
    let text = include_str!("fixtures/presets/every-kind.v1.aotopreset");
    let Preset::Chain {
        devices,
        lfos,
        racks,
    } = decode(text).expect("open")
    else {
        panic!("a chain");
    };
    assert_eq!(lfos, []);
    let mut kinds: Vec<_> = devices.iter().map(|own| own.settings.kind()).collect();
    kinds.sort_by_key(|kind| kind.name());
    let mut all = DeviceKind::ALL.to_vec();
    // この見本より、あとにできた種類。
    all.retain(|kind| *kind != DeviceKind::Chorus);
    all.sort_by_key(|kind| kind.name());
    assert_eq!(kinds, all);
    let written: Value = serde_json::from_str(text).expect("json");
    let again: Value = serde_json::from_str(&encode(&Preset::Chain {
        devices,
        lfos,
        racks,
    }))
    .expect("json");
    assert_eq!(written["payload"], again["payload"]);
}

/// コーラスの見本。出したあとは書き換えない。
#[test]
fn the_sample_with_a_chorus_still_opens() {
    let text = include_str!("fixtures/presets/chorus.v2.aotopreset");
    let Preset::Chain {
        devices,
        lfos,
        racks,
    } = decode(text).expect("open")
    else {
        panic!("a chain");
    };
    assert_eq!(lfos, []);
    let values = |param| devices[0].settings.get(param).and_then(ParamValue::number);
    assert_eq!(values(ParamId::ChorusRateHz), Some(0.35));
    assert_eq!(values(ParamId::ChorusDepthMs), Some(3.5));
    assert_eq!(values(ParamId::ChorusVoices), Some(4.0));
    assert_eq!(values(ParamId::ChorusSpread), Some(0.75));
    assert_eq!(values(ParamId::ChorusDryBelowHz), Some(90.0));
    assert_eq!(values(ParamId::ChorusMix), Some(0.4));
    assert_eq!(
        encode(&Preset::Chain {
            devices,
            lfos,
            racks
        })
        .trim_end(),
        text.trim_end()
    );
}

/// 版 2 の見本 (LFO のあるチェーン)。出したあとは書き換えない。
#[test]
fn the_version_2_sample_with_lfos_still_opens() {
    let text = include_str!("fixtures/presets/lfos.v2.aotopreset");
    let preset = decode(text).expect("open");
    let own: Vec<_> = preset
        .lfos()
        .iter()
        .map(|lfo| {
            (
                lfo.shape,
                lfo.rate,
                lfo.phase,
                lfo.seed,
                lfo.targets[0].param,
            )
        })
        .collect();
    let expected = [
        (
            LfoShape::Sine,
            LfoRate::Beats(4.0),
            0.0,
            7,
            ParamId::CutoffHz,
        ),
        (
            LfoShape::SampleHold,
            LfoRate::Hz(0.5),
            0.25,
            7,
            ParamId::DriveDb,
        ),
    ];
    assert_eq!(own, expected);
    let written: Value = serde_json::from_str(text).expect("json");
    let again: Value = serde_json::from_str(&encode(&preset)).expect("json");
    assert_eq!(written["payload"], again["payload"]);
}

/// 版 2 の、LFO のあるチェーン。`change` が、LFO を書き換える。
fn swaying(version: u64, change: impl FnOnce(&mut Value)) -> String {
    let mut lfo = json!({
        "shape": "sine",
        "rate": { "beats": 4.0 },
        "phase": 0.0,
        "seed": 1,
        "targets": [{ "device": 2, "param": "cutoff_hz", "depth": 0.5 }],
    });
    change(&mut lfo);
    let devices = [device("drive", &json!({})), device("filter", &json!({}))];
    let payload = json!({ "kind": "chain", "devices": devices, "lfos": [lfo] });
    json!({ "format": "aoto-preset", "version": version, "payload": payload }).to_string()
}

/// チェーンの外を指すもの、動かせない先、範囲の外の値は、断る。知らない形とパラメータは、新しい aoto のもの。
#[test]
fn a_chain_keeps_only_lfos_that_move_what_is_in_it() {
    let good = decode(&swaying(2, |_| {})).expect("open");
    let own = &good.lfos()[0];
    assert_eq!(
        (own.targets[0].device, own.targets[0].param),
        (2, ParamId::CutoffHz)
    );
    // 版 1 に、LFO はない。
    let old = refusal(&swaying(1, |_| {}));
    assert!(old.to_string().contains("unknown field \"lfos\""), "{old}");
    let broken: [fn(&mut Value); 12] = [
        |own| own["targets"][0]["device"] = json!(0),
        |own| own["targets"][0]["device"] = json!(3),
        |own| own["targets"][0]["param"] = json!("filter"),
        |own| own["targets"][0]["depth"] = json!(1.5),
        |own| own["targets"][0]["more"] = json!(1),
        |own| own["targets"] = json!([]),
        |own| own["targets"] = json!([own["targets"][0], own["targets"][0]]),
        |own| own["rate"] = json!({ "hz": 21.0 }),
        |own| own["rate"] = json!(4),
        |own| own["phase"] = json!(-0.5),
        |own| own["seed"] = json!(0.5),
        |own| own["more"] = json!(1),
    ];
    for (at, change) in broken.into_iter().enumerate() {
        let error = refusal(&swaying(2, change));
        assert!(!matches!(error, PresetError::Newer(_)), "{at}: {error}");
    }
    let newer: [fn(&mut Value); 2] = [
        |own| own["shape"] = json!("wobble"),
        |own| own["targets"][0]["param"] = json!("cutoff_khz"),
    ];
    for change in newer {
        let error = refusal(&swaying(2, change));
        assert!(matches!(error, PresetError::Newer(_)), "{error}");
    }
    let device = json!({ "kind": "device", "devices": [device("drive", &json!({}))], "lfos": [] });
    let device = json!({ "format": "aoto-preset", "version": 2, "payload": device });
    refusal(&device.to_string());
}

/// 音源 `source` の値 `param` を動かす LFO のあるチェーン。
fn swaying_source(version: u64, source: &str, param: &str) -> String {
    let lfo = json!({
        "shape": "sine",
        "rate": { "beats": 4.0 },
        "phase": 0.0,
        "seed": 1,
        "targets": [{ "device": 1, "param": param, "depth": 0.5 }],
    });
    let devices = [device("instrument", &json!({ "instrument": source }))];
    let payload = json!({ "kind": "chain", "devices": devices, "lfos": [lfo] });
    json!({ "format": "aoto-preset", "version": version, "payload": payload }).to_string()
}

/// 音源を動かす LFO は、版 7 から。前の aoto は、壊れているとは言わず、新しいものとして断る。音源を動かさないものは、前の版のまま書く。
#[test]
fn an_lfo_on_the_instrument_is_written_as_a_version_older_ones_call_newer() {
    let version = |text: &str| {
        let written: Value =
            serde_json::from_str(&encode(&decode(text).expect("open"))).expect("json");
        written["version"].as_u64()
    };
    for (source, param) in [
        ("fm", "fm_index"),
        ("wavetable", "wt_position"),
        ("analog", "an_cutoff_hz"),
    ] {
        assert_eq!(version(&swaying_source(7, source, param)), Some(7));
        for old in 2..7 {
            let error = refusal(&swaying_source(old, source, param));
            assert!(
                error.to_string().contains("an LFO moves the instrument"),
                "{error}"
            );
        }
    }
    assert_eq!(version(&swaying(2, |_| {})), Some(2));
}

/// ノートの頭から始まる LFO は、版 10 から。前の版と名乗れば断り、トラックの時計のものは、前の版のまま、`start` を書かない。
#[test]
fn an_lfo_from_the_head_of_each_note_is_written_as_a_newer_version() {
    let by_note = |version: u64, param: &str, start: Value| {
        let mut file: Value = serde_json::from_str(&swaying_source(7, "fm", param)).expect("json");
        file["version"] = json!(version);
        file["payload"]["lfos"][0]["start"] = start;
        file.to_string()
    };
    let text = encode(&decode(&by_note(10, "fm_index", json!("note"))).expect("open"));
    let written: Value = serde_json::from_str(&text).expect("json");
    assert_eq!(written["version"], json!(10));
    assert_eq!(written["payload"]["lfos"][0]["start"], json!("note"));
    let plain = encode(&decode(&by_note(10, "fm_index", json!("track"))).expect("open"));
    assert!(
        !plain.contains("\"start\"") && plain.contains("\"version\":7"),
        "{plain}"
    );
    for old in 2..10 {
        let error = refusal(&by_note(old, "fm_index", json!("note"))).to_string();
        let known = old >= 7;
        assert!(error.contains("start") || !known, "{old}: {error}");
    }
    let newer = refusal(&by_note(10, "fm_index", json!("bar")));
    assert!(matches!(newer, PresetError::Newer { .. }), "{newer:?}");
    // 音源のない先は、読むところで断る。
    let mut drive: Value = serde_json::from_str(&swaying(10, |_| {})).expect("json");
    drive["payload"]["lfos"][0]["start"] = json!("note");
    let error = refusal(&drive.to_string()).to_string();
    assert!(error.contains("head of each note"), "{error}");
}

/// シンセを使わないプリセットは、その設定を書かない: 知らない aoto でも読める。使うものは、音源の名前で新しいと分かる。
#[test]
fn a_preset_names_the_values_of_a_synth_only_when_they_were_turned() {
    let written = |params: Value| {
        let text = encode(
            &decode(&file("device", &json!([device("instrument", &params)]))).expect("open"),
        );
        ["fm_", "wt_", "an_"].map(|own| text.contains(own))
    };
    assert_eq!(
        written(json!({ "instrument": "saw" })),
        [false, false, false]
    );
    assert_eq!(
        written(json!({ "instrument": "wavetable" })),
        [false, false, false]
    );
    assert_eq!(written(json!({ "an_sub": 0.5 })), [false, false, true]);
    assert_eq!(written(json!({ "wt_warp": 0.5 })), [false, true, false]);
    assert_eq!(written(json!({ "fm_index": 9.0 })), [true, false, false]);
}

/// あとの版がパラメータを足したとき、前のプリセットでは、それが書かれていない。表の既定値になる。
#[test]
fn a_parameter_the_file_does_not_name_gets_its_default() {
    let text = include_str!("fixtures/presets/before-a-parameter.v1.aotopreset");
    let Preset::Device(device) = decode(text).expect("open") else {
        panic!("a device");
    };
    let named = [ParamId::CompRatio, ParamId::CompThresholdDb];
    for param in DeviceKind::Compressor.params() {
        let value = device.settings.get(*param).expect("value");
        let is_default = value == param.descriptor().default;
        assert_eq!(is_default, !named.contains(param), "{param}");
    }
}

#[test]
fn what_a_newer_aoto_wrote_is_refused_as_newer() {
    let newer = [
        json!({"format": "aoto-preset", "version": CURRENT_VERSION + 1, "new": 1}).to_string(),
        file("bundle", &json!([device("gain", &json!({}))])),
        file("device", &json!([device("vocoder", &json!({}))])),
        file(
            "device",
            &json!([device("gain", &json!({"gain_curve": 1.0}))]),
        ),
        // ほかのデバイスのパラメータも、このデバイスのものではない。
        file(
            "device",
            &json!([device("gain", &json!({"drive_db": 1.0}))]),
        ),
        file(
            "device",
            &json!([device("filter", &json!({"filter": "comb"}))]),
        ),
        file(
            "device",
            &json!([device("instrument", &json!({"instrument": "granular"}))]),
        ),
    ];
    for text in newer {
        let error = refusal(&text);
        assert!(matches!(error, PresetError::Newer(_)), "{text}: {error}");
    }
}

#[test]
fn values_go_through_the_same_table_as_device_set_param() {
    let gain = |value: Value| {
        file(
            "device",
            &json!([device("gain", &json!({"gain_db": value}))]),
        )
    };
    assert!(matches!(refusal(&gain(json!(25.0))), PresetError::Value(_)));
    assert!(matches!(
        refusal(&gain(json!(1e300))),
        PresetError::Value(_) | PresetError::Broken(_)
    ));
    assert!(matches!(
        refusal(&gain(json!("loud"))),
        PresetError::Broken(_)
    ));
    assert!(matches!(refusal(&gain(json!([1]))), PresetError::Broken(_)));
    let bits = file(
        "device",
        &json!([device("crush", &json!({"crush_bits": 7.5}))]),
    );
    assert!(matches!(refusal(&bits), PresetError::Value(_)));
    let choice = file("device", &json!([device("filter", &json!({"filter": 1}))]));
    assert!(decode(&choice).is_err());
}

#[test]
fn a_shape_that_is_not_a_chain_is_refused() {
    let own = |kind: &str| device(kind, &json!({}));
    let mut bypassed = own("instrument");
    bypassed["bypassed"] = json!(true);
    let mut unknown = own("gain");
    unknown["note"] = json!("hi");
    let mut key = own("gain");
    key["key_left_out"] = json!(true);
    // どれも、`sampler` の音のどこか 1 か所だけが違う。
    let wave = |sha256: &str| {
        json!({"content": {"sha256": sha256, "bytes": 1_000},
            "channels": 1, "sample_rate": 48_000, "frames": 400})
    };
    let with = |kind: &str, sound: Value| {
        let mut own = own(kind);
        own["sound"] = sound;
        own
    };
    let sampler = with("instrument", wave(&"a".repeat(64)));
    let sound = with("gain", wave(&"a".repeat(64)));
    let hostile = with("instrument", wave("../../../x"));
    let mut named = wave(&"a".repeat(64));
    named["name"] = json!("/Users/alice/tone.wav");
    let named = with("instrument", named);
    let refused = [
        file("device", &json!([])),
        file("device", &json!([own("gain"), own("gain")])),
        file("chain", &json!([own("instrument"), own("instrument")])),
        file("chain", &json!([bypassed])),
        file("chain", &json!([own("gain"), own("instrument")])),
        file("chain", &json!([own("instrument"), own("scale")])),
        file("chain", &json!([own("scale"), own("gain")])),
        file("chain", &json!(vec![own("gain"); 16])),
        file("chain", &json!(vec![own("gain"); 5_000])),
        file("chain", &json!([unknown])),
        file("chain", &json!([key])),
        file("chain", &json!([sound])),
        file("chain", &json!([hostile])),
        file("chain", &json!([named])),
        file("chain", &json!({"0": own("gain")})),
        String::new(),
        "[]".to_owned(),
        "[".repeat(100_000),
        json!({"format": "aoto", "version": 1, "payload": {}}).to_string(),
        json!({"format": "aoto-preset", "version": 0, "payload": {}}).to_string(),
        json!({"format": "aoto-preset", "version": 1.5, "payload": {}}).to_string(),
        // 同じ項目が 2 つあるもの。どちらを読むかで、違うプリセットになる。
        r#"{"format":"aoto-preset","version":1,"version":1,"payload":{"kind":"chain","devices":[]}}"#
            .to_owned(),
        file("chain", &json!([])).replacen('{', "{\"extra\":1,", 1),
    ];
    for text in refused {
        let error = refusal(&text);
        let start: String = text.chars().take(200).collect();
        assert!(matches!(error, PresetError::Broken(_)), "{start}: {error}");
    }
    let sampler = decode(&file("chain", &json!([sampler]))).expect("a sampler");
    assert!(sampler.sound().is_some());
    let full = vec![own("gain"); 15];
    assert!(decode(&file("chain", &json!(full))).is_ok());
    assert!(decode(&file("chain", &json!([]))).is_ok());
}

/// いちばん大きいチェーンでも、読む大きさの上限に収まる。
#[test]
fn the_largest_chain_fits_the_size_limit() {
    let longest = |kind: &DeviceKind| encode(&one(DeviceSettings::default_of(*kind))).len();
    let largest = DeviceKind::ALL.iter().map(longest).max().expect("kinds");
    assert!((largest as u64) * 2 * 16 < MAX_PRESET_BYTES);
}

#[test]
fn the_presets_that_come_with_aoto_are_readable_and_need_no_sound() {
    assert!(FACTORY_PRESETS.len() <= 20);
    assert!(FACTORY_PRESETS.is_sorted_by_key(|(name, _)| *name));
    for (name, text) in FACTORY_PRESETS {
        let preset = decode(text).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(name.starts_with("factory:"));
        assert!(preset.sound().is_none(), "{name}");
        let rest = preset
            .devices()
            .iter()
            .map(|own| own.settings.kind().part());
        assert!(rest.is_sorted_by_key(|part: ChainPart| part), "{name}");
    }
}

/// 理由に、ファイルの中身を丸ごと写さない: 一覧は、読めない理由を何千も並べる。
#[test]
fn a_reason_stays_short_whatever_the_file_says() {
    let long = "x".repeat(200_000);
    let mut choice = device("filter", &json!({}));
    choice["params"]["filter"] = json!(long);
    let mut shape = device("gain", &json!({}));
    shape["params"]["gain_db"] = json!([long]);
    let mut field = device("gain", &json!({}));
    field[&long] = json!(1);
    let mut param = device("gain", &json!({}));
    param["params"][&long] = json!(1);
    for text in [
        file(&long, &json!([])),
        file("chain", &json!([device(&long, &json!({}))])),
        file("chain", &json!([choice])),
        file("chain", &json!([shape])),
        file("chain", &json!([field])),
        file("chain", &json!([param])),
    ] {
        let reason = refusal(&text).to_string();
        assert!(reason.chars().count() < 400, "{} letters", reason.len());
    }
}
