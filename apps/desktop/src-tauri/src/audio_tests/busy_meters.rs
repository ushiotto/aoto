//! 音声スレッドがメーターを書き続けていて、読めないとき。

use std::sync::atomic::AtomicBool;
use std::sync::Barrier;

use aoto_core::ParamId;
use aoto_engine::meters::{Board, Follower};
use aoto_engine::Engine;

use super::*;

/// 音声スレッドの代わりに、`engine` が `board` へ間を置かずに書き続けるあいだに、`read` を `times` 回。
fn while_written<T>(
    engine: &mut Engine,
    board: &Board,
    times: usize,
    read: impl FnMut() -> T,
) -> Vec<T> {
    /// 読む側が落ちても、書く側を残さない。
    struct Done<'a>(&'a AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let (started, done) = (Barrier::new(2), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let (_done, done, started) = (Done(&done), &done, &started);
        scope.spawn(move || {
            engine.publish_meters(board);
            started.wait();
            while !done.load(Ordering::Acquire) {
                engine.publish_meters(board);
            }
        });
        started.wait();
        std::iter::repeat_with(read).take(times).collect()
    })
}

/// `show` の、コンプレッサーが下げている量は、書き込みと重なって読めなくても、0 にはならない: 前に読めた値。まだ 1 度も読めていなければ、
/// 何も言わない (項目ごと出ない)。
#[test]
fn show_never_says_that_a_compressor_rests_because_the_reading_was_lost() {
    let rig = Rig::playing(two_devices());
    for command in [
        Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind: DeviceKind::Compressor,
            chain: None,
        },
        Command::DeviceSetParam {
            track: 1.into(),
            device: 2.into(),
            param: ParamId::CompThresholdDb,
            value: (-40.0).into(),
        },
    ] {
        rig.edit(command);
    }
    rig.mock.pump(12_000).expect("a running stream");
    // 流れは、もう書かない。同じ文書を同じだけ鳴らしたエンジンが、代わりに書く。
    let mut engine = Engine::new(48_000);
    engine.render(&rig.plan_at(48_000), &mut vec![0.0; 24_000]);
    let link = rig.state.audio.lock().expect("lock").link().expect("live");
    let device = rig.state.app().document().session().project().tracks[0].devices[1].id;
    let own = Board::default();
    engine.publish_meters(&own);
    let mut follower = Follower::default();
    let generation = rig.state.app().document().generation();
    let read = follower.read(&own, generation).expect("no other writer");
    let down = read.expect("written").reduction_db(device);
    assert!(down > 1.0, "{down}");

    let show = || {
        let view = handle(&rig.state, &Request::Show).expect("show");
        let found = view.reductions.iter().find(|own| own.device == device);
        found.map(|own| own.reduction_db)
    };
    let unread = while_written(&mut engine, &link.meters, 300, show);
    let wrong = unread
        .iter()
        .flatten()
        .filter(|own| own.to_bits() != down.to_bits());
    assert_eq!(wrong.count(), 0, "{down} {unread:?}");
    assert_eq!(show(), Some(down), "書く人がいなければ、読める");
    let kept = while_written(&mut engine, &link.meters, 300, show);
    assert_eq!(kept, [Some(down); 300]);
}
