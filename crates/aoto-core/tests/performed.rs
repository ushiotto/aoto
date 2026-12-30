//! 演奏したものを曲に並べる編集 (`Session::perform`)。

#![cfg(test)]

use aoto_core::{
    Beats, Command, CommandError, Drawn, EnvelopeTarget, Host, HostRef, LineHome, MixParam,
    Performed, PerformedClip, PerformedStretch, Session, SongPosition,
};

fn beats(value: f64) -> Beats {
    Beats::from_f64(value).expect("beats")
}

/// トラック 2 本。1 本めのシーン 1 と 2 に 4 拍のクリップがあり、曲の 0 から 8 拍にシーン 1 が置いてある。
fn session() -> Session {
    let mut session = Session::default();
    let mut all = vec![];
    for name in ["A", "B"] {
        all.push(Command::SceneAdd { name: name.into() });
        all.push(Command::TrackAdd { name: name.into() });
    }
    for scene in 1..=2_usize {
        all.push(Command::ClipSet {
            track: 1.into(),
            scene: scene.into(),
            name: format!("clip {scene}"),
        });
        all.push(Command::NoteAdd {
            track: 1.into(),
            scene: scene.into(),
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        });
    }
    all.push(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: SongPosition::Beats(0.0),
        length: Some(8.0),
    });
    for command in all {
        session.dispatch(&command).expect("command");
    }
    session
}

fn clip(session: &Session, scene: usize, offset: f64) -> PerformedClip {
    let own = session.project().tracks[0].clips[scene - 1].as_ref();
    PerformedClip {
        id: own.expect("a clip").id,
        offset: beats(offset),
        kept: None,
    }
}

fn stretch(start: f64, end: f64, clip: Option<PerformedClip>) -> PerformedStretch {
    PerformedStretch {
        start: beats(start),
        end: beats(end),
        clip,
    }
}

fn performed(session: &Session, stretches: Vec<PerformedStretch>) -> Vec<Performed> {
    let track = session.project().tracks[0].id;
    vec![Performed { track, stretches }]
}

/// 始まり、終わり、`offset`、名前。
fn song(session: &Session) -> Vec<(f64, f64, f64, &str)> {
    let song = session.project().tracks[0].song.iter();
    song.map(|own| {
        let [start, end, offset] = [own.start, own.end, own.offset].map(Beats::to_f64);
        (start, end, offset, own.clip.name.as_str())
    })
    .collect()
}

#[test]
fn it_is_one_step_that_cuts_what_was_there_and_undo_brings_back_every_id() {
    let mut session = session();
    let before = session.project().clone();
    let all = vec![
        stretch(2.0, 3.0, Some(clip(&session, 2, 5.5))),
        stretch(3.0, 4.0, None),
    ];
    let all = performed(&session, all);
    let done = session.perform(&all, &[]).expect("perform");
    assert_eq!((done.placed, done.from_copies, done.left_out), (1, 0, 0));
    let expected = [
        (0.0, 2.0, 0.0, "clip 1"),
        (2.0, 3.0, 5.5, "clip 2"),
        (4.0, 8.0, 4.0, "clip 1"),
    ];
    assert_eq!(song(&session), expected);
    let after = session.project().clone();
    session.dispatch(&Command::Undo).expect("undo");
    assert_eq!(*session.project(), before);
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(*session.project(), after);
}

/// 消えたクリップは写しから。写しもなければ、置けなかったと言う。その範囲は、どちらでも空く。
#[test]
fn a_clip_that_is_gone_comes_from_its_copy() {
    for (kept, expected) in [(true, (1, 1, 0)), (false, (0, 0, 1))] {
        let mut session = session();
        let own = session.project().tracks[0].clips[1].clone();
        let mut gone = clip(&session, 2, 0.0);
        gone.kept = own.filter(|_| kept).map(Box::new);
        let remove = Command::ClipClear {
            track: 1.into(),
            scene: 2.into(),
        };
        session.dispatch(&remove).expect("clear");
        let all = performed(&session, vec![stretch(0.0, 8.0, Some(gone))]);
        let done = session.perform(&all, &[]).expect("perform");
        assert_eq!((done.placed, done.from_copies, done.left_out), expected);
        let there: Vec<_> = kept
            .then_some((0.0, 8.0, 0.0, "clip 2"))
            .into_iter()
            .collect();
        assert_eq!(song(&session), there);
        session.project().validate().expect("valid");
    }
}

/// 録っているあいだに、ほかのトラックへ動かしたクリップも、鳴ったトラックに、いまの中身で並ぶ。写しは要らない。
#[test]
fn a_clip_that_has_moved_to_another_track_is_laid_where_it_was_played() {
    let mut session = session();
    let played = clip(&session, 2, 1.0);
    let moved = [
        Command::ClipMove {
            track: 1.into(),
            scene: 2.into(),
            to_track: 2.into(),
            to_scene: 1.into(),
        },
        Command::ClipSetLength {
            track: 2.into(),
            scene: 1.into(),
            beats: 3.0,
        },
    ];
    for command in moved {
        session.dispatch(&command).expect("moved");
    }
    let all = performed(&session, vec![stretch(0.0, 8.0, Some(played))]);
    let done = session.perform(&all, &[]).expect("perform");
    assert_eq!((done.placed, done.from_copies, done.left_out), (1, 0, 0));
    assert_eq!(song(&session), [(0.0, 8.0, 1.0, "clip 2")]);
    let laid = &session.project().tracks[0].song[0].clip;
    assert_eq!(beats(laid.length_beats), beats(3.0));
    session.project().validate().expect("valid");
}

#[test]
fn a_blip_too_short_for_the_song_leaves_its_room_empty() {
    let mut session = session();
    let all = vec![
        stretch(2.0, 2.03125, Some(clip(&session, 2, 0.0))),
        stretch(2.03125, 4.0, Some(clip(&session, 1, 0.0))),
    ];
    let all = performed(&session, all);
    let done = session.perform(&all, &[]).expect("perform");
    assert_eq!((done.placed, done.left_out), (1, 1));
    let expected = [
        (0.0, 2.0, 0.0, "clip 1"),
        (2.03125, 4.0, 0.0, "clip 1"),
        (4.0, 8.0, 4.0, "clip 1"),
    ];
    assert_eq!(song(&session), expected);
}

#[test]
fn a_track_that_is_gone_is_left_out_and_nothing_to_lay_changes_nothing() {
    let mut session = session();
    let all = performed(
        &session,
        vec![stretch(0.0, 4.0, Some(clip(&session, 2, 0.0)))],
    );
    let mut mixed_up = all.clone();
    mixed_up.extend(all.clone());
    let before = session.clone();
    let refused = session.perform(&mixed_up, &[]).expect_err("a track twice");
    assert!(matches!(refused, CommandError::InvalidValue(_)));
    assert_eq!(session, before);
    let remove = Command::TrackRemove { track: 1.into() };
    session.dispatch(&remove).expect("remove");
    let before = session.clone();
    assert_eq!(session.perform(&all, &[]), Err(CommandError::EmptyBatch));
    assert_eq!(session, before);
}

/// 配置の数の上限も、ここで守る: 復旧用の記録からは、アプリの確かめを通らずに来る。2 本めで超えても、1 本めから何も変わらない。
#[test]
fn a_song_with_too_many_placements_is_refused_whole() {
    let mut session = session();
    let mix = Command::ClipCopy {
        track: 1.into(),
        scene: 1.into(),
        to_track: 2.into(),
        to_scene: 1.into(),
    };
    session.dispatch(&mix).expect("copy");
    let tracks: Vec<_> = (session.project().tracks.iter())
        .map(|own| (own.id, own.clips[0].as_ref().expect("a clip").id))
        .collect();
    let fill = |count: u32| -> Vec<Performed> {
        let one = |&(track, id)| Performed {
            track,
            stretches: (0..count)
                .map(|at| {
                    let start = f64::from(at) / 4.0;
                    let (offset, kept) = (Beats::ZERO, None);
                    stretch(
                        start,
                        start + 0.25,
                        Some(PerformedClip { id, offset, kept }),
                    )
                })
                .collect(),
        };
        tracks.iter().map(one).collect()
    };
    let before = session.clone();
    let refused = session.perform(&fill(2_049), &[]).expect_err("too many");
    assert!(refused.to_string().contains("4096 placements"), "{refused}");
    assert_eq!(session, before);
    let done = session.perform(&fill(2_048), &[]).expect("just enough");
    assert_eq!(done.placed, aoto_core::MAX_PLACEMENTS);
    session.project().validate().expect("valid");
}

const PAN: MixParam = MixParam::Pan;
const VOLUME: MixParam = MixParam::VolumeDb;

fn turn(param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param,
        value,
    }
}

fn line(track: HostRef, param: MixParam, points: &[&str]) -> Command {
    let points = points.iter().map(|own| own.parse().expect("a point"));
    Command::EnvelopeSet {
        track,
        scene: LineHome::Song,
        target: EnvelopeTarget::TrackMix { param },
        points: points.collect(),
    }
}

/// つまみの動きは、曲の線になり、置いたクリップと、触ってからのつまみの書き換えと、合わせて 1 段。はさまっていた、ほかのつまみの書き換えは残る。
/// 同じつまみをほかの人が変えていたら、クリップの線を書くとき (`draw`) と同じで、それも一緒に戻る。
#[test]
fn the_lines_the_placements_and_the_turns_are_one_step() {
    let mut session = session();
    let since = session.position();
    let before = session.project().clone();
    let master = Command::MasterSetVolume { volume_db: -6.0 };
    for (command, gesture) in [
        (turn(PAN, 0.5), Some("hand")),
        (turn(VOLUME, -3.0), None),
        (master, Some("hand")),
        // CLI か、もう 1 つの手。
        (turn(PAN, -0.5), None),
    ] {
        session
            .dispatch_with(&command, None, gesture)
            .expect("a turn");
    }
    let all = performed(
        &session,
        vec![stretch(2.0, 4.0, Some(clip(&session, 2, 0.0)))],
    );
    let lines = [
        line(1.into(), PAN, &["0:0", "1:0.5", "2:-0.5"]),
        line(Host::Master, VOLUME, &["0:0", "1:-6"]),
    ];
    let lines = lines.map(|command| Drawn { command, since });
    assert_eq!(session.perform(&all, &lines).expect("perform").placed, 1);
    let done = session.project().clone();
    done.validate().expect("valid");
    assert_eq!(
        (done.tracks[0].lines.len(), done.master.lines.len()),
        (1, 1)
    );
    assert_eq!(song(&session).len(), 3);
    session.dispatch(&Command::Undo).expect("undo");
    let mut expected = before.clone();
    expected.tracks[0].strip.volume_db = -3.0;
    assert_eq!(*session.project(), expected);
    session.dispatch(&Command::Redo).expect("redo");
    assert_eq!(*session.project(), done);
    for _ in 0..2 {
        session.dispatch(&Command::Undo).expect("undo");
    }
    assert_eq!(*session.project(), before);
}

/// 線だけでも並ぶ。曲の線でないものと、通らない線は、置くクリップごと断る。
#[test]
fn lines_alone_are_enough_and_a_wrong_one_changes_nothing() {
    let mut session = session();
    let since = session.position();
    let all = performed(
        &session,
        vec![stretch(2.0, 4.0, Some(clip(&session, 2, 0.0)))],
    );
    let in_a_clip = Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: EnvelopeTarget::TrackMix { param: PAN },
        points: vec!["0:0".parse().expect("a point")],
    };
    let before = session.project().clone();
    for wrong in [
        in_a_clip,
        turn(PAN, 0.1),
        line(1.into(), PAN, &["0:7"]),
        line(9.into(), PAN, &["0:0"]),
        line(Host::Master, PAN, &["0:0"]),
    ] {
        let good = line(1.into(), VOLUME, &["0:-1"]);
        let lines = [good, wrong].map(|command| Drawn { command, since });
        session.perform(&all, &lines).expect_err("a wrong line");
        assert_eq!(*session.project(), before);
        assert_eq!(session.position(), since);
    }
    let command = line(1.into(), PAN, &["0:0", "1:0.5"]);
    session
        .perform(&[], &[Drawn { command, since }])
        .expect("a line");
    assert_eq!(session.project().tracks[0].lines.len(), 1);
}
