//! 1 回ぶんが panic しても、背景の仕事は続く。

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use super::falls::{is_told, Falls};
use super::{drain, repeat, Pace, AFTER_A_FALL};

#[test]
fn a_loop_goes_on_after_a_step_that_panics() {
    for pace in [
        Pace::StepFirst(Duration::ZERO),
        Pace::WaitFirst(Duration::ZERO),
        Pace::Itself,
    ] {
        let mut falls = Falls::of("test");
        let (mut turns, mut finished) = (0, Vec::new());
        let step = || {
            turns += 1;
            assert_ne!(turns, 2, "the second time");
            finished.push(turns);
        };
        let mut left = 4;
        repeat(&mut falls, &pace, step, || {
            left -= 1;
            left >= 0
        });
        assert_eq!((finished, falls.count()), (vec![1, 3, 4], 1));
    }
}

#[test]
fn an_item_that_panics_is_gone_and_the_next_ones_are_handled() {
    let (send, received) = channel();
    for item in 1..=4 {
        send.send(item).expect("send");
    }
    drop(send);
    let mut falls = Falls::of("test");
    let mut handled = Vec::new();
    drain(&mut falls, received, |item| {
        assert_ne!(item, 2, "the second item");
        handled.push(item);
    });
    assert_eq!((handled, falls.count()), (vec![1, 3, 4], 1));
}

#[test]
fn a_loop_that_waits_by_itself_does_not_spin_when_every_step_panics() {
    let mut falls = Falls::of("test");
    let mut left = 3;
    let began = Instant::now();
    let step = || panic!("every time");
    repeat(&mut falls, &Pace::Itself, step, || {
        left -= 1;
        left >= 0
    });
    assert_eq!(falls.count(), 3);
    assert!(began.elapsed() >= AFTER_A_FALL * 3);
}

#[test]
fn only_the_first_and_every_doubling_are_told() {
    let told: Vec<u64> = (1..=40).filter(|count| is_told(*count)).collect();
    assert_eq!(told, [1, 2, 4, 8, 16, 32]);
}
