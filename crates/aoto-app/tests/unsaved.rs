//! 保存していない作業と、ほかの書き手の保存を、失わないこと。
//!
//! - 保存の競合: アプリが開いているファイルを、ほかの aoto が書き換えたあとの保存は、黙って上書きせずに断る。
//! - 復旧用の記録: アプリが落ちても (ここでは、後始末なしにアプリを捨てる)、次の起動で、最後に通った編集までを取り戻せる。
//!
//! 性質としての検査 (どんな依頼の並びでも、失敗は何も変えない・記録はいまの状態と同じ) は `execute.rs` にある。
//! ここは、起きたことの順を決めた例。

#![cfg(test)]

use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_app::{
    execute_on_file, App, Error, Order, ProtectionWatch, PENDING_LIMIT_BYTES, SYNC_EVERY,
};
use aoto_core::{Command, Session};
use aoto_file::recovery::{COUNTED_BYTES_EACH, COUNTED_BYTES_TOTAL};
use aoto_file::{Belief, Dir, Disk, FileError, Files, Replace};
use aoto_ipc::{
    DiskRefusal, Expected, Failure, FileIdentity, Protection, Recoverable, RecoveredWork, Request,
    Response, View,
};
use aoto_props::{Op, Over};
use serde_json::{json, Value};

/// テスト 1 つぶんのフォルダ: プロジェクトを置く場所と、復旧用の記録を置く場所。
struct Workspace {
    dir: aoto_cases::Folder,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = aoto_cases::Folder::new(&format!("unsaved-{name}"));
        std::fs::create_dir_all(dir.join("projects")).expect("dir");
        Self { dir }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join("projects").join(name)
    }

    fn recovery(&self) -> PathBuf {
        self.dir.join("recovery")
    }

    /// デモを保存したプロジェクトファイル。
    fn song(&self) -> PathBuf {
        let path = self.file("song.aoto");
        aoto_file::save(&path, &Session::demo(), Belief::Unchecked).expect("save");
        path
    }

    /// 復旧用の記録のフォルダにある、記録のファイルの名前。
    fn journals(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.recovery())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".journal"))
            .collect();
        names.sort();
        names
    }

    /// 起動したアプリ (前の起動の記録があれば、それが並ぶ)。
    fn app(&self) -> App {
        let app = App::with_recovery(Session::demo(), &self.recovery(), |_| {});
        assert_eq!(app.protection(), Protection::Protected);
        app
    }
}

/// 前の起動が残した作業が、1 つも並んでいないこと。
const NONE: [Recoverable; 0] = [];

fn tempo(bpm: f64) -> Request {
    Request::Dispatch {
        command: Command::TempoSet { bpm },
        expected: Expected::NOTHING,
        gesture: None,
    }
}

fn open(path: &Path) -> Request {
    Request::Open {
        path: path.to_owned(),
        expected: Expected::NOTHING,
    }
}

/// 保存。`overwrite` は、確かめたうえで置き換える版の指紋 (断りの `found`)。
fn save(path: Option<&Path>, overwrite: Option<&FileIdentity>) -> Request {
    Request::Save {
        path: path.map(Path::to_owned),
        overwrite: overwrite.cloned(),
        expected: Expected::NOTHING,
    }
}

fn recover(journal: &Recoverable, force: bool) -> Request {
    Request::Recover {
        journal: journal.journal,
        force,
        expected: Expected::NOTHING,
    }
}

fn discard(journal: &Recoverable) -> Request {
    Request::RecoveryDiscard {
        journal: journal.journal,
        expected: Expected::NOTHING,
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

/// 保存される形 (プロジェクト・履歴・revision・次に配る ID)。
fn saved_form(session: &Session) -> String {
    aoto_file::format::encode(session).expect("encode")
}

/// 断られた依頼は、文書も、表示も、ディスクのファイルも変えない。返すのは、その断り。
fn refused(app: &mut App, request: &Request, file: &Path) -> Error {
    let (document, view) = (app.document().clone(), app.view());
    let bytes = std::fs::read(file).ok();
    let error = app.execute(request).expect_err("通ってしまいました");
    assert_eq!(
        (app.document(), app.view()),
        (&document, view),
        "{request:?}: {error}"
    );
    assert_eq!(std::fs::read(file).ok(), bytes, "{request:?}: {error}");
    error
}

/// いまディスクにある `file` の指紋 (依頼と応答での形)。
fn identity_of(file: &Path) -> FileIdentity {
    let found = aoto_file::identity_at(file).expect("read").expect("a file");
    FileIdentity {
        bytes: found.bytes(),
        sha256: found.sha256(),
    }
}

/// 競合として断られ、CLI にも画面にも、その種類で伝わる。返すのは、断りの文と、そのときディスクにあった版の指紋。
fn conflict_with(app: &mut App, request: &Request, file: &Path) -> (String, Option<FileIdentity>) {
    let error = refused(app, request, file);
    assert!(error.is_conflict(), "{request:?}: {error}");
    let (message, found) = (error.to_string(), error.found());
    assert_eq!(aoto_app::refusal(&error).found, found);
    assert_eq!(
        aoto_app::response(&Err(error)),
        Response::Error(Failure::Conflict {
            message: message.clone(),
            found: found.clone(),
        })
    );
    (message, found)
}

fn conflict(app: &mut App, request: &Request, file: &Path) -> String {
    conflict_with(app, request, file).0
}

// 独立レビュー (#79) の再現: 同じ曲を revision 0 から、ファイルの編集で 130 BPM、アプリで 140 BPM にして、アプリが保存すると、
// どちらも成功して 130 が黙って消えた。
#[test]
fn a_save_over_a_file_that_someone_else_saved_in_between_is_refused_and_overwrites_only_on_purpose()
{
    let workspace = Workspace::new("conflict");
    let song = workspace.song();
    let mut app = workspace.app();
    run(&mut app, &open(&song));
    execute_on_file(&song, &tempo(130.0)).expect("the other writer");
    run(&mut app, &tempo(140.0));

    let (message, found) = conflict_with(&mut app, &save(None, None), &song);
    assert!(
        message.contains("changed since it was read") && message.contains("--overwrite sha256:"),
        "{message}"
    );
    // 断りには、そのときディスクにあった版の指紋が付く。
    let found = found.expect("the version on disk");
    assert_eq!(found, identity_of(&song));
    assert!(message.contains(&found.to_string()), "{message}");
    assert!(
        app.document().dirty(),
        "保存していない変更は、保存していないまま"
    );
    assert_eq!(
        aoto_file::load(&song)
            .expect("load")
            .project()
            .tempo_at_start(),
        130.0
    );
    // 場所を言っても同じ (開いているファイルへの保存)。
    conflict(&mut app, &save(Some(&song), None), &song);

    // 置き換えられるのは、確かめた版だけ。確かめたあとで、また誰かが保存していたら、また断る (新しい版の指紋を付けて)。
    execute_on_file(&song, &tempo(135.0)).expect("the other writer, again");
    let (_, newer) = conflict_with(&mut app, &save(None, Some(&found)), &song);
    let newer = newer.expect("the newer version");
    assert_ne!(newer, found);
    assert_eq!(
        aoto_file::load(&song)
            .expect("load")
            .project()
            .tempo_at_start(),
        135.0
    );
    // 指紋として読めないものは、競合ではなく、書き方の誤り。
    let garbage = FileIdentity {
        bytes: 1,
        sha256: "zz".to_owned(),
    };
    let error = refused(&mut app, &save(None, Some(&garbage)), &song);
    assert!(matches!(error, Error::InvalidIdentity(_)), "{error}");

    // 確かめた版の指紋を添えれば、通る。そのあとは、ふつうの保存も通る。
    assert!(!run(&mut app, &save(None, Some(&newer))).dirty);
    assert_eq!(
        aoto_file::load(&song)
            .expect("load")
            .project()
            .tempo_at_start(),
        140.0
    );
    run(&mut app, &tempo(150.0));
    assert!(!run(&mut app, &save(None, None)).dirty);

    // 開き直せば、相手の保存した中身から続けられる。
    execute_on_file(&song, &tempo(160.0)).expect("the other writer");
    run(&mut app, &open(&song));
    assert_eq!(app.document().session().project().tempo_at_start(), 160.0);
    run(&mut app, &tempo(170.0));
    run(&mut app, &save(None, None));
}

// 独立レビュー (#89) の再現: 保存ダイアログで空いている名前を選んだあと、ファイルモードの CLI がそこに曲を作り、
// 画面の保存が「上書きする」印つきで届くと、CLI の曲が消えた。別の場所への保存は、上書きの印なしで送られ、
// そこにファイルがあれば断る。置き換えるには、確かめた版の指紋が要る。
#[test]
fn a_save_to_another_place_never_replaces_a_file_that_is_already_there_unless_told_to() {
    let workspace = Workspace::new("save-as");
    let (song, other) = (workspace.song(), workspace.file("other.aoto"));
    let mut app = workspace.app();
    run(&mut app, &open(&song));
    run(&mut app, &tempo(140.0));

    // 保存先を選んだときには、そこにファイルはなかった。選んだあとで、ほかの aoto がそこに曲を作った。
    assert!(!other.exists());
    execute_on_file(&other, &tempo(77.0)).expect("another aoto");
    let theirs = std::fs::read(&other).expect("read");
    let (message, found) = conflict_with(&mut app, &save(Some(&other), None), &other);
    assert!(message.contains("already a file"), "{message}");
    assert_eq!(std::fs::read(&other).expect("read"), theirs);
    assert_eq!(app.document().path(), Some(song.as_path()));
    let found = found.expect("what is there");
    assert_eq!(found, identity_of(&other));
    // 開いていたファイルが消えていても、黙って作り直さない。なくなったものに、置き換える版はない。
    std::fs::remove_file(&song).expect("remove");
    let (message, gone) = conflict_with(&mut app, &save(None, None), &song);
    assert!(message.contains("removed or moved"), "{message}");
    assert_eq!(gone, None);

    // 確かめた版が、確かめたあとで替わっていたら、置き換えない。
    execute_on_file(&other, &tempo(78.0)).expect("another aoto, again");
    let (_, newer) = conflict_with(&mut app, &save(Some(&other), Some(&found)), &other);
    // 確かめた版のままなら通り、そこが開いているファイルになる。
    let view = run(&mut app, &save(Some(&other), newer.as_ref()));
    assert_eq!((view.path.as_deref(), view.dirty), (other.to_str(), false));
    assert_eq!(
        aoto_file::load(&other)
            .expect("load")
            .project()
            .tempo_at_start(),
        140.0
    );
    // まだない場所への保存は、何も言わなくても通る。同じ中身がもうある場所も、誰の変更も消さないので通る。
    run(&mut app, &save(Some(&song), None));
    run(&mut app, &save(Some(&other), None));
}

#[test]
fn a_save_waits_only_so_long_for_a_writer_that_holds_the_file_and_then_changes_nothing() {
    let workspace = Workspace::new("locked");
    let song = workspace.song();
    let holder = File::options()
        .write(true)
        .open(workspace.file(".song.aoto.lock"))
        .expect("lock file");
    holder.lock().expect("lock");
    let wait = std::time::Duration::from_millis(10);
    let error = aoto_file::save_with(&Disk, wait, &song, &Session::default(), Belief::Unchecked)
        .expect_err("locked");
    let error = Error::File(error);
    assert!(error.is_locked() && !error.is_conflict(), "{error}");
    let message = error.to_string();
    assert_eq!(
        aoto_app::response(&Err(error)),
        Response::Error(Failure::Locked { message })
    );
    assert_eq!(aoto_file::load(&song).expect("load"), Session::demo());
}

/// 落ちる前のアプリがしていた作業: `song` を開いて、テンポを 3 度変え、1 度取り消した。返すのは、落ちる直前のセッション。
fn work_then_crash(workspace: &Workspace, song: &Path) -> Session {
    let mut app = workspace.app();
    run(&mut app, &open(song));
    for bpm in [100.0, 110.0, 120.0] {
        run(&mut app, &tempo(bpm));
    }
    run(
        &mut app,
        &Request::Dispatch {
            command: Command::Undo,
            expected: Expected::NOTHING,
            gesture: None,
        },
    );
    assert!(app.document().dirty());
    // 後始末なしに終わる (保存も、記録の片付けもしない)。
    app.document().session().clone()
}

/// 何も変えない編集は、保存したままの文書を「変更あり」にせず、記録も始めない。始まっている記録には書く: 当て直せば、revision まで同じ。
#[test]
fn an_edit_that_changes_nothing_leaves_a_saved_document_saved_and_an_unsaved_one_unsaved() {
    let workspace = Workspace::new("same");
    let song = workspace.song();
    let mut app = workspace.app();
    run(&mut app, &save(Some(&song), None));
    let now = app.document().session().project().tempo_at_start();
    let view = run(&mut app, &tempo(now));
    assert!(!view.dirty);
    assert_eq!(workspace.journals(), Vec::<String>::new());
    assert!(run(&mut app, &tempo(now + 1.0)).dirty);
    assert_eq!(workspace.journals().len(), 1);
    assert!(run(&mut app, &tempo(now + 1.0)).dirty);
    let lost = app.document().session().clone();
    drop(app);
    let mut app = workspace.app();
    let view = run(&mut app, &Request::Show);
    run(&mut app, &recover(&view.recovery[0], false));
    assert_eq!(saved_form(app.document().session()), saved_form(&lost));
}

#[test]
fn after_a_crash_the_next_run_reports_the_unsaved_work_and_recovers_exactly_the_last_edit() {
    let workspace = Workspace::new("recover");
    let song = workspace.song();
    let lost = work_then_crash(&workspace, &song);
    assert_eq!(workspace.journals().len(), 1);
    assert_eq!(aoto_file::load(&song).expect("load"), Session::demo());

    // 次の起動。開いているのは別の (まだ保存していない) 文書で、前の起動の作業が、どのファイルのものかと一緒に並ぶ。
    let mut app = workspace.app();
    let view = run(&mut app, &Request::Show);
    let [found] = &view.recovery[..] else {
        panic!("前の起動の作業が 1 つ並ぶはず: {:?}", view.recovery);
    };
    assert_eq!(
        (found.path.as_deref(), found.current, &found.problem),
        (song.to_str(), false, &None)
    );
    // そのファイルを開くと、「この文書の、保存していない作業がある」になる。開いただけでは、当てない。
    let view = run(&mut app, &open(&song));
    assert!(view.recovery[0].current && !view.dirty);
    assert_eq!(app.document().session(), &Session::demo());

    // 取り戻す。落ちる直前の状態そのもの: プロジェクトも、Undo / Redo の履歴も、revision も、次に配る ID も。
    let before = app.document().clone();
    let view = run(&mut app, &recover(found, false));
    let document = app.document();
    assert_eq!(saved_form(document.session()), saved_form(&lost));
    assert_eq!(
        (document.path(), document.dirty(), view.dirty),
        (Some(song.as_path()), true, true)
    );
    assert_ne!(
        (document.id(), document.generation()),
        (before.id(), before.generation())
    );
    assert!(view.recovery.is_empty(), "取り戻した作業は、もう並ばない");
    // 取り戻した文書の記録が、前の起動の記録に替わって残る (また落ちても、失わない)。
    assert_eq!(workspace.journals(), [format!("{}.journal", document.id())]);

    // 履歴は続いている: やり直せて、ファイルと同じ状態まで取り消せば「変更なし」に戻る。
    let step = |command| Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    };
    assert_eq!(
        run(&mut app, &step(Command::Redo)).project.tempo_at_start(),
        120.0
    );
    for _ in 0..3 {
        run(&mut app, &step(Command::Undo));
    }
    assert!(!app.document().dirty());
    assert_eq!(
        app.document().session().project(),
        Session::demo().project()
    );
    run(&mut app, &step(Command::Redo));
    // ファイルは、作業をしたときの中身のままなので、ふつうに保存できる。保存したら、記録は要らない。
    assert!(!run(&mut app, &save(None, None)).dirty);
    assert_eq!(workspace.journals(), Vec::<String>::new());
}

#[test]
fn unsaved_work_whose_file_has_changed_is_never_applied_silently() {
    let workspace = Workspace::new("mismatch");
    let song = workspace.song();
    let lost = work_then_crash(&workspace, &song);
    // 落ちたあとで、ほかの aoto がファイルを書き換えた。
    execute_on_file(&song, &tempo(66.0)).expect("the other writer");

    let mut app = workspace.app();
    let found = run(&mut app, &open(&song)).recovery[0].clone();
    let journals = workspace.journals();
    let message = conflict(&mut app, &recover(&found, false), &song);
    assert!(
        message.contains("has changed since") && message.contains("--force"),
        "{message}"
    );
    assert_eq!(
        workspace.journals(),
        journals,
        "断られた記録は、そのまま残る"
    );
    assert_eq!(app.view().recovery, std::slice::from_ref(&found));

    // それでも取り戻すと言えば、取り戻せる。ファイルと同じ状態はどこにもないので、どこまで取り消しても「変更あり」。
    run(&mut app, &recover(&found, true));
    assert_eq!(saved_form(app.document().session()), saved_form(&lost));
    while app.document().session().undo_depth() > 0 {
        assert!(app.document().dirty());
        run(
            &mut app,
            &Request::Dispatch {
                command: Command::Undo,
                expected: Expected::NOTHING,
                gesture: None,
            },
        );
    }
    assert!(app.document().dirty());
    // 保存も、黙っては上書きしない。
    let (_, found) = conflict_with(&mut app, &save(None, None), &song);
    assert_eq!(
        aoto_file::load(&song)
            .expect("load")
            .project()
            .tempo_at_start(),
        66.0
    );
    run(&mut app, &save(None, found.as_ref()));
    assert_eq!(workspace.journals(), Vec::<String>::new());
}

/// プロジェクトのドライブがない・答えないなら、断る理由はそれで、何も変えない。見ずに取り戻すと言えば、ドライブに触らずに取り戻せて、別の場所に
/// 保存できる。
#[test]
fn unsaved_work_is_recovered_without_the_drive_of_its_project() {
    for silent in [false, true] {
        let workspace = Workspace::new("no-drive");
        let song = workspace.song();
        let lost = work_then_crash(&workspace, &song);
        let away = workspace.dir.join("unplugged");
        std::fs::rename(workspace.dir.join("projects"), &away).expect("unplugged");

        let mut app = workspace.app();
        let found = app.view().recovery[0].clone();
        let before = (saved_form(app.document().session()), workspace.journals());
        let request = recover(&found, false);
        let ahead = app.ahead(&request).expect("something to read");
        let fetched = ahead.read_by(|look| {
            if !silent {
                look.run();
            }
            !silent
        });
        let order = Order::with(&request, Some(fetched));
        let refused = app.execute_apart(order).wait().expect_err("no drive");
        let expected = if silent {
            DiskRefusal::NotAnswering
        } else {
            DiskRefusal::Gone
        };
        assert!(
            matches!(&refused, Error::ProjectNotRead { why, path, .. } if *why == expected && *path == song),
            "{refused}"
        );
        assert!(refused.to_string().contains("--force"), "{refused}");
        let after = (saved_form(app.document().session()), workspace.journals());
        assert_eq!(after, before);

        let request = recover(&found, true);
        let ahead = app.ahead(&request).expect("something to read");
        let fetched = ahead.read_by(|_| panic!("the drive was looked at"));
        let order = Order::with(&request, Some(fetched));
        let view = app.execute_apart(order).wait().expect("recovered");
        assert!(view.dirty);
        assert_eq!(saved_form(app.document().session()), saved_form(&lost));
        let elsewhere = workspace.dir.join("elsewhere.aoto");
        assert!(!run(&mut app, &save(Some(&elsewhere), None)).dirty);
        // もとの場所にあったものは、そのまま。
        assert_eq!(
            saved_form(&aoto_file::load(&away.join("song.aoto")).expect("load")),
            saved_form(&Session::demo())
        );
    }
}

#[test]
fn unsaved_work_can_be_discarded_and_unknown_or_unreadable_work_is_refused() {
    let workspace = Workspace::new("discard");
    let song = workspace.song();
    work_then_crash(&workspace, &song);
    std::fs::write(
        workspace.recovery().join("0000000000000000.7.journal"),
        "not a journal",
    )
    .expect("damaged");

    let mut app = workspace.app();
    let listed = run(&mut app, &Request::Show).recovery;
    let [damaged, found] = &listed[..] else {
        panic!("{listed:?}");
    };
    assert!(damaged.problem.is_some() && damaged.path.is_none() && !damaged.current);

    // 読めない記録は取り戻せないが、捨てられる。ない記録は、取り戻すことも捨てることもできない。
    let error = refused(&mut app, &recover(damaged, true), &song);
    assert!(
        matches!(error, Error::File(FileError::Recovery(_))),
        "{error}"
    );
    assert_eq!(app.view().recovery, listed);
    let nothing = Recoverable {
        journal: app.document().id(),
        ..found.clone()
    };
    for request in [recover(&nothing, true), discard(&nothing)] {
        let error = refused(&mut app, &request, &song);
        assert!(matches!(error, Error::NoSuchJournal { .. }), "{error}");
    }
    // 記録を置かないアプリには、取り戻すものがない。
    let mut plain = App::new(Session::demo(), |_| {});
    assert!(matches!(
        plain.execute(&discard(found)),
        Err(Error::NoSuchJournal { .. })
    ));

    // 捨てても、いまの文書は変わらない。通し番号は進む。
    let (document, sequence) = (app.document().clone(), app.view().sequence);
    let view = run(&mut app, &discard(damaged));
    assert_eq!((app.document(), view.sequence), (&document, sequence + 1));
    assert_eq!(view.recovery, std::slice::from_ref(found));
    assert_eq!(run(&mut app, &discard(found)).recovery, NONE);
    assert_eq!(workspace.journals(), Vec::<String>::new());
}

#[test]
fn saving_opening_and_starting_anew_drop_the_journal_of_the_work_they_end() {
    let workspace = Workspace::new("forget");
    let song = workspace.song();
    let mut app = workspace.app();
    // 編集していない文書に、記録はない。再生も、記録を作らない。
    run(&mut app, &Request::Show);
    let launch = Request::Dispatch {
        command: Command::SceneLaunch { scene: 1.into() },
        expected: Expected::NOTHING,
        gesture: None,
    };
    run(&mut app, &launch);
    assert_eq!(workspace.journals(), Vec::<String>::new());

    let new = Request::New {
        expected: Expected::NOTHING,
    };
    let other = workspace.file("other.aoto");
    let ends = [save(Some(&other), None), open(&song), new];
    for (end, bpm) in ends.into_iter().zip([123.0, 124.0, 125.0]) {
        run(&mut app, &tempo(bpm));
        assert_eq!(workspace.journals().len(), 1, "{end:?}");
        // 通らなかった依頼は、記録を消さない。
        assert!(app.execute(&open(&workspace.file("missing.aoto"))).is_err());
        assert_eq!(workspace.journals().len(), 1, "{end:?}");
        run(&mut app, &end);
        assert_eq!(workspace.journals(), Vec::<String>::new(), "{end:?}");
    }
    // どれも、前の起動の作業としては残らない。
    drop(app);
    assert_eq!(workspace.app().view().recovery, NONE);
}

/// 終える依頼 (窓を閉じる、`aoto --live quit`) が通ったら、作業は終わっている: 保存してあるか、捨てると書いてあった。
/// 断られた依頼は、記録に触らない (保存していない作業は、アプリが落ちても取り戻せるまま)。
#[test]
fn a_quit_that_went_through_leaves_no_journal_and_a_refused_one_keeps_it() {
    let workspace = Workspace::new("quit");
    let quit = |discard| Request::Quit {
        discard,
        expected: Expected::NOTHING,
    };
    let mut app = workspace.app();
    run(&mut app, &tempo(123.0));
    assert_eq!(workspace.journals().len(), 1);
    let refused = app.execute(&quit(false)).expect_err("dirty");
    assert!(matches!(refused, Error::UnsavedChanges), "{refused:?}");
    assert_eq!(workspace.journals().len(), 1, "断られたら、記録は残る");
    // 落ちたのなら、次の起動が取り戻せる。
    drop(app);
    let mut app = workspace.app();
    assert_eq!(app.view().recovery.len(), 1);
    let left = app.view().recovery.first().cloned().expect("left");
    run(&mut app, &discard(&left));

    // 捨てると書いた依頼が通ったら、次の起動に、捨てた作業は並ばない。
    run(&mut app, &tempo(124.0));
    assert_eq!(workspace.journals().len(), 1);
    run(&mut app, &quit(true));
    assert_eq!(workspace.journals(), Vec::<String>::new());
    drop(app);
    assert_eq!(workspace.app().view().recovery, NONE);

    // 保存してから終えたときも、同じ。
    let mut app = workspace.app();
    run(&mut app, &tempo(125.0));
    run(&mut app, &save(Some(&workspace.file("kept.aoto")), None));
    run(&mut app, &tempo(126.0));
    run(
        &mut app,
        &Request::Dispatch {
            command: Command::Undo,
            expected: Expected::NOTHING,
            gesture: None,
        },
    );
    assert!(!app.view().dirty);
    run(&mut app, &quit(false));
    assert_eq!(workspace.journals(), Vec::<String>::new());
}

/// レビュー (#93): 終える依頼が通ったあと、プロセスが終わるまでのあいだに届いた編集が通り、書き留められもせずに失われた。
/// 終えると決めたら、そのあとの変更も、もう 1 度の終了も、種類つきで断る。読むのは、いつでもできる。
#[test]
fn nothing_changes_after_a_quit_was_granted_and_a_second_quit_is_refused() {
    let workspace = Workspace::new("granted");
    let quit = |discard| Request::Quit {
        discard,
        expected: Expected::NOTHING,
    };
    // 変更がないまま終えるときも、変更を捨てて終えるときも、同じ。
    for discarding in [false, true] {
        let mut app = workspace.app();
        if discarding {
            run(&mut app, &tempo(124.0));
        }
        run(&mut app, &quit(discarding));
        let granted = app.view();
        for late in [
            tempo(137.0),
            save(Some(&workspace.file("late.aoto")), None),
            Request::New {
                expected: Expected::NOTHING,
            },
            quit(false),
            quit(true),
        ] {
            let error = app.execute(&late).expect_err("the app is ending");
            assert_eq!(
                aoto_app::refusal(&error).kind.name(),
                "quitting",
                "{late:?}: {error}"
            );
            assert_eq!(run(&mut app, &Request::Show), granted, "{late:?}");
        }
        assert!(!workspace.file("late.aoto").exists());
    }
}

/// 終えると決めたのに、プロセスを終えられなかったら: また使えて、捨てるはずだった変更も、また書き留められている。
#[test]
fn an_app_that_could_not_exit_takes_requests_again_and_journals_what_it_still_holds() {
    let workspace = Workspace::new("resume");
    let discard_and_quit = Request::Quit {
        discard: true,
        expected: Expected::NOTHING,
    };
    let mut app = workspace.app();
    run(&mut app, &tempo(124.0));
    run(&mut app, &discard_and_quit);
    assert_eq!(workspace.journals(), Vec::<String>::new());
    app.resume();
    assert_eq!(
        workspace.journals().len(),
        1,
        "編集する前から、守られている"
    );
    assert_eq!(app.protection(), Protection::Protected);
    let held = run(&mut app, &tempo(137.0));
    drop(app);
    // 落ちても、取り戻せる。
    let mut app = workspace.app();
    let left = app.view().recovery.first().cloned().expect("left");
    let recovered = run(
        &mut app,
        &Request::Recover {
            journal: left.journal,
            force: false,
            expected: Expected::NOTHING,
        },
    );
    assert_eq!(recovered.project, held.project);

    // 変更がなければ、記録も作らない。終えると決めていないアプリには、何もしない。
    run(&mut app, &save(Some(&workspace.file("kept.aoto")), None));
    app.resume();
    run(&mut app, &discard_and_quit);
    app.resume();
    assert_eq!(workspace.journals(), Vec::<String>::new());
}

#[test]
fn a_second_app_on_the_same_recovery_folder_runs_without_a_journal_and_touches_nothing() {
    let workspace = Workspace::new("two-apps");
    let mut first = workspace.app();
    run(&mut first, &tempo(123.0));
    let journals = workspace.journals();

    let mut second = App::with_recovery(Session::demo(), &workspace.recovery(), |_| {});
    let Protection::Off { reason } = second.protection() else {
        panic!("{:?}", second.protection());
    };
    assert!(reason.contains("another aoto app"), "{reason}");
    // 生きているアプリの記録を、前の起動の作業として並べない。編集しても、記録を書かない。
    assert_eq!(second.view().recovery, NONE);
    run(&mut second, &tempo(99.0));
    assert_eq!(workspace.journals(), journals);
    // 先のアプリが終われば、次の起動はフォルダを使える。
    drop((first, second));
    assert_eq!(workspace.app().view().recovery.len(), 1);
}

/// 操作を数え、頼まれたら書き込みに失敗するファイルシステム。
#[derive(Clone, Default)]
struct Counting {
    syncs: Arc<AtomicUsize>,
    writes: Arc<AtomicUsize>,
    full: Arc<AtomicBool>,
    fail_sync: Arc<AtomicBool>,
}

aoto_props::files!(Counting);
impl Over for Counting {
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        if self.full.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        self.writes.fetch_add(1, Ordering::Relaxed);
        Disk.write(file, bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        if self.fail_sync.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("the disk does not answer"));
        }
        self.syncs.fetch_add(1, Ordering::Relaxed);
        Disk.sync(file)
    }
}

#[test]
fn every_edit_reaches_the_journal_before_the_answer_and_the_disk_every_few_edits_or_on_flush() {
    let workspace = Workspace::new("window");
    let files = Counting::default();
    let on = files.clone();
    let mut app = App::with_recovery_on(Session::demo(), &workspace.recovery(), on, |_| {});
    let counts = || {
        (
            files.writes.load(Ordering::Relaxed),
            files.syncs.load(Ordering::Relaxed),
        )
    };
    let journal = || workspace.recovery().join(&workspace.journals()[0]);
    let journalled = || aoto_file::recovery::read(&journal()).expect("read");

    // 最初の編集で記録を始める: いまの状態を書いて、fsync する。
    // (フォルダを作ったことの書き出しは、フォルダの書き出し。ここで数えているのは、ファイルの書き出し。)
    run(&mut app, &tempo(100.0));
    assert_eq!(counts(), (1, 1));
    // そのあとの編集は、依頼に答える前に 1 行ずつ書く (プロセスが落ちても残る)。fsync は SYNC_EVERY 個ごと。
    let every = usize::try_from(SYNC_EVERY).expect("fits");
    for edit in 1..=2 * every {
        run(&mut app, &tempo(100.0 + edit as f64));
        assert_eq!(counts(), (1 + edit, 1 + edit / every), "{edit} 個めの編集");
        let read = journalled();
        assert_eq!(
            saved_form(&read.session),
            saved_form(app.document().session())
        );
        assert_eq!(read.entries, edit as u64);
    }
    // 通らなかった依頼と、読むだけの依頼は、何も書かない。
    assert!(app
        .execute(&Request::Dispatch {
            command: Command::Redo,
            expected: Expected::NOTHING,
            gesture: None,
        })
        .is_err());
    run(&mut app, &Request::Show);
    assert_eq!(counts(), (1 + 2 * every, 3));
    // 編集が続かないときは、アプリ本体が時間で書き出す。書き出すものがなければ、何もしない。
    run(&mut app, &tempo(90.0));
    app.flush();
    app.flush();
    assert_eq!(counts(), (2 + 2 * every, 4));

    // 記録を書けなくても、編集は通る。書けなかったことは、その編集の答えに出る。記録は、書けていたところまでを保っている。
    let kept = saved_form(app.document().session());
    files.full.store(true, Ordering::Relaxed);
    let view = run(&mut app, &tempo(91.0));
    assert_eq!(view.project.tempo_at_start(), 91.0);
    let Protection::Degraded { reason } = &view.protection else {
        panic!("{:?}", view.protection);
    };
    assert!(reason.contains("journal"), "{reason}");
    assert_eq!(saved_form(&journalled().session), kept);
    // 書けるようになったら、次の編集で、いまの状態から記録を作り直す。
    files.full.store(false, Ordering::Relaxed);
    let view = run(&mut app, &tempo(92.0));
    assert_eq!(view.protection, Protection::Protected);
    let read = journalled();
    assert_eq!(
        (saved_form(&read.session), read.entries),
        (saved_form(app.document().session()), 0)
    );
}

// 独立レビュー (#89): 記録が止まっても、利用者には分からなかった (空きがなくても編集は通り、次の何かが通ると理由は消えた。
// 2 つめのアプリは、ずっと記録なしで動いた)。守りの状態は、どの答えにも出る。弱まったら、記録が働いていると
// 確かめ直せるまで (いまの状態を新しく書いて、ディスクに届かせるまで) 戻らない。
#[test]
fn every_answer_says_whether_unsaved_edits_are_journalled_and_a_fault_stays_until_journalling_works_again(
) {
    let workspace = Workspace::new("protection");
    let song = workspace.song();
    let files = Counting::default();
    let mut app = App::with_recovery_on(
        Session::demo(),
        &workspace.recovery(),
        files.clone(),
        |_| {},
    );
    let state = |app: &App| {
        let view = app.view();
        // 画面の表示にも、CLI への応答にも、同じ状態が出る。
        let Response::Ok(answer) = aoto_app::response(&Ok(view.clone())) else {
            panic!("an answer");
        };
        assert_eq!(
            (&answer.protection, app.protection()),
            (&view.protection, view.protection.clone())
        );
        view.protection
    };
    assert_eq!(state(&app), Protection::Protected);
    run(&mut app, &open(&song));
    run(&mut app, &tempo(100.0));
    assert_eq!(state(&app), Protection::Protected);

    // 空きがなくなった。編集は通るが、書き留められていない。
    files.full.store(true, Ordering::Relaxed);
    let view = run(&mut app, &tempo(101.0));
    let degraded = view.protection.clone();
    assert!(
        matches!(&degraded, Protection::Degraded { reason } if reason.contains("no storage space")),
        "{degraded:?}"
    );
    // 空きが戻っても、ほかの依頼がいくつ通っても、記録を書き直せるまでは「守られている」と言わない:
    // 読むだけの依頼、再生、時間での書き出し、通らなかった依頼。
    files.full.store(false, Ordering::Relaxed);
    run(&mut app, &Request::Show);
    app.flush();
    let launch = Request::Dispatch {
        command: Command::SceneLaunch { scene: 1.into() },
        expected: Expected::NOTHING,
        gesture: None,
    };
    run(&mut app, &launch);
    assert!(app.execute(&open(&workspace.file("missing.aoto"))).is_err());
    assert_eq!(state(&app), degraded);
    // 保存は、始める前に、いまの状態を記録として書き直す (そのあと、記録は消える)。
    let saved = run(&mut app, &save(None, None));
    assert_eq!(
        (saved.protection, saved.dirty),
        (Protection::Protected, false)
    );
    assert_eq!(workspace.journals(), Vec::<String>::new());
    assert_eq!(
        run(&mut app, &tempo(102.0)).protection,
        Protection::Protected
    );

    // 時間での書き出しが失敗しても、同じ。
    files.fail_sync.store(true, Ordering::Relaxed);
    run(&mut app, &tempo(103.0));
    app.flush();
    assert!(matches!(state(&app), Protection::Degraded { .. }));
    files.fail_sync.store(false, Ordering::Relaxed);
    app.flush();
    assert!(matches!(state(&app), Protection::Degraded { .. }));
    assert_eq!(
        run(&mut app, &tempo(104.0)).protection,
        Protection::Protected
    );

    // 同じフォルダを使う 2 つめのアプリは、書き留めていない。そのことが、最初の答えから出る。
    let mut second = App::with_recovery(Session::demo(), &workspace.recovery(), |_| {});
    let off = run(&mut second, &tempo(99.0)).protection;
    assert!(
        matches!(&off, Protection::Off { reason } if reason.contains("another aoto app")),
        "{off:?}"
    );
    // 記録のフォルダなしで起動したアプリ (フォルダを決められなかった理由は、アプリ本体が渡す)。
    let plain = App::new(Session::demo(), |_| {});
    assert!(
        matches!(plain.protection(), Protection::Off { reason } if reason.contains("without a recovery folder"))
    );
    let homeless = App::unprotected(Session::demo(), "HOME is not set", |_| {});
    assert_eq!(
        homeless.view().protection,
        Protection::Off {
            reason: "HOME is not set".to_owned()
        }
    );
}

/// 決めた番号の操作 (`arm` してから数えて) で失敗するファイルシステム。`after` なら、その操作をしてから失敗を返す。
#[derive(Clone, Default)]
struct FailingAt {
    /// 失敗させる操作の番号 + 1。0 なら、失敗させない。
    at: Arc<AtomicUsize>,
    after: Arc<AtomicBool>,
    seen: Arc<AtomicUsize>,
}

impl FailingAt {
    fn arm(&self, at: usize, after: bool) {
        self.seen.store(0, Ordering::Relaxed);
        self.after.store(after, Ordering::Relaxed);
        self.at.store(at + 1, Ordering::Relaxed);
    }

    /// 失敗させるのをやめる。返すのは、`arm` してから頼まれた操作の数。
    fn disarm(&self) -> usize {
        self.at.store(0, Ordering::Relaxed);
        self.seen.load(Ordering::Relaxed)
    }
}

aoto_props::files!(FailingAt);
impl Over for FailingAt {
    fn around<T>(&self, _: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let index = self.seen.fetch_add(1, Ordering::Relaxed);
        if self.at.load(Ordering::Relaxed) != index + 1 {
            return act();
        }
        if self.after.load(Ordering::Relaxed) {
            act()?;
        }
        Err(std::io::ErrorKind::StorageFull.into())
    }
}

/// フォルダの中のファイルの名前と中身。「作れなかった」と言われたのに作れていた書きかけ (空のファイル) は、数えない:
/// 自分のものと分からないので、誰も消さない (`aoto-file/tests/durable/save.rs`)。
fn contents(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .expect("list")
        .flatten()
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read(entry.path()).expect("read"),
            )
        })
        .filter(|(name, content)| !(name.contains(".aoto-tmp-") && content.is_empty()))
        .collect()
}

// 独立レビュー (#89) の再現: フォルダの書き出しに失敗すると、取り戻す依頼は「失敗」と答えたのに記録が 2 つに増え、
// 捨てる依頼は「失敗」と答えたのに記録を消していた (一覧には残り、読めない)。
//
// どの操作の前後で失敗しても、結果は 3 つのどれか:
// - 失敗 (何も変わっていない): フォルダも、一覧も、文書も、もとのまま。
// - 実行されたが、書き出しを確かめられなかった (`not_durable`): 一覧とフォルダは合っている。
// - 通った: 一覧とフォルダは合っている。
#[test]
fn a_recover_or_a_discard_that_fails_at_any_step_leaves_the_folder_and_the_list_as_they_were() {
    for discarding in [false, true] {
        // 失敗を差し込まずに 1 度実行して、操作の数を数える (`NEVER` 番めの操作は来ない)。
        const NEVER: usize = 1_000_000;
        let mut steps = 0;
        let mut outcomes = std::collections::BTreeSet::new();
        for at in std::iter::once(NEVER).chain(0..16) {
            if at != NEVER && at >= steps {
                break;
            }
            for after in [false, true] {
                let what = format!(
                    "{} の操作 {at} の{}で失敗",
                    if discarding {
                        "捨てる"
                    } else {
                        "取り戻す"
                    },
                    if after { "後" } else { "前" }
                );
                let workspace = Workspace::new("recover-fails");
                let song = workspace.song();
                work_then_crash(&workspace, &song);
                let files = FailingAt::default();
                let on = files.clone();
                let mut app =
                    App::with_recovery_on(Session::demo(), &workspace.recovery(), on, |_| {});
                let listed = app.view().recovery;
                let before = (contents(&workspace.recovery()), app.view());
                let request = if discarding {
                    discard(&listed[0])
                } else {
                    recover(&listed[0], false)
                };

                files.arm(at, after);
                let result = app.execute(&request);
                let seen = files.disarm();
                if at == NEVER {
                    result.as_ref().expect("no fault");
                    steps = seen;
                }

                let now = (contents(&workspace.recovery()), app.view());
                // 一覧にあるのは、フォルダにある前の起動の記録だけ。フォルダにあるのは、それと、いまの文書の記録だけ。
                let agree = |current: usize| {
                    let journals = workspace.journals();
                    for listed in &now.1.recovery {
                        assert!(
                            journals.contains(&format!("{}.journal", listed.journal)),
                            "{what}: {listed:?} / {journals:?}"
                        );
                    }
                    assert_eq!(journals.len(), now.1.recovery.len() + current, "{what}");
                };
                match result {
                    Err(error) if error.is_not_durable() => {
                        // 捨てたが、そのことを書き出せなかった。記録は、フォルダにも一覧にもない。種類で、そうと分かる。
                        assert!(discarding, "{what}: {error}");
                        assert_eq!(now.1.recovery, NONE, "{what}");
                        agree(0);
                        assert_eq!(now.1.sequence, before.1.sequence + 1, "{what}");
                        let message = error.to_string();
                        assert_eq!(
                            aoto_app::response(&Err(error)),
                            Response::Error(Failure::NotDurable { message })
                        );
                        outcomes.insert("not durable");
                    }
                    // 失敗と答えたなら、フォルダも、一覧も、文書も、もとのまま。
                    Err(error) => {
                        assert_eq!(now, before, "{what}: {error}");
                        outcomes.insert("failed");
                    }
                    Ok(view) => {
                        assert_eq!(view, now.1, "{what}");
                        agree(usize::from(!discarding));
                        outcomes.insert("done");
                    }
                }
            }
        }
        assert!((2..16).contains(&steps), "失敗を差し込む操作の数: {steps}");
        let expected: &[&str] = if discarding {
            &["done", "failed", "not durable"]
        } else {
            &["done", "failed"]
        };
        assert_eq!(outcomes.into_iter().collect::<Vec<_>>(), expected);
    }
}

// 独立レビュー (#89) の再現: アプリを起動しただけで、復旧用のフォルダにあった関係のない `.unrelated.tmp` が消えた。
// フォルダは 0755、記録は 0644 で、ほかの利用者が履歴ごと読めた。
#[test]
fn the_recovery_folder_is_private_and_files_that_are_not_ours_are_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| std::fs::metadata(path).expect("meta").permissions().mode() & 0o777;
    let workspace = Workspace::new("private");
    let mut app = workspace.app();
    run(&mut app, &tempo(123.0));
    let journal = workspace.recovery().join(&workspace.journals()[0]);
    assert_eq!(
        (mode(&workspace.recovery()), mode(&journal)),
        (0o700, 0o600),
        "復旧用のフォルダと記録は、作ったときから、この利用者だけが読める"
    );
    assert_eq!(mode(&workspace.recovery().join(".lock")), 0o600);
    drop(app);

    // 名前が書きかけに似ているだけのファイルは、消さない。記録の書きかけの形でも、中身が aoto の記録でなければ、消さない。
    // 消すのは、名前の形が合い、中身が aoto の記録として始まっている、止まった自分の書きかけだけ。
    let stem = workspace.journals()[0].clone();
    let strangers = [
        (".unrelated.tmp".to_owned(), "not a journal"),
        (format!(".{stem}.aoto-tmp-1-0"), "not a journal either"),
        (
            ".other.aoto.aoto-tmp-1-0".to_owned(),
            r#"{"format":"aoto-journal""#,
        ),
        ("notes.txt".to_owned(), "mine"),
    ];
    for (name, content) in &strangers {
        std::fs::write(workspace.recovery().join(name), content).expect("write");
    }
    let ours = workspace.recovery().join(format!(".{stem}.aoto-tmp-1-1"));
    std::fs::write(&ours, r#"{"format":"aoto-journal","version":1,"#).expect("write");
    let app = workspace.app();
    assert_eq!(app.view().recovery.len(), 1);
    for (name, content) in &strangers {
        let left = std::fs::read(workspace.recovery().join(name)).expect("still there");
        assert_eq!(left, content.as_bytes(), "{name}");
    }
    assert!(!ours.exists(), "止まった自分の書きかけは片付ける");
}

/// `dir` を記録のフォルダにして起動したアプリが、書き留めない理由。
fn refused_folder(dir: &Path) -> String {
    let app = App::with_recovery(Session::demo(), dir, |_| {});
    match app.protection() {
        Protection::Off { reason } => reason,
        other => panic!("{}: {other:?}", dir.display()),
    }
}

// `AOTO_RECOVERY` が、aoto の記録のためのフォルダでない場所を指していたら、使わない。中のものを片付けもしない。
#[test]
fn a_folder_that_aoto_did_not_make_for_recovery_is_refused_and_nothing_in_it_is_touched() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = Workspace::new("not-dedicated");
    let chmod = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
    };

    // ほかのファイルが入っているフォルダ (書類のフォルダなど)。権限がこの利用者だけでも、使わない。
    let documents = workspace.dir.join("documents");
    std::fs::create_dir(&documents).expect("dir");
    chmod(&documents, 0o700);
    std::fs::write(
        documents.join(".song.journal.aoto-tmp-1-0"),
        r#"{"format":"aoto-journal""#,
    )
    .expect("write");
    std::fs::write(documents.join("0000000000000000.7.journal"), "a journal?").expect("write");
    let before = contents(&documents);
    let reason = refused_folder(&documents);
    assert!(
        reason.contains("other files") && reason.contains("nothing in it was touched"),
        "{reason}"
    );
    assert_eq!(contents(&documents), before);

    // ほかの利用者が読めるフォルダ (空でも)。権限を、あとから変えることもしない。
    let open = workspace.dir.join("open");
    std::fs::create_dir(&open).expect("dir");
    chmod(&open, 0o755);
    let reason = refused_folder(&open);
    assert!(reason.contains("mode 755"), "{reason}");
    assert_eq!(
        std::fs::metadata(&open).expect("meta").permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(contents(&open).len(), 0);

    // フォルダへのシンボリックリンク、ふつうのファイル。
    let real = workspace.dir.join("real");
    drop(App::with_recovery(Session::demo(), &real, |_| {}));
    let link = workspace.dir.join("link");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    let file = workspace.dir.join("file");
    std::fs::write(&file, "x").expect("write");
    for path in [&link, &file] {
        let reason = refused_folder(path);
        assert!(reason.contains("not a folder"), "{reason}");
    }
    // aoto が作ったフォルダは、次の起動でも使える (関係のないファイルが紛れ込んでいても)。
    std::fs::write(real.join(".DS_Store"), "finder").expect("write");
    let app = App::with_recovery(Session::demo(), &real, |_| {});
    assert_eq!(app.protection(), Protection::Protected);
    assert_eq!(
        std::fs::read(real.join(".DS_Store")).expect("read"),
        b"finder"
    );
}

// 独立レビュー (#89) の再現: テンポを 3 度変えた記録の 2 行めのチェックサムを 1 字変えると、3 行めがそろっているのに
// 「revision 1 まで取り戻せた」と答え、もとの記録を消した。
#[test]
fn a_journal_damaged_in_the_middle_is_refused_and_kept_and_a_torn_last_line_is_reported() {
    let workspace = Workspace::new("damaged-middle");
    let song = workspace.song();
    {
        let mut app = workspace.app();
        run(&mut app, &open(&song));
        for bpm in [100.0, 110.0, 120.0] {
            run(&mut app, &tempo(bpm));
        }
    }
    let file = workspace.recovery().join(&workspace.journals()[0]);
    let whole = std::fs::read(&file).expect("read");
    let lines: Vec<&[u8]> = whole.split_inclusive(|byte| *byte == b'\n').collect();
    // 先頭の 2 行と、最初の編集 (記録を始めた編集) のあとの 2 行。
    assert_eq!(lines.len(), 4);
    let second = lines[..2].concat().len();

    // 途中の行 (うしろに行が続いている) が壊れている: 取り戻さずに断る。記録は、そのまま残る。
    let mut damaged = whole.clone();
    damaged[second] ^= 1;
    std::fs::write(&file, &damaged).expect("damage");
    let mut app = workspace.app();
    let listed = app.view().recovery;
    let error = refused(&mut app, &recover(&listed[0], true), &song);
    assert!(
        matches!(&error, Error::File(FileError::Recovery(_)))
            && error.to_string().contains("entries after it"),
        "{error}"
    );
    assert_eq!(std::fs::read(&file).expect("kept"), damaged);
    assert_eq!(app.view().recovery, listed);
    assert_eq!(app.view().recovered, None);
    drop(app);

    // 最後の行だけが欠けている (書いている途中で落ちた): その 1 行を落として取り戻し、落としたことを結果に出す。
    std::fs::write(&file, &whole[..whole.len() - 5]).expect("torn");
    let mut app = workspace.app();
    let listed = app.view().recovery;
    let view = run(&mut app, &recover(&listed[0], false));
    assert_eq!(view.project.tempo_at_start(), 110.0);
    let recovered = RecoveredWork {
        journal: listed[0].journal,
        entries: 1,
        dropped_last_entry: true,
        performance: None,
        notes: None,
    };
    assert_eq!(view.recovered, Some(recovered.clone()));
    // 取り戻した文書であるあいだ、どの答えにも出る。CLI への応答にも。別の文書に替われば、出ない。
    let view = run(&mut app, &tempo(111.0));
    assert_eq!(view.recovered, Some(recovered.clone()));
    let Response::Ok(answer) = aoto_app::response(&Ok(view)) else {
        panic!("an answer");
    };
    assert_eq!(answer.recovered, Some(recovered));
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    assert_eq!(run(&mut app, &new).recovered, None);
}

// 置き換えは済んだが、フォルダの書き出しが失敗した保存。「失敗」ではなく、「実行されたが、書き出しを確かめられなかった」
// と種類で分かる (同じコマンドをもう 1 度実行させない)。アプリが覚えている中身は、ディスクにいまあるものと合っている
// (次の保存が、自分の書き込みと競合しない)。
#[test]
fn a_save_that_replaced_the_file_but_could_not_flush_the_folder_says_so_and_the_next_save_passes() {
    // 最後の操作 (フォルダを書き出す) の番号。はじめの 2 つは、保存の始まりを記録に書いて、書き出すところ。
    // 何もない場所には、作る・書き留めを作る・書き留める・書く・書き出す・置く、の次。
    // もとのファイルがあれば、書き足す・入れ替える・もとの版を消す、の次。
    for (save_as, sync_dir) in [(false, 10), (true, 8)] {
        let workspace = Workspace::new("not-durable");
        let song = workspace.song();
        let target = if save_as {
            workspace.file("other.aoto")
        } else {
            song.clone()
        };
        let files = FailingAt::default();
        let mut app = App::with_recovery_on(
            Session::demo(),
            &workspace.recovery(),
            files.clone(),
            |_| {},
        );
        run(&mut app, &open(&song));
        let before = run(&mut app, &tempo(140.0));

        files.arm(sync_dir, false);
        let error = app
            .execute(&save(Some(&target), None))
            .expect_err("not durable");
        files.disarm();
        assert!(
            error.is_not_durable() && !error.is_conflict(),
            "{save_as}: {error}"
        );
        let message = error.to_string();
        assert!(
            message.contains("WAS replaced") && message.contains("Do not run the command again"),
            "{message}"
        );
        assert_eq!(
            aoto_app::response(&Err(error)),
            Response::Error(Failure::NotDurable { message })
        );

        // ファイルは、もう新しい中身。アプリは、それを開いているファイルとして覚えている。保存済みとは言わない。
        assert_eq!(
            aoto_file::load(&target)
                .expect("load")
                .project()
                .tempo_at_start(),
            140.0
        );
        let view = app.view();
        assert_eq!(
            (view.path.as_deref(), view.dirty, view.sequence),
            (target.to_str(), true, before.sequence + 1),
            "{save_as}"
        );
        // いま落ちても、記録は、ディスクにいまある中身から続くものとして取り戻せる (--force は要らない)。
        let journals = workspace.journals();
        assert_eq!(journals.len(), 1);
        let journalled = aoto_file::recovery::read(&workspace.recovery().join(&journals[0]))
            .expect("the journal");
        assert_eq!(
            (journalled.origin.path.as_deref(), journalled.origin.base),
            (
                Some(target.as_path()),
                aoto_file::identity_at(&target).expect("read")
            ),
            "{save_as}"
        );

        // 編集を挟んでも、次の保存は、自分の書き込みと競合しない。通れば、保存済み。
        run(&mut app, &tempo(141.0));
        let view = run(&mut app, &save(None, None));
        assert_eq!((view.path.as_deref(), view.dirty), (target.to_str(), false));
        assert_eq!(
            aoto_file::load(&target)
                .expect("load")
                .project()
                .tempo_at_start(),
            141.0
        );
        assert_eq!(workspace.journals(), Vec::<String>::new());
    }
}

// 前の起動の記録は、取り戻すか捨てるまで残す。数に上限がないので、合計の大きさに上限を置く:
// 超えているあいだは、新しい編集を書き留めず、いちばん古い記録の名前と合計を理由にして知らせる。黙って消さない。
#[test]
fn previous_journals_over_the_size_limit_are_reported_oldest_first_and_never_removed_silently() {
    let workspace = Workspace::new("limit");
    let song = workspace.song();
    work_then_crash(&workspace, &song);
    let real = workspace.journals()[0].clone();
    // 大きな記録 (中身のない、長さだけのファイル)。いちばん古い。
    let (old, big) = ("0000000000000000.3.journal", "0000000000000000.4.journal");
    let hour = std::time::Duration::from_secs(3600);
    for (name, bytes, age) in [(old, 1024, 2 * hour), (big, PENDING_LIMIT_BYTES, hour)] {
        let file = File::create(workspace.recovery().join(name)).expect("create");
        file.set_len(bytes).expect("a sparse file");
        file.set_modified(std::time::SystemTime::now() - age)
            .expect("time");
    }

    let mut app = App::with_recovery(Session::demo(), &workspace.recovery(), |_| {});
    let view = app.view();
    // 一覧には、記録ごとの大きさと、合計が出る。
    let sizes: Vec<u64> = view.recovery.iter().map(|listed| listed.bytes).collect();
    let real_bytes = std::fs::metadata(workspace.recovery().join(&real))
        .expect("meta")
        .len();
    assert_eq!(view.recovery.len(), 3);
    assert!(
        sizes.contains(&1024)
            && sizes.contains(&PENDING_LIMIT_BYTES)
            && sizes.contains(&real_bytes)
    );
    assert_eq!(view.recovery_bytes, 1024 + PENDING_LIMIT_BYTES + real_bytes);
    let Response::Ok(answer) = aoto_app::response(&Ok(view.clone())) else {
        panic!("an answer");
    };
    assert_eq!(answer.recovery_bytes, view.recovery_bytes);
    // 上限を超えている: 起動したときから、そう言う。いちばん古い記録の名前と、合計が理由に入っている。
    let Protection::Degraded { reason } = &view.protection else {
        panic!("{:?}", view.protection);
    };
    assert!(
        reason.contains("0000000000000000.3")
            && reason.contains(&view.recovery_bytes.to_string())
            && reason.contains("Nothing was removed"),
        "{reason}"
    );
    // 編集は通るが、書き留めない。記録は 1 つも消えない。
    let view = run(&mut app, &tempo(99.0));
    assert!(matches!(view.protection, Protection::Degraded { .. }));
    let mut names = workspace.journals();
    names.sort();
    assert_eq!(names, [old.to_owned(), big.to_owned(), real.clone()]);

    // 捨てて上限を下回れば、次の編集から、また書き留める。
    let big = view
        .recovery
        .iter()
        .find(|listed| listed.bytes == PENDING_LIMIT_BYTES)
        .expect("the big one");
    let view = run(&mut app, &discard(big));
    assert_eq!(view.recovery_bytes, 1024 + real_bytes);
    let view = run(&mut app, &tempo(98.0));
    assert_eq!(view.protection, Protection::Protected);
    assert_eq!(workspace.journals().len(), 3);
}

// 時間での書き出しだけが失敗すると、依頼への答えが無いので、画面は次の答えまで知らなかった (#87)。
// 変わったときに 1 度だけ知らせ、同じ状態のあいだは黙っている。
#[test]
fn a_change_of_protection_without_a_request_is_told_exactly_once() {
    let workspace = Workspace::new("watch");
    let files = Counting::default();
    let mut app = App::with_recovery_on(
        Session::demo(),
        &workspace.recovery(),
        files.clone(),
        |_| {},
    );
    let mut watch = ProtectionWatch::START;
    run(&mut app, &tempo(100.0));
    let shown = run(&mut app, &tempo(101.0));
    assert_eq!(watch.flush(&mut app), None);

    run(&mut app, &tempo(102.0));
    files.fail_sync.store(true, Ordering::Relaxed);
    let change = watch.flush(&mut app).expect("the flush failed");
    assert!(matches!(&change.protection, Protection::Degraded { .. }));
    // どの表示のあとのことかが分かる (古い知らせが、あとの表示を上書きしない)。
    assert_eq!(
        (change.document, change.sequence),
        (shown.document, shown.sequence + 1)
    );
    for _ in 0..3 {
        assert_eq!(watch.flush(&mut app), None);
    }

    files.fail_sync.store(false, Ordering::Relaxed);
    run(&mut app, &tempo(103.0));
    let again = watch.flush(&mut app).expect("journalled again");
    assert_eq!(again.protection, Protection::Protected);
    assert_eq!(watch.flush(&mut app), None);

    // 弱まり、編集で戻り (その答えには「守られている」と出る)、見張りが見る前に、また時間での書き出しだけが失敗した。
    // 前に知らせたものと同じ状態でも、画面が見ているのは「守られている」なので、もう 1 度知らせる。
    files.fail_sync.store(true, Ordering::Relaxed);
    run(&mut app, &tempo(104.0));
    assert!(watch.flush(&mut app).is_some());
    files.fail_sync.store(false, Ordering::Relaxed);
    let shown = run(&mut app, &tempo(105.0));
    assert_eq!(shown.protection, Protection::Protected);
    run(&mut app, &tempo(106.0));
    files.fail_sync.store(true, Ordering::Relaxed);
    let change = watch.flush(&mut app).expect("the flush failed again");
    assert!(matches!(&change.protection, Protection::Degraded { .. }));
    assert_eq!(watch.flush(&mut app), None);
}

// 取り戻すかを決めるための目安: いつの作業で、編集がいくつあるか。
#[test]
fn unsaved_work_is_listed_with_when_it_was_written_and_how_many_edits_it_holds() {
    let workspace = Workspace::new("listed");
    let song = workspace.song();
    let now = || {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970");
        u64::try_from(since.as_millis()).expect("fits")
    };
    let before = now();
    let mut app = workspace.app();
    run(&mut app, &open(&song));
    for bpm in [100.0, 101.0, 102.0] {
        run(&mut app, &tempo(bpm));
    }
    drop(app);
    std::fs::write(
        workspace.recovery().join("0000000000000000.7.journal"),
        "not a journal",
    )
    .expect("damaged");

    let listed = workspace.app().view().recovery;
    let [damaged, found] = &listed[..] else {
        panic!("{listed:?}");
    };
    assert_eq!(
        (edits_of(found), edits_of(damaged)),
        (json!({ "kind": "at_least", "count": 3 }), Value::Null)
    );
    let written = found.modified_ms.expect("a time");
    // ファイルシステムの時刻は、時計より粗いことがある。
    assert!(
        (before.saturating_sub(2000)..=now() + 2000).contains(&written),
        "{written}"
    );
}

/// 一覧に出る編集の数 (CLI の `show` と、画面が受け取る形)。
fn edits_of(listed: &Recoverable) -> Value {
    serde_json::to_value(listed).expect("json")["edits"].take()
}

/// 記録 `file` のうしろを、長さだけ `bytes` まで伸ばす (ディスクは使わない)。
fn stretch(file: &Path, bytes: u64) {
    File::options()
        .write(true)
        .open(file)
        .and_then(|file| file.set_len(bytes))
        .expect("a sparse file");
}

// 独立レビュー (#97) の再現: 先頭の行が正しい記録のうしろが巨大だと、起動のたびに、終わりまで読んでいた。
// 数えるために読む量には、記録ごとと合計の上限がある。超えたら「不明」と言い、取り戻す・捨てるは、選べるまま。
#[test]
fn a_journal_too_large_to_count_is_listed_as_unknown_and_can_still_be_recovered_or_discarded() {
    let workspace = Workspace::new("uncounted");
    let song = workspace.song();
    let lost = work_then_crash(&workspace, &song);
    let journal = workspace.recovery().join(&workspace.journals()[0]);
    let whole = std::fs::read(&journal).expect("read");
    // 編集の行のうしろに、書きかけの長い行 (0 が並ぶ) が付いた。
    stretch(&journal, whole.len() as u64 + COUNTED_BYTES_EACH);

    let mut app = workspace.app();
    let [listed] = &app.view().recovery[..] else {
        panic!("{:?}", app.view().recovery);
    };
    assert_eq!(edits_of(listed), json!({ "kind": "unknown" }));
    assert_eq!(
        (listed.path.as_deref(), &listed.problem),
        (song.to_str(), &None)
    );
    // 数えなかった記録も、取り戻すときは終わりまで読む。落としたのは、書きかけの 1 行だけ。
    let view = run(&mut app, &recover(listed, false));
    assert_eq!(saved_form(app.document().session()), saved_form(&lost));
    let work = view.recovered.expect("recovered");
    assert_eq!((work.entries, work.dropped_last_entry), (3, true));

    // 読めないほど大きければ、途中までを「取り戻せた」とは言わず、断る。記録は残り、捨てられる。
    let workspace = Workspace::new("too-large");
    let song = workspace.song();
    work_then_crash(&workspace, &song);
    let journal = workspace.recovery().join(&workspace.journals()[0]);
    stretch(&journal, 600 * 1024 * 1024);
    let mut app = workspace.app();
    let listed = app.view().recovery[0].clone();
    let error = refused(&mut app, &recover(&listed, false), &song);
    assert!(
        error.to_string().contains("too large to recover"),
        "{error}"
    );
    assert!(journal.exists());
    assert_eq!(run(&mut app, &discard(&listed)).recovery, NONE);
}

// 1 つずつは上限より小さい記録でも、数が多ければ、読む量は増える。合計の上限まで、新しいものから数える。
#[test]
fn the_edits_of_previous_work_are_counted_newest_first_up_to_a_total() {
    let workspace = Workspace::new("total");
    let song = workspace.song();
    work_then_crash(&workspace, &song);
    let first = workspace.recovery().join(&workspace.journals()[0]);
    let start = std::fs::metadata(&first).expect("meta").len();
    stretch(&first, start + COUNTED_BYTES_EACH / 2);
    let fits = COUNTED_BYTES_TOTAL / (COUNTED_BYTES_EACH / 2);
    let now = std::time::SystemTime::now();
    for index in 0..fits + 2 {
        let copy = workspace
            .recovery()
            .join(format!("0000000000000000.{index}.journal"));
        std::fs::copy(&first, &copy).expect("copy");
        File::options()
            .write(true)
            .open(&copy)
            .and_then(|file| {
                file.set_modified(now - std::time::Duration::from_secs(60 * (index + 1)))
            })
            .expect("time");
    }
    std::fs::remove_file(&first).expect("remove");

    let mut listed = workspace.app().view().recovery;
    listed.sort_by_key(|entry| std::cmp::Reverse(entry.modified_ms));
    let unknown = json!({ "kind": "unknown" });
    let known = listed
        .iter()
        .take_while(|entry| edits_of(entry) != unknown)
        .count() as u64;
    assert!((1..=fits).contains(&known), "{known} of {}", listed.len());
    assert!(listed
        .iter()
        .skip(usize::try_from(known).expect("fits"))
        .all(|entry| edits_of(entry) == unknown));
}

/// 曲を入れ替える直前に、ほかの誰かが別の版を書く。戻すときは、`stuck` なら戻せず、違えば、また別の版が置かれる。
#[derive(Clone)]
struct Contested {
    song: PathBuf,
    versions: [Vec<u8>; 2],
    swaps: Arc<AtomicUsize>,
    stuck: bool,
}

aoto_props::files!(Contested);
impl Over for Contested {
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        if replace == Replace::Swap {
            let swap = self.swaps.fetch_add(1, Ordering::Relaxed);
            if swap == 1 && self.stuck {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            if let Some(version) = self.versions.get(swap) {
                let draft = self.song.with_extension("theirs");
                std::fs::write(&draft, version).expect("write");
                std::fs::rename(&draft, &self.song).expect("replace");
            }
        }
        Disk.rename(dir, from, to, replace)
    }
}

// 保存しているあいだに、排他を守らない誰かが書いた。もとの名前に残ったのが誰の版かで、答えの種類が違う: 相手の版なら
// 「競合」(何も保存していない)、自分の版なら「実行されたが、もう 1 度実行しない」。よけた版の場所は、どちらも言う。
#[test]
fn a_save_that_met_another_writer_says_which_version_is_in_place_and_where_the_other_is() {
    for stuck in [false, true] {
        let workspace = Workspace::new("contested");
        let song = workspace.song();
        let versions = [b"their first".to_vec(), b"their second".to_vec()];
        let files = Contested {
            song: song.clone(),
            versions: versions.clone(),
            swaps: Arc::default(),
            stuck,
        };
        let mut app = App::with_recovery_on(Session::demo(), &workspace.recovery(), files, |_| {});
        run(&mut app, &open(&song));
        run(&mut app, &tempo(140.0));
        let error = app.execute(&save(None, None)).expect_err("contested");
        assert_eq!(
            (error.is_conflict(), error.is_not_durable()),
            (!stuck, stuck),
            "{error}"
        );
        let kept = song.with_file_name("song.other-1.aoto");
        assert!(error.to_string().contains("song.other-1.aoto"), "{error}");
        let there = std::fs::read(&song).expect("song");
        let aside = std::fs::read(&kept).expect("kept");
        assert!(app.view().dirty);
        if stuck {
            assert_eq!(aside, versions[0]);
            assert_eq!(
                aoto_file::load(&song)
                    .expect("load")
                    .project()
                    .tempo_at_start(),
                140.0
            );
            // 覚えている中身は、いまディスクにあるもの。次の保存は、自分の書き込みと競合しない。
            assert!(!run(&mut app, &save(None, None)).dirty);
        } else {
            assert_eq!((there, aside), (versions[0].clone(), versions[1].clone()));
            let Response::Error(Failure::Conflict { found, .. }) = aoto_app::response(&Err(error))
            else {
                panic!("a conflict");
            };
            assert_eq!(
                found.map(|found| found.bytes),
                Some(versions[0].len() as u64)
            );
        }
    }
}

/// 途中のテンポの変化は、ファイルの版が上がるまで (#306)、アプリの外に出ない: 保存するファイルにも、復旧用の記録にも、画面に届くものにも。
/// ファイルに手で書いても、読まれない。これが落ちたら、欄を出す前に、版を上げて、移行を書く。
#[test]
fn a_change_of_tempo_leaves_the_app_only_with_a_new_file_version() {
    let change = aoto_core::TempoChange {
        at: aoto_core::Beats::from_f64(4.0).expect("beats"),
        bpm: aoto_core::Bpm::new(61.0625).expect("a tempo"),
    };
    let song = Session::demo().without_history();
    let changing = song.with_tempos(vec![change]).expect("in order");
    assert_ne!(changing.project(), song.project());
    let file = |session: &Session| aoto_file::format::encode(session).expect("encode");
    assert_eq!(file(&changing), file(&song));

    // 手で書いたファイル。断るか、欄を読まないか。
    let mut written: Value = serde_json::from_str(&file(&song)).expect("json");
    let own = json!([{"at": change.at, "bpm": change.bpm}]);
    let found = written.pointer_mut("/payload/project").expect("a project");
    let own = found
        .as_object_mut()
        .expect("fields")
        .insert("tempos".to_owned(), own);
    assert!(own.is_none());
    if let Ok(read) = aoto_file::format::decode(&written.to_string()) {
        assert!(
            *read.project() == *song.project(),
            "手で書いた変化が読まれた"
        );
    }

    // 編集したまま落ちたときの記録と、画面に届くもの。時間を抜いて変化が消えても、答えはそれを言わない。
    let workspace = Workspace::new("tempos");
    let mut app = App::with_recovery(changing, &workspace.recovery(), |_| {});
    let view = app
        .execute(&Request::dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("an edit");
    let answer = serde_json::to_string(&aoto_app::response(&Ok(view.clone()))).expect("json");
    let summary = aoto_ipc::ProjectSummary::of(
        &view.project,
        None,
        &aoto_ipc::Changes::since(view.revision),
    );
    let summary = serde_json::to_string(&summary).expect("json");
    let names = workspace.journals();
    assert_eq!(names.len(), 1);
    let kept = std::fs::read(workspace.recovery().join(&names[0])).expect("the journal");
    let kept = String::from_utf8_lossy(&kept).into_owned();
    for told in [&answer, &summary, &kept] {
        assert!(told.contains("tempo"));
        assert!(!told.contains("tempos") && !told.contains("61.0625"));
    }
}
