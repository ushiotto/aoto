//! ファイルに対する取り込み (`aoto song.aoto asset-import …`) が、写すあいだプロジェクトを排他しないこと。
//! 先を越されても、相手の版も、自分の取り込みも、消えないこと。

#![expect(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "並んで動く、ほかの aoto の代わり"
)]

use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aoto_app::{execute_on_file, ProjectFile};
use aoto_core::{asset_file_name, Command};
use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Identify, Identity, Replace, LOCK_WAIT};
use aoto_ipc::{AssetStatus, Expected, Request};

use crate::jobs::long_wav;
use crate::studio::*;

type Act = Box<dyn FnMut() + Send>;

/// いつ、頼まれたことをするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    /// 排他されていないうちに、音を 1 つ写し終えたところ。
    Copied,
    /// そのあと、もうある同じ中身のファイルと比べるところ (もとが変わっていないかは、もう確かめてある)。
    Examined,
}

/// プロジェクトが排他されているあいだに動いた量を数え、決めたとき ([`When`]) に、頼まれたことをする。
#[derive(Clone)]
struct Meddling {
    lock: PathBuf,
    when: When,
    copied: Arc<AtomicBool>,

    /// 排他されているあいだに読み書きしたバイト数と、いないあいだの。
    held: Arc<AtomicU64>,
    free: Arc<AtomicU64>,
    /// あと何回するか。
    times: Arc<AtomicUsize>,
    act: Arc<Mutex<Act>>,
}

impl Meddling {
    fn with(song: &Path, times: usize, act: impl FnMut() + Send + 'static) -> Self {
        Self {
            when: When::Copied,
            copied: Arc::default(),
            lock: song.with_file_name(".song.aoto.lock"),
            held: Arc::default(),
            free: Arc::default(),
            times: Arc::new(AtomicUsize::new(times)),
            act: Arc::new(Mutex::new(Box::new(act))),
        }
    }

    fn is_held(&self) -> bool {
        File::open(&self.lock).is_ok_and(|lock| lock.try_lock().is_err())
    }

    fn act(&self, now: When) {
        let less = |times: usize| times.checked_sub(1);
        let may = || {
            self.times
                .try_update(Ordering::SeqCst, Ordering::SeqCst, less)
        };
        if self.when == now && !self.is_held() && may().is_ok() {
            (self.act.lock().expect("lock"))();
        }
    }

    fn moved(&self, bytes: usize) {
        let held = self.is_held();
        let count = if held { &self.held } else { &self.free };
        count.fetch_add(bytes as u64, Ordering::SeqCst);
    }
}

impl Files for Meddling {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.copied.swap(false, Ordering::SeqCst) {
            self.act(When::Examined);
        }
        let read = Disk.read(file, buffer)?;
        self.moved(read);
        Ok(read)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.moved(bytes.len());
        Disk.write(file, bytes)
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        if file.metadata()?.len() == wav(0).len() as u64 {
            self.copied.store(true, Ordering::SeqCst);
            self.act(When::Copied);
        }
        Disk.sync(file)
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        Disk.sync_dir(dir)
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

/// 音を 1 つ使う、保存した曲。
fn song(workspace: &Workspace) -> PathBuf {
    let song = workspace.at("song.aoto");
    execute_on_file(&song, &import(workspace.at("kick.wav"))).expect("import");
    song
}

/// ほかの aoto の、短い編集。呼ぶたびに、トラックが 1 つ増える。
fn another_edit(song: &Path) {
    let add = Command::TrackAdd {
        name: "other".into(),
    };
    execute_on_file(song, &dispatch(add)).expect("the project is not locked");
}

/// `path` と同じ中身の、どこからも使われていないファイルを、音声ファイルのフォルダに置いておく。
fn already_there(workspace: &Workspace, path: &Path) {
    let name = asset_file_name(&Identity::of(&std::fs::read(path).expect("read")));
    let stored = workspace.at("song.aoto.assets").join(name);
    std::fs::copy(path, stored).expect("copy");
}

/// 開き直して、使っている音がすべてそろっているか。返すのは、トラックの数と、音の名前。
fn opened(workspace: &Workspace, song: &Path) -> (usize, Vec<String>) {
    let mut app = workspace.app();
    run(&mut app, &open(song.to_owned()));
    let view = run(&mut app, &Request::AssetVerify);
    assert!(states(&view).iter().all(|own| *own == AssetStatus::Ok));
    let project = app.document().session().project();
    let names = project.assets.iter().map(|own| own.source.name.clone());
    (project.tracks.len(), names.collect())
}

/// 書きかけと書き留めが、残っていないこと。
fn nothing_half_done(workspace: &Workspace) {
    for folder in ["", "song.aoto.assets"] {
        for entry in std::fs::read_dir(workspace.at(folder)).expect("list") {
            let name = entry.expect("entry").file_name();
            let name = name.to_string_lossy();
            assert!(
                !name.contains(".aoto-tmp-") && !name.contains(".aoto-note"),
                "{name}"
            );
        }
    }
}

#[test]
fn copying_a_sound_does_not_lock_the_project_however_long_it_is() {
    let mut held = Vec::new();
    for bytes in [10_000, 4_000_000] {
        let workspace = Workspace::new("free");
        let song = song(&workspace);
        std::fs::write(workspace.at("long.wav"), long_wav(9, bytes)).expect("wav");
        let files = Meddling::with(&song, 0, || {});
        let import = import(workspace.at("long.wav"));
        let done = ProjectFile::at(&song).answer_on(files.clone(), &import);
        assert_eq!(done.expect("import").assets.len(), 2);
        assert!(files.free.load(Ordering::SeqCst) >= bytes as u64);
        held.push(files.held.load(Ordering::SeqCst));
    }
    // 排他しているあいだに動くのは、プロジェクトファイルだけ。長さの桁が違うぶん (数バイト) しか変わらない。
    assert!(held[0] > 0 && held[1].abs_diff(held[0]) < 100, "{held:?}");
}

#[test]
fn a_save_during_the_copy_does_not_wait_and_is_not_overwritten() {
    let workspace = Workspace::new("between");
    let song = song(&workspace);
    let mut app = workspace.app();
    run(&mut app, &open(song.clone()));
    let files = Meddling::with(&song, 1, move || {
        let add = Command::TrackAdd { name: "app".into() };
        run(&mut app, &dispatch(add));
        run(&mut app, &save(None));
    });
    let request = import(workspace.at("hat.wav"));
    let once = Meddling::with(&song, 0, || {});
    let view = ProjectFile::at(&song).answer_on(files.clone(), &request);
    assert_eq!(states(&view.expect("import")), [AssetStatus::Ok; 2]);
    assert_eq!(
        opened(&workspace, &song),
        (1, vec!["kick.wav".into(), "hat.wav".into()])
    );
    nothing_half_done(&workspace);
    // 写したものは、次の回に持ち越す: 2 度は写さない。
    let another = import(workspace.at("snare.wav"));
    let view = ProjectFile::at(&song).answer_on(once.clone(), &another);
    assert_eq!(view.expect("import").assets.len(), 3);
    let copied = |files: &Meddling| files.free.load(Ordering::SeqCst);
    assert_eq!(copied(&files), copied(&once));
}

#[test]
fn a_source_that_changed_between_two_rounds_is_copied_anew() {
    let workspace = Workspace::new("changed");
    let song = song(&workspace);
    let source = workspace.at("hat.wav");
    already_there(&workspace, &source);
    let (path, place) = (song.clone(), source.clone());
    let files = Meddling::with(&song, 1, move || {
        another_edit(&path);
        std::fs::write(&place, wav(7)).expect("write");
    });
    let files = Meddling {
        when: When::Examined,
        ..files
    };
    let done = ProjectFile::at(&song).answer_on(files, &import(source));
    done.expect("import");
    let stored = std::fs::read_dir(workspace.at("song.aoto.assets")).expect("list");
    let stored = stored.map(|own| std::fs::read(own.expect("entry").path()).expect("read"));
    assert!(
        stored.into_iter().any(|own| own == wav(7)),
        "the new content"
    );
    assert_eq!(opened(&workspace, &song).0, 1, "the other edit is there");
    nothing_half_done(&workspace);
}

#[test]
fn an_import_that_is_always_overtaken_still_arrives() {
    let workspace = Workspace::new("always");
    let song = song(&workspace);
    let source = workspace.at("hat.wav");
    already_there(&workspace, &source);
    let (path, place) = (song.clone(), source.clone());
    // 写すたびに先を越され、もとも書き直されるので、持ち越せない。4 回めは、はじめから排他する。
    let files = Meddling::with(&song, 3, move || {
        another_edit(&path);
        std::fs::write(&place, wav(2)).expect("write");
    });
    let files = Meddling {
        when: When::Examined,
        ..files
    };
    let done = ProjectFile::at(&song).answer_on(files.clone(), &import(source));
    assert_eq!(states(&done.expect("import")), [AssetStatus::Ok; 2]);
    assert_eq!(
        files.times.load(Ordering::SeqCst),
        0,
        "every round was overtaken"
    );
    assert!(files.held.load(Ordering::SeqCst) > wav(2).len() as u64);
    let (tracks, names) = opened(&workspace, &song);
    assert_eq!((tracks, names.len()), (3, 2), "no edit is lost");
    nothing_half_done(&workspace);
}

#[test]
fn a_caller_who_says_what_they_saw_is_refused_when_overtaken() {
    let workspace = Workspace::new("expected");
    let song = song(&workspace);
    let file = ProjectFile::at(&song);
    let seen = file.answer(&Request::Show).expect("show");
    let request = Request::AssetImport {
        path: workspace.at("hat.wav"),
        into: None,
        seen: None,
        expected: Expected::seen(seen.document, seen.revision),
    };
    let path = song.clone();
    let files = Meddling::with(&song, 1, move || another_edit(&path));
    let refused = file.answer_on(files, &request).expect_err("overtaken");
    assert!(refused.is_stale(), "{refused}");
    assert_eq!(opened(&workspace, &song), (1, vec!["kick.wav".into()]));
    assert_eq!(workspace.wavs("song.aoto.assets"), 1);
    nothing_half_done(&workspace);
}

#[test]
fn eight_imports_side_by_side_all_arrive_once() {
    let workspace = Workspace::new("eight");
    let song = workspace.at("song.aoto");
    let names: Vec<_> = (0..8).map(|nth| format!("{nth}.wav")).collect();
    std::thread::scope(|scope| {
        for (nth, name) in names.iter().enumerate() {
            let source = workspace.at(name);
            std::fs::write(&source, wav(100 + u8::try_from(nth).expect("small"))).expect("wav");
            let song = &song;
            scope.spawn(move || execute_on_file(song, &import(source)).expect("import"));
        }
    });
    let (_, mut arrived) = opened(&workspace, &song);
    arrived.sort();
    assert_eq!(arrived, names);
    assert_eq!(workspace.wavs("song.aoto.assets"), 8);
    nothing_half_done(&workspace);
    // 1 つずつ取り消せる。
    for left in (0..8).rev() {
        let view = execute_on_file(&song, &dispatch(Command::Undo)).expect("undo");
        assert_eq!(view.project.assets.len(), left);
    }
}

#[test]
fn a_round_lets_go_of_the_folder_when_the_project_stays_locked() {
    let workspace = Workspace::new("both");
    let song = song(&workspace);
    let (begun, has_begun) = channel();
    let files = Meddling::with(&song, 1, move || begun.send(()).expect("the test listens"));
    std::thread::scope(|scope| {
        let request = import(workspace.at("hat.wav"));
        let file = ProjectFile::at(&song);
        let importing = scope.spawn(move || file.answer_on(files, &request));
        has_begun.recv().expect("begun");
        // はじめから排他する書き手と同じく、プロジェクト、フォルダの順に取る。
        let project = File::open(workspace.at(".song.aoto.lock")).expect("open");
        project.lock().expect("lock");
        let folder = File::open(workspace.at("song.aoto.assets/.import.lock")).expect("open");
        // ほんとうの書き手は、ここであきらめる。
        let since = Instant::now();
        while folder.try_lock().is_err() {
            assert!(since.elapsed() < LOCK_WAIT, "both wait for each other");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!importing.is_finished());
        drop((folder, project));
        let view = importing.join().expect("join").expect("import");
        assert_eq!(view.assets.len(), 2);
    });
    nothing_half_done(&workspace);
}

#[test]
fn an_import_that_dies_anywhere_leaves_the_project_before_or_after_it() {
    let mut finished = false;
    for at in 0..60 {
        let workspace = Workspace::new("dies");
        let song = song(&workspace);
        let files = Dying::healthy();
        files.left.store(at, Ordering::SeqCst);
        let request = import(workspace.at("hat.wav"));
        let done = ProjectFile::at(&song).answer_on(files, &request);
        let (_, names) = opened(&workspace, &song);
        match done {
            Ok(_) => {
                assert_eq!(names, ["kick.wav", "hat.wav"], "{at}");
                finished = true;
            }
            Err(error) if error.is_not_durable() => assert_eq!(names.len(), 2),
            Err(_) => assert_eq!(names, ["kick.wav"], "{at}"),
        }
        // 残ったものは、次の取り込みのじゃまをしない。
        execute_on_file(&song, &import(workspace.at("snare.wav"))).expect("the next one");
        opened(&workspace, &song);
    }
    assert!(finished, "手順が 60 の操作で終わりません");
}
