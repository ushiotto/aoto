//! メーターの受け渡し (`aoto_engine::meters::Board`) を、2 つのスレッドで使ったときの決まり: 書いているのと同時に読んでも、
//! 読めたものは、いつも 1 回ぶんがそろっている (トラックの半分が前の値、ということがない)。
//!
//! スレッドを使うので、ここ (`aoto-harness`) に置く (`aoto-engine` はスレッドを起こせない)。

#![cfg(test)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use aoto_core::{Command, Generation, Session, TrackId, MAX_TRACKS};
use aoto_engine::meters::{Board, Follower, Level};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

const WRITES: usize = if cfg!(miri) { 50 } else { 2_000 };

/// 書く側と読む側の待ち合わせ。アプリの書き手は、1 ブロックに 1 度だけ書くので、読み手には必ず間がある。ここでも、数回続けて書いたら、
/// 1 度読めるまで書かない。間を置かずに書き続けると、ほとんど読めず、混ざらないことも確かめられない (#592)。
#[derive(Default)]
struct Turns {
    /// まるごと読めた回数。
    reads: AtomicUsize,
    /// 書き終えた。
    written: AtomicBool,
    /// 読む側がやめた (落ちたときも)。もう待たない。
    left: AtomicBool,
}

impl Turns {
    /// [`WRITES`] 回書く。続けて書くのは 1〜3 回: 読んでいる途中に書き始めることも、書いている途中に読み始めることもある。
    fn write(&self, mut write: impl FnMut(usize)) {
        let (mut burst, mut left_in_burst) = (1, 1);
        for round in 0..WRITES {
            let seen = self.reads.load(Ordering::Acquire);
            write(round);
            left_in_burst -= 1;
            if left_in_burst == 0 {
                burst = burst % 3 + 1;
                left_in_burst = burst;
                while self.reads.load(Ordering::Acquire) == seen {
                    if self.left.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::yield_now();
                }
            }
        }
        self.written.store(true, Ordering::Release);
    }

    /// 書き終わるまで読む。`read` は、まるごと読めたら `true`。返すのは、読めた回数。
    fn read(&self, mut read: impl FnMut() -> bool) -> usize {
        /// 途中で落ちても、書く側を待たせたままにしない。
        struct Leaving<'a>(&'a AtomicBool);
        impl Drop for Leaving<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let _leaving = Leaving(&self.left);
        while !self.written.load(Ordering::Acquire) {
            if read() {
                self.reads.fetch_add(1, Ordering::Release);
            }
            // コアが足りないときに、待っている書く側へ譲る。
            std::thread::yield_now();
        }
        self.reads.load(Ordering::Acquire)
    }
}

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

    let (board, turns) = (Board::default(), Turns::default());
    let reads = std::thread::scope(|scope| {
        let (board, turns) = (&board, &turns);
        // エンジンは、アプリと同じように、書く側のスレッドへ渡す。
        scope.spawn(move || {
            turns.write(|round| {
                let engine = if round % 2 == 0 { &quiet } else { &loud };
                engine.publish_meters(board);
            });
        });
        turns.read(|| {
            let now = levels(board);
            if let Some(now) = &now {
                assert!(*now == a || *now == b, "前の値と、次の値が混ざっています");
            }
            now.is_some()
        })
    });
    assert!(reads >= WRITES / 3, "{reads} 度しか読めていません");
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
    let turns = Turns::default();
    let reads = std::thread::scope(|scope| {
        let (board, turns) = (&board, &turns);
        scope.spawn(move || turns.write(|_| loud.publish_meters(board)));
        let mut follower = Follower::default();
        let mut started = false;
        turns.read(|| {
            match follower.read(board, Generation::FIRST) {
                Ok(now) => {
                    let now = now.expect("書かれているのに、無音に見えました");
                    assert_eq!(now.master(), expected.master());
                    assert_eq!(now.track(tracks[0]), expected.track(tracks[0]));
                    started = true;
                }
                Err(missing) => assert!(!started, "前に読めたのに {missing:?}"),
            }
            started
        })
    });
    assert!(reads >= WRITES / 3, "{reads} 度しか読めていません");
}
