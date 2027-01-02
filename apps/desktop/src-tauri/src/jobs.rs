//! 仕事 (音声ファイルの取り込みなど、ファイルの中身を読み書きする長い準備) を進めるスレッド。
//!
//! 準備は、`app` の錠を持たずに進む ([`Work::run`])。錠を取るのは、始める依頼と、終わった準備を渡す
//! `App::execute` だけ: どちらも短い。だから、準備のあいだも、停止・編集・`show`・音声の刻みは、いつもどおり進む。
//! スレッドは 1 本で足りる: 仕事は 1 度に 1 つで、決めるのは `App` (`aoto_app::jobs`)。
//!
//! サンプラーの音の読み込み ([`Load`]) も同じ形だが、別のスレッドで進める: 長い取り込みの後ろに並ばず、
//! 取り込みを待たせもしない。
//!
//! 利用者の音のフォルダを見る仕事 ([`Scan`]) も、別のスレッドで進める: 答えないディスクで止まっても、止まるのは
//! そのスレッドだけで、保存も取り込みも進む。アプリを終えるときも、待たない ([`AppState::jobs_settle`] は数えない)。
//! 見つけた音を読む仕事 ([`Read`]) も、同じ理由で、また別のスレッドで進める。答えないディスクを見つけるのは、
//! 刻みのスレッド ([`AppState::tend_lanes`])。
//! 音を書き出す仕事 ([`Exporting`]) も、また別のスレッドで進める: 何分もかかるあいだ、保存も取り込みも待たせない。
//! 音の索引を探す仕事 ([`Search`]) も、また別のスレッドで進める: 打つたびに頼まれるので、ほかの仕事を断らせない。

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::{
    Exporting, KeyHome, LibraryHome, Load, Order, Read, Scan, Search, SoundHome, Store, Work,
    SAMPLE_BUDGET_BYTES,
};
use aoto_ipc::{JobEnd, JobId, Numbered, Refusal, Request, SamplesChange, View};
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use tauri::{Emitter, Manager};

use super::{notify_window, report, AppState};

#[cfg(doc)]
use aoto_app::App;

/// 進んでいる仕事が変わったことを、画面に知らせるイベントの名前 ([`aoto_ipc::JobChange`])。
pub const JOB_CHANGED: &str = "job_changed";
/// 録音が変わったことを画面に知らせるイベントの名前 ([`aoto_ipc::RecordingChange`])。
pub const RECORDING_CHANGED: &str = "recording_changed";
/// 画面が始めた仕事が終わったことを、画面に知らせるイベントの名前 ([`JobEnd`])。
pub const JOB_ENDED: &str = "job_ended";

/// サンプラーの音の読み込みが進んだことを、画面に知らせるイベントの名前 ([`SamplesChange`])。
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
    /// 答えを待っている、頼んだ接続 ([`AppState::wait_for_save`])。
    asker: Option<Sender<Result<Numbered, aoto_app::Error>>>,
}

/// 頼んだ接続が待っている保存。
pub struct SaveAsked {
    job: JobId,
    answer: Receiver<Result<Numbered, aoto_app::Error>>,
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

impl AppState {
    /// サンプラーの音を、このあと [`crate::background`] が読むようにする。
    pub fn with_loads(self) -> (Self, Receiver<Load>) {
        let (loads, received) = std::sync::mpsc::channel();
        (
            self.with(|app| app.with_loader(loads, SAMPLE_BUDGET_BYTES)),
            received,
        )
    }

    /// 利用者のライブラリ (プリセット) を使えるようにする。場所が決められなければ、その理由を、ライブラリの依頼に答える。
    pub fn with_library(self, home: Result<LibraryHome, String>) -> Self {
        self.with(|app| app.with_library(home))
    }

    /// キーの割り当てを替えられるようにする。場所が決められなければ、その理由を、キーの依頼に答える。
    pub fn with_keys(self, home: Result<KeyHome, String>) -> Self {
        self.with(|app| app.with_keys(home))
    }

    /// 音のフォルダを使えるようにし、それを見る仕事を、このあと [`crate::background`] が進めるようにする。
    pub fn with_sounds(self, home: Result<SoundHome, String>) -> (Self, Receiver<Scan>) {
        let (scans, received) = std::sync::mpsc::channel();
        (
            self.with(|app| app.with_sounds(home).with_scanner(scans)),
            received,
        )
    }

    /// 見つけた音を、このあと [`crate::background`] が読むようにする。
    pub fn with_reads(self) -> (Self, Receiver<Read>) {
        let (reads, received) = std::sync::mpsc::channel();
        (self.with(|app| app.with_reader(reads)), received)
    }

    /// 音を、このあと [`crate::background`] が書き出すようにする。
    pub fn with_exports(self) -> (Self, Receiver<Exporting>) {
        let (exports, received) = std::sync::mpsc::channel();
        (self.with(|app| app.with_exporter(exports)), received)
    }

    /// 音の索引を、このあと [`crate::background`] が探すようにする。
    pub fn with_searches(self) -> (Self, Receiver<Search>) {
        let (searches, received) = std::sync::mpsc::channel();
        (self.with(|app| app.with_searcher(searches)), received)
    }

    /// 音を 1 つ読んで、アプリに渡す。`app` の錠は、読み終えてから取る。返すのは、画面に知らせること。
    pub fn load_through(&self, load: Load) -> Option<SamplesChange> {
        let loaded = load.run();
        self.app().app.loaded(loaded)
    }

    /// 仕事を、このあと [`crate::background`] が進めるようにする。
    pub fn with_jobs(self) -> (Self, Receiver<Work>) {
        let (works, received) = std::sync::mpsc::channel();
        (self.with(|app| app.with_worker(works)), received)
    }

    /// 依頼 `request` が仕事を始めていたら、誰が始めたかを覚える。`app` の錠を持ったまま呼ぶ。
    pub fn job_started(&self, view: &View, request: &Request, from: From) {
        if let Some(job) = view.started {
            let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
            started.push(Started {
                job,
                request: request.clone(),
                from,
                asker: None,
            });
        }
    }

    /// 保存を、このあと [`crate::background`] が、1 つに 1 本のスレッドで書くようにする。
    pub fn with_saves(self) -> (Self, Receiver<Store>) {
        let (saves, received) = std::sync::mpsc::channel();
        (self.with(|app| app.with_storer(saves)), received)
    }

    /// 始まった保存 `job` の結果を、頼んだ接続が待てるようにする。保存でなければ `None`。`app` の錠を持ったまま、
    /// [`AppState::job_started`] のあとで呼ぶ (まだ終わっていないと分かっているうちに)。
    pub fn asks_for_save(&self, app: &aoto_app::App, job: JobId) -> Option<SaveAsked> {
        if !app.is_saving_as(job) {
            return None;
        }
        let (asker, answer) = std::sync::mpsc::channel();
        let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
        let own = started.iter_mut().find(|started| started.job == job)?;
        own.asker = Some(asker);
        Some(SaveAsked { job, answer })
    }

    /// 保存が終わるのを、`limit` まで待つ。返すのは、それまでに終わったなら、その結果。終わらなければ、いつもの仕事と同じに、
    /// 終わりをあとで知らせる。
    pub fn wait_for_save(
        &self,
        asked: &SaveAsked,
        limit: Duration,
    ) -> Option<Result<Numbered, aoto_app::Error>> {
        if let Ok(result) = asked.answer.recv_timeout(limit) {
            return Some(result);
        }
        let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(own) = started.iter_mut().find(|own| own.job == asked.job) {
            own.asker = None;
            drop(started);
            // もう済んでいれば、何もしない。
            self.app().app.save_takes_long(asked.job);
            return None;
        }
        drop(started);
        // ちょうど終わった: 結果は、もうこちらに渡すことになっている。
        asked.answer.recv().ok()
    }

    /// 保存を 1 つ書いて、結果を伝える。
    pub fn store_through(&self, store: Store) -> Told {
        let id = store.job();
        let stored = store.run();
        self.conclude(id, stored)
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
                asker: None,
            });
            let mut goes_on = false;
            let result = app.run(finished).map(|view| {
                goes_on = view.as_ref().is_ok_and(|own| own.started == Some(id));
                view
            });
            if goes_on {
                // 音を写し終えた保存が、書くところに移った。まだ終わっていない: 終わりは、書き終えたスレッドが知らせる。
                return Told::Nothing;
            }
            let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
            let at = started.iter().position(|started| started.job == id);
            (result, at.map(|at| started.remove(at)).or(own))
        };
        // 仕事が編集を通していれば、それが落ちても戻ると決まってから知らせる。
        // CLI が結果を待っていれば、見終えたものを渡す。ほかは、どれも画面への知らせ。
        let for_cli =
            (started.as_ref()).is_some_and(|own| own.from == From::Cli && own.asker.is_some());
        let result = if for_cli {
            result.wait()
        } else {
            self.seeing.finish(result)
        };
        told(id, result, started)
    }

    /// 進んでいる仕事と録音が片づく (書きかけを消し終える、テイクを閉じる) のを待つ。待つのは `limit` まで。片づいたら `true`。
    pub fn jobs_settle(&self, limit: Duration) -> bool {
        let started = Instant::now();
        while started.elapsed() < limit {
            if self
                .app_within(limit.saturating_sub(started.elapsed()))
                .is_some_and(|app| {
                    app.job().is_none()
                        && !app.is_recording()
                        && !app.is_exporting()
                        && !app.is_saving()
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
    let Some(Started {
        request,
        from,
        asker,
        ..
    }) = started
    else {
        return Told::Nothing;
    };
    if let Some(asker) = asker {
        // 頼んだ接続が、待っている。知らせるのも、そちら。
        let _ = asker.send(result);
        return Told::Nothing;
    }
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

/// 注文 1 つを書き出し、結果を画面に知らせる。終わりは待たない (次の注文は、前のものが返ってから来る。[`aoto_app::Exporter`])。
pub fn export_behind(handle: &tauri::AppHandle, export: Exporting) {
    let handle = handle.clone();
    behind_the_others(move || {
        tell(&handle, handle.state::<AppState>().export_through(export));
    });
}

/// 保存 1 つを、それだけのスレッドで書き、結果を知らせる。前の保存が答えないドライブで止まっていても、次は進む。止まりうるので、
/// アプリを終えるときも、決めた時間しか待たない ([`AppState::jobs_settle`])。何本まで残るかは、`App` が決める。
#[expect(
    clippy::disallowed_methods,
    reason = "ひとりで終わる。止まったものは、起こした側からは止められない"
)]
pub fn save_apart(handle: &tauri::AppHandle, store: Store) {
    let held = Arc::new(Mutex::new(Some(store)));
    let run = {
        let (handle, held) = (handle.clone(), Arc::clone(&held));
        move || {
            let store = held.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(store) = store {
                tell(&handle, handle.state::<AppState>().store_through(store));
            }
        }
    };
    let again = run.clone();
    let thread = std::thread::Builder::new().name("aoto save".to_owned());
    if thread.spawn(run).is_err() {
        // スレッドを起こせない。ここで書く。
        again();
    }
}

/// 何分も計算し続ける `work` を、音声のスレッドと画面より後に回る別のスレッド (`QoS` の utility) で行う。終わりは待たない。
///
/// 動いているスレッドの `QoS` を、あとから下げる `unsafe` でない口はない (`NSThread` の `setQualityOfService` は、
/// 始めたあとでは何もしない) ので、はじめからその優先度で動く、OS の列に渡す。
pub fn behind_the_others(work: impl FnOnce() + Send + 'static) {
    let utility = GlobalQueueIdentifier::QualityOfService(DispatchQoS::Utility);
    DispatchQueue::global_queue(utility).exec_async(work);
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

/// 頼まれた音を 1 つ読み、鳴らせるようになった (読めなかった) ことを画面に知らせる。
pub fn load_and_tell(handle: &tauri::AppHandle, state: &AppState, load: Load) {
    let Some(change) = state.load_through(load) else {
        return;
    };
    if let Err(e) = handle.emit(SAMPLES_CHANGED, change) {
        report(format_args!("could not notify the window: {e}"));
    }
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
