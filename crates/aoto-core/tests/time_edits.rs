//! 曲の時間を入れる・抜く (#306): 後ろがそろって動き、手前は動かないこと、継ぎ目の線、ループとパンチ、断り方。

#![cfg(test)]

use aoto_core::{
    Command, CommandError, EnvelopePoint, HostRef, LineHome, LineHomeRef, RemovedTime, Session,
    ValueError, MAX_ENVELOPE_POINTS, MAX_PLACEMENTS, MAX_SONG_BEATS, TICKS_PER_BEAT,
};

const SONG: LineHomeRef = LineHome::Song;
const VOLUME: &str = "track_mix/volume_db";

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn insert(at: f64, length: f64) -> Command {
    Command::ArrangeInsertTime {
        at: at.into(),
        length,
    }
}

fn delete(start: f64, end: f64) -> Command {
    Command::ArrangeDeleteTime {
        start: start.into(),
        end: end.into(),
    }
}

fn add(track: usize, start: f64, length: f64) -> Command {
    Command::ArrangeAdd {
        track: track.into(),
        scene: 1.into(),
        start: start.into(),
        length: Some(length),
    }
}

fn line(host: HostRef, points: &str) -> Command {
    Command::EnvelopeSet {
        track: host,
        scene: SONG,
        target: VOLUME.parse().unwrap(),
        points: written(points),
    }
}

/// クリップのあるトラック 2 本と、リターンとグループ。
fn stage() -> Session {
    let mut session = Session::default();
    let name = |own: &str| own.to_owned();
    let clip = |track: usize| Command::ClipSet {
        track: track.into(),
        scene: 1.into(),
        name: name("c"),
    };
    run(
        &mut session,
        &[
            Command::TrackAdd { name: name("a") },
            Command::TrackAdd { name: name("b") },
            Command::ReturnAdd { name: name("r") },
            Command::GroupAdd { name: name("g") },
            Command::SceneAdd { name: name("s") },
            clip(1),
            clip(2),
        ],
    );
    session
}

/// 始まり、終わり、`offset`。
fn spans(session: &Session, track: usize) -> Vec<(f64, f64, f64)> {
    let song = session.project().tracks[track - 1].song.iter();
    song.map(|own| (own.start.to_f64(), own.end.to_f64(), own.offset.to_f64()))
        .collect()
}

fn written(points: &str) -> Vec<EnvelopePoint> {
    let words = points.split_whitespace();
    words.map(|own| own.parse().unwrap()).collect()
}

fn points(session: &Session, host: usize) -> Vec<EnvelopePoint> {
    let project = session.project();
    let lines = project.tracks.get(host - 1);
    let lines = lines.map_or(&project.master.lines, |own| &own.lines);
    let points = lines.iter().flat_map(|own| own.points.iter());
    points.copied().collect()
}

/// 取り消しと、やり直しで、同じ姿に戻る。
fn there_and_back(session: &mut Session, before: &str) {
    let now = serde_json::to_string(session.project()).unwrap();
    run(session, &[Command::Undo]);
    assert_eq!(serde_json::to_string(session.project()).unwrap(), before);
    run(session, &[Command::Redo]);
    assert_eq!(serde_json::to_string(session.project()).unwrap(), now);
}

fn edited(session: &mut Session, command: &Command) {
    let before = serde_json::to_string(session.project()).unwrap();
    run(session, std::slice::from_ref(command));
    there_and_back(session, &before);
}

fn refused(session: &mut Session, command: &Command) -> CommandError {
    let (before, revision) = (session.project().clone(), session.revision());
    let error = session.dispatch(command).unwrap_err();
    assert_eq!((session.project(), session.revision()), (&before, revision));
    error
}

#[test]
fn every_track_moves_together_and_what_crosses_is_split() {
    let mut session = stage();
    run(
        &mut session,
        &[
            add(1, 0.0, 8.0),
            add(1, 8.0, 4.0),
            add(2, 2.0, 2.0),
            add(2, 6.0, 4.0),
        ],
    );
    edited(&mut session, &insert(4.0, 8.0));
    assert_eq!(
        spans(&session, 1),
        [(0.0, 4.0, 0.0), (12.0, 16.0, 4.0), (16.0, 20.0, 0.0)]
    );
    // 4 拍ちょうどで終わるものは、手前。
    assert_eq!(spans(&session, 2), [(2.0, 4.0, 0.0), (14.0, 18.0, 0.0)]);
    let song = &session.project().tracks[0].song;
    assert!(song[0].stem.is_some() && song[0].stem == song[1].stem);
    // 何も消えていないなら、何も言わない (答えに載るのは、いまの編集のものだけなので、もう 1 度)。
    run(&mut session, &[Command::Undo, insert(4.0, 8.0)]);
    assert_eq!(session.aftermath().removed_time, []);
}

#[test]
fn a_deleted_range_takes_what_lies_inside_and_closes_up() {
    let mut session = stage();
    run(
        &mut session,
        &[
            add(1, 0.0, 12.0),
            add(2, 5.0, 2.0),
            add(2, 7.0, 4.0),
            add(2, 12.0, 4.0),
        ],
    );
    run(&mut session, &[line(1.into(), "0:0 5:-3 6:-6 12:-12")]);
    edited(&mut session, &delete(4.0, 8.0));
    assert_eq!(spans(&session, 1), [(0.0, 4.0, 0.0), (4.0, 8.0, 8.0)]);
    assert_eq!(spans(&session, 2), [(4.0, 7.0, 1.0), (8.0, 12.0, 0.0)]);
    // やり直しは、新しい編集ではない。数を言うのは、編集の答えだけ。
    run(&mut session, &[Command::Undo, delete(4.0, 8.0)]);
    let lost = RemovedTime {
        placements: 1,
        points: 2,
        signatures: 0,
        tempos: 0,
    };
    assert_eq!(session.aftermath().removed_time, [lost]);
}

#[test]
fn a_line_keeps_the_value_it_had_reached_in_the_gap() {
    let cases = [
        // 線の途中: 値を保つ点と、続きを始める点。
        ("0:0 8:-8", "0:0 4:-4:hold 12:-4 16:-8"),
        // 継ぎ目に点がある。
        ("0:0 4:-4 8:-8", "0:0 4:-4 12:-4 16:-8"),
        // 段と、平らな線と、端の外は、何も足さない。
        ("0:0:hold 4:-4 8:-8", "0:0:hold 12:-4 16:-8"),
        ("0:0:hold 8:-8", "0:0:hold 16:-8"),
        ("0:-3 8:-3", "0:-3 16:-3"),
        ("6:0 8:-8", "14:0 16:-8"),
        ("0:0 2:-8", "0:0 2:-8"),
    ];
    for (before, after) in cases {
        for host in [1usize, 3, 4, 5] {
            let mut session = stage();
            let own = if host == 5 {
                HostRef::Master
            } else {
                host.into()
            };
            run(&mut session, &[line(own, before)]);
            run(&mut session, &[insert(4.0, 8.0)]);
            let wanted = written(after);
            assert_eq!(points(&session, host), wanted, "{before} on {host}");
            run(&mut session, &[delete(4.0, 12.0)]);
            let wanted = written(before);
            assert_eq!(
                points(&session, host),
                wanted,
                "{before} on {host} and back"
            );
        }
    }
}

/// 継ぎ目が点のすぐあとだと、そこでの値は、丸めると点の値と同じになる。それでも、線は平らではない。
#[test]
fn a_line_that_has_barely_left_its_point_still_stands_still_in_the_gap() {
    let tick = 1.0 / TICKS_PER_BEAT as f64;
    for (before, at) in [("0:-20 8:-28", tick), ("0:-20 1000:-20.01", 0.05)] {
        let mut session = stage();
        run(&mut session, &[line(1.into(), before), insert(at, 500.0)]);
        let own = points(&session, 1);
        let gap: Vec<_> = own.iter().map(|own| (own.beat, own.value)).collect();
        assert_eq!(own.len(), 4, "{before}: {gap:?}");
        assert_eq!((own[1].value, own[2].value), (own[0].value, own[0].value));
        assert!(
            matches!(own[1].shape, aoto_core::PointShape::Hold),
            "{before}"
        );
        run(&mut session, &[delete(at, at + 500.0)]);
        assert_eq!(points(&session, 1), written(before), "{before} and back");
    }
}

#[test]
fn both_sides_of_a_deleted_range_keep_their_values() {
    let edge = 4.0 - 1.0 / TICKS_PER_BEAT as f64;
    let mut session = stage();
    run(&mut session, &[line(1.into(), "0:0 12:-12")]);
    run(&mut session, &[delete(4.0, 8.0)]);
    let own = &session.project().tracks[0].lines[0].points;
    let beats: Vec<f64> = own.iter().map(|own| own.beat).collect();
    assert_eq!(beats, [0.0, edge, 4.0, 8.0]);
    assert_eq!(points(&session, 1)[2..], written("4:-8 8:-12"));
    assert!(matches!(own[1].shape, aoto_core::PointShape::Hold));
    // もう段になっているところから抜いても、点は増えない。
    run(&mut session, &[delete(4.0, 6.0)]);
    assert_eq!(session.project().tracks[0].lines[0].points.len(), 4);
    // 線が丸ごと消えるときも、値は残る。
    run(
        &mut session,
        &[line(1.into(), "5:0:hold 6:-6"), delete(4.0, 8.0)],
    );
    let own = &session.project().tracks[0].lines[0].points;
    assert_eq!(own.len(), 2, "{own:?}");
    assert_eq!(points(&session, 1)[1..], written("4:-6"));
}

#[test]
fn the_loop_and_the_punch_follow_what_they_hold() {
    let range = |session: &Session| {
        let own = session.project().transport;
        [own.loop_range, own.punch].map(|own| (own.start, own.end))
    };
    let set = |start: f64, end: f64| {
        let (start, end) = (start.into(), end.into());
        [
            Command::LoopSet { start, end },
            Command::PunchSet { start, end },
        ]
    };
    let cases = [
        ((4.0, 8.0), insert(2.0, 4.0), (8.0, 12.0)),
        ((4.0, 8.0), insert(6.0, 4.0), (4.0, 12.0)),
        // 手前で終わるものは延びない。入れた時間と同じ範囲は、その上に残る。
        ((4.0, 8.0), insert(8.0, 4.0), (4.0, 8.0)),
        ((4.0, 8.0), insert(4.0, 4.0), (4.0, 8.0)),
        ((4.0, 8.0), insert(4.0, 2.0), (6.0, 10.0)),
        ((4.0, 8.0), delete(0.0, 2.0), (2.0, 6.0)),
        ((4.0, 8.0), delete(6.0, 20.0), (4.0, 6.0)),
        // 1/4 拍より短くなるなら、そのまま。
        ((4.0, 8.0), delete(4.0, 8.0), (4.0, 8.0)),
        ((4.0, 8.0), delete(4.125, 9.0), (4.0, 8.0)),
    ];
    for ((start, end), command, wanted) in cases {
        let mut session = stage();
        run(&mut session, &set(start, end));
        run(&mut session, std::slice::from_ref(&command));
        assert_eq!(range(&session), [wanted; 2], "{command:?}");
    }
}

#[test]
fn what_cannot_be_done_is_refused_as_a_whole() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 4.0), add(2, 100.0, 4.0)]);
    let value = |why: ValueError| CommandError::from(why);
    let error = refused(&mut session, &insert(2.0, 0.0));
    assert_eq!(error, value(ValueError::NoTimeToInsert));
    let error = refused(&mut session, &delete(4.0, 4.0));
    assert_eq!(error, value(ValueError::BackwardsRange));
    let error = refused(&mut session, &insert(2.0, MAX_SONG_BEATS - 100.0));
    let end = MAX_SONG_BEATS + 4.0;
    assert_eq!(error, value(ValueError::PastTheSong { end }));
    run(&mut session, &[line(1.into(), "0:0 999990:-6")]);
    let error = refused(&mut session, &insert(200.0, 11.0));
    let end = MAX_SONG_BEATS + 1.0;
    assert_eq!(error, value(ValueError::PastTheSong { end }));
    // 点がいっぱいの線の途中には、入れられない。
    let full = (0..MAX_ENVELOPE_POINTS).map(|own| format!("{own}:{}", -((own % 2) as f64)));
    run(
        &mut session,
        &[line(1.into(), &full.collect::<Vec<_>>().join(" "))],
    );
    refused(&mut session, &insert(0.5, 1.0));
    run(&mut session, &[insert(5_000.0, 1.0)]);
}

#[test]
fn nothing_to_move_is_no_step_to_undo() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 4.0)]);
    let before = session.project().clone();
    run(
        &mut session,
        &[insert(50.0, 4.0), delete(50.0, 54.0), Command::Undo],
    );
    assert_eq!(spans(&session, 1), []);
    run(&mut session, &[Command::Redo]);
    assert_eq!(session.project(), &before);
}

/// 上限いっぱいの曲にも、頭に入れられる。段が持つのは場所と点だけで、クリップの中身は持たない。
#[test]
fn a_full_song_moves_with_the_time() {
    let mut session = stage();
    let half = MAX_PLACEMENTS / 2;
    let many = (0..MAX_PLACEMENTS).map(|own| add(1 + own / half, (own % half) as f64, 1.0));
    let full = (0..MAX_ENVELOPE_POINTS).map(|own| format!("{own}:{}", -((own % 2) as f64)));
    let full = full.collect::<Vec<_>>().join(" ");
    session
        .transact(&many.collect::<Vec<_>>(), None, None)
        .unwrap();
    run(
        &mut session,
        &[line(1.into(), &full), line(HostRef::Master, &full)],
    );
    let bytes = |session: &Session| {
        let text = serde_json::to_value(session).unwrap();
        text["history"].to_string().len()
    };
    let before = bytes(&session);
    edited(&mut session, &insert(0.0, 4.0));
    let step = bytes(&session) - before;
    assert!(step < 2_000_000, "{step}");
    assert_eq!(
        spans(&session, 2)[half - 1],
        (half as f64 + 3.0, half as f64 + 4.0, 0.0)
    );
    run(&mut session, &[delete(0.0, 4.0)]);
    // 掛かるものを割ると、数を超える。
    let error = refused(&mut session, &insert(0.5, 4.0));
    let found = MAX_PLACEMENTS + 1;
    assert_eq!(
        error,
        CommandError::from(ValueError::TooManyPlacements { found })
    );
    // 丸ごと抜いても、線は残る。
    run(&mut session, &[delete(0.0, 9_000.0)]);
    let lost = RemovedTime {
        placements: MAX_PLACEMENTS,
        points: 2 * MAX_ENVELOPE_POINTS,
        signatures: 0,
        tempos: 0,
    };
    assert_eq!(session.aftermath().removed_time, [lost]);
    assert_eq!(points(&session, 1), written("0:-1"));
}

/// 曲がった線の、ほとんど動かないところ: 端の値は丸めると同じでも、曲がりは割合どおりに分かれ、抜けばビットまで戻る。
#[test]
fn a_curve_is_cut_where_it_hardly_moves() {
    let curved = |beat: f64, value: f32, bend: f64| EnvelopePoint {
        beat,
        value: aoto_core::ParamValue::Number(value),
        shape: aoto_core::PointShape::Line(aoto_core::Bend::new(bend).unwrap()),
    };
    // 下がる線を上へ曲げると、はじめはほとんど動かない。
    let line = vec![curved(0.0, -20.0, 1.0), curved(1_000.0, -20.5, 0.0)];
    let set = Command::EnvelopeSet {
        track: 1.into(),
        scene: SONG,
        target: VOLUME.parse().unwrap(),
        points: line.clone(),
    };
    let mut session = stage();
    run(&mut session, &[set, insert(0.5, 100.0)]);
    let bend = |own: &EnvelopePoint| match own.shape {
        aoto_core::PointShape::Hold => None,
        aoto_core::PointShape::Line(own) => Some(own.get()),
    };
    let own = points(&session, 1);
    assert_eq!(
        own.iter().map(|own| own.beat).collect::<Vec<_>>(),
        [0.0, 0.5, 100.5, 1_100.0]
    );
    assert!(own[..3].iter().all(|own| own.value == line[0].value));
    assert_eq!(bend(&own[1]), None);
    let parts = bend(&own[0]).zip(bend(&own[2])).unwrap();
    assert!(
        (parts.0 - 0.000_5).abs() < 1e-15 && parts.0 + parts.1 == 1.0,
        "{parts:?}"
    );
    run(&mut session, &[delete(0.5, 100.5)]);
    assert_eq!(points(&session, 1), line);
    // 抜いても、残りは、残りのぶんだけ曲がる。値が動かないからといって、1 本につながない。
    run(&mut session, &[delete(0.25, 0.5)]);
    let own = points(&session, 1);
    assert_eq!(
        own.iter().map(|own| own.beat).collect::<Vec<_>>(),
        [0.0, 0.25, 999.75]
    );
    let parts = bend(&own[0]).zip(bend(&own[1])).unwrap();
    assert!(
        (parts.0 - 0.000_25).abs() < 1e-15 && (parts.1 - 0.999_5).abs() < 1e-15,
        "{parts:?}"
    );
}
