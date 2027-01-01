//! パンチを入れて演奏を曲に録ると、範囲の中だけが替わる (#51)。

use aoto_core::{
    Beats, Envelope, Host, HostRef, LaunchQuantize, LineHome, SongPosition, Track, TICKS_PER_BEAT,
};
use aoto_ipc::{KnobLeftOutReason, PunchedRange, SongRecorded};

use super::crash::any_step;
use super::rig::*;

const START: Request = Request::SongRecordStart {
    expected: Expected::NOTHING,
};
const STOP: Request = Request::SongRecordStop {
    turn: None,
    expected: Expected::NOTHING,
};

fn span(start: f64, end: f64) -> [SongPosition; 2] {
    [start, end].map(SongPosition::Beats)
}

fn punch(start: f64, end: f64) -> [Command; 2] {
    let [start, end] = span(start, end);
    [
        Command::PunchSet { start, end },
        Command::PunchSetEnabled { enabled: true },
    ]
}

fn around(start: f64, end: f64) -> [Command; 2] {
    let [start, end] = span(start, end);
    [
        Command::LoopSet { start, end },
        Command::LoopSetEnabled { enabled: true },
    ]
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

fn pan(value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value,
    }
}

/// どのスロットのクリップも、高さの違うノートで見分けられる。曲には、もう配置がある。
fn stage(before: impl IntoIterator<Item = Command>) -> Rig {
    let mut rig = Rig::new(4.0);
    rig.run(Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    });
    for track in 1..=2_usize {
        for scene in 1..=2_usize {
            let pitch = u8::try_from(10 * track + scene).expect("small");
            rig.run(Command::NoteAdd {
                track: track.into(),
                scene: scene.into(),
                pitch,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            });
        }
    }
    rig.run(Command::ArrangeAdd {
        track: 1.into(),
        scene: 2.into(),
        start: SongPosition::Beats(0.5),
        length: Some(5.0),
    });
    for command in before {
        rig.run(command);
    }
    rig
}

fn record(rig: &mut Rig) {
    rig.app.execute(&START).expect("recording");
    rig.run(Command::TransportStart);
}

fn finish(rig: &mut Rig) -> SongRecorded {
    if rig.app.view().song_recording.is_some() {
        rig.app.execute(&STOP).expect("stopped");
    }
    rig.project().validate().expect("valid");
    *rig.app.view().song_recorded.expect("a result")
}

/// 曲の拍 `beat` で鳴るもの: ノートの高さと、クリップの頭から進んだ拍 (tick)。
fn placed(track: &Track, beat: Beats) -> Option<(Vec<u8>, u64)> {
    let mut song = track.song.iter();
    let own = song.find(|own| own.start <= beat && beat < own.end)?;
    let pitches = own.clip.notes().iter().map(|own| own.pitch).collect();
    let into = own.offset.ticks() + beat.ticks() - own.start.ticks();
    Some((
        pitches,
        into % Beats::from_f64(own.clip.length_beats).ok()?.ticks(),
    ))
}

fn pan_line(track: &Track) -> Option<&Envelope> {
    let mut lines = track.lines.iter();
    lines.find(|own| own.target == PAN.into())
}

/// 段の線の、`beat` での値。
fn value_at(line: &Envelope, beat: f64) -> f64 {
    let after = line.points.partition_point(|own| own.beat <= beat);
    let from = &line.points[after.saturating_sub(1)];
    assert!(matches!(from.shape, PointShape::Hold), "離れた動きは、段");
    from.value.number().map(f64::from).expect("a number")
}

/// 頭から `reached` 拍だけ進むあいだに、曲の拍 `beat` を最後に通ったときの、進んだ拍。
fn last_pass(beat: f64, reached: f64, looped: Option<(u32, u32)>) -> Option<f64> {
    let (from, long) = looped.map_or((f64::MAX, 1.0), |(from, long)| (from.into(), long.into()));
    if beat >= from + long {
        return None;
    }
    let laps = if beat < from {
        0.0
    } else {
        ((reached - beat) / long).floor().max(0.0)
    };
    Some(beat + laps * long).filter(|own| *own < reached)
}

fn a_line() -> Command {
    let point = |own: &str| aoto_core::EnvelopePoint {
        shape: PointShape::Hold,
        ..own.parse().expect("a point")
    };
    Command::EnvelopeSet {
        track: HostRef::from(1),
        scene: LineHome::Song,
        target: EnvelopeTarget::TrackMix {
            param: MixParam::Pan,
        },
        points: ["0:-0.5", "2.5:0.25", "5:-1"].map(point).to_vec(),
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    // 範囲の外は、録る前の曲のまま。中は、パンチなしで同じ演奏をしたときの曲と同じ。
    //
    // 比べるのは曲の中身 (配置と線) で、鳴らした音ではない: 範囲の中で鳴った音の余韻が境をまたぐので、外のサンプルは、中が替われば変わる。
    // 録った曲が演奏と同じに鳴ることは、`performed_song` と `song.rs` が音で確かめる。
    #[test]
    fn only_the_range_changes_and_inside_it_the_song_is_the_whole_performance(
        steps in prop::collection::vec((1_u64..16, prop::option::of(any_step())), 1..12),
        window in (0_u32..12, 1_u32..10),
        looped in prop::option::of((0_u32..4, 2_u32..5)),
        has_line in any::<bool>(),
    ) {
        // Undo は、終えたあとだと、演奏を取り消す。
        let undo = |own: &Command| matches!(own, Command::Undo);
        let quarter = |own: u32| f64::from(own) / 4.0;
        let (start, end) = (quarter(window.0), quarter(window.0 + window.1));
        let before = || {
            let lap = looped.map(|(from, long)| around(f64::from(from), f64::from(from + long)));
            has_line.then(a_line).into_iter().chain(lap.into_iter().flatten())
        };
        let mut punched = stage(before().chain(punch(start, end)));
        let mut whole = stage(before());
        let original = whole.project();
        record(&mut punched);
        record(&mut whole);
        // 動き出す前に触った値は、演奏の動きではなく、曲のもとの値になる。
        punched.play(50);
        whole.play(50);
        // 範囲が終わって、ひとりでに終えたときの、つまみの値。
        let mut left_at = None;
        for (ticks, step) in &steps {
            for rig in [&mut punched, &mut whole] {
                let _ = step.clone().filter(|own| !undo(own)).map(|own| rig.attempt(own));
                rig.play(50 * ticks);
            }
            if punched.app.view().song_recording.is_none() {
                left_at.get_or_insert(punched.project().tracks[0].strip.pan);
            }
        }
        let result = finish(&mut punched);
        finish(&mut whole);
        let mut at = 0.1;
        let mut touched = None;
        for (ticks, step) in &steps {
            if matches!(step, Some(Command::TrackSetMix { .. })) {
                touched.get_or_insert(at);
            }
            at += *ticks as f64 / 10.0;
        }
        // 頭から通った拍 (1 拍は 500 ミリ秒)。
        let reached = (1 + steps.iter().map(|own| own.0).sum::<u64>()) as f64 / 10.0;
        let [punched, whole] = [punched.project(), whole.project()];
        for at in 0..160_u64 {
            // 境で切られて 1/16 拍より短くなった切れ端は、置かれない。
            let beat = Beats::from_ticks(at * TICKS_PER_BEAT / 16 + TICKS_PER_BEAT / 32);
            let now = beat.to_f64();
            let scrap = 1.0 / 16.0;
            if (start..start + scrap).contains(&now) || (end - scrap..end).contains(&now) {
                continue;
            }
            let inside = (start..end).contains(&now);
            for (index, own) in punched.tracks.iter().enumerate() {
                let from = if inside { &whole } else { &original };
                prop_assert_eq!(placed(own, beat), placed(&from.tracks[index], beat), "beat {} of track {}", now, index);
            }
            let Some(line) = pan_line(&punched.tracks[0]) else { continue };
            let found = value_at(line, now);
            // 最後に通ったのが、手が触ってからなら、パンチなしと同じ。前か、通っていなければ、もとのまま。
            let last = last_pass(now, reached, looped);
            let by_hand = last.zip(touched).map(|(last, touched)| last - touched);
            if inside && by_hand.is_some_and(|own| own.abs() < 0.1) {
                continue;
            }
            if inside && by_hand.is_some_and(|own| own > 0.0) {
                let whole = pan_line(&whole.tracks[0]).expect("a line");
                prop_assert!((found - value_at(whole, now)).abs() < 1e-6, "beat {now}");
            } else {
                // 前に線がなければ、触る前の値 (パンは、まん中)。
                let was = pan_line(&original.tracks[0]).map_or(0.0, |own| value_at(own, now));
                prop_assert!((found - was).abs() < 1e-6, "beat {now}: {found} is not {was}");
            }
        }
        let told = result.knobs_left_out.iter().any(|own| own.reason == KnobLeftOutReason::OutsidePunch);
        let now = left_at.unwrap_or(punched.tracks[0].strip.pan);
        prop_assert_eq!(told, !has_line && result.knobs > 0 && now != 0.0);
    }
}

#[test]
fn it_ends_by_itself_when_the_song_leaves_the_range_for_good() {
    let mut rig = stage(punch(2.0, 4.0));
    record(&mut rig);
    let waiting = rig.app.view().song_recording.expect("asked for");
    let range = PunchedRange {
        start: 2.0,
        end: 4.0,
    };
    assert_eq!(waiting.punch, Some(range));
    rig.run(launch(1, 1));
    // 録っているあいだに動かしても、範囲は変わらない。
    for command in punch(0.0, 8.0) {
        rig.run(command);
    }
    rig.play(1_900);
    let live = rig.app.view().song_recording.expect("recording");
    assert_eq!((live.punch, live.clips), (Some(range), 0));
    let told = rig.play(200);
    assert_eq!(told.len(), 1, "終わったことを、画面に知らせる");
    let result = finish(&mut rig);
    assert_eq!((result.end, result.placed), (TakeEnd::PunchedOut, 1));
    assert_eq!((result.from, result.to), (Some(0.0), Some(4.0)));
    let song = &rig.project().tracks[0].song;
    let spans: Vec<_> = song
        .iter()
        .map(|own| (own.start.to_f64(), own.end.to_f64(), own.offset.to_f64()))
        .collect();
    assert_eq!(spans, [(0.5, 2.0, 0.0), (2.0, 4.0, 2.0), (4.0, 5.5, 3.5)]);
    // 起動したものは、鳴り続けている。
    assert!(rig.sounded().is_some());
}

#[test]
fn a_loop_that_comes_back_to_the_range_goes_on_and_the_last_lap_stays() {
    let mut rig = stage(around(0.0, 4.0).into_iter().chain(punch(1.0, 2.0)));
    record(&mut rig);
    rig.run(launch(1, 1));
    rig.play(1_500);
    assert!(rig.app.view().song_recording.is_some(), "また戻ってくる");
    rig.run(launch(1, 2));
    rig.play(1_600);
    // 折り返さなくなったので、もう戻らない。
    rig.run(Command::LoopSetEnabled { enabled: false });
    rig.play(100);
    let result = finish(&mut rig);
    assert_eq!((result.end, result.placed), (TakeEnd::PunchedOut, 1));
    let track = &rig.project().tracks[0];
    let (pitches, _) = placed(track, Beats::from_f64(1.5).expect("beats")).expect("a clip");
    assert!(pitches.contains(&12), "2 周めのもの: {pitches:?}");
}

#[test]
fn a_loop_before_the_range_is_waited_for() {
    let mut rig = stage(around(0.0, 1.0).into_iter().chain(punch(2.0, 3.0)));
    rig.run(Command::TransportStart);
    rig.play(700);
    rig.app.execute(&START).expect("the loop can be turned off");
    rig.run(launch(1, 1));
    rig.play(1_000);
    let live = rig.app.view().song_recording.expect("waiting");
    assert_eq!(live.clips, 0);
    rig.run(Command::LoopSetEnabled { enabled: false });
    rig.play(2_000);
    let result = finish(&mut rig);
    assert_eq!((result.end, result.placed), (TakeEnd::PunchedOut, 1));
}

#[test]
fn asking_after_the_range_is_refused_and_starting_inside_records_the_rest() {
    let mut rig = stage(punch(1.0, 2.0));
    rig.run(Command::TransportStart);
    rig.play(1_200);
    let revision = rig.app.view().revision;
    let refused = rig.app.execute(&START).expect_err("the range is behind");
    assert!(matches!(refused, aoto_app::Error::PunchIsOver), "{refused}");
    let view = rig.app.view();
    assert!(view.song_recording.is_none());
    assert_eq!(view.revision, revision);
    // ループで戻るなら、待つ。
    for command in around(0.0, 4.0) {
        rig.run(command);
    }
    rig.app.execute(&START).expect("it comes back");
    rig.app
        .execute(&Request::SongRecordCancel {
            turn: None,
            expected: Expected::NOTHING,
        })
        .expect("cancelled");

    let mut rig = stage(punch(1.0, 3.0));
    rig.run(Command::TransportStart);
    rig.run(launch(2, 1));
    rig.play(1_000);
    rig.app.execute(&START).expect("inside");
    rig.play(1_000);
    let result = finish(&mut rig);
    assert_eq!((result.end, result.placed), (TakeEnd::PunchedOut, 1));
    let song = &rig.project().tracks[1].song;
    let start = song[0].start.to_f64();
    assert!((2.0..2.1).contains(&start), "{start}");
    assert_eq!(song[0].end.to_f64(), 3.0);
}

#[test]
fn a_knob_without_a_line_says_that_it_goes_back_outside_the_range() {
    let mut rig = stage(punch(1.0, 3.0));
    record(&mut rig);
    rig.play(300);
    rig.run(pan(0.5));
    rig.play(1_500);
    let result = finish(&mut rig);
    assert_eq!((result.end, result.knobs), (TakeEnd::PunchedOut, 1));
    let [left] = result.knobs_left_out.as_slice() else {
        panic!("{:?}", result.knobs_left_out);
    };
    assert_eq!(left.reason, KnobLeftOutReason::OutsidePunch);
    assert!(left.message.contains("goes back"), "{}", left.message);
    let project = rig.project();
    assert_eq!(left.track, Host::Track(project.tracks[0].id));
    let line = pan_line(&project.tracks[0]).expect("a line");
    let values = [0.5, 0.9, 1.1, 2.9, 3.1, 40.0].map(|beat| value_at(line, beat));
    assert_eq!(values, [0.0, 0.0, 0.5, 0.5, 0.0, 0.0]);
    // つまみは、手が置いたところのまま。
    assert_eq!(project.tracks[0].strip.pan, 0.5);
}
