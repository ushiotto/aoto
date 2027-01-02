//! 拍の推定が使うメモリは、音の長さの割に小さい: 20 分のステレオで 8 MB まで。1 時間なら 24 MiB まで: 長さに比例するので、聞く長さの上限の 4 時間でも、
//! 96 MiB まで。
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
const MOST_AN_HOUR: usize = 24 * 1024 * 1024;

#[test]
fn twenty_minutes_and_an_hour_fit() {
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

    // 持つものはレートによらないので、いちばん低いレートで。打音は、見つけられる上限の 1 秒に 20。
    let second: Vec<f64> = (0..8_000)
        .map(|frame| match frame % 400 {
            at if at < 60 => 0.8 - 0.01 * f64::from(at),
            _ => 0.0,
        })
        .collect();
    let empty = HEAP.allocated();
    let limit = empty + MOST_AN_HOUR;
    HEAP.set_limit(limit).expect("more than is used");
    let mut finder = BeatFinder::new(1, SampleRate::new(8_000).expect("rate")).expect("mono");
    for _ in 0..60 * 60 {
        finder.push(&second);
    }
    let beat = finder.finish();
    HEAP.set_limit(usize::MAX).expect("no limit");
    assert!(HEAP.max_allocated() <= limit, "{beat:?}");
}
