//! 拍の推定が使うメモリは、音の長さの割に小さい: 20 分のステレオで 8 MB まで。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;

use aoto_core::SampleRate;
use aoto_pcm::BeatFinder;
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

const MOST: usize = 8_000_000;

#[test]
fn twenty_minutes_fit_in_eight_megabytes() {
    let rate = SampleRate::new(48_000).expect("rate");
    // 半秒に 1 つの打音。
    let second: Vec<f64> = (0..96_000)
        .map(|n| {
            let frame = n / 2 % 24_000;
            let size = (1.0 - f64::from(frame) / 4_000.0).max(0.0);
            size * if frame / 200 % 2 == 0 { 0.5 } else { -0.5 }
        })
        .collect();
    let empty = HEAP.allocated();
    HEAP.set_limit(empty + MOST).expect("more than is used");
    let mut finder = BeatFinder::new(2, rate).expect("stereo");
    for _ in 0..1_200 {
        finder.push(&second);
    }
    let beat = finder.finish();
    HEAP.set_limit(usize::MAX).expect("no limit");
    let beat = beat.expect("a beat");
    assert!((beat.bpm - 120.0).abs() < 0.01, "{beat:?}");
    assert!(HEAP.max_allocated() - empty <= MOST);
}
