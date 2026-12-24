//! 実行の入口 ([`App::execute`]、[`execute_on_file`]) の決まり。
//!
//! - 失敗した依頼は何も変えない: プロジェクト、再生の状態、未保存の印、ファイルの場所、世代、revision、ディスクのファイル。
//!   ディスクで増えてよいのは、その依頼が排他した場所の lock ファイル (`.<ファイル名>.lock`) だけ。
//!   書きかけを置く名前にもとからあったファイルも変わらない。
//! - 成功した依頼は、その分類が変えてよいものだけを変える。
//! - 鳴らすものが変わりうる依頼のあとは、音を鳴らす側に、いまの文書がちょうど 1 度渡る。

#![cfg(test)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};

use aoto_app::{execute_on_file, App, Document, Error};
use aoto_core::{Command, CommandClass, Project, Runtime, Session};
use aoto_ipc::strategies::any_request;
use aoto_ipc::{Request, RequestClass};
use proptest::prelude::*;

/// ディスクにあるファイルと、その中身。
type Files = BTreeMap<PathBuf, Vec<u8>>;

/// `path` と同じフォルダの、`.<ファイル名><suffix>`。
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let name = path.file_name().expect("file name").to_string_lossy();
    path.with_file_name(format!(".{name}{suffix}"))
}

/// `path` の保存が排他に使うファイル (`docs/architecture.md` の「プロジェクトファイル」)。
fn lock_of(path: &Path) -> PathBuf {
    sibling(path, ".lock")
}

/// `path` の保存が、書きかけを置くのに最初に試す名前
/// (名前が変わったら `aoto-file` の `writing_never_touches_a_file_that_already_has_the_temporary_name` が落ちる)。
fn temporary_of(path: &Path) -> PathBuf {
    sibling(path, &format!(".{}.tmp", std::process::id()))
}

/// 書きかけを置く名前に、もとからあるファイルの中身。
const SOMEONE_ELSES: &str = "someone else's";

/// テスト 1 回ぶんの作業フォルダ。読めないファイル・書けない場所も用意する。
struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aoto-app-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder.aoto")).expect("folder");
        std::fs::create_dir_all(dir.join("read-only")).expect("read-only");
        let workspace = Self { dir };
        std::fs::write(workspace.garbage(), "not json").expect("garbage");
        aoto_file::save(&workspace.read_only(), &Session::demo()).expect("save");
        workspace.set_read_only(true);
        workspace
    }

    fn set_read_only(&self, read_only: bool) {
        let mode = if read_only { 0o555 } else { 0o755 };
        let _ = std::fs::set_permissions(
            self.dir.join("read-only"),
            std::fs::Permissions::from_mode(mode),
        );
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// プロジェクトではない中身のファイル (開けない。保存はできる)。
    fn garbage(&self) -> PathBuf {
        self.file("garbage.aoto")
    }

    /// フォルダがない (開けない。保存もできない)。
    fn missing(&self) -> PathBuf {
        self.file("no-such-folder/song.aoto")
    }

    /// ファイルではなくフォルダ (開けない。保存もできない)。
    fn folder(&self) -> PathBuf {
        self.file("folder.aoto")
    }

    /// 書き込めないフォルダの中の、読めるプロジェクト (開ける。保存はできない)。
    fn read_only(&self) -> PathBuf {
        self.file("read-only/song.aoto")
    }

    /// [`Workspace::paths`] の数。
    const PATHS: usize = 6;

    /// `occupied` が真の場所 ([`Workspace::paths`] の順) で、書きかけを置く名前に別のファイルがある作業フォルダ。
    fn occupied(name: &str, occupied: &[bool]) -> Self {
        let workspace = Self::new(name);
        for (index, _) in occupied.iter().enumerate().filter(|(_, &is)| is) {
            workspace.occupy(index);
        }
        workspace
    }

    /// 依頼に出てくる場所すべて。
    fn paths(&self) -> Vec<PathBuf> {
        vec![
            self.file("a.aoto"),
            self.file("b.aoto"),
            self.garbage(),
            self.missing(),
            self.folder(),
            self.read_only(),
        ]
    }

    /// `paths()` の `index` 番めの保存が書きかけを置く名前に、別のファイルを置いておく。
    /// フォルダがない場所には置けないので、何もしない。
    fn occupy(&self, index: usize) {
        let temporary = temporary_of(&self.paths()[index]);
        self.set_read_only(false);
        if temporary.parent().is_some_and(Path::is_dir) {
            std::fs::write(temporary, SOMEONE_ELSES).expect("occupy");
        }
        self.set_read_only(true);
    }

    /// 作業フォルダの下にあるファイルすべて (lock ファイルも、書きかけの名前のファイルも) と、その中身。
    fn files(&self) -> Files {
        fn walk(dir: &Path, found: &mut Files) {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else {
                    found.insert(path.clone(), std::fs::read(&path).expect("read"));
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(&self.dir, &mut found);
        found
    }

    /// いまのファイルすべて。ただし、依頼の前 (`before`) にはなかった `locked` の lock ファイルは数えない。
    ///
    /// 排他した場所の lock ファイルは、保存を試みるだけで作られ、消さない決まり
    /// (消すと、待っている別の aoto と別々のファイルを排他してしまう)。
    /// 「失敗した依頼はディスクを変えない」から外れてよいのは、これだけ。
    fn files_but_a_new_lock(&self, before: &Files, locked: Option<&Path>) -> Files {
        let mut now = self.files();
        if let Some(lock) = locked.map(lock_of) {
            if !before.contains_key(&lock) && now.get(&lock).is_some_and(Vec::is_empty) {
                now.remove(&lock);
            }
        }
        now
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.set_read_only(false);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// デモを開いたアプリと、音を鳴らす側に渡った文書を受け取る口。
fn app() -> (App, Receiver<Document>) {
    let (sender, published) = channel();
    let app = App::new(Session::demo(), move |document| {
        // 受け取る側 (テスト) が先に終わっていても、アプリは動き続ける。
        let _ = sender.send(document.clone());
    });
    let first: Vec<Document> = published.try_iter().collect();
    assert_eq!(first, [app.document().clone()], "最初の状態が渡る");
    (app, published)
}

/// `App::execute` が、この依頼のために排他する場所。保存だけが排他する (保存先)。
fn locked_by(request: &Request, before: &Document) -> Option<PathBuf> {
    match request {
        Request::Save { path } => path.as_deref().or(before.path()).map(Path::to_owned),
        Request::Show
        | Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::New
        | Request::Open { .. } => None,
    }
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected_revision: None,
        gesture: None,
    }
}

fn save_to(path: &Path) -> Request {
    Request::Save {
        path: Some(path.to_owned()),
    }
}

fn open(path: &Path) -> Request {
    Request::Open {
        path: path.to_owned(),
    }
}

/// 保存されるもの (プロジェクト・履歴・revision・次に配る ID)。再生の状態は入らない。
/// プロジェクトだけの JSON (未保存の印が比べる相手)。
fn project_bytes(session: &Session) -> String {
    let session: serde_json::Value = serde_json::from_str(&saved_form(session)).expect("json");
    session["payload"]["project"].to_string()
}

/// 未保存の印の手本: 最後に保存・読み込みした (まだなら、作った) ときの状態。
struct Saved {
    /// そのときの、Undo で戻れる段の数。その状態にもう戻れないなら `None`。
    depth: Option<usize>,
    /// そのときのプロジェクト。
    project: String,
}

impl Saved {
    fn now(document: &Document) -> Self {
        Self {
            depth: Some(document.session().undo_depth()),
            project: project_bytes(document.session()),
        }
    }

    /// 通った新しい編集 (Undo / Redo ではないもの) のあと。`was` は実行する前。
    fn after_an_edit(&mut self, was: &Session, now: &Session) {
        // 新しい編集は、いまの位置より先 (Redo の側) を捨てる。ジェスチャーの続きは、いまの位置の状態を書き換える。
        let merged = now.undo_depth() == was.undo_depth();
        if self
            .depth
            .is_some_and(|depth| depth > was.undo_depth() || (merged && depth == was.undo_depth()))
        {
            self.depth = None;
        }
    }
}

fn saved_form(session: &Session) -> String {
    aoto_file::format::encode(session).expect("encode")
}

#[test]
fn a_document_is_a_new_generation_whenever_it_becomes_another_project() {
    let workspace = Workspace::new("generation");
    let path = workspace.file("a.aoto");
    let (mut app, _published) = app();
    let first = app.document().generation();
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    app.execute(&save_to(&path)).expect("save");
    assert_eq!(
        app.document().generation(),
        first,
        "編集と保存では、同じプロジェクトのまま"
    );
    assert!(app.execute(&open(&workspace.missing())).is_err());
    assert_eq!(
        app.document().generation(),
        first,
        "開けなければ、同じプロジェクトのまま"
    );

    app.execute(&open(&path)).expect("open");
    let opened = app.document().generation();
    assert_ne!(opened, first);
    app.execute(&Request::New).expect("new");
    let emptied = app.document().generation();
    assert!(emptied != opened && emptied != first);
}

#[test]
fn a_document_tracks_its_file_and_unsaved_changes() {
    let workspace = Workspace::new("document");
    let (path, other) = (workspace.file("a.aoto"), workspace.file("b.aoto"));
    let (mut app, _published) = app();
    assert!(
        matches!(
            app.execute(&Request::Save { path: None }),
            Err(Error::File(aoto_file::FileError::NoFileYet))
        ),
        "no file yet"
    );
    assert!(!app.document().dirty());

    // 起動は、保存するものを変えない。
    app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
        .expect("launch");
    assert!(!app.document().dirty());
    let view = app
        .execute(&dispatch(Command::TrackSetGain {
            track: 1.into(),
            db: -3.0,
        }))
        .expect("gain");
    assert!(view.dirty && app.document().dirty());
    let refused = dispatch(Command::TrackRemove { track: 99.into() });
    assert!(app.execute(&refused).is_err());
    let view = app.execute(&save_to(&path)).expect("save as");
    assert_eq!((view.path.as_deref(), view.dirty), (path.to_str(), false));
    assert_eq!(
        (app.document().path(), app.document().dirty()),
        (Some(path.as_path()), false)
    );
    // 失敗した編集は、保存していない変更にならない。
    assert!(app.execute(&refused).is_err());
    assert!(!app.document().dirty());
    // 編集して Undo で保存したときの状態に戻れば、変更なしに戻る。Redo でまた変更あり。保存より前へ戻っても変更あり。
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });
    let (undo, redo) = (dispatch(Command::Undo), dispatch(Command::Redo));
    assert!(app.execute(&tempo).expect("tempo").dirty);
    assert!(!app.execute(&undo).expect("undo").dirty);
    assert!(app.execute(&redo).expect("redo").dirty);
    assert!(!app.execute(&undo).expect("undo").dirty);
    assert!(app.execute(&undo).expect("undo past the save").dirty);
    assert!(!app.execute(&redo).expect("redo").dirty);
    // 保存したときの状態から Undo して別の編集をすると、保存したときの状態にはもう戻れない (保存するまで変更あり)。
    assert!(app.execute(&undo).expect("undo").dirty);
    let gain = dispatch(Command::TrackSetGain {
        track: 1.into(),
        db: -3.0,
    });
    // 中身は保存したものと同じに戻るが、別の編集でたどり着いた状態は、保存した状態とは数えない。
    assert!(app.execute(&gain).expect("the same gain again").dirty);
    assert!(app.execute(&undo).expect("undo").dirty);
    assert!(app.execute(&redo).expect("redo").dirty);
    assert!(
        !app.execute(&Request::Save { path: None })
            .expect("save")
            .dirty
    );
    assert!(app.execute(&undo).expect("undo").dirty);
    assert!(!app.execute(&redo).expect("redo").dirty);

    // 2 回目からは場所を言わなくても同じファイルに保存される。
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    app.execute(&Request::Save { path: None }).expect("save");
    app.execute(&save_to(&other)).expect("save a copy");
    assert_eq!(app.document().path(), Some(other.as_path()));

    let (mut opened, _published) = self::app();
    opened.execute(&open(&path)).expect("open");
    let session = opened.document().session();
    assert_eq!(session.project().tempo, 99.0);
    assert!(!opened.document().dirty());
    // 保存したときは鳴っていたが、開いた直後は止まっている。Undo 履歴は残る (起動は履歴に入らない)。
    assert_ne!(app.document().session().runtime().playing(), []);
    assert_eq!(session.runtime().playing(), []);
    assert_eq!(session.undo_depth(), 2);
    // 開いたファイルも、Undo して Redo すれば変更なしに戻る。
    assert!(
        opened
            .execute(&dispatch(Command::Undo))
            .expect("undo")
            .dirty
    );
    assert!(
        !opened
            .execute(&dispatch(Command::Redo))
            .expect("redo")
            .dirty
    );
}

#[test]
fn opening_or_resetting_stops_what_the_previous_project_was_playing() {
    let workspace = Workspace::new("stops");
    for request in [open(&workspace.read_only()), Request::New] {
        let (mut app, published) = app();
        app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
            .expect("launch");
        assert_ne!(app.document().session().runtime().playing(), []);
        let before = app.document().generation();
        let view = app.execute(&request).expect("replace");
        assert_eq!(view.runtime, Runtime::default());
        assert_eq!(app.document().session().runtime(), &Runtime::default());
        assert_ne!(app.document().generation(), before);
        // 音を鳴らす側にも、止まった状態と新しい世代が届く。
        assert_eq!(published.try_iter().last().as_ref(), Some(app.document()));
    }
}

#[test]
fn every_kind_of_failure_changes_nothing_and_reaches_nobody() {
    let workspace = Workspace::new("failures");
    let (mut app, published) = app();
    app.execute(&save_to(&workspace.file("a.aoto")))
        .expect("save");
    app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
        .expect("launch");
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    let _ = published.try_iter().count();
    let (before, files) = (app.document().clone(), workspace.files());
    assert!(before.dirty() && before.path().is_some());

    // root で動かしていると、書き込めないフォルダにも書ける。
    let read_only_holds = std::fs::write(workspace.file("read-only/probe"), "").is_err();
    let _ = std::fs::remove_file(workspace.file("read-only/probe"));
    let mut refused = vec![
        (
            "no such track",
            dispatch(Command::TrackRemove { track: 99.into() }),
        ),
        (
            "no such scene",
            dispatch(Command::SceneLaunch { scene: 99.into() }),
        ),
        (
            "stale revision",
            Request::Dispatch {
                command: Command::TempoSet { bpm: 120.0 },
                expected_revision: Some(0.into()),
                gesture: None,
            },
        ),
        ("nothing to redo", dispatch(Command::Redo)),
        ("open: no such file", open(&workspace.file("b.aoto"))),
        ("open: no such folder", open(&workspace.missing())),
        ("open: not a project", open(&workspace.garbage())),
        ("open: a folder", open(&workspace.folder())),
        ("save: no such folder", save_to(&workspace.missing())),
        ("save: a folder", save_to(&workspace.folder())),
    ];
    if read_only_holds {
        refused.push(("save: read-only folder", save_to(&workspace.read_only())));
    }
    for (what, request) in refused {
        let now = workspace.files();
        let error = app.execute(&request).expect_err(what);
        assert_eq!(app.document(), &before, "{what}: {error}");
        let locked = locked_by(&request, &before);
        assert_eq!(
            workspace.files_but_a_new_lock(&now, locked.as_deref()),
            now,
            "{what}: {error}"
        );
        assert_eq!(published.try_iter().count(), 0, "{what}: {error}");
    }
    // 保存先がフォルダのときだけ、排他のためのファイルが残る (フォルダがない・書けない場所には作れない)。
    let mut left = files.clone();
    left.insert(lock_of(&workspace.folder()), Vec::new());
    assert_eq!(workspace.files(), left);

    // 開いているファイルに書けなくなったときの保存も、未保存の印を消さない。
    if read_only_holds {
        app.execute(&open(&workspace.read_only())).expect("open");
        app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
            .expect("tempo");
        let (before, files) = (app.document().clone(), workspace.files());
        assert!(app.execute(&Request::Save { path: None }).is_err());
        assert_eq!((app.document(), workspace.files()), (&before, files));
    }
}

// 独立レビュー (#79): 120 BPM で保存し、145 にしてから、フォルダへの別名保存に失敗すると、
// 書きかけを置く名前が保存済みの曲へのハードリンクだったとき、曲が 145 に書き換わっていた。
#[test]
fn a_failed_save_as_never_writes_through_a_file_that_has_the_temporary_name() {
    let workspace = Workspace::new("hard-link");
    let (song, folder) = (workspace.file("song.aoto"), workspace.folder());
    let (mut app, _published) = app();
    app.execute(&dispatch(Command::TempoSet { bpm: 120.0 }))
        .expect("tempo");
    app.execute(&save_to(&song)).expect("save");
    app.execute(&dispatch(Command::TempoSet { bpm: 145.0 }))
        .expect("tempo");
    std::fs::hard_link(&song, temporary_of(&folder)).expect("hard link");
    let (before, files) = (app.document().clone(), workspace.files());

    let error = app.execute(&save_to(&folder)).expect_err("a folder");
    assert!(matches!(error, Error::File(_)), "{error}");
    assert_eq!(aoto_file::load(&song).expect("load").project().tempo, 120.0);
    assert_eq!(app.document(), &before);
    assert_eq!(workspace.files_but_a_new_lock(&files, Some(&folder)), files);
}

#[test]
fn a_file_that_has_the_temporary_name_keeps_its_bytes() {
    let workspace = Workspace::new("temporary-name");
    let (path, folder) = (workspace.file("a.aoto"), workspace.folder());
    let taken = [temporary_of(&path), temporary_of(&folder)];
    for temporary in &taken {
        std::fs::write(temporary, SOMEONE_ELSES).expect("occupy");
    }
    let kept = || {
        taken
            .iter()
            .all(|temporary| std::fs::read(temporary).expect("read") == SOMEONE_ELSES.as_bytes())
    };
    let (mut app, _published) = app();
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });

    // 成功する保存 (別名、上書き)、失敗する保存、ファイルに対する編集。
    app.execute(&save_to(&path)).expect("save as");
    app.execute(&tempo).expect("tempo");
    app.execute(&Request::Save { path: None }).expect("save");
    assert!(kept());
    assert!(app.execute(&save_to(&folder)).is_err());
    assert!(kept());
    execute_on_file(&path, &tempo).expect("edit");
    assert!(kept());

    // 残るのは、保存したファイル、排他のためのファイル、もとからあったファイルだけ (書きかけは残らない)。
    let names: Vec<PathBuf> = workspace.files().into_keys().collect();
    let mut expected = vec![
        path.clone(),
        lock_of(&path),
        lock_of(&folder),
        temporary_of(&path),
        temporary_of(&folder),
        workspace.garbage(),
        workspace.read_only(),
        lock_of(&workspace.read_only()),
    ];
    expected.sort();
    assert_eq!(names, expected);
    assert_eq!(aoto_file::load(&path).expect("load").project().tempo, 99.0);
}

#[test]
fn on_a_file_an_edit_that_cannot_be_saved_changes_nothing() {
    let workspace = Workspace::new("on-file-save-fails");
    let path = workspace.read_only();
    // 書きかけを置く名前に別のファイルがあっても同じ。
    workspace.occupy(Workspace::PATHS - 1);
    assert_eq!(workspace.paths().last(), Some(&path));
    let files = workspace.files();
    // root で動かしていると、書き込めないフォルダにも書ける。
    let read_only_holds = std::fs::write(workspace.file("read-only/probe"), "").is_err();
    let _ = std::fs::remove_file(workspace.file("read-only/probe"));
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });
    // 読めて、コマンドも通る。失敗するのは保存だけ。
    execute_on_file(&path, &Request::Show).expect("show");
    let result = execute_on_file(&path, &tempo);
    if read_only_holds {
        assert!(
            matches!(result, Err(Error::File(aoto_file::FileError::Io { .. }))),
            "{result:?}"
        );
        // lock ファイルは前からあるので、ディスクは 1 バイトも変わらない。
        assert_eq!(workspace.files(), files);
    }
}

// 音を鳴らす側に渡るのは、鳴らすものが変わりうる依頼が通ったときに、ちょうど 1 度。
#[test]
fn the_sound_hears_every_successful_change_exactly_once_and_nothing_else() {
    let workspace = Workspace::new("publish");
    let (mut app, published) = app();
    let heard = |app: &App| -> Vec<Document> {
        let heard: Vec<Document> = published.try_iter().collect();
        // 渡るのは、いつも変わったあとの文書。
        assert!(heard.iter().all(|document| document == app.document()));
        heard
    };
    let tempo = dispatch(Command::TempoSet { bpm: 99.0 });
    let changes = [
        ("edit", tempo.clone()),
        ("undo", dispatch(Command::Undo)),
        ("redo", dispatch(Command::Redo)),
        (
            "runtime",
            dispatch(Command::SceneLaunch { scene: 3.into() }),
        ),
        ("new", Request::New),
        ("open", open(&workspace.read_only())),
    ];
    for (what, request) in changes {
        app.execute(&request).expect(what);
        assert_eq!(heard(&app).len(), 1, "{what}");
    }

    app.execute(&tempo).expect("tempo");
    assert_eq!(heard(&app).len(), 1);
    let silent = [
        ("show", Request::Show),
        ("save as", save_to(&workspace.file("a.aoto"))),
        ("save", Request::Save { path: None }),
    ];
    for (what, request) in silent {
        app.execute(&request).expect(what);
        assert_eq!(heard(&app).len(), 0, "{what}");
    }
    let refused = [
        ("edit", dispatch(Command::TrackRemove { track: 99.into() })),
        ("redo", dispatch(Command::Redo)),
        (
            "runtime",
            dispatch(Command::SceneLaunch { scene: 99.into() }),
        ),
        ("open", open(&workspace.missing())),
        ("save as", save_to(&workspace.folder())),
    ];
    for (what, request) in refused {
        assert!(app.execute(&request).is_err(), "{what}");
        assert_eq!(heard(&app).len(), 0, "{what}");
    }
}

/// 何回渡ったかだけを数えるアプリ (渡った文書の写しを持たない。履歴が大きくなるテストのため)。
fn counting_app(session: Session) -> (App, std::sync::Arc<AtomicUsize>) {
    let count = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = std::sync::Arc::clone(&count);
    let app = App::new(session, move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(count.swap(0, Ordering::Relaxed), 1, "最初の状態が渡る");
    (app, count)
}

fn batch(commands: Vec<Command>, gesture: Option<&str>) -> Request {
    Request::Batch {
        commands,
        expected_revision: None,
        gesture: gesture.map(str::to_owned),
    }
}

// レビュー (#82): 未保存の印を、履歴の段の数で作った手本とだけ突き合わせていた。ディスクにあるバイトと比べる。
// 保存 → Undo / Redo → 枝分かれ → 保存 → 上限で古い段が捨てられる → 端まで Undo → 端まで Redo → 枝分かれ → 保存。
// どの時点でも「変更なし」は、いまのプロジェクトが、ディスクのファイルのプロジェクトと 1 バイトも違わないことと同じ。
#[test]
fn the_unsaved_mark_agrees_with_the_bytes_on_disk_through_eviction_undo_redo_and_branches() {
    let workspace = Workspace::new("dirty-bytes");
    let path = workspace.file("a.aoto");
    let (mut app, _) = counting_app(Session::default());
    // プロジェクトだけの JSON。履歴 (上限まで育つ) は書かない。
    let bytes = |session: &Session| serde_json::to_string(session.project()).expect("json");
    let on_disk = || bytes(&aoto_file::load(&path).expect("load"));
    let check = |app: &App, what: &str| {
        let same = bytes(app.document().session()) == on_disk();
        assert_eq!(!app.document().dirty(), same, "{what}");
        same
    };
    let run = |app: &mut App, request: Request| app.execute(&request).expect("request");
    let gain = |db: f32| {
        dispatch(Command::TrackSetGain {
            track: 1.into(),
            db,
        })
    };
    let (track, scene) = (1.into(), 1.into());
    let prepare = vec![
        Command::SceneAdd {
            name: "S".to_owned(),
        },
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "C".to_owned(),
        },
    ];
    run(&mut app, batch(prepare, None));
    run(&mut app, gain(-0.5));
    run(&mut app, save_to(&path));
    assert!(check(&app, "保存した直後"));

    // 保存した位置から進み、戻り、また進む。
    run(&mut app, gain(-1.0));
    assert!(!check(&app, "編集"));
    run(&mut app, gain(-2.0));
    run(&mut app, dispatch(Command::Undo));
    assert!(!check(&app, "保存より 1 つ先"));
    run(&mut app, dispatch(Command::Undo));
    assert!(check(&app, "保存した位置に戻った"));
    run(&mut app, dispatch(Command::Undo));
    assert!(!check(&app, "保存より前"));
    run(&mut app, dispatch(Command::Redo));
    assert!(check(&app, "保存した位置に進んだ"));
    // 保存より前から枝分かれすると、保存した位置にはもう戻れない。
    run(&mut app, dispatch(Command::Undo));
    run(&mut app, dispatch(Command::TempoSet { bpm: 90.0 }));
    assert!(!check(&app, "枝分かれ"));
    while app.execute(&dispatch(Command::Undo)).is_ok() {
        assert!(!check(&app, "枝分かれのあとの Undo"));
    }
    while app.execute(&dispatch(Command::Redo)).is_ok() {
        assert!(!check(&app, "枝分かれのあとの Redo"));
    }
    run(&mut app, Request::Save { path: None });
    assert!(check(&app, "枝の先で保存"));
    // ここから先の状態は、どれも Gain が違うので、保存したものと同じバイトにはならない。
    run(&mut app, gain(-3.0));

    // 上限 (16 MiB) を超えるまで、大きな編集を重ねる: 4096 ノートを足して、すべて消す。保存した位置は、捨てられる側。
    let fill: Vec<Command> = (0..aoto_core::MAX_NOTES_PER_CLIP)
        .map(|_| Command::NoteAdd {
            track,
            scene,
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        })
        .collect();
    let mut evicted = false;
    for cycle in 0.. {
        assert!(cycle < 400, "履歴が上限に達しません");
        let depth = app.document().session().undo_depth();
        run(&mut app, batch(fill.clone(), None));
        run(&mut app, dispatch(Command::NotesClear { track, scene }));
        assert!(!check(&app, "大きな編集"));
        let now = app.document().session();
        assert!(now.history_bytes() <= aoto_core::HISTORY_BYTE_BUDGET);
        if evicted {
            break;
        }
        evicted = now.undo_depth() < depth + 2;
    }
    // 端まで戻る。保存した位置は捨てられているので、どこも「変更あり」。
    let depth = app.document().session().undo_depth();
    for _ in 0..depth {
        run(&mut app, dispatch(Command::Undo));
        assert!(!check(&app, "上限のあとの Undo"));
    }
    assert!(app.execute(&dispatch(Command::Undo)).is_err(), "端");
    // 端まで進み、少し戻って枝分かれし、保存する。そこからは、またバイトと一致する。
    for _ in 0..depth {
        run(&mut app, dispatch(Command::Redo));
        assert!(!check(&app, "上限のあとの Redo"));
    }
    run(&mut app, dispatch(Command::Undo));
    run(&mut app, dispatch(Command::Undo));
    run(&mut app, gain(-9.0));
    assert_eq!(app.document().session().redo_depth(), 0);
    assert!(!check(&app, "上限のあとの枝分かれ"));
    run(&mut app, Request::Save { path: None });
    assert!(check(&app, "上限のあとの保存"));
    run(&mut app, dispatch(Command::Undo));
    assert!(!check(&app, "保存より前"));
    run(&mut app, dispatch(Command::Redo));
    assert!(check(&app, "保存した位置"));
}

/// `republish` は、いまの文書をそのまま、もう 1 度だけ音を鳴らす側に渡す。文書は何も変わらない。
#[test]
fn republishing_hands_over_the_same_document_once_and_changes_nothing() {
    let (mut app, published) = app();
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    let _ = published.try_iter().count();
    let before = app.document().clone();
    let view = app.view();
    app.republish();
    assert_eq!(
        published.try_iter().collect::<Vec<_>>(),
        std::slice::from_ref(&before)
    );
    assert_eq!(app.document(), &before);
    assert_eq!(app.view(), view);
}

// レビュー (#82): 通らなかったバッチの前後で、続いているジェスチャーと、音を鳴らす側に渡った回数が変わらないこと。
#[test]
fn a_failing_batch_leaves_the_open_gesture_and_the_sound_alone() {
    let (mut app, published) = counting_app(Session::demo());
    let tempo = |bpm: f64| Command::TempoSet { bpm };
    let with_key = |command: Command, key: &str| Request::Dispatch {
        command,
        expected_revision: None,
        gesture: Some(key.to_owned()),
    };
    app.execute(&with_key(tempo(100.0), "k")).expect("tempo");
    assert_eq!(published.swap(0, Ordering::Relaxed), 1);
    let before = app.document().clone();
    let saved = saved_form(before.session());
    assert!(saved.contains(r#""gesture":"k""#), "{saved}");
    let failing = |key: Option<&str>| {
        batch(
            vec![tempo(101.0), Command::TrackRemove { track: 99.into() }],
            key,
        )
    };
    for key in [Some("k"), Some("another"), None] {
        let error = app.execute(&failing(key)).expect_err("the batch fails");
        assert!(
            error.to_string().contains("command 2 of the batch"),
            "{error}"
        );
        assert_eq!(app.document(), &before, "{key:?}");
        assert_eq!(saved_form(app.document().session()), saved, "{key:?}");
        assert_eq!(published.load(Ordering::Relaxed), 0, "{key:?}");
    }
    // ジェスチャー "k" は続いている: 次の同じ合言葉の編集は、同じ段にまとまる。
    app.execute(&with_key(tempo(102.0), "k")).expect("tempo");
    assert_eq!(
        app.document().session().undo_depth(),
        before.session().undo_depth()
    );
    assert_eq!(published.load(Ordering::Relaxed), 1);
    app.execute(&dispatch(Command::Undo)).expect("undo");
    assert_eq!(app.document().session().project(), &Project::demo());
}

// レビュー (#82): バッチの途中で、鳴っているクリップが消える。そのあとのコマンドが通らなければ、再生の状態も元のまま
// (止まらない)。再生の状態を合わせ直すのは、確定したときの 1 度だけ。
#[test]
fn a_batch_that_removes_the_playing_clip_and_then_fails_leaves_the_runtime_alone() {
    let (mut app, published) = counting_app(Session::demo());
    app.execute(&dispatch(Command::SceneLaunch { scene: 3.into() }))
        .expect("launch");
    assert_eq!(published.swap(0, Ordering::Relaxed), 1);
    let before = app.document().clone();
    let playing: Runtime = before.session().runtime().clone();
    let first = before.session().project().tracks[0].id;
    assert!(playing.clip_of(first).is_some(), "トラック 1 が鳴っている");
    let removals = [
        Command::ClipClear {
            track: 1.into(),
            scene: 3.into(),
        },
        Command::TrackRemove { track: 2.into() },
    ];
    let mut failing = removals.to_vec();
    failing.push(Command::TrackRemove { track: 99.into() });
    let error = app
        .execute(&batch(failing, None))
        .expect_err("the batch fails");
    assert!(
        error.to_string().contains("command 3 of the batch"),
        "{error}"
    );
    assert_eq!(app.document().session().runtime(), &playing);
    assert_eq!(app.document(), &before);
    assert_eq!(published.load(Ordering::Relaxed), 0);
    // 同じ編集が通れば、消えたクリップとトラックだけが止まり、音を鳴らす側には 1 度だけ渡る。
    app.execute(&batch(removals.to_vec(), None)).expect("batch");
    let now = app.document().session().runtime();
    assert_eq!(now.playing().len(), playing.playing().len() - 2);
    assert_eq!(now.clip_of(first), None);
    assert_eq!(
        now.revision(),
        playing.revision(),
        "再生の revision は進まない"
    );
    assert_eq!(published.load(Ordering::Relaxed), 1);
}

#[test]
fn a_new_document_forgets_the_file() {
    let workspace = Workspace::new("reset");
    let (mut app, _published) = app();
    app.execute(&save_to(&workspace.file("a.aoto")))
        .expect("save");
    app.execute(&dispatch(Command::TempoSet { bpm: 99.0 }))
        .expect("tempo");
    let view = app.execute(&Request::New).expect("new");
    assert_eq!(
        (&view.project, &view.path, view.dirty),
        (&Project::default(), &None, false)
    );
    let document = app.document();
    assert_eq!(
        (document.session(), document.path(), document.dirty()),
        (&Session::default(), None, false)
    );
}

#[test]
fn on_a_file_an_edit_is_read_executed_and_saved_and_everything_else_leaves_the_file_alone() {
    let workspace = Workspace::new("on-file");
    let path = workspace.file("a.aoto");
    let add = dispatch(Command::TrackAdd {
        name: "Bass".to_owned(),
    });

    // 読むだけなら、ファイルを作らない。
    let shown = execute_on_file(&path, &Request::Show).expect("show");
    assert_eq!(shown, Session::default().view());
    assert!(!path.exists());
    // 再生と文書の操作は、実行せずに断る。
    let launch = dispatch(Command::SceneLaunch { scene: 1.into() });
    assert!(matches!(
        execute_on_file(&path, &launch),
        Err(Error::PlaybackNeedsApp)
    ));
    for request in [Request::New, open(&path), save_to(&path)] {
        assert!(matches!(
            execute_on_file(&path, &request),
            Err(Error::DocumentNeedsApp)
        ));
    }
    assert!(!path.exists());

    // 編集は、アプリで実行したのと同じ結果になり、保存される。
    let view = execute_on_file(&path, &add).expect("add");
    let mut expected = Session::default();
    expected
        .dispatch(&Command::TrackAdd {
            name: "Bass".to_owned(),
        })
        .expect("add");
    assert_eq!(view, expected.view());
    assert_eq!(aoto_file::load(&path).expect("load"), expected);
    assert_eq!(execute_on_file(&path, &Request::Show).expect("show"), view);

    // 通らない依頼は、ファイルを変えない。
    let saved = workspace.files();
    for request in [
        dispatch(Command::TrackRemove { track: 9.into() }),
        Request::Dispatch {
            command: Command::Undo,
            expected_revision: Some(0.into()),
            gesture: None,
        },
        launch,
        Request::New,
    ] {
        assert!(execute_on_file(&path, &request).is_err(), "{request:?}");
        assert_eq!(workspace.files(), saved, "{request:?}");
    }
    assert!(execute_on_file(&workspace.garbage(), &add).is_err());
    assert!(execute_on_file(&workspace.garbage(), &Request::Show).is_err());
    // 読めなかった編集が残すのは、排他のためのファイルだけ。
    assert_eq!(
        workspace.files_but_a_new_lock(&saved, Some(&workspace.garbage())),
        saved
    );
}

proptest! {
    #[test]
    fn a_failed_request_changes_nothing_and_a_successful_one_only_what_its_class_may(
        // 場所は仮の名前で作り、作業フォルダを作ってから本物の場所に読み替える。
        requests in prop::collection::vec(any_request(Workspace::placeholders()), 0..40),
        // 書きかけを置く名前に、もとから別のファイルがある場所。
        occupied in prop::collection::vec(any::<bool>(), Workspace::PATHS),
    ) {
        let workspace = Workspace::occupied("property", &occupied);
        let (mut app, published) = app();
        // 未保存の印の手本。履歴を「いまの位置までの段の数」だけで数え、最後に保存・読み込みしたときの数と、
        // そのときのプロジェクトを覚えておく (その位置がもう履歴にないなら `None`)。
        let mut saved = Saved::now(app.document());
        for request in requests.iter().map(|request| workspace.resolve(request)) {
            let (before, files) = (app.document().clone(), workspace.files());
            let locked = locked_by(&request, &before);
            let result = app.execute(&request);
            let document = app.document().clone();
            let now: Vec<Document> = published.try_iter().collect();
            let Ok(view) = result else {
                prop_assert_eq!(&document, &before, "{:?}", request);
                prop_assert_eq!(
                    workspace.files_but_a_new_lock(&files, locked.as_deref()), files, "{:?}", request
                );
                prop_assert_eq!(now, [], "{:?}", request);
                continue;
            };
            prop_assert_eq!(&view, &app.view());
            let (session, was) = (document.session(), before.session());
            prop_assert_eq!(
                (&view.project, view.revision, &view.runtime, view.dirty),
                (session.project(), session.revision(), session.runtime(), document.dirty())
            );
            // 音を鳴らす側には、変わったあとの文書がちょうど 1 度渡る。読むだけ・保存では渡らない。
            // バッチは、コマンドがいくつ入っていても 1 度。
            let reaches_the_sound = match &request {
                Request::Show | Request::Save { .. } => false,
                Request::Dispatch { .. }
                | Request::Batch { .. }
                | Request::New
                | Request::Open { .. } => true,
            };
            if reaches_the_sound {
                prop_assert_eq!(&now, std::slice::from_ref(&document), "{:?}", request);
            } else {
                prop_assert_eq!(&now, &[], "{:?}", request);
            }
            match &request {
                Request::Show => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(workspace.files(), files);
                }
                Request::Dispatch { command, .. } => {
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(document.path(), before.path());
                    prop_assert_eq!(workspace.files(), files, "{:?}", command);
                    match command.class() {
                        CommandClass::Edit => {
                            prop_assert_eq!(
                                session.revision().get(), was.revision().get() + 1, "{:?}", command
                            );
                            // Undo / Redo は、履歴の中を動くだけ。
                            if !matches!(command, Command::Undo | Command::Redo) {
                                saved.after_an_edit(was, session);
                            }
                        }
                        CommandClass::Runtime => {
                            prop_assert_eq!(document.dirty(), before.dirty(), "{:?}", command);
                            prop_assert_eq!(saved_form(session), saved_form(was), "{:?}", command);
                        }
                    }
                }
                Request::Batch { commands, .. } => {
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(document.path(), before.path());
                    prop_assert_eq!(workspace.files(), files);
                    // いくつ入っていても、revision は 1 つ、履歴は 1 段 (ジェスチャーの続きなら 0 段)。再生は変えない。
                    prop_assert!(!commands.is_empty());
                    prop_assert_eq!(session.revision().get(), was.revision().get() + 1);
                    prop_assert!(session.undo_depth() <= was.undo_depth() + 1);
                    prop_assert_eq!(session.redo_depth(), 0);
                    // 同じコマンドを 1 つずつ実行したのと同じプロジェクトになる。
                    let mut one_by_one = was.clone();
                    for command in commands {
                        one_by_one.dispatch(command).expect("通ったバッチの中のコマンド");
                    }
                    prop_assert_eq!(session.project(), one_by_one.project());
                    saved.after_an_edit(was, session);
                }
                Request::New => {
                    prop_assert_eq!(session, &Session::default());
                    prop_assert_eq!((document.path(), document.dirty()), (None, false));
                    prop_assert_ne!(document.generation(), before.generation());
                    prop_assert_eq!(workspace.files(), files);
                    saved = Saved::now(&document);
                }
                Request::Open { path } => {
                    prop_assert_eq!(session, &aoto_file::load(path).expect("load"));
                    prop_assert_eq!(session.runtime(), &Runtime::default());
                    prop_assert_eq!(
                        (document.path(), document.dirty()), (Some(path.as_path()), false)
                    );
                    prop_assert_ne!(document.generation(), before.generation());
                    prop_assert_eq!(workspace.files(), files);
                    saved = Saved::now(&document);
                }
                Request::Save { path } => {
                    let target = path.as_deref().or(before.path()).expect("saved somewhere");
                    // 保存しても、同じ文書のまま鳴り続ける。
                    prop_assert_eq!(session, was);
                    prop_assert_eq!(document.generation(), before.generation());
                    prop_assert_eq!(
                        (document.path(), document.dirty()), (Some(target), false)
                    );
                    // 書いたのは保存先 (と、その排他のためのファイル) だけで、中身は開き直せば同じプロジェクトと履歴。
                    prop_assert!(lock_of(target).is_file());
                    let now = workspace.files_but_a_new_lock(&files, Some(target));
                    let mut expected = files;
                    expected.insert(target.to_owned(), saved_form(session).into_bytes());
                    prop_assert_eq!(now, expected);
                    prop_assert_eq!(
                        saved_form(&aoto_file::load(target).expect("load")), saved_form(session)
                    );
                    saved = Saved::now(&document);
                }
            }
            // 未保存の印は、手本と同じ。印がなければ、プロジェクトは最後に保存・読み込みしたものと 1 バイトも違わない。
            prop_assert_eq!(document.dirty(), saved.depth != Some(session.undo_depth()), "{:?}", request);
            if !document.dirty() {
                prop_assert!(project_bytes(session) == saved.project, "{:?}", request);
            }
            prop_assert_eq!(view.dirty, document.dirty());
            prop_assert_eq!(request.class() == RequestClass::Read, request == Request::Show);
        }
    }

    #[test]
    fn on_a_file_a_failed_request_changes_nothing_and_an_edit_writes_only_that_file(
        steps in prop::collection::vec((0..Workspace::PATHS, on_file_request()), 0..24),
        occupied in prop::collection::vec(any::<bool>(), Workspace::PATHS),
    ) {
        let workspace = Workspace::occupied("on-file-property", &occupied);
        for (index, request) in steps {
            let path = workspace.paths()[index].clone();
            let request = workspace.resolve(&request);
            let files = workspace.files();
            let on_file = match request.class() {
                RequestClass::Read | RequestClass::Command(CommandClass::Edit) => true,
                RequestClass::Command(CommandClass::Runtime) | RequestClass::Document => false,
            };
            // 実行する前の中身に、同じ依頼を `App` で実行したもの (読めない・通らないなら `None`)。
            // ファイルに対して実行できない依頼 (ディスクに触るものがある) は、手本でも実行しない。
            let session = aoto_file::load_or_default(&path).ok().filter(|_| on_file);
            let expected = session.and_then(|session| {
                let mut app = App::new(session, |_| {});
                app.execute(&request).ok().map(|_| app.document().session().clone())
            });
            // 排他するのは、編集のときの、そのファイルだけ。
            let locked = (request.class() == RequestClass::Command(CommandClass::Edit))
                .then_some(path.as_path());
            let result = execute_on_file(&path, &request);
            let now = workspace.files_but_a_new_lock(&files, locked);
            let Ok(view) = result else {
                // 読めない・通らないときも、保存の段階で失敗したとき (書けないフォルダ) も、何も変わらない。
                prop_assert_eq!(now, files, "{}: {:?}", path.display(), request);
                continue;
            };
            let expected = expected.expect("App::execute でも通る依頼");
            prop_assert_eq!(&view, &expected.view());
            match request.class() {
                RequestClass::Read => prop_assert_eq!(workspace.files(), files),
                RequestClass::Command(CommandClass::Edit) => {
                    prop_assert!(lock_of(&path).is_file());
                    let mut written = files;
                    written.insert(path.clone(), saved_form(&expected).into_bytes());
                    prop_assert_eq!(now, written, "{}: {:?}", path.display(), request);
                }
                RequestClass::Command(CommandClass::Runtime) | RequestClass::Document => {
                    prop_assert!(false, "ファイルに対して実行できてしまいました: {:?}", request);
                }
            }
        }
    }
}

/// ファイルに対して実行する依頼。保存の段階まで進むものが多く出るよう、必ず通る編集を混ぜる。
fn on_file_request() -> impl Strategy<Value = Request> {
    prop_oneof![
        3 => any_request(Workspace::placeholders()),
        2 => (60u32..200).prop_map(|bpm| dispatch(Command::TempoSet { bpm: f64::from(bpm) })),
    ]
}

impl Workspace {
    /// 生成器に渡す、作業フォルダを決める前の名前。[`Workspace::resolve`] で本物の場所に読み替える。
    fn placeholders() -> Vec<PathBuf> {
        (0..Self::PATHS)
            .map(|index| PathBuf::from(index.to_string()))
            .collect()
    }

    /// 依頼の中の仮の名前を、この作業フォルダの場所にする。
    fn resolve(&self, request: &Request) -> Request {
        let real = |placeholder: &Path| {
            let index: usize = placeholder
                .to_str()
                .and_then(|name| name.parse().ok())
                .expect("placeholder");
            self.paths()[index].clone()
        };
        match request {
            Request::Open { path } => Request::Open { path: real(path) },
            Request::Save { path } => Request::Save {
                path: path.as_deref().map(real),
            },
            Request::Show | Request::Dispatch { .. } | Request::Batch { .. } | Request::New => {
                request.clone()
            }
        }
    }
}
