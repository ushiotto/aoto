//! 手の動きを点にする: 触ったところは聞こえたとおりに、ほかは前のまま。答えは、すべての場所を 1 つずつ引く、単純な数え方と比べる。

#![cfg(test)]

use aoto_core::{
    written, Automated, Beats, Command, DeviceKind, Envelope, EnvelopePoint, MixParam, ParamId,
    ParamValue, PointShape, Session, Stroke, Written, MAX_ENVELOPE_POINTS, STEP, TICKS_PER_BEAT,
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

    /// 点の並びの、`tick` での位置。どこも割り算で引く。
    fn on(&self, points: &[(u64, ParamValue, PointShape)], tick: u64) -> f64 {
        let Some(from) = points.iter().rposition(|point| point.0 <= tick) else {
            return self.share(points[0].1);
        };
        let (at, value, shape) = points[from];
        match points.get(from + 1) {
            Some((next, to, _)) if shape == PointShape::Linear => {
                let part = (tick - at) as f64 / (next - at) as f64;
                self.share(value) * (1.0 - part) + self.share(*to) * part
            }
            _ => self.share(value),
        }
    }
}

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

fn check(
    knob: &Knob,
    old: &[(u64, f64, bool)],
    length: u64,
    moves: &Moves,
    held: u64,
) -> Result<(), TestCaseError> {
    let points: Vec<EnvelopePoint> = old
        .iter()
        .map(|(at, share, line)| EnvelopePoint {
            beat: Beats::from_ticks(at * UNIT).to_f64(),
            value: knob.value(*share),
            shape: if *line && knob.line {
                PointShape::Linear
            } else {
                PointShape::Hold
            },
        })
        .collect();
    let before = (!points.is_empty()).then(|| Envelope::new(knob.target, &points).expect("old"));
    let stored = knob.value(0.3);
    let moves: Vec<(Beats, ParamValue)> = moves
        .iter()
        .map(|(at, share)| (Beats::from_ticks(at * UNIT), knob.value(*share)))
        .collect();
    let end = moves.last().expect("a move").0.ticks() + held * UNIT;
    let stroke = Stroke {
        target: knob.target,
        moves: &moves,
        end: Beats::from_ticks(end),
        joined: Beats::from_ticks(JOINED * UNIT),
    };
    let long = Beats::from_ticks(length * UNIT);
    let Written::Whole(new) = written(before.as_ref(), stored, long, stroke) else {
        panic!("not whole");
    };
    Envelope::new(knob.target, &new).expect("a valid envelope");
    let (new, old, length) = (ticks(&new), ticks(&points), length * UNIT);
    let (start, end) = (
        moves[0].0.ticks(),
        end.max(moves.last().expect("move").0.ticks() + 1),
    );
    // 比べるところ: 格子のすべてと、線の変わるところの前後。
    let edges = new.iter().chain(&old).map(|own| own.0);
    let edges = edges.chain(moves.iter().map(|own| own.0.ticks() % length));
    let edges = edges.chain([start % length, end % length]);
    let edges = edges.flat_map(|at| [at.saturating_sub(1), at, at + 1]);
    for place in (0..length)
        .step_by(usize::try_from(9 * UNIT).expect("small"))
        .chain(edges)
    {
        if place >= length {
            continue;
        }
        // その場所を最後に通ったのは、いつか。
        let lap = (end - 1)
            .checked_sub(place)
            .map(|gone| gone / length * length + place);
        let (there, slack) = match lap.filter(|at| *at >= start) {
            Some(at) => (touched(knob, &moves, at), STEP),
            None if old.is_empty() => (knob.share(stored), 0.0),
            None => (knob.on(&old, place), 0.0),
        };
        let heard = knob.on(&new, place);
        prop_assert!(
            (heard - there).abs() <= slack + 1e-4,
            "{place} of {length}: {heard} is not {there}\n{new:?}\n{old:?}\n{moves:?} until {end}"
        );
    }
    // 終わりより後ろの点は、そのまま。
    let hidden = |own: &[(u64, ParamValue, PointShape)]| -> Vec<_> {
        own.iter().filter(|own| own.0 >= length).copied().collect()
    };
    prop_assert_eq!(hidden(&new), hidden(&old));
    Ok(())
}

fn old() -> impl Strategy<Value = Vec<(u64, f64, bool)>> {
    prop::collection::btree_map(0u64..3_000, (0.0..=1.0f64, any::<bool>()), 0..6).prop_map(|own| {
        let own = own.into_iter();
        own.map(|(at, (share, line))| (at, share, line)).collect()
    })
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
    #![proptest_config(ProptestConfig::with_cases(1_500))]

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

fn pan(moves: &[(Beats, ParamValue)], end: f64) -> Stroke<'_> {
    Stroke {
        target: PAN,
        moves,
        end: beats(end),
        joined: beats(0.2),
    }
}

#[test]
fn a_straight_move_leaves_its_ends() {
    let moves: Vec<(Beats, ParamValue)> = (0..=100)
        .map(|at| (beats(f64::from(at) / 100.0), (at as f32 / 100.0).into()))
        .collect();
    let Written::Whole(points) = written(None, 0.0.into(), Beats::whole(4), pan(&moves, 1.5))
    else {
        panic!("not whole");
    };
    let own: Vec<String> = points
        .iter()
        .map(|own| format!("{}:{}:{:?}", own.beat, own.value, own.shape))
        .collect();
    assert_eq!(own, ["0:0:Linear", "1:1:Hold", "1.5:0:Hold"]);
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
    let stroke = Stroke {
        target,
        ..pan(&moves, 0.03)
    };
    let Written::Whole(points) = written(None, max.into(), Beats::whole(4), stroke) else {
        panic!("not whole");
    };
    Envelope::new(target, &points).expect("valid");
    let drawn = points.iter().filter(|own| own.value == off.into());
    assert_eq!(drawn.count(), 1);
}

/// 上限に収まらなければ、収まるところまで。前の線は、書かなかったところに残る。
#[test]
fn too_many_points_end_the_writing_where_they_no_longer_fit() {
    let jump = |at: u32| (beats(f64::from(at) / 1_000.0), ((at % 2) as f32).into());
    let moves: Vec<(Beats, ParamValue)> = (0..5_000).map(jump).collect();
    let length = Beats::whole(16);
    let old = [EnvelopePoint {
        beat: 0.0,
        value: (-1.0).into(),
        shape: PointShape::Hold,
    }];
    let old = Envelope::new(PAN, &old).expect("old");
    let Written::Until(end, points) = written(Some(&old), 0.0.into(), length, pan(&moves, 5.0))
    else {
        panic!("it fits");
    };
    assert_eq!(points.len(), MAX_ENVELOPE_POINTS);
    // 動き 4,095 個と、前の線に戻る点。
    assert_eq!(end, moves[MAX_ENVELOPE_POINTS - 1].0);
    assert_eq!(points.last().map(|own| own.value), Some((-1.0).into()));

    // 触らないところだけで、いっぱい。
    let full: Vec<EnvelopePoint> = (0..u32::try_from(MAX_ENVELOPE_POINTS).expect("small"))
        .map(|at| EnvelopePoint {
            beat: 6.0 + f64::from(at) / 1_000.0,
            value: ((at % 2) as f32).into(),
            shape: PointShape::Hold,
        })
        .collect();
    let full = Envelope::new(PAN, &full).expect("full");
    let nothing = written(Some(&full), 0.0.into(), length, pan(&moves, 5.0));
    assert_eq!(nothing, Written::Nothing);
    assert_eq!(
        written(None, 0.0.into(), length, pan(&[], 5.0)),
        Written::Nothing
    );
}
