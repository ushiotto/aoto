//! ワープ (#46): 拍とファイルの対応、マーカーの編集、断り方、取り消し。

#![cfg(test)]

use aoto_core::strategies::{any_command, audio_clips, warping};
use aoto_core::{
    cut_clips, AssetSource, AudioClip, ClipParam, ClipRef, Command, CommandError, Identity,
    Session, TrackRef, Warp, WarpError, WarpMarker, WarpScale, MAX_WARP_MARKERS,
};
use proptest::prelude::*;

const FRAMES: u64 = 192_000;

fn track() -> TrackRef {
    7.into()
}

fn slot() -> ClipRef {
    ClipRef::from(1)
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn source() -> AssetSource {
    AssetSource {
        name: "loop.wav".to_owned(),
        content: Identity::from_digest(1 << 20, [1; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: FRAMES,
    }
}

/// 120 BPM の曲に、4 秒の音のクリップ。
fn session() -> Session {
    let mut session = Session::demo();
    let commands = [
        Command::TempoSet { bpm: 120.0 },
        Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        },
        Command::AssetAdd {
            source: Box::new(source()),
        },
        Command::ClipSetAudio {
            track: track(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
    ];
    run(&mut session, &commands);
    session
}

fn audio(session: &Session) -> &AudioClip {
    let clip = session.project().tracks[6].clips[0].as_ref();
    clip.and_then(|clip| clip.audio()).expect("audio")
}

fn warp(session: &Session) -> &Warp {
    audio(session).warp.as_ref().expect("warp")
}

fn markers(session: &Session) -> Vec<(u64, f64)> {
    let markers = warp(session).markers.iter();
    markers.map(|marker| (marker.frame, marker.beat)).collect()
}

fn refused(session: &mut Session, command: &Command) -> WarpError {
    let before = session.clone();
    let error = session.dispatch(command).expect_err("refused");
    assert_eq!(*session, before, "{command:?} が何かを変えた");
    let CommandError::Warp(error) = error else {
        panic!("{command:?}: {error}");
    };
    error
}

fn tempo(bpm: f64) -> Command {
    Command::ClipSetWarpTempo {
        track: track(),
        scene: slot(),
        bpm,
    }
}

fn bars(bars: f64) -> Command {
    Command::ClipSetWarpBars {
        track: track(),
        scene: slot(),
        bars,
    }
}

fn enable(enabled: bool) -> Command {
    Command::ClipSetWarp {
        track: track(),
        scene: slot(),
        enabled,
    }
}

fn scale(by: WarpScale) -> Command {
    Command::ClipScaleWarp {
        track: track(),
        scene: slot(),
        by,
    }
}

fn add(frame: u64, beat: Option<f64>) -> Command {
    Command::WarpMarkerAdd {
        track: track(),
        scene: slot(),
        frame,
        beat,
    }
}

fn shift(marker: usize, frame: u64, beat: f64) -> Command {
    Command::WarpMarkerMove {
        track: track(),
        scene: slot(),
        marker,
        frame,
        beat,
    }
}

fn remove(marker: usize) -> Command {
    Command::WarpMarkerRemove {
        track: track(),
        scene: slot(),
        marker,
    }
}

#[test]
fn a_clip_has_no_warp_until_its_tempo_is_said() {
    let mut s = session();
    assert_eq!(audio(&s).warp, None);
    let json = serde_json::to_string(audio(&s)).expect("json");
    assert!(!json.contains("warp"), "{json}");
    for command in [
        enable(true),
        enable(false),
        scale(WarpScale::Double),
        add(1, None),
        shift(1, 0, 0.0),
        remove(1),
    ] {
        assert_eq!(refused(&mut s, &command), WarpError::NoTempo);
    }

    // 4 秒を 4 小節 (16 拍) とすれば、240 BPM。
    run(&mut s, &[bars(4.0)]);
    assert_eq!(markers(&s), [(0, 0.0), (FRAMES, 16.0)]);
    assert!(warp(&s).enabled);
    assert_eq!(warp(&s).tempo(&source()), 240.0);
    run(&mut s, &[enable(false)]);
    assert_eq!(audio(&s).warped(), None);
    assert_eq!(markers(&s).len(), 2, "切っても残る");
    s.dispatch(&Command::Undo).expect("undo");
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(audio(&s).warp, None);
    run(&mut s, &[tempo(90.0)]);
    assert_eq!(markers(&s), [(0, 0.0), (FRAMES, 6.0)]);
}

#[test]
fn the_first_beat_is_where_the_region_starts_and_bars_follow_the_time_signature() {
    let mut s = session();
    let region = Command::ClipSetRegion {
        track: track(),
        scene: slot(),
        start: 48_000,
        end: 144_000,
    };
    let three = Command::TimeSignatureSet {
        numerator: 3,
        denominator: 4,
    };
    run(&mut s, &[region, three, bars(1.0)]);
    assert_eq!(markers(&s), [(48_000, 0.0), (144_000, 3.0)]);
    // もうあるマーカーは、区間が言われた小節になるように、最初のマーカーのまわりで伸び縮みする。
    run(
        &mut s,
        &[shift(2, 192_000, 4.0), add(96_000, Some(2.0)), bars(2.0)],
    );
    let warp = warp(&s);
    assert_eq!(warp.beat_at(48_000.0), 0.0);
    assert!((warp.beat_at(144_000.0) - 6.0).abs() < 1e-9);
    assert_eq!(warp.beat_at(96_000.0) / warp.beat_at(144_000.0), 2.0 / 3.0);
}

#[test]
fn a_new_tempo_keeps_the_groove_and_the_first_marker() {
    let mut s = session();
    let groove = [tempo(120.0), add(48_000, Some(2.5)), shift(1, 0, 1.0)];
    run(&mut s, &groove);
    assert_eq!(markers(&s), [(0, 1.0), (48_000, 2.5), (FRAMES, 8.0)]);
    run(&mut s, &[scale(WarpScale::Double)]);
    assert_eq!(markers(&s), [(0, 1.0), (48_000, 4.0), (FRAMES, 15.0)]);
    run(&mut s, &[scale(WarpScale::Halve)]);
    assert_eq!(markers(&s), [(0, 1.0), (48_000, 2.5), (FRAMES, 8.0)]);
    run(&mut s, &[enable(false), tempo(210.0)]);
    assert_eq!(markers(&s), [(0, 1.0), (48_000, 4.0), (FRAMES, 15.0)]);
    assert!(!warp(&s).enabled, "テンポを直しても、切ったまま");
}

#[test]
fn markers_are_added_moved_and_removed_alone() {
    let mut s = session();
    run(&mut s, &[tempo(120.0), add(96_000, None)]);
    assert_eq!(markers(&s), [(0, 0.0), (96_000, 4.0), (FRAMES, 8.0)]);
    run(&mut s, &[shift(2, 90_000, 4.25)]);
    assert_eq!(markers(&s), [(0, 0.0), (90_000, 4.25), (FRAMES, 8.0)]);
    run(&mut s, &[add(24_000, Some(1.0))]);
    assert_eq!(markers(&s)[1], (24_000, 1.0), "音の中の順に入る");
    run(&mut s, &[remove(1), remove(3)]);
    assert_eq!(markers(&s), [(24_000, 1.0), (90_000, 4.25)]);
    assert_eq!(refused(&mut s, &remove(1)), WarpError::TooFewMarkers);
    // 外は、いちばん近い区間の傾きのまま。
    let warp = warp(&s);
    let slope = 66_000.0 / 3.25;
    assert!((warp.frame_at(0.0) - (24_000.0 - slope)).abs() < 1e-6);
    assert!((warp.frame_at(5.25) - (90_000.0 + slope)).abs() < 1e-6);
}

#[test]
fn what_would_break_the_map_is_refused_with_its_place() {
    let mut s = session();
    run(&mut s, &[tempo(120.0), add(96_000, None)]);
    let order = |s: &mut Session, command| {
        let error = refused(s, &command);
        assert!(matches!(error, WarpError::OutOfOrder { .. }), "{error}");
    };
    order(&mut s, shift(2, 0, 4.0));
    order(&mut s, shift(2, 96_000, 0.0));
    order(&mut s, shift(2, 96_000, 8.0));
    order(&mut s, shift(2, FRAMES, 4.0));
    order(&mut s, add(96_000, Some(5.0)));
    order(&mut s, add(48_000, Some(4.0)));
    let far = WarpError::OutOfSound {
        found: FRAMES + 1,
        frames: FRAMES,
    };
    assert_eq!(refused(&mut s, &add(FRAMES + 1, None)), far);
    assert_eq!(refused(&mut s, &shift(3, FRAMES + 1, 9.0)), far);
    let count = 3;
    for marker in [0, 4, usize::MAX] {
        let missing = WarpError::NoSuchMarker { marker, count };
        assert_eq!(refused(&mut s, &remove(marker)), missing);
        assert_eq!(refused(&mut s, &shift(marker, 1, 1.0)), missing);
    }
    for beat in [f64::NAN, f64::INFINITY, 2e6] {
        let error = refused(&mut s, &shift(3, FRAMES, beat));
        assert!(matches!(error, WarpError::OutOfTime { .. }), "{error}");
    }
    // 96,000 フレームに 40 拍は 1,200 BPM、0.5 拍は 15 BPM。
    for beat in [44.0, 4.5] {
        let error = refused(&mut s, &shift(3, FRAMES, beat));
        let WarpError::TempoOutOfRange { from, to, .. } = error else {
            panic!("{error}");
        };
        assert_eq!((from, to), (96_000, FRAMES));
    }
    run(&mut s, &[tempo(20.0), tempo(999.0)]);
    let error = refused(&mut s, &scale(WarpScale::Double));
    assert!(matches!(error, WarpError::TempoOutOfRange { .. }));
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let error = refused(&mut s, &bars(bad));
        assert!(matches!(error, WarpError::NoBars { .. }), "{error}");
    }
    for bad in [19.9, 999.1, f64::NAN] {
        assert!(s.dispatch(&tempo(bad)).is_err());
    }
}

#[test]
fn the_number_of_markers_is_limited() {
    let mut s = session();
    run(&mut s, &[tempo(120.0)]);
    let more = (2..MAX_WARP_MARKERS).map(|at| add(at as u64 * 100, None));
    run(&mut s, &more.collect::<Vec<_>>());
    let found = MAX_WARP_MARKERS + 1;
    let error = refused(&mut s, &add(50, None));
    assert_eq!(error, WarpError::TooManyMarkers { found });
}

#[test]
fn a_warped_sound_lasts_as_many_beats_as_its_map_says() {
    let mut s = session();
    run(&mut s, &[bars(4.0)]);
    let beats = |s: &Session, bpm| audio(s).beats(&source(), bpm).expect("beats");
    assert_eq!(beats(&s, 60.0), 16.0);
    assert_eq!(beats(&s, 240.0), 16.0);
    let octave = Command::ClipSetSound {
        track: track(),
        scene: slot(),
        param: ClipParam::Transpose,
        value: 12.0,
    };
    run(&mut s, &[octave]);
    assert_eq!(beats(&s, 60.0), 16.0, "高さは、長さを変えない");
    // クリップは 8 拍のまま。
    let cut = cut_clips(s.project());
    assert_eq!(cut.first().map(|cut| cut.sound_beats), Some(16.0));
    run(&mut s, &[enable(false)]);
    assert_eq!(cut_clips(s.project()), [], "切れば、2 倍の速さで 4 拍");
}

/// 切れると言うのは、置いてあるところのテンポで数えた長さ。スロットのクリップは、曲の頭のテンポのまま。
#[test]
fn a_placement_is_cut_only_where_the_song_is_faster() {
    let mut s = session();
    // 4 秒の音。120 BPM なら 8 拍で、クリップも 8 拍。
    let place = |start: f64| Command::ArrangeAdd {
        track: track(),
        scene: 1.into(),
        start: start.into(),
        length: Some(16.0),
    };
    run(&mut s, &[place(0.0), place(16.0), place(32.0)]);
    assert_eq!(cut_clips(s.project()), []);
    let change = |at, bpm| aoto_core::TempoChange {
        at: aoto_core::Beats::from_f64(at).expect("beats"),
        bpm: aoto_core::Bpm::new(bpm).expect("a tempo"),
    };
    let s = s.with_tempos(vec![change(16.0, 180.0), change(32.0, 60.0)]);
    let s = s.expect("in order");
    let fast = s.project().tracks[6].song[1].clip.id;
    let cut = cut_clips(s.project());
    let cut: Vec<_> = cut.iter().map(|own| (own.clip, own.sound_beats)).collect();
    assert_eq!(cut, [(fast, 12.0)]);
}

#[test]
fn dragging_a_marker_is_one_undo_step_and_another_edit_is_another() {
    let mut s = session();
    run(&mut s, &[tempo(120.0), add(96_000, None)]);
    let before = s.project().clone();
    for at in 1..=5 {
        let moved = shift(2, 96_000 + at * 10, 4.0);
        s.dispatch_with(&moved, None, Some("drag")).expect("move");
    }
    s.dispatch(&Command::Undo).expect("undo");
    assert_eq!(*s.project(), before);
    s.dispatch(&Command::Redo).expect("redo");
    assert_eq!(markers(&s)[1], (96_050, 4.0));
}

#[test]
fn a_shorter_replacement_leaves_the_markers_and_they_can_be_mended() {
    let mut s = session();
    let short = Command::AssetReplace {
        asset: 1.into(),
        source: Box::new(AssetSource {
            frames: 48_000,
            ..source()
        }),
    };
    run(&mut s, &[tempo(120.0), add(96_000, None), short]);
    assert_eq!(markers(&s).len(), 3);
    run(&mut s, &[tempo(100.0)]);
    run(&mut s, &[remove(2), shift(2, 40_000, 1.5)]);
    assert_eq!(markers(&s), [(0, 0.0), (40_000, 1.5)]);
}

/// レートの違うファイルに差し替えても、並びは変わらず、写しはどちら向きにも求まる。
#[test]
fn a_replacement_of_any_rate_keeps_a_map_that_can_be_played() {
    for bpm in [20.0, 999.0] {
        for sample_rate in [8_000, 768_000] {
            let mut s = session();
            run(&mut s, &[tempo(bpm)]);
            let before = warp(&s).clone();
            let other = Box::new(AssetSource {
                sample_rate,
                ..source()
            });
            let asset = 1.into();
            run(
                &mut s,
                &[Command::AssetReplace {
                    asset,
                    source: other,
                }],
            );
            assert_eq!(warp(&s), &before);
            for beat in [-1e6, -1.0, 0.0, 3.3, 1e6] {
                let frame = before.frame_at(beat);
                assert!((before.beat_at(frame) - beat).abs() < 1e-6, "{beat}");
            }
        }
    }
}

/// 作れるワープ。
fn maps() -> impl Strategy<Value = Warp> {
    let step = (1_000u64..200_000, 20.0f64..999.0);
    let steps = prop::collection::vec(step, 1..12);
    (0u64..100_000, -50.0f64..50.0, steps).prop_map(|(frame, beat, steps)| {
        let mut at = WarpMarker { frame, beat };
        let mut markers = vec![at];
        for (frames, bpm) in steps {
            at.frame += frames;
            at.beat += frames as f64 / 48_000.0 * bpm / 60.0;
            markers.push(at);
        }
        Warp {
            enabled: true,
            mode: aoto_core::WarpMode::Beats,
            markers: aoto_core::WarpMarkers::new(markers).expect("markers"),
        }
    })
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 写しは、必ず前へ進み、逆がもとに戻り、マーカーをちょうど通る。
    #[test]
    fn the_map_goes_forward_and_back(warp in maps(), a in -100.0f64..300.0, gap in 1e-3f64..50.0) {
        prop_assert!(warp.frame_at(a) < warp.frame_at(a + gap));
        let frame = warp.frame_at(a);
        prop_assert!((warp.beat_at(frame) - a).abs() < 1e-7);
        for marker in warp.markers.iter() {
            prop_assert_eq!(warp.frame_at(marker.beat), marker.frame as f64);
            prop_assert_eq!(warp.beat_at(marker.frame as f64).to_bits(), marker.beat.to_bits());
        }
    }

    /// ワープの編集は、どんな並びでも、決まりに合うものだけを残し、断れば何も変えず、取り消せばビットまで戻る。
    #[test]
    fn edits_keep_the_map_whole(
        commands in prop::collection::vec(
            prop_oneof![4 => warping(), 1 => audio_clips(), 1 => any_command()],
            1..40,
        ),
    ) {
        let mut s = session();
        for command in &commands {
            let before = s.clone();
            if s.dispatch(command).is_err() {
                prop_assert_eq!(&s, &before);
                continue;
            }
            for clip in s.project().tracks.iter().flat_map(|track| track.clips.iter().flatten()) {
                let Some(warp) = clip.audio().and_then(|audio| audio.warp.as_ref()) else { continue };
                prop_assert!(warp.markers.len() >= 2);
                prop_assert!(warp.markers.windows(2).all(|m| m[0].frame < m[1].frame && m[0].beat < m[1].beat));
            }
        }
    }
}

/// 同じ合言葉で続けて動かしたマーカーは、Undo の 1 段。合言葉のない移動は、それだけで 1 段。
#[test]
fn steps_of_one_marker_in_one_gesture_are_one_undo_step() {
    let mut s = session();
    run(&mut s, &[bars(2.0), add(96_000, Some(4.0))]);
    let before = markers(&s);
    for frame in [96_480, 96_960, 97_440] {
        s.dispatch_with(&shift(2, frame, 4.0), None, Some("marker:1"))
            .expect("step");
    }
    run(&mut s, &[shift(2, 90_000, 4.0)]);
    run(&mut s, &[Command::Undo]);
    assert_eq!(markers(&s)[1], (97_440, 4.0));
    run(&mut s, &[Command::Undo]);
    assert_eq!(markers(&s), before);
}

/// 曲に置いたクリップの「2 小節」は、置いたところの小節。スロットのクリップは、曲の頭の小節。
#[test]
fn the_bars_of_a_placed_clip_are_those_of_its_place() {
    let mut session = session();
    let place = |start| Command::ArrangeAdd {
        track: track(),
        scene: 1.into(),
        start: aoto_core::SongPosition::Beats(start),
        length: Some(2.0),
    };
    run(&mut session, &[place(0.0), place(4.0), place(9.0)]);
    let change = |at, numerator| Command::SignatureChangeSet {
        at: aoto_core::SongPosition::Beats(at),
        numerator,
        denominator: 4,
    };
    run(&mut session, &[change(4.0, 3), change(7.0, 5)]);
    let song = session.project().tracks[6].song.iter();
    let placed: Vec<ClipRef> = song.map(|own| ClipRef::from(own.clip.id)).collect();
    for (scene, beats) in [slot()]
        .into_iter()
        .chain(placed)
        .zip([8.0, 8.0, 6.0, 10.0])
    {
        let bars = |beats| Command::ClipSetWarpBars {
            track: track(),
            scene,
            bars: beats,
        };
        run(&mut session, &[bars(2.0)]);
        let (_, clip) = session.project().clip(track(), scene).expect("a clip");
        let last = clip
            .audio()
            .and_then(|own| own.warp.as_ref())
            .expect("warp");
        let last = last.markers.last().expect("marker");
        assert!((last.beat - beats).abs() < 1e-6, "{scene:?}: {last:?}");
    }
}
