//! 曲の時間を入れる・抜く (#306) の模型: 1/4 拍ずつ、曲のその拍で、どのクリップのどこが鳴り、線がどの値かを読み、編集の前と後で比べる。
//!
//! 曲には、くり返すノート、くり返す音、ワープした音を、途中から鳴るもの・分けたものも混ぜて置く。線はトラックとマスターに。
//! 拍子の変化も、ばらばらのところと、半分は、切るところにちょうど置く。

#![cfg(test)]

use aoto_core::{
    AssetSource, Bend, Command, EnvelopePoint, HostRef, Identity, LineHome, LineHomeRef,
    ParamValue, Placement, PointShape, Session, TimeSignature, Track,
};
use proptest::prelude::*;

const SONG: LineHomeRef = LineHome::Song;
const VOLUME: &str = "track_mix/volume_db";
/// 見る範囲と、入れる・抜くところ (1/4 拍)。
const LAST: u32 = 96;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn beats(quarters: u32) -> f64 {
    f64::from(quarters) / 4.0
}

fn insert(at: u32, by: u32) -> Command {
    Command::ArrangeInsertTime {
        at: beats(at).into(),
        length: beats(by),
    }
}

fn delete(from: u32, to: u32) -> Command {
    Command::ArrangeDeleteTime {
        start: beats(from).into(),
        end: beats(to).into(),
    }
}

/// ノート (2 拍)、くり返す音 (3 拍)、ワープした音 (4 拍) のトラック。
fn stage() -> Session {
    let mut session = Session::default();
    let name = |own: &str| own.to_owned();
    let source = AssetSource {
        name: name("loop.wav"),
        content: Identity::from_digest(1 << 20, [1; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 96_000,
    };
    run(
        &mut session,
        &[
            Command::TrackAdd { name: name("N") },
            Command::AudioTrackAdd { name: name("A") },
            Command::AudioTrackAdd { name: name("W") },
            Command::SceneAdd { name: name("S") },
            Command::AssetAdd {
                source: Box::new(source),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: name("notes"),
            },
        ],
    );
    for track in [2usize, 3] {
        let clip = Command::ClipSetAudio {
            track: track.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        };
        run(&mut session, &[clip]);
    }
    run(
        &mut session,
        &[
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: 2.0,
            },
            Command::ClipSetLength {
                track: 2.into(),
                scene: 1.into(),
                beats: 3.0,
            },
            Command::ClipSetWarpBars {
                track: 3.into(),
                scene: 1.into(),
                bars: 1.0,
            },
            Command::WarpMarkerAdd {
                track: 3.into(),
                scene: 1.into(),
                frame: 40_000,
                beat: Some(1.5),
            },
        ],
    );
    let own = session.project().tracks[2].clips[0].as_ref().unwrap();
    assert!(own.audio().unwrap().warp.as_ref().unwrap().enabled);
    session
}

type Laid = (usize, u32, u32, u32);
/// 始まりと、値と、曲がり。`None` なら、段。
type Point = (u32, i8, Option<f64>);

/// トラックと、始まりと、長さと、`offset`。
fn laid() -> impl Strategy<Value = Vec<Laid>> {
    prop::collection::vec((1usize..4, 0..LAST, 1u32..40, 0u32..30), 1..12)
}

fn bend() -> impl Strategy<Value = Option<f64>> {
    prop_oneof![
        3 => Just(None),
        2 => Just(Some(0.0)),
        4 => (-1.0..=1.0f64).prop_map(Some),
        1 => prop::sample::select(vec![Some(-1.0), Some(1.0)]),
    ]
}

/// 平らなところも、継ぎ目にちょうど乗る点も出る。
fn points() -> impl Strategy<Value = Vec<Point>> {
    prop::collection::btree_map(0..LAST, (-4i8..1, bend()), 1..12).prop_map(|own| {
        own.into_iter()
            .map(|(at, (db, bend))| (at, db, bend))
            .collect()
    })
}

fn line(host: HostRef, points: &[Point]) -> Command {
    let point = |(at, db, bend): &Point| EnvelopePoint {
        beat: beats(*at),
        value: ParamValue::Number(f32::from(*db) * 3.0),
        shape: bend.map_or(PointShape::Hold, |own| {
            PointShape::Line(Bend::new(own).unwrap())
        }),
    };
    Command::EnvelopeSet {
        track: host,
        scene: SONG,
        target: VOLUME.parse().unwrap(),
        points: points.iter().map(point).collect(),
    }
}

fn song(laid: &[Laid], lines: [&[Point]; 2], ranges: [(u32, u32); 2]) -> Session {
    let mut session = stage();
    for (track, start, length, offset) in laid {
        let add = Command::ArrangeAdd {
            track: (*track).into(),
            scene: 1.into(),
            start: beats(*start).into(),
            length: Some(beats(*length)),
        };
        run(&mut session, &[add]);
        let song = &session.project().tracks[*track - 1].song;
        let own = song.iter().find(|own| own.start.to_f64() == beats(*start));
        let shift = Command::ArrangeOffset {
            track: (*track).into(),
            placement: own.unwrap().clip.id.into(),
            beats: beats(*offset),
        };
        run(&mut session, &[shift]);
    }
    let range = |(start, length): (u32, u32)| (beats(start).into(), beats(start + length).into());
    let ((start, end), (from, to)) = (range(ranges[0]), range(ranges[1]));
    run(
        &mut session,
        &[
            line(1.into(), lines[0]),
            line(HostRef::Master, lines[1]),
            Command::LoopSet { start, end },
            Command::PunchSet {
                start: from,
                end: to,
            },
        ],
    );
    session
}

/// 1/4 拍の升目 1 つ: トラックごとの、鳴っているクリップの中身と、その中の位置 (周の数も落とさない)。
type Cell = Vec<Option<(String, f64)>>;

fn cell(session: &Session, quarter: u32) -> Cell {
    let at = beats(quarter);
    let sounding = |own: &&Placement| own.start.to_f64() <= at && at < own.end.to_f64();
    let of = |track: &Track| {
        let own = track.song.iter().find(sounding)?;
        let content = format!("{:?} {}", own.clip.content, own.clip.length_beats);
        Some((content, own.offset.to_f64() + at - own.start.to_f64()))
    };
    session.project().tracks.iter().map(of).collect()
}

/// 升目の真ん中での、2 本の線の値。
fn levels(session: &Session, quarter: u32) -> [f64; 2] {
    let project = session.project();
    let number = |own: &EnvelopePoint| match own.value {
        ParamValue::Number(value) => f64::from(value),
        _ => panic!("a level is a number"),
    };
    [&project.tracks[0].lines, &project.master.lines].map(|lines| {
        let (points, at) = (&lines[0].points, beats(quarter) + 0.125);
        let next = points.partition_point(|own| own.beat <= at);
        let Some(before) = next.checked_sub(1).map(|own| &points[own]) else {
            return number(&points[0]);
        };
        match points.get(next) {
            Some(after) => {
                let PointShape::Line(bend) = before.shape else {
                    return number(before);
                };
                let part = (at - before.beat) / (after.beat - before.beat);
                let (from, to) = (number(before), number(after));
                from + (to - from) * aoto_cases::bent(bend.get(), to > from, part)
            }
            None => number(before),
        }
    })
}

fn alike(before: (&Session, u32), after: (&Session, u32)) -> Result<(), TestCaseError> {
    let (own, now) = (cell(before.0, before.1), cell(after.0, after.1));
    prop_assert_eq!(own, now, "quarter {} against {}", before.1, after.1);
    let (own, now) = (governs(before.0, before.1), governs(after.0, after.1));
    prop_assert_eq!(own, now, "quarter {} against {}", before.1, after.1);
    let (own, now) = (levels(before.0, before.1), levels(after.0, after.1));
    for (own, now) in own.into_iter().zip(now) {
        prop_assert!(
            (own - now).abs() < 1e-4,
            "{own} and {now} at quarter {} against {}",
            before.1,
            after.1
        );
    }
    Ok(())
}

fn undone(session: &Session, before: &Session) -> Result<(), TestCaseError> {
    let mut session = session.clone();
    prop_assert!(session.validate_history().is_ok());
    let after = session.project().clone();
    while session.undo_depth() > before.undo_depth() {
        session.dispatch(&Command::Undo).expect("undo");
    }
    prop_assert_eq!(session.project(), before.project());
    while session.dispatch(&Command::Redo).is_ok() {}
    prop_assert_eq!(session.project(), &after);
    Ok(())
}

fn ranges() -> impl Strategy<Value = [(u32, u32); 2]> {
    [(0..LAST, 1u32..40), (0..LAST, 1u32..40)]
}

/// 拍子の変化: 位置と、拍子。
type Mark = (u32, (u8, u8));

fn signature() -> impl Strategy<Value = (u8, u8)> {
    prop::sample::select(vec![(4, 4), (3, 4), (7, 8), (5, 16), (1, 4)])
}

fn marks() -> impl Strategy<Value = Vec<Mark>> {
    prop::collection::btree_map(1..LAST, signature(), 0..5)
        .prop_map(|own| own.into_iter().collect())
}

/// `marks` と、`cut` に `here` の、拍子の変化を置いた曲。
fn signed(mut session: Session, marks: &[Mark], cut: u32, here: Option<(u8, u8)>) -> Session {
    let here = here.filter(|_| cut > 0).map(|own| (cut, own));
    for (at, (numerator, denominator)) in marks.iter().copied().chain(here) {
        let set = Command::SignatureChangeSet {
            at: beats(at).into(),
            numerator,
            denominator,
        };
        run(&mut session, &[set]);
    }
    session
}

/// その 1/4 拍の拍子。
fn governs(session: &Session, quarter: u32) -> TimeSignature {
    let project = session.project();
    let mut changes = project.fields().signatures.iter().rev();
    let own = changes.find(|own| own.at.to_f64() <= beats(quarter));
    own.map_or(project.signature_at_start(), |own| own.signature)
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 入れた時間には何もなく、手前は動かず、後ろは、同じクリップの同じところが、同じ値で鳴る。
    #[test]
    fn inserted_time_is_empty_and_everything_after_it_is_the_same(
        (laid, a, b, ranges) in (laid(), points(), points(), ranges()),
        (at, by) in (0..LAST, 1u32..40),
        (marks, here) in (marks(), prop::option::of(signature())),
    ) {
        let before = signed(song(&laid, [&a, &b], ranges), &marks, at, here);
        let mut after = before.clone();
        run(&mut after, &[insert(at, by)]);
        for quarter in 0..at {
            alike((&before, quarter), (&after, quarter))?;
        }
        for quarter in at..at + by {
            prop_assert!(cell(&after, quarter).iter().all(Option::is_none));
            prop_assert_eq!(levels(&after, quarter), levels(&after, at));
        }
        for quarter in at..LAST + 40 {
            alike((&before, quarter), (&after, quarter + by))?;
        }
        undone(&after, &before)?;
    }

    /// 抜いたところの左右は、動く前と同じ。くり返す音も、ワープした音も、右は、そこで鳴っていたはずのところから。
    #[test]
    fn both_sides_of_deleted_time_are_what_they_were(
        (laid, a, b, ranges) in (laid(), points(), points(), ranges()),
        (from, by) in (0..LAST, 1u32..40),
        (marks, here, there) in (marks(), prop::option::of(signature()), prop::option::of(signature())),
    ) {
        let before = signed(song(&laid, [&a, &b], ranges), &marks, from, here);
        let before = signed(before, &[], from + by, there);
        let mut after = before.clone();
        run(&mut after, &[delete(from, from + by)]);
        for quarter in 0..from {
            alike((&before, quarter), (&after, quarter))?;
        }
        for quarter in from..LAST + 40 {
            alike((&before, quarter + by), (&after, quarter))?;
        }
        undone(&after, &before)?;
    }

    /// 入れて、同じところを抜けば、元の曲。何度くり返しても、線の点は 1 つも増えず、ループもパンチも元のところ。
    #[test]
    fn inserting_and_deleting_again_leaves_the_song_as_it_was(
        (laid, a, b, ranges) in (laid(), points(), points(), ranges()),
        pairs in prop::collection::vec((0..LAST, 1u32..40), 1..11),
        (marks, here) in (marks(), prop::option::of(signature())),
    ) {
        let before = signed(song(&laid, [&a, &b], ranges), &marks, pairs[0].0, here);
        let mut after = before.clone();
        for (at, by) in pairs {
            run(&mut after, &[insert(at, by), delete(at, at + by)]);
        }
        let (own, now) = (before.project(), after.project());
        prop_assert_eq!(&own.tracks[0].lines, &now.tracks[0].lines);
        prop_assert_eq!(&own.master.lines, &now.master.lines);
        prop_assert_eq!(own.transport, now.transport);
        prop_assert_eq!(own.fields().signatures, now.fields().signatures);
        for quarter in 0..LAST + 40 {
            prop_assert_eq!(cell(&before, quarter), cell(&after, quarter));
        }
        undone(&after, &before)?;
    }
}

/// 切った端のフェードは 0 で、もとの端のものは、残った長さに縮む。
#[test]
fn a_cut_edge_has_no_fade() {
    let faded = || {
        let mut session = song(&[(3, 0, 32, 0)], [&[(0, 0, None)]; 2], [(0, 4); 2]);
        let fade = Command::ArrangeFade {
            track: 3.into(),
            placement: 1.into(),
            fade_in: Some(3.0),
            fade_out: Some(1.0),
        };
        run(&mut session, &[fade]);
        session
    };
    let edges = |session: &Session| -> Vec<(f64, f64)> {
        let song = session.project().tracks[2].song.iter();
        song.map(|own| (own.fade_in.to_f64(), own.fade_out.to_f64()))
            .collect()
    };
    for command in [insert(8, 4), delete(8, 12)] {
        let mut session = faded();
        run(&mut session, &[command]);
        assert_eq!(edges(&session), [(2.0, 0.0), (0.0, 1.0)]);
    }
}
