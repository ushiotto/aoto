//! 記録の頭を書いているあいだも、アプリは止まらない。

use std::sync::mpsc::Receiver;
use std::time::Duration;

use aoto_app::Writing;
use aoto_core::{Command, Session};
use aoto_ipc::{Protection, Request};

use super::answers::{handle, reply_to_cli};
use super::audio_devices::mock::Mock;
use super::preferences::Preferences;
use super::{jobs, AppState, Controller};

/// 記録のフォルダを使う、起動直後と同じ状態。書くスレッドはない: 渡されたものは、テストが書く。
fn state(name: &str) -> (AppState, Receiver<Writing>, aoto_cases::Folder) {
    let dir = aoto_cases::Folder::new(&format!("journalist-{name}"));
    let audio = Controller::new(Mock::default(), Preferences::nowhere(), || 0);
    let state = AppState::starting_from(Session::demo(), audio, Ok(&dir.join("recovery")));
    let (state, writings) = state.with_journalist();
    (state, writings, dir)
}

fn tempo(bpm: f64) -> Request {
    Request::dispatch(Command::TempoSet { bpm })
}

#[test]
fn others_go_on_while_the_first_edit_waits_for_its_journal() {
    let (state, writings, _dir) = state("wait");
    std::thread::scope(|scope| {
        let edit = scope.spawn(|| handle(&state, &tempo(90.0), jobs::From::Cli));
        let writing = writings
            .recv_timeout(Duration::from_secs(10))
            .expect("begun");
        // 書いているあいだに、ほかの口から来たものは進む。
        let shown = handle(&state, &Request::Show, jobs::From::Window).expect("show");
        assert!(shown.dirty);
        let launch = Request::dispatch(Command::TransportStart);
        handle(&state, &launch, jobs::From::Window).expect("start");
        assert!(!edit.is_finished(), "the edit is not answered yet");

        state.journal_through(writing);
        let view = edit.join().expect("join").expect("the edit");
        assert_eq!(view.protection, Protection::Protected);
    });
}

#[test]
fn an_edit_is_answered_when_the_thread_that_writes_dies() {
    let (state, writings, _dir) = state("dies");
    std::thread::scope(|scope| {
        let edit = scope.spawn(|| handle(&state, &tempo(90.0), jobs::From::Cli));
        drop(
            writings
                .recv_timeout(Duration::from_secs(10))
                .expect("begun"),
        );
        let view = edit.join().expect("join").expect("the edit");
        assert!(matches!(view.protection, Protection::Degraded { .. }));
    });
    // スレッドは、もう受け取らない。次の編集は、自分で書く。
    drop(writings);
    let view = handle(&state, &tempo(91.0), jobs::From::Cli).expect("the edit");
    assert_eq!(view.protection, Protection::Protected);
}

/// 書く途中で panic しても、スレッドは残る ([`super::background`])。次の編集は、また錠の外で書き始める。
#[test]
fn after_a_writing_is_lost_the_next_edit_begins_the_journal_again() {
    let (state, writings, _dir) = state("again");
    let next = || writings.recv_timeout(Duration::from_secs(10));
    std::thread::scope(|scope| {
        let edit = scope.spawn(|| handle(&state, &tempo(90.0), jobs::From::Cli));
        drop(next().expect("begun"));
        let view = edit.join().expect("join").expect("the edit");
        assert!(matches!(view.protection, Protection::Degraded { .. }));

        let edit = scope.spawn(|| handle(&state, &tempo(91.0), jobs::From::Cli));
        state.journal_through(next().expect("begun again"));
        let view = edit.join().expect("join").expect("the edit");
        assert_eq!(view.protection, Protection::Protected);
    });
}

/// 画面に先に知らせる編集も、落ちても戻ると決まるまでは、知らせない。
#[test]
fn the_window_does_not_hear_of_an_edit_before_its_journal_is_safe() {
    let (state, writings, _dir) = state("told");
    let (told, heard) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let edit = scope.spawn(|| {
            let tell = |view: aoto_ipc::Numbered| told.send(view).expect("heard");
            drop(reply_to_cli(&state, &tempo(90.0), tell, |_| {}));
        });
        let writing = writings
            .recv_timeout(Duration::from_secs(10))
            .expect("begun");
        let early = heard.recv_timeout(Duration::from_millis(500));
        assert!(early.is_err(), "told before the journal was written");
        state.journal_through(writing);
        edit.join().expect("join");
        let view = heard.try_recv().expect("told");
        assert_eq!(view.protection, Protection::Protected);
        assert!(heard.try_recv().is_err(), "told once");
    });
}
