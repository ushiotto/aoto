//! 途中で変わる拍子の、もう 1 人の読み手 (#306)。
//!
//! 正解は、小節の頭を曲の頭から 1 つずつ書き出した表 ([`Bars`]) を、端から探す。製品の [`Meter`] は、区間を探して割り算をする。
//! どちらも同じ境界を答えるはず。

#![cfg(test)]

use aoto_core::{Beats, Grid, Meter, TimeSignature, TICKS_PER_BEAT};
use proptest::prelude::*;

/// 表を書いておく長さ (拍)。調べる位置は、ここから、いちばん長い格子を引いたところまで。
const WRITTEN: u64 = 400 * TICKS_PER_BEAT;
const ASKED: u64 = 120 * TICKS_PER_BEAT;

const GRIDS: [Grid; 9] = [
    Grid::None,
    Grid::Bar,
    Grid::Bars(0),
    Grid::Bars(2),
    Grid::Bars(3),
    Grid::Half,
    Grid::Quarter,
    Grid::Eighth,
    Grid::Sixteenth,
];

#[derive(Debug, Clone)]
struct Song {
    first: (u8, u8),
    /// (前の変化からの長さ、拍子)。
    changes: Vec<(u64, (u8, u8))>,
}

fn signature((numerator, denominator): (u8, u8)) -> TimeSignature {
    TimeSignature::new(numerator, denominator).expect("signature")
}

/// 分母の音符の長さ。
fn unit((_, denominator): (u8, u8)) -> u64 {
    TICKS_PER_BEAT * 4 / u64::from(denominator)
}

impl Song {
    /// (始まる tick, 拍子)。
    fn parts(&self) -> Vec<(u64, (u8, u8))> {
        let mut at = 0;
        let later = self.changes.iter().map(|(long, own)| {
            at += long;
            (at, *own)
        });
        std::iter::once((0, self.first)).chain(later).collect()
    }

    fn meter(&self) -> Meter {
        let parts = self.parts();
        let later = parts.iter().skip(1);
        let later = later.map(|(at, own)| (Beats::from_ticks(*at), signature(*own)));
        Meter::changing(signature(self.first), later).expect("changes are in order")
    }

    /// 小節の (頭, 終わり, 拍子) を、曲の頭から。
    fn bars(&self) -> Vec<(u64, u64, (u8, u8))> {
        let parts = self.parts();
        let mut bars = Vec::new();
        for (index, (start, own)) in parts.iter().enumerate() {
            let end = parts.get(index + 1).map_or(WRITTEN, |(next, _)| *next);
            let mut at = *start;
            while at < end {
                let next = (at + unit(*own) * u64::from(own.0)).min(end);
                bars.push((at, next, *own));
                at = next;
            }
        }
        bars
    }
}

/// `grid` の境界すべて。
fn borders(bars: &[(u64, u64, (u8, u8))], grid: Grid) -> Vec<u64> {
    let every = |count: usize| bars.iter().step_by(count).map(|own| own.0).collect();
    let fine = |step: u64| {
        let lines = bars.iter().flat_map(|(start, end, _)| {
            (*start..*end).step_by(usize::try_from(step).expect("step"))
        });
        lines.collect()
    };
    match grid {
        Grid::None => Vec::new(),
        Grid::Bar | Grid::Bars(0) => every(1),
        Grid::Bars(count) => every(usize::from(count)),
        Grid::Half => fine(TICKS_PER_BEAT * 2),
        Grid::Quarter => fine(TICKS_PER_BEAT),
        Grid::Eighth => fine(TICKS_PER_BEAT / 2),
        Grid::Sixteenth => fine(TICKS_PER_BEAT / 4),
    }
}

fn any_signature() -> impl Strategy<Value = (u8, u8)> {
    (1_u8..=13, prop::sample::select(vec![1_u8, 2, 4, 8, 16, 64]))
}

/// きりのよい長さと、小節や拍の途中で終わる長さ。
fn long() -> impl Strategy<Value = u64> {
    prop_oneof![
        (1_u64..60).prop_map(|quarter| quarter * TICKS_PER_BEAT / 4),
        1_u64..20 * TICKS_PER_BEAT,
        1_u64..4,
    ]
}

fn song() -> impl Strategy<Value = Song> {
    let changes = prop::collection::vec((long(), any_signature()), 0..6);
    (any_signature(), changes).prop_map(|(first, changes)| Song { first, changes })
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// どの位置でも、どの格子でも、小節を 1 つずつ書き出した表と同じ境界を答える。
    #[test]
    fn every_border_is_where_the_bars_written_out_say(
        song in song(),
        anywhere in prop::collection::vec(0..ASKED, 1..8),
    ) {
        let (meter, bars) = (song.meter(), song.bars());
        let edges = song.parts().into_iter().flat_map(|(at, _)| [at.saturating_sub(1), at, at + 1]);
        let asked: Vec<u64> = edges.chain(anywhere).collect();
        for grid in GRIDS {
            let lines = borders(&bars, grid);
            for at in &asked {
                let after = lines.iter().find(|line| *line >= at).unwrap_or(at);
                let before = lines.iter().rev().find(|line| *line <= at).unwrap_or(at);
                let place = Beats::from_ticks(*at);
                prop_assert_eq!(meter.at_or_after(grid, place).ticks(), *after, "after {} {:?}", at, grid);
                prop_assert_eq!(meter.at_or_before(grid, place).ticks(), *before, "before {} {:?}", at, grid);
            }
        }
        let pulses: Vec<(u64, bool)> = bars
            .iter()
            .flat_map(|(start, end, own)| {
                let step = usize::try_from(unit(*own)).expect("unit");
                (*start..*end).step_by(step).map(move |at| (at, at == *start))
            })
            .collect();
        for at in asked {
            let place = Beats::from_ticks(at);
            let (index, own) = bars
                .iter()
                .enumerate()
                .find(|(_, (start, end, _))| (*start..*end).contains(&at))
                .expect("a bar");
            let number = u64::try_from(index).expect("bar");
            let head = Beats::from_ticks(own.0);
            prop_assert_eq!(meter.at(place), signature(own.2));
            prop_assert_eq!(meter.bar_of(place), (number, head, signature(own.2)));
            prop_assert_eq!(meter.bar(number), (head, signature(own.2)));
            let count = meter.count_in(2, place).ticks();
            prop_assert_eq!(count, 2 * unit(own.2) * u64::from(own.2.0));
            let pulse = meter.pulse_at_or_after(place);
            let next = pulses.iter().find(|(line, _)| *line >= at).expect("a pulse");
            prop_assert_eq!((pulse.at.ticks(), pulse.accent), *next, "pulse {}", at);
        }
    }
}

/// 手で数えた曲: 4/4 が 2 小節、7/8 が 2 小節、途中 (2 拍) で切れる 3/4、4/4。
#[test]
fn a_change_starts_a_bar_even_in_the_middle_of_one() {
    let beat = |beats: f64| Beats::from_f64(beats).expect("beats");
    let meter = Meter::changing(
        signature((4, 4)),
        [
            (beat(8.0), signature((7, 8))),
            (beat(15.0), signature((3, 4))),
            (beat(17.0), signature((4, 4))),
        ],
    )
    .expect("changes");
    let heads: Vec<f64> = (0..7).map(|bar| meter.bar(bar).0.to_f64()).collect();
    assert_eq!(heads, [0.0, 4.0, 8.0, 11.5, 15.0, 17.0, 21.0]);
    // 3/4 の小節は 2 拍で終わる: 次の小節の頭は 18 ではない。
    assert_eq!(meter.at_or_after(Grid::Bar, beat(15.5)), beat(17.0));
    assert_eq!(meter.at_or_after(Grid::Bars(2), beat(8.5)), beat(15.0));
}

#[test]
fn changes_out_of_order_are_refused() {
    let four = signature((4, 4));
    let at = |ticks| (Beats::from_ticks(ticks), four);
    assert_eq!(Meter::changing(four, [at(0)]), None);
    assert_eq!(Meter::changing(four, [at(10), at(10)]), None);
    assert_eq!(Meter::changing(four, [at(10), at(9)]), None);
    assert_eq!(Meter::changing(four, []), Some(Meter::constant(four)));
}
