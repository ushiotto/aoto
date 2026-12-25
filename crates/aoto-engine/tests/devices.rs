//! デバイスチェーンを鳴らしている最中に編集したときの、エンジンの決まり。
//!
//! - デバイスの状態 (フィルターの中身、サンプルホールドの位置) は、デバイスの ID についていく。チェーンの中で動かしても消えない。
//! - チェーンからいなくなったデバイスの状態は、残らない (同じ ID が Undo で戻ってきても、まっさらから始まる)。
//! - バイパス中のデバイスは、音を素通しする。状態は、止めたときのまま残る。
//! - なめらかに動かすパラメータ (`Smoothing::Ramp`) は、[`RAMP_SECONDS`] かけて新しい値に着く。着いたあとは、
//!   最初からその値だったときと 1 ビットも違わない。
//! - どれも、ブロックをどう切っても同じ音になる。
//!
//! 版 4 までのトラックと同じ並びのチェーンが、前のエンジンと同じビットの音を出すことは、`src/chain.rs` のテスト
//! (前の加工の写しと比べる) と `aoto-harness/tests/legacy_audio.rs` (前の aoto が書き出した音と比べる) が確かめる。

#![cfg(test)]

use aoto_core::{Command, DeviceKind, Filter, Generation, ParamId, ParamValue, Session};
use aoto_engine::chain::{ramp_frames, RAMP_SECONDS};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;

const RATE: u32 = 48_000;

/// チェーンの中の番号 (新しいトラック): 音源 1、歪み 2、クラッシャー 3、フィルター 4、音量 5。
const CRUSH: usize = 3;
const FILTER: usize = 4;
const GAIN: usize = 5;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// ノコギリ波の長いノートを鳴らし続けるトラック 1 つ。フィルターとサンプルホールドが効いている
/// (どちらも、前のサンプルまでの状態を持つ)。
fn playing() -> Session {
    let mut session = Session::default();
    let (track, scene, clip) = (1.into(), 1.into(), 1.into());
    run(
        &mut session,
        &[
            Command::TrackAdd {
                name: "Voice".to_owned(),
            },
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::ClipSet {
                track,
                scene,
                name: "Clip".to_owned(),
            },
            Command::NoteAdd {
                track,
                scene: clip,
                pitch: 45,
                start: 0.0,
                length: 3.5,
                velocity: 110,
            },
            Command::NoteAdd {
                track,
                scene: clip,
                pitch: 52,
                start: 0.5,
                length: 3.0,
                velocity: 90,
            },
            Command::tune(1, ParamId::Filter, Filter::Lowpass),
            Command::tune(1, ParamId::CutoffHz, 700.0),
            Command::tune(1, ParamId::Resonance, 0.9),
            Command::tune(1, ParamId::CrushRateHz, 5_000.0),
            Command::ClipLaunch { track, scene: clip },
        ],
    );
    session
}

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    run(&mut session, commands);
    session
}

fn set(device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    )
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

/// `steps` (状態と、その状態で鳴らすフレーム数) を、1 つのエンジンで順に鳴らす。段ごとの音を返す。
fn render(steps: &[(&Session, usize)]) -> Vec<Vec<u32>> {
    let mut engine = Engine::new(RATE);
    steps
        .iter()
        .map(|(session, frames)| {
            let mut out = vec![0.0f32; frames * 2];
            engine.render(&plan(session), &mut out);
            assert!(out.iter().any(|sample| *sample != 0.0), "無音です");
            bits(&out)
        })
        .collect()
}

/// デバイスを、同じ設定の新しいデバイス (別の ID) に取り替える。
fn replaced(session: &Session, device: usize) -> Session {
    let now = session.project().tracks[0].devices[device - 1];
    let mut commands = vec![
        Command::DeviceRemove {
            track: 1.into(),
            device: device.into(),
        },
        Command::DeviceInsert {
            track: 1.into(),
            position: device,
            kind: now.kind(),
        },
    ];
    for param in now.kind().params() {
        let value = now.settings.get(*param).expect("its own parameter");
        commands.push(set(device, *param, value));
    }
    let after = edited(session, &commands);
    let fresh = after.project().tracks[0].devices[device - 1];
    assert_eq!(fresh.settings, now.settings);
    assert_ne!(fresh.id, now.id);
    after
}

const FIRST: usize = 3_000;
const SECOND: usize = 2_500;

#[test]
fn moving_a_device_does_not_reset_any_state() {
    let before = playing();
    // 音量 (0 dB: どこにあっても音を変えない) を、歪みの前へ動かす。フィルターとクラッシャーは、番号が 1 つずつ後ろにずれる。
    let moved = edited(
        &before,
        &[Command::DeviceMove {
            track: 1.into(),
            device: GAIN.into(),
            position: 2,
        }],
    );
    let ids = |session: &Session| -> Vec<_> {
        let devices = &session.project().tracks[0].devices;
        devices
            .iter()
            .map(|device| (device.id, device.kind()))
            .collect()
    };
    assert_ne!(ids(&before), ids(&moved), "並びは変わっている");
    assert_eq!(ids(&moved)[1].1, DeviceKind::Gain);

    let untouched = render(&[(&before, FIRST), (&before, SECOND)]);
    let across_the_move = render(&[(&before, FIRST), (&moved, SECOND)]);
    assert_eq!(
        across_the_move, untouched,
        "デバイスを動かしたら、音が変わりました。状態を、チェーンの中の位置ではなくデバイスの ID で持ってください"
    );

    // 前提: 状態を持つデバイスが新しいもの (別の ID) に替わったなら、音は変わる (上の一致が、状態を見ていることになる)。
    for device in [FILTER, CRUSH] {
        let fresh = render(&[(&before, FIRST), (&replaced(&before, device), SECOND)]);
        assert_eq!(fresh[0], untouched[0]);
        assert_ne!(
            fresh[1], untouched[1],
            "デバイス {device} を取り替えても同じ音"
        );
    }
}

#[test]
fn a_device_that_left_the_chain_leaves_no_state_behind() {
    // チェーンの途中のデバイスと、末尾のデバイス (抜くと、残りの並びは前と同じ先頭部分になる)。
    for (device, at_the_end) in [
        (FILTER, false),
        (CRUSH, false),
        (FILTER, true),
        (CRUSH, true),
    ] {
        let (with, device) = if at_the_end {
            let to_the_end = Command::DeviceMove {
                track: 1.into(),
                device: device.into(),
                position: 5,
            };
            (edited(&playing(), &[to_the_end]), 5)
        } else {
            (playing(), device)
        };
        let removed = edited(
            &with,
            &[Command::DeviceRemove {
                track: 1.into(),
                device: device.into(),
            }],
        );
        // Undo で、同じ ID のデバイスが同じ場所に戻る。
        let back = edited(&removed, &[Command::Undo]);
        assert_eq!(back.project(), with.project());
        // 比べる相手: 戻ってきたのが、同じ設定の新しいデバイス (エンジンが見たことのない ID)。
        let fresh = replaced(&with, device);

        let returned = render(&[(&with, FIRST), (&removed, SECOND), (&back, SECOND)]);
        let never_seen = render(&[(&with, FIRST), (&removed, SECOND), (&fresh, SECOND)]);
        assert_eq!(
            returned, never_seen,
            "抜いたデバイス {device} の状態が、エンジンに残っています。チェーンからいなくなったデバイスの置き場は空けてください"
        );
        // 前提: 抜かずに鳴らし続けた音とは違う (状態が残っていれば、こちらと同じになる)。
        let kept = render(&[(&with, FIRST), (&with, SECOND), (&with, SECOND)]);
        assert_ne!(returned[2], kept[2]);
    }
}

#[test]
fn a_bypassed_device_passes_sound_through_and_keeps_its_state() {
    let with = playing();
    let bypass = |device: usize, bypassed: bool| Command::DeviceSetBypass {
        track: 1.into(),
        device: device.into(),
        bypassed,
    };
    // エフェクトをすべてバイパスした音は、エフェクトをすべて抜いた音と同じ。
    let all_bypassed = edited(&with, &[2, 3, 4, 5].map(|device| bypass(device, true)));
    let remove_second = || Command::DeviceRemove {
        track: 1.into(),
        device: 2.into(),
    };
    let none = edited(&with, &[(); 4].map(|()| remove_second()));
    assert_eq!(none.project().tracks[0].devices.len(), 1);
    assert_eq!(
        render(&[(&all_bypassed, FIRST), (&all_bypassed, SECOND)]),
        render(&[(&none, FIRST), (&none, SECOND)])
    );
    assert_ne!(
        render(&[(&all_bypassed, FIRST)]),
        render(&[(&with, FIRST)]),
        "前提: エフェクトは音を変えている"
    );

    // バイパスしているあいだ、状態は止めたときのまま残る: 戻したときの音は、新しいデバイスに取り替えたときとは違う。
    for device in [FILTER, CRUSH] {
        let off = edited(&with, &[bypass(device, true)]);
        let on_again = edited(&off, &[bypass(device, false)]);
        assert_eq!(on_again.project(), with.project());
        let resumed = render(&[(&with, FIRST), (&off, SECOND), (&on_again, SECOND)]);
        let fresh = replaced(&with, device);
        let restarted = render(&[(&with, FIRST), (&off, SECOND), (&fresh, SECOND)]);
        assert_eq!(resumed[1], restarted[1]);
        assert_ne!(resumed[2], restarted[2], "デバイス {device}");
    }
}

/// `session` の、チェーンの `device` 番めを、JSON で書いたデバイスに差し替えたもの (コマンドでは作れない状態を作る)。
fn with_device(session: &Session, device: usize, value: serde_json::Value) -> Session {
    let mut json = serde_json::to_value(session).expect("json");
    json["project"]["tracks"][0]["devices"][device - 1] = value;
    let mut forged: Session = serde_json::from_value(json).expect("session");
    // 再生の状態は JSON に入らない。同じクリップを鳴らし直す。
    let (track, scene) = (1.into(), 1.into());
    run(&mut forged, &[Command::ClipLaunch { track, scene }]);
    forged
}

// 独立レビュー (#85): 置き場は ID だけで持ち主を決めていた。同じ ID のデバイスが別の種類になって現れると
// (コマンドでは起きない。壊れた履歴の Undo で起きた)、前の種類の状態を持ったまま新しい種類の計算に渡り、
// 種類の合わない組は音を素通ししていた。置き場は種類ごとに 1 つの値 (状態と計算) を持つので、合わない組がない:
// 種類が変わったデバイスは、はじめて現れたデバイスと同じに、まっさらから始まる。
#[test]
fn a_device_that_comes_back_as_another_kind_starts_fresh_and_is_never_passed_through() {
    let filtering = playing();
    let id =
        serde_json::to_value(filtering.project().tracks[0].devices[FILTER - 1].id).expect("id");
    let crush = |id: &serde_json::Value| {
        serde_json::json!({
            "id": id, "bypassed": false, "kind": "crush", "crush_bits": 5, "crush_rate_hz": 3000.0,
        })
    };
    // フィルターと同じ ID のクラッシャー、新しい ID のクラッシャー、バイパスしたクラッシャー。
    let same_id = with_device(&filtering, FILTER, crush(&id));
    let new_id = with_device(&filtering, FILTER, crush(&serde_json::json!(4_000)));
    let mut bypassed = crush(&serde_json::json!(4_000));
    bypassed["bypassed"] = serde_json::json!(true);
    let bypassed = with_device(&filtering, FILTER, bypassed);

    let after = |next: &Session| render(&[(&filtering, 512), (next, 512)]).remove(1);
    // (音の並びは長いので、違ったときに全部は書き出さない。)
    assert!(
        after(&same_id) != after(&bypassed),
        "種類が変わったデバイスを、素通ししています"
    );
    assert!(
        after(&same_id) == after(&new_id),
        "種類が変わったデバイスは、はじめて現れたデバイスと同じ音になるはず"
    );
    // 逆向き (クラッシャーが、同じ ID のフィルターになる) も同じ。
    let lowpass = filtering.project().tracks[0].devices[FILTER - 1];
    let lowpass = |id: u64| {
        let mut device = serde_json::to_value(lowpass).expect("device");
        device["id"] = serde_json::json!(id);
        device
    };
    let crushing = new_id;
    let back = |next: &Session| render(&[(&crushing, 512), (next, 512)]).remove(1);
    assert!(
        back(&with_device(&crushing, FILTER, lowpass(4_000)))
            == back(&with_device(&crushing, FILTER, lowpass(4_001))),
        "クラッシャーが同じ ID のフィルターになったとき、まっさらから始まっていません"
    );
}

#[test]
fn a_ramped_parameter_arrives_after_the_ramp_and_then_matches_a_chain_that_always_had_the_value() {
    let ramp = usize::try_from(ramp_frames(RATE)).expect("frames");
    assert_eq!(ramp as f64, RAMP_SECONDS * f64::from(RATE));
    let loud = playing();
    let quiet = edited(&loud, &[set(GAIN, ParamId::GainDb, -18.0)]);
    // ブロックの切れ目が、向かっている途中に来るようにする。
    let pieces = [ramp / 3, ramp - ramp / 3, 1_000];
    let switched = render(&[
        (&loud, FIRST),
        (&quiet, pieces[0]),
        (&quiet, pieces[1]),
        (&quiet, pieces[2]),
    ]);
    let always = render(&[
        (&quiet, FIRST),
        (&quiet, pieces[0]),
        (&quiet, pieces[1]),
        (&quiet, pieces[2]),
    ]);
    // 着いたあとは、最初からその音量だったときと同じビット (音量は最後のデバイスで、状態を持たない)。
    assert_eq!(switched[3], always[3]);
    // 向かっている途中は、まだ着いていない: 最初のフレームは、ほぼ前の音量のまま。
    assert_ne!(switched[1], always[1]);
    assert_ne!(switched[2], always[2]);
    let first = |block: &[u32]| f32::from_bits(block[0]);
    let unswitched = render(&[(&loud, FIRST), (&loud, pieces[0])]);
    let (now, before, target) = (
        first(&switched[1]),
        first(&unswitched[1]),
        first(&always[1]),
    );
    assert!(before.abs() > 1e-3, "比べるフレームが、ほぼ無音です");
    assert!(
        (now - before).abs() < (now - target).abs() / 20.0,
        "取り替えた最初のフレームで、音量が飛んでいます: {before} -> {now} (目標 {target})"
    );

    // 段で動かすパラメータ (歪みの量) は、取り替えた最初のフレームから新しい値
    // (うしろのサンプルホールドが次のサンプルを取り込むまでの 10 フレームほどは、前の音が出ている)。
    let driven = edited(&loud, &[Command::tune(1, ParamId::DriveDb, 24.0)]);
    let stepped = render(&[(&loud, FIRST), (&driven, pieces[0])]);
    assert_ne!(stepped[1][..24], unswitched[1][..24]);
}

// 独立レビュー (#85): 変わらないプロジェクトを書き出すとき、どの値も向かう途中にならない
// (書き出しは、最初のフレームから、プロジェクトに書いてある値で鳴る)。
#[test]
fn an_offline_render_of_a_fixed_project_never_ramps() {
    let ramp = usize::try_from(ramp_frames(RATE)).expect("frames");
    let frames = FIRST + 2 * ramp;
    let offline = |session: &Session| {
        aoto_engine::render_offline(session.project(), session.runtime(), RATE, frames)
    };
    let loud = playing();
    let quiet = edited(&loud, &[set(GAIN, ParamId::GainDb, -18.0)]);
    // 音量は最後のデバイスで、状態を持たない。-18 dB の書き出しは、どのフレームも、0 dB の書き出しの 10^(-18/20) 倍。
    let gain = 10f64.powf(-18.0 / 20.0);
    let (reference, heard) = (offline(&loud), offline(&quiet));
    let mut compared = 0;
    for (frame, (before, now)) in reference.iter().zip(&heard).enumerate() {
        let expected = f64::from(*before) * gain;
        assert!(
            (f64::from(*now) - expected).abs() <= expected.abs() * 1e-6 + 1e-9,
            "sample {frame}: {now} (期待は {expected})"
        );
        compared += usize::from(before.abs() > 1e-3);
    }
    assert!(
        compared > frames,
        "ほとんどが無音です。比べる意味がありません"
    );
    // 比べる意味があること: 鳴らしている途中で値を変えた音は、最初の 240 フレームが違う (向かっている途中)。
    let switched = render(&[(&loud, FIRST), (&quiet, 2 * ramp)]);
    let tail = bits(&heard[FIRST * 2..]);
    assert_ne!(switched[1][..ramp * 2], tail[..ramp * 2]);
    assert_eq!(switched[1][ramp * 2..], tail[ramp * 2..]);
    // 向かう値 (カットオフ、レゾナンス) を変えたプロジェクトの書き出しは、ブロックをどう切って鳴らしても同じビット
    // (向かっている途中があれば、切り方ではなく、鳴らし始めからのフレーム数で音が変わる)。
    let swept = edited(
        &quiet,
        &[
            Command::tune(1, ParamId::CutoffHz, 3_000.0),
            Command::tune(1, ParamId::Resonance, 0.2),
        ],
    );
    let whole = bits(&offline(&swept));
    let cut = render(&[(&swept, 100), (&swept, ramp - 100), (&swept, frames - ramp)]).concat();
    assert_eq!(cut, whole);
}

// 上限いっぱい (音源と 15 個のエフェクト) のチェーンは、すべてのエフェクトが効く。その次の 1 つは、コマンドが断る。
#[test]
fn a_full_chain_processes_every_effect_and_one_more_device_is_refused() {
    use aoto_core::{MAX_DEVICES_PER_TRACK, MAX_EFFECTS_PER_TRACK};
    let insert = Command::DeviceInsert {
        track: 1.into(),
        position: 6,
        kind: DeviceKind::Gain,
    };
    let base = playing();
    let mut full = base.clone();
    let mut added = 0u8;
    while full.project().tracks[0].devices.len() < MAX_DEVICES_PER_TRACK {
        run(&mut full, &[insert.clone(), set(6, ParamId::GainDb, -1.0)]);
        added += 1;
    }
    assert_eq!(usize::from(added) + 4, MAX_EFFECTS_PER_TRACK);
    let error = full.dispatch(&insert).expect_err("one more device");
    assert_eq!(
        error.to_string(),
        "a track holds at most 16 devices (the instrument and 15 effects): \
         remove a device before inserting another"
    );
    // 足した音量のデバイスは、どれも -1 dB。1 つでも抜けていれば、その分だけ大きい音になる。
    let gain = 10f64.powf(-f64::from(added) / 20.0);
    let offline = |session: &Session| {
        aoto_engine::render_offline(session.project(), session.runtime(), RATE, FIRST)
    };
    let (reference, heard) = (offline(&base), offline(&full));
    assert!(
        reference.iter().any(|sample| sample.abs() > 1e-2),
        "無音です"
    );
    for (frame, (before, now)) in reference.iter().zip(&heard).enumerate() {
        let expected = f64::from(*before) * gain;
        assert!(
            (f64::from(*now) - expected).abs() <= expected.abs() * 1e-5 + 1e-9,
            "sample {frame}: {now} (期待は {expected}。{added} 個の -1 dB)"
        );
    }
}

/// チェーンの編集。失敗するもの (ない番号など) も混ざる。
fn chain_edit() -> impl Strategy<Value = Command> {
    let device = 2usize..8;
    let (track, kinds) = (1usize, DeviceKind::ALL.to_vec());
    prop_oneof![
        (-40i8..12).prop_map(|db| Command::tune(1, ParamId::GainDb, f32::from(db))),
        (100u16..9_000).prop_map(|hz| Command::tune(1, ParamId::CutoffHz, f32::from(hz))),
        (0u8..=10).prop_map(|tenths| Command::tune(
            1,
            ParamId::Resonance,
            f32::from(tenths) / 10.0
        )),
        (0u8..40).prop_map(|db| Command::tune(1, ParamId::DriveDb, f32::from(db))),
        (0u8..=16).prop_map(|bits| Command::tune(1, ParamId::CrushBits, bits)),
        (device.clone(), 20u16..15_000).prop_map(|(device, hz)| set(
            device,
            ParamId::CutoffHz,
            f32::from(hz)
        )),
        (device.clone(), -30i8..6).prop_map(|(device, db)| set(
            device,
            ParamId::GainDb,
            f32::from(db)
        )),
        (device.clone(), prop::sample::select(kinds)).prop_map(move |(position, kind)| {
            Command::DeviceInsert {
                track: track.into(),
                position,
                kind,
            }
        }),
        device
            .clone()
            .prop_map(move |device| Command::DeviceRemove {
                track: track.into(),
                device: device.into(),
            }),
        (device.clone(), device.clone()).prop_map(move |(device, position)| Command::DeviceMove {
            track: track.into(),
            device: device.into(),
            position,
        }),
        (device, any::<bool>()).prop_map(move |(device, bypassed)| Command::DeviceSetBypass {
            track: track.into(),
            device: device.into(),
            bypassed,
        }),
        Just(Command::Undo),
        Just(Command::Redo),
    ]
}

proptest! {
    /// チェーンを編集しながら鳴らした音は、ブロックをどう切っても同じ
    /// (パラメータが向かっている途中に切れ目が来ても、デバイスが出入りしても)。
    #[test]
    fn edits_of_the_chain_sound_the_same_however_the_blocks_are_cut(
        steps in prop::collection::vec((chain_edit(), 1usize..900), 1..24),
        cuts in prop::collection::vec(1usize..300, 1..8),
    ) {
        let mut session = playing();
        let mut whole = Engine::new(RATE);
        let mut pieces = Engine::new(RATE);
        for (command, frames) in steps {
            let _ = session.dispatch(&command);
            let plan = plan(&session);
            let mut expected = vec![0.0f32; frames * 2];
            whole.render(&plan, &mut expected);

            let mut actual = Vec::with_capacity(expected.len());
            let mut cut = cuts.iter().cycle();
            while actual.len() < expected.len() {
                let left = (expected.len() - actual.len()) / 2;
                let size = left.min(*cut.next().expect("cycle"));
                let mut block = vec![0.0f32; size * 2];
                pieces.render(&plan, &mut block);
                actual.extend(block);
            }
            prop_assert_eq!(bits(&actual), bits(&expected), "{:?} のあと", command);
            prop_assert!(actual.iter().all(|sample| sample.is_finite()));
        }
    }
}
