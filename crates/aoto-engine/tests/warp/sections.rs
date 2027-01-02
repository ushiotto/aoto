//! テンポの変わる曲を書いた音に、変化ごとのマーカーを置いたもの (#551)。何も変えなければ、書いた音と 1 ビットも違わず、途中のテンポを
//! 変えれば、そこだけが伸び縮みして、あとの拍もついてくる。

use super::*;

/// 曲のテンポ: (拍, BPM)。はじめのものは、拍 0。
type Course = Vec<(f64, f64)>;

/// 曲の頭から `beat` 拍めの時刻 (フレーム)。
fn frame_at(course: &Course, beat: f64) -> f64 {
    let ends = course.iter().skip(1).map(|own| own.0);
    let parts = course.iter().zip(ends.chain([f64::INFINITY]));
    parts
        .filter(|((from, _), _)| *from < beat)
        .map(|((from, bpm), to)| (to.min(beat) - from) * 60.0 / bpm * RATE)
        .sum()
}

/// 曲の頭から `frame` フレームめの拍。
fn beat_at(course: &Course, frame: f64) -> f64 {
    let before = course.iter().rev();
    let (from, bpm) = before
        .copied()
        .find(|own| frame_at(course, own.0) <= frame)
        .expect("the first tempo starts at 0");
    from + (frame - frame_at(course, from)) * bpm / 60.0 / RATE
}

/// 変化ごとのマーカー。変化はフレームの途中にあるので、その手前か後ろの、ずれの小さいほうのフレームに、そこの拍で置く。
fn markers(course: &Course, frames: usize) -> Vec<(u64, f64)> {
    let pairs = course.iter().zip(course.iter().skip(1));
    let mut found: Vec<(u64, f64)> = pairs
        .map(|((_, old), (at, new))| {
            let change = frame_at(course, *at);
            let (ratio, part) = (old / new, change.fract());
            let before = part * (ratio - 1.0).abs();
            let after = (1.0 - part) * (1.0 - 1.0 / ratio).abs();
            whole(if before <= after {
                change.floor()
            } else {
                change.ceil()
            })
        })
        .map(|frame| (frame as u64, beat_at(course, frame as f64)))
        .filter(|(frame, _)| *frame < frames as u64)
        .collect();
    found.push((frames as u64, beat_at(course, frames as f64)));
    found
}

/// `samples` を、テンポ `course` の曲を書いた音として置いたもの。
fn written(samples: Vec<f64>, course: &Course) -> Studio {
    let frames = samples.len();
    let all = markers(course, frames);
    let (end, last) = *all.last().expect("the end");
    let mut studio = with_clip(mono(samples), 1_000.0);
    studio.run(&[source_tempo(kept(last * 60.0 * RATE / frames as f64))]);
    let inner = &all[..all.len() - 1];
    for (frame, beat) in inner {
        studio.run(&[marker(*frame, *beat)]);
    }
    studio.run(&[shift(all.len() + 1, end, last), launch(1)]);
    studio
}

fn plan(studio: &Studio, course: &Course) -> RenderPlan {
    over(studio, course[0].1, &course[1..])
}

/// 拍ごとに 1 つの打音。テンポ `course` の曲を書いたもの。
fn hits(course: &Course, beats: u32) -> Vec<f64> {
    let long = whole(frame_at(course, f64::from(beats)));
    let mut out = vec![0.0; long];
    let hiss = noise(3, 240);
    for beat in 1..beats {
        let at = whole(frame_at(course, f64::from(beat)));
        for (n, hiss) in hiss.iter().enumerate() {
            out[at + n] = 0.4 * hiss * (-(n as f64) / 40.0).exp();
        }
        out[at] = 0.9;
    }
    out
}

fn cut(studio: &Studio, course: &Course, frames: usize, cuts: &[usize]) -> Vec<[f32; 2]> {
    let plan = plan(studio, course);
    let mut engine = Engine::new(SR);
    let mut out = Vec::new();
    for length in cuts.iter().cycle() {
        let left = frames - out.len();
        if left == 0 {
            break;
        }
        out.extend(render(&mut engine, &plan, (*length).min(left)));
    }
    out
}

/// 隣のテンポとの比が 3 倍までの曲。変化のあいだは、いちばん近くて 1/64 拍。
fn course() -> impl Strategy<Value = Course> {
    let step = (1..200_u32, 0.34..2.9);
    (30.0..300.0, prop::collection::vec(step, 1..24)).prop_map(
        |(first, steps): (f64, Vec<(u32, f64)>)| {
            let (mut at, mut bpm) = (0.0, first);
            let mut course = vec![(at, bpm)];
            for (gap, ratio) in steps {
                let gap = if gap % 3 == 0 { gap } else { 1 + gap % 5 };
                at += f64::from(gap) / 64.0;
                bpm = (bpm * ratio).clamp(21.0_f64.max(bpm / 2.9), 990.0_f64.min(bpm * 2.9));
                course.push((at, (bpm * 1_000.0).round() / 1_000.0));
            }
            course
        },
    )
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 何も変えなければ、ワープを入れたことは聞こえない: 変化をいくつ越えても、ブロックをどう切っても、ワープを切ったときと 1 ビットも違わない。
    #[test]
    fn a_written_sound_with_a_marker_at_every_change_keeps_every_bit(
        course in course(),
        cuts in prop::collection::vec(1..900_usize, 1..6),
    ) {
        let last = course.last().map_or(0.0, |own| own.0);
        let frames = whole(frame_at(&course, last + 0.25)).max(200);
        let mut studio = written(noise(7, frames), &course);
        let warped = cut(&studio, &course, frames + 200, &cuts);
        studio.run(&[enable(false)]);
        let plain = cut(&studio, &course, frames + 200, &[frames + 200]);
        let differs = warped.iter().zip(&plain).position(|(a, b)| a != b);
        prop_assert_eq!(differs, None, "{:?}", course);
    }
}

/// 途中のテンポを 1 つ変えても、変化を動かしても、足しても、消しても、書いた音の打音は、曲の拍に来る。
#[test]
fn hits_of_a_written_sound_follow_an_edit_of_the_tempo() {
    let before: Course = vec![(0.0, 120.0), (4.0, 93.7), (8.0, 151.3), (12.0, 120.0)];
    let edits: [(&str, Course); 4] = [
        (
            "changed",
            vec![(0.0, 120.0), (4.0, 93.7), (8.0, 101.9), (12.0, 120.0)],
        ),
        (
            "moved",
            vec![(0.0, 120.0), (5.3, 93.7), (8.0, 151.3), (12.0, 120.0)],
        ),
        (
            "added",
            vec![
                (0.0, 120.0),
                (2.1, 77.7),
                (4.0, 93.7),
                (8.0, 151.3),
                (12.0, 120.0),
            ],
        ),
        ("removed", vec![(0.0, 120.0), (4.0, 93.7), (12.0, 120.0)]),
    ];
    let studio = written(hits(&before, 20), &before);
    for (how, after) in &edits {
        let frames = whole(frame_at(after, 19.5));
        let heard = left(&cut(&studio, after, frames, &[512]));
        for beat in 1..19_u32 {
            let at = whole(frame_at(after, f64::from(beat)));
            let found = loudest(&heard, at, 2_000);
            assert!(found.abs_diff(at) <= 1, "{how}: {beat}: {at} {found}");
        }
    }
}

/// 変えなかった区間は、移りおわれば、書いた音の値がそのまま鳴る。
#[test]
fn the_sections_that_were_not_edited_keep_the_written_sound() {
    let before: Course = vec![(0.0, 120.0), (4.0, 93.7), (8.0, 151.3), (12.0, 120.0)];
    let after: Course = vec![(0.0, 120.0), (4.0, 93.7), (8.0, 101.9), (12.0, 120.0)];
    let sound = noise(11, whole(frame_at(&before, 20.0)));
    let studio = written(sound.clone(), &before);
    let heard = left(&cut(
        &studio,
        &after,
        whole(frame_at(&after, 20.0)) - 200,
        &[512],
    ));
    for (from, to) in [(0.0, 8.0), (12.0, 19.9)] {
        // 混ぜ終わるところから、次の区間の手前まで。
        let quiet = if from > 0.0 { 1_000 } else { 0 };
        let (start, end) = (
            whole(frame_at(&after, from)) + quiet,
            whole(frame_at(&after, to)),
        );
        let at = whole(frame_at(&before, from)) + quiet;
        let same = |shift: usize| {
            let written = sound.iter().skip(at - 2 + shift);
            let pairs = heard[start..end - 2].iter().zip(written);
            pairs.clone().all(|(a, b)| (*a - *b).abs() < 1e-7)
        };
        let found = if from > 0.0 {
            (0..5).any(same)
        } else {
            heard[..end - 2]
                .iter()
                .zip(&sound)
                .all(|(a, b)| (*a - b).abs() < 1e-7)
        };
        assert!(found, "{from}");
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 変化のところに打音があり、どの区間のテンポをどう変えても、打音は 1 度ずつ、曲の拍で鳴る: 伸び縮みさせる区間と、させない区間の境でも、
    /// 2 度鳴ったり、抜けたりしない。
    #[test]
    fn every_hit_on_a_border_is_heard_once_and_on_its_beat(
        parts in prop::collection::vec((1..6_u32, 60.0..180.0, prop::option::weighted(0.4, 60.0..180.0)), 2..14),
        cuts in prop::collection::vec(1..900_usize, 1..4),
    ) {
        let (mut before, mut after): (Course, Course) = (Vec::new(), Vec::new());
        let mut at = 0.0;
        for (gap, bpm, edited) in parts {
            before.push((at, bpm));
            after.push((at, edited.unwrap_or(bpm)));
            at += f64::from(gap) * 0.25;
        }
        let beats: Vec<f64> = before.iter().skip(1).map(|own| own.0).collect();
        let hit_frames = |course: &Course| beats.iter().map(|beat| whole(frame_at(course, *beat))).collect::<Vec<_>>();
        let mut samples = vec![0.0; whole(frame_at(&before, at + 1.0))];
        for hit in hit_frames(&before) {
            samples[hit] = 0.9;
            for (n, tail) in samples[hit + 1..hit + 240].iter_mut().enumerate() {
                *tail = 0.3 * (n as f64 * 0.7).sin() * (-(n as f64) / 40.0).exp();
            }
        }
        let studio = written(samples, &before);
        let frames = whole(frame_at(&after, at + 0.5));
        let heard = left(&cut(&studio, &after, frames, &cuts));
        let found: Vec<usize> = sounded(&heard, 0.45).iter().map(|own| own.0).collect();
        let wanted = hit_frames(&after);
        prop_assert_eq!(found.len(), wanted.len(), "{:?} {:?}", found, wanted);
        // 書いた音の打音も、マーカーも、整数のフレームにある。その 1 フレームの違いは、隣の区間の伸びのぶんだけ大きくなる。
        let longer: Vec<f64> = before.iter().zip(&after).map(|(old, new)| (old.1 / new.1).max(1.0)).collect();
        for ((found, wanted), beside) in found.iter().zip(&wanted).zip(longer.windows(2)) {
            let most = 1.0 + beside[0].max(beside[1]);
            prop_assert!(found.abs_diff(*wanted) as f64 <= most, "{found} {wanted} {most}");
        }
    }
}
