//! オーディオクリップ (#45): ノートとの混ざらなさ、コマンドの検査、取り消し、アセットの使われ方。

#![cfg(test)]

use aoto_core::strategies::{any_command, audio_clips};
use aoto_core::{
    AssetSource, AudioClip, Clip, ClipParam, ClipRef, Command, CommandError, FrameSpan, Identity,
    Location, Session, TrackRef, TrackRole,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;

const TRACK: usize = 7;

fn source(frames: u64) -> AssetSource {
    AssetSource {
        name: "loop.wav".to_owned(),
        content: Identity::from_digest(1 << 20, [1; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames,
    }
}

fn track() -> TrackRef {
    TRACK.into()
}

fn slot() -> ClipRef {
    ClipRef::from(1)
}

fn create(name: Option<&str>) -> Command {
    Command::ClipSetAudio {
        track: track(),
        scene: 1.into(),
        asset: 1.into(),
        name: name.map(str::to_owned),
    }
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// デモの 6 本のあとに、オーディオトラックと、2 秒の音のクリップを足したもの。
fn with_clip() -> Session {
    let mut session = Session::demo();
    let commands = [
        Command::TempoSet { bpm: 120.0 },
        Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        },
        Command::AssetAdd {
            source: Box::new(source(96_000)),
        },
        create(None),
    ];
    run(&mut session, &commands);
    session
}

fn clip(session: &Session) -> &Clip {
    let slot = &session.project().tracks[TRACK - 1].clips[0];
    slot.as_ref().expect("clip")
}

fn audio(session: &Session) -> AudioClip {
    clip(session).audio().expect("audio").clone()
}

fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?} が何かを変えた");
    error
}

fn region(start: u64, end: u64) -> Command {
    Command::ClipSetRegion {
        track: track(),
        scene: slot(),
        start,
        end,
    }
}

fn sound(param: ClipParam, value: f32) -> Command {
    Command::ClipSetSound {
        track: track(),
        scene: slot(),
        param,
        value,
    }
}

/// ノートを編集するコマンドすべて。
fn note_edits(track: TrackRef, scene: ClipRef) -> Vec<Command> {
    let note = 1.into();
    vec![
        Command::NoteAdd {
            track,
            scene,
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        },
        Command::NoteRemove { track, scene, note },
        Command::NoteMove {
            track,
            scene,
            note,
            pitch: 60,
            start: 0.0,
        },
        Command::NoteSetLength {
            track,
            scene,
            note,
            length: 1.0,
        },
        Command::NoteSetVelocity {
            track,
            scene,
            note,
            velocity: 1,
        },
        Command::NotesClear { track, scene },
    ]
}

/// 音の鳴らし方を編集するコマンドすべて。
fn sound_edits(track: TrackRef, scene: ClipRef) -> Vec<Command> {
    vec![
        Command::ClipSetRegion {
            track,
            scene,
            start: 0,
            end: 1,
        },
        Command::ClipSetStart {
            track,
            scene,
            frame: 0,
        },
        Command::ClipSetLoop {
            track,
            scene,
            start: 0,
            end: 1,
        },
        Command::ClipSetLoopEnabled {
            track,
            scene,
            enabled: true,
        },
        Command::ClipSetSound {
            track,
            scene,
            param: ClipParam::GainDb,
            value: 0.0,
        },
    ]
}

#[test]
fn a_new_clip_plays_the_whole_sound_once_and_is_as_long_as_the_sound() {
    let session = with_clip();
    let whole = FrameSpan {
        start: 0,
        end: 96_000,
    };
    let clip = clip(&session);
    assert_eq!((clip.name.as_str(), clip.length_beats), ("loop.wav", 4.0));
    assert_eq!(clip.notes(), []);
    let audio = audio(&session);
    assert_eq!(audio.asset, session.project().assets[0].id);
    assert_eq!((audio.region, audio.loop_span), (whole, whole));
    assert_eq!((audio.start, audio.looping), (0, false));
    for param in ClipParam::ALL {
        assert_eq!(audio.get(param), param.descriptor().default);
    }
}

#[test]
fn an_audio_track_has_slots_but_no_instrument() {
    let mut session = with_clip();
    let track = &session.project().tracks[TRACK - 1];
    assert_eq!(track.role, TrackRole::Audio);
    assert_eq!(track.devices, []);
    assert_eq!(track.clips.len(), session.project().scenes.len());
    let sample = Command::TrackSetSample {
        track: TRACK.into(),
        asset: 1.into(),
    };
    let error = refused(&mut session, &sample);
    assert!(matches!(error, CommandError::NoInstrument { .. }));
    run(
        &mut session,
        &[Command::SceneAdd {
            name: "More".to_owned(),
        }],
    );
    assert_eq!(session.project().tracks[TRACK - 1].clips.len(), 7);
}

#[test]
fn notes_and_sounds_never_mix_and_a_refusal_changes_nothing() {
    let mut session = with_clip();
    for command in note_edits(track(), slot()) {
        let error = refused(&mut session, &command);
        assert!(
            matches!(error, CommandError::NotANoteClip { .. }),
            "{error}"
        );
    }
    for command in sound_edits(1.into(), slot()) {
        let error = refused(&mut session, &command);
        assert!(
            matches!(error, CommandError::NotAnAudioClip { .. }),
            "{error}"
        );
    }
    let error = refused(
        &mut session,
        &Command::ClipSet {
            track: track(),
            scene: 2.into(),
            name: "Notes".to_owned(),
        },
    );
    assert!(matches!(error, CommandError::NeedsInstrumentTrack { .. }));
    let on_notes = Command::ClipSetAudio {
        track: 2.into(),
        scene: 1.into(),
        asset: 1.into(),
        name: None,
    };
    let error = refused(&mut session, &on_notes);
    assert!(matches!(error, CommandError::NeedsAudioTrack { .. }));
    let error = refused(&mut session, &create(None));
    assert!(matches!(error, CommandError::SlotTaken { .. }));
}

#[test]
fn values_outside_the_file_or_the_table_are_refused() {
    let mut session = with_clip();
    let start = |frame| Command::ClipSetStart {
        track: track(),
        scene: slot(),
        frame,
    };
    let around = |start, end| Command::ClipSetLoop {
        track: track(),
        scene: slot(),
        start,
        end,
    };
    run(
        &mut session,
        &[region(95_999, 96_000), start(95_999), around(0, 1)],
    );
    let bad = [
        region(0, 96_001),
        region(5, 5),
        region(6, 5),
        start(96_000),
        around(0, 96_001),
        around(3, 3),
    ];
    for command in bad {
        let error = refused(&mut session, &command);
        assert!(matches!(error, CommandError::InvalidValue(_)), "{error}");
    }
    for param in ClipParam::ALL {
        let descriptor = param.descriptor();
        for value in [descriptor.min, descriptor.max] {
            run(&mut session, &[sound(param, value)]);
            assert_eq!(audio(&session).get(param), value);
        }
        for value in [descriptor.min - 1.0, descriptor.max + 1.0, f32::NAN] {
            let error = refused(&mut session, &sound(param, value));
            assert!(matches!(error, CommandError::InvalidClipParam(_)));
        }
    }
}

#[test]
fn moving_the_region_keeps_the_loop_and_the_start() {
    let mut session = with_clip();
    let before = audio(&session);
    run(&mut session, &[region(10, 20), region(0, 96_000)]);
    assert_eq!(audio(&session), before);
}

#[test]
fn an_asset_that_a_clip_plays_cannot_be_removed_until_the_clip_is_gone() {
    let mut session = with_clip();
    let remove = Command::AssetRemove { asset: 1.into() };
    let error = refused(&mut session, &remove);
    let here = Location::Slot {
        track: TRACK,
        scene: 1,
    };
    assert!(matches!(error, CommandError::AssetInUse { by, .. } if by == here));
    let clear = Command::ClipClear {
        track: track(),
        scene: slot(),
    };
    run(&mut session, &[clear, remove]);
    // 参照は消えても、取り消せば戻るので、ファイルは要る。
    assert_eq!(session.asset_contents().len(), 1);
    run(&mut session, &[Command::Undo, Command::Undo]);
    assert_eq!(audio(&session).asset, session.project().assets[0].id);
}

#[test]
fn a_shorter_replacement_keeps_the_region_as_written() {
    let mut session = with_clip();
    let before = audio(&session);
    let replace = Command::AssetReplace {
        asset: 1.into(),
        source: Box::new(source(1_000)),
    };
    run(&mut session, &[replace]);
    assert_eq!(audio(&session), before);
    let spans = audio(&session).spans(1_000).expect("sounds");
    assert_eq!(spans.region.end, 1_000);
    assert_eq!(session.project().validate(), Ok(()));
}

/// 1 回のドラッグは 1 段にまとまり、違う項目の編集とは混ざらない。
#[test]
fn a_drag_is_one_undo_step() {
    let mut session = with_clip();
    let (depth, before) = (session.undo_depth(), audio(&session));
    let mut drag = |command: Command| {
        let done = session.dispatch_with(&command, None, Some("drag"));
        done.expect("drag");
        session.undo_depth() - depth
    };
    assert_eq!(drag(region(10, 90_000)), 1);
    assert_eq!(drag(region(20, 90_000)), 1);
    assert_eq!(drag(region(30, 80_000)), 1);
    assert_eq!(drag(sound(ClipParam::Fine, 5.0)), 2);
    assert_eq!(drag(sound(ClipParam::GainDb, 5.0)), 3);
    assert_eq!(drag(sound(ClipParam::GainDb, 6.0)), 3);
    run(&mut session, &[Command::Undo, Command::Undo, Command::Undo]);
    assert_eq!(audio(&session), before);
}

/// ノートのクリップの JSON は、オーディオのクリップができる前と同じ形。2 つの中身は、同じ場所のどちらか 1 つ。
#[test]
fn the_json_of_a_clip_holds_either_notes_or_audio() {
    let session = with_clip();
    let value = |clip: &Clip| serde_json::to_value(clip).expect("json");
    let notes = value(session.project().tracks[0].clips[0].as_ref().expect("clip"));
    let sound = value(clip(&session));
    let keys = |value: &serde_json::Value| {
        let keys = value.as_object().expect("object").keys().cloned();
        keys.collect::<std::collections::BTreeSet<_>>()
    };
    let with = |own: &str| {
        let names = ["id", "length_beats", "launch", "name", own];
        names.map(str::to_owned).into()
    };
    assert_eq!(keys(&notes), with("notes"));
    assert_eq!(keys(&sound), with("audio"));
    let back: Clip = serde_json::from_value(sound).expect("back");
    assert_eq!(&back, clip(&session));
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// オーディオクリップの編集が続いても、取り消しで元に戻り、検査を通り、失敗は何も変えない。
    #[test]
    fn audio_edits_undo_validate_and_fail_cleanly(
        commands in prop::collection::vec(
            prop_oneof![6 => audio_clips(), 1 => any_command()],
            0..60,
        )
    ) {
        let mut session = with_clip();
        for command in &commands {
            let before = session.clone();
            if session.dispatch(command).is_err() {
                prop_assert_eq!(&session, &before);
            }
            prop_assert_eq!(session.project().validate(), Ok(()));
            for track in &session.project().tracks {
                for clip in track.clips.iter().flatten() {
                    prop_assert!(track.role.holds(&clip.content));
                }
            }
        }
        let after = session.project().clone();
        let mut undone = 0;
        while session.dispatch(&Command::Undo).is_ok() {
            undone += 1;
        }
        for _ in 0..undone {
            session.dispatch(&Command::Redo).expect("redo");
        }
        prop_assert_eq!(session.project(), &after);
        let json = serde_json::to_string(&session).expect("json");
        let back: Session = serde_json::from_str(&json).expect("back");
        prop_assert_eq!(back.project(), session.project());
        prop_assert_eq!(back.validate_history(), Ok(()));
    }
}

/// 録音待ちは、オーディオトラックにも入る。弾いた音の行き先になるのは、音源のあるトラックだけ。
#[test]
fn an_audio_track_can_be_armed_and_never_becomes_a_target_of_played_notes() {
    let mut session = with_clip();
    let arm = |track: usize, armed| Command::TrackSetArm {
        track: track.into(),
        armed,
    };
    run(&mut session, &[arm(TRACK, true), arm(1, true)]);
    let project = session.project();
    assert!(project.tracks[TRACK - 1].strip.armed && project.tracks[0].strip.armed);
    assert!(!project.tracks[TRACK - 1].plays_notes());
    assert!(project.tracks[0].plays_notes());
    let audio = project.tracks[TRACK - 1].id;
    run(&mut session, &[arm(TRACK, false)]);
    // 鳴っている鍵がないので、離す世代も付かない。
    assert_eq!(session.runtime().disarmed_at(audio), 0);
    run(&mut session, &[Command::Undo]);
    assert!(session.project().tracks[TRACK - 1].strip.armed);
}

/// 上限は中身で決まる: 音のクリップは 16,384 拍、ノートのクリップは 1,024 拍。長さも、線の点も、Undo も同じ。断れば、何も変わらない。
#[test]
fn how_long_a_clip_can_be_depends_on_what_it_holds() {
    let mut session = with_clip();
    let line = |track: TrackRef, scene: ClipRef, beat: f64| Command::EnvelopeSet {
        track: track.into(),
        scene: aoto_core::LineHome::Clip(scene),
        target: aoto_core::LineTarget::TrackMix {
            param: aoto_core::MixParam::Pan,
        }
        .into(),
        points: vec![aoto_core::EnvelopePoint {
            beat,
            value: aoto_core::ParamValue::Number(0.5),
            shape: aoto_core::PointShape::Hold,
        }],
    };
    for (track, scene, most) in [(1.into(), slot(), 1_024.0), (track(), slot(), 16_384.0)] {
        let length = |beats: f64| Command::ClipSetLength {
            track,
            scene,
            beats,
        };
        assert_eq!(
            refused(&mut session, &length(most + 0.5)),
            CommandError::from(aoto_core::ValueError::ClipLength { most })
        );
        assert!(matches!(
            refused(&mut session, &line(track, scene, most + 0.5)),
            CommandError::Envelope(aoto_core::EnvelopeError::OutOfTime { last, .. }) if last == most
        ));
        let before = session.project().clone();
        run(&mut session, &[length(most), line(track, scene, most)]);
        let after = session.project().clone();
        run(&mut session, &[Command::Undo, Command::Undo]);
        assert_eq!(*session.project(), before);
        run(&mut session, &[Command::Redo, Command::Redo]);
        assert_eq!(*session.project(), after);
    }
}

/// でたらめな編集が、ノートのクリップには長すぎる音のクリップと、その先の線の点まで届く。届かなければ、性質テストは長いクリップを見ていない。
#[test]
fn the_random_edits_reach_long_clips() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let edits = prop_oneof![4 => audio_clips(), 1 => aoto_core::strategies::envelopes()];
    let (mut long, mut far) = (0, 0);
    for _ in 0..4_000 {
        let command = edits.new_tree(&mut runner).expect("a command").current();
        let mut session = with_clip();
        let _ = session.dispatch(&command);
        let slot = session.project().tracks.get(TRACK - 1);
        let slot = slot.and_then(|own| own.clips.first()?.as_ref());
        long += usize::from(slot.is_some_and(|own| own.length_beats > 1_024.0));
        far += usize::from(matches!(
            &command,
            Command::EnvelopeSet { points, .. } if points.iter().any(|own| own.beat > 1_024.0)
        ));
    }
    assert!(long > 10 && far > 10, "{long} {far}");
}
