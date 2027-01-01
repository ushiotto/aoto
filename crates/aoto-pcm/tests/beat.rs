//! 拍の推定が、どれだけ当たるか。答えの分かっている素材を種から作り、種類ごとに数える (#188)。
//!
//! 素材の組は 2 つ。推定を作るあいだに見るのは [`Side::Tune`] だけで、合否は [`Side::Judge`] で決める。合格の線は、結果を見る前に
//! 決めてある (`beat/score.rs`)。素材はどれも計算で作ったもので、本物の音楽ではない。

#![cfg(test)]

#[path = "beat/material.rs"]
mod material;
#[path = "beat/score.rs"]
mod score;
#[path = "beat/second.rs"]
mod second;
#[path = "beat/sounds.rs"]
mod sounds;
#[path = "beat/wide.rs"]
mod wide;

use aoto_core::SampleRate;
use aoto_pcm::BeatFinder;
use material::{case, Case, Group};
use score::{limits, Answer, Mark, Tally, WRONG};
use sounds::{whole, Side};

/// 種類ごとの素材の数。
const EACH: u64 = 40;

const WITH_BEAT: [Group; 11] = [
    Group::Straight,
    Group::HalfTime,
    Group::Breakbeat,
    Group::Hard,
    Group::Swung,
    Group::Bass,
    Group::Pads,
    Group::Drift,
    Group::Loops,
    Group::TailedLoops,
    Group::Front,
];
const WITHOUT: [Group; 4] = [Group::Noise, Group::Drone, Group::Speech, Group::Scatter];

/// 推定に尋ねる。
fn answer(case: &Case) -> Answer {
    let rate = SampleRate::new(case.rate).expect("rate");
    let mut finder = BeatFinder::new(1, rate).expect("mono");
    finder.push(&case.samples);
    let beat = finder.finish().ok()?;
    let first = beat.first.map(|first| first as f64 / f64::from(case.rate));
    Some((beat.bpm, first))
}

/// 種類 1 つを測り、1 行で出す。`AOTO_BEAT_CASES` があれば、外した素材も並べる。
fn measure(side: Side, group: Group) -> Tally {
    measure_all(&format!("{side:?} {group:?}"), group, |number| {
        case(side, group, number)
    })
}

fn measure_all(name: &str, group: Group, make: impl Fn(u64) -> Case) -> Tally {
    let verbose = option_env!("AOTO_BEAT_CASES").is_some();
    let mark = |number| {
        let case = make(number);
        let said = answer(&case);
        let mark = Mark::of(case.truth.as_ref(), said);
        let fine = mark.exact && mark.on_bar && (mark.grid || group == Group::Drift);
        if verbose && !(fine || case.truth.is_none() && said.is_none()) {
            println!("  {said:?} {mark:?} {}", case.name);
        }
        mark
    };
    let marks: Vec<Mark> = (0..EACH).map(mark).collect();
    let tally = Tally::of(&marks);
    println!("{name}: {tally:?}");
    tally
}

/// 組の全部を測り、届かなかった線を並べる。
fn shortfalls(name: &str, make: impl Fn(Group, u64) -> Case) -> Vec<String> {
    let measure = |group| {
        measure_all(&format!("{name} {group:?}"), group, |number| {
            make(group, number)
        })
    };
    let mut short = Vec::new();
    let (mut wrong, mut heard) = (0, 0);
    let (mut placed, mut told) = (0, 0);
    for group in WITH_BEAT {
        let tally = measure(group);
        wrong += tally.wrong;
        heard += tally.count;
        placed += tally.placed;
        told += tally.answered;
        let limits = limits(group).expect("limits");
        let misses = tally.misses(&limits);
        short.extend(misses.iter().map(|miss| format!("{group:?}: {miss}")));
    }
    let answers = WITHOUT.map(measure);
    let answered: usize = answers.iter().map(|tally| tally.answered).sum();
    let beatless: usize = answers.iter().map(|tally| tally.count).sum();
    println!("{name}: wrong {wrong}/{heard}, answers without a beat {answered}/{beatless}");
    // 1 拍めの場所を言わずに済ませたものも、見えるようにする。
    println!("{name}: {placed} of {told} answers have a place");
    for (what, part, whole) in [
        ("wrong", wrong, heard),
        ("without a beat", answered, beatless),
    ] {
        if part as f64 > WRONG * whole as f64 {
            short.push(format!("{what}: {part}/{whole} > {WRONG}"));
        }
    }
    short
}

/// 素材そのものの検査: 太鼓の小節の頭では、音が本当に始まる。推定は使わない。
#[test]
fn the_material_has_its_beats_where_it_says() {
    for side in [Some(Side::Tune), Some(Side::Judge), None] {
        for group in [
            Group::HalfTime,
            Group::Breakbeat,
            Group::Drift,
            Group::Loops,
        ] {
            for number in 0..6 {
                let case = side.map_or_else(
                    || second::case(group, number),
                    |side| case(side, group, number),
                );
                let truth = case.truth.as_ref().expect("a beat");
                let rate = f64::from(case.rate);
                let size = |from: f64| {
                    let first = whole((from * rate).max(0.0));
                    let last = (first + whole(0.02 * rate)).min(case.samples.len());
                    let part = &case.samples[first.min(last)..last];
                    part.iter().map(|x| x * x).sum::<f64>()
                };
                let bars = truth.beats.iter().step_by(4).skip(1);
                let (rise, all) = bars.fold((0, 0), |(rise, all), at| {
                    (
                        rise + usize::from(size(*at) > 1.5 * size(at - 0.025)),
                        all + 1,
                    )
                });
                assert!(rise * 10 >= all * 7, "{}: {rise} of {all}", case.name);
            }
        }
    }
}

#[test]
fn the_score_tells_right_from_half_and_from_wrong() {
    let truth = material::Truth {
        bpm: 120.0,
        beats: (0..32).map(|n| 0.25 + f64::from(n) * 0.5).collect(),
        steady: true,
    };
    let mark = |bpm, first| Mark::of(Some(&truth), Some((bpm, Some(first))));
    assert!(mark(120.0, 0.25).grid && mark(120.0, 0.25).on_bar);
    assert!(mark(120.0, 0.75).on_beat && !mark(120.0, 0.75).on_bar);
    // 2 つ前の拍でも、拍の上。
    assert!(mark(120.0, -0.75).on_beat && !mark(120.0, -0.75).is_wrong());
    assert!(mark(60.0, 0.25).octave && !mark(60.0, 0.25).is_wrong());
    assert!(mark(80.0, 0.25).is_wrong() && mark(180.0, 0.25).is_wrong());
    assert!(mark(120.0, 0.5).is_wrong());
    // 1 % の中でも、15 秒の終わりでは拍から外れる。
    assert!(mark(121.0, 0.25).exact && !mark(121.0, 0.25).grid);
    // 場所を言わなければ、場所では間違えないが、合ったことにもならない。
    let tempo = |bpm| Mark::of(Some(&truth), Some((bpm, None)));
    assert!(tempo(120.0).exact && !tempo(120.0).is_wrong() && !tempo(120.0).on_beat);
    assert!(tempo(80.0).is_wrong());
    assert!(!Mark::of(Some(&truth), None).is_wrong());
    assert!(Mark::of(None, Some((120.0, None))).answered);
}

/// 作るあいだに見る組。種類ごとに 1 つのテストなので、並んで進む。合否は決めない。
/// `cargo test --profile fast -p aoto-pcm --test beat -- --ignored --nocapture tune`
mod tune {
    use super::{measure, Group, Side};

    macro_rules! tune {
        ($($name:ident $group:ident)*) => {$(
            #[test]
            #[ignore = "推定を作るときに見る組。合否は the_judge_set で決める"]
            fn $name() {
                measure(Side::Tune, Group::$group);
            }
        )*};
    }

    tune! {
        straight Straight
        half_time HalfTime
        breakbeat Breakbeat
        hard Hard
        swung Swung
        bass Bass
        pads Pads
        drift Drift
        loops Loops
        tailed_loops TailedLoops
        front Front
        noise Noise
        drone Drone
        speech Speech
        scatter Scatter
    }
}

/// 音色もパターンもでたらめな組。これも、作るあいだに見る。
/// `cargo test --profile fast -p aoto-pcm --test beat -- --ignored --nocapture wide_set`
mod wide_set {
    use super::{measure_all, wide, Group};

    macro_rules! wide {
        ($($name:ident $group:ident)*) => {$(
            #[test]
            #[ignore = "推定を作るときに見る組。合否は the_judge_set で決める"]
            fn $name() {
                let make = |number| wide::case(Group::$group, number);
                measure_all(concat!("Wide ", stringify!($group)), Group::$group, make);
            }
        )*};
    }

    wide! {
        straight Straight
        half_time HalfTime
        breakbeat Breakbeat
        hard Hard
        swung Swung
        bass Bass
        pads Pads
        drift Drift
        loops Loops
        tailed_loops TailedLoops
        front Front
        drone Drone
        scatter Scatter
    }
}

/// 合否を決める組を、決めておいた線で測る。**まだ届いていない線がある** (#188): 線は下げず、届かないものは、ここで落ちて見える。
/// 動かした回数と結果は、すべて PR に書く。
/// `cargo test --profile fast -p aoto-pcm --test beat -- --ignored --nocapture the_judge_set`
#[test]
#[ignore = "届いていない線がある。いまより悪くならないことは judged が見る"]
fn the_judge_set() {
    let short = shortfalls("Judge", |group, number| case(Side::Judge, group, number));
    assert!(short.is_empty(), "{short:#?}");
}

/// 合否を決める、2 つめの組 (`beat/second.rs`)。線は同じ。動かすのは 2 回までで、どちらの結果も PR に書く。
/// `cargo test --profile fast -p aoto-pcm --test beat -- --ignored --nocapture the_second_judge`
#[test]
#[ignore = "届いていない線がある。いまより悪くならないことは judged_second が見る"]
fn the_second_judge() {
    let short = shortfalls("Second", second::case);
    assert!(short.is_empty(), "{short:#?}");
}

/// 合否を決める組で、いまより悪くならない。合格の線 (`beat/score.rs`) ではなく、いまの値。
mod judged {
    use super::{measure, Group, Side, Tally};

    /// OS の三角関数の違いで素材がわずかに変わるぶん。
    pub const SLACK: usize = 2;

    pub fn hold(tally: Tally, [exact, near, wrong]: [usize; 3]) {
        assert!(tally.exact + SLACK >= exact, "{tally:?}");
        assert!(tally.exact + tally.octave + SLACK >= near, "{tally:?}");
        assert!(tally.wrong <= wrong + SLACK, "{tally:?}");
    }

    macro_rules! judged {
        ($($name:ident $group:ident $exact:literal $near:literal $wrong:literal)*) => {$(
            #[test]
            fn $name() {
                let tally = measure(Side::Judge, Group::$group);
                hold(tally, [$exact, $near, $wrong]);
            }
        )*};
    }

    /// 規則正しくうなる音には、2 番めの候補との差が小さければ答えない。この組のうなりが、いちばん拍に似ている。
    #[test]
    fn a_beating_drone_is_rarely_answered() {
        let tally = measure(Side::Tune, Group::Drone);
        assert!(tally.answered <= SLACK, "{tally:?}");
    }

    // ちょうど、半分か倍まで入れて、間違い (拍のない音では、答えてしまったもの)。どれも 40 のうち。
    judged! {
        straight Straight 37 40 0
        half_time HalfTime 22 40 0
        breakbeat Breakbeat 21 40 0
        hard Hard 37 40 0
        swung Swung 34 40 0
        bass Bass 15 40 0
        pads Pads 21 30 2
        drift Drift 30 40 4
        loops Loops 26 40 2
        tailed_loops TailedLoops 21 36 4
        front Front 33 40 0
        noise Noise 0 0 0
        drone Drone 0 0 0
        speech Speech 0 0 0
        scatter Scatter 0 0 2
    }
}

/// 2 つめの組でも、いまより悪くならない。
mod judged_second {
    use super::judged::hold;
    use super::{measure_all, second, Group};

    macro_rules! judged {
        ($($name:ident $group:ident $exact:literal $near:literal $wrong:literal)*) => {$(
            #[test]
            fn $name() {
                let make = |number| second::case(Group::$group, number);
                let name = concat!("Second ", stringify!($group));
                hold(measure_all(name, Group::$group, make), [$exact, $near, $wrong]);
            }
        )*};
    }

    judged! {
        straight Straight 27 40 0
        half_time HalfTime 16 40 0
        breakbeat Breakbeat 33 40 1
        hard Hard 34 36 4
        swung Swung 35 40 0
        bass Bass 26 40 13
        pads Pads 0 0 0
        drift Drift 30 40 5
        loops Loops 34 39 0
        tailed_loops TailedLoops 28 38 1
        front Front 34 40 0
        noise Noise 0 0 0
        drone Drone 0 0 0
        speech Speech 0 0 0
        scatter Scatter 0 0 1
    }
}
