//! 見つけた音を読む仕事: 答えるのは、いつも最後の頼み。スレッドが返らなくても、頼んだ側を待たせない。
//!
//! 「止まっている読み込み」は、受け取ったまま進めない [`Read`]。ほんとうに止まるスレッドは `aoto-harness/tests/hung_read.rs`。

use std::sync::mpsc::Receiver;
use std::time::Duration;

use aoto_app::{Read, STUCK_AFTER};
use aoto_core::Command;
use aoto_ipc::{Answer, JobId, JobKind, JobState, Response};

use super::*;

const TICK: Duration = Duration::from_millis(50);

/// 音が 2 つ見つかっていて、読むのを手で進めるアプリ。
struct Bench {
    workspace: Workspace,
    app: App,
    reads: Receiver<Read>,
    kick: Request,
    snare: Request,
    now: Duration,
}

impl Bench {
    fn new(name: &str) -> Self {
        let workspace = Workspace::new(name);
        let (sender, reads) = channel();
        let mut app = workspace.app().with_reader(sender);
        run(&mut app, &add(&workspace.samples()));
        run(&mut app, &SCAN);
        let mut found = |words| {
            let view = run(&mut app, &search(words));
            let sound = report(&view).page.as_ref().expect("a page").sounds[0].clone();
            Request::SoundOutline {
                path: sound.path.into(),
                seen: sound.seen,
            }
        };
        let (kick, snare) = (found("kick"), found("snare"));
        Self {
            workspace,
            app,
            reads,
            kick,
            snare,
            now: Duration::ZERO,
        }
    }

    fn ask(&mut self, request: &Request) -> JobId {
        let view = run(&mut self.app, request);
        let id = view.started.expect("a job");
        let job = view.read.expect("the read");
        assert_eq!((job.id, job.kind), (id, JobKind::Outline));
        assert_eq!((view.job, view.scan), (None, None));
        id
    }

    /// 取り込みと並んで頼む。
    fn ask_beside(&mut self, request: &Request) -> JobId {
        run(&mut self.app, request).started.expect("a job")
    }

    fn handed(&self) -> Read {
        self.reads.try_recv().expect("handed to the thread")
    }

    fn status(&mut self, job: JobId) -> Result<View, FailureKind> {
        let answer = self.app.execute(&Request::JobStatus { job });
        answer.map_err(|error| aoto_app::refusal(&error).kind)
    }

    /// `time` のあいだ、見回る。返すのは、そのあいだに終わったもの。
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
}

/// 仕事の答えを、CLI が書き出す形にする。
fn printed(view: View) -> Answer {
    let Response::Ok(answer) = aoto_app::response(&Ok(view)) else {
        panic!("an answer");
    };
    answer.of_finished_job()
}

fn frames(view: &View) -> u64 {
    let outline = report(view).outline.as_ref().expect("an outline");
    outline.shape.frames
}

/// 調べる仕事とも、ほかの仕事とも並んで進む。文書のことではないので、文書が替わっても答え、文書は変えない。
#[test]
fn an_outline_goes_beside_a_scan_and_outlives_the_document() {
    let mut bench = Bench::new("beside");
    let (sender, scans) = channel();
    bench.app = bench.app.with_scanner(sender);
    let scan = run(&mut bench.app, &SCAN).started;
    let begun = run(&mut bench.app, &bench.kick);
    assert_eq!(begun.scan.map(|it| it.id), scan);
    let read = begun.read.expect("the read");
    assert_eq!(Some(read.id), begun.started);
    run(&mut bench.app, &search("kick"));
    run(&mut bench.app, &Request::New { expected: ANY });
    let document = bench.app.document().clone();

    let drawn = bench.app.execute(bench.handed().run()).expect("drawn");
    let outline = report(&drawn).outline.as_ref().expect("an outline");
    assert_eq!((outline.points.len(), outline.shape.frames), (50, 50));
    // 0x0707 は 1799。
    assert_eq!(outline.points[0], [54, 55]);
    assert_eq!(outline.not_kept, None);
    assert_eq!(report(&drawn).index, SoundIndex::Ready { sounds: 2 });
    assert_eq!(bench.app.document(), &document);
    assert_eq!(drawn.read, None);
    assert!(bench.app.tend_lanes(TICK).is_empty(), "2 度は知らせない");

    let status = bench.status(read.id).expect("done");
    let job = status.read.clone().expect("the ended read");
    assert_eq!((job.id, job.state), (read.id, JobState::Done));
    assert_eq!((frames(&status), status.job), (50, None));
    let scanned = scans.try_recv().expect("the scan").run();
    bench.app.execute(scanned).expect("scanned");
}

/// 前の頼みは、スレッドが返るのを待たずに終わる。待っていたものは、読まれもしない。読むのは、最後の頼みだけ。
#[test]
fn the_newest_request_takes_the_place_of_the_older_ones() {
    let mut bench = Bench::new("newest");
    let (kick, snare) = (bench.kick.clone(), bench.snare.clone());
    let first = bench.ask(&kick);
    let hung = bench.handed();
    let second = bench.ask(&snare);
    assert_eq!(
        bench.status(first).map(drop),
        Err(FailureKind::Replaced),
        "読んでいる途中でも"
    );
    let third = bench.ask(&snare);
    assert_eq!(bench.status(second).map(drop), Err(FailureKind::Replaced));
    assert!(bench.reads.try_recv().is_err(), "スレッドは 1 つしかない");
    let replaced = [first, second].map(|id| (id, FailureKind::Replaced));
    assert_eq!(bench.wait(TICK), replaced);
    assert_eq!(bench.wait(TICK), []);

    // 代わられた読み込みは、やめている: 返っても、前と同じ答え。
    let error = bench.app.execute(hung.run()).expect_err("replaced");
    assert!(matches!(&error, Error::Job(cause) if matches!(**cause, Error::ReadReplaced)));
    let read = bench.handed();
    assert_eq!(read.job(), third);
    let view = bench.app.execute(read.run()).expect("drawn");
    assert_eq!(frames(&view), 60);
    assert!(bench.reads.try_recv().is_err());
    assert_eq!(bench.wait(TICK), []);
}

/// やめるのも、すぐ。名前のない「やめる」は届かない。やめたあとの頼みは、スレッドが空けば読まれる。
#[test]
fn a_cancelled_read_is_answered_at_once() {
    let mut bench = Bench::new("cancel");
    let (kick, snare) = (bench.kick.clone(), bench.snare.clone());
    let first = bench.ask(&kick);
    let hung = bench.handed();
    let unnamed = bench.app.execute(&Request::JobCancel { job: None });
    assert!(matches!(unnamed, Err(Error::NoSuchJob)));
    let cancel = |job| Request::JobCancel { job: Some(job) };
    assert_eq!(run(&mut bench.app, &cancel(first)).read, None);
    assert_eq!(bench.status(first).map(drop), Err(FailureKind::Cancelled));
    let again = bench.app.execute(&cancel(first));
    assert!(matches!(again, Err(Error::NoSuchJob)));

    let waiting = bench.ask(&snare);
    run(&mut bench.app, &cancel(waiting));
    assert_eq!(bench.status(waiting).map(drop), Err(FailureKind::Cancelled));
    let last = bench.ask(&snare);
    let error = bench.app.execute(hung.run()).expect_err("cancelled");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
    let read = bench.handed();
    assert_eq!(read.job(), last);
    assert_eq!(frames(&bench.app.execute(read.run()).expect("drawn")), 60);
}

/// 進まない読み込みは、決めた時間で終わる。待っている頼みも、そのあとの頼みも、終わりのない待ちにならない。スレッドが返れば、また読める。
#[test]
fn a_disk_that_does_not_answer_is_said_so_until_it_does() {
    let mut bench = Bench::new("stuck");
    let (kick, snare) = (bench.kick.clone(), bench.snare.clone());
    let first = bench.ask(&kick);
    let hung = bench.handed();
    assert_eq!(bench.wait(STUCK_AFTER), []);
    // やめても、代わられても、止まっているスレッドを待つ時間は、数え直さない。
    let waiting = bench.ask(&snare);
    let ended = [
        (first, FailureKind::Replaced),
        (waiting, FailureKind::NotAnswering),
    ];
    assert_eq!(bench.wait(TICK), ended);
    let status = bench.status(waiting).map(drop);
    assert_eq!(status, Err(FailureKind::NotAnswering));
    assert_eq!(bench.app.read(), None);
    for _ in 0..2 {
        let error = bench.app.execute(&kick).expect_err("at once");
        assert!(matches!(error, Error::NotAnswering), "{error}");
        assert_eq!(bench.wait(STUCK_AFTER), []);
    }
    // ほかのことは、できる。
    run(&mut bench.app, &SCAN);
    run(&mut bench.app, &search("kick"));

    let error = bench.app.execute(hung.run()).expect_err("replaced");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Replaced);
    bench.ask(&kick);
    assert_eq!(bench.wait(STUCK_AFTER), [], "はじめから数える");
    let read = bench.handed();
    assert_eq!(frames(&bench.app.execute(read.run()).expect("drawn")), 50);
}

/// 見回りが遅れただけなら、止まったとは言わない。あと少しで止まったとみなすところでも。
#[test]
fn a_late_look_is_not_blamed_on_the_disk() {
    let mut bench = Bench::new("late");
    let kick = bench.kick.clone();
    bench.now += Duration::from_secs(3_600);
    bench.ask(&kick);
    assert_eq!(bench.wait(STUCK_AFTER), []);
    bench.now += Duration::from_secs(3_600);
    assert_eq!(bench.wait(TICK), []);
    assert_eq!(bench.wait(TICK).len(), 1);
}

/// 終えるときは、読み込みを待たず、頼みは「やめた」で終わる。待っていたものを、読みはじめもしない。
#[test]
fn quitting_ends_the_read_without_its_thread() {
    let mut bench = Bench::new("quit");
    let (kick, snare) = (bench.kick.clone(), bench.snare.clone());
    bench.ask(&kick);
    let hung = bench.handed();
    let waiting = bench.ask(&snare);
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    assert_eq!(run(&mut bench.app, &quit).read, None);
    let told = bench.app.tend_lanes(TICK);
    let (id, Error::Job(error)) = &told[1] else {
        panic!("{told:?}");
    };
    assert_eq!(*id, waiting);
    let quitting = matches!(
        **error,
        Error::Cancelled {
            why: Stopped::Quitting
        }
    );
    assert!(quitting, "{error}");
    let error = bench.app.execute(&kick).expect_err("quitting");
    assert!(matches!(error, Error::Quitting));
    bench.app.execute(hung.run()).expect_err("replaced");
    assert!(bench.reads.try_recv().is_err());
}

/// 読めない音は、その音の理由で断る。次の頼みには響かない。
#[test]
fn a_sound_that_is_gone_is_refused_with_its_own_reason() {
    let mut bench = Bench::new("gone");
    let (kick, snare) = (bench.kick.clone(), bench.snare.clone());
    std::fs::remove_file(bench.workspace.samples().join("Kick.wav")).expect("remove");
    bench.ask(&kick);
    let Err(Error::Job(error)) = bench.app.execute(bench.handed().run()) else {
        panic!("the sound is gone");
    };
    let gone = matches!(
        &*error,
        Error::File(FileError::Asset(AssetError::SoundGone { .. }))
    );
    assert!(gone, "{error}");
    let refusal = aoto_app::refusal(&Error::Job(error));
    assert_eq!(refusal.kind, FailureKind::SoundGone);
    bench.ask(&snare);
    let view = bench.app.execute(bench.handed().run()).expect("drawn");
    assert_eq!(frames(&view), 60);
}

/// スレッドがもうなければ、始まったことにならない。待っているあいだになくなったら、待っていた頼みは、そう言われて終わる。
#[test]
fn a_read_that_cannot_be_started_is_not_waited_for() {
    let mut bench = Bench::new("no-thread");
    let (kick, snare) = (bench.kick.clone(), bench.snare.clone());
    bench.ask(&kick);
    let hung = bench.handed();
    let waiting = bench.ask(&snare);
    bench.reads = channel().1;
    bench.app.execute(hung.run()).expect_err("replaced");
    assert_eq!(bench.app.read(), None);
    let told = bench.wait(TICK);
    assert_eq!(told[1], (waiting, FailureKind::Rejected));
    for _ in 0..2 {
        let error = bench.app.execute(&kick).expect_err("no thread");
        assert!(matches!(error, Error::NoWorker(_)));
        assert_eq!(bench.app.read(), None);
    }
    // 始まらなかったものは、番号を使わない。
    let (sender, reads) = channel();
    bench.app = bench.app.with_reader(sender);
    bench.reads = reads;
    assert_eq!(bench.ask(&kick), waiting.next());
}

/// 終わった仕事の答えを整えても、並んで進んでいる取り込みは、答えに残る。
#[test]
fn an_import_stays_in_the_answer_of_a_read_that_ended() {
    let mut bench = Bench::new("both");
    let (sender, works) = channel();
    bench.app = bench.app.with_worker(sender);
    let import = Request::AssetImport {
        path: bench.workspace.samples().join("Snare.wav"),
        into: None,
        seen: None,
        expected: ANY,
    };
    let import = run(&mut bench.app, &import).started.expect("a job");
    let kick = bench.kick.clone();
    let read = bench.ask_beside(&kick);
    let done = bench.handed().run();
    bench.app.execute(done).expect("drawn");
    let status = bench.status(read).expect("done");
    let answer = printed(status);
    assert_eq!(answer.job.expect("still running").id, import);
    assert_eq!(answer.files.read, None);
    let imported = works.try_recv().expect("the import").run();
    bench.app.execute(imported).expect("imported");
    let answer = printed(bench.status(import).expect("done"));
    assert_eq!(answer.job, None);
}

/// 一覧の中を動くだけで終わる頼みがいくつあっても、ほかの仕事の結果は、忘れない。
#[test]
fn many_reads_do_not_push_out_the_result_of_another_job() {
    let mut bench = Bench::new("many");
    let (sender, scans) = channel();
    bench.app = bench.app.with_scanner(sender);
    let (worker, works) = channel();
    bench.app = bench.app.with_worker(worker);
    let import = Request::AssetImport {
        path: bench.workspace.samples().join("Snare.wav"),
        into: None,
        seen: None,
        expected: ANY,
    };
    let import = run(&mut bench.app, &import).started.expect("a job");
    let imported = works.try_recv().expect("the import").run();
    bench.app.execute(imported).expect("imported");
    let scan = run(&mut bench.app, &SCAN).started.expect("a job");
    let scanned = scans.try_recv().expect("the scan").run();
    bench.app.execute(scanned).expect("scanned");
    let snare = bench.snare.clone();
    // 読み終えたものも、代わられたものも。
    for _ in 0..40 {
        bench.ask(&snare);
        let done = bench.handed().run();
        bench.app.execute(done).expect("drawn");
    }
    for job in [scan, import] {
        bench.status(job).expect("still known");
    }
    let ids: Vec<_> = (0..40).map(|_| bench.ask(&snare)).collect();
    for job in [scan, import] {
        bench.status(job).expect("still known");
    }
    // 最後のものは、まだ読んでいる。その前の 16 個を覚えている。
    let kept = ids.iter().map(|id| bench.status(*id).map(drop));
    let kept: Vec<_> = kept.collect();
    assert_eq!(kept[..23], [Err(FailureKind::NoSuchJob); 23]);
    assert_eq!(kept[23..39], [Err(FailureKind::Replaced); 16]);
    // 読み終えていないものは、文書の編集を止めない。
    let tempo = Request::Dispatch {
        command: Command::TempoSet { bpm: 99.0 },
        expected: ANY,
        gesture: None,
    };
    assert_eq!(run(&mut bench.app, &tempo).read.expect("on").id, ids[39]);
}

/// テンポは、絵と同じ列: 新しい頼みは、どちらの種類でも、どちらの種類にも代わる。読んでいる途中でも待たせない。
#[test]
fn a_tempo_and_an_outline_take_the_place_of_each_other() {
    let mut bench = Bench::new("tempo");
    let tempo_of = |outline: &Request| match outline {
        Request::SoundOutline { path, seen } => Request::SoundTempo {
            path: path.clone(),
            seen: seen.clone(),
        },
        _ => panic!("an outline"),
    };
    let (kick, snare) = (bench.kick.clone(), bench.snare.clone());
    let (kick_tempo, snare_tempo) = (tempo_of(&kick), tempo_of(&snare));
    let begun = run(&mut bench.app, &kick_tempo);
    let first = begun.started.expect("a job");
    let job = begun.read.expect("the read");
    assert_eq!((job.id, job.kind), (first, JobKind::Tempo));
    let reading = bench.handed();

    let second = bench.ask(&snare);
    assert_eq!(bench.status(first).map(drop), Err(FailureKind::Replaced));
    let third = bench.ask_beside(&snare_tempo);
    assert_eq!(bench.status(second).map(drop), Err(FailureKind::Replaced));
    let error = bench.app.execute(reading.run()).expect_err("replaced");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Replaced);

    let read = bench.handed();
    assert_eq!(read.job(), third);
    let view = bench.app.execute(read.run()).expect("found");
    let tempo = report(&view).tempo.as_ref().expect("a tempo");
    assert_eq!(tempo.shape.frames, 60);
    // 60 フレームの音からは、分からない。それも答え。
    let too_short = aoto_ipc::TempoEstimate::Unknown {
        why: aoto_ipc::NoTempo::TooShort,
    };
    assert_eq!((tempo.estimate, tempo.beside_name), (too_short, None));
    assert_eq!(report(&view).outline, None);
    let status = bench.status(third).expect("done");
    let job = status.read.clone().expect("the ended read");
    assert_eq!((job.kind, job.state), (JobKind::Tempo, JobState::Done));
    assert!(report(&status).tempo.is_some());
}
