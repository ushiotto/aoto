//! 長い音を聞くあいだ、持つのは塊 1 つと、小さい記録だけ: 48 秒のステレオ (まるごとなら 18 MB) で 500 KB まで。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;

use aoto_core::SampleRate;
use aoto_pcm::{Seal, Surveyor};
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

const MOST: usize = 500_000;

#[test]
fn a_survey_holds_one_piece_and_a_small_record() {
    let rate = SampleRate::new(48_000).expect("rate");
    let second = vec![0.25; 96_000];
    let empty = HEAP.allocated();
    HEAP.set_limit(empty + MOST).expect("more than is used");
    let mut surveyor = Surveyor::new(48 * 48_000, 2, rate).expect("room");
    for _ in 0..48 {
        surveyor.push(&second, |_| Seal([0; 32]));
    }
    let survey = surveyor.finish(|_| Seal([0; 32])).expect("whole");
    HEAP.set_limit(usize::MAX).expect("no limit");
    assert_eq!(survey.pieces(), (48 * 48_000_usize).div_ceil(32_768));
    // 聞き終えたら、塊も手放している。
    let kept = HEAP.allocated() - empty;
    assert!(kept < 30_000, "{kept}");
    // 場所が足りなければ、始めずに断る。
    HEAP.set_limit(HEAP.allocated() + 100_000).expect("limit");
    let refused = Surveyor::new(48 * 48_000, 2, rate).is_none();
    HEAP.set_limit(usize::MAX).expect("no limit");
    assert!(refused);
}
