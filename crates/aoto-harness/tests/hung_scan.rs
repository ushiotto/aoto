//! 音のフォルダか、aoto の設定・索引を置いたところが答えなくなって、それを調べる仕事が、OS の呼び出しの中で止まっていても、ほかのことは進む: 保存・取り込み・探す・
//! 開く・終えるは、どれも断られず、待たされない。仕事を止めているのは、ほんとうに止まったスレッド (錠を持ったまま止まれば、
//! 時間切れで落ちる)。

#![cfg(test)]

use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use aoto_app::{App, Error, Scan, Scanned, Scanner, SoundHome, Work, Worker};
use aoto_core::{Command, Session};
use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace};
use aoto_ipc::{
    Expected, FailureKind, JobId, JobKind, JobState, Request, SoundIndex, SoundQuery, SoundReport,
    View,
};

const ANY: Expected = Expected::NOTHING;

struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("aoto-sounds-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(dir.join("Samples")).expect("dir");
        let dir = std::fs::canonicalize(dir).expect("real");
        let workspace = Self { dir };
        workspace.sound("Kick.wav", 50);
        workspace.sound("Snare.wav", 60);
        workspace
    }

    fn samples(&self) -> PathBuf {
        self.dir.join("Samples")
    }

    /// 音 `name` を、`frames` フレームで置く。
    fn sound(&self, name: &str, frames: u8) -> PathBuf {
        let mut out = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0".to_vec();
        out[4] += frames * 2;
        out[40] = frames * 2;
        out.resize(out.len() + usize::from(frames) * 2, 7);
        let path = self.samples().join(name);
        std::fs::write(&path, out).expect("wav");
        path
    }

    fn home(&self) -> SoundHome {
        SoundHome::at(&self.dir.join("app"))
    }

    fn app(&self) -> App {
        App::with_recovery(Session::demo(), &self.dir.join("recovery"), |_| {})
            .with_sounds(Ok(self.home()))
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Works(Sender<Work>);

impl Worker for Works {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

struct Scans(Sender<Scan>);

impl Scanner for Scans {
    fn start(&mut self, scan: Scan) -> Result<(), String> {
        self.0.send(scan).map_err(|error| error.to_string())
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn report(view: &View) -> &SoundReport {
    view.sounds.as_ref().expect("an answer about the sounds")
}

fn add(path: &Path) -> Request {
    Request::SoundFolderAdd {
        path: path.to_owned(),
        expected: ANY,
    }
}

const SCAN: Request = Request::SoundScan { expected: ANY };

fn search(words: &str) -> Request {
    Request::SoundSearch {
        query: SoundQuery {
            words: words.to_owned(),
            ..SoundQuery::default()
        },
        limit: None,
        after: None,
    }
}

fn save(path: &Path) -> Request {
    Request::Save {
        path: Some(path.to_owned()),
        overwrite: None,
        expected: ANY,
    }
}

/// 調べる仕事が、どこで止まるか。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum At {
    /// 音のヘッダーの読み込み。
    #[default]
    Folder,
    Setting,
    Index,
    /// 索引の名前を付け替えた、すぐあと。
    Placed,
}

/// `file` が何か: 音、索引、残りは設定。
fn what(file: &File) -> At {
    let mut head = [0; 27];
    let _ = file.read_at(&mut head, 0);
    if head.starts_with(b"RIFF") {
        At::Folder
    } else if head == *b"{\"format\":\"aoto-sound-index" {
        At::Index
    } else {
        At::Setting
    }
}

/// 閉じているあいだ、名前が [`Gate::THREAD`] のスレッドを、決めたところで止めておくディスク。
#[derive(Default)]
struct Gate {
    at: At,
    open: Mutex<bool>,
    changed: Condvar,
    /// 止まったら、知らせる先。
    stuck: Mutex<Option<Sender<()>>>,
}

impl Gate {
    const THREAD: &str = "the scan";

    fn open(&self) {
        *self.open.lock().expect("lock") = true;
        self.changed.notify_all();
    }

    /// いま `at` にいる。そこで止まるスレッドなら、開くまで止まる。
    fn pass(&self, at: At) {
        if at == self.at && std::thread::current().name() == Some(Self::THREAD) {
            if let Some(stuck) = self.stuck.lock().expect("lock").take() {
                stuck.send(()).expect("the test is waiting");
            }
            let open = self.open.lock().expect("lock");
            let _open = self.changed.wait_while(open, |open| !*open);
        }
    }
}

#[derive(Clone)]
struct Slow(Arc<Gate>);

impl Files for Slow {
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.pass(what(file));
        Disk.read(file, buffer)
    }
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        Disk.write(file, bytes)
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        Disk.sync(file)
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        let done = Disk.rename(dir, from, to, replace);
        self.0.pass(At::Placed);
        done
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

/// 音のフォルダが答えなくなり、調べる仕事が、その読み込みの中で止まっているアプリ。
struct Stuck {
    workspace: Workspace,
    app: App,
    works: Receiver<Work>,
    gate: Arc<Gate>,
    scan: JobId,
    thread: Option<JoinHandle<Scanned>>,
}

impl Stuck {
    fn new(name: &str, at: At) -> Self {
        let workspace = Workspace::new(name);
        // 前に調べた索引がある。
        let mut before = workspace.app();
        run(&mut before, &add(&workspace.samples()));
        run(&mut before, &SCAN);
        workspace.sound("New.wav", 70);

        let gate = Arc::new(Gate {
            at,
            ..Gate::default()
        });
        let (sender, stuck) = channel();
        *gate.stuck.lock().expect("lock") = Some(sender);
        let recovery = workspace.dir.join("recovery");
        let files = Slow(Arc::clone(&gate));
        let (work_to, works) = channel();
        let (scan_to, scans) = channel();
        let mut app = App::with_recovery_on(Session::demo(), &recovery, files, |_| {})
            .with_sounds(Ok(workspace.home()))
            .with_worker(Works(work_to))
            .with_scanner(Scans(scan_to));
        let started = run(&mut app, &SCAN);
        let scan = started.started.expect("a job");
        let work: Scan = scans.try_recv().expect("the scan");
        let thread = std::thread::Builder::new().name(Gate::THREAD.to_owned());
        let thread = thread.spawn(move || work.run()).expect("spawn");
        let inside = stuck.recv_timeout(Duration::from_secs(60));
        inside.expect("the scan is in the folder");
        Self {
            workspace,
            app,
            works,
            gate,
            scan,
            thread: Some(thread),
        }
    }

    /// 依頼を実行する。仕事になったなら、終わりまで進める。
    fn run(&mut self, request: &Request) -> View {
        let begun = run(&mut self.app, request);
        let view = if begun.started.is_some() {
            let finished = self.works.try_recv().expect("a job").run();
            self.app.execute(finished).expect("the job")
        } else {
            begun
        };
        let scan = view.scan.as_ref().expect("the scan goes on");
        assert_eq!((scan.id, scan.kind), (self.scan, JobKind::Scan));
        assert_eq!(scan.state, JobState::Running, "{request:?}");
        view
    }

    /// 止まっていたフォルダが、答えるようになる。
    fn answers(&mut self) -> Scanned {
        self.gate.open();
        let thread = self.thread.take().expect("once");
        thread.join().expect("the scan")
    }
}

/// 失敗したテストが、止まったスレッドを残さない。
impl Drop for Stuck {
    fn drop(&mut self) {
        self.gate.open();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[test]
fn everything_else_goes_on_while_a_scan_hangs_in_a_folder_that_does_not_answer() {
    in_time(|| everything_else_goes_on(Stuck::new("hang", At::Folder)));
}

/// 仕事が、aoto の設定や索引を読むところで止まっても、同じ: 開いた索引の錠を、読むあいだは持たない。
#[test]
fn everything_else_goes_on_while_a_scan_hangs_in_the_setting_or_the_index() {
    in_time(|| everything_else_goes_on(Stuck::new("setting", At::Setting)));
    in_time(|| everything_else_goes_on(Stuck::new("index", At::Index)));
}

/// 索引を置き換えたあとで「やめる」と言っても、やめたことにはならず、そう断られる。終えるときも、やめたとは言わない。
#[test]
fn a_scan_that_has_replaced_the_index_cannot_be_cancelled() {
    let mut stuck = Stuck::new("late", At::Placed);
    let cancel = Request::JobCancel {
        job: Some(stuck.scan),
    };
    let error = stuck.app.execute(&cancel).expect_err("too late");
    assert!(matches!(error, Error::TooLateToCancel { job } if job == stuck.scan));
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    let scan = run(&mut stuck.app, &quit).scan.expect("the scan");
    assert_eq!(scan.state, JobState::Running);
    let scanned = stuck.answers();
    let view = stuck.app.execute(scanned).expect("done");
    assert_eq!(report(&view).index, SoundIndex::Ready { sounds: 3 });
}

/// `test` を、時間を決めて行う。止まったスレッドを待ってしまう誤りがあれば、CI の制限まで黙って止まらずに、理由を言って落ちる。
fn in_time(test: impl FnOnce() + Send + 'static) {
    let (done, ended) = channel();
    let thread = std::thread::spawn(move || {
        test();
        done.send(()).expect("the test is waiting");
    });
    match ended.recv_timeout(Duration::from_secs(120)) {
        Err(RecvTimeoutError::Timeout) => panic!(
            "調べる仕事が止まっているあいだに、ほかの依頼も止まりました。\
             読み込みのあいだ持っている錠 (aoto-file/src/sounds/mod.rs の open_index など) を、読む前に手放してください"
        ),
        // 終わったか、途中で落ちた。
        _ => thread.join().unwrap_or_else(|failed| std::panic::resume_unwind(failed)),
    }
}

fn everything_else_goes_on(mut stuck: Stuck) {
    let (first, second) = (
        stuck.workspace.dir.join("a.aoto"),
        stuck.workspace.dir.join("b.aoto"),
    );
    // 保存する (取り込んだ音の置き場所が決まる)。
    assert_eq!(stuck.run(&save(&first)).path.as_deref(), first.to_str());
    // 探す: 前の索引から、しるしも付いて。
    let found = stuck.run(&search("kick"));
    let page = report(&found).page.clone().expect("a page");
    assert_eq!(page.matched, 1);
    let kick = page.sounds[0].clone();
    // 取り込む。見つけた音も、そのしるしのまま。
    let import = Request::AssetImport {
        path: kick.path.into(),
        slot: None,
        seen: Some(kick.seen),
        expected: ANY,
    };
    assert_eq!(stuck.run(&import).project.assets.len(), 1);
    // 音声ファイルを写す、別の場所への保存も。
    assert_eq!(stuck.run(&save(&second)).path.as_deref(), second.to_str());
    // 編集し、保存し、別の文書を開く。
    stuck.run(&Request::Dispatch {
        command: Command::TempoSet { bpm: 99.0 },
        expected: ANY,
        gesture: None,
    });
    stuck.run(&Request::Save {
        path: None,
        overwrite: None,
        expected: ANY,
    });
    let open = |path: &Path| Request::Open {
        path: path.to_owned(),
        expected: ANY,
    };
    stuck.run(&open(&first));
    stuck.run(&Request::New { expected: ANY });
    stuck.run(&Request::SoundFolders);

    // もう 1 つは始めない。ほかの仕事が進んでいるときと同じ種類で断る。
    for request in [SCAN, add(&stuck.workspace.dir)] {
        let error = stuck.app.execute(&request).expect_err("one at a time");
        assert!(matches!(error, Error::ScanRunning { job } if job == stuck.scan));
        assert_eq!(aoto_app::refusal(&error).kind, FailureKind::JobRunning);
    }

    // 答えるようになれば、頼まれたときと違う文書でも、終わる。
    let document = stuck.app.view().document;
    let scanned = stuck.answers();
    assert_eq!(scanned.job(), stuck.scan);
    let view = stuck.app.execute(scanned).expect("the scan");
    assert_eq!(report(&view).opened, Some(1));
    assert_eq!(report(&view).index, SoundIndex::Ready { sounds: 3 });
    assert_eq!((view.document, view.scan), (document, None));
}

#[test]
fn the_app_quits_while_a_scan_hangs() {
    let mut stuck = Stuck::new("quit", At::Folder);
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    let view = run(&mut stuck.app, &quit);
    let state = view.scan.expect("the scan").state;
    assert_eq!(state, JobState::Cancelling, "終えるときは、やめさせる");
    let index = stuck.workspace.dir.join("app/sounds.index");
    let before = std::fs::read(&index).expect("index");
    let scanned = stuck.answers();
    let error = stuck.app.execute(scanned).expect_err("stopped");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
    assert_eq!(std::fs::read(&index).expect("index"), before);
}

/// 仕事の名前は、どちらの列でも同じように使える。名前のない「やめる」は、並んで進むほうには届かない。
#[test]
fn a_scan_is_asked_about_and_cancelled_by_its_name() {
    let mut stuck = Stuck::new("cancel", At::Folder);
    let (scan, mut other) = (stuck.scan, stuck.workspace.app());
    let status = Request::JobStatus { job: scan };
    let running = run(&mut stuck.app, &status);
    assert_eq!(
        (running.job, running.scan.map(|it| it.id)),
        (None, Some(scan))
    );
    let unnamed = Request::JobCancel { job: None };
    let error = stuck.app.execute(&unnamed).expect_err("which one?");
    assert!(matches!(error, Error::NoSuchJob));

    // ほかの仕事を、名前なしでやめても、調べるほうは続く。
    let song = stuck.workspace.dir.join("a.aoto");
    stuck.run(&save(&song));
    let import = Request::AssetImport {
        path: stuck.workspace.samples().join("Kick.wav"),
        slot: None,
        seen: None,
        expected: ANY,
    };
    let import = run(&mut stuck.app, &import).started.expect("a job");
    let view = run(&mut stuck.app, &unnamed);
    assert_eq!(view.job.expect("the import").state, JobState::Cancelling);
    assert_eq!(view.scan.expect("the scan").state, JobState::Running);
    let finished = stuck.works.try_recv().expect("the import").run();
    stuck.app.execute(finished).expect_err("cancelled");
    assert_ne!(import, scan);

    let view = run(&mut stuck.app, &Request::JobCancel { job: Some(scan) });
    assert_eq!(view.scan.expect("the scan").state, JobState::Cancelling);
    let scanned = stuck.answers();
    let error = stuck.app.execute(scanned).expect_err("cancelled");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
    let again = stuck.app.execute(&status).expect_err("the same answer");
    assert_eq!(aoto_app::refusal(&again).kind, FailureKind::Cancelled);
    // 前の索引のまま。
    let listed = run(&mut other, &Request::SoundFolders);
    assert_eq!(report(&listed).index, SoundIndex::Ready { sounds: 2 });
}

#[test]
fn the_result_of_a_scan_is_given_to_whoever_asks_by_its_name() {
    let mut stuck = Stuck::new("result", At::Folder);
    let status = Request::JobStatus { job: stuck.scan };
    let scanned = stuck.answers();
    stuck.app.execute(scanned).expect("the scan");
    for _ in 0..2 {
        let view = run(&mut stuck.app, &status);
        let job = view.scan.clone().expect("the ended scan");
        assert_eq!((job.state, job.found), (JobState::Done, Some(3)));
        assert_eq!(report(&view).opened, Some(1));
        assert_eq!(view.job, None);
    }
    assert_eq!(run(&mut stuck.app, &Request::Show).scan, None);
}
