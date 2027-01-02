//! 仕事 (音声ファイルの取り込みなど) を、アプリ本体が別のスレッドで進めること。
//! どの順に進むかは、仕事を手で進めて決める (時計に頼らない)。

use std::ffi::OsStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

use aoto_app::{App, Exporting, LibraryHome, Read, Scan, Search, SoundHome, Work};
use aoto_core::{BandSwitch, Command, Instrument, ParamHome, ParamId, ParamValue};
use aoto_engine::plan::RenderPlan;
use aoto_file::{Dir, Disk, Files};
use aoto_ipc::{
    AudioChange, Expected, ExportFormat, ExportOrder, ExportTail, ExportWhat, FailureKind, Job,
    JobKind, JobState, RateChoice, Request, SampleStatus, SoundIndex, View,
};

use objc2_foundation::{NSQualityOfService, NSThread};

use super::answers::{answer, reply_to_cli};
use super::audio_devices::mock::device;
use super::jobs::{Feed, From, Told};
use super::tests::{dispatch, handle, state, state_with};
use super::AppState;

/// 仕事を手で進める状態と、取り込める音声ファイル。
pub(super) struct Bench {
    pub(super) dir: aoto_cases::Folder,
    pub(super) state: AppState,
    works: Receiver<Work>,
    pub(super) scans: Receiver<Scan>,
    reads: Receiver<Read>,
    pub(super) searches: Receiver<Search>,
    exports: Receiver<Exporting>,
}

impl Bench {
    pub(super) fn new(name: &str) -> Self {
        let dir = aoto_cases::Folder::new(&format!("jobs-{name}"));
        std::fs::write(dir.join("kick.wav"), wav(1000)).expect("wav");
        let (state, _) = state();
        let (state, works) = state.with_jobs();
        let state = state.with_library(Ok(LibraryHome::at(dir.join("library"))));
        let (state, scans) = state.with_sounds(Ok(SoundHome::at(&dir.join("sounds"))));
        let (state, reads) = state.with_reads();
        let (state, searches) = state.with_searches();
        let (state, exports) = state.with_exports();
        let bench = Self {
            dir,
            state,
            works,
            scans,
            reads,
            searches,
            exports,
        };
        // 音声ファイルの置き場所は、保存したファイルの隣。
        handle(&bench.state, &bench.save("song.aoto")).expect("save");
        bench
    }

    fn save(&self, name: &str) -> Request {
        Request::Save {
            path: Some(self.dir.join(name)),
            overwrite: None,
            expected: Expected::NOTHING,
        }
    }

    pub(super) fn import(&self) -> Request {
        Request::AssetImport {
            path: self.dir.join("kick.wav"),
            into: None,
            seen: None,
            expected: Expected::NOTHING,
        }
    }

    pub(super) fn work(&self) -> Work {
        self.works.try_recv().expect("a job was started")
    }

    pub(super) fn assets(&self) -> usize {
        self.state.app().document().session().project().assets.len()
    }
}

pub(super) fn wav(frames: u32) -> Vec<u8> {
    aoto_cases::wav(aoto_cases::Shape::MONO, &vec![0; frames as usize * 2])
}

/// 準備が途中で止まっていても、編集・停止・`show`・音声の刻みは、錠を待たずに終わる。
#[test]
fn edits_stops_shows_and_the_tick_go_on_while_a_job_is_being_prepared() {
    let bench = Bench::new("tick");
    let started = answer(&bench.state, &bench.import(), None).expect("begin");
    assert!(started.started.is_some());
    // 進めない: 準備は、いつまでも途中。
    let work = bench.work();
    let before = bench.state.audio().status().events.len();
    for command in [
        Command::TempoSet { bpm: 99.0 },
        Command::SceneLaunch { scene: 1.into() },
        Command::TransportStop,
    ] {
        handle(&bench.state, &dispatch(command)).expect("a command during the job");
        let _ = bench.state.tick_audio();
    }
    let shown = handle(&bench.state, &Request::Show).expect("show");
    assert_eq!(shown.job.expect("the job").kind, JobKind::Import);
    assert_eq!(bench.state.audio().status().events.len(), before);

    let told = bench.state.work_through(work);
    let Told::Ended(end) = told else {
        panic!("{told:?}");
    };
    assert_eq!(Some(end.id), started.started);
    assert_eq!(end.request, bench.import());
    let view = end.view.expect("the view after the import");
    assert_eq!(view.project.assets.len(), 1);
    assert!((view.project.tempo_at_start() - 99.0).abs() < 1e-9);
}

/// 結果を誰に知らせるかは、始めた側で決まる: 画面が始めたら、待っている画面に。CLI が始めたら、外からの変更として
/// (通らなければ、画面には何も知らせない)。始めただけでは、どちらにも知らせない。
#[test]
fn the_result_of_a_job_goes_to_the_side_that_started_it() {
    let bench = Bench::new("sides");
    let none = |view| panic!("{view:?}");
    drop(reply_to_cli(&bench.state, &bench.import(), none, |_| {}));
    match bench.state.work_through(bench.work()) {
        Told::External(view, request) => {
            assert_eq!(request, bench.import());
            assert_eq!(view.project.assets.len(), 1);
        }
        told => panic!("{told:?}"),
    }

    let cancel = Request::JobCancel { job: None };
    drop(reply_to_cli(&bench.state, &bench.import(), none, |_| {}));
    answer(&bench.state, &cancel, None).expect("cancel");
    assert_eq!(bench.state.work_through(bench.work()), Told::Nothing);

    answer(&bench.state, &bench.import(), None).expect("begin");
    drop(reply_to_cli(&bench.state, &cancel, drop, |_| {}));
    match bench.state.work_through(bench.work()) {
        Told::Ended(end) => {
            assert_eq!(end.view, None);
            assert_eq!(end.refusal.expect("refusal").kind, FailureKind::Cancelled);
        }
        told => panic!("{told:?}"),
    }
    assert_eq!(bench.assets(), 1);
}

/// 終える依頼が通ると、進んでいる仕事はやめることになる。片づくまで待てて、片づかなければ、待つのをやめる。
#[test]
fn quitting_waits_for_the_job_to_clean_up_but_not_forever() {
    let bench = Bench::new("quit");
    answer(&bench.state, &bench.import(), None).expect("begin");
    let work = bench.work();
    let quit = Request::Quit {
        discard: true,
        expected: Expected::NOTHING,
    };
    super::answers::handle(&bench.state, &quit, From::Window).expect("quit");
    assert!(!bench.state.jobs_settle(Duration::from_millis(30)));
    match bench.state.work_through(work) {
        Told::Ended(end) => {
            assert_eq!(end.refusal.expect("refusal").kind, FailureKind::Cancelled);
        }
        told => panic!("{told:?}"),
    }
    assert!(bench.state.jobs_settle(Duration::from_millis(30)));
    assert_eq!(bench.assets(), 0);
}

/// 音のフォルダを調べているあいだも、取り込みは始められて、終わる。どちらの終わりも、始めた側に届く。アプリを終えるときは、
/// 答えないかもしれないフォルダを待たない。
#[test]
fn a_scan_goes_on_beside_a_job_and_quitting_does_not_wait_for_it() {
    let bench = Bench::new("scan");
    let next = || bench.scans.try_recv().expect("a scan was started");
    let expected = Expected::NOTHING;
    let samples = bench.dir.join("Samples");
    std::fs::create_dir(&samples).expect("dir");
    std::fs::write(samples.join("kick.wav"), wav(1000)).expect("wav");
    let add = Request::SoundFolderAdd {
        path: samples,
        expected,
    };
    let scan = Request::SoundScan { expected };
    answer(&bench.state, &add, None).expect("add");
    let told = bench.state.scan_through(next());
    assert!(matches!(told, Told::Ended(end) if end.request == add));

    let scanning = answer(&bench.state, &scan, None).expect("begin").started;
    let importing = answer(&bench.state, &bench.import(), None).expect("begin");
    assert_ne!(importing.started, scanning);
    assert_eq!(importing.scan.as_ref().map(|it| it.id), scanning);
    let going = next();
    let Told::Ended(end) = bench.state.work_through(bench.work()) else {
        panic!("the import was not told");
    };
    assert_eq!(
        (Some(end.id), end.request),
        (importing.started, bench.import())
    );
    assert!(bench.state.jobs_settle(Duration::from_millis(30)));
    let Told::Ended(end) = bench.state.scan_through(going) else {
        panic!("the scan was not told");
    };
    assert_eq!((Some(end.id), end.request), (scanning, scan.clone()));
    let sounds = end
        .view
        .expect("the view")
        .into_view()
        .sounds
        .expect("the sounds");
    assert_eq!(sounds.index, SoundIndex::Ready { sounds: 1 });

    // CLI が始めたものは、画面には知らせない (文書は変わらない)。
    super::answers::handle(&bench.state, &scan, From::Cli).expect("begin");
    let told = bench.state.scan_through(next());
    assert!(!matches!(told, Told::Ended(_)), "{told:?}");
}

/// 見つけた音を読んでいるあいだに代わられた・やめた・答えないと分かった頼みは、スレッドが返らなくても、始めた側に 1 度だけ届く。
/// アプリを終えるときは、それを待たない。
#[test]
fn a_read_that_ends_before_its_thread_is_told_once() {
    let bench = Bench::new("read");
    let expected = Expected::NOTHING;
    let samples = bench.dir.join("Samples");
    std::fs::create_dir(&samples).expect("dir");
    std::fs::write(samples.join("kick.wav"), wav(1000)).expect("wav");
    let add = Request::SoundFolderAdd {
        path: samples,
        expected,
    };
    for request in [add, Request::SoundScan { expected }] {
        answer(&bench.state, &request, None).expect("begin");
        bench
            .state
            .scan_through(bench.scans.try_recv().expect("it"));
    }
    let search = Request::SoundSearch {
        query: aoto_ipc::SoundQuery::default(),
        limit: None,
        after: None,
    };
    answer(&bench.state, &search, None).expect("search");
    let begun = bench.searches.try_recv().expect("the search");
    let Told::Ended(end) = bench.state.search_through(begun) else {
        panic!("the search was not told");
    };
    let sounds = end
        .view
        .and_then(|view| view.into_view().sounds)
        .expect("sounds");
    let sound = sounds.page.expect("a page").sounds[0].clone();
    let outline = Request::SoundOutline {
        path: sound.path.into(),
        seen: sound.seen,
    };
    let ended = |told: &[Told]| {
        let told = told.iter().map(|told| match told {
            Told::Ended(end) => {
                assert_eq!(end.request, outline);
                let refusal = end.refusal.as_ref().expect("a refusal");
                Some((end.id, refusal.kind))
            }
            _ => None,
        });
        told.collect::<Vec<_>>()
    };

    let first = answer(&bench.state, &outline, None).expect("begin").started;
    let hung = bench.reads.try_recv().expect("the read");
    super::answers::handle(&bench.state, &outline, From::Cli).expect("begin");
    let last = answer(&bench.state, &outline, None).expect("begin").started;
    let first = first.map(|id| (id, FailureKind::Replaced));
    // CLI が始めたものは、待っている CLI が尋ねる。
    assert_eq!(
        ended(&bench.state.tend_lanes(Duration::ZERO)),
        [first, None]
    );
    assert!(bench.state.jobs_settle(Duration::from_millis(30)));
    assert_eq!(
        bench.state.read_through(hung),
        Told::Nothing,
        "2 度は届かない"
    );
    let read = bench.reads.try_recv().expect("the read");
    let Told::Ended(end) = bench.state.read_through(read) else {
        panic!("the outline was not told");
    };
    assert_eq!(Some(end.id), last);
    let sounds = end
        .view
        .and_then(|view| view.into_view().sounds)
        .expect("sounds");
    assert!(sounds.outline.is_some());
    assert_eq!(bench.state.tend_lanes(Duration::ZERO), []);

    // 終えるとき: 見回りもスレッドも待たずに、やめたことが届く (#207)。
    let last = answer(&bench.state, &outline, None).expect("begin").started;
    let hung = bench.reads.try_recv().expect("the read");
    let quit = Request::Quit {
        discard: true,
        expected,
    };
    super::answers::handle(&bench.state, &quit, From::Window).expect("quit");
    let last = last.map(|id| (id, FailureKind::Cancelled));
    assert_eq!(
        ended(&bench.state.leave_lanes(Duration::from_millis(30))),
        [last]
    );
    assert_eq!(bench.state.leave_lanes(Duration::ZERO), []);
    assert_eq!(bench.state.read_through(hung), Told::Nothing);
}

/// 進み具合は、変わったときに知らせる。変わらなくても、進んでいるあいだは時々知らせ直す。終わったことは 1 度だけ。
#[test]
fn progress_is_told_when_it_changes_and_again_from_time_to_time_until_the_end() {
    let job = |done_bytes| {
        Some(Job {
            id: "0000000000000001.0".parse().expect("a job id"),
            kind: JobKind::Import,
            state: JobState::Running,
            done_bytes,
            total_bytes: Some(10),
            found: None,
        })
    };
    let mut feed = Feed::default();
    let mut next = |now: Option<Job>, reaches: bool| {
        let mut told = None;
        let running = now.is_some();
        let sent = feed.tell(now, running, |job| {
            told = Some(job);
            if reaches {
                Ok(())
            } else {
                Err(())
            }
        });
        assert_eq!(sent.is_err(), told.is_some() && !reaches);
        told
    };
    assert_eq!(next(None, true), None);
    assert_eq!(next(job(1), true), Some(job(1)));
    let again = (0..100).filter(|_| next(job(1), true).is_some()).count();
    assert_eq!(again, 5);
    assert_eq!(next(job(2), true), Some(job(2)));
    // 終わったことを知らせられなければ、届くまで、時々知らせ直す。
    assert_eq!(next(None, false), Some(None));
    let again: Vec<_> = (0..40).filter_map(|_| next(None, false)).collect();
    assert_eq!(again, [None, None]);
    let again: Vec<_> = (0..100).filter_map(|_| next(None, true)).collect();
    assert_eq!(again, [None], "届いたら、もう知らせない");
}

/// 結果を取り出してから知らせるまでのあいだに、次の仕事が始まっても、前の仕事の終わりは、始めた側に届く。
#[test]
fn the_end_of_a_job_reaches_its_starter_even_when_the_next_job_starts_at_once() {
    for _ in 0..200 {
        let bench = Bench::new("next");
        answer(&bench.state, &bench.import(), None).expect("begin");
        let work = bench.work();
        std::thread::scope(|scope| {
            let told = scope.spawn(|| bench.state.work_through(work));
            // 前の仕事が確定したとたんに、次を始める。
            while answer(&bench.state, &Request::AssetVerify, None).is_err() {
                std::hint::spin_loop();
            }
            let told = told.join().expect("join");
            assert!(matches!(told, Told::Ended(_)), "{told:?}");
        });
        assert!(matches!(
            bench.state.work_through(bench.work()),
            Told::Ended(_)
        ));
    }
}

/// 準備は、`app` の錠を取らずに進む: ほかの依頼が錠を持ったままでも、読み終えるところまで行く。
#[test]
fn the_preparation_does_not_need_the_app_lock() {
    let bench = Bench::new("lock");
    answer(&bench.state, &bench.import(), None).expect("begin");
    let work = bench.work();
    std::thread::scope(|scope| {
        let app = bench.state.app();
        let told = scope.spawn(|| bench.state.work_through(work));
        let started = std::time::Instant::now();
        loop {
            let job = app.job().expect("the job");
            if Some(job.done_bytes) == job.total_bytes {
                break;
            }
            if started.elapsed() > Duration::from_secs(20) {
                // 錠を放してから落ちる (放さないと、準備のスレッドを待ち続ける)。
                drop(app);
                panic!("準備が、app の錠を待っています: {job:?}");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        drop(app);
        assert!(matches!(told.join().expect("join"), Told::Ended(_)));
    });
    assert_eq!(bench.assets(), 1);
}

/// 選んだサンプルは、別のスレッドで読まれて、計画に入る。読んでいるあいだも、依頼は通り、取り込みの仕事も進む。
#[test]
fn a_chosen_sample_reaches_the_audio_thread_after_it_was_read_elsewhere() {
    let dir = aoto_cases::Folder::new("loads");
    let mut tone = wav(1000);
    tone[44..].fill(64);
    std::fs::write(dir.join("kick.wav"), tone).expect("wav");
    let (state, output) = state();
    let (state, works) = state.with_jobs();
    let (state, loads) = state.with_loads();
    let (state, scans) = state.with_sounds(Ok(SoundHome::at(&dir.join("sounds"))));
    let (state, reads) = state.with_reads();
    let (state, searches) = state.with_searches();
    let (state, exports) = state.with_exports();
    let bench = Bench {
        dir,
        state,
        works,
        scans,
        reads,
        searches,
        exports,
    };
    handle(&bench.state, &bench.save("song.aoto")).expect("save");
    handle(&bench.state, &bench.import()).expect("begin");
    bench.state.work_through(bench.work());
    assert!(loads.try_recv().is_err(), "使っていない音は読まない");
    let choose = Command::TrackSetSample {
        track: 1.into(),
        asset: 1.into(),
    };
    let view = handle(&bench.state, &dispatch(choose)).expect("choose");
    assert_eq!(view.samples[0].state, SampleStatus::Loading);
    let silent = output.latest().expect("a plan");
    // 読み終わる前でも、ほかの依頼と仕事は進む。
    let begun = loads.try_recv().expect("a load");
    handle(&bench.state, &bench.import()).expect("a job during the load");
    bench.state.work_through(bench.work());
    let told = bench.state.load_through(begun).expect("loaded");
    assert_eq!(told.samples[0].state, SampleStatus::Ready);
    let view = handle(&bench.state, &Request::Show).expect("show");
    assert_eq!(view.samples[0].state, SampleStatus::Ready);
    let sounding = output.latest().expect("a plan");
    assert_ne!(sounding, silent);
    let expected = |samples: &aoto_pcm::Samples| {
        let (project, runtime) = (&view.project, &view.runtime);
        aoto_engine::plan::RenderPlan::with_samples(
            sounding.generation(),
            project,
            runtime,
            samples,
            48_000,
        )
    };
    assert_eq!(sounding, expected(bench.state.app().document().samples()));
    // 出力を開き直しても、読み直さずに鳴る。
    handle(&bench.state, &Request::audio_restart()).expect("restart");
    assert!(loads.try_recv().is_err());
    assert_eq!(
        output.latest().expect("a plan"),
        expected(bench.state.app().document().samples())
    );
}

/// 読めなかったことは、画面に知らせる。そのファイルが戻ったかを見ただけなら、知らせない (依頼のたびに、表示をまるごと送らない)。
#[test]
fn a_look_at_a_lost_sound_tells_the_window_nothing() {
    let bench = Bench::new("lost-look");
    handle(&bench.state, &bench.import()).expect("begin");
    bench.state.work_through(bench.work());
    let choose = Command::TrackSetSample {
        track: 1.into(),
        asset: 1.into(),
    };
    handle(&bench.state, &dispatch(choose)).expect("choose");
    handle(&bench.state, &bench.save("song.aoto")).expect("save");
    std::fs::remove_dir_all(bench.dir.join("song.aoto.assets")).expect("lost");
    let (state, _output) = state();
    let (state, loads) = state.with_loads();
    let open = Request::Open {
        path: bench.dir.join("song.aoto"),
        expected: Expected::NOTHING,
    };
    handle(&state, &open).expect("open");
    let read = loads.try_recv().expect("a load");
    let told = state.load_through(read).expect("told");
    assert_eq!(told.samples[0].state, SampleStatus::Missing);
    // 誰も尋ねなくても、見つからなかったファイルが分かる。
    assert_eq!(told.files.len(), 1);
    assert_eq!(told.files[0].state, aoto_ipc::AssetStatus::Missing);
    handle(&state, &Request::Show).expect("show");
    let look = loads.try_recv().expect("a look");
    assert!(state.load_through(look).is_none());
    assert!(loads.try_recv().is_err());
}

/// ファイルを見た (長さを尋ねた) 回数を数えるディスク。
#[derive(Clone, Default)]
struct Counted(Arc<AtomicUsize>);

aoto_props::files!(Counted);
impl aoto_props::Over for Counted {
    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Disk.length_of(dir, name)
    }
}

/// 画面が波形の絵を頼んでも、音声ファイルは見ない: 画面は絵だけを受け取る。CLI には表示の全体を返すので、見る。
#[test]
fn a_picture_for_the_window_looks_at_no_file_and_one_for_the_cli_does() {
    let bench = Bench::new("picture-looks");
    handle(&bench.state, &bench.import()).expect("begin");
    bench.state.work_through(bench.work());
    let choose = Command::TrackSetSample {
        track: 1.into(),
        asset: 1.into(),
    };
    handle(&bench.state, &dispatch(choose)).expect("choose");
    handle(&bench.state, &bench.save("song.aoto")).expect("save");
    let files = Counted::default();
    let disk = files.clone();
    let folder = bench.dir.join("other-recovery");
    let session = aoto_core::Session::default();
    let (state, _output) = state();
    let state = state.with(|_| App::with_recovery_on(session, &folder, disk, |_: &_| {}));
    let (state, loads) = state.with_loads();
    let open = Request::Open {
        path: bench.dir.join("song.aoto"),
        expected: Expected::NOTHING,
    };
    handle(&state, &open).expect("open");
    let load = loads.try_recv().expect("a load");
    state.load_through(load).expect("loaded");
    let picture = Request::SampleOutline {
        asset: 1.into(),
        part: None,
    };
    let looks = |from| {
        files.0.store(0, Ordering::SeqCst);
        let view = super::answers::handle(&state, &picture, from).expect("drawn");
        assert!(view.sample_outline.is_some());
        files.0.load(Ordering::SeqCst)
    };
    assert_eq!((looks(From::Window), looks(From::Cli)), (0, 1));
}

/// 名指したパッドが、出力で鳴る (アームも起動もいらない)。鳴らないと分かっているものは、理由を言って断り、何も鳴らない。
#[test]
fn a_pad_is_heard_once_its_sound_is_loaded_and_refused_while_it_cannot_sound() {
    let bench = Bench::new("pad-play");
    let mut tone = wav(20_000);
    tone[44..].fill(64);
    std::fs::write(bench.dir.join("kick.wav"), tone).expect("wav");
    handle(&bench.state, &bench.import()).expect("begin");
    bench.state.work_through(bench.work());
    handle(&bench.state, &bench.save("song.aoto")).expect("save");
    let (state, output) = state();
    let (state, loads) = state.with_loads();
    let open = Request::Open {
        path: bench.dir.join("song.aoto"),
        expected: Expected::NOTHING,
    };
    handle(&state, &open).expect("open");
    let sounds = || {
        let heard = output.pump(4_096).expect("a stream");
        heard.iter().any(|sample| *sample != 0.0)
    };
    let hit = |pad: usize, velocity| {
        let request = Request::PadPlay {
            track: 1.into(),
            pad: pad.into(),
            velocity,
            expected: Expected::NOTHING,
        };
        handle(&state, &request).map(|view| view.audio.is_some())
    };
    let refused = |pad, velocity, says: &str| {
        let error = hit(pad, velocity).expect_err("refused").to_string();
        assert!(error.contains(says), "{error}");
        assert!(!sounds(), "{says}");
    };
    let edit = |command| handle(&state, &dispatch(command)).expect("edit");
    for (note, asset) in [(36, Some(1.into())), (38, None)] {
        edit(Command::PadAdd {
            track: 1.into(),
            note,
            asset,
            low: None,
            high: None,
            name: None,
        });
    }
    refused(1, 100, "not loaded");
    refused(2, 100, "no sound");
    let load = loads.try_recv().expect("a load");
    state.load_through(load).expect("loaded");
    assert!(!sounds());
    let before = state.app().document().clone();
    assert!(hit(1, 100).expect("heard"));
    assert!(sounds());
    assert_eq!(*state.app().document(), before, "何も変えない");
    while sounds() {}
    refused(1, 0, "velocity must be 1-127");
    refused(1, 128, "velocity must be 1-127");
    refused(3, 100, "has no pad 3");
    let set = |device, param, value| {
        edit(Command::DeviceSetParam {
            track: 1.into(),
            device,
            param,
            value,
        });
    };
    let mute = |on| {
        set(
            ParamHome::Pad { pad: 1.into() },
            ParamId::PadMute,
            ParamValue::BandSwitch(on),
        );
    };
    mute(BandSwitch::Enabled);
    refused(1, 100, "muted");
    mute(BandSwitch::Disabled);
    let source = before.session().project().tracks[0]
        .source()
        .expect("it")
        .id;
    set(
        source.into(),
        ParamId::Instrument,
        ParamValue::Instrument(Instrument::Saw),
    );
    refused(1, 100, "another instrument");
}

/// 読みかけのまま、別の文書へ移って、出力を別のレートで開き直しても: 前の文書の音は鳴らず、開き直せば、そのレートの計画で鳴る。
#[test]
fn a_load_that_ends_after_a_new_document_and_a_new_rate_plays_only_its_own_document() {
    let bench = Bench::new("swapped");
    let Bench {
        dir, state, works, ..
    } = &bench;
    handle(state, &bench.import()).expect("begin");
    state.work_through(works.try_recv().expect("a job"));
    let choose = Command::TrackSetSample {
        track: 1.into(),
        asset: 1.into(),
    };
    handle(state, &dispatch(choose)).expect("choose");
    handle(state, &bench.save("song.aoto")).expect("save");
    let (state, output) = state_with(vec![device("mock:a")]);
    let (state, loads) = state.with_loads();
    let open = Request::Open {
        path: dir.join("song.aoto"),
        expected: Expected::NOTHING,
    };
    let sounds = |view: &View| view.samples.iter().map(|it| it.state).collect::<Vec<_>>();
    let opened = handle(&state, &open).expect("open");
    assert_eq!(sounds(&opened), [SampleStatus::Loading]);
    let reading = loads.try_recv().expect("a load");
    let blank = Request::New {
        expected: Expected::NOTHING,
    };
    handle(&state, &blank).expect("new");
    let change = AudioChange {
        sample_rate: Some(RateChoice::Hz(96_000)),
        ..AudioChange::default()
    };
    handle(
        &state,
        &Request::AudioSet {
            change,
            refused: Expected::NOTHING,
        },
    )
    .expect("rate");
    assert!(state.load_through(reading).is_none(), "dropped");
    let view = handle(&state, &Request::Show).expect("show");
    assert_eq!(sounds(&view), []);
    let plan = |state: &AppState| {
        let app = state.app();
        let (document, latest) = (app.document(), output.latest().expect("a plan"));
        let (project, runtime) = (document.session().project(), document.session().runtime());
        let generation = latest.generation();
        let samples = document.samples();
        let expected = RenderPlan::with_samples(generation, project, runtime, samples, 96_000);
        (latest, expected)
    };
    let (latest, expected) = plan(&state);
    assert_eq!(latest, expected);
    handle(&state, &open).expect("open again");
    let load = loads.try_recv().expect("a load");
    state.load_through(load).expect("loaded");
    let view = handle(&state, &Request::Show).expect("show");
    assert_eq!(sounds(&view), [SampleStatus::Ready]);
    let (latest, expected) = plan(&state);
    assert_eq!(latest, expected);
}

/// プリセットの保存と読み込みは仕事になり、ライブラリに触るあいだ、アプリの錠は空いている。
#[test]
fn presets_are_saved_and_loaded_by_the_worker_while_other_requests_go_through() {
    let bench = Bench::new("presets");
    let save = Request::PresetSave {
        name: "Bass".to_owned(),
        track: 1.into(),
        device: None,
        rack: None,
        overwrite: None,
        expected: Expected::NOTHING,
    };
    let load = Request::PresetLoad {
        name: "Bass".to_owned(),
        track: 1.into(),
        position: None,
        replaces: None,
        replaces_rack: None,
        expected: Expected::NOTHING,
        chain: None,
    };
    for request in [save, load] {
        let begun = handle(&bench.state, &request).expect("begin");
        assert!(begun.started.is_some() && begun.presets.is_none());
        let work = bench.work();
        handle(&bench.state, &Request::Show).expect("the lock is free");
        bench.state.work_through(work);
    }
    let undone = handle(&bench.state, &dispatch(Command::Undo));
    undone.expect("the load is one step");
    let more = handle(&bench.state, &dispatch(Command::Undo));
    more.expect_err("the save is not in the history");
}

/// 書き出しは、取り込みと並んで進む。終える前には、書きかけを消し終えるのを待つ。結果は、頼んだ画面に届く。
#[test]
fn an_export_runs_beside_the_other_jobs_and_is_waited_for_at_the_end() {
    let bench = Bench::new("export");
    for command in [
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::SceneAdd {
            name: "S".to_owned(),
        },
    ] {
        handle(&bench.state, &Request::dispatch(command)).expect("setup");
    }
    let out = bench.dir.join("mix.wav");
    let export = Request::Export {
        order: ExportOrder {
            out: out.clone(),
            what: ExportWhat::Launched {
                scene: Some(1.into()),
                clips: Vec::new(),
                bars: 1.0,
            },
            tail: ExportTail::NONE,
            click: true,
            seed: None,
            sample_rate: 8_000,
            format: ExportFormat::F32,
            stems: false,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
        },
    };
    handle(&bench.state, &bench.import()).expect("an import");
    super::answers::handle(&bench.state, &export, From::Window).expect("an export beside it");
    bench.state.work_through(bench.work());
    let work = bench.exports.try_recv().expect("an export was started");
    assert!(!bench.state.jobs_settle(Duration::from_millis(20)));
    let told = bench.state.export_through(work);
    let Told::Ended(ended) = told else {
        panic!("{told:?}");
    };
    let view = ended.view.expect("the result").into_view();
    assert_eq!(view.exported.as_ref().expect("a report").frames, 11_034);
    assert!(out.is_file());
    assert!(bench.state.jobs_settle(Duration::from_millis(20)));
}

/// 書き出しは、音声のスレッドと画面より後に回るスレッドで動く。
#[test]
fn the_export_runs_behind_the_other_threads() {
    let (sender, quality) = std::sync::mpsc::channel();
    super::jobs::behind_the_others(move || {
        let _ = sender.send(NSThread::currentThread().qualityOfService());
    });
    let quality = quality.recv_timeout(Duration::from_secs(10));
    assert_eq!(quality.expect("it ran"), NSQualityOfService::Utility);
}
