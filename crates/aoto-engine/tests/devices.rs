//! デバイスチェーンを鳴らしている最中に編集したときの、エンジンの決まり。
//!
//! - デバイスの状態 (フィルターの中身、サンプルホールドの位置) は、デバイスの ID についていく。チェーンの中で動かしても消えない。
//! - チェーンからいなくなったデバイスの状態は、残らない (同じ ID が Undo で戻ってきても、まっさらから始まる)。
//! - バイパス中のデバイスは、音を素通しする (サチュレーターは、遅らせて通す)。切り替えは、短い時間でつなぐ。
//!   フィルターと EQ は、バイパスしきると、それまでに聴いた音を忘れる。クラッシャーは、止めたときのまま残る。
//! - なめらかに動かすパラメータ (`Smoothing::Ramp`) は、表が決める時間をかけて新しい値に着く。着いたあとは、
//!   最初からその値だったときと 1 ビットも違わない。
//! - どれも、ブロックをどう切っても同じ音になる。
//!
//! 版 4 までのトラックと同じ並びのチェーンが、前のエンジンと同じビットの音を出すことは、`src/chain/tests.rs` のテスト
//! (前の加工の写しと比べる) と `aoto-harness/tests/legacy_audio.rs` (前の aoto が書き出した音と比べる) が確かめる。

#![cfg(test)]

use aoto_core::{
    BandSwitch, ChainPart, Command, DelaySync, DeviceKind, DeviceSettings, Filter, Generation,
    ParamId, ParamValue, Range, SampleRate, Session, SongPosition,
};
use aoto_engine::chain::{latency, BYPASS, INAUDIBLE};
use aoto_engine::plan::{Planner, RenderPlan};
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

/// `param` が新しい値に着くまでのフレーム数。
fn ramp_of(param: ParamId) -> usize {
    let frames = param
        .descriptor()
        .smoothing
        .frames(SampleRate::clamped(RATE));
    usize::try_from(frames).expect("frames")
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
            chain: None,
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
            chain: None,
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
                chain: None,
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
fn a_bypassed_device_passes_sound_through_and_a_crusher_keeps_its_clock() {
    let with = playing();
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

    // クラッシャーの状態は、バイパスしているあいだ、止めたときのまま残る: 戻したときの音は、新しいデバイスに取り替えたときとは違う。
    let off = edited(&with, &[bypass(CRUSH, true)]);
    let on_again = edited(&off, &[bypass(CRUSH, false)]);
    assert_eq!(on_again.project(), with.project());
    let resumed = render(&[(&with, FIRST), (&off, SECOND), (&on_again, SECOND)]);
    let fresh = replaced(&with, CRUSH);
    let restarted = render(&[(&with, FIRST), (&off, SECOND), (&fresh, SECOND)]);
    assert_eq!(resumed[1], restarted[1]);
    assert_ne!(resumed[2], restarted[2]);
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
    let ramp = ramp_of(ParamId::GainDb);
    assert_eq!(ramp, 240);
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
    let ramp = ramp_of(ParamId::GainDb);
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
        chain: None,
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
        "a chain holds at most 15 note devices and effects (16 devices with the instrument of a track): \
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

/// あとから足した種類。
const ADDED: [DeviceKind; 7] = [
    DeviceKind::Eq,
    DeviceKind::Saturator,
    DeviceKind::Delay,
    DeviceKind::Reverb,
    DeviceKind::Chorus,
    DeviceKind::Compressor,
    DeviceKind::Limiter,
];

/// [`ADDED`] のパラメータと、その範囲の値 (端を含む)。
fn added_param() -> impl Strategy<Value = (ParamId, ParamValue)> {
    let params = ADDED.map(DeviceKind::params);
    (prop::sample::select(params.concat()), 0u8..=20).prop_map(|(param, step)| {
        let value = match param.descriptor().range {
            Range::Number { min, max, .. } => {
                ParamValue::Number(min + (max - min) * f32::from(step) / 20.0)
            }
            Range::Choice { choices, .. } => choices[usize::from(step) % choices.len()],
        };
        (param, value)
    })
}

/// 曲を動かす・止める命令。
fn transport_edit() -> impl Strategy<Value = Command> {
    let beat = |tenths: u8| SongPosition::Beats(f64::from(tenths) / 10.0);
    prop_oneof![
        Just(Command::TransportStart),
        Just(Command::TransportStop),
        (0u8..45).prop_map(move |tenths| Command::TransportSeek {
            position: beat(tenths)
        }),
        (0u8..20, 3u8..20).prop_map(move |(start, length)| Command::LoopSet {
            start: beat(start),
            end: beat(start + length),
        }),
        any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        any::<bool>().prop_map(|enabled| Command::MetronomeSetEnabled { enabled }),
        (0u8..=1).prop_map(|bars| Command::CountInSet { bars }),
        // カウントインの 1 小節が短くなるように。
        prop::sample::select(vec![120.0, 300.0]).prop_map(|bpm| Command::TempoSet { bpm }),
    ]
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
        // 足した種類のパラメータ (そのデバイスでなければ断られる)。
        (device.clone(), added_param())
            .prop_map(|(device, (param, value))| set(device, param, value)),
        (device.clone(), prop::sample::select(kinds)).prop_map(move |(position, kind)| {
            Command::DeviceInsert {
                track: track.into(),
                position,
                kind,
                chain: None,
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
            chain: None
        }),
        (device, any::<bool>()).prop_map(move |(device, bypassed)| Command::DeviceSetBypass {
            track: track.into(),
            device: device.into(),
            bypassed,
        }),
        Just(Command::Undo),
        Just(Command::Redo),
        Just(Command::TrackStopNow {
            track: track.into()
        }),
        Just(Command::ClipLaunch {
            track: track.into(),
            scene: 1.into(),
        }),
        transport_edit(),
    ]
}

/// 段ごとに、そのまま 1 ブロックで鳴らしたのと、`cuts` で切って鳴らしたのを比べる。
///
/// 片方は、アプリと同じに、続けて作った計画 (長い履歴の置き場は、デバイスに 1 つ)。もう片方は、毎回べつの置き場。
fn sounds_the_same_when_cut(
    steps: &[(Command, usize)],
    cuts: &[usize],
) -> Result<(), TestCaseError> {
    // EQ (2 番め) とサチュレーター (3 番め)、ディレイとリバーブも、最初から鳴っている。
    let insert = |position, kind| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    };
    let mut session = with_added(
        &playing(),
        &[
            insert(4, DeviceKind::Delay),
            set(4, ParamId::DelaySync, DelaySync::Free),
            set(4, ParamId::DelayTimeMs, 3.0),
            insert(5, DeviceKind::Reverb),
            set(5, ParamId::ReverbSize, 0.0),
        ],
    );
    let mut planner = Planner::new(RATE);
    let mut whole = Engine::new(RATE);
    let mut pieces = Engine::new(RATE);
    for (command, frames) in steps {
        let _ = session.dispatch(command);
        let plan = planner.plan(Generation::FIRST, session.project(), session.runtime());
        let plan = plan.expect("room");
        // 1 つの計画の置き場を受け取れるのは、1 つのエンジンだけ。
        let same = plan.clone();
        let mut expected = vec![0.0f32; frames * 2];
        whole.render(&plan, &mut expected);

        let mut actual = Vec::with_capacity(expected.len());
        let mut cut = cuts.iter().cycle();
        while actual.len() < expected.len() {
            let left = (expected.len() - actual.len()) / 2;
            let size = left.min(*cut.next().expect("cycle"));
            let mut block = vec![0.0f32; size * 2];
            pieces.render(&same, &mut block);
            actual.extend(block);
        }
        prop_assert_eq!(bits(&actual), bits(&expected), "{:?} のあと", command);
        prop_assert!(actual.iter().all(|sample| sample.is_finite()));
    }
    Ok(())
}

/// 余韻のあいだの編集。前のほうのデバイスから順に休んでいくところで、並びを変える。
fn tail_edit() -> impl Strategy<Value = Command> {
    let device = 2usize..11;
    prop_oneof![
        6 => (device.clone(), device.clone()).prop_map(|(device, position)| Command::DeviceMove {
            track: 1.into(),
            device: device.into(),
            position, chain: None }),
        2 => (device, any::<bool>()).prop_map(|(device, bypassed)| Command::DeviceSetBypass {
            track: 1.into(),
            device: device.into(),
            bypassed,
        }),
        1 => Just(Command::Undo),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// チェーンを編集しながら鳴らした音は、ブロックをどう切っても同じ
    /// (パラメータが向かっている途中に切れ目が来ても、デバイスが出入りしても、曲を止めて始めても、頭出しやループで折り返しても)。
    #[test]
    fn edits_of_the_chain_sound_the_same_however_the_blocks_are_cut(
        steps in prop::collection::vec((chain_edit(), 1usize..900), 1..24),
        cuts in prop::collection::vec(1usize..300, 1..8),
    ) {
        sounds_the_same_when_cut(&steps, &cuts)?;
    }

    /// 止めたあとの、余韻が消えきるまでの編集でも。鳴り終わる間際は、いつ休んだかの違いが、音の違いになる。
    #[test]
    fn edits_during_a_tail_sound_the_same_however_the_blocks_are_cut(
        (played, position) in (1usize..1_500, 2usize..5),
        steps in prop::collection::vec((tail_edit(), 1usize..1_500), 6..18),
        cuts in prop::collection::vec(1usize..300, 1..8),
    ) {
        let kind = DeviceKind::Chorus;
        let first = [
            (Command::TransportStart, played),
            (Command::TrackStopNow { track: 1.into() }, 1),
            (Command::DeviceInsert { track: 1.into(), position, kind, chain: None }, 1),
        ];
        let steps: Vec<_> = first.into_iter().chain(steps).collect();
        sounds_the_same_when_cut(&steps, &cuts)?;
    }
}

/// 余韻の途中で休んだコーラスを動かしても、起こさない (#264): 前の並びで休んでいるものは、つなぐ音をもう書かない。
#[test]
fn a_device_asleep_in_a_tail_sleeps_on_when_it_is_moved() {
    let track = || 1.into();
    let steps = [
        (Command::TransportStart, 864),
        (Command::TrackStopNow { track: 1.into() }, 1),
        (
            Command::DeviceInsert {
                track: track(),
                position: 3,
                kind: DeviceKind::Chorus,
                chain: None,
            },
            2_007,
        ),
        (
            Command::DeviceSetBypass {
                track: track(),
                device: 6.into(),
                bypassed: true,
            },
            6_092,
        ),
        (
            Command::DeviceMove {
                track: track(),
                device: 7.into(),
                position: 2,
                chain: None,
            },
            4_000,
        ),
    ];
    sounds_the_same_when_cut(&steps, &[1]).expect("the same bits");
}

/// 鳴らしている最中と、余韻の途中に、ラックまるごとを動かしても、中のデバイスの状態は続く: 音を変えないもの (0 dB の音量) を越えるだけなら、
/// 音は 1 ビットも変わらない。
#[test]
fn moving_a_rack_does_not_reset_any_state() {
    let track = || 1.into();
    let before = edited(
        &playing(),
        &[
            Command::DeviceMove {
                track: track(),
                device: GAIN.into(),
                position: CRUSH,
                chain: None,
            },
            Command::DeviceInsert {
                track: track(),
                position: 6,
                kind: DeviceKind::Delay,
                chain: None,
            },
            Command::RackGroup {
                track: track(),
                first: 4.into(),
                last: 6.into(),
            },
        ],
    );
    let to = |session: &Session, position| {
        let rack = 1.into();
        edited(
            session,
            &[Command::RackMove {
                track: track(),
                rack,
                position,
            }],
        )
    };
    let moved = to(&before, 3);
    let kinds = |session: &Session| -> Vec<_> {
        let own = session.project().tracks[0].devices.iter();
        own.map(aoto_core::Device::kind).collect()
    };
    assert_eq!(kinds(&before)[2], DeviceKind::Gain);
    assert_eq!(kinds(&moved)[5], DeviceKind::Gain);
    let stop = |session: &Session| edited(session, &[Command::TrackStopNow { track: 1.into() }]);
    // 鳴っているあいだに前へ、止めたあとの余韻の途中で、もとへ。
    let (stopped, back) = (stop(&moved), to(&stop(&moved), 4));
    let quiet = stop(&before);
    let across = render(&[
        (&before, FIRST),
        (&moved, SECOND),
        (&stopped, SECOND),
        (&back, SECOND),
    ]);
    let untouched = render(&[
        (&before, FIRST),
        (&before, SECOND),
        (&quiet, SECOND),
        (&quiet, SECOND),
    ]);
    assert!(across == untouched, "ラックを動かしたら、音が変わりました");
    // 前提: 中のデバイスが新しいものに替わったなら、音は変わる。
    for device in [4, 5] {
        let fresh = render(&[(&before, FIRST), (&swapped(&before, device), SECOND)]);
        assert_ne!(
            fresh[1], untouched[1],
            "デバイス {device} を取り替えても同じ音"
        );
    }
}

/// [`replaced`] を、ラック 1 のチェーン 1 の中で。
fn swapped(session: &Session, device: usize) -> Session {
    let now = session.project().tracks[0].devices[device - 1];
    let insert = Command::DeviceInsert {
        track: 1.into(),
        position: device,
        kind: now.kind(),
        chain: Some("1.1".parse().expect("a chain")),
    };
    let gone = Command::DeviceRemove {
        track: 1.into(),
        device: device.into(),
    };
    let mut commands = vec![gone, insert];
    for param in now.kind().params() {
        commands.push(set(
            device,
            *param,
            now.settings.get(*param).expect("its own"),
        ));
    }
    edited(session, &commands)
}

/// 音源のすぐあとに、EQ (2 番め) とサチュレーター (3 番め) を挿したもの。どちらも、はっきり音を変える。
fn with_added(session: &Session, more: &[Command]) -> Session {
    let insert = |position, kind| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    };
    let mut commands = vec![
        insert(2, DeviceKind::Eq),
        insert(3, DeviceKind::Saturator),
        set(2, ParamId::EqLowCut, BandSwitch::Enabled),
        set(2, ParamId::EqLowCutHz, 80.0),
        set(2, ParamId::EqBell1Hz, 700.0),
        set(2, ParamId::EqBell1Db, 12.0),
        set(2, ParamId::EqBell1Q, 6.0),
        set(3, ParamId::SatDriveDb, 18.0),
        set(3, ParamId::SatMix, 0.7),
    ];
    commands.extend_from_slice(more);
    edited(session, &commands)
}

fn bypass(device: usize, bypassed: bool) -> Command {
    Command::DeviceSetBypass {
        track: 1.into(),
        device: device.into(),
        bypassed,
    }
}

fn samples(blocks: &[Vec<u32>]) -> Vec<f64> {
    let all = blocks.iter().flatten();
    all.map(|bits| f64::from(f32::from_bits(*bits))).collect()
}

/// EQ とサチュレーターの状態も、デバイスの ID についていく: 0 dB の音量を足しても、動かしても、音は途切れない。
#[test]
fn the_state_of_the_new_devices_survives_a_plan_switch_by_id() {
    let before = with_added(&playing(), &[]);
    // チェーンは 音源、EQ、サチュレーター、歪み、クラッシャー、フィルター、音量。音量 (0 dB) を音源のすぐあとへ。
    let moved = edited(
        &before,
        &[Command::DeviceMove {
            track: 1.into(),
            device: 7.into(),
            position: 2,
            chain: None,
        }],
    );
    assert_ne!(before.project(), moved.project());
    let untouched = render(&[(&before, FIRST), (&before, SECOND)]);
    assert_eq!(render(&[(&before, FIRST), (&moved, SECOND)]), untouched);
    for device in [2, 3] {
        let fresh = render(&[(&before, FIRST), (&replaced(&before, device), SECOND)]);
        assert_ne!(fresh[1], untouched[1], "デバイス {device}");
    }
}

/// バイパスの切り替えも、鳴っているチェーンに挿す・抜くのも (#122)、どの種類のデバイスでも、音を飛ばさない: 2 つの音 (切り替えなかった音と、ずっとそうだった音) の
/// あいだを、[`BYPASS`] の時間をかけて動く。1 フレームの差は、2 つの音のそれぞれの差と、開きの 1/240 までに収まる。
#[test]
fn toggling_inserting_and_removing_every_kind_of_device_crossfades_without_a_click() {
    let fade = usize::try_from(BYPASS.frames(SampleRate::clamped(RATE))).expect("frames");
    assert_eq!(fade, 240);
    let base = playing();
    for kind in DeviceKind::ALL
        .into_iter()
        .filter(|kind| kind.part() == ChainPart::Audio)
    {
        // 音源と、このデバイスだけのチェーン。
        let mut commands = vec![
            Command::DeviceRemove {
                track: 1.into(),
                device: 2.into(),
            };
            4
        ];
        commands.push(Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind,
            chain: None,
        });
        commands.extend(match kind {
            DeviceKind::Drive => vec![set(2, ParamId::DriveDb, 12.0)],
            DeviceKind::Crush => vec![set(2, ParamId::CrushBits, 3)],
            DeviceKind::Filter => vec![
                set(2, ParamId::Filter, Filter::Lowpass),
                set(2, ParamId::CutoffHz, 500.0),
            ],
            DeviceKind::Gain => vec![set(2, ParamId::GainDb, 12.0)],
            DeviceKind::Eq => vec![
                set(2, ParamId::EqBell1Hz, 400.0),
                set(2, ParamId::EqBell1Db, 18.0),
            ],
            DeviceKind::Saturator => vec![set(2, ParamId::SatDriveDb, 24.0)],
            DeviceKind::Delay => vec![
                set(2, ParamId::DelaySync, DelaySync::Free),
                set(2, ParamId::DelayTimeMs, 20.0),
                set(2, ParamId::DelayMix, 1.0),
            ],
            // 入れた直後はまだ下げていないので、開きは、下げきった音との開きより大きくならない (メイクアップがないとき)。
            DeviceKind::Compressor => vec![set(2, ParamId::CompThresholdDb, -40.0)],
            DeviceKind::Limiter => vec![set(2, ParamId::LimCeilingDb, -30.0)],
            DeviceKind::Reverb => vec![
                set(2, ParamId::ReverbPreDelayMs, 0.0),
                set(2, ParamId::ReverbMix, 1.0),
            ],
            DeviceKind::Chorus => vec![set(2, ParamId::ChorusMix, 1.0)],
            DeviceKind::Instrument
            | DeviceKind::Scale
            | DeviceKind::Chord
            | DeviceKind::Arpeggiator => Vec::new(),
        });
        let on = edited(&base, &commands);
        let off = edited(&on, &[bypass(2, true)]);
        let without = edited(
            &on,
            &[Command::DeviceRemove {
                track: 1.into(),
                device: 2.into(),
            }],
        );
        for (from, to) in [(&on, &off), (&off, &on), (&on, &without), (&without, &on)] {
            let kept = samples(&render(&[(from, FIRST + 1_000)]));
            let always = samples(&render(&[(to, FIRST + 1_000)]));
            let heard = samples(&render(&[(from, FIRST), (to, 1_000)]));
            let at = |sound: &[f64], frame: usize| sound[frame * 2];
            // 切り替えたフレームの前後: 切り替えなかった音の動きと、開きの 1/240 より大きくは飛ばない。
            let gap = (FIRST..FIRST + fade)
                .map(|frame| (at(&kept, frame) - at(&always, frame)).abs())
                .fold(0.0, f64::max);
            assert!(
                gap > 0.02,
                "{kind:?}: 比べる 2 つの音が、ほとんど同じです ({gap})"
            );
            let jump = at(&heard, FIRST) - at(&kept, FIRST);
            assert!(
                jump.abs() <= gap * 1.5 / 240.0 + 1e-6,
                "{kind:?}: {jump} (開き {gap})"
            );
            // つないでいるあいだの段差は、2 つの音のそれぞれの段差と、開きの 1/240 の和まで。入れるときも、切るときも。
            let step = |sound: &[f64]| {
                (FIRST..FIRST + fade)
                    .map(|frame| (at(sound, frame) - at(sound, frame - 1)).abs())
                    .fold(0.0, f64::max)
            };
            let limit = step(&kept) + step(&always) + gap * 1.5 / 240.0;
            assert!(
                step(&heard) <= limit,
                "{kind:?}: 段差 {} (上限 {limit})",
                step(&heard)
            );
            // 切るときと、状態がバイパスで途切れないデバイスを入れるときは、2 つの音をまっすぐつないだもの。
            let seamless = match kind {
                DeviceKind::Drive
                | DeviceKind::Crush
                | DeviceKind::Gain
                | DeviceKind::Saturator => true,
                DeviceKind::Scale
                | DeviceKind::Chord
                | DeviceKind::Arpeggiator
                | DeviceKind::Instrument
                | DeviceKind::Filter
                | DeviceKind::Eq
                | DeviceKind::Delay
                | DeviceKind::Reverb
                | DeviceKind::Chorus
                | DeviceKind::Compressor
                | DeviceKind::Limiter => false,
            };
            // 挿した遅れのあるデバイスは、履歴が溜まるまで待ってからつなぐ (`tests/routing.rs`)。抜いた遅れのあるデバイスは、
            // つなぐあいだ、元の音も遅れている。
            let late =
                latency(&DeviceSettings::default_of(kind), SampleRate::clamped(RATE)).get() > 0;
            let toggled = [from, to]
                .iter()
                .all(|session| session.project().tracks[0].devices.len() == 2);
            if (toggled || !late) && (seamless || from.project() == on.project()) {
                // どちら向きでも、ちょうど 5 ms で着く。
                let end = (FIRST + fade) * 2;
                assert_eq!(heard[end..], always[end..], "{kind:?}");
                assert_ne!(heard[end - 4], always[end - 4], "{kind:?}");
                for frame in FIRST..FIRST + fade {
                    let t = (frame - FIRST + 1) as f64 / 240.0;
                    let expected = at(&kept, frame) * (1.0 - t) + at(&always, frame) * t;
                    let error = (at(&heard, frame) - expected).abs();
                    assert!(error < 1e-5, "{kind:?} {frame}: {error}");
                }
            }
        }
    }
}

/// バイパスし終わった EQ とフィルターは、それまでに聴いた音を忘れる: 戻したときの音は、ずっとバイパスしていたのと同じ。
#[test]
fn a_resonance_switched_back_on_does_not_replay_what_it_heard_before_the_bypass() {
    let eq = only(
        DeviceKind::Eq,
        &[
            (ParamId::EqBell1Hz, 110.0.into()),
            (ParamId::EqBell1Db, 24.0.into()),
            (ParamId::EqBell1Q, 20.0.into()),
        ],
    );
    let filter = only(
        DeviceKind::Filter,
        &[
            (ParamId::Filter, Filter::Lowpass.into()),
            (ParamId::CutoffHz, 110.0.into()),
            (ParamId::Resonance, 1.0.into()),
        ],
    );
    for on in [eq, filter] {
        let off = edited(&on, &[bypass(2, true)]);
        let sounded = render(&[(&on, FIRST), (&off, SECOND), (&on, SECOND)]);
        let silent = render(&[(&off, FIRST), (&off, SECOND), (&on, SECOND)]);
        assert_ne!(sounded[0], silent[0], "前提: デバイスは音を変えている");
        assert!(
            sounded[2] == silent[2],
            "バイパスし終わったデバイスの状態が残っています (`Unit::shut` で消してください)"
        );
    }
}

/// 止めたトラックが遅れのぶんを出している途中で計画が替わっても、最後の音は切れない。
#[test]
fn a_plan_switch_right_after_a_stop_does_not_cut_the_late_tail() {
    let playing = only(DeviceKind::Saturator, &[]);
    let stopped = edited(&playing, &[Command::TrackStopNow { track: 1.into() }]);
    // 音に関わらない編集。
    let renamed = edited(
        &stopped,
        &[Command::SceneAdd {
            name: "Later".to_owned(),
        }],
    );
    let heard = |frames: usize| {
        let mut engine = Engine::new(RATE);
        let mut heard = Vec::new();
        for (session, frames) in [
            (&playing, FIRST),
            (&stopped, frames),
            (&renamed, 600 - frames),
        ] {
            let mut out = vec![0.0f32; frames * 2];
            engine.render(&plan(session), &mut out);
            heard.extend(bits(&out));
        }
        heard
    };
    let reference = heard(600);
    let last = reference.iter().rposition(|x| *x != 0).expect("sound") / 2 - FIRST;
    // 発音の余韻 (240 フレーム) が鳴り終わったあと、レートを上げ下げするフィルターの長さ (遅れの 2 倍) まで続いている。
    assert!((240 + 38..=240 + 2 * 38).contains(&last), "{last}");
    for frames in (0..=300).step_by(7) {
        assert!(
            heard(frames) == reference,
            "止めてから {frames} フレームで計画を替えると、音が変わります"
        );
    }
}

/// サチュレーターの遅れと、トランスポートの組み合わせ: 頭出し・ループの折り返し・停止と開始・カウントインのどこを通っても、
/// (バイパスした) サチュレーターを挿したトラックは、挿さないトラックの、ちょうど 38 フレームあとの音。
/// メトロノームも同じだけ遅れて、音符とそろったまま。曲の位置は変わらない。
#[test]
fn a_late_track_is_the_same_track_38_frames_later_through_every_move_of_the_transport() {
    const LATE: usize = 38;
    let at = SongPosition::Beats;
    let steps: [(&[Command], usize); 10] = [
        (&[Command::TempoSet { bpm: 300.0 }], 5_000),
        (&[Command::TransportSeek { position: at(2.1) }], 5_000),
        (
            &[
                Command::LoopSet {
                    start: at(0.3),
                    end: at(0.9),
                },
                Command::LoopSetEnabled { enabled: true },
                Command::TransportSeek { position: at(0.4) },
            ],
            20_011,
        ),
        // 余韻の途中、遅れを出している途中、鳴り終わったあとで、動かし直す。
        (&[Command::TransportStop], 100),
        (&[Command::TransportStart], 3_000),
        (&[Command::TransportStop], 255),
        (&[Command::TransportStart], 3_000),
        (&[Command::TransportStop], 900),
        // 1 小節 (4 拍) を数えてから動く。数えているあいだは、前の余韻だけ。
        (
            &[Command::CountInSet { bars: 1 }, Command::TransportStart],
            50_000,
        ),
        (&[Command::TransportStop], 2_000),
    ];
    let play = |late: bool, click: bool| {
        // 余韻を持つデバイス (フィルター) と、時計を持つデバイス (サンプルホールド) も効いている。
        let mut session = playing();
        if late {
            // チェーンの末尾に挿す (サンプルホールドの刻みは、音より先に始まっているので、その前で遅らせると、拾う値が変わる)。
            let last = session.project().tracks[0].devices.len() + 1;
            let insert = Command::DeviceInsert {
                track: 1.into(),
                position: last,
                kind: DeviceKind::Saturator,
                chain: None,
            };
            run(&mut session, &[insert, bypass(last, true)]);
        }
        run(
            &mut session,
            &[Command::MetronomeSetEnabled { enabled: click }],
        );
        let mut engine = Engine::new(RATE);
        let (mut heard, mut places) = (Vec::new(), Vec::new());
        for (commands, frames) in &steps {
            run(&mut session, commands);
            let mut out = vec![0.0f32; frames * 2];
            engine.render(&plan(&session), &mut out);
            heard.extend(out);
            places.push(engine.beat_position());
        }
        (heard, places)
    };
    for click in [false, true] {
        let (plain, places) = play(false, click);
        let (late, late_places) = play(true, click);
        assert_eq!(
            late_places, places,
            "遅れのあるデバイスで、曲の位置が変わりました"
        );
        for (index, heard) in late.iter().enumerate() {
            let expected = index.checked_sub(LATE * 2).map_or(0.0, |at| plain[at]);
            assert!(
                (heard - expected).abs() < 1e-6,
                "フレーム {}: {heard} (期待は {expected})",
                index / 2
            );
        }
    }
}

/// バイパス中に動かした値は、戻したときに、向かう途中なしで効く (値と一緒に戻しても)。
#[test]
fn a_value_moved_while_bypassed_is_there_when_the_device_comes_back() {
    let on = playing();
    let off = edited(&on, &[bypass(GAIN, true)]);
    let quiet = edited(&off, &[set(GAIN, ParamId::GainDb, -18.0)]);
    let back = edited(&quiet, &[bypass(GAIN, false)]);
    // 音量は最後のデバイスで、状態を持たない: ずっと -18 dB でバイパスしていたのと、同じ音になる。
    let moved = render(&[(&off, FIRST), (&back, SECOND)]);
    let always = render(&[(&quiet, FIRST), (&back, SECOND)]);
    assert_eq!(moved, always);
}

/// 上限の数の EQ が、どのバンドも +24 dB で同じ周波数を持ち上げても (32-bit float に入らない大きさ)、出力は有限。
#[test]
fn a_full_chain_of_equalizers_at_maximum_gain_stays_finite() {
    let mut session = playing();
    for _ in 5..aoto_core::MAX_DEVICES_PER_TRACK {
        let insert = Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind: DeviceKind::Eq,
            chain: None,
        };
        run(&mut session, &[insert]);
        for (param, value) in [
            (ParamId::EqBell1Db, 24.0),
            (ParamId::EqBell2Db, 24.0),
            (ParamId::EqBell1Hz, 220.0),
            (ParamId::EqBell2Hz, 220.0),
            (ParamId::EqLowShelfDb, 24.0),
            (ParamId::EqLowShelfHz, 2_000.0),
            (ParamId::EqHighShelfDb, 24.0),
            (ParamId::EqHighShelfHz, 20.0),
        ] {
            run(&mut session, &[set(2, param, value)]);
        }
    }
    let heard = samples(&render(&[(&session, 5_000)]));
    assert!(heard.iter().all(|x| x.is_finite()));
    let peak = heard.iter().fold(0.0f64, |peak, x| peak.max(x.abs()));
    assert!(peak > 1e30, "上限に届いていません: {peak:e}");
}

/// サチュレーターの遅れは、バイパスしても割合を 0 にしても変わらず、止めたトラックの最後の 38 フレームは切れない。
#[test]
fn the_latency_is_constant_and_the_late_tail_of_a_stopped_track_is_heard() {
    let rate = SampleRate::clamped(RATE);
    let late =
        usize::try_from(latency(&DeviceSettings::default_of(DeviceKind::Saturator), rate).get())
            .expect("frames");
    assert_eq!(late, 38);
    for kind in DeviceKind::ALL {
        let expected = match kind {
            DeviceKind::Saturator => 38,
            // 1.5 ms。
            DeviceKind::Compressor | DeviceKind::Limiter => 72,
            _ => 0,
        };
        assert_eq!(
            latency(&DeviceSettings::default_of(kind), rate).get(),
            expected
        );
    }
    let plain = playing();
    let insert = Command::DeviceInsert {
        track: 1.into(),
        position: 6,
        kind: DeviceKind::Saturator,
        chain: None,
    };
    let dry = edited(&plain, &[insert.clone(), set(6, ParamId::SatMix, 0.0)]);
    let bypassed = edited(&plain, &[insert, bypass(6, true)]);
    let stop = |session: &Session| edited(session, &[Command::TrackStopNow { track: 1.into() }]);
    let whole = |session: &Session| render_tail(session, &stop(session));
    let reference = whole(&plain);
    assert!(reference[reference.len() - 2 * late..]
        .iter()
        .all(|x| *x == 0));
    let last = reference.iter().rposition(|x| *x != 0).expect("sound");
    for session in [&dry, &bypassed] {
        let heard = whole(session);
        // 余韻が終わったかは、遅らせた音も見て決める: 遅らせたぶんまで出たあとに、聞こえない音が少し続くことはある。
        let end = last + 1 + 2 * late;
        assert_eq!(heard[2 * late..end], reference[..=last]);
        let after = samples(&[heard[end..].to_vec()]);
        assert!(peak(&after) < INAUDIBLE, "{}", peak(&after));
    }
}

/// `playing` を鳴らし、`stopped` に替えて、余韻がなくなるまで鳴らす (小さなブロックで)。
fn render_tail(playing: &Session, stopped: &Session) -> Vec<u32> {
    let mut engine = Engine::new(RATE);
    let mut heard = Vec::new();
    for (session, blocks) in [(playing, 30), (stopped, 150)] {
        let plan = plan(session);
        for _ in 0..blocks {
            let mut out = vec![0.0f32; 2 * 100];
            engine.render(&plan, &mut out);
            heard.extend(bits(&out));
        }
    }
    heard
}

/// 1 つの計画の置き場を受け取れるのは、1 つのエンジンだけ。2 つめのエンジンは黙り、写しなら同じ音になる。
#[test]
fn a_plan_plays_on_one_engine_and_its_clone_on_another() {
    let plan = plan(&with_added(&playing(), &[]));
    let copy = plan.clone();
    let heard = |plan: &RenderPlan| {
        let mut out = vec![0.0f32; 2_000];
        Engine::new(RATE).render(plan, &mut out);
        bits(&out)
    };
    let first = heard(&plan);
    assert!(first.iter().any(|x| *x != 0));
    assert!(heard(&plan).iter().all(|x| *x == 0));
    assert_eq!(heard(&copy), first);
}

/// 0 dB を超えた音は、EQ とサチュレーターを通っても、そのまま出る。
#[test]
fn a_level_over_zero_db_survives_the_new_devices() {
    let loud = with_added(
        &playing(),
        &[
            set(2, ParamId::EqBell1Db, 24.0),
            set(3, ParamId::SatOutputDb, 24.0),
        ],
    );
    let peak = samples(&render(&[(&loud, 20_000)]))
        .iter()
        .fold(0.0f64, |peak, x| peak.max(x.abs()));
    assert!(peak > 5.0, "{peak}");
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どのレートでも、パラメータを端から端へ速く動かし続けても、上限いっぱいのチェーンでも、出力は有限で、
    /// 非正規化数がない。止めて、余韻の途中でデバイスをすべてバイパスすると、ちょうど 0 に落ち着く
    /// (余韻が自分で終わることは `tests/tails.rs`)。
    #[test]
    fn extreme_motion_of_the_new_devices_stays_finite_at_every_rate(
        rate in prop::sample::select(&[8_000u32, 44_100, 48_000, 192_000, 768_000][..]),
        kinds in prop::collection::vec(prop::sample::select(&ADDED[..]), 1..=11),
        moves in prop::collection::vec((2usize..13, added_param(), 1usize..200), 1..60),
    ) {
        let mut session = playing();
        for kind in kinds {
            let insert = Command::DeviceInsert { track: 1.into(), position: 2, kind, chain: None };
            run(&mut session, &[insert]);
        }
        let (mut engine, mut planner) = (Engine::new(rate), Planner::new(rate));
        let mut listen = |session: &Session, frames: usize| {
            let plan = planner.plan(Generation::FIRST, session.project(), session.runtime()).expect("room");
            let mut out = vec![0.0f32; frames * 2];
            engine.render(&plan, &mut out);
            out
        };
        for (device, (param, value), frames) in moves {
            let _ = session.dispatch(&set(device, param, value));
            let out = listen(&session, frames);
            prop_assert!(out.iter().all(|x| x.is_finite() && !x.is_subnormal()), "{param:?}");
        }
        let late = Planner::new(rate)
            .plan(Generation::FIRST, session.project(), session.runtime())
            .expect("room")
            .latency_frames();
        run(&mut session, &[Command::TrackStopNow { track: 1.into() }]);
        let ringing = listen(&session, rate as usize / 100 + 2_000);
        prop_assert!(ringing.iter().all(|x| x.is_finite() && !x.is_subnormal()));
        for device in 2..=session.project().tracks[0].devices.len() {
            run(&mut session, &[bypass(device, true)]);
        }
        // 先読みのあるデバイスは、バイパスしても遅れを残す。その分の音が出きるまで待つ。
        listen(&session, rate as usize / 100 + 2_000 + late as usize);
        prop_assert!(listen(&session, 100).iter().all(|x| x.to_bits() == 0));
    }
}

/// 音源のすぐあとに `kind` だけを挿し、`values` にしたもの。ほかのエフェクトはない。
fn only(kind: DeviceKind, values: &[(ParamId, ParamValue)]) -> Session {
    let remove = Command::DeviceRemove {
        track: 1.into(),
        device: 2.into(),
    };
    let mut commands = vec![remove; 4];
    commands.push(Command::DeviceInsert {
        track: 1.into(),
        position: 2,
        kind,
        chain: None,
    });
    commands.extend(values.iter().map(|(param, value)| set(2, *param, *value)));
    edited(&playing(), &commands)
}

fn peak(samples: &[f64]) -> f64 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// 独立レビュー (#99): 110 Hz のノートに 110 Hz のベル (+24 dB、Q 20) をかけて鳴らしながら Q を 0.1 に下げると、
/// 途中のピークが 225 (+47 dBFS) になっていた。前後の、落ち着いているときのピークの、大きいほうを超えない。
#[test]
fn lowering_the_q_of_a_sounding_band_does_not_burst() {
    for (db, from, to) in [(24.0, 20.0, 0.1), (24.0, 20.0, 1.0), (12.0, 8.0, 1.0)] {
        let before = only(
            DeviceKind::Eq,
            &[
                (ParamId::EqBell1Hz, 110.0.into()),
                (ParamId::EqBell1Db, db.into()),
                (ParamId::EqBell1Q, from.into()),
            ],
        );
        let after = edited(&before, &[set(2, ParamId::EqBell1Q, to)]);
        let heard = render(&[(&before, 48_000), (&after, 4_800), (&after, 9_600)]);
        let [old, during, new] = [0, 1, 2].map(|n| peak(&samples(&heard[n..=n])));
        println!("+{db} dB, Q {from} → {to}: {old:.2} → {during:.2} → {new:.2}");
        assert!(during <= 1.05 * old.max(new), "{old} → {during} → {new}");
    }
}

fn advance(engine: &mut Engine, session: &Session, frames: usize) -> Vec<u32> {
    let mut out = vec![0.0f32; frames * 2];
    engine.render(&plan(session), &mut out);
    bits(&out)
}

/// `kind` のパラメータすべてを、範囲の中の割合 `picks` の値にするコマンド。
fn anywhere(device: usize, kind: DeviceKind, picks: &[f32]) -> Vec<Command> {
    let picks = picks.iter().cycle();
    let params = kind.params().iter().zip(picks);
    params
        .map(|(param, pick)| {
            let value = match param.descriptor().range {
                Range::Number {
                    min, max, integer, ..
                } => {
                    let value = min + (max - min) * pick;
                    ParamValue::Number(if integer { value.round() } else { value })
                }
                Range::Choice { choices } => {
                    // 0〜1 を選択肢の数で等分した、`pick` の入る区間。
                    let share = 1.0 / choices.len() as f32;
                    let chosen = choices.iter().zip(1u8..);
                    let mut chosen = chosen.filter(|(_, n)| pick <= &(share * f32::from(*n)));
                    chosen.next().map_or(choices[0], |(choice, _)| *choice)
                }
            };
            set(device, *param, value)
        })
        .collect()
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// トラックを消したら、そのトラックが持っていた音 (発音、どの種類のデバイスの余韻も) は、次のコールバックから、
    /// ちょうど 0。消したことが届かず、Undo で戻したあとの計画だけが届いても、同じ。
    /// 種類を足せば、[`DeviceKind::ALL`] から、ここでも試される。
    #[test]
    fn a_cut_track_is_silent_from_the_next_callback_whatever_devices_it_had(
        picks in prop::collection::vec(0.0f32..=1.0, 1..24),
        bypassed in any::<bool>(),
        heard in 1usize..6_000,
        stopped in prop::option::of(1usize..400),
        seen in any::<bool>(),
    ) {
        for kind in DeviceKind::ALL.into_iter().filter(|kind| kind.part() == ChainPart::Audio) {
            let mut session = playing();
            let last = session.project().tracks[0].devices.len() + 1;
            run(&mut session, &[Command::DeviceInsert { track: 1.into(), kind, position: last, chain: None }]);
            run(&mut session, &anywhere(last, kind, &picks));
            let mut engine = Engine::new(RATE);
            advance(&mut engine, &session, heard);
            if bypassed {
                run(&mut session, &[Command::DeviceSetBypass {
                    track: 1.into(),
                    device: last.into(),
                    bypassed,
                }]);
            }
            if let Some(tail) = stopped {
                run(&mut session, &[Command::TrackStopNow { track: 1.into() }]);
                advance(&mut engine, &session, tail);
            }
            run(&mut session, &[Command::TrackRemove { track: 1.into() }]);
            if seen {
                advance(&mut engine, &session, 0);
            }
            run(&mut session, &[Command::Undo]);
            let out = advance(&mut engine, &session, 2_000);
            let left = out.iter().filter(|x| **x != 0).count();
            prop_assert_eq!(left, 0, "{:?} の余韻が残りました", kind);
        }
    }
}
