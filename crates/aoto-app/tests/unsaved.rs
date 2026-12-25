//! 保存していない作業と、ほかの書き手の保存を、失わないこと。
//!
//! - 保存の競合: アプリが開いているファイルを、ほかの aoto が書き換えたあとの保存は、黙って上書きせずに断る。
//! - 復旧用の記録: アプリが落ちても (ここでは、後始末なしにアプリを捨てる)、次の起動で、最後に通った編集までを取り戻せる。
//!
//! 性質としての検査 (どんな依頼の並びでも、失敗は何も変えない・記録はいまの状態と同じ) は `execute.rs` にある。
//! ここは、起きたことの順を決めた例。

#![cfg(test)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_app::{execute_on_file, App, Error, SYNC_EVERY};
use aoto_core::{Command, Session};
use aoto_file::{Belief, Disk, FileError, Files};
use aoto_ipc::{Expected, Failure, Recoverable, Request, Response, View};

/// テスト 1 つぶんのフォルダ: プロジェクトを置く場所と、復旧用の記録を置く場所。
struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aoto-unsaved-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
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
        assert_eq!(app.recovery_fault(), None);
        app
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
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

fn save(path: Option<&Path>, overwrite: bool) -> Request {
    Request::Save {
        path: path.map(Path::to_owned),
        overwrite,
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

/// 競合として断られ、CLI にも画面にも、その種類で伝わる。
fn conflict(app: &mut App, request: &Request, file: &Path) -> String {
    let error = refused(app, request, file);
    assert!(error.is_conflict(), "{request:?}: {error}");
    let message = error.to_string();
    assert_eq!(
        aoto_app::response(&Err(error)),
        Response::Error(Failure::Conflict {
            message: message.clone()
        })
    );
    message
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

    let message = conflict(&mut app, &save(None, false), &song);
    assert!(
        message.contains("changed since it was read") && message.contains("--overwrite"),
        "{message}"
    );
    assert!(
        app.document().dirty(),
        "保存していない変更は、保存していないまま"
    );
    assert_eq!(aoto_file::load(&song).expect("load").project().tempo, 130.0);
    // 場所を言っても同じ (開いているファイルへの保存)。
    conflict(&mut app, &save(Some(&song), false), &song);

    // 「それでも上書きする」と言えば、通る。そのあとは、ふつうの保存も通る。
    assert!(!run(&mut app, &save(None, true)).dirty);
    assert_eq!(aoto_file::load(&song).expect("load").project().tempo, 140.0);
    run(&mut app, &tempo(150.0));
    assert!(!run(&mut app, &save(None, false)).dirty);

    // 開き直せば、相手の保存した中身から続けられる。
    execute_on_file(&song, &tempo(160.0)).expect("the other writer");
    run(&mut app, &open(&song));
    assert_eq!(app.document().session().project().tempo, 160.0);
    run(&mut app, &tempo(170.0));
    run(&mut app, &save(None, false));
}

#[test]
fn a_save_to_another_place_never_replaces_a_file_that_is_already_there_unless_told_to() {
    let workspace = Workspace::new("save-as");
    let (song, other) = (workspace.song(), workspace.file("other.aoto"));
    aoto_file::save(&other, &Session::default(), Belief::Unchecked).expect("the other document");
    let mut app = workspace.app();
    run(&mut app, &open(&song));
    run(&mut app, &tempo(140.0));

    // ほかの文書のファイル。
    let message = conflict(&mut app, &save(Some(&other), false), &other);
    assert!(message.contains("already a file"), "{message}");
    assert_eq!(app.document().path(), Some(song.as_path()));
    // 開いていたファイルが消えていても、黙って作り直さない。
    std::fs::remove_file(&song).expect("remove");
    let message = conflict(&mut app, &save(None, false), &song);
    assert!(message.contains("removed or moved"), "{message}");

    // 確かめたうえでの上書きは通り、そこが開いているファイルになる。
    let view = run(&mut app, &save(Some(&other), true));
    assert_eq!((view.path.as_deref(), view.dirty), (other.to_str(), false));
    assert_eq!(
        aoto_file::load(&other).expect("load").project().tempo,
        140.0
    );
    // まだない場所への保存は、何も言わなくても通る。同じ中身がもうある場所も、誰の変更も消さないので通る。
    run(&mut app, &save(Some(&song), false));
    run(&mut app, &save(Some(&other), false));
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
    assert_eq!(run(&mut app, &step(Command::Redo)).project.tempo, 120.0);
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
    assert!(!run(&mut app, &save(None, false)).dirty);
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
    conflict(&mut app, &save(None, false), &song);
    assert_eq!(aoto_file::load(&song).expect("load").project().tempo, 66.0);
    run(&mut app, &save(None, true));
    assert_eq!(workspace.journals(), Vec::<String>::new());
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
    for end in [save(Some(&other), true), open(&song), new] {
        run(&mut app, &tempo(123.0));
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

#[test]
fn a_second_app_on_the_same_recovery_folder_runs_without_a_journal_and_touches_nothing() {
    let workspace = Workspace::new("two-apps");
    let mut first = workspace.app();
    run(&mut first, &tempo(123.0));
    let journals = workspace.journals();

    let mut second = App::with_recovery(Session::demo(), &workspace.recovery(), |_| {});
    let fault = second.recovery_fault().expect("no journal").to_owned();
    assert!(fault.contains("another aoto app"), "{fault}");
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
}

impl Files for Counting {
    fn create(&self, path: &Path) -> std::io::Result<File> {
        Disk.create(path)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        if self.full.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        self.writes.fetch_add(1, Ordering::Relaxed);
        Disk.write(file, bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.syncs.fetch_add(1, Ordering::Relaxed);
        Disk.sync(file)
    }

    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        Disk.rename(from, to)
    }

    fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
        Disk.sync_dir(dir)
    }

    fn remove(&self, path: &Path) -> std::io::Result<()> {
        Disk.remove(path)
    }
}

#[test]
fn every_edit_reaches_the_journal_before_the_answer_and_the_disk_every_few_edits_or_on_flush() {
    let workspace = Workspace::new("window");
    let files = Counting::default();
    let on = Box::new(files.clone());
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

    // 記録を書けなくても、編集は通る。書けなかったことは分かり、記録は、書けていたところまでを保っている。
    let kept = saved_form(app.document().session());
    files.full.store(true, Ordering::Relaxed);
    let view = run(&mut app, &tempo(91.0));
    assert_eq!(view.project.tempo, 91.0);
    let fault = app.recovery_fault().expect("a fault").to_owned();
    assert!(fault.contains("journal"), "{fault}");
    assert_eq!(saved_form(&journalled().session), kept);
    // 書けるようになったら、次の編集で、いまの状態から記録を作り直す。
    files.full.store(false, Ordering::Relaxed);
    run(&mut app, &tempo(92.0));
    assert_eq!(app.recovery_fault(), None);
    let read = journalled();
    assert_eq!(
        (saved_form(&read.session), read.entries),
        (saved_form(app.document().session()), 0)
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

    fn run<T>(&self, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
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

impl Files for FailingAt {
    fn create(&self, path: &Path) -> std::io::Result<File> {
        self.run(|| Disk.create(path))
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.run(|| Disk.write(file, bytes))
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.run(|| Disk.sync(file))
    }

    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.run(|| Disk.rename(from, to))
    }

    fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
        self.run(|| Disk.sync_dir(dir))
    }

    fn remove(&self, path: &Path) -> std::io::Result<()> {
        self.run(|| Disk.remove(path))
    }
}

/// フォルダの中のファイルの名前と中身。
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
        .collect()
}

// 独立レビュー (#89) の再現: フォルダの書き出しに失敗すると、取り戻す依頼は「失敗」と答えたのに記録が 2 つに増え、
// 捨てる依頼は「失敗」と答えたのに記録を消していた (一覧には残り、読めない)。
#[test]
fn a_recover_or_a_discard_that_fails_at_any_step_leaves_the_folder_and_the_list_as_they_were() {
    for discarding in [false, true] {
        let mut steps = 1;
        let mut at = 0;
        while at < steps {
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
                let on = Box::new(files.clone());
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
                steps = steps.max(files.disarm());

                let now = (contents(&workspace.recovery()), app.view());
                match result {
                    // 失敗と答えたなら、フォルダも、一覧も、文書も、もとのまま。
                    Err(error) => assert_eq!(now, before, "{what}: {error}"),
                    // 通ったと答えたなら、一覧にあるのは、フォルダにある前の起動の記録だけ。
                    Ok(view) => {
                        let journals = workspace.journals();
                        for listed in &view.recovery {
                            assert!(
                                journals.contains(&format!("{}.journal", listed.journal)),
                                "{what}: {listed:?} / {journals:?}"
                            );
                        }
                        let current = usize::from(!discarding);
                        assert_eq!(journals.len(), view.recovery.len() + current, "{what}");
                    }
                }
            }
            at += 1;
        }
        assert!(steps >= 2, "失敗を差し込む操作がありません");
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
    drop(app);

    // 名前が書きかけに似ているだけのファイルは、消さない。
    let unrelated = workspace.recovery().join(".unrelated.tmp");
    std::fs::write(&unrelated, "not a journal").expect("write");
    let app = workspace.app();
    assert_eq!(app.view().recovery.len(), 1);
    assert_eq!(
        std::fs::read(&unrelated).expect("still there"),
        b"not a journal"
    );
}
