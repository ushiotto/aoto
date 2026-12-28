//! 見つけた音を読むスレッドが、OS の呼び出しの中でほんとうに止まっていても、待たされる人はいない: 決めた時間で「ディスクが答えない」と
//! 答え、ほかのことは進み、終えられる。遅いだけのディスクは、止まったとみなさない。
//!
//! 列の決まり (だれが、いつ、何と答えられるか) は `aoto-app/tests/sounds/reads.rs`。

#![cfg(test)]

use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use aoto_app::{
    App, AudioAsk, Document, Error, Listener, Play, Read, ReadDone, Reader, Sound, SoundHome,
    Vigil, STUCK_AFTER,
};
use aoto_core::Session;
use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace};
use aoto_ipc::{
    AudioRefusal, AudioReport, Expected, FailureKind, JobId, Request, SoundQuery, View,
};

const ANY: Expected = Expected::NOTHING;
const THREAD: &str = "the read";
const TICK: Duration = Duration::from_millis(50);
/// テストが、待ってはいけないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(120);

/// 止めるところ。
#[derive(Clone, Copy, PartialEq)]
enum At {
    /// 音を読むたびに。
    Sound,
    /// 絵の控えの名前を付け替えるとき。
    Rename,
}

/// 名前が [`THREAD`] のスレッドを、`at` で、`go` に 1 つ届くまで止めるディスク。
#[derive(Clone)]
struct Drip {
    at: At,
    arrived: Sender<()>,
    go: Arc<Mutex<Receiver<()>>>,
}

impl Drip {
    fn stop(&self) {
        if std::thread::current().name() == Some(THREAD) {
            let _ = self.arrived.send(());
            // 口が閉じたら、もう止まらない。
            let _ = self.go.lock().expect("lock").recv();
        }
    }
}

impl Files for Drip {
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut head = [0; 4];
        let sound = file.read_at(&mut head, 0).is_ok() && head == *b"RIFF";
        if sound && self.at == At::Sound {
            self.stop();
        }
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
        if self.at == At::Rename && to.to_string_lossy().starts_with("outlines-") {
            self.stop();
        }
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

struct Reads(Sender<Read>);

impl Reader for Reads {
    fn start(&mut self, read: Read) -> Result<(), String> {
        self.0.send(read).map_err(|error| error.to_string())
    }
}

/// 音を読むスレッドが、最初に止めるところで止まっているアプリ。
struct Hung {
    app: App,
    dir: PathBuf,
    ask: Request,
    job: JobId,
    reads: Receiver<Read>,
    arrived: Receiver<()>,
    go: Option<Sender<()>>,
    thread: Option<JoinHandle<ReadDone>>,
    now: Duration,
}

impl Hung {
    fn new(name: &str) -> Self {
        Self::at(name, At::Sound, &wav(600_000))
    }

    fn at(name: &str, at: At, sound: &[u8]) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-hung-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Samples")).expect("dir");
        let dir = std::fs::canonicalize(dir).expect("real");
        std::fs::write(dir.join("Samples/Long.wav"), sound).expect("wav");
        let (arrive, arrived) = channel();
        let (go, may_go) = channel();
        let disk = Drip {
            at,
            arrived: arrive,
            go: Arc::new(Mutex::new(may_go)),
        };
        let (sender, reads) = channel();
        let home = SoundHome::at(&dir.join("app"));
        let mut app = App::with_recovery_on(Session::demo(), &dir.join("recovery"), disk, |_| {})
            .with_sounds(Ok(home))
            .with_reader(Reads(sender));
        run(
            &mut app,
            &Request::SoundFolderAdd {
                path: dir.join("Samples"),
                expected: ANY,
            },
        );
        let sounds = run(&mut app, &Request::SoundScan { expected: ANY }).sounds;
        assert!(sounds.is_some());
        let found = run(&mut app, &search()).sounds.expect("sounds").page;
        let sound = found.expect("a page").sounds[0].clone();
        let ask = Request::SoundOutline {
            path: sound.path.into(),
            seen: sound.seen,
        };
        let job = run(&mut app, &ask).started.expect("a job");
        let read = reads.try_recv().expect("the read");
        let thread = std::thread::Builder::new().name(THREAD.to_owned());
        let thread = thread.spawn(move || read.run()).expect("spawn");
        arrived.recv_timeout(DEADLINE).expect("inside a read");
        Self {
            app,
            dir,
            ask,
            job,
            reads,
            arrived,
            go: Some(go),
            thread: Some(thread),
            now: Duration::ZERO,
        }
    }

    fn wait(&mut self, time: Duration) -> Vec<(JobId, FailureKind)> {
        let until = self.now + time;
        let mut ended = Vec::new();
        while self.now < until {
            self.now += TICK;
            let told = self.app.tend_lanes(self.now).into_iter();
            ended.extend(told.map(|(id, error)| (id, aoto_app::refusal(&error).kind)));
        }
        ended
    }

    /// ディスクが、また答えるようになる。
    fn answers(&mut self) -> ReadDone {
        self.go = None;
        self.thread.take().expect("once").join().expect("the read")
    }
}

/// 失敗したテストが、止まったスレッドを残さない。
impl Drop for Hung {
    fn drop(&mut self) {
        self.go = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn search() -> Request {
    Request::SoundSearch {
        query: SoundQuery::default(),
        limit: None,
        after: None,
    }
}

fn wav(bytes: u32) -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data");
    out.extend(bytes.to_le_bytes());
    out.resize(out.len() + bytes as usize, 7);
    out
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

/// `test` を、時間を決めて行う。止まったスレッドを待ってしまう誤りがあれば、黙って止まらずに、理由を言って落ちる。
fn in_time(test: impl FnOnce() + Send + 'static) {
    let (done, ended) = channel();
    let thread = std::thread::spawn(move || {
        test();
        let _ = done.send(());
    });
    match ended.recv_timeout(DEADLINE) {
        Err(RecvTimeoutError::Timeout) => panic!(
            "音の読み込みが止まっているあいだに、ほかの依頼も止まりました。\
             答えは、スレッドが返るのを待たずに出してください (aoto-app/src/reads.rs の end_read)"
        ),
        _ => thread
            .join()
            .unwrap_or_else(|failed| std::panic::resume_unwind(failed)),
    }
}

#[test]
fn everything_else_goes_on_while_a_read_hangs() {
    in_time(|| {
        let mut hung = Hung::new("beside");
        let song = hung.dir.join("a.aoto");
        for request in [
            Request::Save {
                path: Some(song),
                overwrite: None,
                expected: ANY,
            },
            Request::AssetImport {
                path: hung.dir.join("Samples/Long.wav"),
                into: None,
                seen: None,
                expected: ANY,
            },
            Request::SoundScan { expected: ANY },
            search(),
            Request::New { expected: ANY },
        ] {
            let view = run(&mut hung.app, &request);
            assert_eq!(view.read.map(|it| it.id), Some(hung.job));
        }
        assert_eq!(
            hung.wait(STUCK_AFTER + TICK),
            [(hung.job, FailureKind::NotAnswering)]
        );
        let ask = hung.ask.clone();
        let error = hung.app.execute(&ask).expect_err("at once");
        assert_eq!(aoto_app::refusal(&error).kind, FailureKind::NotAnswering);

        let done = hung.answers();
        // もう答えた読み込みは、ディスクが答えても、続きを読まない。
        assert_eq!(hung.arrived.try_iter().count(), 0);
        // 何かが届いただけでは、また頼めない: スレッドは、まだ返っていない。
        assert_eq!(hung.wait(TICK), []);
        let error = hung.app.execute(&ask).expect_err("not back yet");
        assert_eq!(aoto_app::refusal(&error).kind, FailureKind::NotAnswering);
        hung.app.execute(done).expect_err("already answered");
        run(&mut hung.app, &ask);
        let read = hung.reads.try_recv().expect("the lane is free");
        let view = hung.app.execute(read.run()).expect("drawn");
        assert!(view.sounds.expect("sounds").outline.is_some());
    });
}

#[test]
fn the_app_quits_while_a_read_hangs() {
    in_time(|| {
        let mut hung = Hung::new("quit");
        let quit = Request::Quit {
            discard: true,
            expected: ANY,
        };
        assert_eq!(run(&mut hung.app, &quit).read, None);
        assert_eq!(hung.wait(TICK), [(hung.job, FailureKind::Cancelled)]);
        let done = hung.answers();
        hung.app.execute(done).expect_err("cancelled");
    });
}

/// 控えを書く瞬間を過ぎていたら、やめたとは言わない。代わる・終えるは、それでも、すぐに答える。
#[test]
fn a_read_that_is_being_kept_is_not_said_to_be_cancelled() {
    in_time(|| {
        let mut hung = Hung::at("keeping", At::Rename, &wav(600));
        let cancel = Request::JobCancel {
            job: Some(hung.job),
        };
        let error = hung.app.execute(&cancel).expect_err("too late");
        assert!(matches!(error, Error::TooLateToCancel { job } if job == hung.job));
        assert_eq!(hung.app.read().map(|it| it.id), Some(hung.job));
        assert_eq!(hung.wait(TICK), []);
        let done = hung.answers();
        let view = hung.app.execute(done).expect("drawn");
        assert!(view.sounds.expect("sounds").outline.is_some());

        let mut hung = Hung::at("replaced", At::Rename, &wav(600));
        let ask = hung.ask.clone();
        let next = run(&mut hung.app, &ask).started.expect("a job");
        assert_eq!(hung.wait(TICK), [(hung.job, FailureKind::Replaced)]);
        assert_eq!(hung.app.read().map(|it| it.id), Some(next));
    });
}

/// 少しずつでも届いているなら、合わせて何分かかっても、終わりまで読む。
#[test]
fn a_slow_disk_is_not_taken_for_one_that_does_not_answer() {
    in_time(|| {
        let mut hung = Hung::new("slow");
        let slow = STUCK_AFTER / 2;
        let mut waited = Duration::ZERO;
        loop {
            assert_eq!(hung.wait(slow), []);
            waited += slow;
            let _ = hung.go.as_ref().expect("open").send(());
            // 次の読み込みに来たか、読み終えたか。
            let thread = hung.thread.as_ref().expect("the thread");
            while hung.arrived.recv_timeout(Duration::from_millis(1)).is_err() {
                if thread.is_finished() {
                    assert!(waited > STUCK_AFTER, "{waited:?}");
                    let done = hung.answers();
                    hung.app.execute(done).expect("drawn");
                    return;
                }
            }
        }
    });
}

/// 試し聞きの [`Play`] を、読むスレッドの代わりに受け取る。
struct Plays(Sender<Play>);

impl Sound for Plays {
    fn publish(&mut self, _: &Document) {}

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn play(&mut self, play: Play, _: bool, _: &Document) -> Result<AudioReport, AudioRefusal> {
        self.0.send(play).expect("the test");
        Err(AudioRefusal::needs_app())
    }
}

/// 数えるだけの耳。
struct Counting(Sender<usize>);

impl Listener for Counting {
    fn start(&mut self, _: u32) -> bool {
        true
    }

    fn hear(&mut self, frames: &[[f32; 2]]) -> bool {
        self.0.send(frames.len()).is_ok()
    }
}

/// 試し聞きを読むスレッドが、ほんとうに止まっていても、外から分かる。やめさせておけば、返ってきても、続きを読まない。
#[test]
fn a_preview_whose_disk_hangs_is_noticed_and_reads_no_further() {
    in_time(|| {
        let dir = std::env::temp_dir().join(format!("aoto-hung-play-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("Long.wav");
        std::fs::write(&path, wav(600_000)).expect("wav");
        let (arrive, arrived) = channel();
        let (go, may_go) = channel();
        let disk = Drip {
            at: At::Sound,
            arrived: arrive,
            go: Arc::new(Mutex::new(may_go)),
        };
        let (plays, asked) = channel();
        let mut app = App::with_sound(Session::demo(), Plays(plays)).with_files(disk);
        let request = Request::SoundPlay {
            path,
            seen: None,
            over: false,
        };
        app.execute(&request).expect_err("only handed over");
        let play = asked.try_recv().expect("the sound");
        let pulse = play.pulse();
        let mut vigil = Vigil::over(pulse.clone());
        let (heard, blocks) = channel();
        let thread = std::thread::Builder::new().name(THREAD.to_owned());
        let thread = thread.spawn(move || play.run(&mut Counting(heard)));
        let thread = thread.expect("spawn");
        arrived.recv_timeout(DEADLINE).expect("inside a read");
        // 読めているあいだは、鳴らすものが届く。
        go.send(()).expect("go on");
        arrived.recv_timeout(DEADLINE).expect("the next read");
        let before = blocks.try_iter().sum::<usize>();
        assert!(before > 0);

        let mut now = Duration::ZERO;
        while now < STUCK_AFTER {
            assert!(!vigil.look(now), "{now:?}");
            now += TICK;
        }
        assert!(vigil.look(now));
        pulse.cancel();
        drop(go);
        let refusal = thread.join().expect("the thread").expect_err("cancelled");
        assert_ne!(refusal.kind, FailureKind::NotAnswering);
        // 読んであった 64 KiB のうちだけ。
        assert!(blocks.try_iter().sum::<usize>() <= 32 * 1_024);
        let _ = std::fs::remove_dir_all(&dir);
    });
}
