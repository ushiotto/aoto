//! 音の索引を探す仕事: ほかの仕事と断り合わない。頼まれた順に、どれにも答える。
//!
//! 「止まっている検索」は、受け取ったまま進めない [`Search`]。取り込み・プリセット・テイクとの組み合わせは、アプリ本体のテスト
//! (`apps/desktop/src-tauri/src/search_tests.rs`、`recorder_tests.rs`)。

use std::sync::mpsc::Receiver;
use std::time::Duration;

use aoto_app::{Search, Searcher, STUCK_AFTER};
use aoto_ipc::{JobId, JobKind, JobState};

use super::*;

const TICK: Duration = Duration::from_millis(50);

struct Searches(Sender<Search>);

impl Searcher for Searches {
    fn start(&mut self, search: Search) -> Result<(), String> {
        self.0.send(search).map_err(|error| error.to_string())
    }
}

/// 音が 2 つ見つかっていて、探すのを手で進めるアプリ。
struct Bench {
    workspace: Workspace,
    app: App,
    searches: Receiver<Search>,
    now: Duration,
}

impl Bench {
    fn new(name: &str) -> Self {
        let workspace = Workspace::new(name);
        let mut app = workspace.app();
        run(&mut app, &add(&workspace.samples()));
        run(&mut app, &SCAN);
        let (sender, searches) = channel();
        Self {
            app: app.with_searcher(Searches(sender)),
            workspace,
            searches,
            now: Duration::ZERO,
        }
    }

    fn ask(&mut self, request: &Request) -> JobId {
        let view = run(&mut self.app, request);
        assert_eq!(view.job, None, "ほかの仕事の場所を取らない");
        view.started.expect("a job")
    }

    fn handed(&self) -> Search {
        self.searches.try_recv().expect("handed to the thread")
    }

    fn status(&mut self, job: JobId) -> Result<View, FailureKind> {
        let answer = self.app.execute(&Request::JobStatus { job });
        answer.map_err(|error| aoto_app::refusal(&error).kind)
    }

    fn cancel(&mut self, job: JobId) -> Result<(), Error> {
        let cancel = Request::JobCancel { job: Some(job) };
        self.app.execute(&cancel).map(drop)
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

fn matched(view: &View) -> u64 {
    report(view).page.as_ref().expect("a page").matched
}

/// 代わらせない。どの頼みにも、その言葉の答えが、頼まれた順に返る。文書が替わっても、フォルダの一覧も同じ。
#[test]
fn every_search_is_answered_in_the_order_it_was_asked() {
    let mut bench = Bench::new("order");
    let asked: Vec<_> = [search("kick"), search(""), search("zzz")]
        .iter()
        .map(|request| bench.ask(request))
        .collect();
    let folders = bench.ask(&Request::SoundFolders);
    run(&mut bench.app, &Request::New { expected: ANY });
    let document = bench.app.document().clone();
    for (id, found) in asked.iter().zip([1, 2, 0]) {
        let next = bench.handed();
        assert_eq!(next.job(), *id);
        assert!(bench.searches.try_recv().is_err(), "1 度に 1 つ");
        let view = bench.app.execute(next.run()).expect("found");
        assert_eq!(matched(&view), found);
    }
    let view = bench.app.execute(bench.handed().run()).expect("listed");
    assert_eq!(report(&view).folders.len(), 1);
    assert_eq!(report(&view).page, None);
    assert_eq!(bench.app.document(), &document);

    // あとから尋ねても、分かる。
    let status = bench.status(asked[0]).expect("done");
    let job = status.job.clone().expect("the ended search");
    assert_eq!(
        (job.id, job.kind, job.state),
        (asked[0], JobKind::Sounds, JobState::Done)
    );
    assert_eq!(matched(&status), 1);
    bench.status(folders).expect("done");
    assert_eq!(
        bench.wait(STUCK_AFTER),
        [],
        "通った答えは、返ったときに伝わる"
    );
}

/// 待っているあいだに尋ねれば、進んでいると答える (CLI は、これで待つ)。ほかの答えには出ない。
#[test]
fn a_search_that_waits_is_seen_by_the_one_who_asks_for_it() {
    let mut bench = Bench::new("status");
    let first = bench.ask(&search(""));
    let second = bench.ask(&search("kick"));
    for id in [first, second] {
        let job = bench.status(id).expect("running").job.expect("the search");
        assert_eq!((job.id, job.state), (id, JobState::Running));
    }
    assert_eq!(run(&mut bench.app, &Request::Show).job, None);
    assert_eq!(bench.app.job(), None);
}

/// 名指しでやめたものだけが、すぐに終わる。並んでいるものも、探している途中のものも。
#[test]
fn only_the_named_search_is_cancelled() {
    let mut bench = Bench::new("cancel");
    let ids = ["", "kick", "snare"].map(|words| bench.ask(&search(words)));
    let hung = bench.handed();
    let unnamed = bench.app.execute(&Request::JobCancel { job: None });
    assert!(matches!(unnamed, Err(Error::NoSuchJob)));
    for id in [ids[1], ids[0]] {
        bench.cancel(id).expect("cancelled");
        assert_eq!(bench.status(id).map(drop), Err(FailureKind::Cancelled));
        assert!(matches!(bench.cancel(id), Err(Error::NoSuchJob)));
    }
    assert_eq!(
        bench.wait(TICK),
        [ids[1], ids[0]].map(|id| (id, FailureKind::Cancelled))
    );
    assert!(
        bench.searches.try_recv().is_err(),
        "スレッドは 1 つしかない"
    );
    let error = bench.app.execute(hung.run()).expect_err("cancelled");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
    let last = bench.handed();
    assert_eq!(last.job(), ids[2]);
    let done = last.run();
    // 答えが決まってからでは、遅い。
    let late = bench.cancel(ids[2]);
    assert!(matches!(late, Err(Error::TooLateToCancel { job }) if job == ids[2]));
    assert_eq!(matched(&bench.app.execute(done).expect("found")), 1);
}

/// 並ぶのは 16 個まで。その先は、始めずに、もう 1 度頼むように言う。1 つ終われば、また頼める。
#[test]
fn the_queue_has_an_end() {
    let mut bench = Bench::new("full");
    let ids: Vec<_> = (0..16).map(|_| bench.ask(&search("kick"))).collect();
    let error = bench.app.execute(&search("kick")).expect_err("full");
    assert!(matches!(error, Error::ManySearches));
    assert!(error.to_string().contains("try again"), "{error}");
    let done = bench.handed().run();
    bench.app.execute(done).expect("found");
    let after = bench.ask(&search("kick"));
    assert_eq!(after, ids.last().expect("the last").next());
}

/// 答えないディスクで止まったら、待っているものはすべてそう言われて終わり、返るまで、次もすぐに断る。ほかのことは進む。
#[test]
fn a_disk_that_does_not_answer_ends_every_waiting_search() {
    let mut bench = Bench::new("stuck");
    let ids = ["", "kick"].map(|words| bench.ask(&search(words)));
    let hung = bench.handed();
    assert_eq!(bench.wait(STUCK_AFTER), []);
    assert_eq!(
        bench.wait(TICK),
        ids.map(|id| (id, FailureKind::NotAnswering))
    );
    let error = bench.app.execute(&search("")).expect_err("at once");
    assert!(matches!(error, Error::IndexNotAnswering), "{error}");
    run(&mut bench.app, &SCAN);
    run(&mut bench.app, &Request::New { expected: ANY });

    bench.app.execute(hung.run()).expect_err("already answered");
    assert!(bench.searches.try_recv().is_err(), "答えたものは、探さない");
    bench.ask(&search("kick"));
    let view = bench.app.execute(bench.handed().run()).expect("found");
    assert_eq!(matched(&view), 1);
}

/// 続きの印は、別の索引には使えない: 待っているあいだに調べ直されたら、混ぜずに断る。
#[test]
fn a_page_that_waited_over_a_scan_is_stale() {
    let mut bench = Bench::new("stale");
    let page = |after| Request::SoundSearch {
        query: SoundQuery::default(),
        limit: Some(1),
        after,
    };
    bench.ask(&page(None));
    let view = bench.app.execute(bench.handed().run()).expect("found");
    let next = report(&view).page.as_ref().expect("a page").next.clone();
    let second = bench.ask(&page(next));
    bench.workspace.sound("Tom.wav", 10);
    run(&mut bench.app, &SCAN);
    bench.app.execute(bench.handed().run()).expect_err("stale");
    assert_eq!(bench.status(second).map(drop), Err(FailureKind::Stale));
}

/// スレッドがもうなければ、始まったことにならず、待っていたものも、そう言われて終わる。終えるときも、待たせない。
#[test]
fn searches_end_when_nobody_can_run_them() {
    let mut bench = Bench::new("no-thread");
    let ids = ["", "kick"].map(|words| bench.ask(&search(words)));
    let first = bench.handed();
    bench.searches = channel().1;
    let view = bench.app.execute(first.run()).expect("found");
    assert_eq!(matched(&view), 2);
    assert_eq!(bench.wait(TICK), [(ids[1], FailureKind::Rejected)]);
    let error = bench.app.execute(&search("")).expect_err("no thread");
    assert!(matches!(error, Error::NoWorker(_)));

    let (sender, searches) = channel();
    bench.app = bench.app.with_searcher(Searches(sender));
    bench.searches = searches;
    let last = bench.ask(&search(""));
    assert_eq!(last, ids[1].next(), "始まらなかったものは、番号を使わない");
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    run(&mut bench.app, &quit);
    assert_eq!(bench.wait(TICK), [(last, FailureKind::Cancelled)]);
    let error = bench.app.execute(&search("")).expect_err("quitting");
    assert!(matches!(error, Error::Quitting));
}

/// 打つたびの検索がいくつあっても、ほかの仕事の結果は、忘れない。検索と同じ種類 (`Sounds`) の、フォルダを外す仕事も:
/// 忘れると、CLI は、済んだのに「済んだか分からない」と言う。
#[test]
fn many_searches_do_not_push_out_the_result_of_another_job() {
    struct Works(Sender<aoto_app::Work>);
    impl aoto_app::Worker for Works {
        fn start(&mut self, work: aoto_app::Work) -> Result<(), String> {
            self.0.send(work).map_err(|error| error.to_string())
        }
    }
    let mut bench = Bench::new("many");
    let (sender, scans) = channel();
    let (worker, works) = channel();
    bench.app = (bench.app)
        .with_scanner(Scans(sender))
        .with_worker(Works(worker));
    let scan = run(&mut bench.app, &SCAN).started.expect("a job");
    let scanned = scans.try_recv().expect("the scan").run();
    bench.app.execute(scanned).expect("scanned");
    let remove = Request::SoundFolderRemove {
        path: bench.workspace.samples(),
        expected: ANY,
    };
    let removal = run(&mut bench.app, &remove).started.expect("a job");
    let removed = works.try_recv().expect("the removal").run();
    bench.app.execute(removed).expect("removed");
    let ids: Vec<_> = (0..40)
        .map(|_| {
            let id = bench.ask(&search("kick"));
            let done = bench.handed().run();
            bench.app.execute(done).expect("found");
            id
        })
        .collect();
    for job in [scan, removal] {
        bench.status(job).expect("still known");
    }
    // 検索の結果は、16 個まで。
    assert_eq!(bench.status(ids[23]).map(drop), Err(FailureKind::NoSuchJob));
    bench.status(ids[24]).expect("one of the last 16");
}
