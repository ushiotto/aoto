//! 途中でテンポの変わる曲で、イベントからいままでに進んだフレーム数 (`Tempo::frames_between`)。
//!
//! 期待値は、手で解いた例と、どの変化も同じテンポのときの [`TempoClock::frames_since_tick`]。無作為の曲での正解は、エンジンの
//! `tests/song_reference.rs`。

#![cfg(test)]

use aoto_core::{
    BeatPosition, Beats, Bpm, SampleFrame, SampleRate, Tempo, TempoChange, TempoClock, TempoMap,
    MAX_BPM, MIN_BPM, TICKS_PER_BEAT,
};
use proptest::prelude::*;

const BEAT: i64 = TICKS_PER_BEAT.cast_signed();

fn song(initial: f64, changes: &[(u64, f64)]) -> Tempo {
    let bpm = |value| Bpm::new(value).expect("a tempo");
    let changes = changes.iter().map(|(at, own)| TempoChange {
        at: Beats::from_ticks(*at),
        bpm: bpm(*own),
    });
    Tempo::changing(TempoMap::new(bpm(initial), changes.collect()).expect("in order"))
}

fn rate(hz: u32) -> SampleRate {
    SampleRate::new(hz).expect("a rate")
}

/// 2 拍めで 120 から 60、3 拍めで 240 BPM。48 kHz で、1 拍は 24,000、48,000、12,000 フレーム。
#[test]
fn every_stretch_counts_at_its_own_tempo() {
    let tempo = song(
        120.0,
        &[(2 * TICKS_PER_BEAT, 60.0), (3 * TICKS_PER_BEAT, 240.0)],
    );
    let to_four = BeatPosition::new(Beats::from_ticks(4 * TICKS_PER_BEAT), 0);
    let bpm = Bpm::new(240.0).expect("a tempo");
    let now = SampleFrame::new(7);
    let clock = TempoClock::anchored(bpm, rate(48_000), now, to_four);
    let cases = [
        (0, 48_000 + 48_000 + 12_000),
        (BEAT, 24_000 + 48_000 + 12_000),
        (2 * BEAT, 48_000 + 12_000),
        (3 * BEAT, 12_000),
        (4 * BEAT, 0),
        // まだ来ていない拍。
        (5 * BEAT, 0),
        // 曲の頭より前は、はじめのテンポ。
        (-BEAT, 24_000 + 48_000 + 48_000 + 12_000),
        // 4 拍の 1 tick 手前は、前のフレームの中。
        (4 * BEAT - 1, 1),
    ];
    for (since, frames) in cases {
        let own = tempo.frames_between(since, &clock, now);
        assert_eq!(own, Some(frames), "{since}");
    }
}

#[test]
fn a_song_of_one_tempo_leaves_the_answer_to_its_clock() {
    let bpm = Bpm::new(120.0).expect("a tempo");
    let clock = TempoClock::constant(bpm, rate(48_000));
    let own = Tempo::constant(bpm).frames_between(0, &clock, SampleFrame::new(9));
    assert_eq!(own, None);
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 変化がどれも同じテンポなら、いくつあっても、1 つの時計が数えるのと同じ。
    #[test]
    fn changes_to_the_same_tempo_change_no_answer(
        bpm in MIN_BPM..=MAX_BPM,
        hz in prop::sample::select(vec![44_100u32, 48_000, 96_000, 192_000]),
        places in prop::collection::btree_set(1..40 * TICKS_PER_BEAT, 1..50),
        since in -4 * BEAT..40 * BEAT,
        now in 0u64..4_000_000,
        turn in prop::option::of((1u64..4_000_000, 0..30 * TICKS_PER_BEAT)),
    ) {
        let changes: Vec<(u64, f64)> = places.into_iter().map(|at| (at, bpm)).collect();
        let mut clock = TempoClock::constant(Bpm::new(bpm).expect("a tempo"), rate(hz));
        let now = SampleFrame::new(now);
        if let Some((after, to)) = turn {
            // `now` のフレームの中で、`to` へ折り返す: 頭は、`to` の手前にいる。
            let end = clock.beats_at(now).ticks() + after % 20;
            clock.wrap(now, Beats::from_ticks(end), Beats::from_ticks(to));
        }
        let own = song(bpm, &changes).frames_between(since, &clock, now);
        prop_assert_eq!(own, Some(clock.frames_since_tick(since, now)));
    }
}
