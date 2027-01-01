//! 演奏を曲に録っているあいだにマクロを回すと、曲のマクロの線 1 本になり、曲は、演奏と同じに鳴る。

use aoto_core::{
    line_to, Envelope, EnvelopePoint, Host, LineHome, LineTargetRef, MacroTarget, ParamId,
    ResumeScope, SongPosition,
};
use aoto_ipc::{KnobLeftOutReason, SongRecorded};

use super::macros::{own, turned, TRACK};
use super::rig::*;
use super::song::{filled, finish, launch, performing, resume, song, BEAT_MS};

/// マクロの先: 歪みの量と、出口の音量。どちらも、値が違えば、音が違う。
const AIMS: [(usize, ParamId, f32, f32); 2] = [
    (2, ParamId::DriveDb, 24.0, 0.0),
    (5, ParamId::GainDb, -12.0, 0.0),
];

fn racked() -> Vec<Command> {
    let mut all = vec![
        Command::RackGroup {
            track: TRACK,
            first: 2.into(),
            last: 5.into(),
        },
        Command::MacroAdd {
            track: TRACK,
            rack: 1.into(),
            name: None,
        },
    ];
    all.extend(AIMS.map(|(device, param, from, to)| Command::MacroMap {
        track: TRACK,
        r#macro: own(1),
        device: device.into(),
        param,
        from: Some(from),
        to: Some(to),
    }));
    all.push(set(0.5));
    all
}

const fn set(value: f32) -> Command {
    Command::MacroSet {
        track: TRACK,
        r#macro: MACRO,
        value,
    }
}

const MACRO: aoto_core::MacroRef = aoto_core::MacroRef::Within {
    rack: Ref::Position(1),
    r#macro: Ref::Position(1),
};

/// 先 `at` だけを、マクロなら `share` のところの値に。
fn alone(at: usize, share: f32) -> Command {
    let (device, param, from, to) = AIMS[at];
    Command::DeviceSetParam {
        track: TRACK,
        device: device.into(),
        param,
        value: (from + (to - from) * share).into(),
    }
}

fn aim(at: usize) -> LineTargetRef {
    let (device, param, ..) = AIMS[at];
    LineTargetRef::DeviceParam {
        device: device.into(),
        param,
    }
}

fn line(scene: LineHome<aoto_core::ClipRef>, target: LineTargetRef, values: [f32; 3]) -> Command {
    let points = [0.0, 3.1, 6.1].into_iter().zip(values);
    Command::EnvelopeSet {
        track: TRACK,
        scene,
        target,
        points: points
            .map(|(beat, value)| EnvelopePoint {
                beat,
                value: value.into(),
                shape: PointShape::Hold,
            })
            .collect(),
    }
}

fn lines(rig: &Rig) -> Vec<Envelope> {
    rig.project().tracks[0].lines.clone()
}

fn whole(rig: &Rig) -> LineTarget {
    LineTarget::Macro {
        r#macro: turned(&rig.project()).id,
    }
}

fn place(rig: &Rig, at: usize) -> Automated {
    let project = rig.project();
    let mut targets = turned(&project).targets.iter();
    let own = targets.find(|own| own.param == AIMS[at].1);
    own.map(MacroTarget::place).expect("a target")
}

/// 知らせ: マクロの線を書いたかと、自分の線を書いた先。
fn told(result: &SongRecorded) -> Vec<(bool, Vec<Automated>)> {
    let all = result.macros.iter();
    all.map(|own| (own.line, own.beside.clone())).collect()
}

/// マクロは線 1 本で、数も 1 つ。Undo 1 回で、位置も、先の値も、線も戻る。
#[test]
fn a_macro_turned_in_a_performance_is_one_line_of_the_song() {
    let mut rig = performing(racked());
    rig.run(launch(1, 1));
    let before = rig.project();
    for share in [0.25, 0.75] {
        rig.play(2 * BEAT_MS);
        rig.run(set(share));
    }
    rig.play(BEAT_MS);
    let live = rig.app.view().song_recording.expect("recording");
    assert_eq!(live.knobs, 1);
    let result = finish(&mut rig);
    assert_eq!((result.knobs, result.knobs_left_out.len()), (1, 0));
    assert_eq!(told(&result), [(true, vec![])]);
    let [own] = &lines(&rig)[..] else {
        panic!("{:?}", lines(&rig));
    };
    assert_eq!(own.target, whole(&rig));
    let values: Vec<_> = own.points.iter().map(|own| own.value).collect();
    assert_eq!(values, [0.5, 0.25, 0.75].map(ParamValue::Number));
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before);
}

/// マクロの線では聞こえたとおりにならない先は、自分の線を持ち、どれがそうかを言う: もう線があった、ずれていた、じかにも回した。
#[test]
fn a_target_that_the_macro_cannot_speak_for_gets_its_own_line() {
    let held = line(LineHome::Song, aim(0), [20.0, 10.0, 5.0]);
    let prepared: [(Option<Command>, bool); 3] = [
        (Some(held), false),
        (Some(alone(0, 0.9)), false),
        (None, true),
    ];
    for (before, also) in prepared {
        let mut rig = performing(racked().into_iter().chain(before));
        rig.run(launch(1, 1));
        rig.play(BEAT_MS);
        rig.run(set(0.25));
        if also {
            rig.play(BEAT_MS);
            rig.run(alone(0, 0.5));
        }
        rig.play(BEAT_MS);
        let result = finish(&mut rig);
        assert_eq!(result.knobs, 2);
        assert_eq!(told(&result), [(true, vec![place(&rig, 0)])]);
        assert_eq!(lines(&rig).len(), 2);
    }
    // どの先もずれていれば、マクロの線は要らない。
    let off = [alone(0, 0.9), alone(1, 0.9)];
    let mut rig = performing(racked().into_iter().chain(off));
    rig.play(BEAT_MS);
    rig.run(set(0.25));
    rig.play(BEAT_MS);
    let result = finish(&mut rig);
    let [(line, beside)] = &told(&result)[..] else {
        panic!("{result:?}");
    };
    assert_eq!((*line, beside.len(), result.knobs), (false, 2, 2));
    assert!(line_to(&lines(&rig), whole(&rig)).is_none());
}

/// マクロを回したあとで、先の 1 つだけを線に戻すと、その先には、戻したところから前の線が鳴る。もう片方は、手が持っていたあいだ、回した値のまま。
#[test]
fn a_target_given_back_alone_gets_its_own_line() {
    let target = LineTargetRef::Macro { r#macro: MACRO };
    let old = line(LineHome::Song, target, [0.5, 0.75, 0.25]);
    let mut rig = performing(racked().into_iter().chain([old]));
    rig.play(BEAT_MS);
    rig.run(set(0.0));
    rig.play(BEAT_MS);
    rig.run(Command::EnvelopeResume {
        scope: ResumeScope::Value {
            track: TRACK,
            target: aim(0),
        },
    });
    rig.play(3 * BEAT_MS / 2);
    let result = finish(&mut rig);
    assert_eq!(told(&result), [(true, vec![place(&rig, 0)])]);
    let project = rig.project();
    let open = aoto_core::opened(&lines(&rig), &project.tracks[0].racks);
    let at = |target: usize, beat: f64| {
        let own = open.iter().find(|own| own.target == place(&rig, target));
        let points = &own.expect("a line").points;
        let after = points.partition_point(|own| own.beat <= beat);
        points[after - 1].value.number().expect("a number")
    };
    // 歪みは 24 から 0、音量は -12 から 0。
    let found = [0.5, 1.5, 2.5, 3.3, 5.0, 7.0].map(|beat| [at(0, beat), at(1, beat)]);
    assert_eq!(
        found,
        [
            [12.0, -6.0],
            [24.0, -12.0],
            [12.0, -12.0],
            [6.0, -12.0],
            [6.0, -3.0],
            [18.0, -9.0]
        ]
    );
}

/// 曲が動き出す前に回して、先の 1 つだけを線に戻したあと、もう 1 度も回さなければ、その先には、前の線が鳴りつづける。
#[test]
fn a_target_given_back_before_the_song_moves_keeps_the_old_line() {
    let target = LineTargetRef::Macro { r#macro: MACRO };
    let old = line(LineHome::Song, target, [0.5, 0.75, 0.25]);
    let mut rig = performing(racked().into_iter().chain([old]));
    rig.run(set(0.0));
    rig.run(Command::EnvelopeResume {
        scope: ResumeScope::Value {
            track: TRACK,
            target: aim(0),
        },
    });
    let before = aoto_core::opened(&lines(&rig), &rig.project().tracks[0].racks);
    rig.play(2 * BEAT_MS);
    let result = finish(&mut rig);
    assert_eq!(told(&result), [(true, vec![place(&rig, 0)])]);
    let after = aoto_core::opened(&lines(&rig), &rig.project().tracks[0].racks);
    let own = |lines: &[aoto_core::OpenLine]| {
        let found = lines.iter().find(|own| own.target == place(&rig, 0));
        found.expect("a line").points.clone()
    };
    assert_eq!(own(&after), own(&before));
}

/// ずれていた先の値が、回したあとの値とたまたま同じなら、取り消しても先は動かない。マクロだけが戻るので、もうマクロの置くところにはない。
#[test]
fn a_target_that_stays_when_the_macro_goes_back_gets_its_own_line() {
    let target = LineTargetRef::Macro { r#macro: MACRO };
    let old = line(LineHome::Song, target, [0.0, 0.75, 0.25]);
    let mut rig = performing(racked().into_iter().chain([alone(1, 0.125), old]));
    rig.play(30);
    rig.run(set(0.125));
    rig.run(Command::Undo);
    rig.play(200);
    let heard = rig.project();
    let value = heard.stored(Host::Track(heard.tracks[0].id), place(&rig, 1));
    let result = finish(&mut rig);
    assert!(told(&result)[0].1.contains(&place(&rig, 1)), "{result:?}");
    let all = lines(&rig);
    let own = all.iter().find(|own| own.target == place(&rig, 1).into());
    let points = &own.expect("a line").points;
    assert!(points.iter().any(|own| Some(own.value) == value));
}

/// 鳴ったクリップのマクロの線は、曲の線より勝つ。そのところの動きは書かず、先の名前を言う。
#[test]
fn a_clip_with_a_line_of_the_macro_keeps_it() {
    let target = LineTargetRef::Macro { r#macro: MACRO };
    let own = line(1.into(), target, [0.1, 0.2, 0.3]);
    for turn in [set(0.75), alone(0, 0.75)] {
        let mut rig = performing(racked().into_iter().chain([own.clone()]));
        rig.run(launch(1, 1));
        rig.play(2 * BEAT_MS);
        rig.run(turn);
        rig.play(BEAT_MS);
        let result = finish(&mut rig);
        assert_eq!(result.knobs, 0, "{result:?}");
        let left = &result.knobs_left_out;
        assert_ne!(left[..], []);
        for own in left {
            assert_eq!(own.reason, KnobLeftOutReason::ClipLine);
        }
        assert_eq!(lines(&rig), []);
    }
}

/// 上限まで線のあるトラックでは、マクロも書かず、そう言う。1 本分空いていれば入る。ずれた先の線も要るなら、マクロの線は書かない。
#[test]
fn a_macro_line_counts_as_one_line_of_the_song() {
    for (room, off) in [(0, false), (1, false), (1, true)] {
        let mut full = racked();
        full.extend(off.then(|| alone(0, 0.9)));
        let count = aoto_core::MAX_ENVELOPES_PER_CLIP - room;
        for at in 0..count.div_ceil(20) {
            full.push(Command::DeviceInsert {
                track: TRACK,
                position: 6 + at,
                kind: aoto_core::DeviceKind::Eq,
                chain: None,
            });
        }
        let params = aoto_core::DeviceKind::Eq
            .params()
            .iter()
            .filter(|own| matches!(own.descriptor().range, aoto_core::Range::Number { .. }));
        let params: Vec<ParamId> = params.copied().collect();
        let devices = 6..6 + count.div_ceil(20);
        let all = devices.flat_map(|device| params.iter().map(move |param| (device, *param)));
        full.extend(all.take(count).map(|(device, param)| Command::EnvelopeSet {
            track: TRACK,
            scene: LineHome::Song,
            target: LineTargetRef::DeviceParam {
                device: device.into(),
                param,
            },
            points: vec![EnvelopePoint {
                beat: 0.0,
                value: param.descriptor().default,
                shape: PointShape::Hold,
            }],
        }));
        let mut rig = performing(full);
        assert_eq!(lines(&rig).len(), count);
        rig.play(BEAT_MS);
        rig.run(set(0.25));
        rig.play(BEAT_MS);
        let result = finish(&mut rig);
        let fits = room == 1 && !off;
        assert_eq!(result.knobs, room, "{result:?}");
        assert_eq!(lines(&rig).len(), count + room);
        assert_eq!(line_to(&lines(&rig), whole(&rig)).is_some(), fits);
        let wrote: Vec<_> = told(&result).iter().map(|own| own.0).collect();
        assert_eq!(wrote, vec![fits; room]);
        let left = result.knobs_left_out.iter().map(|own| own.reason);
        let left: Vec<_> = left.collect();
        assert!(left
            .iter()
            .all(|own| *own == KnobLeftOutReason::TooManyLines));
        assert_eq!(left.is_empty(), fits);
    }
}

/// 文書に入りきらなければ、やめるのはマクロの線から: 自分の線の要る先を、マクロの線だけが動かすことはない。
#[test]
fn in_a_full_document_the_macro_line_goes_before_the_own_lines() {
    let track = |at: usize| Host::Track(Ref::Position(at));
    let level = ParamId::SatOutputDb;
    let turn = |value: f32| Command::MacroSet {
        track: track(5),
        r#macro: MACRO,
        value,
    };
    let mut session = Session::default();
    for at in 1..=5 {
        let name = format!("T{at}");
        session.dispatch(&Command::TrackAdd { name }).expect("room");
        let count = [32, 32, 32, 1, 0][at - 1];
        for command in filled(at, count, aoto_core::MAX_ENVELOPE_POINTS) {
            session.dispatch(&command).expect("room");
        }
    }
    let mut rack = vec![
        Command::RackGroup {
            track: track(5),
            first: 2.into(),
            last: 3.into(),
        },
        Command::MacroAdd {
            track: track(5),
            rack: 1.into(),
            name: None,
        },
    ];
    rack.extend([2, 3].map(|device| Command::MacroMap {
        track: track(5),
        r#macro: MACRO,
        device: device.into(),
        param: level,
        from: Some(-12.0),
        to: Some(0.0),
    }));
    rack.push(turn(0.5));
    // 片方は、ずれている。
    rack.push(Command::DeviceSetParam {
        track: track(5),
        device: 2.into(),
        param: level,
        value: (-1.0).into(),
    });
    for command in rack {
        session.dispatch(&command).expect("a macro");
    }
    // どちらの線も点が 2 つ要るところに、3 つぶんだけ空ける。
    let last = |points: usize| filled(4, 2, points).pop().expect("a line");
    let mut most = (1..aoto_core::MAX_ENVELOPE_POINTS).rev();
    let full = most.find(|points| session.dispatch(&last(*points)).is_ok());
    let less = last(full.expect("room") - 3);
    session.dispatch(&less).expect("less");

    let mut rig = Rig::of(session);
    let start = Request::SongRecordStart {
        expected: Expected::NOTHING,
    };
    rig.app.execute(&start).expect("recording");
    rig.run(Command::TransportStart);
    rig.play(100);
    rig.run(turn(0.25));
    rig.play(100);
    let result = finish(&mut rig);
    let project = rig.project();
    let own = Automated::DeviceParam {
        device: project.tracks[4].devices[1].id,
        param: level,
    };
    let written: Vec<_> = project.tracks[4]
        .lines
        .iter()
        .map(|own| own.target)
        .collect();
    assert_eq!(written, [LineTarget::from(own)], "{result:?}");
    assert_eq!(told(&result), [(false, vec![own])]);
    let [left] = &result.knobs_left_out[..] else {
        panic!("{result:?}");
    };
    assert_eq!(left.reason, KnobLeftOutReason::DocumentFull);
    assert!(left.target.straight().is_err());
}

/// 1 拍のフレーム数。
const BEAT: u64 = BEAT_MS * RATE as u64 / 1_000;

#[derive(Debug, Clone)]
enum Step {
    Launch(usize),
    Return,
    Turn(i8),
    Alone(usize, i8),
    Resume(Option<usize>),
    Undo,
    Range(i8),
    Play(u64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (1..3_usize).prop_map(Step::Launch),
        1 => Just(Step::Return),
        6 => (0..=8_i8).prop_map(Step::Turn),
        1 => (0..2_usize, 0..=8_i8).prop_map(|(at, to)| Step::Alone(at, to)),
        1 => prop::option::of(0..2_usize).prop_map(Step::Resume),
        1 => Just(Step::Undo),
        1 => (0..=8_i8).prop_map(Step::Range),
        9 => (3..80_u64).prop_map(Step::Play),
    ]
}

/// 演奏の前に、曲にあるもの。
#[derive(Debug, Clone, Copy)]
struct Was {
    whole: bool,
    target: bool,
    off: bool,
}

/// `step` をする。返すのは、値が動いたか。`depth` より前の編集には、戻らない。
fn take(rig: &mut Rig, step: &Step, was: Was, depth: usize) -> bool {
    let share = |to: i8| f32::from(to) / 8.0;
    let command = match *step {
        // 起動したクリップには、曲の線は効かない: つまみを触らなくても、並べた曲は、線のとおりに変わる。
        Step::Launch(_) if was.whole || was.target => return false,
        Step::Launch(scene) => launch(1, scene),
        Step::Return => Command::ArrangeReturn {
            track: Some(1.into()),
            now: false,
        },
        Step::Turn(to) => set(share(to)),
        Step::Alone(at, to) => alone(at, share(to)),
        Step::Resume(None) => resume(),
        Step::Resume(Some(at)) => Command::EnvelopeResume {
            scope: ResumeScope::Value {
                track: TRACK,
                target: aim(at),
            },
        },
        Step::Undo if rig.app.document().session().undo_depth() > depth => Command::Undo,
        // 前からある線は、範囲が変わると、もう鳴ったところも違う音になる。演奏のせいではない。
        Step::Range(to) if !was.whole => {
            let (device, param, _, end) = AIMS[1];
            Command::MacroMap {
                track: TRACK,
                r#macro: MACRO,
                device: device.into(),
                param,
                from: Some(-12.0 * share(to)),
                to: Some(end),
            }
        }
        Step::Undo | Step::Range(_) => return false,
        Step::Play(blocks) => {
            rig.play(blocks * BLOCK_MS);
            return false;
        }
    };
    rig.run(command);
    !matches!(step, Step::Launch(_) | Step::Return | Step::Range(_))
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 録った曲は、演奏と同じに鳴る。違ってよいのは、手が動かした前後だけ。どの先も、自分の線があってもなくても、じかにも回しても、途中で線に
    /// 戻しても、範囲を変えても。
    #[test]
    fn the_song_sounds_like_the_performance_with_its_macro(
        steps in prop::collection::vec(step(), 4..40),
        (whole, target, off) in any::<(bool, bool, bool)>(),
    ) {
        let was = Was { whole, target, off };
        let own = LineTargetRef::Macro { r#macro: MACRO };
        let before = [
            // 線より先に: あとなら、録る前から手のものになる。
            was.off.then(|| alone(1, 0.125)),
            was.whole.then(|| line(LineHome::Song, own, [0.0, 0.75, 0.25])),
            was.target.then(|| line(LineHome::Song, aim(0), [3.0, 20.0, 10.0])),
            (was.whole || was.target).then(|| Command::ArrangeAdd {
                track: 1.into(),
                scene: 1.into(),
                start: SongPosition::Beats(0.0),
                length: Some(128.0),
            }),
        ];
        let mut rig = performing(racked().into_iter().chain(before.into_iter().flatten()));
        let mut depth = rig.app.document().session().undo_depth();
        let mut moving = false;
        let (mut turned, mut back) = (Vec::new(), Vec::new());
        for step in &steps {
            // 曲が動き出す前に触った、線のない値は、動き出してから Undo しても、書かれない (つまみでも同じ)。
            if matches!(step, Step::Play(_)) && !std::mem::replace(&mut moving, true) {
                depth = rig.app.document().session().undo_depth();
            }
            let at = rig.deck.0.lock().expect("stage").frames;
            if take(&mut rig, step, was, depth) {
                turned.push(at);
            }
            // 次の拍で、線がつまみを取り返す。
            if matches!(step, Step::Return) {
                turned.push(at);
                back.push(at.next_multiple_of(BEAT));
            }
        }
        rig.play(100);
        let result = finish(&mut rig);
        prop_assert_eq!(&result.problem, &None);
        prop_assert_eq!(&result.knobs_left_out, &[]);
        prop_assert!(rig.project().tracks[0].lines.len() <= 3);
        let mut played = rig.deck.0.lock().expect("stage").out.clone();
        // 終わりぎわに起動して、1/16 拍も鳴らなかったクリップは、置けない。
        let blip = usize::from(result.left_out > 0) * 1_500 * 2;
        played.truncate(played.len() - blip);
        let song = song(&rig, played.len() / 2);
        let pairs = played.chunks(2).zip(song.chunks(2)).zip(0_u64..);
        for ((played, song), frame) in pairs {
            let near = |at: &u64| (at.saturating_sub(2 * BLOCK)..at + 10 * BLOCK).contains(&frame);
            // 起動の印のない取り返しは、次に見たとき (50 ms ごと) に分かる。線に書くのは、そこまで (つまみでも同じ)。
            let late = |at: &u64| (*at..at + 15 * BLOCK).contains(&frame);
            // 動いた瞬間が 1 ブロックずれるので、フィルターの中身は、しばらく違う。自分の線は、端から端までの 1/400 (音量なら 0.25 dB) より小さな
            // 動きを省く。
            let same = played.iter().zip(song).all(|(a, b)| (a - b).abs() < 1e-4 + a.abs() * 0.03);
            prop_assert!(
                same || turned.iter().any(near) || back.iter().any(late),
                "frame {frame}: {played:?} is not {song:?}, turned at {turned:?}, {:?} {:?}",
                result.macros, rig.project().tracks[0].lines
            );
        }
    }
}
