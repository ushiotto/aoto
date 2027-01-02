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

/// 見つかった例 (#604): 頭が、次の tick の 1 フレームの 2^-25 手前にいる。その tick の手前で始まる音は、このフレームから鳴るので、
/// 0 フレームめ。1 フレームめと答えると、途中からの音とみなされる。
#[test]
fn a_sound_that_begins_on_this_frame_is_at_its_first_frame() {
    for (bpm, hz, since, now) in [
        (879.777_156, 48_000, 174_037_516, 58_875),
        (483.287_010, 48_000, 47_667_950, 29_355),
        (651.796_620, 96_000, 256_517_896, 234_259),
    ] {
        let tempo = song(bpm, &[(1, bpm)]);
        let clock = TempoClock::constant(Bpm::new(bpm).expect("a tempo"), rate(hz));
        let now = SampleFrame::new(now);
        assert_eq!(clock.beats_at(now).ticks().cast_signed(), since);
        assert_eq!(tempo.frames_between(since, &clock, now), Some(0), "{bpm}");
    }
}

/// テンポの変わらない時計 `clock` で、`since` の次の tick が、フレームの頭の、1 フレームの 2^-20 より近くの、すぐあとにあるか。そこは、
/// 足した時間では、ちょうど頭にあるのと見分けない (`time/elapsed.rs` の「丸め」)。
fn just_short(clock: &TempoClock, bpm: f64, since: i64, now: SampleFrame) -> bool {
    // 折り返したフレームの頭は、読める位置より手前にいる。2 フレームあとなら、もう追いついている。
    let settled = clock.position_at(now.saturating_add(2));
    let gone = i128::from(settled.beats().ticks()) - i128::from(since) - 1;
    let gone = (gone << 32) + i128::from(settled.fraction() >> 32);
    // 1 フレームに進む tick は `BPM × TICKS_PER_BEAT / (60 × レート)`。BPM は 100 万分の 1 まで。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "999 BPM でも、100 万倍は小さい整数"
    )]
    let micro = (bpm * 1e6).round() as i128;
    let pace = micro * i128::from(TICKS_PER_BEAT);
    let whole = 60_000_000 * i128::from(clock.sample_rate().hz());
    let short = (-gone * whole).rem_euclid(pace << 32);
    short << 20 <= pace << 32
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
        let exact = clock.frames_since_tick(since, now);
        // 境のすぐ手前なら、1 フレーム多く数えてよい。ただし、いまのフレームで始まるもの (0) は、いつもちょうど。
        let more = u64::from(exact > 0 && just_short(&clock, bpm, since, now));
        let own = own.expect("a changing song");
        prop_assert!((exact..=exact + more).contains(&own), "{} {} {}", own, exact, more);
    }

    /// 進んだところは、そこまでの時間を逆に数えると、もとのフレーム数になる: 前にも後ろにも、1 フレームずれない。
    #[test]
    fn a_place_ahead_is_as_many_frames_away(
        initial in MIN_BPM..=MAX_BPM,
        changes in prop::collection::btree_map(1..20 * TICKS_PER_BEAT, MIN_BPM..=MAX_BPM, 1..40),
        hz in prop::sample::select(vec![44_100u32, 48_000, 192_000]),
        from in 0..20 * TICKS_PER_BEAT,
        (now, frames) in (0u64..4_000_000, 0u64..400_000),
    ) {
        let changes: Vec<(u64, f64)> = changes.into_iter().collect();
        let tempo = song(initial, &changes);
        let now = SampleFrame::new(now);
        let clock = |ticks: u64, at| {
            let bpm = tempo.at(Beats::from_ticks(ticks));
            TempoClock::anchored(bpm, rate(hz), at, BeatPosition::new(Beats::from_ticks(ticks), 0))
        };
        let ahead = tempo.beats_ahead(&clock(from, now), now, frames).expect("a changing song");
        let since = i64::try_from(from).expect("small");
        // そこにいる時計から見た、`from` の次の tick からのフレーム数。
        let back = tempo.frames_between(since, &clock(ahead.ticks(), now), now);
        let back = back.expect("a changing song");
        // 切り捨てた 1 tick のぶんだけ、手前に見えてよい。
        prop_assert!((frames.saturating_sub(1)..=frames + 1).contains(&back), "{} {}", back, frames);
        let clock = clock(from, now);
        let further = tempo.beats_ahead(&clock, now, frames + 1).expect("a changing song");
        prop_assert!(further >= ahead);
    }
}
