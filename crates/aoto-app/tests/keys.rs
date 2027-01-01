//! キーの割り当ての依頼: プロジェクトを変えず、断る理由を値で言い、プロジェクトが壊れていても通ること。

#![cfg(test)]

use aoto_app::{refusal, App, Error, KeyHome, ProjectFile};
use aoto_core::{Command, Revision, Session};
use aoto_ipc::{AppReason, Expected, KeyReport, Request, View};

const ANY: Expected = Expected::NOTHING;

struct Workspace {
    dir: aoto_cases::Folder,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = aoto_cases::Folder::new(&format!("keys-{name}"));
        Self { dir }
    }

    fn home(&self) -> KeyHome {
        KeyHome::at(&self.dir.join("keys.json"))
    }

    fn app(&self) -> App {
        App::with_recovery(Session::demo(), &self.dir.join("recovery"), |_| {})
            .with_keys(Ok(self.home()))
    }
}

fn set(operation: &str, keys: &[&str], take: bool) -> Request {
    Request::KeysSet {
        operation: operation.to_owned(),
        keys: keys.iter().map(ToString::to_string).collect(),
        take,
        expected: ANY,
    }
}

fn reset(operation: Option<&str>) -> Request {
    Request::KeysReset {
        operation: operation.map(Into::into),
        take: false,
        expected: ANY,
    }
}

fn report(view: View) -> KeyReport {
    *view.keys.expect("a report")
}

fn keys_of(report: &KeyReport, operation: &str) -> Vec<String> {
    let row = report
        .operations
        .iter()
        .find(|row| row.operation == operation);
    row.expect("the operation").keys.clone()
}

fn reason(error: &Error) -> AppReason {
    *refusal(error).app.expect("a reason as a value")
}

#[test]
fn changing_a_key_leaves_the_project_and_its_history_alone() {
    let here = Workspace::new("project");
    let mut app = here.app();
    let before = app.execute(&Request::Show).expect("show");
    let after = app.execute(&set("save", &["cmd+b"], false)).expect("set");
    assert_eq!(
        (after.revision, after.dirty, &after.project),
        (before.revision, before.dirty, &before.project)
    );
    assert_eq!(keys_of(&report(after), "save"), ["cmd+b"]);
    assert!(app.execute(&Request::Show).expect("show").keys.is_none());
}

/// アプリと CLI は、同じファイルを、頼まれるたびに読む。
#[test]
fn the_window_and_the_file_mode_see_each_other_at_once() {
    let here = Workspace::new("both");
    let mut app = here.app();
    let file = ProjectFile::at(&here.dir.join("none.aoto")).with_keys(Ok(here.home()));
    file.answer(&set("save", &["cmd+b"], false)).expect("set");
    let seen = app.execute(&Request::Keys).expect("show");
    assert_eq!(keys_of(&report(seen), "save"), ["cmd+b"]);
    app.execute(&reset(None)).expect("reset");
    let seen = file.answer(&Request::Keys).expect("show");
    assert_eq!(keys_of(&report(seen), "save"), ["cmd+s"]);
}

#[test]
fn every_refusal_says_why_as_a_value() {
    let here = Workspace::new("reasons");
    let mut app = here.app();
    let mut refused = |request: &Request| reason(&app.execute(request).expect_err("refused"));
    let taken = refused(&set("save", &["cmd+d"], false));
    let AppReason::KeyTaken { key, holders } = taken else {
        panic!("{taken:?}");
    };
    assert_eq!(key, "cmd+d");
    assert!(
        !holders.is_empty() && holders.iter().all(|own| own.fixed.is_none()),
        "{holders:?}"
    );
    let found = refused(&set("save", &["cmd+z"], true));
    assert!(matches!(found, AppReason::KeyReserved { .. }), "{found:?}");
    let found = refused(&set("cancel", &["cmd+j"], false));
    assert!(matches!(found, AppReason::KeyIsFixed { .. }), "{found:?}");
    let found = refused(&set("save", &["alt+s"], false));
    assert!(matches!(found, AppReason::BadKey { .. }), "{found:?}");
    std::fs::write(here.dir.join("keys.json"), "{").expect("write");
    let found = refused(&set("save", &["cmd+j"], false));
    assert!(
        matches!(found, AppReason::KeysUnreadable { .. }),
        "{found:?}"
    );
}

#[test]
fn a_broken_project_and_a_broken_file_of_keys_do_not_stop_a_full_reset() {
    let here = Workspace::new("broken");
    let project = here.dir.join("broken.aoto");
    std::fs::write(&project, "not a project").expect("write");
    std::fs::write(here.dir.join("keys.json"), "{").expect("write");
    let file = ProjectFile::at(&project).with_keys(Ok(here.home()));
    assert!(report(file.answer(&Request::Keys).expect("show"))
        .unreadable
        .is_some());
    let done = report(file.answer(&reset(None)).expect("reset"));
    let kept = done.kept.expect("the old file");
    assert_eq!(std::fs::read_to_string(kept).expect("kept"), "{");
    file.answer(&set("save", &["cmd+b"], false)).expect("set");
    assert_eq!(
        std::fs::read_to_string(&project).expect("project"),
        "not a project"
    );
}

/// 文書を名指した依頼は、その文書でなければ通らない。ファイルに頼むときも。
#[test]
fn a_named_document_is_checked_before_a_key_changes() {
    let here = Workspace::new("expected");
    let naming = |document, revision: Revision| Request::KeysSet {
        operation: "save".to_owned(),
        keys: vec!["cmd+b".to_owned()],
        take: false,
        expected: Expected {
            document: Some(document),
            revision: Some(revision),
        },
    };
    let another = naming(aoto_ipc::DocumentId::named(b"another"), 0.into());
    here.app().execute(&another).expect_err("another document");
    let path = here.dir.join("song.aoto");
    let mut session = Session::demo();
    session
        .dispatch(&Command::TempoSet { bpm: 91.0 })
        .expect("an edit");
    let now = session.revision();
    aoto_file::save(&path, &session, aoto_file::Belief::Unchecked).expect("save");
    let file = ProjectFile::at(&path).with_keys(Ok(here.home()));
    file.answer(&another).expect_err("another document");
    assert!(!here.dir.join("keys.json").exists());
    let this = aoto_app::file_document(&path);
    file.answer(&naming(this, 9.into()))
        .expect_err("another revision");
    let done = file.answer(&naming(this, now));
    assert_eq!(keys_of(&report(done.expect("this one")), "save"), ["cmd+b"]);
}

#[test]
fn an_app_without_a_place_for_the_keys_says_so() {
    let mut app = App::new(Session::default(), |_| {});
    let refused = app.execute(&Request::Keys).expect_err("no place");
    assert!(matches!(refused, Error::NoKeys(_)), "{refused:?}");
}
