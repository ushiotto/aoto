//! 演奏の印が、音声スレッドから制御側へ、欠けずに届くこと。

use aoto_core::{Beats, SampleFrame, SampleRate, TakeEnd};
use aoto_engine::marks::{Marked, PlayedMark};

use super::scroll::{room, Scroll};

fn mark(at: u64, what: Marked) -> PlayedMark {
    PlayedMark {
        frame: SampleFrame::new(at),
        beat: Beats::ZERO,
        what,
    }
}

/// いちばん悪い 10 秒ぶん (999 BPM の 1/4 拍ごとに 64 本とループ) と、1 度の `render` の上限。
#[test]
fn the_room_follows_from_the_worst_ten_seconds() {
    // 10 秒 × 999 / 60 × 4 = 666 回。
    for (rate, most) in [(48_000, 649), (8_000, 2_534)] {
        let own = room(SampleRate::clamped(rate));
        assert!((65 * 666 + most..65 * 670 + most).contains(&own), "{own}");
    }
}

/// いっぱいになったら、最後の 1 つが終わりの印になる。終わりの印は、いっぱいでも入る。
#[test]
fn a_full_scroll_ends_loudly() {
    for (extra, why) in [(1, TakeEnd::Crowded), (0, TakeEnd::Asked)] {
        let (mut scroll, mut marks) = Scroll::new(4);
        let others = 3 + extra;
        let ended: Vec<bool> = (0..others)
            .map(|at| scroll.write(&mark(at, Marked::Began)))
            .collect();
        assert_eq!(ended.iter().filter(|over| **over).count() as u64, extra);
        if extra == 0 {
            assert!(scroll.write(&mark(9, Marked::Ended(TakeEnd::Asked))));
        }
        let found: Vec<_> = std::iter::from_fn(|| marks.pop().ok()).collect();
        assert_eq!(found.len(), 4);
        assert_eq!(found[3].what, Marked::Ended(why));
    }
}
