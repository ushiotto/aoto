//! デバイスチェーンとパラメータの表の決まり。
//!
//! パラメータの範囲・単位・既定値は、[`ParamId::descriptor`] の表 1 か所にだけ書いてある。ここは、その表が
//! 自分自身と食い違っていないこと (既定値が範囲に入っている、デバイスとパラメータが互いを指している、...) と、
//! コマンドがその表のとおりに値を断ること (範囲の外・NaN・そのデバイスにないパラメータは、型のあるエラーで、何も変えない) を見る。
//!
//! 同じ表を CLI のヘルプと `show` が使っていることは `aoto-cli` のテストが、TypeScript の表と同じであることは
//! `aoto-ipc/tests/parameter_table.rs` (`check.sh types`) が見る。

#![cfg(test)]

use std::collections::BTreeSet;

use aoto_core::{
    Catalog, ChainError, ChainPart, Command, CommandError, Device, DeviceKind, DeviceSettings, Pad,
    PadUse, ParamError, ParamId, ParamValue, Range, Session, LEGACY_CHAIN, MAX_DEVICES_PER_TRACK,
    MAX_HISTORY_DEVICES,
};

/// 1 トラックだけのセッション。チェーンは、新しいトラックの並び (`LEGACY_CHAIN`)。
fn one_track() -> Session {
    let mut session = Session::default();
    session
        .dispatch(&Command::TrackAdd {
            name: "Voice".to_owned(),
        })
        .expect("track");
    session
}

/// 1 トラックだけのセッションと、その中の `kind` のデバイスの番号。新しいトラックにない種類なら、挿せる位置の端に挿す。
fn one_track_with(kind: DeviceKind) -> (Session, usize) {
    let mut session = one_track();
    if !LEGACY_CHAIN.contains(&kind) {
        session
            .dispatch(&Command::DeviceInsert {
                track: 1.into(),
                position: match kind.part() {
                    ChainPart::Notes => 1,
                    _ => LEGACY_CHAIN.len() + 1,
                },
                kind,
                chain: None,
            })
            .expect("insert");
    }
    let index = devices(&session)
        .iter()
        .position(|device| device.kind() == kind);
    (session, index.expect("the device") + 1)
}

fn devices(session: &Session) -> &[Device] {
    &session.project().tracks[0].devices
}

fn json(session: &Session) -> String {
    serde_json::to_string(session).expect("json")
}

fn set(device: usize, param: ParamId, value: ParamValue) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: device.into(),
        param,
        value,
    }
}

/// `command` が断られ、セッション (プロジェクトも履歴も) が 1 バイトも変わらないこと。断った理由を返す。
fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = json(session);
    let error = session
        .dispatch(command)
        .expect_err(&format!("{command:?} が通りました"));
    assert_eq!(
        json(session),
        before,
        "{command:?} は断られたのに、何かを変えました"
    );
    error
}

/// デバイスが持つパラメータ。残りは、ドラムのパッドだけのもの (`tests/pads.rs`)。
fn of_devices() -> impl Iterator<Item = ParamId> {
    ParamId::all().filter(|param| param.descriptor().pads != PadUse::Only)
}

/// 範囲のすぐ外の数 (となりの f32)。
fn just_outside(min: f32, max: f32) -> [f32; 2] {
    [min.next_down(), max.next_up()]
}

#[test]
fn the_parameter_table_agrees_with_itself() {
    let all: Vec<ParamId> = ParamId::all().collect();
    let names: BTreeSet<&str> = all.iter().map(|param| param.name()).collect();
    assert_eq!(names.len(), all.len(), "同じ名前のパラメータがあります");

    // デバイスとパラメータは、互いを指している (どのパラメータも、ちょうど 1 つのデバイスのもの)。
    let owned: Vec<ParamId> = DeviceKind::ALL
        .iter()
        .flat_map(|kind| kind.params().iter().copied())
        .collect();
    // パッドは、自分だけのパラメータと、サンプラーのパラメータを持つ。
    let pads: BTreeSet<&str> = Pad::params().map(ParamId::name).collect();
    for param in &all {
        let use_of = param.descriptor().pads;
        let on_a_device = owned.contains(param);
        let on_a_pad = pads.contains(param.name());
        let expected = match (on_a_device, on_a_pad) {
            (true, false) => PadUse::Never,
            (true, true) => PadUse::Both,
            (false, true) => PadUse::Only,
            (false, false) => panic!("{param} は、だれも持っていません"),
        };
        assert_eq!(use_of, expected, "{param}");
    }
    assert_eq!(owned.len(), of_devices().count());
    assert!(owned
        .iter()
        .map(|param| param.name())
        .collect::<BTreeSet<_>>()
        .is_subset(&names));
    for kind in DeviceKind::ALL {
        for param in kind.params() {
            assert_eq!(param.device(), kind, "{param}");
        }
    }

    for param in all {
        let descriptor = param.descriptor();
        assert_eq!(descriptor.id, param);
        assert_eq!(descriptor.device, param.device());
        assert_ne!(descriptor.label, "");
        // JSON での名前、CLI での名前 (`Display`)、`name()` は同じ。
        assert_eq!(serde_json::json!(param), serde_json::json!(param.name()));
        assert_eq!(param.to_string(), param.name());
        // 既定値は範囲に入っていて、新しく挿したデバイスはその値を持つ。
        descriptor
            .check(descriptor.default)
            .unwrap_or_else(|error| panic!("{param} の既定値が範囲の外です: {error}"));
        assert_eq!(
            DeviceSettings::default_of(param.device()).get(param),
            (descriptor.pads != PadUse::Only).then_some(descriptor.default),
            "{param}"
        );
        match descriptor.range {
            Range::Number { min, max, off, .. } => {
                assert!(min < max, "{param}");
                assert!(min.is_finite() && max.is_finite(), "{param}");
                assert!(descriptor.default.number().is_some(), "{param}");
                if let Some(off) = off {
                    assert!(
                        !(min..=max).contains(&off),
                        "{param}: オフの値が範囲の中にあるなら、off と書く意味がありません"
                    );
                }
            }
            Range::Choice { choices } => {
                assert!(choices.len() > 1, "{param}");
                let names: BTreeSet<_> = choices.iter().map(|c| c.choice_name()).collect();
                assert_eq!(names.len(), choices.len(), "{param}: 同じ名前の選択肢");
                for choice in choices {
                    // CLI での書き方 (名前) から、同じ値に戻る。
                    let name = choice.choice_name().expect("a choice has a name");
                    assert_eq!(name.parse::<ParamValue>().ok(), Some(*choice), "{param}");
                    assert_eq!(choice.to_string(), name);
                }
            }
        }
    }
    // `show` に出る表は、同じ表。
    let listed = serde_json::to_value(Catalog).expect("json");
    let expected: Vec<_> = ParamId::all().map(ParamId::descriptor).collect();
    assert_eq!(listed, serde_json::to_value(expected).expect("json"));
    assert_eq!(Catalog::descriptors().count(), ParamId::all().count());
}

/// 新しいトラックのチェーンは、版 4 までのエンジンが音を加工していた順 (音源、歪み、クラッシャー、フィルター、音量)。
#[test]
fn a_new_track_holds_the_devices_in_the_order_the_engine_used_to_apply_them() {
    let session = one_track();
    let kinds: Vec<DeviceKind> = devices(&session).iter().map(Device::kind).collect();
    assert_eq!(kinds, LEGACY_CHAIN);
    assert_eq!(
        kinds,
        [
            DeviceKind::Instrument,
            DeviceKind::Drive,
            DeviceKind::Crush,
            DeviceKind::Filter,
            DeviceKind::Gain
        ]
    );
    let ids: BTreeSet<_> = devices(&session).iter().map(|device| device.id).collect();
    assert_eq!(ids.len(), kinds.len());
    assert!(devices(&session).iter().all(|device| !device.bypassed));
}

#[test]
fn every_parameter_accepts_its_range_and_refuses_everything_else_without_changing_anything() {
    for param in of_devices() {
        let (mut session, home) = one_track_with(param.device());
        let descriptor = param.descriptor();
        let allowed = descriptor.allowed();
        let accept = |session: &mut Session, value: ParamValue| {
            session
                .dispatch(&set(home, param, value))
                .unwrap_or_else(|error| panic!("{param} = {value}: {error}"));
            assert_eq!(devices(session)[home - 1].settings.get(param), Some(value));
        };
        match descriptor.range {
            Range::Number {
                min,
                max,
                off,
                integer,
            } => {
                for value in [Some(min), Some(max), off].into_iter().flatten() {
                    accept(&mut session, value.into());
                }
                for value in just_outside(min, max) {
                    if off == Some(value) {
                        continue;
                    }
                    let error = refused(&mut session, &set(home, param, value.into()));
                    assert_eq!(
                        error,
                        CommandError::InvalidParam(ParamError::OutOfRange {
                            param,
                            allowed: allowed.clone(),
                            found: value
                        })
                    );
                    assert!(error.to_string().contains(&allowed), "{error}");
                }
                for value in [f32::INFINITY, f32::NEG_INFINITY, f32::MAX, f32::MIN] {
                    let error = refused(&mut session, &set(home, param, value.into()));
                    assert!(
                        matches!(
                            error,
                            CommandError::InvalidParam(ParamError::OutOfRange { .. })
                        ),
                        "{error:?}"
                    );
                }
                for nan in [f32::NAN, -f32::NAN] {
                    let error = refused(&mut session, &set(home, param, nan.into()));
                    assert_eq!(
                        error,
                        CommandError::InvalidParam(ParamError::NotANumber {
                            param,
                            allowed: allowed.clone()
                        })
                    );
                }
                let between = min + if integer { 0.5 } else { (max - min) / 2.0 };
                if integer {
                    let error = refused(&mut session, &set(home, param, between.into()));
                    assert!(
                        matches!(
                            error,
                            CommandError::InvalidParam(ParamError::NotAnInteger { .. })
                        ),
                        "{error:?}"
                    );
                } else {
                    accept(&mut session, between.into());
                }
                // 数のパラメータに、選択肢は入らない。
                let choice = ParamValue::Filter(aoto_core::Filter::Lowpass);
                let error = refused(&mut session, &set(home, param, choice));
                assert!(
                    matches!(
                        error,
                        CommandError::InvalidParam(ParamError::NotAChoice { .. })
                    ),
                    "{error:?}"
                );
            }
            Range::Choice { choices } => {
                for choice in choices {
                    accept(&mut session, *choice);
                }
                // ほかのパラメータの選択肢も、数も入らない。
                let others = ParamId::all()
                    .filter_map(|other| match other.descriptor().range {
                        Range::Choice { choices } if other != param => Some(choices),
                        _ => None,
                    })
                    .flatten()
                    .copied()
                    .filter(|value| !choices.contains(value))
                    .chain([ParamValue::Number(0.0), ParamValue::Number(1.0)]);
                for value in others {
                    let error = refused(&mut session, &set(home, param, value));
                    assert_eq!(
                        error,
                        CommandError::InvalidParam(ParamError::NotAChoice {
                            param,
                            allowed: allowed.clone(),
                            found: value
                        })
                    );
                }
            }
        }
        // そのデバイスにないパラメータは、値がよくても断る。
        let kinds: Vec<_> = devices(&session).iter().map(Device::kind).collect();
        for (index, kind) in kinds.iter().enumerate() {
            if *kind == param.device() {
                continue;
            }
            let error = refused(&mut session, &set(index + 1, param, descriptor.default));
            assert_eq!(
                error,
                CommandError::InvalidParam(ParamError::NoSuchParam {
                    device: *kind,
                    param
                })
            );
        }
    }
}

/// 値が動く時間も、表に書いてある。これまでの値は 5 ms のまま (変えると、鳴らしながら動かした音が変わる)。
/// 時間は、サンプルレートからフレーム数に直す (端数は切り捨て)。
#[test]
fn every_parameter_says_how_long_a_change_takes() {
    use aoto_core::{MixParam, SampleRate, Smoothing};
    let five = Smoothing::Ramp { ms: 5 };
    for param in [
        ParamId::GainDb,
        ParamId::Filter,
        ParamId::CutoffHz,
        ParamId::Resonance,
    ] {
        assert_eq!(param.descriptor().smoothing, five, "{param}");
    }
    for param in [
        ParamId::Instrument,
        ParamId::DriveDb,
        ParamId::Distortion,
        ParamId::CrushBits,
        ParamId::CrushRateHz,
    ] {
        assert_eq!(param.descriptor().smoothing, Smoothing::Step, "{param}");
    }
    for param in MixParam::ALL {
        assert_eq!(param.descriptor().smoothing, five, "{param}");
    }
    // EQ はどれも 10 ms、サチュレーターは 5 ms。
    for param in DeviceKind::Eq.params() {
        let expected = Smoothing::Ramp { ms: 10 };
        assert_eq!(param.descriptor().smoothing, expected, "{param}");
    }
    for param in DeviceKind::Saturator.params() {
        assert_eq!(param.descriptor().smoothing, five, "{param}");
    }
    let frames = |smoothing: Smoothing, hz| smoothing.frames(SampleRate::clamped(hz));
    assert_eq!(frames(five, 48_000), 240);
    assert_eq!(frames(five, 44_100), 220);
    assert_eq!(frames(Smoothing::Ramp { ms: 10 }, 44_100), 441);
    assert_eq!(frames(Smoothing::Step, 48_000), 0);
    // 動かしている途中の値がある (数か、スイッチ) パラメータだけが、時間をかけて動く。サチュレーターの形とフィルターの種類は、
    // 前と後の音を混ぜて動く。
    for param in ParamId::all() {
        let descriptor = param.descriptor();
        if let Smoothing::Ramp { ms } = descriptor.smoothing {
            assert!((1..=50).contains(&ms), "{param}: {ms} ms");
            let blended = matches!(param, ParamId::SatShape | ParamId::Filter);
            assert!(blended || descriptor.default.level().is_some(), "{param}");
        }
    }
}

/// 挿したての EQ は、どの値を見ても音を変えない: カットは切、ほかのバンドは 0 dB。
#[test]
fn a_new_equalizer_is_flat_and_every_band_has_a_switch_a_frequency_and_a_q() {
    use aoto_core::BandSwitch;
    let settings = DeviceSettings::default_of(DeviceKind::Eq);
    let value = |param| settings.get(param).expect("an EQ parameter");
    for (switch, gain) in [
        (ParamId::EqLowCut, None),
        (ParamId::EqLowShelf, Some(ParamId::EqLowShelfDb)),
        (ParamId::EqBell1, Some(ParamId::EqBell1Db)),
        (ParamId::EqBell2, Some(ParamId::EqBell2Db)),
        (ParamId::EqHighShelf, Some(ParamId::EqHighShelfDb)),
        (ParamId::EqHighCut, None),
    ] {
        match gain {
            Some(gain) => assert_eq!(value(gain), ParamValue::Number(0.0)),
            None => assert_eq!(value(switch), BandSwitch::Disabled.into()),
        }
    }
    assert_eq!(DeviceKind::Eq.params().len(), 6 * 3 + 4);
}

/// -0.0 は 0.0 として保存する (JSON を往復すると符号が変わりうる)。
#[test]
fn zero_is_stored_without_its_sign() {
    let mut session = one_track();
    session
        .dispatch(&set(5, ParamId::GainDb, (-0.0f32).into()))
        .expect("gain");
    let stored = devices(&session)[4].settings.get(ParamId::GainDb);
    assert_eq!(
        stored.and_then(ParamValue::number).map(f32::to_bits),
        Some(0.0f32.to_bits())
    );
}

#[test]
fn the_instrument_stays_first_and_a_chain_holds_a_bounded_number_of_devices() {
    let mut session = one_track();
    let track = 1.into();
    let insert = |position, kind| Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    };
    let fixed = CommandError::Chain(ChainError::InstrumentIsFixed);
    for command in [
        insert(2, DeviceKind::Instrument),
        Command::DeviceRemove {
            track,
            device: 1.into(),
        },
        Command::DeviceMove {
            track,
            device: 1.into(),
            position: 3,
            chain: None,
        },
        Command::DeviceSetBypass {
            track,
            device: 1.into(),
            bypassed: true,
        },
    ] {
        assert_eq!(refused(&mut session, &command), fixed, "{command:?}");
    }
    // エフェクトは、位置 2 から末尾 (挿すときは、末尾の 1 つ後ろ) まで。
    let position = |position, last| {
        CommandError::Chain(ChainError::NoSuchPosition {
            position,
            first: 2,
            last,
        })
    };
    for (command, error) in [
        (insert(1, DeviceKind::Gain), position(1, 6)),
        (insert(0, DeviceKind::Gain), position(0, 6)),
        (insert(7, DeviceKind::Gain), position(7, 6)),
        (
            Command::DeviceMove {
                track,
                device: 3.into(),
                position: 1,
                chain: None,
            },
            position(1, 5),
        ),
        (
            Command::DeviceMove {
                track,
                device: 3.into(),
                position: 6,
                chain: None,
            },
            position(6, 5),
        ),
    ] {
        assert_eq!(refused(&mut session, &command), error, "{command:?}");
    }
    for command in [
        Command::DeviceRemove {
            track,
            device: 6.into(),
        },
        Command::DeviceRemove {
            track,
            device: 0.into(),
        },
        Command::DeviceSetBypass {
            track,
            device: 6.into(),
            bypassed: true,
        },
        set(6, ParamId::GainDb, 0.0.into()),
        Command::DeviceInsert {
            track: 2.into(),
            position: 2,
            kind: DeviceKind::Gain,
            chain: None,
        },
    ] {
        refused(&mut session, &command);
    }

    // 同じ種類のエフェクトは、いくつでも挿せる。上限まで。
    while devices(&session).len() < MAX_DEVICES_PER_TRACK {
        session
            .dispatch(&insert(2, DeviceKind::Filter))
            .expect("insert");
    }
    let full = refused(&mut session, &insert(2, DeviceKind::Filter));
    assert_eq!(full, CommandError::Chain(ChainError::Full));
    let ids: BTreeSet<_> = devices(&session).iter().map(|device| device.id).collect();
    assert_eq!(
        ids.len(),
        MAX_DEVICES_PER_TRACK,
        "デバイスの ID が重なっています"
    );
    assert_eq!(devices(&session)[0].kind(), DeviceKind::Instrument);
}

/// 長い履歴を持つデバイスは、プロジェクト全体で上限まで。どのトラックに、どちらの種類を挿しても数える。ほかの種類は挿せる。
/// 1 つ抜けば、また 1 つ挿せる。上限を超えたファイルや、履歴の変更も断る。
#[test]
fn a_project_holds_a_limited_number_of_devices_with_a_long_history() {
    let insert = |track: usize, kind| Command::DeviceInsert {
        track: track.into(),
        position: 2,
        kind,
        chain: None,
    };
    let mut session = Session::default();
    let tracks = 1 + MAX_HISTORY_DEVICES / 8;
    for _ in 0..tracks {
        let add = Command::TrackAdd {
            name: "x".to_owned(),
        };
        session.dispatch(&add).expect("a track");
    }
    for n in 0..MAX_HISTORY_DEVICES {
        let kind = [DeviceKind::Delay, DeviceKind::Reverb, DeviceKind::Chorus][n % 3];
        session
            .dispatch(&insert(1 + n % tracks, kind))
            .expect("insert");
    }
    assert_eq!(session.project().validate(), Ok(()));
    for kind in [DeviceKind::Delay, DeviceKind::Reverb, DeviceKind::Chorus] {
        let full = refused(&mut session, &insert(tracks, kind));
        assert_eq!(full, CommandError::Chain(ChainError::TooManyHistories));
    }
    session
        .dispatch(&insert(tracks, DeviceKind::Eq))
        .expect("another kind");

    // コマンドでは作れない状態: 上限ちょうどのプロジェクトに、もう 1 つ持つファイル。
    let mut file = serde_json::to_value(&session).expect("json");
    let devices = &mut file["project"]["tracks"][0]["devices"];
    let mut extra = devices[1].clone();
    extra["id"] = 9_000.into();
    devices.as_array_mut().expect("devices").push(extra);
    let forged: Session = serde_json::from_value(file).expect("session");
    let error = forged
        .project()
        .validate()
        .expect_err("too many")
        .to_string();
    assert!(
        error.contains("at most 96 delays, reverbs and choruses"),
        "{error}"
    );

    // 抜いて、代わりに 1 つ挿したあとで、履歴だけが「もう 1 つ足す」ことになっていても、断って何も変えない。
    let remove = Command::DeviceRemove {
        track: 1.into(),
        device: 2.into(),
    };
    session.dispatch(&remove).expect("remove");
    let mut file = serde_json::to_value(&session).expect("json");
    let extra = &mut file["project"]["tracks"][1]["devices"];
    let mut copy = extra[1].clone();
    copy["id"] = 9_001.into();
    extra.as_array_mut().expect("devices").push(copy);
    let mut forged: Session = serde_json::from_value(file).expect("session");
    assert_eq!(forged.project().validate(), Ok(()));
    refused(&mut forged, &Command::Undo);

    session
        .dispatch(&insert(1, DeviceKind::Reverb))
        .expect("room again");
}

/// 挿す・動かす・バイパスする・抜くの結果と、Undo → Redo で ID まで同じ状態に戻ること。
#[test]
fn device_edits_do_what_they_say_and_undo_and_redo_restore_the_same_ids() {
    let mut session = one_track();
    let track = 1.into();
    let order =
        |session: &Session| -> Vec<_> { devices(session).iter().map(|device| device.id).collect() };
    let start = order(&session);
    let mut states = vec![json(&session)];
    let mut run = |session: &mut Session, command: Command| {
        session.dispatch(&command).expect("edit");
        states.push(json(session));
    };

    run(
        &mut session,
        Command::DeviceInsert {
            track,
            position: 3,
            kind: DeviceKind::Gain,
            chain: None,
        },
    );
    let inserted = devices(&session)[2];
    assert_eq!(
        inserted.settings,
        DeviceSettings::default_of(DeviceKind::Gain)
    );
    assert!(!start.contains(&inserted.id));
    assert_eq!(
        order(&session),
        [
            start[0],
            start[1],
            inserted.id,
            start[2],
            start[3],
            start[4]
        ]
    );

    // id:<n> でも、番号でも指せる。
    run(
        &mut session,
        Command::DeviceMove {
            track,
            device: format!("id:{}", serde_json::json!(inserted.id))
                .parse()
                .expect("selector"),
            position: 6,
            chain: None,
        },
    );
    assert_eq!(
        order(&session),
        [
            start[0],
            start[1],
            start[2],
            start[3],
            start[4],
            inserted.id
        ]
    );
    run(
        &mut session,
        Command::DeviceSetBypass {
            track,
            device: 4.into(),
            bypassed: true,
        },
    );
    let bypassed: Vec<bool> = devices(&session).iter().map(|d| d.bypassed).collect();
    assert_eq!(bypassed, [false, false, false, true, false, false]);
    run(
        &mut session,
        Command::DeviceRemove {
            track,
            device: 2.into(),
        },
    );
    assert_eq!(
        order(&session),
        [start[0], start[2], start[3], start[4], inserted.id]
    );
    assert_eq!(session.undo_depth(), states.len());

    // Undo で 1 つずつ戻り、Redo で 1 つずつ進む。プロジェクトは ID まで同じ。
    let project = |text: &str| -> serde_json::Value {
        let session: serde_json::Value = serde_json::from_str(text).expect("json");
        session["project"].clone()
    };
    for expected in states.iter().rev().skip(1) {
        session.dispatch(&Command::Undo).expect("undo");
        assert_eq!(project(&json(&session)), project(expected));
    }
    for expected in states.iter().skip(1) {
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(project(&json(&session)), project(expected));
    }
    // 抜いたデバイスの ID は、使い回さない。
    session
        .dispatch(&Command::DeviceInsert {
            track,
            position: 2,
            kind: DeviceKind::Drive,
            chain: None,
        })
        .expect("insert");
    let fresh = devices(&session)[1].id;
    assert!(!start.contains(&fresh) && fresh != inserted.id);
}

/// 音量のデバイスを 3 つ並べたトラックへの、1 つの編集。
#[derive(Debug, Clone)]
enum GainEdit {
    /// 位置 `device` のデバイスの音量を `db` にする。
    Set { device: usize, db: i8 },
    /// 位置 `from` のデバイスを、位置 `to` へ動かす。
    Move { from: usize, to: usize },
}

fn gain_edit() -> impl proptest::strategy::Strategy<Value = GainEdit> {
    use proptest::prelude::*;
    // 位置 5・6・7 が音量 (新しいトラックの音量と、挿した 2 つ)。
    prop_oneof![
        3 => (5usize..=7, -20i8..=20).prop_map(|(device, db)| GainEdit::Set { device, db }),
        1 => (5usize..=7, 5usize..=7).prop_map(|(from, to)| GainEdit::Move { from, to }),
    ]
}

/// デバイスの ID ごとの、音量。
fn gains(session: &Session) -> std::collections::BTreeMap<aoto_core::DeviceId, ParamValue> {
    let chain = devices(session).iter();
    chain
        .filter_map(|device| Some((device.id, device.settings.get(ParamId::GainDb)?)))
        .collect()
}

proptest::proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// レビュー (#85): パラメータの変更は、デバイスを位置ではなく ID で指す。同じ種類のデバイスを並べ替えながら
    /// (同じ合言葉のジェスチャーで) 値を動かしても、値はいつも指したデバイスに入り、Undo はそのデバイスの値を戻す。
    /// 1 つの段にまとまるのは、同じデバイス (同じ ID) の同じパラメータが続いたときだけ。
    #[test]
    fn a_parameter_follows_its_device_through_reorders_and_undo_restores_that_device(
        edits in proptest::collection::vec(gain_edit(), 1..24),
    ) {
        use proptest::prelude::*;
        let mut session = one_track();
        let track = 1.into();
        for position in [6, 7] {
            let kind = DeviceKind::Gain;
            session.dispatch(&Command::DeviceInsert { track, position, kind, chain: None }).expect("insert");
        }
        let mut model = gains(&session);
        prop_assert_eq!(model.len(), 3);
        let base = session.undo_depth();
        // その深さの履歴の、いちばん新しい状態 (段にまとまると、同じ深さの状態が替わる)。
        let mut states = vec![model.clone()];
        let mut last_set = None;
        for edit in &edits {
            let (depth, before) = (session.undo_depth(), session.project().clone());
            match *edit {
                GainEdit::Set { device, db } => {
                    let id = devices(&session)[device - 1].id;
                    let command = set(device, ParamId::GainDb, f32::from(db).into());
                    session.dispatch_with(&command, None, Some("knob")).expect("set");
                    model.insert(id, f32::from(db).into());
                    let merged = last_set == Some(id);
                    let changed = *session.project() != before;
                    prop_assert_eq!(session.undo_depth(), depth + usize::from(changed && !merged), "{:?}", edit);
                    if changed {
                        last_set = Some(id);
                    }
                }
                GainEdit::Move { from, to } => {
                    let command = Command::DeviceMove { track, device: from.into(), position: to, chain: None };
                    session.dispatch_with(&command, None, Some("knob")).expect("move");
                    let changed = *session.project() != before;
                    prop_assert_eq!(session.undo_depth(), depth + usize::from(changed));
                    if changed {
                        last_set = None;
                    }
                }
            }
            prop_assert_eq!(&gains(&session), &model, "{:?}", edit);
            states.truncate(session.undo_depth() - base);
            states.push(model.clone());
        }
        let newest = json(&session);
        for expected in states.iter().rev().skip(1) {
            session.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(&gains(&session), expected);
        }
        prop_assert_eq!(session.undo_depth(), base);
        while session.redo_depth() > 0 {
            session.dispatch(&Command::Redo).expect("redo");
        }
        let project = |text: &str| -> serde_json::Value {
            let session: serde_json::Value = serde_json::from_str(text).expect("json");
            session["project"].clone()
        };
        prop_assert_eq!(project(&json(&session)), project(&newest));
    }
}

/// 表のどの選択肢も、名前で書けば、そのまま読める (CLI)。種類を足して、読む側に足し忘れると落ちる。
#[test]
fn every_choice_of_the_table_is_read_back_from_its_name() {
    let mut seen = 0;
    for param in aoto_core::ParamId::all() {
        let aoto_core::Range::Choice { choices } = param.descriptor().range else {
            continue;
        };
        for choice in choices {
            let read: Result<aoto_core::ParamValue, _> = choice.to_string().parse();
            assert_eq!(read.as_ref(), Ok(choice), "{param} {choice}");
            seen += 1;
        }
    }
    assert!(seen > 40, "{seen}");
}
