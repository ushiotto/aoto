//! 保存を、アプリ本体が別のスレッドで書くこと。ドライブが答えなくなっても、ほかの依頼に答え続けること。

use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::io::Result as Io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use aoto_core::{Command, Session};
use aoto_file::{Dir, Disk, Files, Which};
use aoto_ipc::{AppReason, DiskRefusal, Expected, FailureKind, JobState, Request, View};
use aoto_props::Over;

use super::answers::answer;
use super::audio_control::Controller;
use super::audio_devices::mock::{device, Mock};
use super::preferences::Preferences;
use super::tests::dispatch;
use super::AppState;

/// テストが、来ないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(60);
const ANY: Expected = Expected::NOTHING;

/// `drive` というフォルダだけが、頼まれているあいだ、触ったスレッドを返さないディスク。
#[derive(Clone, Default)]
struct Silent(Arc<(Mutex<bool>, Condvar)>);

impl Silent {
    fn hush(&self, silent: bool) {
        *self.0 .0.lock().expect("lock") = silent;
        self.0 .1.notify_all();
    }

    fn touch(&self, path: &Path) {
        if path.components().any(|own| own.as_os_str() == "drive") {
            let silent = self.0 .0.lock().expect("lock");
            let woken = self.0 .1.wait_timeout_while(silent, DEADLINE, |own| *own);
            drop(woken.expect("lock"));
        }
    }
}

aoto_props::files!(Silent);
impl Over for Silent {
    fn open_folder(&self, which: Which<'_>) -> Io<Dir> {
        match which {
            Which::At(path) | Which::Exactly(path) => self.touch(path),
            Which::From(dir, _) | Which::Inside(dir, _) => self.touch(dir.path()),
        }
        Disk.open_folder(which)
    }

    fn open_file(&self, path: &Path) -> Io<File> {
        self.touch(path);
        Disk.open_file(path)
    }

    fn metadata(&self, path: &Path) -> Io<Metadata> {
        self.touch(path);
        Disk.metadata(path)
    }

    fn real_path(&self, path: &Path) -> Io<PathBuf> {
        self.touch(path);
        Disk.real_path(path)
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> Io<File> {
        self.touch(dir.path());
        Disk.create(dir, name, mode)
    }
}

/// `drive` と `here` のあるフォルダと、保存を 1 つに 1 本のスレッドで書くアプリ本体。
struct Bench {
    folder: aoto_cases::Folder,
    drive: Silent,
    state: Arc<AppState>,
}

impl Bench {
    /// `drive/song.aoto` には、前の起動の、保存していない作業 (テンポ 77) が残っている。
    fn new(name: &str) -> Self {
        let folder = aoto_cases::Folder::new(name);
        for own in ["drive", "here"] {
            std::fs::create_dir(folder.join(own)).expect("a folder");
        }
        let recovery = folder.join("recovery");
        let mut before = aoto_app::App::with_recovery(Session::default(), &recovery, |_| {});
        let song = folder.join("drive/song.aoto");
        before.execute(&save(Some(song))).expect("saved");
        before.execute(&tempo(77.0)).expect("an edit");
        drop(before);

        let drive = Silent::default();
        let mock = Mock::with(vec![device("mock:a")]);
        let audio = Controller::new(mock, Preferences::nowhere(), || 0);
        let state = AppState::starting_from(Session::default(), audio, Ok(&recovery));
        let files = drive.clone();
        let (state, stores) = state.with(|app| app.with_files(files)).with_saves();
        let state = Arc::new(state);
        // 本体の `jobs::save_apart` と同じ: 届いたら、それだけのスレッドで書く。
        let own = Arc::downgrade(&state);
        std::thread::spawn(move || {
            for store in stores {
                let own = own.clone();
                std::thread::spawn(move || own.upgrade().map(|state| state.store_through(store)));
            }
        });
        Self {
            folder,
            drive,
            state,
        }
    }

    fn ask(&self, request: &Request) -> Result<View, aoto_ipc::Refusal> {
        answer(&self.state, request, None).map(aoto_ipc::Numbered::into_view)
    }

    fn here(&self) -> PathBuf {
        self.folder.join("here/song.aoto")
    }
}

fn save(path: Option<PathBuf>) -> Request {
    Request::Save {
        path,
        overwrite: None,
        expected: ANY,
    }
}

fn tempo(bpm: f64) -> Request {
    dispatch(Command::TempoSet { bpm })
}

fn tempo_in(path: &Path) -> f64 {
    let text = std::fs::read_to_string(path).expect("a file");
    let session = aoto_file::format::decode(&text).expect("a project");
    session.project().tempo_at_start()
}

/// ふつうのディスクへの保存は、済んでから答える: 始まっただけの仕事には見えない。断られたら、その理由で断る。
#[test]
fn a_save_on_a_disk_that_answers_is_answered_when_it_is_done() {
    let bench = Bench::new("saving-plain");
    bench.ask(&tempo(91.0)).expect("an edit");
    let view = bench.ask(&save(Some(bench.here()))).expect("saved");
    assert!(!view.dirty && view.started.is_none());
    assert_eq!(tempo_in(&bench.here()).to_bits(), 91.0_f64.to_bits());

    std::fs::write(bench.here(), "somebody's").expect("the other writer");
    bench.ask(&tempo(92.0)).expect("an edit");
    let refused = bench.ask(&save(None)).expect_err("somebody's");
    assert_eq!(refused.kind, FailureKind::Conflict);
}

/// 1 つのドライブが答えなくなった。そこにある作業は、見られないと断られてから、見ずに取り戻せる。そこへの保存は、始まったとだけ答え、
/// そのあいだも編集・停止・別の場所への保存は通る。ドライブが戻れば、何も残らない。
#[test]
fn work_is_taken_back_from_a_silent_drive_and_saved_elsewhere() {
    let bench = Bench::new("saving-silent");
    bench.drive.hush(true);

    let journal = bench.ask(&Request::Show).expect("shown").recovery[0].journal;
    let recover = |force| Request::Recover {
        journal,
        force,
        expected: ANY,
    };
    let refused = bench.ask(&recover(false)).expect_err("nobody can look");
    let why = refused.app.expect("a reason");
    let silent = DiskRefusal::NotAnswering;
    assert!(
        matches!(&*why, AppReason::ProjectNotRead { why, .. } if *why == silent),
        "{why:?}"
    );
    let view = bench.ask(&recover(true)).expect("without looking");
    assert!(view.dirty);
    assert_eq!(view.project.tempo_at_start().to_bits(), 77.0_f64.to_bits());

    let view = bench.ask(&save(None)).expect("begun");
    let job = view.started.expect("it goes on by itself");
    assert!(view.dirty);
    let again = bench.ask(&save(None)).expect_err("one at a time");
    assert!(
        matches!(again.app.as_deref(), Some(AppReason::SaveRunning { .. })),
        "{again:?}"
    );
    bench.ask(&tempo(78.0)).expect("an edit");
    bench
        .ask(&dispatch(Command::TransportStop))
        .expect("a stop");

    let view = bench.ask(&save(Some(bench.here()))).expect("elsewhere");
    assert!(!view.dirty && view.started.is_none());
    assert_eq!(tempo_in(&bench.here()).to_bits(), 78.0_f64.to_bits());
    let status = bench
        .ask(&Request::JobStatus { job })
        .expect_err("given up");
    assert_eq!(status.kind, FailureKind::Cancelled, "{status:?}");

    // 終えるときも、答えないドライブは、決めた時間しか待たない。
    assert!(!bench.state.jobs_settle(Duration::from_millis(30)));
    bench.drive.hush(false);
    assert!(bench.state.jobs_settle(DEADLINE));
    let view = bench.ask(&Request::Show).expect("shown");
    assert!(
        !view.dirty
            && view
                .job
                .as_ref()
                .is_none_or(|own| own.state != JobState::Running)
    );
    let left = std::fs::read_dir(bench.folder.join("drive")).expect("list");
    let left: Vec<_> = left.map(|own| own.expect("entry").file_name()).collect();
    assert!(
        left.iter()
            .all(|own| own == "song.aoto" || own == ".song.aoto.lock"),
        "{left:?}"
    );
}
