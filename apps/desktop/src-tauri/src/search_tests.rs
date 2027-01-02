//! 音の索引を探すことと、ほかの仕事が、断り合わないこと。画面からも、CLI の接続からも。
//! どちらを先に進めるかは、手で決める (時計に頼らない)。

use std::sync::Arc;

use aoto_ipc::{Answer, Expected, JobId, Request, Response, SoundQuery};

use super::answers::{answer, reply_to_cli};
use super::job_tests::{wav, Bench};
use super::jobs::Told;
use super::AppState;

const ANY: Expected = Expected::NOTHING;

/// 1 ページに 1 つずつ。
fn page(after: Option<aoto_ipc::SoundCursor>) -> Request {
    Request::SoundSearch {
        query: SoundQuery::default(),
        limit: Some(1),
        after,
    }
}

/// 音が 3 つ見つかっているアプリ。
fn found(name: &str) -> Bench {
    let bench = Bench::new(name);
    let samples = bench.dir.join("Samples");
    std::fs::create_dir(&samples).expect("dir");
    for name in ["a.wav", "b.wav", "c.wav"] {
        std::fs::write(samples.join(name), wav(1000)).expect("wav");
    }
    let add = Request::SoundFolderAdd {
        path: samples,
        expected: ANY,
    };
    for request in [add, Request::SoundScan { expected: ANY }] {
        answer(&bench.state, &request, None).expect("begin");
        let scan = bench.scans.try_recv().expect("the scan");
        bench.state.scan_through(scan);
    }
    bench
}

/// 取り込みと、プリセットの保存と読み込み。
fn others(bench: &Bench) -> [Request; 3] {
    let name = || "Bass".to_owned();
    [
        bench.import(),
        Request::PresetSave {
            name: name(),
            track: 1.into(),
            device: None,
            rack: None,
            overwrite: None,
            expected: ANY,
        },
        Request::PresetLoad {
            name: name(),
            track: 1.into(),
            position: None,
            replaces: None,
            replaces_rack: None,
            expected: ANY,
            chain: None,
        },
    ]
}

/// 依頼を渡す口。返すのは、始まった仕事。
type Door<'a> = &'a dyn Fn(&Request) -> JobId;

/// 取り込みが途中で止まっていても、終わりのページまで読める。
fn pages_go_on_beside_an_import(bench: &Bench, state: &AppState, door: Door<'_>) {
    door(&bench.import());
    let importing = bench.work();
    let mut after = None;
    for last in [false, false, true] {
        let id = door(&page(after));
        let search = bench.searches.try_recv().expect("the search");
        assert_eq!(search.job(), id);
        state.search_through(search);
        let status = answer(state, &Request::JobStatus { job: id }, None).expect("found");
        let found = status
            .into_view()
            .sounds
            .and_then(|sounds| sounds.page)
            .expect("a page");
        assert_eq!((found.sounds.len(), found.matched), (1, 3));
        assert_eq!(found.next.is_none(), last);
        after = found.next;
    }
    state.work_through(importing);
    assert_eq!(state.app().document().session().project().assets.len(), 1);
}

/// ページが途中で止まっていても、ほかの仕事は、どれも始まって、通る。ページも、そのあとで通る。
fn jobs_go_on_beside_a_page(bench: &Bench, state: &AppState, door: Door<'_>) {
    let id = door(&page(None));
    let held = bench.searches.try_recv().expect("the search");
    for request in others(bench) {
        let job = door(&request);
        state.work_through(bench.work());
        let done = answer(state, &Request::JobStatus { job }, None);
        done.unwrap_or_else(|error| panic!("{request:?}: {error:?}"));
    }
    state.search_through(held);
    let status = answer(state, &Request::JobStatus { job: id }, None).expect("found");
    assert!(status.sounds.is_some());
}

#[test]
fn searches_and_other_jobs_go_on_beside_each_other_from_the_window() {
    for (name, check) in [
        (
            "import",
            pages_go_on_beside_an_import as fn(&Bench, &AppState, Door<'_>),
        ),
        ("page", jobs_go_on_beside_a_page),
    ] {
        let bench = found(&format!("window-{name}"));
        let door = |request: &Request| {
            let begun = answer(&bench.state, request, None).expect("begin");
            begun.started.expect("a job")
        };
        check(&bench, &bench.state, &door);
    }
}

#[test]
fn searches_and_other_jobs_go_on_beside_each_other_over_the_live_connection() {
    for (name, check) in [
        (
            "import",
            pages_go_on_beside_an_import as fn(&Bench, &AppState, Door<'_>),
        ),
        ("page", jobs_go_on_beside_a_page),
    ] {
        let mut bench = found(&format!("live-{name}"));
        let spare = super::tests::state().0;
        let state = Arc::new(std::mem::replace(&mut bench.state, spare));
        let path = bench.dir.join("s");
        let server = aoto_ipc::serve(&path, {
            let state = Arc::clone(&state);
            move |request: Request| reply_to_cli(&state, &request, drop, |_| {})
        })
        .expect("serve");
        let door = |request: &Request| match aoto_ipc::call(&path, request).expect("an answer") {
            Response::Ok(begun) => {
                let begun: &Answer = &begun;
                begun.started.expect("a job")
            }
            Response::Error(failure) => panic!("{request:?}: {failure}"),
        };
        check(&bench, &state, &door);
        server.shutdown().expect("shutdown");
    }
}

/// 並ぶ検索は、画面と CLI の分を合わせて 16 個まで。17 個めは、どちらから頼んでも断る。
#[test]
fn the_window_and_the_live_connection_share_one_queue_of_16() {
    let bench = found("limit");
    let ask = |from| super::answers::handle(&bench.state, &page(None), from);
    for _ in 0..8 {
        ask(super::jobs::From::Window).expect("begin");
        ask(super::jobs::From::Cli).expect("begin");
    }
    for from in [super::jobs::From::Window, super::jobs::From::Cli] {
        let refused = ask(from).expect_err("one too many");
        assert!(matches!(refused, aoto_app::Error::ManySearches));
    }
}

/// 画面の検索は、終わりが画面に届く。CLI の検索は、画面には知らせない。
#[test]
fn the_end_of_a_search_reaches_the_window_that_asked() {
    let bench = found("told");
    let id = answer(&bench.state, &page(None), None)
        .expect("begin")
        .started;
    super::answers::handle(&bench.state, &page(None), super::jobs::From::Cli).expect("begin");
    let told = || {
        let search = bench.searches.try_recv().expect("the search");
        bench.state.search_through(search)
    };
    let Told::Ended(end) = told() else {
        panic!("the search was not told");
    };
    assert_eq!((Some(end.id), end.request), (id, page(None)));
    let cli = told();
    assert!(!matches!(cli, Told::Ended(_)), "{cli:?}");
}
