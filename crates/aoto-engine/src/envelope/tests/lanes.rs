//! 並列の道 ([`crate::chain`] の `layout`) の中のデバイスの値も、音と一緒に動くか。
//!
//! プロジェクトからはまだ作れないので、できた計画に並列のところを作って鳴らす。

use aoto_core::{Command, DeviceKind, LaunchQuantize, LfoRate, LfoShape, Session};

use assert_no_alloc::{assert_no_alloc, AllocDisabler};

use super::{first, plan, run, set, target, SR};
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
                track,
                shape: LfoShape::Square,
                rate: LfoRate::Hz(20.0),
            },
            Command::LfoSetDepth {
                track,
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
        let plan = plan(session);
        let track = first(&plan);
        let plan = plan.laid_out(track, layout.clone());
        let mut engine = Engine::new(SR);
        let mut sound = vec![0.0f32; 2 * 9_000];
        for block in sound.chunks_mut(2 * size) {
            engine.render(&plan, block);
        }
        sound
    };
    let split = LayoutPlan::rack(0, &[(1, 1.0), (1, 1.0)]);
    let racked = render(&session, &split, 128);
    let (moved, still) = (
        render(&session, &LayoutPlan::SERIAL, 128),
        render(&dry, &LayoutPlan::SERIAL, 128),
    );
    assert!(moved.iter().zip(&still).any(|(a, b)| (a - b).abs() > 0.05));
    for (at, (racked, (moved, still))) in racked.iter().zip(moved.iter().zip(&still)).enumerate() {
        let sum = moved + still;
        assert!(
            (racked - sum).abs() < 1e-5,
            "frame {}: {racked} / {sum}",
            at / 2
        );
    }
    for size in [1, 32, 500] {
        assert_eq!(racked, render(&session, &split, size), "blocks of {size}");
    }
}

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// 鳴らしながら道を作り、形を変え、ほどいても (つなぎ終える前に続けて変えても)、音声スレッドは確保も解放もしない。
#[test]
fn changing_the_shape_while_it_sounds_costs_no_allocation_and_no_free() {
    let mut session = super::stage();
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    let line = set(1, "device_param/8/eq_bell2_db", "0:-6 0.5:12 1:0");
    run(&mut session, &[line, launch.clone()]);
    let insert = |position, kind| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
    };
    let remove = |device: usize| Command::DeviceRemove {
        track: 1.into(),
        device: device.into(),
    };
    // コンプレッサー、歪み、クラッシュ、フィルター、ゲイン、サチュレーター、EQ、リミッター。
    let layouts = [
        LayoutPlan::rack(0, &[(1, 1.0), (4, 0.5)]),
        LayoutPlan::rack(0, &[(1, 1.0), (4, 0.2)]),
        LayoutPlan::rack(1, &[(4, 1.0), (1, 0.5), (0, 1.0)]),
        LayoutPlan::rack(1, &[(4, 1.0), (0, 1.0)]),
        LayoutPlan::SERIAL,
        LayoutPlan::rack(0, &[(0, 1.0), (8, 1.0)]),
    ];
    let edits = [
        insert(3, DeviceKind::Reverb),
        insert(3, DeviceKind::Delay),
        remove(3),
        remove(3),
        Command::Undo,
        Command::Undo,
        Command::TrackStop { track: 1.into() },
    ];
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0f32; 2 * 128];
    let mut heard = 0;
    for blocks in [1, 12] {
        for edit in &edits {
            for layout in &layouts {
                let serial = plan(&session);
                let track = first(&serial);
                let racked = serial.laid_out(track, layout.clone());
                for _ in 0..blocks {
                    assert_no_alloc(|| engine.render(&racked, &mut out));
                    heard += usize::from(out.iter().any(|x| *x != 0.0));
                }
            }
            run(&mut session, std::slice::from_ref(edit));
        }
        // 最後に止めたので、鳴らし直す。
        run(&mut session, std::slice::from_ref(&launch));
    }
    assert!(heard > 200, "{heard}");
}
