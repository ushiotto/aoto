//! 時間の変換・分割・反復 (`aoto_core` の `time`) がメモリ確保をしないことを検査する。
//! 音声スレッドはこれらを `Engine::render` の中から呼ぶ。
//!
//! 落ちたら、確保を `TempoMap::clock` (音声スレッドの外で呼ぶ) の側へ移す。

#![cfg(test)]

use aoto_core::{
    BeatRange, Beats, Bpm, FrameRange, Grid, LoopRegion, SampleFrame, SampleRate, Seek,
    TempoChange, TempoMap, TimeSignature,
};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn time_conversions_never_allocate() {
    let bpm = |value| Bpm::new(value).expect("bpm");
    let changes = (1..=16)
        .map(|bar| TempoChange {
            at: Beats::whole(bar * 4),
            bpm: bpm(100.0 + f64::from(bar)),
        })
        .collect();
    let map = TempoMap::new(bpm(174.0), changes).expect("tempo map");
    let clock = map.clock(SampleRate::new(48_000).expect("sample rate"));
    let events: Vec<Beats> = (0..4096)
        .map(|step| Beats::from_ticks(Beats::whole(step).ticks() / 4))
        .collect();
    let region = LoopRegion::from_beats(
        &clock,
        BeatRange::new(Beats::whole(8), Beats::whole(9)).expect("range"),
    )
    .expect("loop region");
    let seek = Seek {
        at: SampleFrame::new(1000),
        to: clock.frame_at(Beats::whole(32)),
    };
    let signature = TimeSignature::new(7, 8).expect("7/8");

    let mut live = clock.clone();

    let fired = assert_no_alloc(|| {
        let mut fired = 0usize;
        // ループの中を、ループより長いブロックで何度も折り返しながら進む。
        let mut playhead = region.range().start();
        for _ in 0..200 {
            for segment in region.split(playhead, 40_000) {
                let beats = clock.beat_range(segment.range);
                assert!(beats.contains(clock.beats_at(segment.range.start())));
                fired += clock
                    .events_in(segment.range, &events, |at| *at)
                    .map(|event| segment.offset + event.offset)
                    .filter(|offset| *offset < 40_000)
                    .count();
            }
            playhead = region.advance(playhead, 40_000);
        }
        // 頭出しと、格子へのそろえ。
        let mut playhead = SampleFrame::ZERO;
        for _ in 0..200 {
            for segment in seek.split(playhead, 512) {
                fired += clock.events_in(segment.range, &events, |at| *at).count();
            }
            playhead = seek.advance(playhead, 512);
            for grid in [Grid::None, Grid::Bar, Grid::Quarter, Grid::Sixteenth] {
                assert!(clock.next_grid_frame(playhead, grid, signature) >= playhead);
            }
            assert_eq!(clock.frame_at(clock.beats_at(playhead)), playhead);
            assert!(map.bpm_at(clock.beats_at(playhead)) >= bpm(100.0));
        }
        assert!(!FrameRange::block(playhead, 512).is_empty());
        // テンポの付け替えと、続いたフレームの拍。
        for step in 1..=200u64 {
            let at = SampleFrame::new(step * 128);
            live.retempo(at, bpm(if step % 2 == 0 { 120.0 } else { 121.0 }));
            fired += live.beats_from(at).take(128).count();
            assert!(live.frames_since(Beats::ZERO, at) > 0);
        }
        fired
    });
    assert!(fired > 0);
}
