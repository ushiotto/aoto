//! 手の動きを点にする: 触ったところは聞こえたとおりに、ほかは前のまま。答えは、すべての場所を 1 つずつ引く、単純な数え方と比べる。

#![cfg(test)]

use aoto_core::{
    along_the_song, merged, Automated, Beats, Bend, Command, DeviceKind, Envelope, EnvelopePoint,
    MixParam, ParamId, ParamValue, Passage, PointShape, Session, Stroke, Written,
    MAX_ENVELOPE_POINTS, STEP, TICKS_PER_BEAT,
};
use proptest::prelude::*;

/// 1/1000 拍。
const UNIT: u64 = TICKS_PER_BEAT / 1_000;
const JOINED: u64 = 100;

const PAN: Automated = Automated::TrackMix {
    param: MixParam::Pan,
};

/// 目盛りが対数のもの (カットオフ) と、線の引けないもの (ビット数)。
fn device(kind: DeviceKind, param: ParamId) -> Automated {
    let mut session = Session::default();
    for command in [
        Command::TrackAdd {
            name: "A".to_owned(),
        },
        Command::DeviceInsert {
            track: aoto_core::Host::Track(1.into()),
            position: 2,
            kind,
            chain: None,
        },
    ] {
        session.dispatch(&command).expect("command");
    }
    let device = session.project().tracks[0].devices[1].id;
    Automated::DeviceParam { device, param }
}

#[derive(Debug, Clone, Copy)]
struct Knob {
    target: Automated,
    min: f64,
    max: f64,
    log: bool,
    line: bool,
}

fn knobs() -> [Knob; 3] {
    let knob = |target, (min, max), log, line| Knob {
        target,
        min,
        max,
        log,
        line,
    };
    [
        knob(PAN, (-1.0, 1.0), false, true),
        knob(
            device(DeviceKind::Filter, ParamId::CutoffHz),
            (20.0, 20_000.0),
            true,
            true,
        ),
        knob(
            device(DeviceKind::Crush, ParamId::CrushBits),
            (1.0, 16.0),
            false,
            false,
        ),
    ]
}

impl Knob {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "つまみの値は f32 の範囲の中"
    )]
    fn value(&self, share: f64) -> ParamValue {
        let value = if self.log {
            self.min * (self.max / self.min).powf(share)
        } else {
            self.min + (self.max - self.min) * share
        };
        let value = if self.line { value } else { value.round() };
        ParamValue::Number(value as f32)
    }

    fn share(&self, value: ParamValue) -> f64 {
        let value = f64::from(value.number().expect("number"));
        if self.log {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }

    /// 並びの、`tick` での値。エンジンの読み方のとおりに、どこも割り算で引く: 同じ tick の点は、最後のものだけ。最初の点より前は、
    /// その値。長さの中に始まる点がなければ、何も動かさないので `stored`。
    fn on(
        &self,
        points: &[(u64, ParamValue, PointShape)],
        length: u64,
        stored: ParamValue,
        tick: u64,
    ) -> f32 {
        let number = |value: ParamValue| value.number().expect("number");
        let Some(first) = points.first().filter(|own| own.0 < length) else {
            return number(stored);
        };
        let Some(from) = points.iter().rposition(|point| point.0 <= tick) else {
            let last = points.iter().rfind(|own| own.0 == first.0);
            return number(last.expect("the first").1);
        };
        let (at, value, shape) = points[from];
        let next = points[from + 1..].first().map(|own| own.0);
        let next = next.and_then(|at| points.iter().rfind(|own| own.0 == at));
        match next {
            Some((next, to, _)) => {
                let PointShape::Line(bend) = shape else {
                    return number(value);
                };
                let part = (tick - at) as f64 / (next - at) as f64;
                let (from, to) = (f64::from(number(value)), f64::from(number(*to)));
                let part = if bend.is_none() {
                    part
                } else {
                    aoto_cases::bent(bend.get(), to > from, part)
                };
                #[expect(clippy::cast_possible_truncation, reason = "2 つの値のあいだ")]
                if self.log {
                    (from * (to / from).powf(part)) as f32
                } else {
                    (from + (to - from) * part) as f32
                }
            }
            None => number(value),
        }
    }

    /// `tick` が、点と点を結ぶ線の途中なら、その 2 つの端。
    fn line_at(points: &[(u64, ParamValue, PointShape)], tick: u64) -> Option<Ends> {
        let from = points.iter().rposition(|point| point.0 <= tick)?;
        let own = points[from];
        let next = points.get(from + 1)?.0;
        // 同じ tick の点は、最後のものだけが鳴る。
        let to = *points.iter().rfind(|point| point.0 == next)?;
        (matches!(own.2, PointShape::Line(_)) && own.0 < tick).then_some((own, to))
    }
}

type Ends = ((u64, ParamValue, PointShape), (u64, ParamValue, PointShape));

fn ticks(points: &[EnvelopePoint]) -> Vec<(u64, ParamValue, PointShape)> {
    let own = points.iter();
    let tick = |beat| Beats::from_f64(beat).expect("beat").ticks();
    own.map(|own| (tick(own.beat), own.value, own.shape))
        .collect()
}

/// 手が触った並び (頭からの 1/1000 拍と、つまみの位置) と、放したところ。
type Moves = Vec<(u64, f64)>;

/// `elapsed` に聞こえていた位置。動きのあいだは、近ければ線、遠ければ前のまま。
fn touched(knob: &Knob, moves: &[(Beats, ParamValue)], elapsed: u64) -> f64 {
    let at = moves.iter().rposition(|own| own.0.ticks() <= elapsed);
    let at = at.expect("after the first move");
    let (from, value) = moves[at];
    // 同じときの動きは、あとのものだけ。
    let next = moves.get(at + 1);
    let next = next.and_then(|own| moves.iter().rfind(|last| last.0 == own.0));
    match next {
        Some((to, next)) if knob.line && to.ticks() - from.ticks() <= JOINED * UNIT => {
            let part = (elapsed - from.ticks()) as f64 / (to.ticks() - from.ticks()) as f64;
            knob.share(value) * (1.0 - part) + knob.share(*next) * part
        }
        _ => knob.share(value),
    }
}

/// 前の点の並び: 刻み ([`UNIT`]) と、そこから何 tick ずらすかと、位置と、線ならその曲がり。
type Old = Vec<(u64, u64, f64, Option<f64>)>;

/// 線の引けない値なら、いつも段。
fn shape(knob: &Knob, bend: Option<f64>) -> PointShape {
    let bend = bend.filter(|_| knob.line);
    bend.map_or(PointShape::Hold, |own| {
        PointShape::Line(Bend::new(own).expect("a bend"))
    })
}

fn bend() -> impl Strategy<Value = Option<f64>> {
    prop_oneof![
        3 => Just(None),
        2 => Just(Some(0.0)),
        4 => (-1.0..=1.0f64).prop_map(Some),
        1 => prop::sample::select(vec![Some(-1.0), Some(1.0)]),
    ]
}

fn stroke(target: Automated, moves: &[(Beats, ParamValue)], joined: u64) -> Stroke {
    let mut own = Stroke::new(target.into());
    let mut last = 0;
    for (at, value) in moves {
        let near = at.ticks() - last <= joined;
        assert!(own.push(*at, *value, near));
        last = at.ticks();
    }
    own
}

fn check(
    knob: &Knob,
    old: &Old,
    length: u64,
    moves: &Moves,
    held: u64,
) -> Result<(), TestCaseError> {
    let mut points: Vec<EnvelopePoint> = old
        .iter()
        .map(|(at, off, share, bend)| EnvelopePoint {
            // 1 tick に満たない違いの点も、書ける。
            beat: Beats::from_ticks(at * UNIT).to_f64() + *off as f64 * 1e-8,
            value: knob.value(*share),
            shape: shape(knob, *bend),
        })
        .collect();
    points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    points.dedup_by(|a, b| a.beat.to_bits() == b.beat.to_bits());
    let before =
        (!points.is_empty()).then(|| Envelope::new(knob.target.into(), &points).expect("old"));
    let stored = knob.value(0.3);
    let moves: Vec<(Beats, ParamValue)> = moves
        .iter()
        .map(|(at, share)| (Beats::from_ticks(at * UNIT), knob.value(*share)))
        .collect();
    let end = moves.last().expect("a move").0.ticks() + held * UNIT + 1;
    let own = stroke(knob.target, &moves, JOINED * UNIT);
    let long = Beats::from_ticks(length * UNIT);
    let Written::Whole(new) = merged(before.as_ref(), stored, long, &own, Beats::from_ticks(end))
    else {
        panic!("not whole");
    };
    Envelope::new(knob.target.into(), &new).expect("a valid envelope");
    let written = new.clone();
    let (new, old, length) = (ticks(&new), ticks(&points), length * UNIT);
    let start = moves[0].0.ticks();
    // 比べるところ: 格子のすべてと、線の変わるところの前後。
    let edges = new.iter().chain(&old).map(|own| own.0);
    let edges = edges.chain(moves.iter().map(|own| own.0.ticks() % length));
    let edges = edges.chain([start % length, end % length, length]);
    let edges = edges.flat_map(|at| [at.saturating_sub(1), at, at + 1]);
    let step = usize::try_from(9 * UNIT).expect("small");
    for place in (0..length)
        .step_by(step)
        .chain(edges)
        .filter(|own| *own < length)
    {
        // その場所を最後に通ったのは、いつか。
        let lap = (end - 1)
            .checked_sub(place)
            .map(|gone| gone / length * length + place);
        let heard = knob.on(&new, length, stored, place);
        if let Some(at) = lap.filter(|at| *at >= start) {
            let (own, there) = (knob.share(heard.into()), touched(knob, &moves, at));
            prop_assert!(
                (own - there).abs() <= STEP + 1e-6,
                "{place} of {length}: {own} is not {there}\n{new:?}\n{old:?}\n{moves:?} until {end}"
            );
            continue;
        }
        let was = knob.on(&old, length, stored, place);
        if heard.to_bits() == was.to_bits() {
            continue;
        }
        // 違ってよいのは、触ったところが途中か端を切った線だけ。それも、決まりに書いた幅まで。
        let own = Knob::line_at(&old, place);
        let cut = own.is_some_and(|(from, to)| {
            (from.0..to.0).step_by(step).chain([to.0 - 1]).any(|at| {
                let lap = (end - 1)
                    .checked_sub(at)
                    .map(|gone| gone / length * length + at);
                at < length && lap.is_some_and(|at| at >= start)
            }) || [start % length, (end - 1) % length]
                .iter()
                .any(|at| (from.0..=to.0).contains(at))
        });
        let number = |own: ParamValue| f64::from(own.number().expect("number")).abs();
        let bound = own.map_or(0.0, |(from, to)| {
            number(from.1).max(number(to.1)) * 3.0 / 16_777_216.0
        });
        let off = (f64::from(heard) - f64::from(was)).abs();
        prop_assert!(
            cut && off <= bound,
            "{place} of {length}: {heard} is not {was} ({off} > {bound})\n{new:?}\n{old:?}\n{moves:?} until {end}"
        );
    }
    // 触っていないところの点は、書いてあったまま残っている。
    let kept = points.iter().zip(&old).filter(|(_, (at, ..))| {
        let lap = (end - 1)
            .checked_sub(*at)
            .map(|gone| gone / length * length + at);
        *at >= length || lap.is_none_or(|at| at < start)
    });
    for (point, (at, ..)) in kept {
        // 鳴らない並びは、終わりより後ろだけ残る。切った線の頭の点は、動き方だけが変わりうる。
        let sounds = *at >= length || old[0].0 < length;
        let same = |own: &EnvelopePoint| (own.beat, own.value) == (point.beat, point.value);
        prop_assert!(
            !sounds || written.iter().any(same),
            "{point:?} is gone\n{written:?}\n{points:?}"
        );
    }
    Ok(())
}

fn old() -> impl Strategy<Value = Old> {
    let off = prop_oneof![3 => Just(0), 2 => 0u64..40];
    let point = (0u64..3_000, off, 0.0..=1.0f64, bend());
    let near = (0u64..3_000, 1u64..6, 0.0..=1.0f64).prop_map(|(at, count, share)| {
        let own = (0..count).map(move |own| {
            (
                at,
                own * 3,
                (share + own as f64 * 0.17) % 1.0,
                (own % 2 == 0).then_some(share * 2.0 - 1.0),
            )
        });
        own.collect::<Vec<_>>()
    });
    (
        prop::collection::vec(point, 0..6),
        prop::collection::vec(near, 0..2),
    )
        .prop_map(|(own, near)| own.into_iter().chain(near.into_iter().flatten()).collect())
}

fn moves() -> impl Strategy<Value = Moves> {
    let gap = prop_oneof![6 => 0u64..30, 1 => 90u64..110, 1 => 200u64..2_500];
    (
        0u64..5_000,
        prop::collection::vec((gap, 0.0..=1.0f64), 1..20),
    )
        .prop_map(|(start, own)| {
            let mut at = start;
            let step = |(gap, share)| {
                at += gap;
                (at, share)
            };
            own.into_iter().map(step).collect()
        })
}

proptest! {
    #![proptest_config(aoto_cases::usual(1_000))]

    #[test]
    fn what_was_touched_is_what_was_heard_and_the_rest_is_as_before(
        knob in 0usize..3,
        old in old(),
        length in 5u64..2_500,
        moves in moves(),
        held in 0u64..600,
    ) {
        check(&knobs()[knob], &old, length, &moves, held)?;
    }
}

fn beats(beats: f64) -> Beats {
    Beats::from_f64(beats).expect("beats")
}

fn pan(moves: &[(Beats, ParamValue)]) -> Stroke {
    stroke(PAN, moves, beats(0.2).ticks())
}

fn write(
    before: Option<&Envelope>,
    stored: f32,
    length: Beats,
    moves: &[(Beats, ParamValue)],
    end: f64,
) -> Written {
    // 離れた動き: 段のまま。
    merged(
        before,
        stored.into(),
        length,
        &stroke(PAN, moves, 0),
        beats(end),
    )
}

fn holds(own: impl IntoIterator<Item = (f64, f32)>) -> Envelope {
    let point = |(beat, value): (f64, f32)| EnvelopePoint {
        beat,
        value: value.into(),
        shape: PointShape::Hold,
    };
    let points: Vec<_> = own.into_iter().map(point).collect();
    Envelope::new(PAN.into(), &points).expect("an envelope")
}

fn whole(written: Written) -> Vec<EnvelopePoint> {
    let Written::Whole(points) = written else {
        panic!("not whole: {written:?}");
    };
    points
}

#[test]
fn a_straight_move_leaves_its_ends() {
    let moves: Vec<(Beats, ParamValue)> = (0..=100)
        .map(|at| (beats(f64::from(at) / 100.0), (at as f32 / 100.0).into()))
        .collect();
    assert_eq!(pan(&moves).len(), 3, "溜めているあいだも");
    let points = whole(merged(
        None,
        0.0.into(),
        Beats::whole(4),
        &pan(&moves),
        beats(1.5),
    ));
    let own: Vec<String> = points
        .iter()
        .map(|own| format!("{}:{}:{:?}", own.beat, own.value, own.shape))
        .collect();
    assert_eq!(own, ["0:0:Line(Bend(0.0))", "1:1:Hold", "1.5:0:Hold"]);
}

/// ゆっくり曲がる動きの、どの隣どうしもほぼまっすぐでも、まとめた線は、どの動きからも 1 刻みより離れない: 捨てた動きを、忘れない。
#[test]
fn a_slow_curve_is_not_drawn_as_one_line() {
    let moves: Vec<(Beats, ParamValue)> = (0_u16..=200)
        .map(|at| (f64::from(at) / 200.0, f32::from(at) / 200.0))
        .map(|(at, value)| (beats(at), (value * value).into()))
        .collect();
    let stroke = pan(&moves);
    let points = whole(merged(
        None,
        0.0.into(),
        Beats::whole(4),
        &stroke,
        beats(1.5),
    ));
    let knob = &knobs()[0];
    let points = ticks(&points);
    for (at, value) in &moves {
        let there = knob.on(&points, Beats::whole(4).ticks(), 0.0.into(), at.ticks());
        let off = (knob.share(there.into()) - knob.share(*value)).abs();
        assert!(off <= STEP * 1.01, "{at:?}: {off}");
    }
    assert!(points.len() < 20, "{}", points.len());
}

/// 指摘 1: 終わりより後ろにしか点のない線は、鳴っていない。書いても、点は残り、触っていないところは、つまみの値のまま。
#[test]
fn points_at_and_beyond_the_end_stay_and_say_nothing() {
    let old = holds([(4.0, 0.3), (4.000_000_01, 0.8)]);
    let moves = [(beats(1.0), 0.5.into())];
    let points = whole(write(Some(&old), 0.0, Beats::whole(4), &moves, 1.4));
    let own: Vec<(f64, f64)> = points
        .iter()
        .map(|own| (own.beat, own.value.number().expect("number").into()))
        .collect();
    let old: Vec<(f64, f64)> = [(4.0, 0.3_f32), (4.000_000_01, 0.8)]
        .map(|(at, value)| (at, value.into()))
        .to_vec();
    assert_eq!(own[..3], [(0.0, 0.0), (1.0, 0.5), (1.4, 0.0)]);
    assert_eq!(own[3..], old);
}

/// 指摘 11: 離れた動きのあいだは、前の値のまま。線でつなぐと、音の無かったところに、途中の値が鳴る。
#[test]
fn a_knob_holds_its_value_between_two_moves_far_apart() {
    let moves: Vec<(Beats, ParamValue)> = (0..6_u8)
        .map(|at| (beats(f64::from(at) * 0.16), f32::from(at % 2).into()))
        .collect();
    let own = stroke(PAN, &moves, beats(0.04).ticks());
    let points = whole(merged(None, 0.0.into(), Beats::whole(4), &own, beats(1.0)));
    assert!(points
        .iter()
        .all(|own| matches!(own.shape, PointShape::Hold)));
}

#[test]
fn off_is_never_the_end_of_a_line() {
    let target = device(DeviceKind::Crush, ParamId::CrushRateHz);
    let Automated::DeviceParam { param, .. } = target else {
        panic!("a parameter");
    };
    let aoto_core::Range::Number { max, off, .. } = param.descriptor().range else {
        panic!("a number");
    };
    let off = off.expect("this one can be off");
    let moves = [
        (beats(0.0), max.into()),
        (beats(0.01), off.into()),
        (beats(0.02), max.into()),
    ];
    let own = stroke(target, &moves, beats(0.2).ticks());
    let points = whole(merged(None, max.into(), Beats::whole(4), &own, beats(0.03)));
    Envelope::new(target.into(), &points).expect("valid");
    let drawn = points.iter().filter(|own| own.value == off.into());
    assert_eq!(drawn.count(), 1);
}

/// `count` 個の、1/1000 拍ごとに 0 と 1 を行き来する動き。
fn zigzag(count: u32) -> Vec<(Beats, ParamValue)> {
    let jump = |at: u32| (beats(f64::from(at) / 1_000.0), ((at % 2) as f32).into());
    (0..count).map(jump).collect()
}

/// 上限に収まらなければ、収まるところまで。前の線は、書かなかったところに残る。
#[test]
fn too_many_points_end_the_writing_where_they_no_longer_fit() {
    let (moves, length) = (zigzag(5_000), Beats::whole(16));
    let old = holds([(0.0, -1.0)]);
    let Written::Until(end, points) = write(Some(&old), 0.0, length, &moves, 5.0) else {
        panic!("it fits");
    };
    assert_eq!(points.len(), MAX_ENVELOPE_POINTS);
    // 動き 4,095 個と、前の線に戻る点。
    assert_eq!(end, moves[MAX_ENVELOPE_POINTS - 1].0);
    assert_eq!(points.last().map(|own| own.value), Some((-1.0).into()));

    // 触らないところだけで、いっぱい。
    let count = u32::try_from(MAX_ENVELOPE_POINTS).expect("small");
    let full = holds((0..count).map(|at| (6.0 + f64::from(at) / 1_000.0, (at % 2) as f32)));
    let nothing = write(Some(&full), 0.0, length, &moves, 5.0);
    assert_eq!(nothing, Written::Full);
    assert_eq!(write(None, 0.0, length, &[], 5.0), Written::Untouched);
}

/// 指摘 13: 前の点を通り過ぎるほど、点は減ることもある。途中で収まらなくても、その先では収まる。
#[test]
fn the_longest_part_that_fits_is_found_though_a_shorter_one_does_not() {
    let length = Beats::whole(16);
    let count = u32::try_from(MAX_ENVELOPE_POINTS).expect("small");
    let old = holds((0..count).map(|at| (3.0 + f64::from(at) / 10_000.0, (at % 2) as f32)));
    let four = zigzag(4_000);
    assert!(matches!(
        write(Some(&old), 0.0, length, &four, 4.0),
        Written::Whole(_)
    ));
    let five = zigzag(5_000);
    let Written::Until(end, points) = write(Some(&old), 0.0, length, &five, 5.0) else {
        panic!("it fits or nothing does");
    };
    assert!(
        points.len() <= MAX_ENVELOPE_POINTS && end >= beats(4.0),
        "{end:?}"
    );
    // 1 つずつ数えても、これより長くは書けない。
    let longer = five.iter().filter(|own| own.0 > end);
    for (end, _) in longer.step_by(50) {
        let upto: Vec<_> = five.iter().filter(|own| own.0 < *end).copied().collect();
        let own = write(Some(&old), 0.0, length, &upto, end.to_f64());
        assert!(!matches!(own, Written::Whole(_)), "{end:?}");
    }
}

/// いくら触っていても、持つ量は決まっていて、溜めるのをやめたところまでは、必ず書ける。
#[test]
fn a_stroke_never_grows_beyond_its_bound() {
    let length = Beats::whole(8);
    let mut own = Stroke::new(PAN.into());
    let mut most = 0;
    let mut crowded = 0;
    // 1 周に 4,000 個、10 周。
    for at in 0..40_000_u32 {
        own.push(
            beats(f64::from(at) / 500.0),
            ((at % 2) as f32).into(),
            false,
        );
        own.forget(length);
        most = most.max(own.len());
        crowded += u32::from(own.is_crowded(length));
    }
    assert!(most <= 3 * MAX_ENVELOPE_POINTS + 2, "{most}");
    assert_eq!(crowded, 0);
    let end = beats(80.0);
    let points = whole(merged(None, 0.0.into(), length, &own, end));
    assert_eq!(points.len(), 4_000);

    let mut own = Stroke::new(PAN.into());
    let mut at = 0_u32;
    while !own.is_crowded(length) {
        own.push(
            beats(f64::from(at) / 1_000.0),
            ((at % 2) as f32).into(),
            false,
        );
        at += 1;
    }
    assert_eq!(usize::try_from(at).expect("small"), MAX_ENVELOPE_POINTS + 2);
    let old = holds([(0.0, -1.0), (7.0, 1.0)]);
    let end = beats(f64::from(at) / 1_000.0);
    let Written::Until(_, points) = merged(Some(&old), 0.0.into(), length, &own, end) else {
        panic!("more than fits");
    };
    assert_eq!(points.len(), MAX_ENVELOPE_POINTS);
}

#[test]
fn a_move_before_the_last_one_is_not_taken() {
    let mut own = Stroke::new(PAN.into());
    assert!(own.push(beats(1.0), 0.5.into(), false));
    assert!(!own.push(beats(0.5), 0.9.into(), false));
    assert!(
        own.push(beats(1.0), 0.7.into(), false),
        "同じときなら、あとのもの"
    );
    let points = whole(merged(None, 0.0.into(), Beats::whole(4), &own, beats(2.0)));
    let number = |own: &EnvelopePoint| own.value.number().expect("number");
    let own: Vec<f32> = points.iter().map(number).collect();
    assert_eq!(own, [0.0, 0.7, 0.0]);
}

/// 触ったところは、点を足しても上限ちょうどまで書ける。
#[test]
fn exactly_as_many_moves_as_fit_are_written() {
    let ends = |count: usize| {
        // 前の線がなければ、頭の点と、放したところの点が、1 つずつ足される。
        let own = (0..count).map(|at| {
            let value = if at % 2 == 0 { 0.5_f32 } else { -0.5 };
            (Beats::from_ticks((at as u64 + 1) * UNIT), value.into())
        });
        let own: Vec<(Beats, ParamValue)> = own.collect();
        let mut stroke = Stroke::new(PAN.into());
        for (at, value) in &own {
            assert!(!stroke.is_crowded(beats(16.0)), "{count}");
            assert!(stroke.push(*at, *value, false));
        }
        let end = Beats::from_ticks((count as u64 + 1) * UNIT);
        merged(None, 0.0_f32.into(), beats(16.0), &stroke, end)
    };
    let fits = MAX_ENVELOPE_POINTS - 2;
    assert_eq!(whole(ends(fits)).len(), MAX_ENVELOPE_POINTS);
    let Written::Until(end, points) = ends(fits + 1) else {
        panic!("one too many");
    };
    assert_eq!(points.len(), MAX_ENVELOPE_POINTS);
    assert_eq!(end.ticks(), (fits as u64 + 1) * UNIT);
}

/// 曲を `began` から鳴らし、`[from, to)` を回って、`long` だけ進んだときの、刻みごとの、最後に通ったとき (はじめの拍から数えて、戻らない)。
fn passed(began: u64, (from, to): (u64, u64), long: u64) -> Vec<Option<u64>> {
    let mut last = vec![None; 4_000];
    let mut at = began;
    for gone in 0..long {
        if at == to {
            at = from;
        }
        last[usize::try_from(at).expect("small")] = Some(began + gone);
        at += 1;
    }
    last
}

/// 刻みごとの答えを、続いているところごとにまとめる。
fn passages(last: &[Option<u64>], heard: impl Fn(u64) -> bool) -> Vec<Passage> {
    let mut all: Vec<Passage> = Vec::new();
    for (at, passed) in (0_u64..).zip(last) {
        let Some(from) = passed.filter(|own| heard(*own)) else {
            continue;
        };
        let [at, from, to] = [at, from, from + 1].map(|own| Beats::from_ticks(own * UNIT));
        let goes_on = |own: &&mut Passage| {
            own.to == from && own.at.ticks() + from.ticks() == at.ticks() + own.from.ticks()
        };
        match all.last_mut().filter(goes_on) {
            Some(own) => own.to = to,
            None => all.push(Passage { from, to, at }),
        }
    }
    all
}

proptest! {
    #![proptest_config(aoto_cases::usual(600))]

    /// 触っていたところは、最後に通ったときに聞こえたとおり。ほかは、前の線のまま。前の線がなければ、触る前のつまみの値。
    #[test]
    fn along_the_song_every_place_is_what_was_heard_there_last(
        knob in 0usize..3,
        old in old(),
        began in 0u64..1_000,
        (from, long) in (0u64..1_000, 200u64..1_500),
        moves in prop::collection::vec((0u64..400, 0.0..=1.0f64), 1..20),
        held in 1u64..1_500,
        gap in (0u64..4_000, 0u64..600),
    ) {
        let knob = &knobs()[knob];
        let turn = (from.max(began), from.max(began) + long);
        let mut points: Vec<EnvelopePoint> = old.iter().map(|(at, _, share, bend)| EnvelopePoint {
            beat: Beats::from_ticks(at * UNIT).to_f64(),
            value: knob.value(*share),
            shape: shape(knob, *bend),
        }).collect();
        points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        points.dedup_by(|a, b| a.beat.to_bits() == b.beat.to_bits());
        let before = (!points.is_empty()).then(|| Envelope::new(knob.target.into(), &points).expect("old"));
        let mut at = began;
        let moves: Vec<(Beats, ParamValue)> = moves.iter().map(|(gap, share)| {
            at += gap;
            (Beats::from_ticks(at * UNIT), knob.value(*share))
        }).collect();
        let first = moves[0].0.ticks() / UNIT;
        let last = passed(began, turn, at - began + held);
        // 線に戻していたあいだ。前の線がなければ、つまみのまま。
        let away = |own: u64| before.is_some() && (gap.0..gap.0 + gap.1).contains(&own);
        let heard = |own: u64| own >= first && !away(own);
        let passages = passages(&last, heard);
        let mut own = stroke(knob.target, &moves, JOINED * UNIT);
        if long % 2 == 0 {
            prop_assert!(own.keep(&passages));
        }
        let (stored, after) = (knob.value(0.3), moves.last().expect("a move").1);
        let written = along_the_song(before.as_ref(), (stored, after), &own, &passages, Beats::from_ticks(u64::MAX));
        let Written::Whole(new) = written else {
            prop_assert!(passages.is_empty(), "{written:?}");
            return Ok(());
        };
        Envelope::new(knob.target.into(), &new).expect("a valid envelope");
        let (new, old) = (ticks(&new), ticks(&points));
        let end = passages.last().map_or(0, |own| own.at.ticks() + own.to.ticks() - own.from.ticks());
        for (at, passed) in (0_u64..).zip(&last) {
            for tick in [at * UNIT, at * UNIT + 1, (at + 1) * UNIT - 1] {
                let sound = knob.on(&new, u64::MAX, stored, tick);
                if let Some(passed) = passed.filter(|own| heard(*own)) {
                    let there = touched(knob, &moves, passed * UNIT + tick % UNIT);
                    let own = knob.share(sound.into());
                    prop_assert!((own - there).abs() <= STEP + 1e-6, "{tick}: {own} is not {there}\n{new:?}");
                    continue;
                }
                let rest = if tick < end { stored } else { after };
                let was = if old.is_empty() { rest.number().expect("number") } else { knob.on(&old, u64::MAX, stored, tick) };
                let cut = Knob::line_at(&old, tick).or(Knob::line_at(&old, tick + 1));
                let number = |own: ParamValue| f64::from(own.number().expect("number")).abs();
                // 線の途中を切ったところだけは、`f32` に丸めたぶん。切るたびに 1 度。
                let bound = cut.map_or(0.0, |(from, to)| number(from.1).max(number(to.1)) * 6.0 / 16_777_216.0);
                let off = (f64::from(sound) - f64::from(was)).abs();
                prop_assert!(off <= bound, "{tick}: {sound} is not {was}\n{new:?}\n{old:?}\n{passages:?}");
            }
        }
    }
}

fn passage(from: f64, to: f64, at: f64) -> Passage {
    let [from, to, at] = [from, to, at].map(beats);
    Passage { from, to, at }
}

/// 上限を超えたら、鳴らした順に、入るところまで。そこから先は、前の線のまま。前の線がなければ、最後の値。
#[test]
fn along_the_song_too_many_points_are_written_as_far_as_they_fit() {
    let count = u16::try_from(MAX_ENVELOPE_POINTS + 500).expect("small");
    let moves: Vec<(Beats, ParamValue)> = (0..count)
        .map(|at| (beats(f64::from(at) / 100.0), f32::from(at % 2).into()))
        .collect();
    let end = f64::from(count) / 100.0;
    let long = stroke(PAN, &moves, 0);
    let all = [passage(0.0, end, 0.0)];
    let old = holds([(0.0, -1.0), (1_000.0, -0.5)]);
    for (before, after) in [(None, 0.25), (Some(&old), -1.0)] {
        let written = along_the_song(
            before,
            (0.0.into(), 0.25.into()),
            &long,
            &all,
            Beats::from_ticks(u64::MAX),
        );
        let Written::Until(until, points) = written else {
            panic!("not cut");
        };
        assert!(points.len() <= MAX_ENVELOPE_POINTS && points.len() + 3 > MAX_ENVELOPE_POINTS);
        let own = ticks(&points);
        let at = |tick: u64| knobs()[0].on(&own, u64::MAX, 0.0.into(), tick);
        assert!([0.0, 1.0].contains(&at(until.ticks() - 1)));
        assert_eq!(at(until.ticks()).to_bits(), f32::to_bits(after));
    }
    let full = holds((0..MAX_ENVELOPE_POINTS).map(|at| (100.0 + at as f64 / 8.0, 0.0)));
    let written = along_the_song(
        Some(&full),
        (0.0.into(), 0.25.into()),
        &long,
        &all,
        Beats::from_ticks(u64::MAX),
    );
    assert_eq!(written, Written::Full);
}
