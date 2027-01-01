//! ヘルプと、値の検査と、`show` が同じことを言う。

use super::*;

/// CLI の定義とヘルプを、テストのスレッド (2 MB) の半分のスタックで組み立てられる。最適化しないビルドの clap は、
/// enum 1 つのサブコマンドを 1 つの関数で組み立てるので、variant が増えると、そのうち、どのテストでもスタックがあふれる。
#[test]
fn the_whole_cli_is_built_and_read_in_a_small_stack() {
    const KIB: usize = 1024;
    eprintln!(
        "このテストが stack overflow で落ちたら、1 つの enum のサブコマンドが多すぎます。\
         いちばん大きい組を、意味の切れ目で 2 つに分けてください (スタックは増やさない)。組があるのは 2 か所: \
         crates/aoto-cli/src/args.rs の Action と、args/ の FileAction・AudioAction などと、\
         crates/aoto-core/src/command.rs の commands!。"
    );
    let small = std::thread::Builder::new().stack_size(KIB << 10);
    let built = small.spawn(|| {
        let help = command().render_long_help().to_string();
        let read = Cli::try_parse_from(["aoto", "tempo-set", "99"]).expect("parse");
        (help, read.action)
    });
    let (help, action) = built.expect("a thread").join().expect("built");
    assert!(help.contains("clip-duplicate"));
    assert_eq!(action, Action::Command(Command::TempoSet { bpm: 99.0 }));
}

#[test]
fn cli_definition_is_valid() {
    Cli::command().debug_assert();
    command().debug_assert();
}

/// 音量の包絡と大きさは、FM でも使うので `amp_*` とも書ける。同じ依頼になり、ヘルプにもその名前がある。
#[test]
fn the_amp_names_mean_the_values_of_the_sampler() {
    let read = |name: &str| {
        let action = parse(&["device-set-param", "1", "1", name, "0.5"]);
        format!("{action:?}")
    };
    let mut sub = command();
    let sub = sub.find_subcommand_mut("device-set-param");
    let help = sub
        .expect("device-set-param")
        .render_long_help()
        .to_string();
    for own in ["attack_ms", "decay_ms", "sustain", "release_ms", "gain_db"] {
        let (amp, stored) = (format!("amp_{own}"), format!("smp_{own}"));
        assert_eq!(read(&amp), read(&stored));
        assert!(help.contains(&amp), "{amp} is not in the help");
    }
}

/// 説明のはじめのかっこに並ぶ名前は、選べる値の名前と、同じ順。書き方の説明が添えてあってもよい。
#[test]
fn the_doc_of_a_choice_names_the_values_it_takes() {
    let mut named = 0;
    for param in ParamId::all() {
        let aoto_core::Range::Choice { choices } = param.descriptor().range else {
            continue;
        };
        // 値が多いので、並べずに、書き方や使い方を説明している。
        if matches!(
            param,
            ParamId::DelaySync | ParamId::ArpRate | ParamId::ScaleType
        ) {
            continue;
        }
        let value = clap::ValueEnum::to_possible_value(&param).expect("a value");
        let doc = value.get_help().expect("a doc").to_string();
        let Some((_, listed)) = doc.split_once(" (") else {
            continue;
        };
        let listed = listed.split(')').next().expect("a list");
        // かっこの中の説明に、ほかのパラメータの名前が出ることがある (arp_style の arp_seed)。
        let mut told: Vec<&str> = Vec::new();
        for own in listed
            .split(|own: char| !own.is_ascii_alphanumeric() && !"_#".contains(own))
            .filter(|own| !own.is_empty() && !ParamId::all().any(|other| other.name() == *own))
        {
            if !told.contains(&own) {
                told.push(own);
            }
        }
        let taken: Vec<&str> = choices.iter().filter_map(|own| own.choice_name()).collect();
        assert_eq!(told, taken, "{param}: {doc}");
        named += 1;
    }
    assert!(named > 20, "{named} docs name their values");
}

/// パラメータの範囲・単位・既定値は、`aoto_core` の表 1 つから来る。ヘルプ・コマンドの検査・`show` の一覧が
/// 食い違わないことを、表の行ごとに確かめる (ヘルプの文は、ここに書いた形と突き合わせる)。
#[test]
fn the_help_validation_and_show_agree_on_every_parameter() {
    let mut sub = command();
    let help = sub
        .find_subcommand_mut("device-set-param")
        .expect("device-set-param")
        .render_long_help()
        .to_string();
    let mut session = aoto_core::Session::default();
    let add = Command::TrackAdd {
        name: "T".to_owned(),
    };
    session.dispatch(&add).expect("track");
    let shown = serde_json::to_value(session.view()).expect("view");
    let shown = shown["parameters"].as_array().expect("parameters").clone();
    assert_eq!(shown.len(), ParamId::all().count());
    // 新しいトラックのチェーンにない種類のデバイスは、その種類の入る部分に挿す。
    for kind in aoto_core::DeviceKind::ALL {
        let track = &session.project().tracks[0];
        if !track.devices.iter().any(|device| device.kind() == kind) {
            let insert = Command::DeviceInsert {
                track: 1.into(),
                position: match kind.part() {
                    aoto_core::ChainPart::Notes => 1,
                    _ => 3,
                },
                kind,
                chain: None,
            };
            session.dispatch(&insert).expect("insert");
        }
    }
    let pad = Command::PadAdd {
        track: 1.into(),
        note: 36,
        asset: None,
        low: None,
        high: None,
        name: None,
    };
    session.dispatch(&pad).expect("a pad");
    let devices = session.project().tracks[0].devices.clone();
    for (param, shown) in ParamId::all().zip(&shown) {
        let parameter = param.descriptor();
        assert_eq!(
            shown,
            &serde_json::to_value(parameter).expect("json"),
            "{param}"
        );
        assert_eq!(shown["id"], param.name());
        // ヘルプの行: 名前、デバイス、取れる値、既定値。
        let row = match parameter.range {
            aoto_core::Range::Number {
                min,
                max,
                off,
                integer,
            } => format!(
                "{}{}between {min} and {max}{}. default {}",
                off.map_or_else(String::new, |off| format!("{off} (off) or ")),
                if integer { "a whole number " } else { "" },
                parameter.unit.suffix(),
                parameter.default,
            ),
            aoto_core::Range::Choice { choices } => format!(
                "one of {}. default {}",
                choices
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
                shown["default"].as_str().expect("choice"),
            ),
        };
        let line = help
            .lines()
            .find(|line| line.split_whitespace().next() == Some(param.name()))
            .unwrap_or_else(|| panic!("{param} がヘルプにありません:\n{help}"));
        assert!(
            line.ends_with(&row),
            "{param}: ヘルプ「{line}」と表「{row}」が合いません"
        );
        // ヘルプにある持ち主のすべてに、書ける。ないものには、書けない。
        let owners = line.trim_end_matches(&row);
        let on_a_device = parameter.pads != aoto_core::PadUse::Only;
        let on_a_pad = parameter.pads != aoto_core::PadUse::Never;
        assert_eq!(owners.contains(parameter.device.name()), on_a_device);
        assert_eq!(owners.trim_end().ends_with("pad"), on_a_pad, "{line}");
        // コマンドの検査: 表の端と既定値は通り、端の外は通らない。
        let mut set = |value: aoto_core::ParamValue| {
            let kinds = devices.iter().map(aoto_core::Device::kind);
            let place = kinds.zip(1..).find(|(kind, _)| *kind == param.device());
            let device = place.expect("a device of every kind").1;
            let mut to = |device: aoto_core::ParamHome| {
                let set = Command::DeviceSetParam {
                    track: 1.into(),
                    device,
                    param,
                    value,
                };
                session.dispatch(&set).is_ok()
            };
            let device = to(device.into());
            let pad = to(aoto_core::PadRef::Position(1).into());
            assert!(on_a_device || !device, "{param}");
            assert!(on_a_pad || !pad, "{param}");
            assert!(!(on_a_device && on_a_pad) || device == pad, "{param}");
            device || pad
        };
        assert!(set(parameter.default), "{param}: 既定値が通りません");
        match parameter.range {
            aoto_core::Range::Number { min, max, off, .. } => {
                assert!(
                    set(min.into()) && set(max.into()),
                    "{param}: 端が通りません"
                );
                let (below, above) = (min - (max - min) / 1024.0, max + (max - min) / 1024.0);
                assert!(!set(above.into()), "{param}: {above} が通ります");
                assert_eq!(set(below.into()), off == Some(below), "{param}: {below}");
                assert!(!set(f32::NAN.into()), "{param}: NaN が通ります");
                if let Some(off) = off {
                    assert!(set(off.into()), "{param}: オフの値が通りません");
                }
            }
            aoto_core::Range::Choice { choices } => {
                assert!(choices.iter().all(|choice| set(*choice)), "{param}");
                assert!(!set(0.0.into()), "{param}: 数が通ります");
            }
        }
    }
}

/// ストリップとマスターの値も同じ: ヘルプ・コマンドの検査・`show` の一覧が、表 1 つから来る。
/// ヘルプに書いてある遅れは、エンジンの遅れ (書き写した数が、古くならないように)。
#[test]
fn the_help_tells_the_latency_of_the_saturator() {
    let mut cli = command();
    let sub = cli.find_subcommand_mut("device-insert").expect("command");
    let help = sub.render_long_help().to_string();
    let latency = aoto_engine::chain::latency(
        &aoto_core::DeviceSettings::default_of(aoto_core::DeviceKind::Saturator),
        aoto_core::SampleRate::clamped(48_000),
    )
    .get();
    let expected = format!("音が {latency} フレーム遅れる");
    assert!(
        help.contains(&expected),
        "「{expected}」がありません:\n{help}"
    );
}

#[test]
fn the_help_validation_and_show_agree_on_every_mix_parameter() {
    let mut sub = command();
    let help = sub.find_subcommand_mut("track-set-mix").expect("command");
    let help = help.render_long_help().to_string();
    let mut session = aoto_core::Session::default();
    let name = "T".to_owned();
    session.dispatch(&Command::TrackAdd { name }).expect("add");
    let shown = serde_json::to_value(session.view()).expect("view");
    for (index, param) in MixParam::ALL.into_iter().enumerate() {
        let row = param.descriptor();
        assert_eq!(
            shown["mix_parameters"][index],
            serde_json::to_value(row).expect("json")
        );
        let line = help
            .lines()
            .find(|line| line.split_whitespace().next() == Some(param.name()));
        let line = line.unwrap_or_else(|| panic!("{param} がヘルプにありません:\n{help}"));
        let (min, max, unit) = (row.min, row.max, row.unit.suffix());
        let end = format!("between {min} and {max}{unit}. default {}", row.default);
        assert!(line.ends_with(&end), "{line}");
        let mut set = |value: f32| {
            let track = 1.into();
            let set = Command::TrackSetMix {
                track,
                param,
                value,
            };
            let accepted = session.dispatch(&set).is_ok();
            if row.master {
                let master = Command::MasterSetVolume { volume_db: value };
                assert_eq!(session.dispatch(&master).is_ok(), accepted, "{value}");
            }
            accepted
        };
        assert!(set(min) && set(max) && set(row.default), "{param}");
        for outside in [min - 0.01, max + 0.01, f32::NAN, f32::INFINITY] {
            assert!(!set(outside), "{param}: {outside} が通ります");
        }
    }
    assert_eq!(shown["mix_parameters"].as_array().map(Vec::len), Some(2));
}

#[test]
fn the_help_validation_and_show_agree_on_every_clip_parameter() {
    let mut sub = command();
    let help = sub.find_subcommand_mut("clip-set-sound").expect("command");
    let help = help.render_long_help().to_string();
    let mut session = aoto_core::Session::default();
    for command in [
        Command::AudioTrackAdd {
            name: "T".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::AssetAdd {
            source: Box::new(aoto_core::AssetSource {
                name: "a.wav".to_owned(),
                content: aoto_core::Identity::from_digest(1_000, [1; 32]),
                channels: 1,
                sample_rate: 48_000,
                frames: 100,
            }),
        },
        Command::ClipSetAudio {
            track: 1.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
    ] {
        session.dispatch(&command).expect("build");
    }
    let shown = serde_json::to_value(session.view()).expect("view");
    for (index, param) in ClipParam::ALL.into_iter().enumerate() {
        let row = param.descriptor();
        assert_eq!(
            shown["clip_parameters"][index],
            serde_json::to_value(row).expect("json")
        );
        let line = help
            .lines()
            .find(|line| line.split_whitespace().next() == Some(param.name()));
        let line = line.unwrap_or_else(|| panic!("{param} がヘルプにありません:\n{help}"));
        let (min, max, unit) = (row.min, row.max, row.unit.suffix());
        let end = format!("between {min} and {max}{unit}. default {}", row.default);
        assert!(line.ends_with(&end), "{line}");
        let mut set = |value: f32| {
            let set = Command::ClipSetSound {
                track: 1.into(),
                scene: 1.into(),
                param,
                value,
            };
            session.dispatch(&set).is_ok()
        };
        assert!(set(min) && set(max) && set(row.default), "{param}");
        for outside in [min - 0.01, max + 0.01, f32::NAN, f32::INFINITY] {
            assert!(!set(outside), "{param}: {outside} が通ります");
        }
    }
    let count = shown["clip_parameters"].as_array().map(Vec::len);
    assert_eq!(count, Some(ClipParam::ALL.len()));
}

#[test]
fn show_lists_the_devices_of_the_master_and_the_help_says_where_they_are() {
    let folder = aoto_cases::Folder::new("master");
    let path = folder.join("song.aoto");
    let run_with = |args: &[&str]| {
        run(&Cli {
            project: path.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        })
    };
    run_with(&["device-insert", "master", "1", "limiter"]).expect("insert");
    run_with(&[
        "device-set-param",
        "master",
        "1",
        "lim_ceiling_db",
        "--",
        "-1",
    ])
    .expect("set");
    let shown = run_with(&["show"]).expect("show");
    let shown: serde_json::Value = serde_json::from_str(&shown).expect("json");
    let limiter = &shown["master"]["devices"][0];
    assert_eq!(limiter["kind"], "limiter");
    assert_eq!(limiter["lim_ceiling_db"], -1.0);
    let error = run_with(&["device-remove", "master", "2"]).expect_err("only one");
    assert!(error.to_string().contains("master"), "{error}");
    let help = |name: &str| {
        let mut cli = Cli::command();
        let found = cli.find_subcommand_mut(name).expect("command");
        found.render_long_help().to_string()
    };
    assert!(help("device-insert").contains("master"));
    assert!(help("master-set-volume").contains("device-insert master"));
    assert!(help("metronome-set-enabled").contains("リミッター"));
}

/// キーの割り当ては、画面にも効く。効かなかったころの断りが、ヘルプに残っていない。
#[test]
fn the_help_of_keys_set_says_how_to_reach_the_open_window() {
    let mut sub = command();
    let help = sub.find_subcommand_mut("keys-set").expect("command");
    let help = help.render_long_help().to_string();
    assert!(help.contains("--live"), "{help}");
    for gone in ["まだ", "既定のキーで動く"] {
        assert!(!help.contains(gone), "{gone}: {help}");
    }
}

/// 割り当てられる先の種類は、どれも `mapping-add` のヘルプに、CLI で書くとおりの形で出ている。
#[test]
fn the_help_of_a_mapping_names_every_kind_of_target() {
    use proptest::strategy::{Strategy, ValueTree};

    let mut sub = command();
    let help = sub.find_subcommand_mut("mapping-add").expect("command");
    let help = help.render_long_help().to_string();
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let targets = aoto_core::strategies::map_target();
    let kinds: std::collections::BTreeSet<String> = (0..600)
        .map(|_| {
            let target = targets.new_tree(&mut runner).expect("a target").current();
            let text = target.to_string();
            match text.split_once('/') {
                Some((kind, _)) => format!("`{kind}/<"),
                None => format!("`{text}`"),
            }
        })
        .collect();
    assert!(kinds.len() >= 15, "{kinds:?}");
    for kind in kinds {
        assert!(
            help.contains(&kind),
            "{kind} がヘルプにありません。MappingAdd の説明 (aoto-core/src/command.rs) に足してください:\n{help}"
        );
    }
}
