//! 時間の型 (`aoto_core` の `time` モジュール) が守るべき性質を、ランダムな入力で検査する。
//!
//! 落ちたら、テストの期待値ではなく `crates/aoto-core/src/time.rs` を直す。
//! ここにある性質は、エンジンが「ブロックをどう切っても同じ音になる」ための前提。

#![cfg(test)]

use aoto_core::{
    BeatRange, Beats, Bpm, FrameRange, Grid, LoopRegion, SampleFrame, SampleRate, Seek,
    TempoChange, TempoClock, TempoMap, TimeError, TimeSignature, MAX_SAMPLE_RATE_HZ,
    MIN_SAMPLE_RATE_HZ, TICKS_PER_BEAT,
};
use proptest::prelude::*;

const GRIDS: [Grid; 8] = [
    Grid::Half,
    Grid::Bars(2),
    Grid::Bars(8),
    Grid::None,
    Grid::Bar,
    Grid::Quarter,
    Grid::Eighth,
    Grid::Sixteenth,
];
/// 性質テストがよく使うサンプルレート。端 (最低・最高) も入れる。
const RATES: [u32; 6] = [
    44_100,
    48_000,
    96_000,
    192_000,
    MIN_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ,
];
const HOUR_SECONDS: u64 = 3600;

fn rate(hz: u32) -> SampleRate {
    SampleRate::new(hz).expect("sample rate")
}

fn bpm(value: f64) -> Bpm {
    Bpm::new(value).expect("bpm")
}

fn any_rate() -> impl Strategy<Value = SampleRate> {
    prop::sample::select(RATES.to_vec()).prop_map(rate)
}

fn any_bpm() -> impl Strategy<Value = Bpm> {
    prop_oneof![
        Just(20.0),
        Just(999.0),
        Just(120.0),
        20.0f64..=999.0,
        (20u32..=999).prop_map(f64::from),
    ]
    .prop_map(bpm)
}

/// テンポの変更が 0〜8 個ある曲。間隔は 1 tick から数千拍まで。
fn any_tempo_map() -> impl Strategy<Value = TempoMap> {
    let gap = prop_oneof![
        1u64..100,
        1u64..TICKS_PER_BEAT * 8,
        1u64..TICKS_PER_BEAT * 5000
    ];
    (any_bpm(), prop::collection::vec((gap, any_bpm()), 0..8)).prop_map(|(initial, steps)| {
        let mut at = 0;
        let changes = steps
            .into_iter()
            .map(|(gap, bpm)| {
                at += gap;
                TempoChange {
                    at: Beats::from_ticks(at),
                    bpm,
                }
            })
            .collect();
        TempoMap::new(initial, changes).expect("tempo map")
    })
}

fn any_clock() -> impl Strategy<Value = (TempoMap, TempoClock)> {
    (any_tempo_map(), any_rate()).prop_map(|(map, rate)| {
        let clock = map.clock(rate);
        (map, clock)
    })
}

/// 0 から 30 時間までのフレーム。半分は 10 時間より後ろから選ぶ。
fn any_frame(clock: &TempoClock) -> impl Strategy<Value = SampleFrame> {
    let per_hour = u64::from(clock.sample_rate().hz()) * HOUR_SECONDS;
    prop_oneof![0..=per_hour * 30, per_hour * 10..=per_hour * 30].prop_map(SampleFrame::new)
}

fn any_signature() -> impl Strategy<Value = TimeSignature> {
    (
        1u8..=64,
        prop::sample::select(vec![1u8, 2, 4, 8, 16, 32, 64]),
    )
        .prop_map(|(numerator, denominator)| {
            TimeSignature::new(numerator, denominator).expect("time signature")
        })
}

fn any_grid() -> impl Strategy<Value = Grid> {
    prop::sample::select(GRIDS.to_vec())
}

/// `total` を、長さ 0 のものも含むいくつかのブロックに切る。
fn any_partition(total: usize) -> impl Strategy<Value = Vec<usize>> {
    prop::collection::vec(0..=total, 0..12).prop_map(move |mut cuts| {
        cuts.push(0);
        cuts.push(total);
        cuts.sort_unstable();
        cuts.windows(2).map(|pair| pair[1] - pair[0]).collect()
    })
}

/// 小節の中での刻み (tick)。`Grid::None` は 1 tick。
fn step_ticks(grid: Grid, signature: TimeSignature) -> u64 {
    match grid {
        Grid::None => 1,
        Grid::Bar => signature.bar().ticks(),
        Grid::Bars(count) => signature.bar().ticks() * u64::from(count),
        Grid::Half => TICKS_PER_BEAT * 2,
        Grid::Quarter => TICKS_PER_BEAT,
        Grid::Eighth => TICKS_PER_BEAT / 2,
        Grid::Sixteenth => TICKS_PER_BEAT / 4,
    }
}

fn is_on_grid(position: Beats, grid: Grid, signature: TimeSignature) -> bool {
    let step = step_ticks(grid, signature);
    match grid {
        // 小節より長い刻みは、曲の頭から数える。
        Grid::Bars(_) => position.ticks().is_multiple_of(step),
        _ => (position.ticks() % signature.bar().ticks()).is_multiple_of(step),
    }
}

/// 理想の (丸めのない) 時刻。拍 `beats` までの秒数。
fn ideal_seconds(map: &TempoMap, beats: Beats) -> f64 {
    let mut seconds = 0.0;
    let mut from = Beats::ZERO;
    let mut tempo = map.initial();
    for change in map.changes() {
        if change.at >= beats {
            break;
        }
        seconds += (change.at.to_f64() - from.to_f64()) * 60.0 / tempo.get();
        from = change.at;
        tempo = change.bpm;
    }
    seconds + (beats.to_f64() - from.to_f64()) * 60.0 / tempo.get()
}

#[test]
fn ten_hours_at_120_bpm_is_exactly_72000_beats_at_every_sample_rate() {
    for hz in RATES {
        let clock = TempoMap::constant(bpm(120.0)).clock(rate(hz));
        let frame = SampleFrame::new(u64::from(hz) * HOUR_SECONDS * 10);
        assert_eq!(clock.beats_at(frame), Beats::whole(72_000), "{hz} Hz");
        assert_eq!(clock.frame_at(Beats::whole(72_000)), frame, "{hz} Hz");
    }
}

#[test]
fn a_tempo_change_takes_effect_from_its_beat() {
    // 4 拍めまで 120 BPM (0.5 秒/拍)、そこから 60 BPM (1 秒/拍)。
    let map = TempoMap::new(
        bpm(120.0),
        vec![TempoChange {
            at: Beats::whole(4),
            bpm: bpm(60.0),
        }],
    )
    .expect("tempo map");
    let clock = map.clock(rate(48_000));
    assert_eq!(clock.frame_at(Beats::whole(4)), SampleFrame::new(96_000));
    assert_eq!(clock.frame_at(Beats::whole(5)), SampleFrame::new(144_000));
    assert_eq!(clock.beats_at(SampleFrame::new(192_000)), Beats::whole(6));
    assert_eq!(
        map.bpm_at(Beats::from_ticks(Beats::whole(4).ticks() - 1)),
        bpm(120.0)
    );
    assert_eq!(map.bpm_at(Beats::whole(4)), bpm(60.0));
}

#[test]
fn invalid_values_are_rejected() {
    for value in [f64::NAN, f64::INFINITY, -120.0, 0.0, 19.999, 999.001] {
        assert_eq!(Bpm::new(value), Err(TimeError::BpmOutOfRange), "{value}");
    }
    for hz in [0, MIN_SAMPLE_RATE_HZ - 1, MAX_SAMPLE_RATE_HZ + 1, u32::MAX] {
        assert_eq!(SampleRate::new(hz), Err(TimeError::SampleRateOutOfRange));
    }
    for (numerator, denominator) in [(0, 4), (65, 4), (4, 0), (4, 3), (4, 128)] {
        assert_eq!(
            TimeSignature::new(numerator, denominator),
            Err(TimeError::InvalidTimeSignature),
            "{numerator}/{denominator}"
        );
    }
    for value in [f64::NAN, f64::INFINITY, -0.001, 1e30] {
        assert_eq!(Beats::from_f64(value), Err(TimeError::BeatsOutOfRange));
    }
    let change = |beats| TempoChange {
        at: Beats::whole(beats),
        bpm: bpm(90.0),
    };
    for changes in [
        vec![change(0)],
        vec![change(4), change(4)],
        vec![change(8), change(4)],
    ] {
        assert_eq!(
            TempoMap::new(bpm(120.0), changes),
            Err(TimeError::TempoChangesOutOfOrder)
        );
    }
    let frame = SampleFrame::new;
    assert_eq!(
        FrameRange::new(frame(2), frame(1)),
        Err(TimeError::ReversedRange)
    );
    assert_eq!(
        BeatRange::new(Beats::whole(2), Beats::whole(1)),
        Err(TimeError::ReversedRange)
    );
    assert_eq!(
        LoopRegion::new(FrameRange::block(frame(7), 0)),
        Err(TimeError::EmptyLoop)
    );
}

#[test]
fn json_cannot_smuggle_in_invalid_values() {
    for json in ["5.0", "1000.0", "null", "\"fast\""] {
        assert!(serde_json::from_str::<Bpm>(json).is_err(), "{json}");
    }
    for json in [
        r#"{"numerator":0,"denominator":4}"#,
        r#"{"numerator":4,"denominator":3}"#,
    ] {
        assert!(
            serde_json::from_str::<TimeSignature>(json).is_err(),
            "{json}"
        );
    }
    for json in [
        r#"{"initial":5.0,"changes":[]}"#,
        r#"{"initial":120.0,"changes":[{"at":0,"bpm":90.0}]}"#,
        r#"{"initial":120.0,"changes":[{"at":20,"bpm":90.0},{"at":10,"bpm":90.0}]}"#,
    ] {
        assert!(serde_json::from_str::<TempoMap>(json).is_err(), "{json}");
    }
    let map: TempoMap = serde_json::from_str(r#"{"initial":174.0}"#).expect("constant tempo");
    assert_eq!(map, TempoMap::constant(bpm(174.0)));
}

#[test]
fn a_grid_finer_than_the_bar_restarts_at_every_bar() {
    // 7/8 拍子の 1 小節は 3.5 拍。1/4 の格子は 0, 1, 2, 3, 3.5 (次の小節), 4.5, ...
    let seven_eight = TimeSignature::new(7, 8).expect("7/8");
    let beats = |value| Beats::from_f64(value).expect("beats");
    assert_eq!(seven_eight.bar(), beats(3.5));
    assert_eq!(
        Grid::Quarter.at_or_after(beats(3.1), seven_eight),
        beats(3.5)
    );
    assert_eq!(
        Grid::Quarter.at_or_after(beats(3.6), seven_eight),
        beats(4.5)
    );
    assert_eq!(
        Grid::Quarter.at_or_before(beats(3.4), seven_eight),
        beats(3.0)
    );
    assert_eq!(Grid::Bar.at_or_after(beats(0.1), seven_eight), beats(3.5));
    assert_eq!(
        Grid::Sixteenth.at_or_after(beats(1.01), TimeSignature::FOUR_FOUR),
        beats(1.25)
    );
}

#[test]
fn a_loop_shorter_than_the_block_wraps_as_often_as_needed() {
    let frame = SampleFrame::new;
    let region = LoopRegion::new(FrameRange::new(frame(10), frame(13)).expect("range"))
        .expect("loop region");
    let segments: Vec<_> = region
        .split(frame(12), 6)
        .map(|segment| {
            (
                segment.offset,
                segment.range.start().get(),
                segment.range.end().get(),
            )
        })
        .collect();
    assert_eq!(segments, [(0, 12, 13), (1, 10, 13), (4, 10, 12)]);
    assert_eq!(region.advance(frame(12), 6), frame(12));
    assert_eq!(region.advance(frame(12), 1), frame(10));
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    #[test]
    fn frames_to_beats_to_frames_is_exact(
        (clock, frame) in any_clock().prop_flat_map(|(_, clock)| {
            let frame = any_frame(&clock);
            (Just(clock), frame)
        })
    ) {
        prop_assert_eq!(clock.frame_at(clock.beats_at(frame)), frame);
    }

    #[test]
    fn beats_to_frames_to_beats_is_off_by_less_than_one_frame(
        (clock, frame, ticks) in any_clock().prop_flat_map(|(_, clock)| {
            let frame = any_frame(&clock);
            (Just(clock), frame, 0u64..TICKS_PER_BEAT)
        })
    ) {
        // 30 時間までのどこかの拍 (フレームの頭とは限らない)。
        let beats = clock.beats_at(frame).saturating_add(Beats::from_ticks(ticks));
        let found = clock.frame_at(beats);
        prop_assert!(clock.beats_at(found) <= beats);
        prop_assert!(beats < clock.beats_at(found.saturating_add(1)));
    }

    #[test]
    fn conversions_are_monotonic_and_mutually_inverse(
        (clock, a, b, ticks) in any_clock().prop_flat_map(|(_, clock)| {
            let (a, b) = (any_frame(&clock), any_frame(&clock));
            (Just(clock), a, b, 0u64..TICKS_PER_BEAT)
        })
    ) {
        // フレーム → 拍は狭義単調増加 (違うフレームには違う拍が当たる)。
        prop_assert_eq!(a.cmp(&b), clock.beats_at(a).cmp(&clock.beats_at(b)));
        prop_assert!(clock.beats_at(a) < clock.beats_at(a.saturating_add(1)));
        // 拍 → フレームは単調増加。
        let low = clock.beats_at(a.min(b));
        let high = clock.beats_at(a.max(b)).saturating_add(Beats::from_ticks(ticks));
        prop_assert!(clock.frame_at(low) <= clock.frame_at(high));
        // frame_at(拍) >= フレーム と 拍 >= beats_at(フレーム) は同じ意味。
        let beats = clock.beats_at(a).saturating_add(Beats::from_ticks(ticks));
        prop_assert_eq!(clock.frame_at(beats) >= b, beats >= clock.beats_at(b));
    }

    #[test]
    fn a_constant_tempo_never_drifts(
        whole_bpm in 20u32..=999,
        hz in prop::sample::select(RATES.to_vec()),
        hours in 0u64..40,
        extra in 0u64..1_000_000_000,
    ) {
        let clock = TempoMap::constant(bpm(f64::from(whole_bpm))).clock(rate(hz));
        let frame = u64::from(hz) * HOUR_SECONDS * hours + extra;
        // 拍 = フレーム × BPM ÷ (60 × サンプルレート) を、ここでは別の式で正確に計算する。
        let exact = u128::from(frame) * u128::from(TICKS_PER_BEAT) * u128::from(whole_bpm)
            / (60 * u128::from(hz));
        let beats = clock.beats_at(SampleFrame::new(frame));
        prop_assert_eq!(u128::from(beats.ticks()), exact);
    }

    #[test]
    fn real_time_error_is_bounded_by_the_number_of_tempo_changes(
        (map, clock, frame) in any_clock().prop_flat_map(|(map, clock)| {
            let frame = any_frame(&clock);
            (Just(map), Just(clock), frame)
        })
    ) {
        let beats = clock.beats_at(frame);
        let ideal = ideal_seconds(&map, beats) * f64::from(clock.sample_rate().hz());
        let late = frame.get() as f64 - ideal;
        // 拍を tick に切り捨てるぶん (1 フレーム未満) と、変更 1 つにつき 1 フレーム未満だけ遅れる。
        // 時間がたっても増えない (0.01 は f64 の丸めの余裕)。
        prop_assert!(late > -0.01, "{late} frames early");
        prop_assert!(late < map.changes().len() as f64 + 1.01, "{late} frames late");
    }

    #[test]
    fn a_tempo_change_lands_exactly_on_a_frame((map, clock) in any_clock()) {
        let mut previous = SampleFrame::ZERO;
        for change in map.changes() {
            let frame = clock.frame_at(change.at);
            prop_assert_eq!(clock.beats_at(frame), change.at);
            prop_assert!(frame > previous);
            previous = frame;
        }
    }

    #[test]
    fn block_partitions_yield_the_same_events_at_the_same_frames(
        (clock, start, frames, mut events, blocks) in any_clock().prop_flat_map(|(_, clock)| {
            let start = any_frame(&clock);
            (Just(clock), start, 0usize..200_000).prop_flat_map(|(clock, start, frames)| {
                let first = clock.beats_at(start).ticks();
                let last = clock.beats_at(start.saturating_add(frames as u64 + 100)).ticks();
                let events = prop::collection::vec(first.saturating_sub(1000)..=last, 0..40);
                (Just(clock), Just(start), Just(frames), events, any_partition(frames))
            })
        })
    ) {
        events.sort_unstable();
        // (拍, 通し番号)。同じ拍のイベントは番号の順に返るはず。
        let events: Vec<(Beats, usize)> = events
            .into_iter()
            .enumerate()
            .map(|(id, ticks)| (Beats::from_ticks(ticks), id))
            .collect();
        let whole = FrameRange::block(start, frames);

        // 期待値は変換だけから作る: フレームがブロックに入るイベントを、並んでいる順に。
        let expected: Vec<(SampleFrame, usize)> = events
            .iter()
            .map(|&(at, id)| (clock.frame_at(at), id))
            .filter(|&(frame, _)| whole.contains(frame))
            .collect();

        let in_one_block: Vec<(SampleFrame, usize)> = clock
            .events_in(whole, &events, |event| event.0)
            .map(|found| {
                assert_eq!(found.frame, start.saturating_add(found.offset as u64));
                (found.frame, found.event.1)
            })
            .collect();
        prop_assert_eq!(&in_one_block, &expected);

        let mut in_many_blocks = Vec::new();
        let mut position = start;
        let mut next_beat = clock.beats_at(start);
        for frames in blocks {
            let block = FrameRange::block(position, frames);
            // 隣り合うブロックの拍の範囲は、すき間も重なりもなくつながる。
            let beats = clock.beat_range(block);
            prop_assert_eq!(beats.start(), next_beat);
            next_beat = beats.end();
            for found in clock.events_in(block, &events, |event| event.0) {
                prop_assert!(found.offset < frames);
                prop_assert_eq!(found.frame, position.saturating_add(found.offset as u64));
                in_many_blocks.push((found.frame, found.event.1));
            }
            position = block.end();
        }
        prop_assert_eq!(&in_many_blocks, &expected);
    }

    #[test]
    fn loop_splitting_covers_every_frame_exactly_once(
        loop_start in 0u64..600,
        loop_frames in 1usize..400,
        position in 0u64..1200,
        (frames, blocks) in (0usize..2000).prop_flat_map(|frames| (Just(frames), any_partition(frames))),
    ) {
        let region = LoopRegion::new(FrameRange::block(SampleFrame::new(loop_start), loop_frames))
            .expect("loop region");
        let (start, end) = (region.range().start().get(), region.range().end().get());

        // 1 フレームずつ進める素朴な再生。
        let mut expected = Vec::with_capacity(frames);
        let mut playhead = position;
        for _ in 0..frames {
            if playhead == end {
                playhead = start;
            }
            expected.push(playhead);
            playhead += 1;
        }

        let mut played = Vec::with_capacity(frames);
        for segment in region.split(SampleFrame::new(position), frames) {
            // 区間はブロックをすき間なく順に覆い、空の区間はない。
            prop_assert_eq!(segment.offset, played.len());
            prop_assert!(!segment.range.is_empty());
            played.extend(segment.range.start().get()..segment.range.end().get());
        }
        prop_assert_eq!(&played, &expected);

        // ブロックをどう切っても、同じフレームを同じ順に再生する。
        let mut in_blocks = Vec::with_capacity(frames);
        let mut playhead = SampleFrame::new(position);
        for frames in blocks {
            for segment in region.split(playhead, frames) {
                in_blocks.extend(segment.range.start().get()..segment.range.end().get());
            }
            playhead = region.advance(playhead, frames);
            prop_assert!(playhead.get() != end);
        }
        prop_assert_eq!(&in_blocks, &expected);
    }

    #[test]
    fn seek_splitting_jumps_once_at_the_exact_frame(
        position in 0u64..1000,
        at in 0u64..2500,
        to in 0u64..2500,
        (frames, blocks) in (0usize..2000).prop_flat_map(|frames| (Just(frames), any_partition(frames))),
    ) {
        let seek = Seek { at: SampleFrame::new(at), to: SampleFrame::new(to) };

        let mut expected = Vec::with_capacity(frames);
        let mut playhead = position;
        let mut pending = true;
        for _ in 0..frames {
            if pending && playhead == at {
                playhead = to;
                pending = false;
            }
            expected.push(playhead);
            playhead += 1;
        }

        let mut played = Vec::with_capacity(frames);
        for segment in seek.split(SampleFrame::new(position), frames) {
            prop_assert_eq!(segment.offset, played.len());
            prop_assert!(!segment.range.is_empty());
            played.extend(segment.range.start().get()..segment.range.end().get());
        }
        prop_assert_eq!(&played, &expected);

        // 頭出しが起きたブロックより後では、もう予約は残っていない。
        let mut in_blocks = Vec::with_capacity(frames);
        let mut playhead = SampleFrame::new(position);
        let mut pending = true;
        for frames in blocks {
            let block = FrameRange::block(playhead, frames);
            if pending {
                for segment in seek.split(playhead, frames) {
                    in_blocks.extend(segment.range.start().get()..segment.range.end().get());
                }
                playhead = seek.advance(playhead, frames);
                pending = !block.contains(seek.at);
            } else {
                in_blocks.extend(block.start().get()..block.end().get());
                playhead = block.end();
            }
        }
        prop_assert_eq!(&in_blocks, &expected);
    }

    #[test]
    fn quantised_positions_are_on_the_grid_and_never_earlier(
        ticks in 0u64..TICKS_PER_BEAT * 100_000,
        grid in any_grid(),
        signature in any_signature(),
    ) {
        let position = Beats::from_ticks(ticks);
        let after = grid.at_or_after(position, signature);
        let before = grid.at_or_before(position, signature);
        prop_assert!(before <= position && position <= after);
        prop_assert!(is_on_grid(after, grid, signature));
        prop_assert!(is_on_grid(before, grid, signature));
        // 境界にいるなら動かない。いないなら、前後の境界のあいだに別の境界はない。
        prop_assert_eq!(is_on_grid(position, grid, signature), before == after);
        prop_assert_eq!(grid.at_or_after(after, signature), after);
        prop_assert_eq!(grid.at_or_before(before, signature), before);
        if before != after {
            let just_before = Beats::from_ticks(after.ticks() - 1);
            prop_assert_eq!(grid.at_or_before(just_before, signature), before);
        }
        // 小節の頭は、小節より長くない格子なら、どれでも境界。
        let bar = signature.bar().ticks();
        let bar_start = Beats::from_ticks(ticks - ticks % bar);
        prop_assert!(matches!(grid, Grid::Bars(_)) || is_on_grid(bar_start, grid, signature));
        prop_assert_eq!(Grid::Bar.at_or_before(position, signature), bar_start);
    }

    #[test]
    fn the_next_grid_frame_is_the_first_boundary_frame_at_or_after(
        (clock, frame) in any_clock().prop_flat_map(|(_, clock)| {
            let frame = any_frame(&clock);
            (Just(clock), frame)
        }),
        grid in any_grid(),
        signature in any_signature(),
    ) {
        let found = clock.next_grid_frame(frame, grid, signature);
        prop_assert!(found >= frame);
        // 見つけたフレームの中に境界がある。
        let block = FrameRange::block(found, 1);
        let beats = clock.beat_range(block);
        let boundary = grid.at_or_after(beats.start(), signature);
        prop_assert!(beats.contains(boundary));
        // それより前 (frame 以降) のフレームには境界がない。
        let skipped = clock.beat_range(FrameRange::new(frame, found).expect("range"));
        prop_assert!(!skipped.contains(grid.at_or_after(skipped.start(), signature)));
    }

    #[test]
    fn a_loop_given_in_beats_starts_and_ends_on_the_frames_of_those_beats(
        (clock, frame) in any_clock().prop_flat_map(|(_, clock)| {
            let frame = any_frame(&clock);
            (Just(clock), frame)
        }),
        length in 1u32..64,
    ) {
        let start = clock.beats_at(frame);
        let end = start.saturating_add(Beats::whole(length));
        let region = LoopRegion::from_beats(&clock, BeatRange::new(start, end).expect("range"))
            .expect("loop region");
        prop_assert_eq!(region.range().start(), frame);
        prop_assert_eq!(region.range().end(), clock.frame_at(end));
    }

    #[test]
    fn time_types_survive_json(map in any_tempo_map(), signature in any_signature()) {
        let json = serde_json::to_string(&map).expect("serialize");
        prop_assert_eq!(serde_json::from_str::<TempoMap>(&json).expect("deserialize"), map);
        let json = serde_json::to_string(&signature).expect("serialize");
        prop_assert_eq!(serde_json::from_str::<TimeSignature>(&json).expect("deserialize"), signature);
    }

    #[test]
    fn beats_round_trip_through_floats_for_display(ticks in 0u64..TICKS_PER_BEAT * 1_000_000) {
        let beats = Beats::from_ticks(ticks);
        prop_assert_eq!(Beats::from_f64(beats.to_f64()), Ok(beats));
    }
}

#[test]
fn clamped_values_land_on_the_nearest_end_of_the_range() {
    use aoto_core::{MAX_BPM, MIN_BPM};
    for (value, expected) in [
        (f64::NAN, MIN_BPM),
        (f64::NEG_INFINITY, MIN_BPM),
        (0.0, MIN_BPM),
        (133.25, 133.25),
        (1e9, MAX_BPM),
        (f64::INFINITY, MAX_BPM),
    ] {
        assert_eq!(Bpm::clamped(value), bpm(expected), "{value}");
    }
    for (hz, expected) in [
        (0, MIN_SAMPLE_RATE_HZ),
        (44_100, 44_100),
        (u32::MAX, MAX_SAMPLE_RATE_HZ),
    ] {
        assert_eq!(SampleRate::clamped(hz).hz(), expected);
    }
}

#[test]
fn a_constant_clock_is_the_clock_of_a_map_without_changes() {
    for hz in [8_000, 44_100, 48_000, 96_000] {
        let rate = SampleRate::new(hz).expect("rate");
        for tempo in [20.0, 120.0, 133.333_333, 999.0] {
            assert_eq!(
                TempoClock::constant(bpm(tempo), rate),
                TempoMap::constant(bpm(tempo)).clock(rate)
            );
        }
    }
}

fn micro_bpm() -> impl Strategy<Value = u32> {
    prop_oneof![
        Just(120_000_000u32),
        Just(121_000_000),
        20_000_000u32..=999_000_000
    ]
}

fn from_micro(micro: u32) -> Bpm {
    bpm(f64::from(micro) / 1e6)
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// `retempo` を何度くり返しても、位置は「区間ごとの進みをそのまま足した有理数」の切り捨てちょうど
    /// (期待値は、変更のたびに丸めない別の式)。逆変換も同じ時計の逆で、続いたフレームの拍も同じ値。
    #[test]
    fn retempo_carries_the_fraction_so_any_number_of_changes_never_drifts(
        hz in prop::sample::select(RATES.to_vec()),
        first in micro_bpm(),
        changes in prop::collection::vec((1u64..200_000, micro_bpm()), 1..40),
        probe in 0u64..400_000,
        extra in 0u64..TICKS_PER_BEAT,
        back in 0u64..TICKS_PER_BEAT * 4,
    ) {
        // 1 フレームで進む拍は (TICKS_PER_BEAT × micro BPM) / span tick。
        let span = 60_000_000 * u128::from(hz);
        let speed = |micro: u32| u128::from(TICKS_PER_BEAT) * u128::from(micro);
        let whole = |ticks: u128| u64::try_from(ticks).expect("fits");
        let mut clock = TempoClock::constant(from_micro(first), rate(hz));
        let (mut numerator, mut at, mut micro) = (0u128, 0u64, first);
        for (gap, next) in changes {
            numerator += u128::from(gap) * speed(micro);
            at += gap;
            micro = next;
            clock.retempo(SampleFrame::new(at), from_micro(next));
            prop_assert_eq!(clock.beats_at(SampleFrame::new(at)).ticks(), whole(numerator / span));
        }
        let exact = |frame: u64| whole((numerator + u128::from(frame - at) * speed(micro)) / span);

        let frame = SampleFrame::new(at + probe);
        prop_assert_eq!(clock.beats_at(frame).ticks(), exact(frame.get()));
        prop_assert_eq!(clock.frame_at(clock.beats_at(frame)), frame);
        let beats = clock.beats_at(frame).saturating_add(Beats::from_ticks(extra));
        let found = clock.frame_at(beats).get();
        prop_assert!(exact(found) <= beats.ticks() && beats.ticks() < exact(found + 1));
        let stepped: Vec<u64> = clock.beats_from(frame).take(300).map(Beats::ticks).collect();
        let direct: Vec<u64> = (0..300).map(|step| exact(frame.get() + step)).collect();
        prop_assert_eq!(stepped, direct);
        // 起点 (最後にテンポを変えたフレーム) より前から歩いても、`beats_at` と同じ: 起点までは、起点の拍のまま。
        let early = SampleFrame::new(at.saturating_sub(back % 200));
        let stepped: Vec<Beats> = clock.beats_from(early).take(300).collect();
        let direct: Vec<Beats> = (0..300).map(|step| clock.beats_at(early.saturating_add(step))).collect();
        prop_assert_eq!(stepped, direct);

        // いまと同じテンポへの変更は、そこから先の変換を何も変えない。変更より前のイベントからのフレーム数も同じ。
        let mut same = clock.clone();
        same.retempo(frame, from_micro(micro));
        let later = SampleFrame::new(frame.get() + extra % 5_000);
        prop_assert_eq!(same.beats_at(later), clock.beats_at(later));
        prop_assert_eq!(same.frame_at(beats), clock.frame_at(beats));
        let since = Beats::from_ticks(clock.beats_at(SampleFrame::new(at)).ticks() + back);
        prop_assert_eq!(same.frames_since(since, later), clock.frames_since(since, later));
    }

    /// 続いたフレームの拍 (`beats_from`) は、テンポの変更をまたいでも `beats_at` と同じ値。
    #[test]
    fn stepping_through_frames_matches_the_direct_conversion(
        (clock, frame) in any_clock().prop_flat_map(|(_, clock)| {
            let frame = any_frame(&clock);
            (Just(clock), frame)
        }),
        near_start in 0u64..2_000_000,
    ) {
        for start in [frame, SampleFrame::new(near_start)] {
            let stepped: Vec<Beats> = clock.beats_from(start).take(3_000).collect();
            let direct: Vec<Beats> = (0..3_000)
                .map(|step| clock.beats_at(start.saturating_add(step)))
                .collect();
            prop_assert_eq!(stepped, direct);
        }
    }
}

/// レビューで測った例: 192 kHz で 120 と 121 BPM を 128 フレームごとに交互に 10,000 区間。
/// 終わりは、有理数で計算した 129,561,600 tick ちょうど (端数を捨てていたときは 129,555,000)。
#[test]
fn alternating_tempos_every_128_frames_end_on_the_exact_tick() {
    let mut clock = TempoClock::constant(bpm(120.0), rate(192_000));
    for segment in 1..10_000u64 {
        let next = if segment % 2 == 1 { 121.0 } else { 120.0 };
        clock.retempo(SampleFrame::new(segment * 128), bpm(next));
    }
    let end = SampleFrame::new(10_000 * 128);
    assert_eq!(clock.beats_at(end), Beats::from_ticks(129_561_600));
    assert_eq!(clock.frame_at(Beats::from_ticks(129_561_600)), end);
}

/// テンポを変える前に起きたイベントからのフレーム数は、新しいテンポが前から続いていたものとして数える。
#[test]
fn frames_since_an_event_before_the_change_use_the_new_tempo() {
    // 48 kHz・120 BPM は 1 拍 24,000 フレーム。1 秒 (2 拍) のところで 60 BPM (1 拍 48,000 フレーム) にする。
    let mut clock = TempoClock::constant(bpm(120.0), rate(48_000));
    let change = SampleFrame::new(48_000);
    clock.retempo(change, bpm(60.0));
    // 拍 1 のイベントは、変更の 1 拍前。60 BPM では 48,000 フレーム前。
    assert_eq!(clock.frames_since(Beats::whole(1), change), 48_000);
    assert_eq!(
        clock.frames_since(Beats::whole(1), SampleFrame::new(48_010)),
        48_010
    );
    // 変更のあとのイベントは、そのフレームから数える。
    assert_eq!(
        clock.frames_since(Beats::whole(3), SampleFrame::new(96_005)),
        5
    );
    assert_eq!(clock.frames_since(Beats::whole(3), change), 0);
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 時計が止まった位置 (`position_at`) を、別のサンプルレート・別のテンポの時計に渡して (`anchored`) 続けても、
    /// 位置は進まず、遅れも 1 tick に満たない: 渡した直後の拍は、止まった拍ちょうど (その拍より前のイベントを、
    /// もう 1 度含むことがない)。そこから先は、「止まった位置 + 進んだぶん」の有理数の切り捨て (別の式) と、
    /// 1 tick も離れない。
    #[test]
    fn a_position_handed_to_a_clock_of_another_rate_neither_jumps_nor_drifts(
        from_hz in prop::sample::select(RATES.to_vec()),
        to_hz in prop::sample::select(RATES.to_vec()),
        before in micro_bpm(),
        after in micro_bpm(),
        stopped in 0u64..40_000_000,
        at in 0u64..40_000_000,
        probe in 0u64..400_000,
    ) {
        let old = TempoClock::constant(from_micro(before), rate(from_hz));
        let position = old.position_at(SampleFrame::new(stopped));
        prop_assert_eq!(position.beats(), old.beats_at(SampleFrame::new(stopped)));
        let new = TempoClock::anchored(from_micro(after), rate(to_hz), SampleFrame::new(at), position);
        // 渡した直後: 止まった拍ちょうど。起点より前のフレームも、その拍。
        prop_assert_eq!(new.beats_at(SampleFrame::new(at)), position.beats());
        prop_assert_eq!(new.beats_at(SampleFrame::new(at / 2)), position.beats());
        prop_assert_eq!(new.origin(), SampleFrame::new(at));
        // 止まった拍のイベントは、渡した先の最初のフレームで起きる (もう済んだ拍は、どのフレームにも入らない)。
        prop_assert_eq!(new.frame_at(position.beats()), SampleFrame::new(at));
        // 進んだ先: 止まった位置 (有理数) + 進んだフレーム × 新しいテンポ。
        let speed = |micro: u32| u128::from(TICKS_PER_BEAT) * u128::from(micro);
        let (old_span, new_span) = (60_000_000 * u128::from(from_hz), 60_000_000 * u128::from(to_hz));
        let exact = (u128::from(stopped) * speed(before) * new_span + u128::from(probe) * speed(after) * old_span)
            / (old_span * new_span);
        let found = u128::from(new.beats_at(SampleFrame::new(at + probe)).ticks());
        prop_assert!(found <= exact && exact - found <= 1, "{found} tick、正確には {exact} tick");
        // 何度渡し直しても (何度開き直しても)、遅れは 1 tick に届かない (1 度に失うのは、1 tick の何兆分の 1)。
        let frame = SampleFrame::new(at + probe);
        let mut handed = new.clone();
        for _ in 0..200 {
            handed = TempoClock::anchored(from_micro(after), rate(to_hz), frame, handed.position_at(frame));
        }
        let (ahead, behind) = (new.beats_at(frame.saturating_add(7)).ticks(), handed.beats_at(frame.saturating_add(7)).ticks());
        prop_assert!(behind <= ahead && ahead - behind <= 1);
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 折り返し ([`TempoClock::wrap`]) を何度くり返しても、位置は「折り返さずに進んだ位置から、周の長さを周の数だけ
    /// 引いたもの」ちょうど (折り返したフレームの頭だけは、範囲の始まりにとどまる)。逆変換も、続いたフレームの拍も、
    /// 同じ時計。途中でテンポを変えても同じ。
    #[test]
    fn wrapping_any_number_of_times_never_drifts(
        hz in prop::sample::select(RATES.to_vec()),
        micro in micro_bpm(),
        next in micro_bpm(),
        start in 0u64..TICKS_PER_BEAT * 3,
        length in TICKS_PER_BEAT / 4..TICKS_PER_BEAT * 2,
        laps in 1usize..60,
        retempo_at in 0usize..60,
        probe in 0u64..64,
    ) {
        let span = 60_000_000 * u128::from(hz);
        let speed = |micro: u32| u128::from(TICKS_PER_BEAT) * u128::from(micro);
        let (from, to) = (Beats::from_ticks(start + length), Beats::from_ticks(start));
        let mut clock = TempoClock::anchored(
            from_micro(micro), rate(hz), SampleFrame::ZERO, aoto_core::BeatPosition::new(to, 0),
        );
        // 始まりから数えた、折り返さない位置 (span 分のいくつか) と、そのフレーム、いまの速さ。
        let (mut walked, mut frame, mut now) = (0u128, 0u64, micro);
        for lap in 1..=laps {
            let at = clock.frame_at(from);
            clock.wrap(at, from, to);
            walked += u128::from(at.get() - frame) * speed(now);
            frame = at.get();
            prop_assert_eq!(clock.beats_at(at), to);
            if lap == retempo_at {
                clock.retempo(at, from_micro(next));
                now = next;
            }
            let gone = lap as u128 * u128::from(length) * span;
            let first = at.saturating_add(probe);
            for (offset, beats) in (probe..).zip(clock.beats_from(first).take(4)) {
                let here = at.saturating_add(offset);
                let exact = (walked + u128::from(offset) * speed(now)).saturating_sub(gone);
                let ticks = u64::try_from(exact / span).expect("fits");
                prop_assert_eq!(clock.beats_at(here), Beats::from_ticks(start + ticks));
                prop_assert_eq!(beats, clock.beats_at(here));
                let fraction = u64::try_from(((exact % span) << 64) / span).expect("fits");
                prop_assert_eq!(clock.position_at(here).fraction(), fraction);
                // 逆: その拍を含む最後のフレーム。
                let found = clock.frame_at(clock.beats_at(here));
                prop_assert!(found >= here);
                prop_assert_eq!(clock.beats_at(found), clock.beats_at(here));
                prop_assert!(clock.beats_at(found.saturating_add(1)) > clock.beats_at(here));
            }
        }
    }
}
