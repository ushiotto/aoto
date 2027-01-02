//! クリップの音のテンポを尋ねる。答えるだけで、何も変えない。

use aoto_app::{Read, STUCK_AFTER};
use aoto_core::AudioClip;
use aoto_ipc::{
    AppReason, ClipTempo, FailureKind, JobId, JobKind, NoTempo, TempoEstimate, TempoMatch,
    TempoOffer, TempoSource,
};
use std::time::Duration;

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
    desk_within(name, file, SAMPLE_BUDGET_BYTES)
}

fn desk_within(name: &str, file: &str, budget: u64) -> Desk {
    let mut desk = Desk::with_song_within(name, 0, budget);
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

/// 使い方 1 つを、1 つの編集にする。画面のボタンも同じ。
fn press(offer: TempoOffer) -> Request {
    let (track, scene) = (1.into(), 1.into());
    let bpm = offer.bpm.get();
    let start = offer.first_frame.map(|frame| Command::ClipSetStart {
        track,
        scene,
        frame,
    });
    let length = offer.length_beats.map(|beats| Command::ClipSetLength {
        track,
        scene,
        beats,
    });
    let tempo = Command::ClipSetWarpTempo { track, scene, bpm };
    Request::Batch {
        commands: std::iter::once(tempo).chain(start).chain(length).collect(),
        expected: ANY,
        gesture: None,
    }
}

/// 名前にテンポのない音の、ただ 1 つの使い方。
fn offer(desk: &mut Desk) -> TempoOffer {
    let found = told(desk);
    let [offer] = found.offers[..] else {
        panic!("{found:?}");
    };
    assert_eq!(offer.from, TempoSource::Estimate);
    offer
}

fn beats(view: &View) -> f64 {
    let clip = view.project.tracks[0].clips[0].as_ref();
    clip.expect("a clip").length_beats
}

/// 人がループを決めたクリップ: 使っても、ループも、区間も、長さも変わらず、1 度の取り消しで元どおり。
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
    let offer = offer(&mut desk);
    assert_eq!(offer.length_beats, None);
    let (bpm, frame) = (offer.bpm, offer.first_frame.expect("a place"));
    let used = desk.run(&press(offer));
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
    assert_eq!(beats(&used), beats(&before));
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
        if used {
            let offer = offer(&mut desk);
            let view = desk.run(&press(offer));
            assert_eq!(beats(&view), 32.0, "音の終わりまで鳴る");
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
            let beats: Vec<f64> = heard.iter().take(32).map(|own| own.0).collect();
            let all: Vec<f64> = (0..32).map(f64::from).collect();
            assert_eq!(beats, all, "{song}: どの拍も鳴る");
            assert!(worst < 1.0, "{song}: {worst} ms");
        } else {
            assert!(worst > 100.0, "{song}: {worst} ms");
        }
    }
}

/// 名前のテンポが推定と違えば、両方の使い方が、名前を先に並ぶ。同じなら、推定だけ。
#[test]
fn a_tempo_in_the_name_is_offered_first_when_it_differs() {
    for (file, expected) in [
        (
            "Loop 75bpm.wav",
            &[
                (TempoSource::Name, 75.0, 16.0),
                (TempoSource::Estimate, 150.0, 32.0),
            ][..],
        ),
        ("Loop 150bpm.wav", &[(TempoSource::Estimate, 150.0, 32.0)]),
    ] {
        let mut desk = desk("clip-tempo-name", file);
        desk.edit(place(1, 1, 4));
        desk.settle();
        let offers = told(&mut desk).offers;
        let offers: Vec<_> = offers
            .iter()
            .map(|own| (own.from, own.bpm.get(), own.length_beats.expect("a length")))
            .collect();
        assert_eq!(offers, expected, "{file}");
    }
}

/// 長さを言うのは、置いたときのままのクリップだけ。置いたあとで曲のテンポが変わったものも、人が決めた長さと見分けられない。
#[test]
fn only_a_clip_left_as_it_was_placed_gets_a_length() {
    let (track, scene) = (1.into(), 1.into());
    let region = |start, end| Command::ClipSetRegion {
        track,
        scene,
        start,
        end,
    };
    let whole = whole_frames();
    for (change, kept) in [
        (None, false),
        (
            Some(Command::ClipSetSound {
                track,
                scene,
                param: aoto_core::ClipParam::GainDb,
                value: -3.0,
            }),
            false,
        ),
        (Some(Command::TempoSet { bpm: 97.0 }), true),
        (
            Some(Command::ClipSetLength {
                track,
                scene,
                beats: 8.0,
            }),
            true,
        ),
        (
            Some(Command::ClipSetStart {
                track,
                scene,
                frame: 1,
            }),
            true,
        ),
        (
            Some(Command::ClipSetLoopEnabled {
                track,
                scene,
                enabled: true,
            }),
            true,
        ),
        (
            Some(Command::ClipSetLoop {
                track,
                scene,
                start: 0,
                end: whole - 1,
            }),
            true,
        ),
        (Some(region(0, whole - 1)), true),
        (
            Some(Command::ClipSetWarpTempo {
                track,
                scene,
                bpm: 150.0,
            }),
            true,
        ),
    ] {
        let mut desk = desk("clip-tempo-hand", "Loop.wav");
        desk.edit(place(1, 1, 4));
        desk.settle();
        let said = format!("{change:?}");
        if let Some(change) = change {
            desk.edit(change);
        }
        assert_eq!(offer(&mut desk).length_beats.is_none(), kept, "{said}");
    }
}

/// 1 拍めがループの終わりより先なら、場所は言わない: そこから鳴らすと、くり返さなくなる。
#[test]
fn a_loop_is_never_left_behind() {
    let (track, scene) = (1.into(), 1.into());
    for (end, placed) in [(LEAD - 1_000, false), (LEAD + BEAT, true)] {
        let mut desk = desk("clip-tempo-loop", "Loop.wav");
        desk.edit(place(1, 1, 4));
        desk.edit(Command::ClipSetLoop {
            track,
            scene,
            start: 0,
            end,
        });
        desk.edit(Command::ClipSetLoopEnabled {
            track,
            scene,
            enabled: true,
        });
        desk.settle();
        let offer = offer(&mut desk);
        assert_eq!(offer.first_frame.is_some(), placed, "{end}");
        let used = desk.run(&press(offer));
        let spans = clip(&used).spans(whole_frames()).expect("spans");
        assert!(spans.repeated.is_some(), "{end}");
    }
}

const fn whole_frames() -> u64 {
    LEAD + BEAT * 32
}

/// 人がマーカーを足したクリップには、使い方を言わない。
#[test]
fn markers_set_by_hand_are_left_alone() {
    let (track, scene) = (1.into(), 1.into());
    let mut desk = desk("clip-tempo-markers", "Loop.wav");
    desk.edit(place(1, 1, 4));
    desk.settle();
    let first = offer(&mut desk);
    desk.run(&press(first));
    assert_eq!(told(&mut desk).offers.len(), 1, "2 つなら、まだ言う");
    desk.edit(Command::WarpMarkerAdd {
        track,
        scene,
        frame: LEAD + BEAT * 7,
        beat: None,
    });
    let found = told(&mut desk);
    assert!(matches!(found.estimate, TempoEstimate::Known { .. }));
    assert_eq!(found.offers, [] as [TempoOffer; 0]);
}

/// 長い音 (塊 19 個ぶん) が入らない上限。
fn small() -> u64 {
    aoto_pcm::resident_bytes(LEAD + BEAT * 32, 1) - 1
}

/// 上の音を、少しずつ読むアプリと、音を読む仕事の口。
fn long_desk(name: &str) -> (Desk, Receiver<Read>) {
    let mut desk = desk_within(name, "Loop 75bpm.wav", small());
    let (reader, reads) = channel();
    desk.app = desk.app.with_reader(reader);
    desk.edit(place(1, 1, 4));
    let view = desk.settle();
    assert!(view
        .samples
        .iter()
        .any(|own| own.state == SampleStatus::Streamed));
    (desk, reads)
}

fn begin(desk: &mut Desk) -> JobId {
    let view = desk.run(&ask(1, 1));
    assert!(view.clip_tempo.is_none());
    let read = view.read.expect("a read");
    assert_eq!((Some(read.id), read.kind), (view.started, JobKind::Tempo));
    read.id
}

fn ending(desk: &mut Desk, job: JobId) -> Result<View, aoto_ipc::Refusal> {
    let answer = desk.app.execute(&Request::JobStatus { job });
    answer.map_err(|error| aoto_app::refusal(&error))
}

/// 少しずつ読む音の推定は、まるごと置いた音のものと、どの区間でも同じ。違うのは、ワープの使い方を出さず、そう言うことだけ。
#[test]
fn a_streamed_clip_is_told_the_same_tempo_without_the_offers() {
    let mut whole = desk("clip-tempo-whole", "Loop 75bpm.wav");
    whole.edit(place(1, 1, 4));
    whole.settle();
    let mut long = desk_within("clip-tempo-long", "Loop 75bpm.wav", small());
    long.edit(place(1, 1, 4));
    long.settle();
    let end = LEAD + BEAT * 32;
    let known = std::cell::Cell::new(0);
    let desks = std::cell::RefCell::new((whole, long));
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig::with_cases(24));
    let parts = (0..end - 1_000, 1_000..end);
    runner
        .run(&parts, |(from, length)| {
            let (whole, long) = &mut *desks.borrow_mut();
            let region = Command::ClipSetRegion {
                track: 1.into(),
                scene: 1.into(),
                start: from,
                end: end.min(from + length),
            };
            let told = [whole, long].map(|desk| {
                desk.edit(region.clone());
                desk.settle();
                told(desk)
            });
            let [whole, long] = told;
            prop_assert!(!whole.streamed && long.streamed);
            prop_assert_eq!(&long.offers, &[]);
            if matches!(whole.estimate, TempoEstimate::Known { .. }) {
                prop_assert!(!whole.offers.is_empty());
                known.set(known.get() + 1);
            }
            let same = ClipTempo {
                offers: Vec::new(),
                streamed: true,
                ..whole
            };
            prop_assert_eq!(long, same);
            Ok(())
        })
        .expect("the same");
    assert!(known.get() > 3, "テンポの分かる区間が少ない");
}

/// 仕事になり、文書は変えず、終わった答えは、あとから尋ねても同じ。
#[test]
fn a_streamed_clip_is_heard_by_a_job() {
    let (mut desk, reads) = long_desk("clip-tempo-job");
    let before = desk.app.document().clone();
    let job = begin(&mut desk);
    assert!(ending(&mut desk, job).expect("going").clip_tempo.is_none());
    let done = desk.app.execute(reads.try_recv().expect("a read").run());
    let done = done.expect("heard");
    let found = done.clip_tempo.expect("an answer");
    assert!(matches!(found.estimate, TempoEstimate::Known { .. }));
    assert_eq!(found.heard_until, None);
    assert_eq!(done.read, None);
    assert_eq!(*desk.app.document(), before);
    let again = ending(&mut desk, job).expect("done");
    assert_eq!(again.clip_tempo, Some(found));
    assert!(desk.app.view().clip_tempo.is_none());
}

/// やめる、新しい頼みが代わる、ディスクが答えない: どれも、スレッドを待たずに答える。
#[test]
fn the_hearing_of_a_streamed_clip_can_be_stopped() {
    let (mut desk, reads) = long_desk("clip-tempo-stop");
    let first = begin(&mut desk);
    let hung = reads.try_recv().expect("a read");
    let second = begin(&mut desk);
    let replaced = ending(&mut desk, first).expect_err("replaced");
    assert_eq!(replaced.kind, FailureKind::Replaced);
    desk.run(&Request::JobCancel { job: Some(second) });
    let cancelled = ending(&mut desk, second).expect_err("cancelled");
    assert_eq!(cancelled.kind, FailureKind::Cancelled);
    assert!(desk.app.execute(hung.run()).is_err());
    assert!(reads.try_recv().is_err(), "やめた頼みが、読まれる");

    let third = begin(&mut desk);
    let hung = reads.try_recv().expect("a read");
    let mut now = Duration::ZERO;
    while now <= STUCK_AFTER {
        now += Duration::from_millis(50);
        desk.app.tend_lanes(now);
    }
    let stuck = ending(&mut desk, third).expect_err("no answer");
    assert_eq!(stuck.kind, FailureKind::NotAnswering);
    assert!(matches!(
        desk.app.execute(&ask(1, 1)),
        Err(aoto_app::Error::NotAnswering)
    ));
    assert!(desk.app.execute(hung.run()).is_err());
    begin(&mut desk);
}

/// 変わったファイルも、なくなったファイルも、聞かずに、音の名前とわけを言う。
#[test]
fn a_streamed_sound_that_is_gone_or_changed_is_not_heard() {
    let (mut desk, reads) = long_desk("clip-tempo-harm");
    let stored = desk.stored("Loop 75bpm.wav");
    let mut bytes = std::fs::read(&stored).expect("read");
    let at = bytes.len() / 2;
    bytes[at] ^= 1;
    for (gone, expected) in [
        (false, SampleStatus::Damaged),
        (true, SampleStatus::Missing),
    ] {
        let job = begin(&mut desk);
        if gone {
            std::fs::remove_file(&stored).expect("remove");
        } else {
            std::fs::write(&stored, &bytes).expect("write");
        }
        let read = reads.try_recv().expect("a read");
        assert!(desk.app.execute(read.run()).is_err());
        let refused = ending(&mut desk, job).expect_err("not heard");
        let why = refused.app.map(|why| *why);
        let named = AppReason::SoundNotHeard {
            name: "Loop 75bpm.wav".to_owned(),
            why: expected,
        };
        assert_eq!(why, Some(named));
    }
}

/// 終えると決まったあとは、長く読む仕事を始めない。
#[test]
fn a_streamed_clip_is_not_heard_once_the_app_is_quitting() {
    let (mut desk, reads) = long_desk("clip-tempo-quit");
    desk.run(&Request::Quit {
        discard: true,
        expected: ANY,
    });
    let refused = desk.app.execute(&ask(1, 1));
    assert!(matches!(refused, Err(aoto_app::Error::Quitting)));
    assert!(reads.try_recv().is_err());
}
