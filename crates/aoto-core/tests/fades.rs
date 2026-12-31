//! 曲の配置の両端のフェード (#305): 付けられるもの、端を切る・動かすとどうなるか、取り消し。

#![cfg(test)]

use aoto_core::{
    AssetSource, Command, CommandError, Fades, Identity, Placement, PlacementsRef, Session,
    ValueError,
};
use proptest::prelude::*;

const NOTES: usize = 1;
const LOOPS: usize = 2;
const OTHER: usize = 3;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// ノートのトラックと、オーディオのトラック 2 本。どの曲にも、2 拍のクリップが 0 拍から 8 拍まで。
fn stage() -> Session {
    let mut session = Session::default();
    let name = |own: &str| own.to_owned();
    let source = AssetSource {
        name: name("loop.wav"),
        content: Identity::from_digest(1 << 20, [1; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 48_000,
    };
    run(
        &mut session,
        &[
            Command::TrackAdd { name: name("N") },
            Command::AudioTrackAdd { name: name("A") },
            Command::AudioTrackAdd { name: name("B") },
            Command::SceneAdd { name: name("S") },
            Command::AssetAdd {
                source: Box::new(source),
            },
            Command::ClipSet {
                track: NOTES.into(),
                scene: 1.into(),
                name: name("notes"),
            },
        ],
    );
    for track in [LOOPS, OTHER] {
        let clip = Command::ClipSetAudio {
            track: track.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        };
        run(&mut session, &[clip]);
    }
    for track in [NOTES, LOOPS, OTHER] {
        let long = Command::ClipSetLength {
            track: track.into(),
            scene: 1.into(),
            beats: 2.0,
        };
        run(&mut session, &[long, add(track, 0.0, 8.0)]);
    }
    session
}

fn add(track: usize, start: f64, length: f64) -> Command {
    Command::ArrangeAdd {
        track: track.into(),
        scene: 1.into(),
        start: start.into(),
        length: Some(length),
    }
}

fn fade(track: usize, own: usize, fade_in: Option<f64>, fade_out: Option<f64>) -> Command {
    Command::ArrangeFade {
        track: track.into(),
        placement: own.into(),
        fade_in,
        fade_out,
    }
}

fn trim(own: usize, start: f64, end: f64) -> Command {
    Command::ArrangeTrim {
        track: LOOPS.into(),
        placement: own.into(),
        start: start.into(),
        end: end.into(),
    }
}

fn split(own: usize, at: f64) -> Command {
    Command::ArrangeSplit {
        track: LOOPS.into(),
        placement: own.into(),
        at: at.into(),
    }
}

/// 始まり、終わり、両端のフェード (拍)。
type Seen = (f64, f64, f64, f64);

fn seen(session: &Session, track: usize) -> Vec<Seen> {
    let song = session.project().tracks[track - 1].song.iter();
    let of = |own: &Placement| {
        let [start, end, rise, fall] =
            [own.start, own.end, own.fade_in, own.fade_out].map(aoto_core::Beats::to_f64);
        (start, end, rise, fall)
    };
    song.map(of).collect()
}

/// 始まりに 3 拍、終わりに 1 拍のフェードがある、0 拍から 8 拍まで。
fn faded() -> Session {
    let mut session = stage();
    run(&mut session, &[fade(LOOPS, 1, Some(3.0), Some(1.0))]);
    session
}

#[test]
fn a_fade_is_set_by_side_and_what_is_left_out_stays() {
    let mut session = faded();
    assert_eq!(seen(&session, LOOPS), [(0.0, 8.0, 3.0, 1.0)]);
    run(&mut session, &[fade(LOOPS, 1, None, Some(5.0))]);
    assert_eq!(seen(&session, LOOPS), [(0.0, 8.0, 3.0, 5.0)]);
    run(&mut session, &[fade(LOOPS, 1, Some(0.0), None)]);
    assert_eq!(seen(&session, LOOPS), [(0.0, 8.0, 0.0, 5.0)]);
    let own = &session.project().tracks[LOOPS - 1].song[0];
    assert_eq!(own.fades().rise, aoto_core::Beats::ZERO);
    run(&mut session, &[fade(LOOPS, 1, None, Some(0.0))]);
    let own = &session.project().tracks[LOOPS - 1].song[0];
    assert_eq!(own.fades(), Fades::default());
    // なければ、ファイルに項目も現れない。
    let json = serde_json::to_string(session.project()).expect("json");
    assert!(!json.contains("fade_in\"") && !json.contains("fade_out\""));
}

#[test]
fn what_does_not_fit_or_makes_no_sound_is_refused() {
    let mut session = faded();
    let refused = |session: &mut Session, command: &Command| {
        let before = session.clone();
        let error = session.dispatch(command).expect_err("refused");
        assert_eq!(*session, before, "{command:?}");
        error
    };
    let error = refused(&mut session, &fade(NOTES, 1, Some(1.0), None));
    assert!(matches!(error, CommandError::NotAnAudioClip { .. }));
    let error = refused(&mut session, &fade(LOOPS, 1, Some(7.5), None));
    let why = ValueError::FadesTooLong {
        rise: 7.5,
        fall: 1.0,
        length: 8.0,
    };
    assert_eq!(error, CommandError::InvalidValue(why));
    let error = refused(&mut session, &fade(LOOPS, 1, None, None));
    assert_eq!(error, CommandError::InvalidValue(ValueError::NoFadeNamed));
    for beats in [-1.0, f64::NAN, f64::INFINITY] {
        refused(&mut session, &fade(LOOPS, 1, Some(beats), None));
    }
    refused(&mut session, &fade(LOOPS, 2, Some(1.0), None));
    // ちょうど入りきるものは通る。
    run(&mut session, &[fade(LOOPS, 1, Some(7.0), None)]);
}

#[test]
fn a_cut_edge_loses_its_fade_and_the_others_shrink_to_what_is_left() {
    // (すること, 残るもの)
    let cases: [(Command, &[Seen]); 6] = [
        // フェードの外で分ける。
        (split(1, 5.0), &[(0.0, 5.0, 3.0, 0.0), (5.0, 8.0, 0.0, 1.0)]),
        // フェードの途中で分ける: 左は、左の長さまでで 1 になる。
        (split(1, 2.0), &[(0.0, 2.0, 2.0, 0.0), (2.0, 8.0, 0.0, 1.0)]),
        (split(1, 7.5), &[(0.0, 7.5, 3.0, 0.0), (7.5, 8.0, 0.0, 0.5)]),
        // 真ん中・頭・終わりを上書きする。
        (
            add(LOOPS, 4.0, 2.0),
            &[
                (0.0, 4.0, 3.0, 0.0),
                (4.0, 6.0, 0.0, 0.0),
                (6.0, 8.0, 0.0, 1.0),
            ],
        ),
        (
            add(LOOPS, 0.0, 1.0),
            &[(0.0, 1.0, 0.0, 0.0), (1.0, 8.0, 0.0, 1.0)],
        ),
        (
            add(LOOPS, 7.0, 4.0),
            &[(0.0, 7.0, 3.0, 0.0), (7.0, 11.0, 0.0, 0.0)],
        ),
    ];
    for (command, left) in cases {
        let mut session = faded();
        let before = session.project().clone();
        run(&mut session, std::slice::from_ref(&command));
        assert_eq!(seen(&session, LOOPS), left, "{command:?}");
        run(&mut session, &[Command::Undo]);
        assert_eq!(*session.project(), before, "{command:?}");
    }
}

#[test]
fn a_fade_goes_with_its_edge_and_both_shrink_alike_when_they_do_not_fit() {
    for (start, end, left) in [
        (1.0, 6.0, (1.0, 6.0, 3.0, 1.0)),
        (0.0, 20.0, (0.0, 20.0, 3.0, 1.0)),
        (4.0, 8.0, (4.0, 8.0, 3.0, 1.0)),
        (4.0, 6.0, (4.0, 6.0, 1.5, 0.5)),
    ] {
        let mut session = faded();
        let before = session.project().clone();
        run(&mut session, &[trim(1, start, end)]);
        assert_eq!(seen(&session, LOOPS), [left]);
        run(&mut session, &[Command::Undo]);
        assert_eq!(*session.project(), before);
    }
}

#[test]
fn moves_and_copies_keep_their_fades() {
    let mut session = faded();
    let clip = session.project().tracks[LOOPS - 1].song[0].clip.id;
    let own = PlacementsRef::These(vec![clip]);
    run(
        &mut session,
        &[
            Command::ArrangeDuplicate {
                track: LOOPS.into(),
                placement: 1.into(),
                at: None,
            },
            Command::PlacementsCopy {
                placements: own,
                beats: 16.0,
                tracks: 1,
            },
            Command::ArrangeMove {
                track: LOOPS.into(),
                placement: 1.into(),
                start: 30.0.into(),
                to_track: Some(OTHER.into()),
            },
            Command::ArrangeOffset {
                track: LOOPS.into(),
                placement: 1.into(),
                beats: 1.0,
            },
            Command::TrackDuplicate {
                track: LOOPS.into(),
            },
        ],
    );
    let kept = |start: f64| (start, start + 8.0, 3.0, 1.0);
    assert_eq!(seen(&session, LOOPS), [kept(8.0)]);
    // 複製したトラックは、すぐ後ろに入る。
    assert_eq!(seen(&session, LOOPS + 1), [kept(8.0)]);
    let other = seen(&session, OTHER + 1);
    assert_eq!(other, [(0.0, 8.0, 0.0, 0.0), kept(16.0), kept(30.0)]);
}

/// 同じ合言葉の続きは、1 段になる。段は、中身を持たない。
#[test]
fn one_drag_of_a_fade_is_one_step() {
    let mut session = stage();
    let before = session.project().clone();
    let depth = session.undo_depth();
    for beats in [0.5, 1.0, 2.5] {
        let command = fade(LOOPS, 1, Some(beats), None);
        let done = session.dispatch_with(&command, None, Some("corner"));
        done.expect("a fade");
    }
    assert_eq!(session.undo_depth(), depth + 1);
    run(&mut session, &[Command::Undo]);
    assert_eq!(*session.project(), before);
    run(&mut session, &[Command::Redo]);
    assert_eq!(seen(&session, LOOPS), [(0.0, 8.0, 2.5, 0.0)]);
}

fn edit() -> impl Strategy<Value = Command> {
    let on = || LOOPS..=OTHER;
    let which = || 1usize..5;
    let beat = || (0u32..200).prop_map(|step| f64::from(step) / 7.0);
    let length = || (1u32..60).prop_map(|step| f64::from(step) / 7.0);
    let long = || prop::option::weighted(0.7, (0u32..40).prop_map(|step| f64::from(step) / 7.0));
    prop_oneof![
        6 => (NOTES..=OTHER, which(), long(), long())
            .prop_map(|(track, own, rise, fall)| fade(track, own, rise, fall)),
        2 => (on(), beat(), length()).prop_map(|(track, at, long)| add(track, at, long)),
        2 => (which(), beat(), length()).prop_map(|(own, at, long)| trim(own, at, at + long)),
        2 => (which(), beat()).prop_map(|(own, at)| split(own, at)),
        1 => (on(), which(), beat(), on()).prop_map(|(track, own, start, to)| Command::ArrangeMove {
            track: track.into(),
            placement: own.into(),
            start: start.into(),
            to_track: Some(to.into()),
        }),
        1 => (on(), which(), prop::option::of(beat())).prop_map(|(track, own, at)| Command::ArrangeDuplicate {
            track: track.into(),
            placement: own.into(),
            at: at.map(Into::into),
        }),
        1 => (0u32..40, any::<bool>()).prop_map(|(step, copies)| {
            let (placements, beats, tracks) = (PlacementsRef::All, f64::from(step) / 7.0, 0);
            if copies {
                Command::PlacementsCopy { placements, beats, tracks }
            } else {
                Command::PlacementsMove { placements, beats, tracks }
            }
        }),
        1 => Just(Command::Undo),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どう直しても、2 つのフェードは配置の中に収まり、音のない配置には付かない。フェードは、頼まれたか、もとからある長さまで。Undo と
    /// Redo は、同じ状態を戻る。書いて読んでも同じ。
    #[test]
    fn fades_always_fit_and_every_step_comes_back(edits in prop::collection::vec(edit(), 1..30)) {
        let mut session = stage();
        let mut most = 0.0_f64;
        let mut states = vec![session.project().clone()];
        for command in &edits {
            if let Command::ArrangeFade { fade_in, fade_out, .. } = command {
                most = most.max(fade_in.unwrap_or(0.0)).max(fade_out.unwrap_or(0.0));
            }
            let depth = session.undo_depth();
            let _ = session.dispatch(command);
            for track in &session.project().tracks {
                for own in &track.song {
                    let Fades { rise, fall } = own.fades();
                    prop_assert!(rise.saturating_add(fall) <= own.length());
                    prop_assert!(own.clip.audio().is_some() || own.fades().is_none());
                    prop_assert!(rise.max(fall).to_f64() <= most + 1e-6);
                }
            }
            if session.undo_depth() > depth {
                states.push(session.project().clone());
            } else if session.undo_depth() < depth {
                states.pop();
            }
        }
        let json = serde_json::to_string(&session).expect("json");
        let read: Session = serde_json::from_str(&json).expect("read");
        prop_assert_eq!(&read, &session);
        for state in states.iter().rev().skip(1) {
            session.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(session.project(), state);
        }
        for state in states.iter().skip(1) {
            session.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(session.project(), state);
        }
    }
}
