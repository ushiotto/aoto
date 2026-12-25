//! 音声ファイルの依頼を、アプリの入口から: 取り込む・保存する・動かす・落ちる・取り戻す・戻す・片付ける。
//!
//! ファイルの手順そのもの (どこで止まっても書きかけを残さない、など) は `aoto-file/tests/durable/assets.rs` が見る。

#![cfg(test)]

use std::ffi::OsStr;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_app::{execute_on_file, App, Error, ProjectFile};
use aoto_core::{asset_file_name, Command, CommandError, Session};
use aoto_file::{AssetError, Dir, Disk, FileError, Files, Identify, Identity, Replace};
use aoto_ipc::{AssetStatus, Expected, Request, View};

const ANY: Expected = Expected::NOTHING;

/// 16 bit モノラル 48 kHz の WAV。`seed` が違えば中身も違い、長さは同じ。
fn wav(seed: u8) -> Vec<u8> {
    let mut out = b"RIFF\x88\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x64\0\0\0".to_vec();
    out.resize(out.len() + 100, seed);
    out
}

struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("aoto-assets-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("songs")).expect("dir");
        for (name, seed) in [("kick.wav", 1), ("hat.wav", 2), ("snare.wav", 3)] {
            std::fs::write(dir.join(name), wav(seed)).expect("wav");
        }
        std::fs::write(dir.join("broken.wav"), "RIFF").expect("broken");
        Self { dir }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// 起動したアプリ。落ちるのは、後始末なしに捨てること。
    fn app(&self) -> App {
        App::with_recovery(Session::default(), &self.at("recovery"), |_| {})
    }

    fn app_on(&self, files: impl Files + Clone + Send + 'static) -> App {
        App::with_recovery_on(Session::default(), &self.at("recovery"), files, |_| {})
    }

    /// `dir` の中の、音声ファイルの数 (フォルダがなければ 0)。
    fn wavs(&self, dir: &str) -> usize {
        let entries = std::fs::read_dir(self.at(dir))
            .into_iter()
            .flatten()
            .flatten();
        entries
            .filter(|entry| entry.path().extension() == Some(OsStr::new("wav")))
            .count()
    }

    /// 復旧用のフォルダにある、音声ファイルのフォルダの数。
    fn staged(&self) -> usize {
        let entries = std::fs::read_dir(self.at("recovery"))
            .into_iter()
            .flatten()
            .flatten();
        entries
            .filter(|entry| entry.path().extension() == Some(OsStr::new("assets")))
            .count()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn import(path: PathBuf) -> Request {
    Request::AssetImport {
        path,
        expected: ANY,
    }
}

fn locate(path: PathBuf, replace: bool) -> Request {
    Request::AssetLocate {
        asset: 1.into(),
        path,
        replace,
        expected: ANY,
    }
}

fn save(path: Option<PathBuf>) -> Request {
    Request::Save {
        path,
        overwrite: None,
        expected: ANY,
    }
}

fn open(path: PathBuf) -> Request {
    Request::Open {
        path,
        expected: ANY,
    }
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: ANY,
        gesture: None,
    }
}

const PURGE: Request = Request::AssetPurge { expected: ANY };

fn states(view: &View) -> Vec<AssetStatus> {
    view.assets.iter().map(|asset| asset.state).collect()
}

/// `app` の 1 番めの記録を取り戻す依頼。
fn recover_first(app: &App) -> Request {
    Request::Recover {
        journal: app.view().recovery[0].journal,
        force: false,
        expected: ANY,
    }
}

use AssetStatus::{Changed, Missing, Ok as Present, Unreadable};

#[test]
fn an_unsaved_project_keeps_its_imports_until_the_first_save_brings_them_along() {
    let workspace = Workspace::new("first-save");
    let mut app = workspace.app();
    run(&mut app, &import(workspace.at("kick.wav")));
    let view = run(&mut app, &import(workspace.at("hat.wav")));
    assert_eq!(states(&view), [Present, Present]);
    assert_eq!((view.dirty, workspace.staged()), (true, 1));

    let view = run(&mut app, &save(Some(workspace.at("songs/song.aoto"))));
    assert_eq!((states(&view), view.dirty), (vec![Present, Present], false));
    assert_eq!(
        (workspace.wavs("songs/song.aoto.assets"), workspace.staged()),
        (2, 0)
    );
    // 保存のあとの取り込みは、プロジェクトの隣に入る。
    run(&mut app, &import(workspace.at("snare.wav")));
    assert_eq!(
        (workspace.wavs("songs/song.aoto.assets"), workspace.staged()),
        (3, 0)
    );
    run(&mut app, &save(None));

    // 別の場所に保存すると、そちらにもそろう。もとは変わらない。
    let view = run(&mut app, &save(Some(workspace.at("copy.aoto"))));
    assert_eq!(states(&view), [Present; 3]);
    assert_eq!(workspace.wavs("copy.aoto.assets"), 3);
    drop(app);

    // フォルダごと動かしても、そのまま開ける。
    std::fs::rename(workspace.at("songs"), workspace.at("moved")).expect("move");
    let mut app = workspace.app();
    let view = run(&mut app, &open(workspace.at("moved/song.aoto")));
    assert_eq!(states(&view), [Present; 3]);
    assert_eq!(states(&run(&mut app, &Request::AssetVerify)), [Present; 3]);
}

#[test]
fn a_refused_import_changes_neither_the_project_nor_the_disk() {
    let workspace = Workspace::new("refused");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    let before = (app.document().clone(), app.view());
    let stale = Expected::seen(before.1.document, 99.into());
    let refused = [
        import(workspace.at("broken.wav")),
        import(workspace.at("nowhere.wav")),
        locate(workspace.at("kick.wav"), true),
        Request::AssetImport {
            path: workspace.at("kick.wav"),
            expected: stale,
        },
    ];
    for request in &refused {
        app.execute(request).expect_err("refused");
        assert_eq!(
            (app.document(), app.view()),
            (&before.0, before.1.clone()),
            "{request:?}"
        );
        // 前提の合わない依頼は、ファイルも写さない。
        assert!(!workspace.at("song.aoto.assets").exists(), "{request:?}");
    }
    // 復旧用のフォルダを使えないアプリでは、保存するまで取り込めない。
    let mut app = App::new(Session::default(), |_| {});
    let error = app
        .execute(&import(workspace.at("kick.wav")))
        .expect_err("no folder");
    assert!(
        matches!(error, Error::File(FileError::Asset(AssetError::NoFolder))),
        "{error}"
    );
}

/// `at` 番めの操作から先は、何もせずに失敗する (プロセスが落ちた、空きがない)。
#[derive(Clone)]
struct Dying {
    left: Arc<AtomicUsize>,
}

impl Dying {
    fn step(&self) -> std::io::Result<()> {
        let taken = |left: usize| left.checked_sub(1);
        let left = self
            .left
            .try_update(Ordering::SeqCst, Ordering::SeqCst, taken);
        left.map(drop)
            .map_err(|_| std::io::ErrorKind::StorageFull.into())
    }
}

impl Files for Dying {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.step()?;
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.step()?;
        Disk.write(file, bytes)
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.step()?;
        Disk.sync(file)
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.step()?;
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.step()?;
        Disk.sync_dir(dir)
    }
    fn remove(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
        self.step()?;
        Disk.remove(dir, name)
    }
}

/// 取り込み → 最初の保存 → 別の場所への保存の、どの操作で落ちても、次の起動で開けて、ないものはないと言う。
/// 参照だけがあって、中身のないプロジェクトは作られない。
#[test]
fn a_crash_between_any_two_steps_leaves_a_project_that_opens_with_its_assets() {
    let mut finished = false;
    for at in 0..80 {
        let workspace = Workspace::new("crash");
        let (song, copy) = (workspace.at("song.aoto"), workspace.at("copy.aoto"));
        let left = Arc::new(AtomicUsize::new(usize::MAX));
        let mut app = workspace.app_on(Dying { left: left.clone() });
        left.store(at, Ordering::SeqCst);
        let steps = [
            import(workspace.at("kick.wav")),
            save(Some(song.clone())),
            save(Some(copy.clone())),
        ];
        let done = steps
            .iter()
            .take_while(|step| app.execute(step).is_ok())
            .count();
        let referenced = app.view().assets.len();
        assert_eq!(referenced, usize::from(done > 0), "{at}");
        drop(app);

        let mut app = workspace.app();
        for file in [&song, &copy] {
            if file.exists() {
                let view = run(&mut app, &open(file.clone()));
                assert_eq!(states(&view), [Present], "{at}: {}", file.display());
                let view = run(&mut app, &Request::AssetVerify);
                assert_eq!(states(&view), [Present], "{at}: {}", file.display());
            }
        }
        assert!(done < 2 || song.exists(), "{at}");
        // まだ保存していなかった作業は、記録から戻る。
        if done == 1 && !song.exists() && !app.view().recovery.is_empty() {
            let request = recover_first(&app);
            let view = run(&mut app, &request);
            assert_eq!(states(&view), [Present], "{at}");
        }
        finished |= done == steps.len();
    }
    assert!(finished, "手順が 80 の操作で終わりません");
}

#[test]
fn recovered_work_keeps_its_audio_and_says_what_is_missing() {
    let workspace = Workspace::new("recover");
    let mut app = workspace.app();
    run(&mut app, &import(workspace.at("kick.wav")));
    run(&mut app, &import(workspace.at("hat.wav")));
    drop(app);

    // 取り戻した文書に写してから、もとを片付ける。取り戻してから、もう 1 度落ちても同じ。
    for _ in 0..2 {
        let mut app = workspace.app();
        let request = recover_first(&app);
        assert_eq!(states(&run(&mut app, &request)), [Present, Present]);
        assert_eq!(workspace.staged(), 1);
    }
    // ファイルがなくなっていても、作業は戻る。どれがないかを言う。
    let staging = std::fs::read_dir(workspace.at("recovery"))
        .expect("list")
        .flatten()
        .find(|entry| entry.path().extension() == Some(OsStr::new("assets")))
        .expect("the staging folder");
    let mut app = workspace.app();
    std::fs::remove_file(staging.path().join(asset_file_name(&Identity::of(&wav(1)))))
        .expect("lose");
    let request = recover_first(&app);
    assert_eq!(states(&run(&mut app, &request)), [Missing, Present]);
    // 捨てれば、音声ファイルも片付く。
    drop(app);
    let mut app = workspace.app();
    let journal = app.view().recovery[0].journal;
    run(
        &mut app,
        &Request::RecoveryDiscard {
            journal,
            expected: ANY,
        },
    );
    assert_eq!(workspace.staged(), 0);
}

#[test]
fn a_journal_of_a_saved_project_replays_with_a_missing_asset() {
    let workspace = Workspace::new("replay");
    let song = workspace.at("song.aoto");
    let mut app = workspace.app();
    run(&mut app, &save(Some(song.clone())));
    let view = run(&mut app, &import(workspace.at("kick.wav")));
    drop(app);
    std::fs::remove_file(workspace.at("song.aoto.assets").join(&view.assets[0].file))
        .expect("lose");
    let mut app = workspace.app();
    let request = recover_first(&app);
    let back = run(&mut app, &request);
    assert_eq!(
        (states(&back), &back.project),
        (vec![Missing], &view.project)
    );
    let view = run(&mut app, &locate(workspace.at("kick.wav"), false));
    assert_eq!(
        (states(&view), view.revision),
        (vec![Present], back.revision)
    );
}

#[test]
fn a_missing_or_changed_asset_never_stops_opening_and_locate_wants_the_same_content() {
    let workspace = Workspace::new("locate");
    let song = workspace.at("song.aoto");
    execute_on_file(&song, &import(workspace.at("kick.wav"))).expect("import");
    let file = ProjectFile::at(&song);
    let ask = |request: &Request| file.answer(request).expect("answer");
    let shown = ask(&Request::Show);
    let asset = workspace.at("song.aoto.assets").join(&shown.assets[0].file);
    assert_eq!(states(&shown), [Present]);

    // 長さの同じ書き換えは、確かめると言ったときだけ分かる。
    std::fs::write(&asset, wav(9)).expect("change");
    assert_eq!(states(&ask(&Request::Show)), [Present]);
    assert_eq!(states(&ask(&Request::AssetVerify)), [Changed]);
    std::fs::remove_file(&asset).expect("lose");
    assert_eq!(states(&ask(&Request::Show)), [Missing]);

    let error = file
        .answer(&locate(workspace.at("hat.wav"), false))
        .expect_err("other");
    assert!(
        matches!(
            error,
            Error::File(FileError::Asset(AssetError::Different { .. }))
        ),
        "{error}"
    );
    assert_eq!(ask(&Request::Show).project, shown.project);
    let found = ask(&locate(workspace.at("kick.wav"), false));
    assert_eq!(
        (states(&found), &found.project),
        (vec![Present], &shown.project)
    );
    // 替えるのは編集で、取り消せる。ID は変わらない。
    let replaced = ask(&locate(workspace.at("hat.wav"), true));
    assert_eq!(replaced.assets[0].asset, shown.assets[0].asset);
    assert_ne!(replaced.assets[0].file, shown.assets[0].file);
    let undone = ask(&dispatch(Command::Undo));
    assert_eq!(
        (states(&undone), &undone.project),
        (vec![Present], &shown.project)
    );

    // フォルダがリンクになっていても開ける。読まない。
    let folder = workspace.at("song.aoto.assets");
    std::fs::rename(&folder, workspace.at("elsewhere")).expect("move");
    std::os::unix::fs::symlink(workspace.at("elsewhere"), &folder).expect("link");
    assert_eq!(states(&ask(&Request::Show)), [Unreadable]);
}

#[test]
fn undoing_an_import_keeps_the_file_and_a_purge_spares_everything_reachable() {
    let workspace = Workspace::new("purge");
    let song = workspace.at("song.aoto");
    let count = || workspace.wavs("song.aoto.assets");
    // 前の起動が残した、保存していない作業が、snare を使っている。
    let mut app = workspace.app();
    run(&mut app, &save(Some(song.clone())));
    run(&mut app, &import(workspace.at("snare.wav")));
    drop(app);

    let mut app = workspace.app();
    run(&mut app, &open(song.clone()));
    run(&mut app, &import(workspace.at("kick.wav")));
    let undone = run(&mut app, &dispatch(Command::Undo));
    assert_eq!((undone.project.assets.len(), count()), (0, 2));
    // やり直せるあいだは、使われている。
    let view = run(&mut app, &PURGE);
    assert_eq!((view.unused, count()), (Some(Vec::new()), 2));
    assert_eq!(states(&run(&mut app, &dispatch(Command::Redo))), [Present]);
    run(&mut app, &dispatch(Command::Undo));
    // やり直せなくなれば、どこからも使われていない。並べるだけでは消えない。
    run(&mut app, &dispatch(Command::TempoSet { bpm: 99.0 }));
    let listed = run(&mut app, &Request::AssetUnused).unused.expect("a list");
    assert_eq!((listed.len(), count()), (1, 2));

    // 読めない記録があるあいだは、何が使われているか分からない。
    let journal = app.view().recovery[0].journal;
    let file = workspace.at("recovery").join(format!("{journal}.journal"));
    let bytes = std::fs::read(&file).expect("journal");
    std::fs::write(&file, "garbage").expect("break");
    let error = app.execute(&PURGE).expect_err("unreadable work");
    assert!(matches!(error, Error::UnreadableWork { .. }), "{error}");
    assert_eq!(count(), 2);
    std::fs::write(&file, bytes).expect("restore");

    let view = run(&mut app, &PURGE);
    assert_eq!((view.unused, count()), (Some(listed), 1));
    // 作業を取り戻せば、snare はある。
    let request = Request::Recover {
        journal,
        force: true,
        expected: ANY,
    };
    assert_eq!(states(&run(&mut app, &request)), [Present]);
}

#[test]
fn a_purge_spares_what_only_the_saved_file_uses() {
    let workspace = Workspace::new("purge-file");
    let song = workspace.at("song.aoto");
    let mut app = workspace.app();
    run(&mut app, &save(Some(song.clone())));
    // ほかの aoto が、開いているファイルに取り込んで保存した。アプリは、まだ知らない。
    execute_on_file(&song, &import(workspace.at("kick.wav"))).expect("the other writer");
    let view = run(&mut app, &PURGE);
    assert_eq!((view.unused, view.assets.len()), (Some(Vec::new()), 0));
    assert_eq!(workspace.wavs("song.aoto.assets"), 1);
    // 何が使われていないかは、アプリの作業を見ないと決まらない。ファイルに対しては断る。
    for request in [Request::AssetUnused, PURGE] {
        let error = execute_on_file(&song, &request).expect_err("needs the app");
        assert!(matches!(error, Error::DocumentNeedsApp), "{error}");
    }
}

#[test]
fn a_save_as_never_takes_consent_for_the_project_file_as_consent_for_an_asset() {
    let workspace = Workspace::new("consent");
    let (song, copy) = (workspace.at("song.aoto"), workspace.at("copy.aoto"));
    let mut app = workspace.app();
    run(&mut app, &save(Some(copy.clone())));
    run(&mut app, &Request::New { expected: ANY });
    let view = run(&mut app, &import(workspace.at("kick.wav")));
    run(&mut app, &save(Some(song)));
    let theirs = workspace.at("copy.aoto.assets").join(&view.assets[0].file);
    std::fs::create_dir(workspace.at("copy.aoto.assets")).expect("dir");
    std::fs::write(&theirs, "someone's").expect("theirs");
    let found = aoto_file::identity_at(&copy)
        .expect("read")
        .expect("a file");
    let overwrite = Request::Save {
        path: Some(copy.clone()),
        overwrite: Some(aoto_ipc::FileIdentity {
            bytes: found.bytes(),
            sha256: found.sha256(),
        }),
        expected: ANY,
    };
    let before = std::fs::read(&copy).expect("read");
    let error = app.execute(&overwrite).expect_err("someone's file");
    assert!(
        matches!(error, Error::File(FileError::Foreign { .. })),
        "{error}"
    );
    assert_eq!(std::fs::read(&copy).expect("read"), before);
    assert_eq!(std::fs::read(&theirs).expect("read"), b"someone's");
    std::fs::remove_file(&theirs).expect("remove");
    assert_eq!(states(&run(&mut app, &overwrite)), [Present]);
}

#[test]
fn a_full_table_is_refused_before_the_file_is_copied() {
    let workspace = Workspace::new("full");
    let song = workspace.at("song.aoto");
    let view = execute_on_file(&song, &import(workspace.at("kick.wav"))).expect("import");
    let source = view.project.assets[0].source.clone();
    let add = Command::AssetAdd {
        source: Box::new(source),
    };
    let commands = vec![add; aoto_core::MAX_ASSETS - 1];
    let fill = Request::Batch {
        commands,
        expected: ANY,
        gesture: None,
    };
    execute_on_file(&song, &fill).expect("fill");
    let error = execute_on_file(&song, &import(workspace.at("hat.wav"))).expect_err("full");
    assert!(
        matches!(error, Error::Command(CommandError::InvalidValue(_))),
        "{error}"
    );
    assert_eq!(workspace.wavs("song.aoto.assets"), 1);
}

/// 記録のない、音声ファイルのフォルダ (取り込んで記録する前に落ちた) は、次の起動が片付ける。
/// aoto が作っていない名前のものには触らない。
#[test]
fn an_orphaned_staging_folder_is_cleared_but_not_what_someone_put_there() {
    let workspace = Workspace::new("orphan");
    drop(workspace.app());
    let folder = workspace.at("recovery/9f3c2a1b00e4d571.2.assets");
    std::fs::create_dir_all(&folder).expect("dir");
    let name = asset_file_name(&Identity::of(&wav(1)));
    std::fs::write(folder.join(name), wav(1)).expect("left");
    std::fs::write(folder.join("notes.txt"), "someone's").expect("theirs");
    let _app = workspace.app();
    let left: Vec<_> = std::fs::read_dir(&folder)
        .expect("list")
        .flatten()
        .collect();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].file_name(), "notes.txt");
}
