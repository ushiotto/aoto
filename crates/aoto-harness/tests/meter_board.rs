//! メーターの受け渡し (`aoto_engine::meters::Board`) を、2 つのスレッドで使ったときの決まり: 書いているのと同時に読んでも、
//! 読めたものは、いつも 1 回ぶんがそろっている (トラックの半分が前の値、ということがない)。
//!
//! スレッドを使うので、ここ (`aoto-harness`) に置く (`aoto-engine` はスレッドを起こせない)。

#![cfg(test)]

use std::sync::atomic::{AtomicBool, Ordering};

use aoto_core::{Command, Generation, Session, TrackId, MAX_TRACKS};
use aoto_engine::meters::{Board, Follower, Level};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

const WRITES: usize = if cfg!(miri) { 50 } else { 20_000 };

/// トラックを上限まで持つプロジェクトを、マスターの音量 `volume_db` で鳴らしたエンジン。
fn engine(volume_db: f32) -> (Engine, Vec<TrackId>) {
    let mut session = Session::demo();
    let mut run = |command: &Command| session.dispatch(command).expect("command");
    for _ in 6..MAX_TRACKS {
        run(&Command::TrackAdd {
            name: "Voice".to_owned(),
        });
    }
    run(&Command::MasterSetVolume { volume_db });
    run(&Command::SceneLaunch { scene: 3.into() });
    let plan = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        48_000,
    );
    let mut engine = Engine::new(48_000);
    // 音量で長さも変える: トラックの値も、2 つのエンジンで違う。
    let frames = if volume_db < 0.0 { 500 } else { 3_000 };
    engine.render(&plan, &mut vec![0.0; frames * 2]);
    let tracks = session.project().tracks.iter().map(|track| track.id);
    (engine, tracks.collect())
}

#[test]
fn a_reading_taken_while_the_audio_side_writes_is_never_torn() {
    let ((quiet, tracks), (loud, _)) = (engine(-12.0), engine(6.0));
    let levels = |board: &Board| -> Option<Vec<Level>> {
        let reading = board.read().ok()?;
        let tracks = tracks.iter().map(|track| reading.track(*track));
        Some(tracks.chain([reading.master()]).collect())
    };
    let whole = |engine: &Engine| {
        let board = Board::default();
        assert_eq!(levels(&board), None, "まだ書かれていない");
        engine.publish_meters(&board);
        levels(&board).expect("written")
    };
    let (a, b) = (whole(&quiet), whole(&loud));
    let differing = a.iter().zip(&b).filter(|(a, b)| a != b).count();
    assert!(differing >= 3, "見分けのつく値");

    let board = Board::default();
    let done = AtomicBool::new(false);
    let reads = std::thread::scope(|scope| {
        let (board, done) = (&board, &done);
        // エンジンは、アプリと同じように、書く側のスレッドへ渡す。
        scope.spawn(move || {
            for round in 0..WRITES {
                let engine = if round % 2 == 0 { &quiet } else { &loud };
                engine.publish_meters(board);
            }
            done.store(true, Ordering::Release);
        });
        let mut reads = 0usize;
        while !done.load(Ordering::Acquire) {
            if let Some(now) = levels(board) {
                assert!(now == a || now == b, "前の値と、次の値が混ざっています");
                reads += 1;
            }
        }
        reads
    });
    assert!(reads > 0 || cfg!(miri), "1 度も読めていません");
    assert_eq!(levels(&board), Some(b));
}

/// 書き手が書き続けていて読めないことがあっても、続けて読む人 (`Follower`) には、無音にも「分からない」にも見えない:
/// 1 度読めたあとは、いつも同じ文書の値で、増えるだけの数は減らない。
#[test]
fn a_follower_never_sees_silence_or_a_smaller_count_while_the_audio_side_keeps_writing() {
    let (loud, tracks) = engine(6.0);
    let board = Board::default();
    loud.publish_meters(&board);
    let expected = board.read().expect("written");
    assert!(expected.master().over > 0, "0 dB を超えている");
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (board, done) = (&board, &done);
        scope.spawn(move || {
            for _ in 0..WRITES {
                loud.publish_meters(board);
            }
            done.store(true, Ordering::Release);
        });
        let mut follower = Follower::default();
        let mut started = false;
        while !done.load(Ordering::Acquire) {
            match follower.read(board, Generation::FIRST) {
                Ok(now) => {
                    let now = now.expect("書かれているのに、無音に見えました");
                    assert_eq!(now.master(), expected.master());
                    assert_eq!(now.track(tracks[0]), expected.track(tracks[0]));
                    started = true;
                }
                Err(missing) => assert!(!started, "前に読めたのに {missing:?}"),
            }
        }
    });
}
