//! 曲の配置 (#49): 重なり、位相、ID、上限、中身の編集、取り消し。
//!
//! 正しい答えは、`aoto-core` の計算を呼ばない小さな模型 ([`World`]) が、1 tick ずつ (狭い範囲を総当たりで) 決める。

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};

use aoto_core::strategies::{any_command, arrangement, edit};
use aoto_core::{
    AssetSource, Clip, ClipId, ClipRef, Command, CommandError, EnvelopePoint, Identity, LaunchMode,
    ParamId, ParamValue, Placement, PlacementRef, PlacementsRef, PointShape, Project, Ref, Session,
    SongPosition, MAX_PLACEMENTS, TICKS_PER_BEAT,
};
use proptest::prelude::*;

const MIN: u64 = TICKS_PER_BEAT / 16;

fn name(name: &str) -> String {
    name.to_owned()
}

fn at(ticks: u64) -> SongPosition {
    SongPosition::Beats(ticks as f64 / TICKS_PER_BEAT as f64)
}

fn note(scene: impl Into<ClipRef>, start: f64) -> Command {
    Command::NoteAdd {
        track: 1.into(),
        scene: scene.into(),
        pitch: 60,
        start,
        length: 0.5,
        velocity: 90,
    }
}

fn point(beat: f64, value: f32) -> EnvelopePoint {
    EnvelopePoint {
        beat,
        value: ParamValue::Number(value),
        shape: PointShape::Linear,
    }
}

fn length(scene: impl Into<ClipRef>, beats: f64) -> Command {
    Command::ClipSetLength {
        track: 1.into(),
        scene: scene.into(),
        beats,
    }
}

/// トラック 1 と 2 は音源、3 はオーディオ、4 はリターン。1 の 1 行めに、ノート 2 つと線 1 本で 4 拍のクリップ。3 の 1 行めに音。
fn stage() -> Session {
    let mut session = Session::default();
    let commands = [
        Command::TrackAdd { name: name("A") },
        Command::TrackAdd { name: name("B") },
        Command::AudioTrackAdd { name: name("C") },
        Command::ReturnAdd { name: name("R") },
        Command::SceneAdd { name: name("S") },
        Command::SceneAdd { name: name("S") },
        Command::AssetAdd {
            source: Box::new(AssetSource {
                name: name("loop.wav"),
                content: Identity::from_digest(1 << 20, [1; 32]),
                channels: 1,
                sample_rate: 48_000,
                frames: 96_000,
            }),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: name("riff"),
        },
        note(1, 0.0),
        note(1, 1.0),
        Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: "track_mix/pan".parse().expect("target"),
            points: vec![point(0.0, -1.0), point(2.0, 1.0)],
        },
        Command::ClipSetLaunchMode {
            track: 1.into(),
            scene: 1.into(),
            mode: LaunchMode::Toggle,
        },
        Command::ClipSetAudio {
            track: 3.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
    ];
    run(&mut session, &commands);
    session
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn add(track: usize, start: f64, length: impl Into<Option<f64>>) -> Command {
    Command::ArrangeAdd {
        track: track.into(),
        scene: 1.into(),
        start: start.into(),
        length: length.into(),
    }
}

fn shift(placement: impl Into<PlacementRef>, start: f64, to: Option<usize>) -> Command {
    Command::ArrangeMove {
        track: 1.into(),
        placement: placement.into(),
        start: start.into(),
        to_track: to.map(Into::into),
    }
}

fn trim(placement: usize, start: f64, end: f64) -> Command {
    Command::ArrangeTrim {
        track: 1.into(),
        placement: placement.into(),
        start: start.into(),
        end: end.into(),
    }
}

fn split(placement: usize, at: f64) -> Command {
    Command::ArrangeSplit {
        track: 1.into(),
        placement: placement.into(),
        at: at.into(),
    }
}

fn again(placement: usize, at: impl Into<Option<f64>>) -> Command {
    Command::ArrangeDuplicate {
        track: 1.into(),
        placement: placement.into(),
        at: at.into().map(Into::into),
    }
}

fn offset(placement: usize, beats: f64) -> Command {
    Command::ArrangeOffset {
        track: 1.into(),
        placement: placement.into(),
        beats,
    }
}

fn scene(row: usize, start: f64, length: impl Into<Option<f64>>, rests: bool) -> Command {
    Command::ArrangeScene {
        scene: row.into(),
        start: start.into(),
        length: length.into(),
        rests,
    }
}

fn song(session: &Session) -> &[Placement] {
    &session.project().tracks[0].song
}

/// 始まり・終わり・`offset` (拍)。
fn spans(session: &Session) -> Vec<(f64, f64, f64)> {
    spans_of(session, 1)
}

fn spans_of(session: &Session, track: usize) -> Vec<(f64, f64, f64)> {
    let beats = |own: &Placement| (own.start.to_f64(), own.end.to_f64(), own.offset.to_f64());
    let track = &session.project().tracks[track - 1];
    track.song.iter().map(beats).collect()
}

fn refused(session: &mut Session, command: &Command) -> CommandError {
    let before = session.clone();
    let json = serde_json::to_string(&before).expect("json");
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?} が何かを変えた");
    // 次に配る ID も。
    assert_eq!(serde_json::to_string(session).expect("json"), json);
    error
}

fn ids(clip: &Clip) -> BTreeSet<u64> {
    let notes = clip.notes().iter().map(|own| own.id.get());
    notes.chain([clip.id.get()]).collect()
}

/// 全部を取り消して、やり直す。どの段でも、同じところを通る。
fn there_and_back(session: &mut Session) {
    let mut states = vec![session.project().clone()];
    while session.dispatch(&Command::Undo).is_ok() {
        states.push(session.project().clone());
    }
    assert_eq!(session.undo_depth(), 0, "取り消せない段がある");
    for expected in states.iter().rev().skip(1) {
        session.dispatch(&Command::Redo).expect("redo");
        assert_eq!(session.project(), expected);
    }
    assert!(session.dispatch(&Command::Redo).is_err());
}

#[test]
fn a_placement_is_a_copy_with_its_own_ids_and_no_launch_settings() {
    let mut session = stage();
    run(&mut session, &[add(1, 2.0, None), add(1, 10.0, 9.5)]);
    assert_eq!(spans(&session), [(2.0, 6.0, 0.0), (10.0, 19.5, 0.0)]);
    let track = &session.project().tracks[0];
    let slot = track.clips[0].as_ref().expect("slot");
    let mut seen = ids(slot);
    assert_eq!(seen.len(), 3);
    for own in &track.song {
        assert_eq!(
            (own.clip.name.as_str(), own.clip.notes().len(), own.stem),
            ("riff", 2, None)
        );
        assert_eq!(own.clip.envelopes, slot.envelopes);
        assert_eq!(own.clip.launch, aoto_core::ClipLaunchSettings::default());
        let own = ids(&own.clip);
        assert!(seen.is_disjoint(&own));
        seen.extend(own);
    }
    // 片方を直しても、もう片方もスロットも変わらない。
    let first = track.song[0].clip.id;
    let (before, slot) = (track.song[1].clone(), slot.clone());
    run(&mut session, &[note(first, 3.0)]);
    let track = &session.project().tracks[0];
    assert_eq!(track.song[0].clip.notes().len(), 3);
    assert_eq!(
        (&track.song[1], track.clips[0].as_ref()),
        (&before, Some(&slot))
    );
    there_and_back(&mut session);
}

#[test]
fn what_lies_under_a_placement_is_cut_split_or_covered() {
    // 右の端を切る、左の端を切る、覆う、真ん中を割る。
    for (start, length, expected) in [
        (6.0, 4.0, vec![(0.0, 6.0, 0.0), (6.0, 10.0, 0.0)]),
        (-1.0, 0.0, vec![(0.0, 8.0, 0.0)]),
        (0.0, 8.0, vec![(0.0, 8.0, 0.0)]),
        (0.0, 3.0, vec![(0.0, 3.0, 0.0), (3.0, 8.0, 3.0)]),
        (
            3.0,
            2.0,
            vec![(0.0, 3.0, 0.0), (3.0, 5.0, 0.0), (5.0, 8.0, 5.0)],
        ),
        // 1/16 拍より短い残りは、消える。
        (0.05, 7.9, vec![(0.05, 7.95, 0.0)]),
        // ちょうど接していれば、切らない。
        (8.0, 1.0, vec![(0.0, 8.0, 0.0), (8.0, 9.0, 0.0)]),
    ] {
        let mut session = stage();
        run(&mut session, &[add(1, 0.0, 8.0)]);
        if start >= 0.0 {
            run(&mut session, &[add(1, start, length)]);
        }
        let near = |a: &[(f64, f64, f64)], b: &[(f64, f64, f64)]| {
            let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| close(a.0, b.0) && close(a.1, b.1) && close(a.2, b.2))
        };
        let found = spans(&session);
        assert!(near(&found, &expected), "{start} {length}: {found:?}");
        there_and_back(&mut session);
    }
}

/// 残りが 1 つなら ID はそのまま。2 つなら、左がもとの ID で、右が新しい ID。株は、2 つに分かれたときだけ付き、受け継がれる。
#[test]
fn the_left_part_keeps_its_ids_and_both_parts_share_a_stem() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 16.0)]);
    let whole = song(&session)[0].clone();
    run(&mut session, &[trim(1, 1.0, 16.0)]);
    assert_eq!(
        (&song(&session)[0].clip, song(&session)[0].stem),
        (&whole.clip, None)
    );
    run(&mut session, &[split(1, 8.0)]);
    let [left, right] = song(&session) else {
        panic!("2 つ");
    };
    assert_eq!(left.clip, whole.clip);
    assert!(ids(&right.clip).is_disjoint(&ids(&whole.clip)));
    assert_eq!(
        (left.stem, right.stem),
        (Some(whole.clip.id), Some(whole.clip.id))
    );
    // 位相は続いている。
    assert_eq!(left.end, right.start);
    assert_eq!(
        right.offset.ticks() - left.offset.ticks(),
        right.start.ticks() - left.start.ticks()
    );
    // 真ん中の上書きでも同じ株が付き、写しをさらに分けても、株は最初のクリップのまま。
    run(&mut session, &[add(1, 10.0, 2.0)]);
    let stems: Vec<_> = song(&session).iter().map(|own| own.stem).collect();
    let stem = Some(whole.clip.id);
    assert_eq!(stems, [stem, stem, None, stem]);
    // 左を消しても、株は残る。
    run(
        &mut session,
        &[Command::ArrangeRemove {
            track: 1.into(),
            placement: whole.clip.id.into(),
        }],
    );
    assert_eq!(song(&session)[0].stem, stem);
    there_and_back(&mut session);
}

/// 左へ延ばして `offset` が足りなければ、周を足す。周回の数は、分けても落ちない。
#[test]
fn the_offset_keeps_the_phase_and_counts_the_laps() {
    let mut session = stage();
    run(&mut session, &[add(1, 10.0, 20.0), split(1, 25.0)]);
    assert_eq!(spans(&session)[1], (25.0, 30.0, 15.0));
    // 右を 3 拍左へ。隣は切られる。
    run(&mut session, &[trim(2, 22.0, 30.0)]);
    assert_eq!(spans(&session), [(10.0, 22.0, 0.0), (22.0, 30.0, 12.0)]);
    // 頭より 1 拍前: 4 拍のクリップの、前の周の 3 拍め。
    run(&mut session, &[trim(1, 9.0, 22.0)]);
    assert_eq!(spans(&session)[0], (9.0, 22.0, 3.0));
    // 9 拍前は、3 周ぶん。
    run(&mut session, &[trim(1, 0.0, 22.0)]);
    assert_eq!(spans(&session)[0], (0.0, 22.0, 2.0));
    there_and_back(&mut session);
}

#[test]
fn a_placement_moves_between_tracks_of_the_same_kind_and_leaves_lines_behind() {
    let mut session = stage();
    run(
        &mut session,
        &[
            Command::EnvelopeSet {
                track: 1.into(),
                scene: 1.into(),
                target: aoto_core::EnvelopeTarget::DeviceParam {
                    device: 5.into(),
                    param: ParamId::GainDb,
                },
                points: vec![point(0.0, -6.0)],
            },
            add(1, 0.0, 8.0),
            add(1, 20.0, None),
            Command::ClipSet {
                track: 2.into(),
                scene: 1.into(),
                name: name("other"),
            },
            add(2, 0.0, 10.0),
        ],
    );
    let moved = song(&session)[0].clip.clone();
    run(&mut session, &[shift(1, 1.0, Some(2))]);
    let dropped: Vec<_> = session
        .aftermath()
        .dropped_envelopes
        .iter()
        .map(|own| own.clip)
        .collect();
    assert_eq!(dropped, [moved.id]);
    assert_eq!(spans(&session), [(20.0, 24.0, 0.0)]);
    let there = &session.project().tracks[1].song;
    let here = there
        .iter()
        .map(|own| (own.start.to_f64(), own.end.to_f64()));
    assert_eq!(
        here.collect::<Vec<_>>(),
        [(0.0, 1.0), (1.0, 9.0), (9.0, 10.0)]
    );
    let own = &there[1].clip;
    // 同じクリップが動く: ID はそのまま。
    assert_eq!((own.id, own.notes()), (moved.id, moved.notes()));
    assert_eq!((moved.envelopes.len(), own.envelopes.len()), (2, 1));
    let audio = refused(&mut session, &shift(1, 1.0, Some(3)));
    assert_eq!(
        audio,
        CommandError::NeedsInstrumentTrack { track: 3.into() }
    );
    refused(&mut session, &shift(1, 1.0, Some(4)));
    refused(&mut session, &shift(2, 1.0, None));
    // 自分がいた場所に重ねて動かしても、自分を切らない。
    run(&mut session, &[shift(1, 21.0, None)]);
    assert_eq!(spans(&session), [(21.0, 25.0, 0.0)]);
    there_and_back(&mut session);
}

#[test]
fn what_does_not_fit_on_the_song_is_refused() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 8.0)]);
    for bad in [
        add(1, 0.0, 0.0),
        add(1, 0.0, 0.0624),
        add(1, 0.0, -1.0),
        add(1, 0.0, f64::NAN),
        add(1, -1.0, 4.0),
        add(1, 999_999.0, 2.0),
        add(2, 0.0, 4.0),
        add(4, 0.0, 4.0),
        trim(1, 4.0, 4.0),
        trim(1, 5.0, 4.0),
        trim(1, 4.0, 4.05),
        split(1, 0.0),
        split(1, 8.0),
        split(1, 9.0),
        split(1, 0.05),
        split(1, 7.95),
        split(0, 4.0),
        split(2, 4.0),
        shift(1, 999_999.0, None),
    ] {
        refused(&mut session, &bad);
    }
    run(&mut session, &[add(1, 0.0, 0.0625), add(1, 999_996.0, 4.0)]);
}

/// 曲の上のクリップは、中身なら `clip:<id>` で直せて、起動と、スロットの間の移動はできない。
#[test]
fn a_clip_in_the_song_is_edited_by_its_id_but_never_launched() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 8.0), add(3, 0.0, 8.0)]);
    let slot = session.project().tracks[0].clips[0].clone();
    let (track, scene) = (1.into(), ClipRef::from(song(&session)[0].clip.id));
    let target = || "track_mix/pan".parse().expect("target");
    run(
        &mut session,
        &[
            note(scene, 3.0),
            Command::NoteMove {
                track,
                scene,
                note: 3.into(),
                pitch: 40,
                start: 2.5,
            },
            Command::NoteSetVelocity {
                track,
                scene,
                note: 1.into(),
                velocity: 1,
            },
            Command::NoteRemove {
                track,
                scene,
                note: 2.into(),
            },
            Command::EnvelopeSetPoint {
                track: track.into(),
                scene: scene.into(),
                target: target(),
                point: point(1.0, 0.0),
            },
            length(scene, 1.0),
        ],
    );
    let own = &song(&session)[0];
    assert_eq!((own.clip.notes().len(), own.clip.length_beats), (1, 1.0));
    assert_eq!(own.clip.envelopes[0].points.len(), 3);
    assert_eq!((own.end.to_f64(), own.offset.to_f64()), (8.0, 0.0));
    run(&mut session, &[Command::NotesClear { track, scene }]);
    assert_eq!(song(&session)[0].clip.notes(), []);
    assert_eq!(song(&session)[0].clip.envelopes[0].points.len(), 3);
    let sound = ClipRef::from(session.project().tracks[2].song[0].clip.id);
    run(
        &mut session,
        &[Command::ClipSetSound {
            track: 3.into(),
            scene: sound,
            param: aoto_core::ClipParam::GainDb,
            value: -6.0,
        }],
    );
    assert_eq!(session.project().tracks[0].clips[0], slot);
    let quiet = session.project().tracks[2].song[0]
        .clip
        .audio()
        .expect("audio");
    assert!((quiet.gain_db + 6.0).abs() < 1e-6);
    for bad in [
        Command::ClipClear { track, scene },
        Command::ClipDuplicate { track, scene },
        Command::ClipMove {
            track,
            scene,
            to_track: track,
            to_scene: 2.into(),
        },
        Command::ClipCopy {
            track,
            scene,
            to_track: track,
            to_scene: 2.into(),
        },
        Command::ClipLaunch { track, scene },
        Command::ClipClearFollow { track, scene },
        Command::ClipSetLaunchMode {
            track,
            scene,
            mode: LaunchMode::Toggle,
        },
        Command::ArrangeAdd {
            track,
            scene,
            start: 20.0.into(),
            length: None,
        },
    ] {
        let error = refused(&mut session, &bad);
        assert!(
            matches!(error, CommandError::InTheSong { .. }),
            "{bad:?}: {error}"
        );
    }
    there_and_back(&mut session);
}

/// 同じ合言葉でも、宛先のクリップが違えば、1 段にまとまらない。
#[test]
fn a_gesture_does_not_join_edits_of_the_two_parts() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 8.0), split(1, 4.0)]);
    let depth = session.undo_depth();
    let [left, right] = [0, 1].map(|index| song(&session)[index].clip.id);
    for (clip, beats) in [
        (left, 3.0),
        (left, 2.5),
        (right, 3.0),
        (right, 2.0),
        (left, 2.0),
    ] {
        session
            .dispatch_with(&length(clip, beats), None, Some("drag"))
            .expect("edit");
    }
    assert_eq!(session.undo_depth(), depth + 3);
    run(&mut session, &[Command::Undo, Command::Undo]);
    let lengths: Vec<_> = song(&session)
        .iter()
        .map(|own| own.clip.length_beats)
        .collect();
    assert_eq!(lengths, [2.5, 4.0]);
}

/// 曲だけが使う音も、線の先も、スロットのものと同じに扱う。
#[test]
fn the_song_holds_its_sounds_and_its_lines() {
    let mut session = stage();
    run(
        &mut session,
        &[
            add(3, 4.0, None),
            Command::ClipClear {
                track: 3.into(),
                scene: 1.into(),
            },
        ],
    );
    let track = &session.project().tracks[2];
    assert_eq!(track.sounds().count(), 1);
    let error = refused(&mut session, &Command::AssetRemove { asset: 1.into() });
    assert!(
        error.to_string().contains("track 3 / placement 1"),
        "{error}"
    );
    let shorter = length_of_audio(&session, 0.5);
    run(&mut session, &[shorter]);
    let cut = aoto_core::cut_clips(session.project());
    assert_eq!(cut.len(), 1);
    run(
        &mut session,
        &[
            Command::ArrangeRemove {
                track: 3.into(),
                placement: 1.into(),
            },
            Command::AssetRemove { asset: 1.into() },
        ],
    );
    // デバイスを抜くと、曲の上の線も消える。取り消せば戻る。
    let target = aoto_core::EnvelopeTarget::DeviceParam {
        device: 5.into(),
        param: ParamId::GainDb,
    };
    run(
        &mut session,
        &[
            Command::EnvelopeSet {
                track: 1.into(),
                scene: 1.into(),
                target,
                points: vec![point(0.0, -6.0)],
            },
            add(1, 0.0, None),
            Command::DeviceRemove {
                track: 1.into(),
                device: 5.into(),
            },
        ],
    );
    assert_eq!(song(&session)[0].clip.envelopes.len(), 1);
    there_and_back(&mut session);
}

fn length_of_audio(session: &Session, beats: f64) -> Command {
    Command::ClipSetLength {
        track: 3.into(),
        scene: session.project().tracks[2].song[0].clip.id.into(),
        beats,
    }
}

/// 写しは、長さと `offset` を受け継ぎ、ID は新しく、株は継がない。もとの中に置けば、もとも切る。
#[test]
fn a_duplicate_goes_right_behind_or_where_it_is_told() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 8.0), split(1, 3.0)]);
    run(&mut session, &[again(2, None)]);
    assert_eq!(
        spans(&session),
        [(0.0, 3.0, 0.0), (3.0, 8.0, 3.0), (8.0, 13.0, 3.0)]
    );
    let [_, from, copy] = song(&session) else {
        panic!("3 つ");
    };
    assert!(from.stem.is_some());
    assert_eq!(copy.stem, None);
    assert!(ids(&copy.clip).is_disjoint(&ids(&from.clip)));
    assert_eq!(copy.clip.envelopes, from.clip.envelopes);
    assert_eq!(copy.clip.notes().len(), from.clip.notes().len());
    // もとの真ん中へ: もとは、そこで終わる。隣も切られる。
    run(&mut session, &[again(2, 5.0)]);
    assert_eq!(
        spans(&session),
        [
            (0.0, 3.0, 0.0),
            (3.0, 5.0, 3.0),
            (5.0, 10.0, 3.0),
            (10.0, 13.0, 5.0)
        ]
    );
    refused(&mut session, &again(9, None));
    refused(&mut session, &again(1, 999_998.0));
    run(&mut session, &[add(1, 999_990.0, 10.0)]);
    refused(&mut session, &again(5, None));
    there_and_back(&mut session);
}

/// `offset` は、足すのではなく、その値になる。ほかは何も変わらない。
#[test]
fn an_offset_is_set_not_added() {
    let mut session = stage();
    run(&mut session, &[add(1, 2.0, 8.0), split(1, 5.0)]);
    let before = song(&session).to_vec();
    run(&mut session, &[offset(2, 1.5), offset(2, 1.5)]);
    assert_eq!(spans(&session), [(2.0, 5.0, 0.0), (5.0, 10.0, 1.5)]);
    assert_eq!(song(&session)[0], before[0]);
    let own = &song(&session)[1];
    assert_eq!((&own.clip, own.stem), (&before[1].clip, before[1].stem));
    run(&mut session, &[offset(2, 0.0), offset(2, 1e8)]);
    let far = refused(&mut session, &offset(2, 1e8 + 1.0)).to_string();
    assert!(
        far.starts_with("invalid value: a placement can start at most"),
        "{far}"
    );
    for bad in [offset(2, -0.5), offset(2, f64::NAN), offset(3, 0.0)] {
        refused(&mut session, &bad);
    }
    there_and_back(&mut session);
}

/// 行の全部が、同じ長さで並ぶ。長さを省くと、いちばん長いクリップを、いまの拍子の小節に切り上げる。
#[test]
fn a_scene_is_laid_with_one_length_for_every_track() {
    let mut session = stage();
    // 1 の 4 拍と、3 の 2 拍 (1 秒の音)。4/4 の 1 小節に、ちょうど収まる。
    run(
        &mut session,
        &[length_in(3, 1.5), scene(1, 0.0, None, false)],
    );
    assert_eq!(spans_of(&session, 1), [(0.0, 4.0, 0.0)]);
    assert_eq!(spans_of(&session, 3), [(0.0, 4.0, 0.0)]);
    let empty = [2, 4].map(|track| spans_of(&session, track).len());
    assert_eq!(empty, [0, 0]);
    assert_eq!(
        song(&session)[0].clip.launch,
        aoto_core::ClipLaunchSettings::default()
    );
    // 7/8 は 3.5 拍: 4 拍には 2 小節いる。
    run(
        &mut session,
        &[
            Command::TimeSignatureSet {
                numerator: 7,
                denominator: 8,
            },
            scene(1, 4.0, None, false),
        ],
    );
    assert_eq!(spans_of(&session, 1)[1], (4.0, 11.0, 0.0));
    assert_eq!(spans_of(&session, 3)[1], (4.0, 11.0, 0.0));
    // 長さを書けば、そのまま。長いクリップは途中まで。
    run(&mut session, &[scene(1, 11.0, 2.25, false)]);
    assert_eq!(spans_of(&session, 1)[2], (11.0, 13.25, 0.0));
    let depth = session.undo_depth();
    run(&mut session, &[scene(1, 1.0, 1.0, false)]);
    assert_eq!(session.undo_depth(), depth + 1);
    assert_eq!(spans_of(&session, 3).len(), 5);
    for bad in [
        scene(1, 0.0, 0.05, false),
        scene(1, 0.0, -1.0, true),
        scene(1, 999_999.0, None, true),
        scene(9, 0.0, 4.0, true),
    ] {
        refused(&mut session, &bad);
    }
    there_and_back(&mut session);
}

fn length_in(track: usize, beats: f64) -> Command {
    Command::ClipSetLength {
        track: track.into(),
        scene: 1.into(),
        beats,
    }
}

/// 空のスロットのトラックは、`rests` のときだけ空ける。クリップのない行は、長さと `rests` の両方で、休みとして置ける。
#[test]
fn rests_clear_the_tracks_without_a_clip() {
    let mut session = stage();
    let other = Command::ClipSet {
        track: 2.into(),
        scene: 2.into(),
        name: name("other"),
    };
    let long = Command::ArrangeAdd {
        track: 2.into(),
        scene: 2.into(),
        start: 0.0.into(),
        length: Some(16.0),
    };
    run(&mut session, &[other, long, add(3, 0.0, 16.0)]);
    run(&mut session, &[scene(1, 4.0, None, false)]);
    assert_eq!(spans_of(&session, 2), [(0.0, 16.0, 0.0)]);
    run(&mut session, &[Command::Undo, scene(1, 4.0, None, true)]);
    assert_eq!(spans_of(&session, 2), [(0.0, 4.0, 0.0), (8.0, 16.0, 8.0)]);
    let parts = &session.project().tracks[1].song;
    assert!(parts[0].stem.is_some() && parts[0].stem == parts[1].stem);
    assert_eq!(spans_of(&session, 1), [(4.0, 8.0, 0.0)]);
    // 3 行めを足して、空のまま使う。
    run(
        &mut session,
        &[Command::SceneAdd {
            name: name("break"),
        }],
    );
    for bad in [
        scene(3, 6.0, None, false),
        scene(3, 6.0, 4.0, false),
        scene(3, 6.0, None, true),
    ] {
        let error = refused(&mut session, &bad).to_string();
        assert!(
            error.contains("--length") && error.contains("--rests"),
            "{error}"
        );
    }
    refused(&mut session, &scene(3, 6.0, 0.05, true));
    refused(&mut session, &scene(3, 999_999.0, 2.0, true));
    run(&mut session, &[scene(3, 6.0, 4.0, true)]);
    assert_eq!(spans_of(&session, 1), [(4.0, 6.0, 0.0)]);
    assert_eq!(spans_of(&session, 2), [(0.0, 4.0, 0.0), (10.0, 16.0, 10.0)]);
    // 何もないところの休みは、何も変えない。
    let depth = session.undo_depth();
    run(&mut session, &[scene(3, 100.0, 4.0, true)]);
    assert_eq!(session.undo_depth(), depth);
    there_and_back(&mut session);
}

/// 上限ちょうどの曲で、前のトラックが増え、後ろのトラックが減る行。途中の数も上限を超えず、取り消しもやり直しも通る。
#[test]
fn a_scene_fits_when_what_it_leaves_fits() {
    let mut session = stage();
    let other = Command::ClipSet {
        track: 2.into(),
        scene: 1.into(),
        name: name("other"),
    };
    let row = [
        other,
        Command::ClipClear {
            track: 3.into(),
            scene: 1.into(),
        },
    ];
    run(&mut session, &row);
    let far = (0..MAX_PLACEMENTS - 4).map(|index| add(2, 1_000.0 + index as f64, 1.0));
    let near = (10..13).map(|index| add(2, f64::from(index), 1.0));
    let many: Vec<Command> = far.chain(near).chain([add(1, 0.0, 100.0)]).collect();
    session.transact(&many, None, None).expect("many");
    assert_eq!(session.project().placements(), MAX_PLACEMENTS);
    let before = session.project().clone();
    run(&mut session, &[scene(1, 10.0, 4.0, false)]);
    assert_eq!(session.project().placements(), MAX_PLACEMENTS);
    assert_eq!(song(&session).len(), 3);
    let after = session.project().clone();
    run(&mut session, &[Command::Undo]);
    assert_eq!(session.project(), &before);
    run(&mut session, &[Command::Redo]);
    assert_eq!(session.project(), &after);
    // 2 本とも増えるなら、1 つめのトラックだけが変わったまま残ることもない。
    refused(&mut session, &scene(1, 5_100.0, 4.0, false));
}

/// 数の上限は、最後の姿で決まる。上書きが真ん中を割って増えるぶんも数え、覆って減るぶんも数える。
#[test]
fn the_number_of_placements_is_capped_by_what_would_be_there() {
    let mut session = stage();
    let many: Vec<Command> = (0..MAX_PLACEMENTS - 1)
        .map(|index| add(1, index as f64, 1.0))
        .collect();
    session.transact(&many, None, None).expect("many");
    // 真ん中を割ると 2 つ増える。
    refused(&mut session, &add(1, 4.25, 0.5));
    // 端なら 1 つ。それで、ちょうど上限。
    run(&mut session, &[add(1, 4.0, 0.5)]);
    assert_eq!(session.project().placements(), MAX_PLACEMENTS);
    refused(&mut session, &split(9, 7.5));
    refused(&mut session, &add(1, 9_000.0, 1.0));
    refused(&mut session, &add(3, 0.0, 1.0));
    // 1 つを覆うなら、増えない。
    run(&mut session, &[add(1, 10.0, 1.0), shift(1, 0.0, None)]);
    run(&mut session, &[add(1, 0.0, 9_000.0)]);
    assert_eq!(session.project().placements(), 1);
    run(&mut session, &[Command::Undo]);
    assert_eq!(session.project().placements(), MAX_PLACEMENTS);
}

fn all_by(beats: f64, tracks: i32) -> Command {
    Command::PlacementsMove {
        placements: PlacementsRef::All,
        beats,
        tracks,
    }
}

/// 上限いっぱいの曲も、丸ごと動かせる: 途中の数は、前と後の多いほうを超えない。写すほうは断る。
#[test]
fn a_full_song_moves_as_a_whole() {
    let mut session = stage();
    let many: Vec<Command> = (0..MAX_PLACEMENTS)
        .map(|index| add(1, index as f64, 1.0))
        .collect();
    session.transact(&many, None, None).expect("many");
    let steps = session.undo_depth();
    run(&mut session, &[all_by(0.25, 0), all_by(-0.25, 1)]);
    assert_eq!(song(&session), []);
    assert_eq!(spans_of(&session, 2).len(), MAX_PLACEMENTS);
    assert_eq!(spans_of(&session, 2)[1], (1.0, 2.0, 0.0));
    assert_eq!(session.undo_depth(), steps + 2);
    refused(
        &mut session,
        &Command::PlacementsCopy {
            placements: PlacementsRef::All,
            beats: 5_000.0,
            tracks: 0,
        },
    );
    // もとを覆う写しなら、増えない。
    let onto = Command::PlacementsCopy {
        placements: PlacementsRef::All,
        beats: 0.0,
        tracks: 0,
    };
    run(
        &mut session,
        &[onto, Command::Undo, Command::Undo, Command::Undo],
    );
    assert_eq!(spans(&session)[1], (1.0, 2.0, 0.0));
    run(&mut session, &[Command::Redo, Command::Redo]);
    assert_eq!(session.project().placements(), MAX_PLACEMENTS);
    let everything = Command::PlacementsRemove {
        placements: PlacementsRef::All,
    };
    run(&mut session, std::slice::from_ref(&everything));
    assert_eq!(session.project().placements(), 0);
    assert_eq!(refused(&mut session, &everything), CommandError::EmptySong);
}

/// 断るときは、どの配置がなぜかを言う。どれか 1 つでも通らなければ、ほかも動かない。
#[test]
fn several_placements_are_refused_together_and_by_name() {
    let mut session = stage();
    run(
        &mut session,
        &[add(1, 1.0, 2.0), add(1, 8.0, 2.0), add(3, 4.0, 2.0)],
    );
    let clips: Vec<ClipId> = session
        .project()
        .tracks
        .iter()
        .flat_map(|track| &track.song)
        .map(|own| own.clip.id)
        .collect();
    let slot = session.project().tracks[0].clips[0]
        .as_ref()
        .expect("slot")
        .id;
    let by = |own: &[ClipId], beats: f64, tracks: i32| Command::PlacementsMove {
        placements: PlacementsRef::These(own.to_vec()),
        beats,
        tracks,
    };
    let mut why = |command: &Command| refused(&mut session, command).to_string();
    let first = format!("clip:{}", clips[0].get());
    let texts = [
        (
            by(&clips[..2], -1.5, 0),
            format!("placement {first}: it starts at beat 1, so it cannot go 1.5 beats earlier"),
        ),
        (
            by(&clips[..2], 0.0, -1),
            format!("placement {first}: there is no track that far to put it on"),
        ),
        (
            by(&[clips[1], clips[0], clips[1]], 1.0, 0),
            format!("placement clip:{} is named more than once", clips[1].get()),
        ),
        (
            by(&[], 1.0, 0),
            "no placements were named: name at least one".to_owned(),
        ),
        // スロットのクリップは、曲の配置ではない。
        (
            by(&[clips[0], slot], 1.0, 0),
            format!("clip:{} is not in the song", slot.get()),
        ),
    ];
    for (command, expected) in texts {
        let found = why(&command);
        assert!(found.ends_with(&expected), "{found}");
    }
    // 音源の 1 本めから、オーディオの 3 本めへは置けない。
    let audio = refused(&mut session, &by(&clips[..1], 0.0, 2));
    assert!(
        matches!(audio, CommandError::NeedsInstrumentTrack { .. }),
        "{audio}"
    );
    let bad = by(&clips[..1], f64::NAN, 0);
    refused(&mut session, &bad);
}

/// 写しは、もとの並びと間隔をそのままに、新しい ID で増える。もとに掛かれば、もとが切られる。
#[test]
fn copies_keep_their_gaps_and_cut_only_what_lies_under_them() {
    let mut session = stage();
    run(
        &mut session,
        &[add(1, 0.0, 2.0), add(1, 3.0, 2.0), offset(2, 1.5)],
    );
    let copy = |beats: f64| Command::PlacementsCopy {
        placements: PlacementsRef::All,
        beats,
        tracks: 0,
    };
    run(&mut session, &[copy(5.0)]);
    let four = [
        (0.0, 2.0, 0.0),
        (3.0, 5.0, 1.5),
        (5.0, 7.0, 0.0),
        (8.0, 10.0, 1.5),
    ];
    assert_eq!(spans(&session), four);
    let seen: BTreeSet<u64> = song(&session)
        .iter()
        .flat_map(|own| ids(&own.clip))
        .collect();
    assert_eq!(seen.len(), 4 * 3);
    assert!(song(&session).iter().all(|own| own.stem.is_none()));
    run(&mut session, &[Command::Undo, copy(1.0)]);
    let cut = [
        (0.0, 1.0, 0.0),
        (1.0, 3.0, 0.0),
        (3.0, 4.0, 1.5),
        (4.0, 6.0, 1.5),
    ];
    assert_eq!(spans(&session), cut);
    there_and_back(&mut session);
}

/// 行の差は、リターンを飛ばして数える。別のトラックに写したものは、先に無い線を置いていき、もとの線は残る。
#[test]
fn rows_skip_the_returns_and_a_copy_leaves_lines_behind() {
    let mut session = stage();
    run(
        &mut session,
        &[
            // リターン (4 本め) の後ろの、5 本め。クリップを置けるものでは 4 行め。
            Command::TrackAdd { name: name("D") },
            Command::EnvelopeSet {
                track: 1.into(),
                scene: 1.into(),
                target: aoto_core::EnvelopeTarget::DeviceParam {
                    device: 5.into(),
                    param: ParamId::GainDb,
                },
                points: vec![point(0.0, -6.0)],
            },
            add(1, 0.0, 2.0),
        ],
    );
    let placements = PlacementsRef::These(vec![song(&session)[0].clip.id]);
    let copy = |tracks: i32| Command::PlacementsCopy {
        placements: placements.clone(),
        beats: 1.0,
        tracks,
    };
    refused(&mut session, &copy(4));
    run(&mut session, &[copy(3)]);
    let dropped: Vec<_> = session
        .aftermath()
        .dropped_envelopes
        .iter()
        .map(|own| own.clip)
        .collect();
    assert_eq!(dropped, [song(&session)[0].clip.id]);
    assert_eq!(spans_of(&session, 5), [(1.0, 3.0, 0.0)]);
    let there = &session.project().tracks[4].song[0].clip;
    assert_eq!(there.envelopes.len(), 1);
    assert_eq!(song(&session)[0].clip.envelopes.len(), 2);
    there_and_back(&mut session);
}

/// 中身の数の上限は、増やす編集だけを断る。
#[test]
fn the_number_of_parts_is_capped_for_edits_that_grow_it() {
    let mut session = stage();
    let notes = |count: usize| -> Vec<Command> {
        (0..count)
            .map(|index| note(2, index as f64 / 1e4))
            .collect()
    };
    run(
        &mut session,
        &[Command::ClipSet {
            track: 1.into(),
            scene: 2.into(),
            name: name("dense"),
        }],
    );
    session.transact(&notes(4_096), None, None).expect("notes");
    let dense = |start: usize| Command::ArrangeAdd {
        track: 1.into(),
        scene: 2.into(),
        start: (start as f64).into(),
        length: Some(1.0),
    };
    // スロットに 4,096 + 4 (ノート 2 と点 2)。あと 243 個 (995,328) は入り、244 個めで超える。
    let most = (aoto_core::MAX_PARTS - 4_100) / 4_096;
    let adds: Vec<Command> = (0..most).map(dense).collect();
    session.transact(&adds, None, None).expect("fits");
    let error = refused(&mut session, &dense(most));
    assert!(
        matches!(error, CommandError::TooManyParts { .. }),
        "{error}"
    );
    // まとまりは、最後の姿で見る。置き換えと、減らす編集は通る。
    let clear = Command::ArrangeRemove {
        track: 1.into(),
        placement: 1.into(),
    };
    session
        .transact(&[dense(most), clear], None, None)
        .expect("same");
    run(&mut session, &[dense(1), Command::Undo, Command::Undo]);
}

/// 1 段の履歴は、前と後の違いだけ: 途中だけにあったものは残らない。行って戻る動きは、何も残さない。
#[test]
fn what_is_born_and_dies_in_one_step_is_not_kept() {
    let mut session = stage();
    run(&mut session, &[add(1, 0.0, 4.0)]);
    let bytes = |session: &Session, commands: &[Command]| {
        let mut session = session.clone();
        let before = session.history_bytes();
        session.transact(commands, None, None).expect("batch");
        let grown = session.history_bytes() - before;
        there_and_back(&mut session);
        grown
    };
    let once = bytes(&session, &[add(1, 8.0, 4.0), note(1, 0.5)]);
    let mut many = vec![add(1, 8.0, 4.0); 100];
    many.push(note(1, 0.5));
    assert_eq!(bytes(&session, &many), once);
    // ほかの編集が、あいだに入っても。
    let tempo = |index: u32| Command::TempoSet {
        bpm: f64::from(index),
    };
    let tempos: Vec<Command> = (100..200).map(tempo).collect();
    let mixed: Vec<Command> = tempos
        .iter()
        .flat_map(|own| [add(1, 8.0, 4.0), own.clone()])
        .collect();
    assert!(bytes(&session, &mixed) <= bytes(&session, &tempos) + once);
    let away = [shift(1, 20.0, None), shift(1, 0.0, None)];
    assert!(bytes(&session, &away) < 100);
}

/// 置いて、直して、トラックごと消す、を 1 段で。消えるトラックが覚えるのは、始めからあって動かなかったものだけ。
#[test]
fn a_step_that_ends_a_track_or_a_device_comes_back_whole() {
    let mut session = stage();
    let other = Command::ClipSet {
        track: 2.into(),
        scene: 1.into(),
        name: name("other"),
    };
    run(
        &mut session,
        &[other, add(1, 0.0, 4.0), add(1, 8.0, 4.0), add(2, 0.0, 9.0)],
    );
    let own = song(&session)[0].clip.id;
    let batch = [
        note(own, 3.0),
        shift(own, 20.0, None),
        note(own, 3.5),
        length(own, 3.25),
        // 別のトラックの上へ。下のものは割れる。
        shift(2, 3.0, Some(2)),
        Command::TrackRemove { track: 1.into() },
    ];
    session.transact(&batch, None, None).expect("batch");
    assert!(session.validate_history().is_ok());
    assert_eq!(
        spans(&session),
        [(0.0, 3.0, 0.0), (3.0, 7.0, 0.0), (7.0, 9.0, 7.0)]
    );
    there_and_back(&mut session);
    // 新しいデバイスを動かす線を持つものを置き、前からのデバイスを抜く。
    let mut session = stage();
    let line = |device: u64| Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: aoto_core::EnvelopeTarget::DeviceParam {
            device: Ref::Position(usize::try_from(device).expect("small")),
            param: ParamId::GainDb,
        },
        points: vec![point(0.0, -6.0)],
    };
    run(&mut session, &[line(5), add(1, 0.0, 8.0)]);
    // どれも、曲が初めて変わったあと。
    let batch = [
        shift(1, 20.0, None),
        Command::DeviceInsert {
            track: 1.into(),
            position: 5,
            kind: aoto_core::DeviceKind::Gain,
            chain: None,
        },
        line(5),
        add(1, 4.0, 8.0),
        Command::DeviceRemove {
            track: 1.into(),
            device: 6.into(),
        },
    ];
    session.transact(&batch, None, None).expect("batch");
    assert!(
        session.validate_history().is_ok(),
        "{:?}",
        session.validate_history()
    );
    there_and_back(&mut session);
}

/// 線を書き、クリップを動かし、また線を書く、を 1 段で。取り消すときも、線は、そのとき居る場所のクリップに戻る。
#[test]
fn lines_find_their_clip_after_it_has_moved_in_the_same_step() {
    let mut session = stage();
    let line = |scene: usize, value: f32| Command::EnvelopeSet {
        track: 1.into(),
        scene: scene.into(),
        target: "track_mix/pan".parse().expect("target"),
        points: vec![point(0.0, value)],
    };
    let batch = [
        line(1, 0.5),
        Command::ClipMove {
            track: 1.into(),
            scene: 1.into(),
            to_track: 2.into(),
            to_scene: 2.into(),
        },
        Command::EnvelopeSet {
            track: 2.into(),
            scene: 2.into(),
            target: "track_mix/pan".parse().expect("target"),
            points: vec![point(0.0, -0.5)],
        },
    ];
    session.transact(&batch, None, None).expect("batch");
    assert!(session.validate_history().is_ok());
    there_and_back(&mut session);
}

/// 曲の上のクリップの中身を直す編集。
fn in_the_song() -> impl Strategy<Value = Command> {
    (17u64..60, 0u8..5, 0.0f64..4.0).prop_map(|(clip, kind, beat)| {
        let scene = ClipRef::from(ClipId::from_number(clip));
        match kind {
            0 | 1 => note(scene, beat),
            2 => length(scene, beat),
            3 => Command::NoteRemove {
                track: 1.into(),
                scene,
                note: 1.into(),
            },
            _ => Command::EnvelopeSetPoint {
                track: 1.into(),
                scene: scene.into(),
                target: "track_mix/pan".parse().expect("target"),
                point: point(beat, 0.5),
            },
        }
    })
}

// ここから、模型との比べ。

/// 鳴っているものの名前と、そのクリップの頭がある tick (曲の頭より前のこともある)。
type Sounding = Option<(usize, i64)>;

/// 曲 1 本の正しい姿: 値の変わる位置と、そこから鳴るもの。切る・分ける・残すの式を持たず、塗って、続いているところを数えるだけ。
#[derive(Debug, Default, Clone)]
struct World {
    from: BTreeMap<u64, Sounding>,
}

/// 続いて鳴っているところ 1 つ: 名前、始まり、終わり、頭。
type Run = (usize, u64, u64, i64);

impl World {
    fn paint(&mut self, start: u64, end: u64, with: Sounding) {
        for edge in [start, end] {
            let before = self.from.range(..=edge).next_back();
            let before = before.and_then(|(_, own)| *own);
            self.from.insert(edge, before);
        }
        for (_, own) in self.from.range_mut(start..end) {
            *own = with;
        }
    }

    fn runs(&self) -> Vec<Run> {
        let ends = self.from.keys().skip(1).copied().chain([u64::MAX]);
        let mut runs: Vec<Run> = Vec::new();
        for ((start, own), end) in self.from.iter().zip(ends) {
            let Some((name, head)) = *own else { continue };
            match runs.last_mut() {
                Some(last) if (last.0, last.2) == (name, *start) => last.2 = end,
                _ => runs.push((name, *start, end, head)),
            }
        }
        runs
    }

    /// `newest` を塗ったあと: 短い残りを消し、離れてしまった右側に新しい名前を付ける。
    fn settle(&mut self, newest: &[usize], rows: &mut Vec<usize>) {
        for (name, start, end, _) in self.runs() {
            if !newest.contains(&name) && end - start < MIN {
                self.paint(start, end, None);
            }
        }
        let mut seen = BTreeSet::new();
        for (name, start, end, head) in self.runs() {
            if !seen.insert(name) {
                rows.push(rows[name]);
                self.paint(start, end, Some((rows.len() - 1, head)));
            }
        }
    }
}

/// 曲のコマンド 1 つ。配置は、並びの番号 (0 始まり。ないこともある) で指す。
#[derive(Debug, Clone, Copy)]
enum Step {
    Add(usize, usize, u64, u64),
    Remove(usize, usize),
    Move(usize, usize, u64, usize),
    Trim(usize, usize, u64, u64),
    Split(usize, usize, u64),
    Again(usize, usize, Option<u64>),
    Offset(usize, usize, u64),
    /// 行、始まり、長さ、休みも置くか。
    Scene(usize, u64, Option<u64>, bool),
    /// いくつもの配置 (2 本を通した並びの、立っているビット。すべて立っていれば `all`) を、拍とトラックの差だけ動かす・写す。
    Several(u8, i64, i32, bool),
    /// いくつもの配置を消す。
    Clear(u8),
}

/// `mask` の立っているビットの配置。2 本のトラックを通した並びで数える。
fn masked<T>(mask: u8, every: impl Iterator<Item = T>) -> Vec<T> {
    let every = every.enumerate();
    let own = every.filter(|(index, _)| mask == u8::MAX || (*index < 8 && mask >> index & 1 == 1));
    own.map(|(_, own)| own).collect()
}

/// `mask` の配置を指す書き方。
fn named(mask: u8, session: &Session) -> PlacementsRef {
    if mask == u8::MAX {
        return PlacementsRef::All;
    }
    let every = session
        .project()
        .tracks
        .iter()
        .flat_map(|track| &track.song);
    PlacementsRef::These(masked(mask, every.map(|own| own.clip.id)))
}

/// 名前のついたところと、そのトラック。
fn chosen(mask: u8, worlds: &[World; 2]) -> Option<Vec<(usize, Run)>> {
    let every = worlds.iter().enumerate();
    let every =
        every.flat_map(|(track, world)| world.runs().into_iter().map(move |run| (track, run)));
    let own = masked(mask, every);
    (!own.is_empty()).then_some(own)
}

/// 進む向き (戻る向き) の差。動かないことも、頭より前へ出ることもある。
fn difference() -> impl Strategy<Value = i64> {
    (tick(), any::<bool>()).prop_map(|(by, back)| {
        if back {
            -by.cast_signed()
        } else {
            by.cast_signed()
        }
    })
}

fn mask() -> impl Strategy<Value = u8> {
    prop_oneof![1 => Just(u8::MAX), 4 => any::<u8>(), 1 => Just(0)]
}

/// 1/16 拍の格子の上か、そこから数 tick ずれた位置。
fn tick() -> impl Strategy<Value = u64> {
    prop_oneof![
        5 => (0u64..160, 0u64..4).prop_map(|(step, near)| (step * MIN + near).saturating_sub(near / 2 * 3)),
        2 => 0u64..160 * MIN,
    ]
}

/// 長さ。下限の前後 1 tick と、格子に乗らないものを含む。
fn span() -> impl Strategy<Value = u64> {
    prop_oneof![
        1 => MIN - 1..=MIN + 1,
        4 => (1u64..100, 0u64..3).prop_map(|(step, near)| step * MIN + near),
        2 => 0u64..100 * MIN,
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let (on, which) = (|| 0usize..2, || 0usize..7);
    prop_oneof![
        5 => (on(), 0usize..2, tick(), span()).prop_map(|(t, row, at, long)| Step::Add(t, row, at, long)),
        1 => (on(), which()).prop_map(|(t, n)| Step::Remove(t, n)),
        3 => (on(), which(), tick(), on()).prop_map(|(t, n, at, to)| Step::Move(t, n, at, to)),
        3 => (on(), which(), tick(), span()).prop_map(|(t, n, at, long)| Step::Trim(t, n, at, at + long)),
        3 => (on(), which(), tick()).prop_map(|(t, n, at)| Step::Split(t, n, at)),
        2 => (on(), which(), prop::option::of(tick())).prop_map(|(t, n, at)| Step::Again(t, n, at)),
        1 => (on(), which(), tick()).prop_map(|(t, n, by)| Step::Offset(t, n, by)),
        3 => (0usize..4, tick(), prop::option::of(span()), any::<bool>())
            .prop_map(|(row, at, long, rests)| Step::Scene(row, at, long, rests)),
        5 => (mask(), difference(), -1i32..2, any::<bool>())
            .prop_map(|(mask, by, tracks, copy)| Step::Several(mask, by, tracks, copy)),
        1 => mask().prop_map(Step::Clear),
    ]
}

impl Step {
    fn command(self, session: &Session) -> Command {
        let own =
            |track: usize, index: usize| (Ref::Position(track + 1), PlacementRef::from(index + 1));
        match self {
            Self::Add(track, row, start, long) => Command::ArrangeAdd {
                track: (track + 1).into(),
                scene: (row + 1).into(),
                start: at(start),
                length: Some(long as f64 / TICKS_PER_BEAT as f64),
            },
            Self::Remove(track, index) => {
                let (track, placement) = own(track, index);
                Command::ArrangeRemove { track, placement }
            }
            Self::Move(track, index, start, to) => {
                let (track, placement) = own(track, index);
                Command::ArrangeMove {
                    track,
                    placement,
                    start: at(start),
                    to_track: Some((to + 1).into()),
                }
            }
            Self::Trim(track, index, start, end) => {
                let (track, placement) = own(track, index);
                Command::ArrangeTrim {
                    track,
                    placement,
                    start: at(start),
                    end: at(end),
                }
            }
            Self::Split(track, index, cut) => {
                let (track, placement) = own(track, index);
                Command::ArrangeSplit {
                    track,
                    placement,
                    at: at(cut),
                }
            }
            Self::Again(track, index, to) => {
                let (track, placement) = own(track, index);
                Command::ArrangeDuplicate {
                    track,
                    placement,
                    at: to.map(at),
                }
            }
            Self::Offset(track, index, by) => {
                let (track, placement) = own(track, index);
                Command::ArrangeOffset {
                    track,
                    placement,
                    beats: by as f64 / TICKS_PER_BEAT as f64,
                }
            }
            Self::Scene(row, start, long, rests) => Command::ArrangeScene {
                scene: (row + 1).into(),
                start: at(start),
                length: long.map(|long| long as f64 / TICKS_PER_BEAT as f64),
                rests,
            },
            Self::Several(mask, by, tracks, copy) => {
                let placements = named(mask, session);
                let beats = by as f64 / TICKS_PER_BEAT as f64;
                if copy {
                    Command::PlacementsCopy {
                        placements,
                        beats,
                        tracks,
                    }
                } else {
                    Command::PlacementsMove {
                        placements,
                        beats,
                        tracks,
                    }
                }
            }
            Self::Clear(mask) => Command::PlacementsRemove {
                placements: named(mask, session),
            },
        }
    }

    /// 模型に当てる。断るはずなら `None`。`rows` は、名前ごとの、もとの行 (クリップの周期が決まる)。
    fn apply(self, worlds: &mut [World; 2], rows: &mut Vec<usize>) -> Option<()> {
        match self {
            Self::Add(track, row, start, long) => {
                (long >= MIN).then_some(())?;
                rows.push(row);
                let name = rows.len() - 1;
                worlds[track].paint(start, start + long, Some((name, start.cast_signed())));
                worlds[track].settle(&[name], rows);
            }
            Self::Remove(track, index) => {
                let (_, start, end, _) = *worlds[track].runs().get(index)?;
                worlds[track].paint(start, end, None);
            }
            Self::Move(track, index, to, other) => {
                let (name, start, end, head) = *worlds[track].runs().get(index)?;
                worlds[track].paint(start, end, None);
                let head = head + to.cast_signed() - start.cast_signed();
                worlds[other].paint(to, to + end - start, Some((name, head)));
                worlds[other].settle(&[name], rows);
            }
            Self::Trim(track, index, to, until) => {
                let (name, start, end, mut head) = *worlds[track].runs().get(index)?;
                (until >= to + MIN).then_some(())?;
                worlds[track].paint(start, end, None);
                while head > to.cast_signed() {
                    head -= PERIODS[rows[name]].cast_signed();
                }
                worlds[track].paint(to, until, Some((name, head)));
                worlds[track].settle(&[name], rows);
            }
            Self::Split(track, index, cut) => {
                let (name, start, end, head) = *worlds[track].runs().get(index)?;
                (cut >= start + MIN && end >= cut + MIN).then_some(())?;
                rows.push(rows[name]);
                worlds[track].paint(cut, end, Some((rows.len() - 1, head)));
            }
            Self::Again(track, index, to) => {
                let (name, start, end, head) = *worlds[track].runs().get(index)?;
                let to = to.unwrap_or(end);
                rows.push(rows[name]);
                let copy = rows.len() - 1;
                let head = head + to.cast_signed() - start.cast_signed();
                worlds[track].paint(to, to + end - start, Some((copy, head)));
                worlds[track].settle(&[copy], rows);
            }
            Self::Offset(track, index, by) => {
                let (name, start, end, _) = *worlds[track].runs().get(index)?;
                let head = start.cast_signed() - by.cast_signed();
                worlds[track].paint(start, end, Some((name, head)));
            }
            Self::Scene(row, start, long, rests) => {
                let filled = [0, 1].map(|track| FILLED[track].contains(&row));
                let long = match (filled, long) {
                    ([false, false], None) => return None,
                    ([false, false], Some(_)) if !rests => return None,
                    (_, Some(long)) => long,
                    // 4/4 の小節を、行の周期を覆うまで足す。
                    (_, None) => (1..=2_u64)
                        .map(|bars| bars * 4 * TICKS_PER_BEAT)
                        .find(|long| *long >= PERIODS[row])?,
                };
                (long >= MIN).then_some(())?;
                for (world, filled) in worlds.iter_mut().zip(filled) {
                    if filled {
                        rows.push(row);
                        let name = rows.len() - 1;
                        world.paint(start, start + long, Some((name, start.cast_signed())));
                        world.settle(&[name], rows);
                    } else if rests {
                        world.paint(start, start + long, None);
                        world.settle(&[], rows);
                    }
                }
            }
            Self::Several(mask, by, tracks, copy) => {
                let own = chosen(mask, worlds)?;
                if !copy {
                    for (track, (_, start, end, _)) in &own {
                        worlds[*track].paint(*start, *end, None);
                    }
                }
                let mut newest = Vec::new();
                for (track, (name, start, end, head)) in own {
                    let to = usize::try_from(i32::try_from(track).ok()? + tracks).ok()?;
                    let world = worlds.get_mut(to)?;
                    let name = if copy {
                        rows.push(rows[name]);
                        rows.len() - 1
                    } else {
                        name
                    };
                    newest.push(name);
                    let from = start.checked_add_signed(by)?;
                    world.paint(from, from + end - start, Some((name, head + by)));
                }
                for world in worlds {
                    world.settle(&newest, rows);
                }
            }
            Self::Clear(mask) => {
                for (track, (_, start, end, _)) in chosen(mask, worlds)? {
                    worlds[track].paint(start, end, None);
                }
            }
        }
        Some(())
    }
}

/// 行のクリップの周期。2 つめと 3 つめは、格子に乗らない。
const PERIODS: [u64; 3] = [
    4 * TICKS_PER_BEAT,
    TICKS_PER_BEAT * 3 / 4 + 1,
    4 * TICKS_PER_BEAT + 1,
];
/// トラックごとの、クリップのある行。3 行めは 1 本だけにあり、4 行めはどちらにもない。
const FILLED: [&[usize]; 2] = [&[0, 1, 2], &[0, 1]];

/// 2 つのトラックの [`FILLED`] の行に、ノート 1 つと、[`PERIODS`] の長さのクリップ。
fn two_tracks() -> Session {
    let mut session = Session::default();
    let mut commands = vec![
        Command::TrackAdd { name: name("A") },
        Command::TrackAdd { name: name("B") },
        Command::SceneAdd { name: name("S") },
        Command::SceneAdd { name: name("S") },
        Command::SceneAdd { name: name("S") },
        Command::SceneAdd { name: name("S") },
    ];
    let filled = (1..).zip(FILLED);
    for (track, row) in filled.flat_map(|(track, rows)| rows.iter().map(move |row| (track, *row))) {
        let (track, scene) = (Ref::Position(track), ClipRef::from(row + 1));
        commands.extend([
            Command::ClipSet {
                track,
                scene: (row + 1).into(),
                name: name("c"),
            },
            Command::ClipSetLength {
                track,
                scene,
                beats: PERIODS[row] as f64 / TICKS_PER_BEAT as f64,
            },
            Command::NoteAdd {
                track,
                scene,
                pitch: 60,
                start: 0.0,
                length: 0.25,
                velocity: 90,
            },
        ]);
    }
    run(&mut session, &commands);
    session
}

/// 曲の決まり: 始まりの順、重ならない、下限より短くない、ID は 1 度だけ。
fn sound_song(project: &Project) -> Result<(), TestCaseError> {
    let mut seen = BTreeSet::new();
    for track in &project.tracks {
        for pair in track.song.windows(2) {
            prop_assert!(pair[0].end <= pair[1].start);
        }
        for own in &track.song {
            prop_assert!(own.end.ticks() - own.start.ticks() >= MIN);
        }
        let slots = track.clips.iter().flatten();
        for clip in slots.chain(track.song.iter().map(|own| &own.clip)) {
            for id in ids(clip) {
                prop_assert!(seen.insert(id), "ID {} が 2 度", id);
            }
        }
    }
    prop_assert!(project.placements() <= MAX_PLACEMENTS);
    Ok(())
}

fn rewind(session: &mut Session) -> Result<(), TestCaseError> {
    let end = session.project().clone();
    let mut states = vec![end];
    while session.dispatch(&Command::Undo).is_ok() {
        sound_song(session.project())?;
        states.push(session.project().clone());
    }
    for expected in states.iter().rev().skip(1) {
        session.dispatch(&Command::Redo).expect("redo");
        prop_assert_eq!(session.project(), expected);
    }
    Ok(())
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どの操作のあとも、模型と、位置・位相・どれが元の ID を継ぐかまで同じ。断るものも同じ。
    #[test]
    fn the_song_matches_a_model_painted_tick_by_tick(steps in prop::collection::vec(step(), 1..24)) {
        let mut session = two_tracks();
        let mut worlds = [World::default(), World::default()];
        let mut rows = vec![0];
        let mut known: BTreeMap<usize, ClipId> = BTreeMap::new();
        for step in steps {
            let (mut next, mut next_rows) = (worlds.clone(), rows.clone());
            let command = step.command(&session);
            if step.apply(&mut next, &mut next_rows).is_none() {
                refused(&mut session, &command);
                continue;
            }
            (worlds, rows) = (next, next_rows);
            let done = session.dispatch(&command);
            prop_assert!(done.is_ok(), "{:?}: {:?}", command, done);
            sound_song(session.project())?;
            for (world, track) in worlds.iter().zip(&session.project().tracks) {
                let runs = world.runs();
                let expected: Vec<_> = runs.iter()
                    .map(|(_, start, end, head)| (*start, *end, (start.cast_signed() - head).cast_unsigned()))
                    .collect();
                let found: Vec<_> = track.song.iter()
                    .map(|own| (own.start.ticks(), own.end.ticks(), own.offset.ticks()))
                    .collect();
                prop_assert_eq!(found, expected, "{:?}", command);
                for ((name, ..), own) in runs.iter().zip(&track.song) {
                    prop_assert_eq!(*known.entry(*name).or_insert(own.clip.id), own.clip.id);
                }
            }
        }
        let distinct: BTreeSet<_> = known.values().collect();
        prop_assert_eq!(distinct.len(), known.len());
        rewind(&mut session)?;
    }

    /// 1 つの配置を、同じ合言葉で続けて動かし、端を引く (#301)。何も切らなければ、何回でも 1 段。切ったものは、それだけで 1 段で、前とも後とも
    /// まとまらない。合言葉のない列と、どこでも ID まで同じで、取り消しもやり直しも、同じところを通る。
    #[test]
    fn a_run_of_moves_that_cut_nothing_is_one_step(
        steps in prop::collection::vec((any::<bool>(), 0_u8..24, 1_u8..9, any::<bool>()), 1..14),
    ) {
        let mut joined = stage();
        run(&mut joined, &[add(1, 0.0, 4.0), add(1, 8.0, 4.0), add(1, 60.0, 8.0)]);
        let (mut apart, base) = (joined.clone(), joined.undo_depth());
        let own = song(&joined)[1].clip.id;
        let others = |session: &Session| -> Vec<Placement> {
            let others = song(session).iter().filter(|other| other.clip.id != own);
            others.cloned().collect()
        };
        // 段の境目の状態。
        let mut states = vec![joined.project().clone()];
        // 直前の段に、まとめられるか。
        let mut open = false;
        for (count, (moves, start, length, breaks)) in steps.into_iter().enumerate() {
            if breaks {
                // 合言葉のない編集は、続きを切る。
                let level = Command::MasterSetVolume { volume_db: -1.0 - count as f32 };
                run(&mut joined, std::slice::from_ref(&level));
                run(&mut apart, &[level]);
                states.push(joined.project().clone());
                open = false;
            }
            let index = song(&joined).iter().position(|other| other.clip.id == own).expect("there") + 1;
            let start = f64::from(start);
            let command = if moves { shift(index, start, None) } else { trim(index, start, start + f64::from(length)) };
            let before = joined.project().clone();
            let around = others(&joined);
            joined.dispatch_with(&command, None, Some("steps")).expect("step");
            apart.dispatch(&command).expect("step");
            prop_assert_eq!(joined.project(), apart.project());
            if *joined.project() != before {
                let cuts = others(&joined) != around;
                if open && !cuts {
                    states.pop();
                }
                states.push(joined.project().clone());
                open = !cuts;
            }
            prop_assert_eq!(joined.undo_depth(), base + states.len() - 1, "{:?}", command);
        }
        for expected in states.iter().rev().skip(1) {
            joined.dispatch(&Command::Undo).expect("undo");
            prop_assert_eq!(joined.project(), expected);
        }
        for expected in &states[1..] {
            joined.dispatch(&Command::Redo).expect("redo");
            prop_assert_eq!(joined.project(), expected);
        }
    }

    /// まとめて実行しても、1 つずつと同じところに着き、取り消しもやり直しも、いまの履歴の検査も通る。同じ配置は、1 段の中で消えるのも現れるのも
    /// 1 度まで (その段の中だけで生まれて消えたものは、どこにも残らない)。
    #[test]
    fn a_batch_leaves_only_the_difference_in_the_history(
        commands in prop::collection::vec(prop_oneof![4 => arrangement().boxed(), 1 => in_the_song().boxed(), 1 => edit().boxed()], 2..30),
    ) {
        let mut start = stage();
        run(&mut start, &[add(1, 0.0, 9.0), add(3, 0.0, 9.0), split(1, 4.0)]);
        // 通るものだけを、1 つずつ。
        let mut one_by_one = start.clone();
        let commands: Vec<Command> = commands
            .into_iter()
            .filter(|command| one_by_one.dispatch(command).is_ok())
            .collect();
        if commands.is_empty() {
            return Ok(());
        }
        let mut session = start.clone();
        session.transact(&commands, None, None).expect("each one passed");
        prop_assert_eq!(session.project(), one_by_one.project());
        prop_assert!(session.validate_history().is_ok(), "{:?}: {:?}", commands, session.validate_history());
        if session.project() == start.project() {
            prop_assert_eq!(session.position(), start.position());
            return Ok(());
        }
        prop_assert_eq!(session.undo_depth(), start.undo_depth() + 1);
        let json = serde_json::to_value(&session).expect("json");
        let step = json["history"]["undo"].as_array().and_then(|own| own.last()).expect("a step");
        let named = |side: &str| -> Vec<u64> {
            let changes = step["changes"].as_array().into_iter().flatten();
            let songs = changes.filter_map(|own| own[side].as_array());
            songs.flatten().filter_map(|own| own["clip"]["id"].as_u64()).collect()
        };
        for side in ["removed", "added"] {
            let own = named(side);
            prop_assert_eq!(own.iter().collect::<BTreeSet<_>>().len(), own.len(), "{}: {:?}", side, commands);
        }
        session.dispatch(&Command::Undo).expect("undo");
        prop_assert_eq!(session.project(), start.project());
        session.dispatch(&Command::Redo).expect("redo");
        prop_assert_eq!(session.project(), one_by_one.project());
    }

    /// まとめて動かすのは、進む向きの先にあるものから 1 つずつ動かすのと同じところに着く。通るか断られるかも、持っていけない線も同じ。
    #[test]
    fn moving_several_is_the_ordered_batch_of_the_single_moves(
        laid in prop::collection::vec((0usize..3, tick(), span()), 1..12),
        (mask, by, tracks) in (mask(), difference(), -2i32..3),
    ) {
        let mut start = stage();
        run(&mut start, &[
            Command::ClipSet { track: 2.into(), scene: 1.into(), name: name("other") },
            Command::EnvelopeSet {
                track: 1.into(),
                scene: 1.into(),
                target: aoto_core::EnvelopeTarget::DeviceParam { device: 5.into(), param: ParamId::GainDb },
                points: vec![point(0.0, -6.0)],
            },
        ]);
        for (track, from, long) in laid {
            // 短すぎるものは断られるので、置かれない。
            let _ = start.dispatch(&Command::ArrangeAdd {
                track: (track + 1).into(),
                scene: 1.into(),
                start: at(from),
                length: Some(long as f64 / TICKS_PER_BEAT as f64),
            });
        }
        let placements = named(mask, &start);
        let every = start.project().tracks.iter().enumerate();
        let every = every.flat_map(|(row, track)| track.song.iter().map(move |own| (row, own)));
        let mut own = masked(mask, every);
        prop_assume!(!own.is_empty());
        own.sort_by_key(|(row, own)| {
            let (row, from) = (i64::try_from(*row).unwrap_or(0), own.start.ticks().cast_signed());
            (-row * i64::from(tracks.signum()), -from * by.signum())
        });
        let one_by_one: Option<Vec<Command>> = own.iter().map(|(row, own)| {
            Some(Command::ArrangeMove {
                track: (row + 1).into(),
                placement: own.clip.id.into(),
                start: at(own.start.ticks().checked_add_signed(by)?),
                to_track: Some(row.checked_add_signed(isize::try_from(tracks).ok()?)?.checked_add(1)?.into()),
            })
        }).collect();
        let moved: BTreeSet<ClipId> = own.iter().map(|(_, own)| own.clip.id).collect();
        let mut expected = start.clone();
        let passes = one_by_one.is_some_and(|commands| expected.transact(&commands, None, None).is_ok());
        let mut session = start.clone();
        let command = Command::PlacementsMove { placements, beats: by as f64 / TICKS_PER_BEAT as f64, tracks };
        if !passes {
            refused(&mut session, &command);
            return Ok(());
        }
        session.dispatch(&command).expect("the batch passed");
        sound_song(session.project())?;
        prop_assert!(session.validate_history().is_ok());
        // 割れた右の ID だけは、当てる順で変わる。
        let seen = |session: &Session| -> Vec<Vec<_>> {
            let own = |own: &Placement| {
                let notes: Vec<_> = own.clip.notes().iter().map(|note| (note.pitch, note.start.to_bits())).collect();
                let id = moved.contains(&own.clip.id).then_some(own.clip.id);
                (own.start, own.end, own.offset, id, notes, own.clip.envelopes.clone())
            };
            session.project().tracks.iter().map(|track| track.song.iter().map(own).collect()).collect()
        };
        prop_assert_eq!(seen(&session), seen(&expected));
        let dropped = |session: &Session| {
            let own = session.aftermath().dropped_envelopes.iter().map(|own| (own.clip, own.track));
            own.collect::<BTreeSet<_>>()
        };
        prop_assert_eq!(dropped(&session), dropped(&expected));
        let changed = usize::from(session.project() != start.project());
        prop_assert_eq!(session.undo_depth(), start.undo_depth() + changed);
        rewind(&mut session)?;
    }

    /// ほかの編集が混ざっても、曲の決まりは崩れず、断られた依頼は次の ID も変えず、取り消しは同じ道を戻る。
    #[test]
    fn a_song_survives_every_other_edit(
        commands in prop::collection::vec(prop_oneof![2 => arrangement().boxed(), 1 => edit().boxed(), 1 => any_command().boxed()], 1..40),
    ) {
        let mut session = stage();
        run(&mut session, &[add(1, 0.0, 9.0), add(3, 0.0, 9.0)]);
        for command in &commands {
            let before = serde_json::to_string(&session).expect("json");
            if session.dispatch(command).is_err() {
                prop_assert_eq!(serde_json::to_string(&session).expect("json"), before);
            }
            sound_song(session.project())?;
        }
        rewind(&mut session)?;
    }
}
