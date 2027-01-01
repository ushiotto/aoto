//! 時計がテンポの変化を越えるフレームと、テンポの違うところへ折り返すフレーム (`TempoClock::blended`、`turned`)。
//!
//! 期待値は、手で解いた例と、変化のないときの [`TempoClock::wrap`]。無作為の曲での正解は、エンジンの `tests/song_reference.rs`。

#![cfg(test)]

use aoto_core::{
    BeatPosition, Beats, Bpm, SampleFrame, SampleRate, TempoChange, TempoClock, MAX_BPM, MIN_BPM,
    TICKS_PER_BEAT,
};
use proptest::prelude::*;

fn bpm(value: f64) -> Bpm {
    Bpm::new(value).expect("a tempo")
}

fn ticks(value: u64) -> Beats {
    Beats::from_ticks(value)
}

fn frame(value: u64) -> SampleFrame {
    SampleFrame::new(value)
}

fn rate(hz: u32) -> SampleRate {
    SampleRate::new(hz).expect("a rate")
}

/// 120 BPM、48 kHz: 1 フレームは 403.2 tick。
fn clock() -> TempoClock {
    TempoClock::constant(bpm(120.0), rate(48_000))
}

fn change(at: u64, to: f64) -> TempoChange {
    TempoChange {
        at: ticks(at),
        bpm: bpm(to),
    }
}

/// 位置 (tick)。
fn place(clock: &TempoClock, at: u64) -> f64 {
    let position = clock.position_at(frame(at));
    position.beats().ticks() as f64 + position.fraction() as f64 / 2.0f64.powi(64)
}

fn near(own: f64, expected: f64) {
    assert!((own - expected).abs() < 1e-9, "{own} {expected}");
}

#[test]
fn a_frame_over_a_change_goes_on_at_the_new_tempo() {
    // フレーム 1 の頭は 403.2。変化 (504) まで 1/4 フレーム、残りの 3/4 は 60 BPM (201.6 tick)。
    let changes = [change(504, 60.0)];
    let crossed = clock().blended(frame(1), &changes).expect("a change");
    near(place(&crossed, 1), 403.2);
    near(place(&crossed, 2), 655.2);
    // 変化が、次のフレームの頭ちょうどか、その先なら、越えない。
    assert_eq!(clock().blended(frame(0), &changes), None);
    let onto = [change(TICKS_PER_BEAT, 60.0)];
    assert_eq!(clock().blended(frame(23_999), &onto), None);
    assert_eq!(clock().blended(frame(23_999), &[]), None);
}

#[test]
fn a_frame_over_many_changes_adds_up_every_stretch() {
    // 1/4 フレームずつ、120 → 240 → 60 → 480: 100.8 + 201.6 + 50.4 + 403.2。tick に丸めた変化は、100、300、350。
    let changes = [change(100, 240.0), change(300, 60.0), change(350, 480.0)];
    let crossed = clock().blended(frame(0), &changes).expect("changes");
    let left = 1.0 - 100.0 / 403.2 - 200.0 / 806.4 - 50.0 / 201.6;
    near(place(&crossed, 1), 350.0 + left * 1_612.8);
}

#[test]
fn a_turn_spends_the_rest_of_its_frame_at_the_tempo_it_lands_on() {
    // フレーム 2 (806.4) の途中、1,008 で頭へ: 1/2 フレーム残っている。
    let end = (ticks(1_008), &[][..], bpm(120.0));
    let slower = clock().turned(frame(2), end, (ticks(0), &[], bpm(60.0)));
    assert_eq!(slower.blended, None);
    assert_eq!(slower.plain.beats_at(frame(2)), ticks(0));
    near(place(&slower.plain, 3), 100.8);
    near(place(&slower.plain, 4), 302.4);
    // 折り返したすぐ先 (50) の変化も、同じフレームのうち: 60 BPM で 50 tick、残りは 240 BPM。
    let after = [change(50, 240.0)];
    let both = clock().turned(frame(2), end, (ticks(0), &after, bpm(60.0)));
    let blended = both.blended.expect("a change");
    assert_eq!(blended.beats_at(frame(2)), ticks(0));
    near(place(&blended, 3), 50.0 + (0.5 - 50.0 / 201.6) * 806.4);
    // 折り返す手前の変化も。900 から 60 BPM なら、1,008 までに (93.6 / 403.2 + 108 / 201.6) フレーム。
    let before = [change(900, 60.0)];
    let end = (ticks(1_008), &before[..], bpm(60.0));
    let turned = clock().turned(frame(2), end, (ticks(0), &[], bpm(120.0)));
    let left = 1.0 - 93.6 / 403.2 - 108.0 / 201.6;
    near(place(&turned.plain, 3), left * 403.2);
}

/// 終わりを 1 tick 足らず過ぎた頭から、50 倍近く速いところへ折り返しても、折り返すフレームの頭は、行き先ちょうど。
#[test]
fn a_turn_to_a_much_faster_tempo_starts_at_its_first_tick() {
    let slow = TempoClock::constant(bpm(MIN_BPM), rate(48_000));
    let from = slow.beats_at(frame(3));
    let past = slow.position_at(frame(3)).fraction() as f64 / 2.0f64.powi(64);
    assert!(past > 0.5, "{past}");
    let turned = slow.turned(
        frame(3),
        (from, &[], bpm(MIN_BPM)),
        (ticks(7), &[], bpm(MAX_BPM)),
    );
    let blended = turned.blended.expect("more than a tick");
    assert_eq!(
        blended.position_at(frame(3)),
        BeatPosition::new(ticks(7), 0)
    );
    let ratio = MAX_BPM / MIN_BPM;
    let pace = MAX_BPM / 120.0 * 403.2;
    near(place(&blended, 4), 7.0 + past * ratio + pace);
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// テンポがどこも同じなら、前からの折り返しと、時計の中身まで同じ。
    #[test]
    fn a_turn_at_one_tempo_is_the_turn_it_always_was(
        tempo in MIN_BPM..MAX_BPM,
        hz in prop::sample::select(vec![8_000u32, 44_100, 48_000, 192_000]),
        fraction in any::<u64>(),
        start in 0..TICKS_PER_BEAT * 3,
        length in TICKS_PER_BEAT / 4..TICKS_PER_BEAT * 2,
    ) {
        let own = bpm(tempo);
        let position = BeatPosition::new(ticks(start), fraction);
        let mut clock = TempoClock::anchored(own, rate(hz), SampleFrame::ZERO, position);
        let (from, to) = (ticks(start + length), ticks(start));
        for _ in 0..8 {
            let at = clock.frame_at(from);
            let turned = clock.turned(at, (from, &[], own), (to, &[], own));
            clock.wrap(at, from, to);
            prop_assert_eq!(turned.plain, clock.clone());
            prop_assert_eq!(turned.blended, None);
        }
    }
}
