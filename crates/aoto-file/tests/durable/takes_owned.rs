//! テイクの持ち主と、行き先: 書いている人がいるあいだは、誰も捨てられず、入ったと言えるのは 1 つの場所だけ。
//! 記録が壊れたら、欠けのないテイクのふりをしない。

use std::fs::File;

use aoto_core::{GapReason, TakeGap};
use aoto_file::takes::{TakeError, TakeState};
use aoto_file::{Disk, Progress};
use aoto_props::Op;

use crate::faults::{Fault, Faulty};
use crate::takes::{about, attempt, publish, record, sound, write, Place, GAP, NAME, SUMMARY};

const DOCUMENT: &str = "0123456789abcdef.0";

#[test]
fn a_take_that_is_being_written_cannot_be_discarded_or_published() {
    let place = Place::new("take-owned");
    let takes = place.takes();
    let mut writing = takes.begin(&Disk, NAME, &about()).expect("begin");
    writing.samples(&sound(0..20)).expect("write");
    writing.checkpoint().expect("checkpoint");
    // ほかの経路から開いた置き場でも、同じ。読むのは、いつでもよい。
    for takes in [takes.clone(), place.takes()] {
        let discard = takes.discard(&Disk, NAME).expect_err("busy");
        let publish = publish(&takes, DOCUMENT, 9).expect_err("busy");
        for error in [discard, publish] {
            assert!(matches!(error, TakeError::Busy { .. }), "{error}");
        }
        assert_eq!(takes.read(NAME).expect("read").frames, 20);
    }
    writing.samples(&sound(20..40)).expect("write");
    writing.checkpoint().expect("checkpoint");
    writing.finish(&SUMMARY, &[], &[]).expect("finish");
    let take = takes.read(NAME).expect("read");
    assert_eq!((take.state, take.frames), (TakeState::Finished, 40));
    // 書き手がいなくなれば (落ちても)、捨てられる。
    takes.discard(&Disk, NAME).expect("discard");
    let dropped = takes.begin(&Disk, NAME, &about()).expect("begin");
    drop(dropped);
    takes.discard(&Disk, NAME).expect("discard");
}

#[test]
fn a_take_is_published_to_one_place_for_good() {
    let place = Place::new("take-published");
    let takes = place.takes();
    record(&Disk, &takes);
    publish(&takes, DOCUMENT, 9).expect("mark");
    let log = place.path().join("take.log");
    let before = std::fs::read(&log).expect("log");
    // 同じ行き先なら、もう 1 度言ってもよく (落ちたあとのやり直し)、何も書かない。
    publish(&place.takes(), DOCUMENT, 9).expect("again");
    for (document, clip) in [(DOCUMENT, 10), ("0123456789abcdef.5", 9)] {
        publish(&place.takes(), document, clip).expect_err("elsewhere");
    }
    assert!(std::fs::read(&log).expect("log") == before);
    assert_eq!(takes.read(NAME).expect("read").state, TakeState::Published);
}

#[test]
fn a_take_that_is_being_thrown_away_cannot_be_published() {
    let place = Place::new("take-abandoned");
    let takes = place.takes();
    record(&Disk, &takes);
    // 捨てると書いてから、最初のファイルを消すところで落ちる。
    let faulty = Faulty::new(Fault::Crash {
        at: 2,
        after: false,
    });
    takes.discard(&faulty, NAME).expect_err("crash");
    assert_eq!(takes.read(NAME).expect("read").state, TakeState::Abandoned);
    publish(&takes, DOCUMENT, 9).expect_err("abandoned");
    assert_eq!(takes.read(NAME).expect("read").state, TakeState::Abandoned);
}

/// 取り込むために押さえているあいだは、捨てることも、行き先を変えることもできない。だから、確定するときに読み直さなくてよい。
#[test]
fn a_take_that_is_held_stays_the_one_that_was_read() {
    let place = Place::new("take-held");
    let takes = place.takes();
    record(&Disk, &takes);
    let held = takes.hold(NAME).expect("hold");
    assert_eq!(*held.take(), takes.read(NAME).expect("read"));
    let busy = |error| matches!(error, TakeError::Busy { .. });
    assert!(busy(takes.discard(&Disk, NAME).expect_err("held")));
    assert!(busy(takes.hold(NAME).expect_err("held")));
    held.sound().expect("sound");
    held.published(&Disk, DOCUMENT, 9).expect("mark");
    assert_eq!(takes.read(NAME).expect("read").state, TakeState::Published);
    takes
        .discard(&Disk, NAME)
        .expect("手放したあとは、捨てられる");
}

/// 捨てる前に見る: aoto のものでないものがあれば、断って、音も記録も残す。
#[test]
fn a_foreign_file_stops_a_discard_before_anything_is_gone() {
    let place = Place::new("take-ds-store");
    let takes = place.takes();
    record(&Disk, &takes);
    let before = takes.read(NAME).expect("read");
    let foreign = place.path().join(".DS_Store");
    std::fs::write(&foreign, "Finder").expect("write");
    let error = takes.discard(&Disk, NAME).expect_err("foreign");
    assert!(
        matches!(&error, TakeError::Foreign { path, .. } if *path == foreign),
        "{error}"
    );
    assert_eq!(takes.read(NAME).expect("read"), before);
    std::fs::remove_file(&foreign).expect("remove");
    takes.discard(&Disk, NAME).expect("discard");
}

/// 何も変えずに断ったのと、捨てたが片づけ終えていないのは、どこで失敗しても取り違えない。
#[test]
fn a_discard_that_fails_says_whether_the_take_is_gone() {
    let (mut refused, mut unfinished) = (0, 0);
    for at in 0..8 {
        for after in [false, true] {
            let place = Place::new("take-says");
            record(&Disk, &place.takes());
            let faulty = Faulty::new(Fault::Crash { at, after });
            let Err(error) = place.takes().discard(&faulty, NAME) else {
                continue;
            };
            let whole = matches!(
                place.takes().read(NAME),
                Ok(take) if take.state == TakeState::Finished && take.frames == 260
            );
            assert_eq!(
                matches!(error, TakeError::Unfinished { .. }),
                !whole,
                "{at} {after}: {error}"
            );
            *(if whole { &mut refused } else { &mut unfinished }) += 1;
        }
    }
    assert!(refused > 0 && unfinished > 4, "{refused} {unfinished}");
}

/// 欠けの行だけが壊れても、欠けがあったことは分かる: 録り終えた行が全部を持っている。録り終えていなければ、記録に穴があると言う。
#[test]
fn a_lost_gap_line_never_turns_silence_into_sound() {
    let place = Place::new("take-hole");
    record(&Disk, &place.takes());
    let log = place.path().join("take.log");
    let text = std::fs::read_to_string(&log).expect("log");
    let broken: Vec<String> = text
        .lines()
        .map(|line| {
            if line.contains("{\"gap\"") {
                line.replace(':', ";")
            } else {
                line.to_owned()
            }
        })
        .collect();
    assert_ne!(broken.join("\n"), text.trim_end());
    std::fs::write(&log, broken.join("\n")).expect("write");
    let take = place.takes().read(NAME).expect("read");
    assert_eq!(
        (take.state, &take.gaps[..], take.unexplained),
        (TakeState::Finished, &[GAP][..], false)
    );
    let unfinished: Vec<String> = broken
        .iter()
        .filter(|line| !line.contains("finished"))
        .cloned()
        .collect();
    std::fs::write(&log, unfinished.join("\n")).expect("write");
    let take = place.takes().read(NAME).expect("read");
    assert_eq!((take.frames, take.unexplained), (260, true));
    let whole: Vec<&str> = text
        .lines()
        .filter(|line| !line.contains("finished"))
        .collect();
    std::fs::write(&log, whole.join("\n")).expect("write");
    let take = place.takes().read(NAME).expect("read");
    assert_eq!((&take.gaps[..], take.unexplained), (&[GAP][..], false));
}

/// 音が短くなっていたら、周も、あるところまで。
#[test]
fn a_shortened_sound_shortens_the_turns() {
    let place = Place::new("take-short");
    record(&Disk, &place.takes());
    let audio = File::options()
        .write(true)
        .open(place.path().join("audio.pcm"));
    audio.expect("audio").set_len(130 * 8).expect("cut");
    let take = place.takes().read(NAME).expect("read");
    let finished = take.finished.expect("finished");
    assert_eq!((take.frames, finished.frames), (130, 130));
    let [turn] = finished.turns[..] else {
        panic!("{:?}", finished.turns);
    };
    assert_eq!((turn.frames, turn.complete, turn.beats), (130, false, 0.5));
    assert_eq!(finished.summary.clip, Some(turn));
    // 100 からの欠けも、130 まで。その先は、なくなったところ。
    let gap = |at, frames, why| TakeGap { at, frames, why };
    assert_eq!(
        take.gaps,
        [
            gap(100, 30, GapReason::Overrun),
            gap(130, 130, GapReason::Cut)
        ]
    );
}

/// 書ききれなかった書き込みのあとに、続きを書かない: 音の位置がずれる。
#[test]
fn nothing_is_written_after_a_write_that_failed() {
    let place = Place::new("take-retry");
    let clean = Faulty::new(Fault::None);
    record(&clean, &place.takes());
    let writes = |log: &[Op]| log.iter().filter(|op| **op == Op::Write).count();
    let first = clean
        .log()
        .iter()
        .enumerate()
        .filter(|(_, op)| **op == Op::Write)
        .map(|(at, _)| at)
        .nth(1)
        .expect("the first sound");
    place.takes().discard(&Disk, NAME).expect("discard");
    let faulty = Faulty::new(Fault::Fail {
        at: first,
        after: false,
    });
    let mut writing = place.takes().begin(&faulty, NAME, &about()).expect("begin");
    writing.samples(&sound(0..60)).expect_err("full");
    let before = writes(&faulty.log());
    writing.samples(&sound(60..120)).expect_err("closed");
    writing.gap(&GAP).expect_err("closed");
    writing.checkpoint().expect_err("closed");
    assert_eq!(writes(&faulty.log()), before);
    assert_eq!(writing.durable(), 0);
    writing.finish(&SUMMARY, &[], &[]).expect("finish");
    assert_eq!(place.takes().read(NAME).expect("read").frames, 0);
}

/// 置き場を作ったあとの、親のフォルダの書き出しが失敗したら、次に開くときに書き出す。
#[test]
fn opening_again_makes_the_folder_durable_when_the_first_time_failed() {
    let place = Place::new("take-parent");
    let failing = Faulty::new(Fault::Fail {
        at: 0,
        after: false,
    });
    place.recovery.takes(&failing).expect_err("sync");
    let again = Faulty::new(Fault::None);
    place.recovery.takes(&again).expect("takes");
    assert_eq!(again.log(), [Op::SyncDir]);
}

/// 録り終えた行の書き出しだけが失敗しても、届いた音は残る。
#[test]
fn a_finish_that_cannot_be_made_durable_is_reported_and_keeps_the_sound() {
    let clean = Place::new("take-finish-clean");
    let counting = Faulty::new(Fault::None);
    record(&counting, &clean.takes());
    let place = Place::new("take-finish");
    let faulty = Faulty::new(Fault::Fail {
        at: counting.log().len() - 1,
        after: false,
    });
    assert_eq!(attempt(&faulty, &place.takes()), (260, true, false));
    assert_eq!(place.takes().read(NAME).expect("read").frames, 260);
}

/// 読む上限より長い記録は、途中までを読んで済ませない: 最後の印が、上限の先にある。
#[test]
fn a_log_longer_than_can_be_read_is_not_half_read() {
    let place = Place::new("take-log-long");
    let takes = place.takes();
    let mut writing = takes.begin(&Disk, NAME, &about()).expect("begin");
    write(&mut writing).expect("write");
    drop(writing);
    let log = File::options()
        .write(true)
        .open(place.path().join("take.log"));
    let log = log.expect("log");
    log.set_len(64 * 1024 * 1024 + 1).expect("grow");
    takes.read(NAME).expect_err("too long");
    assert_eq!(
        takes
            .list(&Progress::default())
            .expect("list")
            .unreadable
            .len(),
        1
    );
}
