//! 仕事 (音声ファイルの取り込みなど、ファイルの中身を読み書きする長い準備) を進めるスレッド。
//!
//! 準備は、`app` の錠を持たずに進む ([`Work::run`])。錠を取るのは、始める依頼と、終わった準備を渡す
//! `App::execute` だけ: どちらも短い。だから、準備のあいだも、停止・編集・`show`・音声の刻みは、いつもどおり進む。
//! スレッドは 1 本で足りる: 仕事は 1 度に 1 つで、決めるのは `App` (`aoto_app::jobs`)。
//!
//! サンプラーの音の読み込み ([`Load`]) も同じ形だが、別のスレッドで進める ([`keep_loading`]): 長い取り込みの後ろに並ばず、
//! 取り込みを待たせもしない。
//!
//! 利用者の音のフォルダを見る仕事 ([`Scan`]) も、別のスレッドで進める ([`keep_scanning`]): 答えないディスクで止まっても、止まるのは
//! そのスレッドだけで、保存も取り込みも進む。アプリを終えるときも、待たない ([`AppState::jobs_settle`] は数えない)。
//! 見つけた音を読む仕事 ([`Read`]) も、同じ理由で、また別のスレッドで進める ([`keep_reading`])。答えないディスクを見つけるのは、
//! 刻みのスレッド ([`AppState::tend_lanes`])。
//! 音を書き出す仕事 ([`Exporting`]) も、また別のスレッドで進める ([`keep_exporting`]): 何分もかかるあいだ、保存も取り込みも待たせない。
//! 音の索引を探す仕事 ([`Search`]) も、また別のスレッドで進める ([`keep_searching`]): 打つたびに頼まれるので、ほかの仕事を断らせない。

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::{
    Exporter, Exporting, LibraryHome, Load, Order, Read, Reader, SampleLoader, Scan, Scanner,
    Search, Searcher, SoundHome, Work, Worker, SAMPLE_BUDGET_BYTES,
};
use aoto_ipc::{JobEnd, JobId, Numbered, Refusal, Request, View};
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use tauri::{Emitter, Manager};

use super::{notify_window, report, AppState, Held};

/// 進んでいる仕事が変わったことを、画面に知らせるイベントの名前 ([`aoto_ipc::JobChange`])。
pub const JOB_CHANGED: &str = "job_changed";
/// 録音が変わったことを画面に知らせるイベントの名前 ([`aoto_ipc::RecordingChange`])。
pub const RECORDING_CHANGED: &str = "recording_changed";
/// 画面が始めた仕事が終わったことを、画面に知らせるイベントの名前 ([`JobEnd`])。
pub const JOB_ENDED: &str = "job_ended";

/// サンプラーの音の読み込みが進んだことを、いまの表示 ([`View`]) で画面に知らせるイベントの名前。
pub const SAMPLES_CHANGED: &str = "samples_changed";

/// 仕事が進んでいるあいだ、変わっていなくても知らせ直すまでの刻みの数 (約 1 秒)。読み込み直した画面にも届くように。
const REPEAT: u32 = 20;

/// 依頼が、どこから来たか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Window,
    Cli,
}

/// 進んでいる仕事と、それを始めた依頼。
#[derive(Debug)]
pub struct Started {
    job: JobId,
    request: Request,
    from: From,
}

/// 画面が始めた仕事の終わり。画面に渡すときに [`JobEnd`] になる。
#[derive(Debug, PartialEq)]
pub struct Ended {
    pub id: JobId,
    pub request: Request,
    pub view: Option<Box<Numbered>>,
    pub refusal: Option<Refusal>,
}

/// 終わった仕事について、画面に知らせること。
#[derive(Debug, PartialEq)]
pub enum Told {
    /// 画面が待っている結果。
    Ended(Box<Ended>),
    /// CLI が始めた仕事が通った。
    External(Box<Numbered>, Request),
    /// CLI が始めた仕事が通らなかった (知るのは、待っている CLI)。
    Nothing,
}

struct Channel(Sender<Work>);

impl Worker for Channel {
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

struct Reads(Sender<Read>);

impl Reader for Reads {
    fn start(&mut self, read: Read) -> Result<(), String> {
        self.0.send(read).map_err(|error| error.to_string())
    }
}

struct Exports(Sender<Exporting>);

impl Exporter for Exports {
    fn start(&mut self, export: Exporting) -> Result<(), String> {
        self.0.send(export).map_err(|error| error.to_string())
    }
}

struct Searches(Sender<Search>);

impl Searcher for Searches {
    fn start(&mut self, search: Search) -> Result<(), String> {
        self.0.send(search).map_err(|error| error.to_string())
    }
}

struct Loads(Sender<Load>);

impl SampleLoader for Loads {
    fn load(&mut self, load: Load) -> Result<(), String> {
        self.0.send(load).map_err(|error| error.to_string())
    }
}

impl AppState {
    /// サンプラーの音を、このあと [`keep_loading`] が読むようにする。
    pub fn with_loads(self) -> (Self, Receiver<Load>) {
        let (loads, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_loader(Loads(loads), SAMPLE_BUDGET_BYTES);
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 利用者のライブラリ (プリセット) を使えるようにする。場所が決められなければ、その理由を、ライブラリの依頼に答える。
    pub fn with_library(self, home: Result<LibraryHome, String>) -> Self {
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_library(home);
        let app = Mutex::new(Held { app, numbers });
        Self { app, ..self }
    }

    /// 音のフォルダを使えるようにし、それを見る仕事を、このあと [`keep_scanning`] が進めるようにする。
    pub fn with_sounds(self, home: Result<SoundHome, String>) -> (Self, Receiver<Scan>) {
        let (scans, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_sounds(home).with_scanner(Scans(scans));
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 見つけた音を、このあと [`keep_reading`] が読むようにする。
    pub fn with_reads(self) -> (Self, Receiver<Read>) {
        let (reads, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_reader(Reads(reads));
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 音を、このあと [`keep_exporting`] が書き出すようにする。
    pub fn with_exports(self) -> (Self, Receiver<Exporting>) {
        let (exports, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_exporter(Exports(exports));
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 音の索引を、このあと [`keep_searching`] が探すようにする。
    pub fn with_searches(self) -> (Self, Receiver<Search>) {
        let (searches, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_searcher(Searches(searches));
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 音を 1 つ読んで、アプリに渡す。`app` の錠は、読み終えてから取る。
    pub fn load_through(&self, load: Load) -> Result<Numbered, aoto_app::Error> {
        let loaded = load.run();
        let view = self.app().run(loaded);
        view.wait()
    }

    /// 仕事を、このあと [`keep_working`] が進めるようにする。
    pub fn with_jobs(self) -> (Self, Receiver<Work>) {
        let (works, received) = std::sync::mpsc::channel();
        let held = self.app.into_inner();
        let Held { app, numbers } = held.unwrap_or_else(PoisonError::into_inner);
        let app = app.with_worker(Channel(works));
        let app = Mutex::new(Held { app, numbers });
        (Self { app, ..self }, received)
    }

    /// 依頼 `request` が仕事を始めていたら、誰が始めたかを覚える。`app` の錠を持ったまま呼ぶ。
    pub fn job_started(&self, view: &View, request: &Request, from: From) {
        if let Some(job) = view.started {
            let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
            started.push(Started {
                job,
                request: request.clone(),
                from,
            });
        }
    }

    /// 仕事を 1 つ、終わりまで進めて、結果を確定する。
    pub fn work_through(&self, work: Work) -> Told {
        let id = work.job();
        let finished = work.run();
        self.conclude(id, finished)
    }

    /// 音のフォルダを 1 度見て、結果を伝える。
    pub fn scan_through(&self, scan: Scan) -> Told {
        let id = scan.job();
        let scanned = scan.run();
        self.conclude(id, scanned)
    }

    /// 見つけた音を 1 つ読んで、結果を伝える。
    pub fn read_through(&self, read: Read) -> Told {
        let id = read.job();
        let done = read.run();
        self.conclude(id, done)
    }

    /// 音を 1 つ書き出して、結果を伝える。
    pub fn export_through(&self, export: Exporting) -> Told {
        let id = export.job();
        let exported = export.run();
        self.conclude(id, exported)
    }

    /// 音の索引を 1 度探して、結果を伝える。
    pub fn search_through(&self, search: Search) -> Told {
        let id = search.job();
        let searched = search.run();
        self.conclude(id, searched)
    }

    /// 音を読む仕事と探す仕事を見回る ([`App::tend_lanes`])。返すのは、スレッドが返るのを待たずに終わったものについて、知らせること。
    pub fn tend_lanes(&self, now: Duration) -> Vec<Told> {
        let mut app = self.app();
        let ended = app.tend_lanes(now);
        self.told_of(ended)
    }

    /// 終える ([`App::leave`])。返すのは、それで終わった、読む仕事などについて知らせること: 次の見回りより先に、プロセスが
    /// 終わりうる。スレッドは待たない。文書の錠を `limit` までに取れなければ、何もしない。
    pub fn leave_lanes(&self, limit: Duration) -> Vec<Told> {
        let Some(mut app) = self.app_within(limit) else {
            return Vec::new();
        };
        app.leave();
        let ended = app.answered_lanes();
        self.told_of(ended)
    }

    /// スレッドが返る前に終わったものについて、始めた側に知らせること。文書の錠を持ったまま呼ぶ。
    fn told_of(&self, ended: Vec<(JobId, aoto_app::Error)>) -> Vec<Told> {
        let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
        let ended = ended.into_iter().map(|(id, error)| {
            let at = started.iter().position(|started| started.job == id);
            told(id, Err(error), at.map(|at| started.remove(at)))
        });
        ended.collect()
    }

    /// 終わった仕事 `id` をアプリに渡し、画面に知らせることを決める。
    fn conclude<'r>(&self, id: JobId, finished: impl Into<Order<'r>>) -> Told {
        // 誰が始めたかは、錠を放す前に取る: 放したとたんに次の仕事が始まって、[`AppState::job_started`] が上書きしうる
        // (この仕事を待っている画面に、終わりが届かなくなる)。
        let (result, started) = {
            let mut app = self.app();
            // 録り終えたテイクを入れる仕事は、アプリが自分で始める: 待っている画面はないので、CLI の仕事と同じに知らせる。
            let own = app.job_request().filter(|(job, _)| *job == id);
            let own = own.map(|(job, request)| Started {
                job,
                request: request.clone(),
                from: From::Cli,
            });
            let result = app.run(finished);
            let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
            let at = started.iter().position(|started| started.job == id);
            (result, at.map(|at| started.remove(at)).or(own))
        };
        // 仕事が編集を通していれば、それが落ちても戻ると決まってから知らせる。
        told(id, result.wait(), started)
    }

    /// 進んでいる仕事と録音が片づく (書きかけを消し終える、テイクを閉じる) のを待つ。待つのは `limit` まで。片づいたら `true`。
    pub fn jobs_settle(&self, limit: Duration) -> bool {
        let started = Instant::now();
        while started.elapsed() < limit {
            if self
                .app_within(limit.saturating_sub(started.elapsed()))
                .is_some_and(|app| {
                    app.job().is_none() && !app.is_recording() && !app.is_exporting()
                })
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

/// `started` が始めた仕事 `id` の結果 `result` について、画面に知らせること。
fn told(id: JobId, result: Result<Numbered, aoto_app::Error>, started: Option<Started>) -> Told {
    let Some(Started { request, from, .. }) = started else {
        return Told::Nothing;
    };
    match (from, result) {
        (From::Window, result) => {
            let (view, refusal) = match result {
                Ok(view) => (Some(Box::new(view)), None),
                Err(error) => (None, Some(aoto_app::refusal(&error))),
            };
            Told::Ended(Box::new(Ended {
                id,
                request,
                view,
                refusal,
            }))
        }
        (From::Cli, Ok(view)) => Told::External(Box::new(view), request),
        (From::Cli, Err(_)) => Told::Nothing,
    }
}

/// 仕事を進めるスレッドを起こす。アプリが終わるまで、来た仕事を 1 つずつ終わらせ、結果を画面に知らせる。
pub fn keep_working(handle: tauri::AppHandle, works: Receiver<Work>) {
    std::thread::spawn(move || {
        for work in works {
            tell(&handle, handle.state::<AppState>().work_through(work));
        }
    });
}

/// 音のフォルダを見るスレッドを起こす。アプリが終わるまで、来た仕事を 1 つずつ終わらせ、結果を画面に知らせる。
pub fn keep_scanning(handle: tauri::AppHandle, scans: Receiver<Scan>) {
    std::thread::spawn(move || {
        for scan in scans {
            tell(&handle, handle.state::<AppState>().scan_through(scan));
        }
    });
}

/// 見つけた音を読むスレッドを起こす。アプリが終わるまで、来た頼みを 1 つずつ読み、結果を画面に知らせる。
pub fn keep_reading(handle: tauri::AppHandle, reads: Receiver<Read>) {
    std::thread::spawn(move || {
        for read in reads {
            tell(&handle, handle.state::<AppState>().read_through(read));
        }
    });
}

/// 音を書き出すスレッドを起こす。アプリが終わるまで、来た注文を書き出し、結果を画面に知らせる
/// (次の注文は、前のものが返ってから来る。[`aoto_app::Exporter`])。
pub fn keep_exporting(handle: tauri::AppHandle, exports: Receiver<Exporting>) {
    std::thread::spawn(move || {
        for export in exports {
            let handle = handle.clone();
            behind_the_others(move || {
                tell(&handle, handle.state::<AppState>().export_through(export));
            });
        }
    });
}

/// 何分も計算し続ける `work` を、音声のスレッドと画面より後に回る別のスレッド (`QoS` の utility) で行う。終わりは待たない。
///
/// 動いているスレッドの `QoS` を、あとから下げる `unsafe` でない口はない (`NSThread` の `setQualityOfService` は、
/// 始めたあとでは何もしない) ので、はじめからその優先度で動く、OS の列に渡す。
pub fn behind_the_others(work: impl FnOnce() + Send + 'static) {
    let utility = GlobalQueueIdentifier::QualityOfService(DispatchQoS::Utility);
    DispatchQueue::global_queue(utility).exec_async(work);
}

/// 音の索引を探すスレッドを起こす。アプリが終わるまで、来た頼みを 1 つずつ探し、結果を画面に知らせる。
pub fn keep_searching(handle: tauri::AppHandle, searches: Receiver<Search>) {
    std::thread::spawn(move || {
        for search in searches {
            tell(&handle, handle.state::<AppState>().search_through(search));
        }
    });
}

pub fn tell(handle: &tauri::AppHandle, told: Told) {
    match told {
        Told::Ended(ended) => {
            let state = handle.state::<AppState>();
            let Ended {
                id,
                request,
                view,
                refusal,
            } = *ended;
            let end = JobEnd {
                id,
                request,
                view: view.map(|view| Box::new(state.for_window(*view))),
                refusal,
            };
            if let Err(e) = handle.emit(JOB_ENDED, end) {
                report(format_args!("could not notify the window: {e}"));
            }
        }
        Told::External(view, request) => notify_window(handle, *view, request),
        Told::Nothing => {}
    }
}

/// 音を読むスレッドを起こす。アプリが終わるまで、頼まれた音を 1 つずつ読み、鳴らせるようになった (読めなかった) ことを
/// 画面に知らせる。
pub fn keep_loading(handle: tauri::AppHandle, loads: Receiver<Load>) {
    std::thread::spawn(move || {
        for load in loads {
            let told = handle
                .state::<AppState>()
                .load_through(load)
                .map_err(|error| error.to_string())
                .and_then(|view| {
                    let view = handle.state::<AppState>().for_window(view);
                    let told = handle.emit(SAMPLES_CHANGED, view);
                    told.map_err(|error| error.to_string())
                });
            if let Err(e) = told {
                report(format_args!("could not notify the window: {e}"));
            }
        }
    });
}

/// 画面に最後に知らせたこと (仕事か、録音)。変わったときと、進んでいるあいだは [`REPEAT`] ごとに知らせる。
/// 知らせられなかったものは、知らせたことにしない: 終わったことも、届くまで [`REPEAT`] ごとに知らせ直す。
#[derive(Default)]
pub struct Feed<T> {
    sent: T,
    /// 前の知らせが、出せなかった。
    owed: bool,
    since: u32,
}

impl<T: PartialEq + Clone> Feed<T> {
    /// `now` に知らせることがあれば、`send` で知らせる。`running` は、進んでいるものがあるか。返すのは、知らせられなかった理由。
    pub fn tell<E>(
        &mut self,
        now: T,
        running: bool,
        send: impl FnOnce(T) -> Result<(), E>,
    ) -> Result<(), E> {
        self.since = self.since.saturating_add(1);
        let repeating = self.owed || (running && now == self.sent);
        let due = if repeating {
            self.since >= REPEAT
        } else {
            now != self.sent
        };
        if !due {
            return Ok(());
        }
        self.since = 0;
        let told = send(now.clone());
        self.owed = told.is_err();
        if told.is_ok() {
            self.sent = now;
        }
        told
    }
}
