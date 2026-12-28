//! 試し聞きの声 ([`aoto_engine::preview`]) を、読む側・制御側・コールバックの、本当に別のスレッドから使う。音は出ない。
//! スレッドを使うので、ここに置く (`aoto-engine` はスレッドを起こせない)。

#![cfg(test)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use aoto_core::{Generation, SampleRate};
use aoto_engine::preview::{preview, Booth, Feeder, Level, Phase, Stage};

const DOC: Generation = Generation::FIRST;

/// 列が短くて済む、低いレートの組。
fn stage() -> (Booth, Stage) {
    preview(SampleRate::new(8_000).expect("a rate"))
}

fn level(db: f64) -> Level {
    Level::new(db).expect("a level")
}

/// 頼みがコールバックの途中に届いても、古いものとして捨てない: 鳴っているものがないところへ頼んだ音は、必ず終わりまで鳴る。
#[test]
fn a_sound_asked_for_during_a_callback_is_not_lost() {
    let (mut booth, mut stage) = stage();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                stage.mix(DOC, &mut [0.0; 8]);
            }
        });
        let lost = (0..200_000).find(|_| {
            let (mut feeder, reel, dial) = booth.reel(level(0.0), false);
            feeder.pour(&[[0.5; 2]; 4]);
            feeder.finish();
            booth.play(DOC, reel).expect("played");
            while dial.look().phase != Phase::Over {
                std::hint::spin_loop();
            }
            dial.look().frames != 4
        });
        done.store(true, Ordering::Relaxed);
        assert_eq!(lost, None, "鳴らずに捨てられた頼み");
    });
}

/// 読む側・制御側・コールバックが本当に同時に動いても、許しのない音は 0 dBFS を超えない。
#[test]
fn three_threads_never_take_a_sound_over_full_scale() {
    const LOUD: usize = 4_000;
    for round in 0..400_u64 {
        let (mut booth, mut stage) = stage();
        let raise = round % 2 == 0;
        let (from, to) = if raise { (-40.0, 0.0) } else { (0.0, -40.0) };
        let (mut feeder, reel, mut dial) = booth.reel(level(from), false);
        feeder.pour(&[[0.5; 2]; 500]);
        booth.play(DOC, reel).expect("played");
        let done = AtomicBool::new(false);
        let most = std::thread::scope(|scope| {
            let callback = scope.spawn(|| {
                let mut most = 0.0_f32;
                while !done.load(Ordering::Relaxed) {
                    let mut out = [0.0; 32];
                    stage.mix(DOC, &mut out);
                    most = out.into_iter().fold(most, f32::max);
                }
                most
            });
            let reader = scope.spawn(move || {
                let loud = vec![[100.0; 2]; LOUD];
                let mut rest = &loud[..];
                while !rest.is_empty() {
                    let poured = feeder.pour(rest);
                    rest = &rest[poured.frames..];
                    if poured.too_loud {
                        break;
                    }
                }
            });
            for _ in 0..round * 5 {
                std::hint::spin_loop();
            }
            let _ = dial.set_level(level(to));
            reader.join().expect("the reader");
            for _ in 0..2_000 {
                std::hint::spin_loop();
            }
            done.store(true, Ordering::Relaxed);
            callback.join().expect("the callback")
        });
        assert!(most <= 1.0, "{round}: {most}");
    }
}

/// `count` が `round` になるまで、眠らずに待つ。
fn meet(count: &AtomicUsize, round: usize) {
    while count.load(Ordering::Acquire) < round {
        std::hint::spin_loop();
    }
}

/// 2 つのスレッドの前後を、少しずつずらす。
fn drift(steps: usize) {
    for _ in 0..steps {
        std::hint::spin_loop();
    }
}

/// 大きさを上げるのと、大きな音を入れるのが、同じ瞬間にぶつかっても、片方は必ずもう片方を見る。
#[test]
fn a_level_and_a_loud_frame_at_the_same_instant_see_each_other() {
    const ROUNDS: usize = 10_000;
    let [ready, go] = [(); 2].map(|()| AtomicUsize::new(0));
    let (to_reader, feeders) = std::sync::mpsc::channel::<Feeder>();
    let (to_control, poured) = std::sync::mpsc::channel::<Feeder>();
    std::thread::scope(|scope| {
        let (ready, go) = (&ready, &go);
        scope.spawn(move || {
            for (round, mut feeder) in feeders.iter().enumerate() {
                ready.store(round + 1, Ordering::Release);
                meet(go, round + 1);
                drift(round % 7);
                feeder.pour(&[[100.0; 2]]);
                // すぐ後が足りないと、下げきるところに隠れる。
                feeder.pour(&[[0.0; 2]; 100]);
                if to_control.send(feeder).is_err() {
                    return;
                }
            }
        });
        for round in 0..ROUNDS {
            let (mut booth, mut stage) = stage();
            let (mut feeder, reel, mut dial) = booth.reel(level(-40.0), false);
            feeder.pour(&[[0.0; 2]; 500]);
            booth.play(DOC, reel).expect("played");
            stage.mix(DOC, &mut [0.0; 2]);
            to_reader.send(feeder).expect("the reader");
            meet(ready, round + 1);
            go.store(round + 1, Ordering::Release);
            drift(round % 128);
            let _ = dial.set_level(level(0.0));
            let _feeder = poured.recv().expect("the reader");
            let mut out = [0.0; 1_100];
            stage.mix(DOC, &mut out);
            let most = out.into_iter().fold(0.0, f32::max);
            assert!(most <= 1.0, "{round}: {most}");
        }
        drop(to_reader);
    });
}
