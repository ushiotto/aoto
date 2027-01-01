//! 拍の推定の決まり: どこで区切って渡しても同じ答え、どんな音でも止まって答える、分からないときは、わけを言う。
//! どれだけ当たるかは `beat.rs`。

#![cfg(test)]

use aoto_core::SampleRate;
use aoto_pcm::{Beat, BeatFinder, Loader, NoBeat, BEAT_TEMPOS};
use proptest::prelude::*;

fn rate(hz: u32) -> SampleRate {
    SampleRate::new(hz).expect("rate")
}

fn ask(samples: &[f64], channels: u16, hz: u32) -> Result<Beat, NoBeat> {
    let mut finder = BeatFinder::new(channels, rate(hz)).expect("channels");
    finder.push(samples);
    finder.finish()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上の、小さいフレーム番号"
)]
const fn whole(x: f64) -> usize {
    x as usize
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "読み込んだ音と同じ丸め方にする"
)]
const fn rounded(x: f64) -> f64 {
    x as f32 as f64
}

/// 減っていく三角波の打音。`apart` フレームごとに、`frames` フレームまで。4 つに 1 つは強い。
fn clicks(frames: usize, apart: f64, period: usize) -> Vec<f64> {
    let mut out = vec![0.0; frames];
    let mut number = 0;
    loop {
        let at = whole(f64::from(number) * apart);
        if at >= frames {
            return out;
        }
        let mut size = if number % 4 == 0 { 0.9 } else { 0.6 };
        for (n, sample) in out[at..].iter_mut().take(2_000).enumerate() {
            let turn = (n % period) as f64 / period as f64;
            *sample += size * (4.0 * (turn - 0.5).abs() - 1.0);
            size *= 0.998;
        }
        number += 1;
    }
}

#[test]
fn a_plain_beat_is_found_from_its_first_frame() {
    let beat = ask(&clicks(480_000, 24_000.0, 400), 1, 48_000).expect("a beat");
    assert!((beat.bpm - 120.0).abs() < 0.05, "{beat:?}");
    assert!(
        beat.first.is_some_and(|first| first < 480) && beat.steady,
        "{beat:?}"
    );
}

/// 場所は、5 ms の曲線ではなく、打音の頭から決まる: 半端な間隔と始まりでも、0.5 ms まで合う。
#[test]
fn the_place_comes_from_the_hits_not_from_the_curve() {
    for (apart, from) in [(20_123.4, 7_777), (17_456.7, 31_001), (27_999.9, 123)] {
        let mut sound = vec![0.0; from];
        sound.extend(clicks(700_000, apart, 400));
        let beat = ask(&sound, 1, 48_000).expect("a beat");
        // 半分や倍に読んでも、拍の場所は同じ。
        let bpm = 60.0 * 48_000.0 / apart;
        let times = [0.5, 1.0, 2.0].map(|times| (beat.bpm / bpm / times - 1.0).abs());
        assert!(times.iter().any(|off| *off < 1e-4), "{apart}: {beat:?}");
        let first = beat.first.expect("a place");
        assert!(first.abs_diff(from as u64) <= 24, "{from}: {beat:?}");
    }
}

/// 範囲の外のテンポは、半分として読む。
#[test]
fn above_the_range_the_half_is_said() {
    let beat = ask(&clicks(480_000, 48_000.0 * 60.0 / 260.0, 400), 1, 48_000).expect("a beat");
    assert!((beat.bpm - 130.0).abs() < 0.2, "{beat:?}");
}

#[test]
fn what_cannot_be_told_has_its_reason() {
    assert_eq!(ask(&[], 1, 48_000), Err(NoBeat::TooShort));
    assert_eq!(
        ask(&clicks(12_000, 24_000.0, 400), 1, 48_000),
        Err(NoBeat::TooShort)
    );
    assert_eq!(ask(&vec![0.0; 480_000], 2, 48_000), Err(NoBeat::NoPulse));
}

/// 1 秒に 2 度、規則正しくうなる音。周期ははっきりしていても、拍ではない。
#[test]
fn a_regular_swell_is_not_called_a_beat() {
    let tau = std::f64::consts::TAU;
    for other in [0.1, 0.2, 0.28] {
        let swell = (0..480_000).map(|n| {
            let t = f64::from(n) / 48_000.0;
            0.4 * (tau * 220.0 * t).sin() + other * (tau * 222.0 * t).sin()
        });
        let swell: Vec<f64> = swell.collect();
        let said = ask(&swell, 1, 48_000);
        let unknown = matches!(said, Err(NoBeat::Soft | NoBeat::NoPulse));
        assert!(unknown, "{other}: {said:?}");
    }
}

/// ゆっくりふくらむ和音は、テンポは分かっても、場所は分からない。違う場所を言うより、言わない。
#[test]
fn a_slow_chord_has_a_tempo_but_no_place() {
    let tau = std::f64::consts::TAU;
    let chords = (0..960_000).map(|n| {
        let t = f64::from(n) / 48_000.0;
        // 1 秒ごとに、0.2 秒かけて、あとから急に立ち上がる。
        let (number, part) = ((t / 1.0).floor(), t % 1.0);
        let up = (part / 0.2).min(1.0);
        let size = 0.02 + up * up * (1.0 - part).min(0.3) / 0.3;
        let hz = 220.0 + 30.0 * (number % 4.0);
        0.4 * size * ((tau * hz * t).sin() + (tau * hz * 1.5 * t).sin())
    });
    let chords: Vec<f64> = chords.collect();
    let beat = ask(&chords, 1, 48_000).expect("a tempo");
    assert!(
        (beat.bpm - 120.0).abs() < 0.5 || (beat.bpm - 60.0).abs() < 0.25,
        "{beat:?}"
    );
    assert_eq!(beat.first, None);
}

/// 読み込んだ音の範囲に尋ねても、その範囲だけの音に尋ねたのと同じ。
#[test]
fn a_part_of_a_loaded_sound_answers_like_the_part_alone() {
    let sound = clicks(600_000, 20_000.0, 300);
    for channels in [1_u16, 2] {
        let step = usize::from(channels);
        let frames = sound.len() / step;
        let mut loader = Loader::new(frames as u64, channels, rate(44_100)).expect("room");
        loader.push(&sound);
        let pcm = loader.finish().expect("complete");
        let part = 7_001..frames - 5;
        // 読み込んだ音は 32-bit float なので、比べる相手も丸める。
        let alone: Vec<f64> = sound[part.start * step..part.end * step]
            .iter()
            .map(|x| rounded(*x))
            .collect();
        assert_eq!(pcm.beat(&part), ask(&alone, channels, 44_100));
        assert_eq!(pcm.beat(&(0..usize::MAX)), pcm.beat(&(0..frames)));
        assert_eq!(pcm.beat(&(frames..frames + 9)), Err(NoBeat::TooShort));
    }
}

fn sample() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -1.0..1.0_f64,
        2 => Just(0.0),
        1 => prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(1e30), Just(-1e300)],
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どこで区切っても同じ。答えは、いつも約束の範囲の中。
    #[test]
    fn any_cut_gives_the_same_answer_within_the_promise(
        burst in prop::collection::vec(sample(), 1..400),
        apart in 800_usize..9_000,
        loose in 0_usize..300,
        frames in 0_usize..60_000,
        cuts in prop::collection::vec(1_usize..9_000, 1..6),
        stereo in any::<bool>(),
        hz in prop::sample::select(vec![8_000_u32, 11_025, 22_050]),
    ) {
        let channels = if stereo { 2 } else { 1 };
        let step = usize::from(channels);
        let mut sound = vec![0.0; frames * step];
        let mut at = 0;
        let mut number = 0;
        while at < sound.len() {
            for (to, from) in sound[at..].iter_mut().zip(&burst) {
                *to = *from;
            }
            number += 1;
            at += (apart + number * 37 % (loose + 1)) * step;
        }
        let whole = ask(&sound, channels, hz);
        let mut finder = BeatFinder::new(channels, rate(hz)).expect("channels");
        let mut rest = &sound[..];
        for cut in cuts.iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (now, later) = rest.split_at((cut * step).min(rest.len()));
            finder.push(now);
            rest = later;
        }
        prop_assert_eq!(finder.finish(), whole);
        if let Ok(beat) = whole {
            let range = BEAT_TEMPOS.0 * 0.9..=BEAT_TEMPOS.1 * 1.1;
            prop_assert!(range.contains(&beat.bpm), "{beat:?}");
            let inside = beat.first.is_none_or(|first| first < frames as u64);
            prop_assert!(inside, "{beat:?} of {frames}");
        }
    }
}
