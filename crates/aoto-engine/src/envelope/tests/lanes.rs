//! 並列の道 ([`crate::chain`] の `layout`) の中のデバイスの値も、音と一緒に動くか。
//!
//! プロジェクトからはまだ作れないので、計画を作るときに、並列のところを渡す。

use aoto_core::{Command, DeviceKind, LaunchQuantize, LfoRate, LfoShape, Session};

use super::{plan, racked, run, set, target, SR};
use crate::chain::LayoutPlan;
use crate::Engine;

const GAIN: &str = "device_param/3/gain_db";

/// 音源、バイパスしたサチュレーター (遅れるだけ)、ゲイン。ゲインは、線と LFO が動かす。
fn stage() -> Session {
    let mut s = Session::default();
    let track = 1.into();
    let remove = |device: usize| Command::DeviceRemove {
        track: 1.into(),
        device: device.into(),
    };
    run(
        &mut s,
        &[
            Command::TrackAdd { name: "a".into() },
            remove(4),
            remove(3),
            remove(2),
            Command::DeviceInsert {
                track: 1.into(),
                position: 2,
                kind: DeviceKind::Saturator,
                chain: None,
            },
            Command::DeviceSetBypass {
                track: 1.into(),
                device: 2.into(),
                bypassed: true,
            },
            Command::SceneAdd { name: "s".into() },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "c".into(),
            },
            Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: 50,
                start: 0.0,
                length: 4.0,
                velocity: 100,
            },
            // 段と坂。どれも、ブロックの頭ではないところに来る。
            set(
                1,
                GAIN,
                "0:-6:hold 0.0113:-40:hold 0.05:0:hold 0.091:-60 0.17:0 0.2003:-24:hold",
            ),
            Command::LfoAdd {
                track: aoto_core::Host::Track(track),
                shape: LfoShape::Square,
                rate: LfoRate::Hz(20.0),
            },
            Command::LfoSetDepth {
                track: aoto_core::Host::Track(track),
                lfo: 1.into(),
                target: target(GAIN),
                depth: 0.2,
            },
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            },
            Command::ClipLaunch {
                track,
                scene: 1.into(),
            },
        ],
    );
    s
}

/// 遅れの違う道に分かれていても、値は、クリップの同じ拍の音に効く: 遅い道の出口に来るはずの音を、速い道が入口で待っていれば、
/// 値も一緒に待つ。`[サチュレーター | ゲイン]` の和は、`[サチュレーター → ゲイン]` と、サチュレーターだけの音の和になる。
#[test]
fn a_value_in_a_lane_moves_with_the_sound_that_waited_at_the_door() {
    let session = stage();
    let mut dry = session.clone();
    let gain = Command::DeviceRemove {
        track: 1.into(),
        device: 3.into(),
    };
    run(&mut dry, &[gain]);
    let render = |session: &Session, layout: &LayoutPlan, size: usize| {
        let plan = racked(session, layout);
        let mut engine = Engine::new(SR);
        let mut sound = vec![0.0f32; 2 * 9_000];
        for block in sound.chunks_mut(2 * size) {
            engine.render(&plan, block);
        }
        sound
    };
    let split = LayoutPlan::rack(0, &[(1, 1.0), (1, 1.0)]);
    let parted = render(&session, &split, 128);
    let (moved, still) = (
        render(&session, &LayoutPlan::SERIAL, 128),
        render(&dry, &LayoutPlan::SERIAL, 128),
    );
    assert!(moved.iter().zip(&still).any(|(a, b)| (a - b).abs() > 0.05));
    for (at, (racked, (moved, still))) in parted.iter().zip(moved.iter().zip(&still)).enumerate() {
        let sum = moved + still;
        assert!(
            (racked - sum).abs() < 1e-5,
            "frame {}: {racked} / {sum}",
            at / 2
        );
    }
    for size in [1, 32, 500] {
        assert_eq!(parted, render(&session, &split, size), "blocks of {size}");
    }
}

/// 鳴っている途中に、音の遅れの違うところへ移っても、値は、初めからそこにいたのと同じ拍に効く。
#[test]
fn a_value_that_moves_to_a_lane_is_at_its_new_place_from_the_join() {
    let mut session = stage();
    let forward = Command::DeviceMove {
        track: 1.into(),
        device: 3.into(),
        position: 2,
        chain: None,
    };
    run(&mut session, &[forward]);
    // ゲイン → サチュレーター (遅れるだけ) を、ゲインの道と、ミュートしたサチュレーターの道に。どちらも 38 フレーム遅れる。
    let render = |changes: usize| {
        let muted = LayoutPlan::rack(0, &[(1, 1.0), (1, 0.0)]);
        let (serial, racked) = (plan(&session), racked(&session, &muted));
        let mut engine = Engine::new(SR);
        let mut sound = vec![0.0f32; 2 * 9_000];
        let (before, after) = sound.split_at_mut(2 * changes);
        engine.render(&serial, before);
        engine.render(&racked, after);
        sound
    };
    let still = render(9_000);
    // 線が動いている最中 (向かう途中の値がある) でも。
    for changes in [0, 250, 300, 310, 380, 390, 1_220, 2_000, 2_500] {
        for (at, (moved, still)) in render(changes).iter().zip(&still).enumerate() {
            let off = (moved - still).abs();
            assert!(
                off < 1e-6,
                "{off} at frame {}, changed at {changes}",
                at / 2
            );
        }
    }
}

/// 1 列の並べ替えは、並列ができる前と同じ音のまま。数は、`main` (`1a63780d`) で測った、音の重みつきの和。
#[test]
fn a_serial_move_sounds_as_it_did_before_lanes() {
    let render = |changes: usize| {
        let mut session = stage();
        let mut engine = Engine::new(SR);
        let mut sound = vec![0.0f32; 2 * 9_000];
        let (before, after) = sound.split_at_mut(2 * changes);
        engine.render(&plan(&session), before);
        let forward = Command::DeviceMove {
            track: 1.into(),
            device: 3.into(),
            position: 2,
            chain: None,
        };
        run(&mut session, &[forward]);
        engine.render(&plan(&session), after);
        let weighed = sound.iter().enumerate();
        weighed
            .map(|(at, x)| f64::from(*x) * (at % 97 + 1) as f64)
            .sum::<f64>()
    };
    let sums = [1, 250, 310, 390, 1_099, 1_220, 2_500].map(render);
    let before = [
        648.062_905_657_691_4,
        648.062_905_657_691_4,
        456.017_217_113_535_25,
        662.254_053_856_690_6,
        648.062_905_657_691_4,
        649.363_719_457_648_2,
        668.720_918_236_377_3,
    ];
    for (sum, before) in sums.iter().zip(before) {
        assert!((sum - before).abs() < 1e-3, "{sums:?}");
    }
}
