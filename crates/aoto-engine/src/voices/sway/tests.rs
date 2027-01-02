//! 発音 1 つの揺れを、1 フレームずつ定義どおりに計算したもの (`truth`) と比べ、頭だけで決まることと、つなぎを確かめる。

use aoto_core::{LfoRate, LfoShape, LfoTarget, ParamId, SampleRate, TICKS_PER_BEAT};
use proptest::prelude::*;

use super::*;

const RATE: u32 = 48_000;

/// 動く値の 3 つ組: 音源ごとの並び。
const FACES: [&[ParamId]; 3] = [
    &[ParamId::FmRatio, ParamId::FmFine, ParamId::FmIndex],
    &[ParamId::WtPosition, ParamId::WtWarp],
    &[ParamId::AnWidth, ParamId::AnCutoffHz, ParamId::AnResonance],
];

fn target(param: ParamId) -> Automated {
    Automated::DeviceParam {
        device: any_id(),
        param,
    }
}

/// ID は、番号からは作れない (`aoto-core` だけが配る)。ここでは、どれでもよい。
fn any_id<T: serde::de::DeserializeOwned>() -> T {
    serde_json::from_str("1").expect("an id")
}

fn rate() -> SampleRate {
    SampleRate::new(RATE).expect("a rate")
}

fn swings(lfos: &[Lfo], face: &[ParamId]) -> Swings {
    Swings::of(lfos, face.iter().copied().map(target), rate())
}

fn signed(frames: usize) -> i64 {
    i64::try_from(frames).expect("a short time")
}

/// 1 フレームに進む拍。
fn pace(bpm: f64) -> f64 {
    bpm / 60.0 / f64::from(RATE)
}

fn rates() -> impl Strategy<Value = LfoRate> {
    prop_oneof![
        prop::sample::select(vec![0.0625, 0.25, 1.0, 3.5]).prop_map(LfoRate::Beats),
        prop::sample::select(vec![0.3, 2.0, 7.3, 20.0]).prop_map(LfoRate::Hz),
    ]
}

fn lfos(face: &'static [ParamId]) -> impl Strategy<Value = Vec<Lfo>> {
    let depths = prop::collection::btree_map(0..face.len(), -1.0..=1.0f32, 1..=face.len());
    let own = (
        any_shape(),
        rates(),
        0.0..1.0f32,
        any::<u32>(),
        depths,
        prop::bool::weighted(0.8),
    );
    let own = own.prop_map(move |(shape, rate, phase, seed, depths, of_notes)| {
        let targets = depths.into_iter().map(|(at, depth)| LfoTarget {
            target: target(face[at]),
            depth,
        });
        Lfo {
            id: any_id(),
            shape,
            rate,
            start: if of_notes {
                LfoStart::Note
            } else {
                LfoStart::Track
            },
            phase,
            seed,
            targets: targets.collect(),
        }
    });
    prop::collection::vec(own, 0..4)
}

fn any_shape() -> impl Strategy<Value = LfoShape> {
    prop::sample::select(vec![
        LfoShape::Sine,
        LfoShape::Triangle,
        LfoShape::SawUp,
        LfoShape::SawDown,
        LfoShape::Square,
        LfoShape::SampleHold,
    ])
}

fn faces() -> impl Strategy<Value = &'static [ParamId]> {
    prop::sample::select(FACES.to_vec())
}

/// フレーム `from` から `len` フレームの揺れを、`cuts` で切って読む。
fn rows(sway: &mut Sway, swings: &Swings, head: Head, len: usize, cuts: &[usize]) -> Vec<Point> {
    let mut sweep = Sweep::new(sway, swings, head);
    let mut out = Vec::new();
    let mut cuts = cuts.iter().copied().cycle();
    while out.len() < len {
        let count = cuts.next().unwrap_or(BATCH).min(len - out.len());
        let swell = sweep.next(count);
        // 揺れていない値の行は、書かれない。
        out.extend((0..count).map(|at| {
            let level = swings.level();
            std::array::from_fn(|dial| {
                let own = at < swell.reach(dial);
                if own {
                    swell.rows[dial][at]
                } else {
                    level[dial]
                }
            })
        }));
    }
    out
}

fn head(frame: u64, pace: f64) -> Head {
    Head {
        age: frame,
        early: 0.0,
        pace,
    }
}

fn bits(points: &[Point]) -> Vec<[u64; MAX_DIALS]> {
    points.iter().map(|own| own.map(f64::to_bits)).collect()
}

/// 形の式を、[`Wave`] を使わずに書いたもの。角のない形だけ。
fn curve(lfo: &Lfo, seconds: f64, beats: f64) -> f64 {
    let turns = match lfo.rate {
        LfoRate::Beats(period) => {
            // 周期は tick に丸める。
            beats / ((period * TICKS_PER_BEAT as f64).round() / TICKS_PER_BEAT as f64)
        }
        LfoRate::Hz(hz) => seconds * hz,
    };
    let phase = (turns + f64::from(lfo.phase)).rem_euclid(1.0);
    match lfo.shape {
        LfoShape::Sine => (phase * std::f64::consts::TAU).sin(),
        LfoShape::Triangle => {
            // 0 から上がって、1/4 で 1、3/4 で -1。
            1.0 - 4.0 * ((phase + 0.25).rem_euclid(1.0) - 0.5).abs()
        }
        _ => panic!("a shape with corners"),
    }
}

/// 範囲の端と、対数の目盛りか。
fn ends(param: ParamId) -> (f64, f64, bool) {
    match param {
        ParamId::FmRatio => (0.125, 32.0, true),
        ParamId::FmFine => (-100.0, 100.0, false),
        ParamId::FmIndex => (0.1, 100.0, true),
        ParamId::WtPosition | ParamId::WtWarp | ParamId::AnResonance => (0.0, 1.0, false),
        ParamId::AnWidth => (0.02, 0.98, false),
        ParamId::AnCutoffHz => (20.0, 20_000.0, true),
        other => panic!("{other} is not moved by notes"),
    }
}

/// 値が `stored` のつまみが、頭から `frame` フレームめに聞かせるはずのもの。範囲も目盛りも、表から引き直す。
fn truth(lfos: &[Lfo], param: ParamId, stored: f64, frame: u64, bpm: f64) -> f64 {
    let (seconds, beats) = (
        frame as f64 / f64::from(RATE),
        frame as f64 / f64::from(RATE) * bpm / 60.0,
    );
    let share: f64 = lfos
        .iter()
        .filter(|own| own.start == LfoStart::Note)
        .map(|own| {
            own.depth(target(param))
                .map_or(0.0, |depth| f64::from(depth) * curve(own, seconds, beats))
        })
        .sum();
    let (min, max, log) = ends(param);
    if stored < min {
        return stored;
    }
    let moved = if log {
        (stored.ln() + share * (max / min).ln()).exp()
    } else {
        stored + share * (max - min)
    };
    moved.clamp(min, max)
}

/// 点のあいだの直線が、曲線から離れてよい幅 (目盛り全体を 1 として)。正弦は曲がり、三角は角、対数は指数の曲がりのぶん。
fn apart(lfos: &[Lfo], param: ParamId, bpm: f64) -> f64 {
    let (mut bend, mut steep) = (1e-6, 0.0);
    for lfo in lfos.iter().filter(|own| own.start == LfoStart::Note) {
        let depth = lfo
            .depth(target(param))
            .map_or(0.0, |own| f64::from(own.abs()));
        let hz = match lfo.rate {
            LfoRate::Beats(beats) => bpm / 60.0 / beats,
            LfoRate::Hz(hz) => hz,
        };
        let along = std::f64::consts::TAU * hz * SPACING / f64::from(RATE);
        steep += depth * along;
        bend += depth
            * if lfo.shape == LfoShape::Sine {
                along * along / 8.0
            } else {
                along / 2.0
            };
    }
    let (min, max, log) = ends(param);
    bend + if log {
        (max / min).ln() * steep * steep / 8.0
    } else {
        0.0
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(5_000))]

    /// どこで切って書いても、途中から書き始めても、頭から書き続けたものと 1 ビットも違わない。
    #[test]
    fn a_sway_depends_on_the_head_alone(
        (face, lfos) in faces().prop_flat_map(|face| (Just(face), lfos(face))),
        bpm in 20.0..999.0f64,
        from in 0..3_000usize,
        cuts in prop::collection::vec(1..=BATCH, 1..6),
    ) {
        let swings = swings(&lfos, face);
        let pace = pace(bpm);
        let mut own = Sway::IDLE;
        own.begin(&swings, &head(0, pace));
        let whole = rows(&mut own, &swings, head(0, pace), from + 200, &[BATCH]);
        own.begin(&swings, &head(0, pace));
        let cut = rows(&mut own, &swings, head(0, pace), from + 200, &cuts);
        prop_assert_eq!(bits(&whole), bits(&cut));
        own.begin(&swings, &head(from as u64, pace));
        let late = rows(&mut own, &swings, head(from as u64, pace), 200, &cuts);
        prop_assert_eq!(bits(&whole[from..]), bits(&late));
    }

    /// 2 度の収め方と、オフと、目盛りが、定義どおり。線と曲線のずれは、点のあいだのぶんだけ。
    #[test]
    fn the_heard_value_is_the_one_the_definition_gives(
        (face, mut lfos) in faces().prop_flat_map(|face| (Just(face), lfos(face))),
        bpm in 20.0..180.0f64,
        from in 0..200_000u64,
        place in 0.0..=1.0f64,
        off in prop::bool::weighted(0.1),
    ) {
        for lfo in &mut lfos {
            if !matches!(lfo.shape, LfoShape::Sine) {
                lfo.shape = LfoShape::Triangle;
            }
        }
        let swings = swings(&lfos, face);
        let mut own = Sway::IDLE;
        let start = head(from, pace(bpm));
        own.begin(&swings, &start);
        let swell = Sweep::new(&mut own, &swings, start).next(BATCH);
        for (dial, param) in face.iter().enumerate() {
            let (min, max, log) = ends(*param);
            let stored = if off && *param == ParamId::FmIndex { 0.0 } else { min + place * (max - min) };
            let mut heard = [0.0; BATCH];
            swell.lean(dial, &[stored; BATCH], &mut heard);
            for (at, heard) in heard.iter().enumerate() {
                let want = truth(&lfos, *param, stored, from + at as u64, bpm);
                let near = if log && want > 0.0 {
                    (heard / want).ln().abs() / (max / min).ln()
                } else {
                    (heard - want).abs() / (max - min)
                };
                prop_assert!(near <= apart(&lfos, *param, bpm), "{param} {at}: {heard} {want}");
            }
        }
    }

    /// 設定を変えても、テンポが変わっても、値は飛ばず、つなぎ終えたら、新しい設定で頭から鳴らしていたのと同じになる。中身の同じ計画では、
    /// 何も変わらない。
    #[test]
    fn an_edit_joins_without_a_step(
        (face, before, after) in faces().prop_flat_map(|face| (Just(face), lfos(face), lfos(face))),
        (bpm, next) in (20.0..300.0f64, 20.0..300.0f64),
        at in 1..2_000usize,
        again in 0..300usize,
    ) {
        let (old, new) = (swings(&before, face), swings(&after, face));
        let mut birth = Birth::of(0, pace(bpm), (0, None));
        let mut own = Sway::IDLE;
        own.begin(&old, &birth.head(0, pace(bpm)));
        rows(&mut own, &old, birth.head(0, pace(bpm)), at, &[BATCH]);
        let now = signed(at);
        let last = own.now(at as u64);
        birth.retime(now, (pace(bpm), pace(next)));
        own.meet(&new, &birth.head(now, pace(next)));
        let first = own.now(at as u64);
        for (last, first) in last.iter().zip(first) {
            prop_assert!((last - first).abs() <= 1e-9 * last.abs().max(1.0), "{last} {first}");
        }
        let mut twice = own;
        let whole = rows(&mut own, &new, birth.head(now, pace(next)), 1_000, &[BATCH]);
        let mut heard = rows(&mut twice, &new, birth.head(now, pace(next)), again, &[BATCH]);
        let later = birth.head(now + signed(again), pace(next));
        twice.meet(&new, &later);
        heard.extend(rows(&mut twice, &new, later, 1_000 - again, &[BATCH]));
        prop_assert_eq!(bits(&whole), bits(&heard));
        // つなぎ (5 ms) のあと。
        let after = 240 + 16;
        let late = birth.head(now + signed(after), pace(next));
        own.begin(&new, &late);
        prop_assert_eq!(bits(&whole[after..]), bits(&rows(&mut own, &new, late, 1_000 - after, &[BATCH])));
    }
}

/// 角のある形は、角で飛ばず、つなぐ長さのあとで、形のとおりの値になる。頭では、つながない。
#[test]
fn corners_are_joined_within_the_ramp() {
    for shape in [
        LfoShape::Square,
        LfoShape::SawUp,
        LfoShape::SawDown,
        LfoShape::SampleHold,
    ] {
        let lfo = Lfo {
            id: any_id(),
            shape,
            rate: LfoRate::Hz(4.0),
            start: LfoStart::Note,
            phase: 0.0,
            seed: 7,
            targets: vec![LfoTarget {
                target: target(ParamId::WtPosition),
                depth: 0.5,
            }],
        };
        let wave = Wave::new(&lfo, rate());
        let at = |frame: u64| wave.rounded(head(frame, 0.0).since(frame), 240.0);
        let plain = |frame: u64| wave.rounded(head(frame, 0.0).since(frame), 0.0);
        assert_eq!(at(0).to_bits(), plain(0).to_bits(), "{shape}");
        let (mut steepest, mut jump) = (0.0_f64, 0.0_f64);
        for frame in 1..48_000 {
            steepest = steepest.max((at(frame) - at(frame - 1)).abs());
            jump = jump.max((plain(frame) - plain(frame - 1)).abs());
        }
        assert!(jump > 0.5, "{shape}: {jump}");
        assert!(steepest < 2.1 / 240.0, "{shape}: {steepest}");
        for frame in [300, 5_900, 6_300, 12_300, 18_300] {
            let (joined, plain) = (at(frame), plain(frame));
            assert!(
                (joined - plain).abs() < 1e-9,
                "{shape} {frame}: {joined} {plain}"
            );
        }
    }
}

/// つまみと、ほかの音源のつまみと、量が 0 の LFO は、音の仕事を増やさない。
#[test]
fn what_moves_nothing_is_still() {
    let lfo = |param, depth| Lfo {
        id: any_id(),
        shape: LfoShape::Sine,
        rate: LfoRate::Hz(4.0),
        start: LfoStart::Note,
        phase: 0.0,
        seed: 7,
        targets: vec![LfoTarget {
            target: target(param),
            depth,
        }],
    };
    assert!(swings(&[lfo(ParamId::AnWidth, 0.5)], FACES[0]).is_still());
    assert!(swings(&[lfo(ParamId::FmIndex, 0.0)], FACES[0]).is_still());
    assert!(!swings(&[lfo(ParamId::FmIndex, 0.1)], FACES[0]).is_still());
}
