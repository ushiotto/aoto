//! 演奏したものを曲に並べる編集 (`Session::perform`)。

#![cfg(test)]

use aoto_core::{
    Beats, Command, CommandError, Performed, PerformedClip, PerformedStretch, Session, SongPosition,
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
    let done = session.perform(&all).expect("perform");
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
        let done = session.perform(&all).expect("perform");
        assert_eq!((done.placed, done.from_copies, done.left_out), expected);
        let there: Vec<_> = kept
            .then_some((0.0, 8.0, 0.0, "clip 2"))
            .into_iter()
            .collect();
        assert_eq!(song(&session), there);
        session.project().validate().expect("valid");
    }
}

#[test]
fn a_blip_too_short_for_the_song_leaves_its_room_empty() {
    let mut session = session();
    let all = vec![
        stretch(2.0, 2.03125, Some(clip(&session, 2, 0.0))),
        stretch(2.03125, 4.0, Some(clip(&session, 1, 0.0))),
    ];
    let all = performed(&session, all);
    let done = session.perform(&all).expect("perform");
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
    let refused = session.perform(&mixed_up).expect_err("a track twice");
    assert!(matches!(refused, CommandError::InvalidValue(_)));
    assert_eq!(session, before);
    let remove = Command::TrackRemove { track: 1.into() };
    session.dispatch(&remove).expect("remove");
    let before = session.clone();
    assert_eq!(session.perform(&all), Err(CommandError::EmptyBatch));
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
    let refused = session.perform(&fill(2_049)).expect_err("too many");
    assert!(refused.to_string().contains("4096 placements"), "{refused}");
    assert_eq!(session, before);
    let done = session.perform(&fill(2_048)).expect("just enough");
    assert_eq!(done.placed, aoto_core::MAX_PLACEMENTS);
    session.project().validate().expect("valid");
}
