//! クリップの音のテンポを尋ねる。答えるだけで、何も変えない。

use aoto_core::AudioClip;
use aoto_ipc::{ClipTempo, NoTempo, TempoEstimate, TempoMatch};

use super::*;

const RATE: u32 = 48_000;
/// 150 BPM の 1 拍。
const BEAT: u64 = 19_200;
/// 小節の頭。
const LEAD: u64 = 4_800;

/// 150 BPM の短い打音を 8 小節。4 つに 1 つが強い。
fn clicks() -> Vec<u8> {
    let sounding = (0..BEAT * 32).map(|frame| {
        let (beat, at) = (frame / BEAT, frame % BEAT);
        let size: i16 = if beat % 4 == 0 { 30_000 } else { 15_000 };
        if at < 480 && at / 24 % 2 == 0 {
            size
        } else {
            0
        }
    });
    let samples = (0..LEAD).map(|_| 0).chain(sounding);
    let data: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    aoto_cases::wav(aoto_cases::Shape::MONO, &data)
}

/// 4 つめのアセットが上の音の、シーンが 2 つあるオーディオトラック (1) と、ノートのトラック (2)。
fn desk(name: &str, file: &str) -> Desk {
    let mut desk = Desk::with_song(name, 0);
    std::fs::write(desk.workspace.at(file), clicks()).expect("write");
    desk.run(&import(desk.workspace.at(file)));
    for command in loops() {
        desk.edit(command);
    }
    desk
}

fn ask(track: usize, scene: usize) -> Request {
    Request::ClipTempo {
        track: track.into(),
        scene: scene.into(),
    }
}

fn clip(view: &View) -> AudioClip {
    let clip = view.project.tracks[0].clips[0].as_ref().expect("a clip");
    clip.audio().expect("audio").clone()
}

fn told(desk: &mut Desk) -> ClipTempo {
    *desk.run(&ask(1, 1)).clip_tempo.expect("an answer")
}

#[test]
fn the_tempo_of_a_clip_is_told_from_the_start_of_the_file_and_changes_nothing() {
    let mut desk = desk("clip-tempo", "Loop 75bpm.wav");
    let placed = desk.edit(place(1, 1, 4));
    let asset = placed.project.assets[3].id;
    let error = desk.app.execute(&ask(1, 1)).expect_err("still reading");
    assert!(error.to_string().contains("not loaded"), "{error}");
    desk.settle();
    let (from, whole) = (2_000, LEAD + BEAT * 32);
    desk.edit(Command::ClipSetRegion {
        track: 1.into(),
        scene: 1.into(),
        start: from,
        end: whole,
    });
    let before = desk.app.document().clone();
    let found = told(&mut desk);
    assert_eq!(*desk.app.document(), before);
    assert!(desk.app.view().clip_tempo.is_none(), "頼んだ答えにだけ付く");
    assert_eq!((found.asset, found.sample_rate), (asset, RATE));
    assert_eq!((found.span.start, found.span.end), (from, whole));
    let TempoEstimate::Known {
        bpm, first_frame, ..
    } = found.estimate
    else {
        panic!("{found:?}");
    };
    assert!((bpm.get() - 150.0).abs() < 0.5, "{found:?}");
    let first = first_frame.expect("a place");
    assert!(first.abs_diff(LEAD) < 480, "{found:?}");
    assert_eq!(found.named_bpm.map(aoto_core::Bpm::get), Some(75.0));
    assert_eq!(found.beside_name, Some(TempoMatch::Double));
}

/// 答えを使う: テンポと、1 拍めから鳴らすこと。
fn press(bpm: f64, frame: u64) -> Request {
    let (track, scene) = (1.into(), 1.into());
    Request::Batch {
        commands: vec![
            Command::ClipSetWarpTempo { track, scene, bpm },
            Command::ClipSetStart {
                track,
                scene,
                frame,
            },
        ],
        expected: ANY,
        gesture: None,
    }
}

/// 答えを使うときは、2 つのコマンドを 1 つにまとめる: 利用者の決めたループも、区間も、長さも変わらず、1 度の取り消しで元どおり。
#[test]
fn using_the_tempo_keeps_the_loop_and_is_one_undo() {
    let mut desk = desk("clip-tempo-use", "Loop.wav");
    desk.edit(place(1, 1, 4));
    desk.settle();
    let (track, scene) = (1.into(), 1.into());
    let (start, end) = (LEAD + BEAT * 4, LEAD + BEAT * 12);
    desk.edit(Command::ClipSetLoop {
        track,
        scene,
        start,
        end,
    });
    let before = desk.edit(Command::ClipSetLoopEnabled {
        track,
        scene,
        enabled: true,
    });
    let found = told(&mut desk);
    let TempoEstimate::Known {
        bpm,
        first_frame: Some(frame),
        ..
    } = found.estimate
    else {
        panic!("{found:?}");
    };
    let used = desk.run(&press(bpm.get(), frame));
    let (old, new) = (clip(&before), clip(&used));
    assert_eq!(new.start, frame);
    let warp = new.warp.as_ref().expect("warped");
    let source = &used.project.assets[3].source;
    assert!(warp.enabled && (warp.tempo(source) - bpm.get()).abs() < 1e-6);
    assert_eq!((new.looping, new.loop_span), (true, old.loop_span));
    let back = AudioClip {
        start: old.start,
        warp: None,
        ..new
    };
    assert_eq!(back, old, "ほかは変わらない");
    let length = |view: &View| {
        let clip = view.project.tracks[0].clips[0].as_ref();
        clip.expect("a clip").length_beats
    };
    assert_eq!(length(&used), length(&before));
    assert_eq!(desk.edit(Command::Undo).project, before.project);
}

#[test]
fn what_has_no_sound_to_hear_is_refused_and_what_is_too_short_is_said_so() {
    let mut desk = desk("clip-tempo-none", "Loop.wav");
    desk.edit(Command::TrackAdd {
        name: "N".to_owned(),
    });
    desk.edit(Command::ClipSet {
        track: 2.into(),
        scene: 1.into(),
        name: "N".to_owned(),
    });
    desk.edit(place(1, 1, 1));
    desk.settle();
    let before = desk.app.document().clone();
    for (track, scene) in [(2, 1), (1, 2), (3, 1)] {
        let refused = desk.app.execute(&ask(track, scene)).map(drop);
        let error = refused.expect_err("nothing to hear");
        assert!(matches!(error, aoto_app::Error::Command(_)), "{error}");
    }
    assert_eq!(
        told(&mut desk).estimate,
        TempoEstimate::Unknown {
            why: NoTempo::TooShort
        }
    );
    assert_eq!(*desk.app.document(), before);
}

/// 音とは違うテンポの曲で、答えを使ってから書き出すと、はじめの拍も、終わりに近い拍も、曲の拍の上に鳴る。使わなければ、外れる。
#[test]
fn after_the_tempo_is_used_the_beats_lie_on_the_grid_of_the_song() {
    for (song, used) in [(128.0, true), (174.0, true), (128.0, false)] {
        let name = format!("clip-tempo-grid-{song}-{used}");
        let mut desk = desk(&name, "Loop.wav");
        desk.edit(Command::TempoSet { bpm: song });
        desk.edit(place(1, 1, 4));
        desk.settle();
        let TempoEstimate::Known {
            bpm,
            first_frame: Some(frame),
            ..
        } = told(&mut desk).estimate
        else {
            panic!("no tempo");
        };
        if used {
            desk.run(&press(bpm.get(), frame));
        }
        let bounced = desk.run(&Request::Bounce {
            order: aoto_ipc::BounceOrder {
                track: 1.into(),
                what: aoto_ipc::BounceWhat::Clip {
                    scene: 1.into(),
                    turns: 1,
                    settled: false,
                },
                replace: false,
                sample_rate: Some(RATE),
            },
            expected: ANY,
        });
        let report = bounced.bounced.expect("a report");
        desk.settle();
        let document = desk.app.document();
        let assets = &document.session().project().assets;
        let source = &assets
            .iter()
            .find(|own| own.id == report.asset)
            .expect("asset")
            .source;
        let samples = document.samples();
        let sound = samples.get(source).expect("loaded");
        let beat = f64::from(RATE) * 60.0 / song;
        let hits = sound.onsets().iter().map(|hit| f64::from(*hit) / beat);
        // 鳴った拍と、いちばん近い曲の拍からのずれ (ミリ秒)。
        let heard: Vec<(f64, f64)> = hits
            .map(|at| (at.round(), (at - at.round()).abs() * 60_000.0 / song))
            .collect();
        let worst = heard.iter().map(|own| own.1).fold(0.0, f64::max);
        if used {
            let beats: Vec<f64> = heard.iter().take(28).map(|own| own.0).collect();
            let all: Vec<f64> = (0..28).map(f64::from).collect();
            assert_eq!(beats, all, "{song}: どの拍も鳴る");
            assert!(worst < 1.0, "{song}: {worst} ms");
        } else {
            assert!(worst > 100.0, "{song}: {worst} ms");
        }
    }
}
