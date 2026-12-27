//! 音を読み込むときのメモリは、絵の表まで含めて、読み始める前に確保し、数える。足りなければ、断る (プロセスごと落ちない)。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;

use aoto_core::SampleRate;
use aoto_pcm::{resident_bytes, Loader};
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

const FRAMES: usize = 2_000_000;
/// 絵の表の大きさの、だいたい (64 フレームごとに 4 バイト)。
const TABLE: usize = FRAMES / 16;

#[test]
fn a_sound_is_reserved_whole_or_refused() {
    let rate = SampleRate::new(48_000).expect("rate");
    let frames = FRAMES as u64;
    let block = vec![0.0; FRAMES / 100];

    let empty = HEAP.allocated();
    let mut loader = Loader::new(frames, 1, rate).expect("room");
    let reserved = HEAP.allocated();
    let counted = usize::try_from(resident_bytes(frames, 1)).expect("small");
    // 差は、いつも同じ大きさの、小さい絵のぶん。
    assert!((counted..counted + 64 * 1024).contains(&(reserved - empty)));
    for _ in 0..100 {
        loader.push(&block);
    }
    let pcm = loader.finish().expect("complete");
    assert_eq!(pcm.bytes(), resident_bytes(frames, 1));
    let held = HEAP.allocated();
    assert!(
        held < reserved + TABLE / 4,
        "仕上げるときには、表を確保しない: {reserved} -> {held}"
    );
    drop(pcm);

    // 音の列は入るが、表が入らない。
    HEAP.set_limit(empty + counted - TABLE / 2)
        .expect("more than is used");
    let refused = Loader::new(frames, 1, rate).is_none();
    HEAP.set_limit(usize::MAX).expect("no limit");
    assert!(refused, "表が入らなければ、読み始めない");
}
