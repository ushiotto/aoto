//! 鳴らしながら並列の形を変えるあいだも、音声スレッドの経路が、確保も解放もしないか。
//!
//! ほかの確保の試験は `tests/realtime.rs` にある。プロジェクトから作れるようになるまで、形はクレートの中からしか決められない。

use aoto_core::{Command, DeviceKind};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

use super::{first, plan, run, set, stage, SR};
use crate::chain::LayoutPlan;
use crate::Engine;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// 鳴らしながら道を作り、形を変え、ほどいても (つなぎ終える前に続けて変えても)、音声スレッドは確保も解放もしない。
#[test]
fn changing_the_shape_while_it_sounds_costs_no_allocation_and_no_free() {
    let mut session = stage();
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
        insert(3, DeviceKind::Chorus),
        remove(3),
        remove(3),
        remove(3),
        Command::Undo,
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
