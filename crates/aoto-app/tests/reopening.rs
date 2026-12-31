//! 起動のときに開き直せなかった、前回のプロジェクトの断り ([`aoto_app::App::could_not_reopen`])。

#![cfg(test)]

use aoto_app::App;
use aoto_core::{Command, Session};
use aoto_ipc::{Expected, NotReopened, Request, View, WhyNotReopened};

fn note() -> NotReopened {
    NotReopened {
        path: "/Music/night.aoto".to_owned(),
        why: WhyNotReopened::Missing,
    }
}

/// 空のプロジェクトに、断りの付いたアプリ。
fn noted() -> App {
    let mut app = App::new(Session::default(), |_| {});
    let before = app.view();
    let told = app.could_not_reopen(before.document, note());
    let told = told.expect("told").as_news();
    // 変わるのは、断りと通し番号だけ。取り消す段も増えない。
    let expected = View {
        not_reopened: Some(note()),
        sequence: before.sequence + 1,
        ..before
    };
    assert_eq!(told, expected);
    assert!(app.execute(&Request::dispatch(Command::Undo)).is_err());
    app
}

#[test]
fn only_what_replaces_or_saves_the_document_takes_the_note_away() {
    let dir = std::env::temp_dir().join(format!("aoto-app-reopening-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let expected = Expected::NOTHING;
    let path = dir.join("saved.aoto");
    let save = Request::Save {
        path: Some(path.clone()),
        overwrite: None,
        expected,
    };
    let open = Request::Open { path, expected };
    for ends in [save, open, Request::New { expected }] {
        let mut app = noted();
        // 編集も、取り消しも、やり直しも、鳴らすことも、別の文書にはしない。
        for command in [
            Command::TempoSet { bpm: 99.0 },
            Command::Undo,
            Command::Redo,
            Command::TransportStart,
        ] {
            let view = app.execute(&Request::dispatch(command)).expect("command");
            assert_eq!(view.not_reopened, Some(note()));
        }
        let view = app.execute(&ends).expect("the request");
        assert_eq!(view.not_reopened, None, "{ends:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_document_that_is_no_longer_the_one_of_the_start_gets_no_note() {
    let mut app = App::new(Session::default(), |_| {});
    let start = app.view().document;
    let expected = Expected::NOTHING;
    let view = app.execute(&Request::New { expected }).expect("new");
    assert!(app.could_not_reopen(start, note()).is_none());
    assert_eq!(app.view(), view);
}

#[test]
fn taking_back_unsaved_work_takes_the_note_away() {
    let dir = std::env::temp_dir().join(format!("aoto-app-taken-back-{}", std::process::id()));
    let start = || App::with_recovery(Session::default(), &dir, |_| {});
    let mut before = start();
    let edit = Request::dispatch(Command::TempoSet { bpm: 99.0 });
    before.execute(&edit).expect("edit");
    // 保存せずに終わった。
    drop(before);

    let mut app = start();
    let left = app.view();
    let journal = left.recovery.first().expect("work left behind").journal;
    let told = app.could_not_reopen(left.document, note());
    assert_eq!(told.expect("told").as_news().not_reopened, Some(note()));
    let view = app.execute(&Request::Recover {
        journal,
        force: false,
        expected: Expected::NOTHING,
    });
    let view = view.expect("recover");
    assert_eq!((view.project.tempo, view.not_reopened), (99.0, None));
    let _ = std::fs::remove_dir_all(dir);
}
