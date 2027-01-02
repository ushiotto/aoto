//! 線が動かしている値を、画面に送るところ ([`super::feeds::MOVING`])。

use std::sync::Arc;
use std::time::Duration;

use aoto_core::Command;

use super::tests::{dispatch, handle, state};

/// 線が動かしている値も、窓が見えているあいだだけ。見えないあいだは、アプリの錠も取らない。画面が頼めば、変わっていなくても、並びごと。
#[test]
fn values_that_lines_move_are_read_only_while_the_window_is_visible() {
    let (state, mock) = state();
    let line = Command::EnvelopeSet {
        track: 1.into(),
        scene: aoto_core::LineHome::Song,
        target: "track_mix/pan".parse().expect("a target"),
        points: vec!["0:0.25".parse().expect("a point")],
    };
    handle(&state, &dispatch(line)).expect("a line");
    let mut feed = aoto_app::MovingFeed::default();
    let silent = state.moving(&mut feed, true).expect("the empty list");
    assert_eq!(silent.values, [], "まだ 1 度も鳴っていない");
    mock.pump(700).expect("a running stream");
    let state = Arc::new(state);
    {
        // 錠を取れば、答えは来ない。
        let _held = state.app();
        let (tell, told) = std::sync::mpsc::channel();
        let (state, mut feed) = (Arc::clone(&state), aoto_app::MovingFeed::default());
        std::thread::spawn(move || tell.send(state.moving(&mut feed, false)));
        let told = told.recv_timeout(Duration::from_secs(10));
        assert_eq!(told.expect("錠を待っている"), None);
    }
    let whole = state.moving(&mut feed, true).expect("the whole");
    assert_eq!(whole.values, [Some(0.25.into())]);
    assert_eq!(whole.targets.as_ref().map(Vec::len), Some(1));
    assert_eq!(state.moving(&mut feed, true), None);
    state.want_moving();
    assert_eq!(state.moving(&mut feed, true).as_ref(), Some(&whole));
    assert_eq!(state.moving(&mut feed, true), None);
    assert_eq!(state.moving(&mut feed, false), None);
    assert_eq!(state.moving(&mut feed, true), Some(whole));

    mock.unplug("mock:a");
    state.tick_audio();
    // 流れがなくなっても、曲は、止まったところに立っている: 曲の線の値は、そこのもの (止めたときと同じ)。
    assert_eq!(state.moving(&mut feed, true), None);
}
