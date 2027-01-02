//! 保存を、アプリ本体が別のスレッドで書くこと。ドライブが答えなくなっても、ほかの依頼に答え続けること。

use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::io::Result as Io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use aoto_core::{Command, Session};
use aoto_file::{Dir, Disk, Files, Which};
use aoto_ipc::{
    AppReason, DiskRefusal, Expected, ExportFormat, ExportOrder, ExportTail, ExportWhat,
    FailureKind, JobState, MidiExportOrder, MidiWhat, Request, Saving, View,
};
use aoto_props::Over;

use super::answers::{answer, handle};
use super::audio_control::Controller;
use super::audio_devices::mock::{device, Mock};
use super::jobs::{From, Told};
use super::preferences::Preferences;
use super::tests::dispatch;
use super::AppState;

/// テストが、来ないものを待っているとみなすまで。
pub(super) const DEADLINE: Duration = Duration::from_secs(60);
pub(super) const ANY: Expected = Expected::NOTHING;

/// `drive` というフォルダだけが、頼まれているあいだ、触ったスレッドを返さないディスク。
#[derive(Clone, Default)]
pub(super) struct Silent(Arc<(Mutex<bool>, Condvar)>, Arc<AtomicBool>);

impl Silent {
    pub(super) fn hush(&self, silent: bool) {
        *self.0 .0.lock().expect("lock") = silent;
        self.0 .1.notify_all();
    }

    /// 次に触ったスレッドを、落とす。
    pub(super) fn break_once(&self) {
        self.1.store(true, Ordering::SeqCst);
    }

    fn touch(&self, path: &Path) {
        if path.components().any(|own| own.as_os_str() == "drive") {
            assert!(!self.1.swap(false, Ordering::SeqCst), "a broken look");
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
pub(super) struct Bench {
    pub(super) folder: aoto_cases::Folder,
    pub(super) drive: Silent,
    pub(super) state: Arc<AppState>,
    /// 終わった保存について、画面に知らせること。
    pub(super) told: Receiver<Told>,
}

impl Bench {
    /// `drive/song.aoto` には、前の起動の、保存していない作業 (テンポ 77) が残っている。
    pub(super) fn new(name: &str) -> Self {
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
        let (state, works) = state.with_jobs();
        let state = Arc::new(state);
        // 本体の `jobs::save_apart` と同じ: 届いたら、それだけのスレッドで書く。
        let own = Arc::downgrade(&state);
        let (tell, told) = std::sync::mpsc::channel();
        let (other, copied) = (own.clone(), tell.clone());
        std::thread::spawn(move || {
            for work in works {
                let told = other.upgrade().map(|state| state.work_through(work));
                if told.is_none_or(|told| copied.send(told).is_err()) {
                    return;
                }
            }
        });
        std::thread::spawn(move || {
            for store in stores {
                let (own, tell) = (own.clone(), tell.clone());
                std::thread::spawn(move || {
                    let told = own.upgrade().map(|state| state.store_through(store));
                    told.is_some_and(|told| tell.send(told).is_ok())
                });
            }
        });
        Self {
            folder,
            drive,
            state,
            told,
        }
    }

    pub(super) fn ask(&self, request: &Request) -> Result<View, aoto_ipc::Refusal> {
        answer(&self.state, request, None).map(aoto_ipc::Numbered::into_view)
    }

    /// `drive/mine.aoto` を、いま開いているファイルにして、保存していない編集を 1 つ足す。
    pub(super) fn on_the_drive(&self) -> PathBuf {
        let song = self.folder.join("drive/mine.aoto");
        self.ask(&save(Some(song.clone()))).expect("saved");
        assert_eq!(self.told.recv_timeout(DEADLINE), Ok(Told::Nothing));
        self.ask(&tempo(79.0)).expect("an edit");
        song
    }

    pub(super) fn here(&self) -> PathBuf {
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

pub(super) fn tempo(bpm: f64) -> Request {
    dispatch(Command::TempoSet { bpm })
}

fn tempo_in(path: &Path) -> f64 {
    let text = std::fs::read_to_string(path).expect("a file");
    let session = aoto_file::format::decode(&text).expect("a project");
    session.project().tempo_at_start()
}

/// CLI の保存は、書き終えてから画面に届く: 始まったことではなく、済んだことが、1 度だけ。
#[test]
fn the_window_hears_of_a_save_from_the_command_line_once_it_is_done() {
    let bench = Bench::new("saving-told");
    bench.ask(&tempo(91.0)).expect("an edit");
    let told = std::cell::RefCell::new(Vec::new());
    let tell = |view| told.borrow_mut().push(view);
    let request = save(Some(bench.here()));
    drop(super::answers::reply_to_cli(
        &bench.state,
        &request,
        tell,
        |_| {},
    ));
    let told = told.into_inner();
    assert_eq!(told.len(), 1);
    assert!(!told[0].dirty && told[0].started.is_none() && told[0].saving.is_none());
    assert_eq!(told[0].path, bench.ask(&Request::Show).expect("shown").path);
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
    let place = bench.folder.join("drive/song.aoto");
    let saving = Some(Saving {
        job,
        path: place.to_string_lossy().into_owned(),
    });
    assert_eq!(view.saving, saving);
    assert_eq!(bench.ask(&Request::Show).expect("shown").saving, saving);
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
    assert!(!view.dirty && view.started.is_none() && view.saving.is_none());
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

/// 書きはじめてから見つかった競合も、すぐに見つかったものと同じ断りになる: 見つけた版が付き、画面はそれを置き換えるかを尋ねられる。
/// 画面が頼んだ保存なら、終わりの知らせで。CLI が頼んだ保存なら、仕事を尋ねた答えで。
#[test]
fn a_conflict_found_after_the_answer_names_the_version_that_was_found() {
    for from in [From::Window, From::Cli] {
        let bench = Bench::new("saving-late-conflict");
        let song = bench.on_the_drive();
        std::fs::write(&song, "somebody's").expect("the other writer");
        let there = aoto_file::identity_at(&song)
            .expect("read")
            .expect("a file");

        bench.drive.hush(true);
        let asked = handle(&bench.state, &save(None), from).expect("begun");
        let job = asked.into_view().started.expect("it goes on by itself");
        bench.drive.hush(false);
        let refusal = match (from, bench.told.recv_timeout(DEADLINE).expect("an end")) {
            (From::Window, Told::Ended(ended)) => {
                assert_eq!(ended.id, job);
                ended.refusal.expect("refused")
            }
            (From::Cli, Told::Nothing) => {
                let status = handle(&bench.state, &Request::JobStatus { job }, from);
                aoto_app::refusal(&status.expect_err("refused"))
            }
            (_, told) => panic!("{from:?}: {told:?}"),
        };
        assert_eq!(refusal.kind, FailureKind::Conflict, "{refusal:?}");
        let found = refusal.found.expect("the version on the disk");
        assert_eq!((found.bytes, found.sha256), (there.bytes(), there.sha256()));
    }
}

/// 保存の答えを待っているあいだも、ほかのスレッドで来た停止と編集には、すぐ答える: 待つのは、錠の外。
#[test]
fn a_stop_is_answered_while_a_save_waits_for_its_answer() {
    let bench = Bench::new("saving-stop");
    bench.on_the_drive();
    // 混んだ計算機では、遅れることがある。保存の答えの 1 秒を一緒に待つ作りなら、何度やっても、半分では答えられない。
    let at_once = (0..10).any(|_| {
        bench.drive.hush(true);
        let took = std::thread::scope(|scope| {
            let (state, request) = (&bench.state, save(None));
            let saving = scope.spawn(move || answer(state, &request, None).map(|_| ()));
            while bench.state.jobs_settle(Duration::ZERO) && !saving.is_finished() {
                std::thread::yield_now();
            }
            // 1 つだけでは、待ちはじめる直前に、すり抜けることがある。待っているあいだ、頼み続ける。
            let slowest = (0..20).map(|turn| {
                std::thread::sleep(Duration::from_millis(10));
                let asked = Instant::now();
                let stop = bench.ask(&dispatch(Command::TransportStop));
                stop.expect("a stop");
                let edit = bench.ask(&tempo(81.0 + f64::from(turn)));
                edit.expect("an edit");
                asked.elapsed()
            });
            let took = slowest.max().expect("some");
            let saved = saving.join().expect("no panic");
            saved.expect("begun");
            took
        });
        bench.drive.hush(false);
        assert!(bench.state.jobs_settle(DEADLINE));
        took < Duration::from_millis(500)
    });
    assert!(at_once);
}

/// 答えないドライブの新しい場所への保存は、決めた時間で断る。返らないままだと、画面は、あとの依頼をその後ろに並べて待つ。
#[test]
fn a_save_to_a_new_place_on_a_silent_drive_is_refused_in_time() {
    let bench = Bench::new("saving-new-place");
    bench.ask(&save(Some(bench.here()))).expect("saved");
    bench.ask(&tempo(79.0)).expect("an edit");
    bench.drive.hush(true);
    let asked = Instant::now();
    let new = bench.folder.join("drive/new.aoto");
    let refused = bench.ask(&save(Some(new.clone()))).expect_err("silent");
    // 画面が待つのは、10 秒 (`ANSWER_TIMEOUT_MS`)。
    assert!(asked.elapsed() < Duration::from_secs(9));
    let silent = Some(AppReason::PlaceNotAnswering {
        path: new.to_string_lossy().into_owned(),
    });
    assert_eq!(refused.app.map(|why| *why), silent);
    let view = bench.ask(&save(None)).expect("where it was");
    assert!(!view.dirty);
    bench.drive.hush(false);
}

/// 答えないドライブのプロジェクトを開く・そこへ書き出す依頼も、決めた時間で断り、何も変えない。
#[test]
fn opening_from_and_writing_to_a_silent_drive_are_refused_in_time() {
    let bench = Bench::new("saving-silent-others");
    let before = bench.ask(&tempo(81.0)).expect("an edit");
    bench.drive.hush(true);
    let at = |name: &str| bench.folder.join("drive").join(name);
    let open = Request::Open {
        path: at("song.aoto"),
        expected: ANY,
    };
    let export = Request::Export {
        order: ExportOrder {
            out: at("song.wav"),
            // 空の曲は、書き出す先を見る前に断られる。
            what: ExportWhat::Playing { bars: 1.0 },
            tail: ExportTail::NONE,
            click: false,
            seed: None,
            sample_rate: 8_000,
            format: ExportFormat::I24,
            stems: false,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
        },
    };
    let midi = Request::MidiExport {
        order: MidiExportOrder {
            out: at("song.mid"),
            what: MidiWhat::Song,
        },
    };
    let asked = Instant::now();
    // 3 つとも、同じ時間を待つ: 並べて頼む。
    std::thread::scope(|scope| {
        for (request, name) in [
            (open, "song.aoto"),
            (export, "song.wav"),
            (midi, "song.mid"),
        ] {
            let (state, folder) = (&bench.state, &bench.folder);
            scope.spawn(move || {
                let silent = Some(AppReason::PlaceNotAnswering {
                    path: folder
                        .join("drive")
                        .join(name)
                        .to_string_lossy()
                        .into_owned(),
                });
                let refused = answer(state, &request, None).expect_err("silent");
                assert_eq!(refused.app.map(|why| *why), silent);
            });
        }
    });
    assert!(asked.elapsed() < Duration::from_secs(9));
    let after = bench.ask(&Request::Show).expect("shown");
    assert_eq!(
        (after.document, after.sequence),
        (before.document, before.sequence)
    );
    bench.drive.hush(false);
}

/// 答えないドライブを何度見ようとしても、答える場所への保存はふさがらない: それが、ただ 1 つの逃げ道。
#[test]
fn looks_that_hang_on_a_silent_drive_leave_the_way_to_another_place_open() {
    let bench = Bench::new("saving-way-out");
    bench.ask(&tempo(82.0)).expect("an edit");
    bench.drive.hush(true);
    std::thread::scope(|scope| {
        for name in ["one", "two", "three", "four", "five"] {
            let (state, drive) = (&bench.state, bench.folder.join("drive"));
            let open = Request::Open {
                path: drive.join(name),
                expected: ANY,
            };
            scope.spawn(move || answer(state, &open, None).expect_err("silent"));
        }
    });
    let asked = Instant::now();
    let view = bench.ask(&save(Some(bench.here()))).expect("a way out");
    assert!(!view.dirty);
    assert!(asked.elapsed() < Duration::from_secs(4), "without a wait");
    bench.drive.hush(false);
}

/// 音のあるドライブが答えなくなっても、別の場所への保存は、そのドライブを待たずに答え、置いてきた音と、そのあるところを言う。
#[test]
fn a_save_away_from_a_silent_drive_says_which_sounds_it_left_there() {
    let bench = Bench::new("saving-left");
    let song = bench.folder.join("drive/mine.aoto");
    let kick = bench.folder.join("kick.wav");
    let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
    std::fs::write(&kick, sound).expect("a sound");
    // 仕事のスレッドを持たないアプリは、その場で取り込む。
    let mut before = aoto_app::App::new(Session::default(), |_| {});
    let import = Request::AssetImport {
        path: kick,
        into: None,
        seen: None,
        expected: ANY,
    };
    for request in [save(Some(song.clone())), import, save(None)] {
        before.execute(&request).expect("prepared");
    }
    drop(before);
    let open = Request::Open {
        path: song,
        expected: ANY,
    };
    bench.ask(&open).expect("opened");

    bench.drive.hush(true);
    let asked = Instant::now();
    let view = bench.ask(&save(Some(bench.here()))).expect("elsewhere");
    assert!(asked.elapsed() < Duration::from_secs(9));
    assert!(!view.dirty && view.started.is_none());
    let left = view.left_behind.expect("left");
    let folder = bench.folder.join("drive/mine.aoto.assets");
    assert_eq!(left.from, folder.to_string_lossy());
    assert_eq!(left.files.len(), 1);
    bench.drive.hush(false);
}

/// 音を持っていく保存は、写し終えても、まだ終わりではない。画面に終わりを言うのは、ファイルに書けてから、1 度だけ。
#[test]
fn a_save_with_sounds_ends_once_when_the_file_is_written() {
    let bench = Bench::new("saving-sounds");
    let kick = bench.folder.join("kick.wav");
    let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
    std::fs::write(&kick, sound).expect("a sound");
    let ended = |job| match bench.told.recv_timeout(DEADLINE).expect("an end") {
        Told::Ended(own) => {
            assert_eq!(Some(own.id), job);
            own.view.expect("done").into_view()
        }
        told => panic!("{told:?}"),
    };
    let import = Request::AssetImport {
        path: kick,
        into: None,
        seen: None,
        expected: ANY,
    };
    assert!(ended(bench.ask(&import).expect("begun").started).dirty);

    let started = bench.ask(&save(Some(bench.here()))).expect("begun").started;
    assert!(started.is_some());
    // 写し終えたところでは、何も言わない。
    assert_eq!(bench.told.recv_timeout(DEADLINE), Ok(Told::Nothing));
    let view = ended(started);
    assert!(!view.dirty && view.started.is_none());
    assert_eq!(view.path, Some(bench.here().to_string_lossy().into_owned()));
    assert!(bench.here().exists());
    assert!(bench.told.try_recv().is_err());
}
