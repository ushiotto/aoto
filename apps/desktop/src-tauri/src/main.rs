//! デスクトップアプリ。フロントエンドからの依頼の入口は `execute` だけ。画面も CLI も `aoto_app::App::execute` に届く。
//!
//! 窓を閉じる (赤いボタン・⌘W・メニューの Quit = ⌘Q) は、ここでは閉じない: 画面に知らせるだけ ([`closing`])。
//! 閉じてよいか (保存していない変更・送り終えていない操作) を決めるのは画面 (`apps/desktop/src/logic/close.ts`) で、
//! 終えるのは、終える依頼 ([`Request::Quit`]) が通ったときだけ ([`ends_the_app`])。CLI の `aoto --live quit` も同じ依頼。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod audio_control;
mod audio_devices;
mod audio_input;
#[cfg(test)]
mod audio_tests;
mod closing;
mod consent;
mod deck;
#[cfg(test)]
mod deck_tests;
#[cfg(test)]
mod job_tests;
mod jobs;
mod journalist;
#[cfg(test)]
mod journalist_tests;
mod live;
mod midi;
mod midi_devices;
#[cfg(test)]
mod midi_tests;
mod performing;
mod preferences;
#[cfg(test)]
mod preview_tests;
mod previews;
mod recorder;
#[cfg(test)]
mod recorder_tests;
mod scroll;
#[cfg(test)]
mod scroll_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use aoto_app::{App, LibraryHome, ProtectionWatch, SoundHome, Withheld};
use aoto_core::Session;
use aoto_ipc::{
    AudioStatus, ExternalChange, JobChange, Meters, Numbered, Numbers, Opened, PlayheadChange,
    Protection, ReadAnswer, Recording, RecordingChange, Refusal, Request, RequestClass, TakeResult,
    View, Windowed,
};
use audio_control::Controller;
use preferences::Preferences;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{Emitter, Manager, RunEvent};

/// 待ちの計画を送り、戻ってきた計画を解放し、音声の流れの知らせを読む間隔。次の依頼を待たずに片づけ、
/// デバイスがいなくなったことなどに、依頼がなくても気づくためのもの。
const TICK_INTERVAL: Duration = Duration::from_millis(50);

struct AppState {
    app: Mutex<Held>,
    /// 音声の流れの持ち主。`App` の中の口 (`audio_control::Port`) と、刻みが分け合う。
    /// 取る順番は、いつも `app` が先 (`App::execute` が、`app` を持ったままここを取るため)。
    audio: Arc<Mutex<Controller>>,
    /// MIDI の入力の持ち主。取る順番は `app` が先で、`audio` とは同時に持たない。
    midi: Arc<Mutex<midi::Controller>>,
    /// 割り当てたつまみ・パッドに届いたものと、それを当てる側 ([`deck`])。
    deck: Arc<deck::Deck>,
    hand: deck::Hand,
    /// 設定ファイルに書いているあいだ持つ錠。書く順番を決めるだけのもの (`app` も `audio` も、持ったまま書かない)。
    saving: Mutex<()>,
    /// 進んでいる仕事を、どこからの、どの依頼が始めたか。`app` を持ったまま書くので、仕事が終わるより先に入っている。
    started: Mutex<Vec<jobs::Started>>,
    /// 画面に渡したクリップの中身の覚え。画面に渡すもの (答えも、知らせも) は、どれもここを通る。取る順番は、いつも `app` が先。
    opened: Mutex<Opened>,
    /// 画面が、録っている演奏の全体を頼んだか。
    wanted: performing::Wanted,
}

/// `app` の錠の中にあるもの: アプリと、そこから取り出した表示に番号を付ける側。番号は、錠を持っている者だけが、取り出した順に付けられる。
struct Held {
    app: App,
    numbers: Numbers,
}

impl Held {
    /// 依頼を実行する。答えは、`app` の錠を放してから取り出す ([`Withheld::wait`])。
    fn run<'r>(
        &mut self,
        order: impl Into<aoto_app::Order<'r>>,
    ) -> Withheld<Result<Numbered, aoto_app::Error>> {
        let numbers = &mut self.numbers;
        let view = self.app.execute_apart(order);
        view.map(|view| Ok(numbers.number(view?)))
    }

    /// 依頼の答えではなく、ひとりでに変わったことの知らせ (割り当てたつまみ、書いた線) に、変わった順に番号を付ける。
    /// 取り出す ([`Withheld::as_news`]) のは、`app` の錠を放してから。
    fn number(
        &mut self,
        told: Vec<(Withheld<View>, Request)>,
    ) -> Vec<(Withheld<Numbered>, Request)> {
        let numbered = told.into_iter();
        numbered
            .map(|(view, request)| (view.map(|view| self.numbers.number(view)), request))
            .collect()
    }
}

impl std::ops::Deref for Held {
    type Target = App;

    fn deref(&self) -> &App {
        &self.app
    }
}

impl std::ops::DerefMut for Held {
    fn deref_mut(&mut self) -> &mut App {
        &mut self.app
    }
}

impl AppState {
    /// `session` を開いた状態から始める。音声スレッドへ渡すのは、ここで `App` につなぐ `audio` の 1 か所だけ:
    /// 変更が通るたびに、世代・プロジェクト・再生の状態を 1 つの計画にまとめて送る。音声の依頼も、同じ口へ届く。
    /// 流れは、まだ開かない ([`AppState::launch_audio`])。
    ///
    /// `recovery` は、保存していない編集を書き留めるフォルダ (`App::with_recovery`)。決められなかったのなら、その理由:
    /// 書き留めずに動き、どの答えにも、その理由つきで「書き留めていない」と出る (`View.protection`)。
    fn starting_from(session: Session, audio: Controller, recovery: Result<&Path, &str>) -> Self {
        let deck = Arc::<deck::Deck>::default();
        let midi = midi::Controller::new(audio.hub(), Arc::clone(&deck), audio.midi().clone());
        let midi = Arc::new(Mutex::new(midi));
        let audio = Arc::new(Mutex::new(audio));
        let port = audio_control::Port {
            audio: Arc::clone(&audio),
            midi: Arc::clone(&midi),
            deck: Arc::clone(&deck),
        };
        Self {
            app: Mutex::new(Held {
                app: App::with_sound_and_recovery(session, port, recovery),
                numbers: Numbers::default(),
            }),
            audio,
            midi,
            deck,
            hand: deck::Hand::default(),
            saving: Mutex::new(()),
            started: Mutex::new(Vec::new()),
            opened: Mutex::default(),
            wanted: performing::Wanted::default(),
        }
    }

    fn app(&self) -> MutexGuard<'_, Held> {
        // 他スレッドの panic で poison されても、状態自体は 1 操作単位で一貫している。
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`AppState::app`] と同じ。ただし、待つのは `limit` まで (アプリが終わる途中に使う)。
    fn app_within(&self, limit: Duration) -> Option<MutexGuard<'_, Held>> {
        let started = Instant::now();
        loop {
            match self.app.try_lock() {
                Ok(app) => return Some(app),
                Err(TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
                Err(TryLockError::WouldBlock) if started.elapsed() >= limit => return None,
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    /// 音声の流れを開いて、いまの文書を鳴らす。開けなくても、アプリは音なしで動き続ける (状態に理由が残る)。
    fn launch_audio(&self) {
        let app = self.app();
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .launch(app.document());
    }

    fn audio(&self) -> MutexGuard<'_, Controller> {
        self.audio.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn midi(&self) -> MutexGuard<'_, midi::Controller> {
        self.midi.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// まだ書いていない音声と MIDI の設定があれば、設定ファイルに書く。返すのは、書こうとしたか。
    ///
    /// ディスクまで届くのを待つ (`fsync`) あいだ、`app` の錠も `audio` の錠も持たない: 編集も、音声の刻みも止めない。
    /// `saving` を持ったまま、いちばん新しい設定を取り出して書くので、続けて変えても、最後に書かれるのは最後の設定。
    fn save_preferences(&self) -> bool {
        let _saving = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((preferences, settings)) = self.audio().take_unsaved() else {
            return false;
        };
        let result = preferences.save(&settings);
        self.audio().saved(&result);
        true
    }

    /// いま出ている音の大きさ。いまは分からなければ `None` ([`Controller::meters`])。
    fn meters(&self) -> Option<Meters> {
        let app = self.app();
        self.audio().meters(app.document()).ok()
    }

    /// つまみの動きを書いているところを進める ([`App::tend_writing`])。返すのは、画面に知らせるもの: 書いたものと、書かなかった理由。
    fn tend_writing(&self) -> (Vec<(Numbered, Request)>, Option<PlayheadChange>) {
        let mut app = self.app();
        let written = app.tend_writing();
        let (written, refused) = (app.number(written), app.writing_refused());
        drop(app);
        let written = written.into_iter();
        let written = written.map(|(view, request)| (view.as_news(), request));
        (written.collect(), refused)
    }

    /// 音声の片づけの刻みを 1 度 ([`Controller::tick`])。位置に関わる変更が当たっていたら (か、流れが止まったら)、
    /// 画面に知らせる位置を返す (変更 1 つにつき 1 度)。
    fn tick_audio(&self) -> Option<PlayheadChange> {
        let app = self.app();
        let moved = {
            let mut audio = self.audio();
            audio.tick(app.document());
            audio.take_correction()
        };
        moved.then(|| app.playhead())
    }
}

/// 設定ファイルの場所。`AOTO_PREFERENCES` があれば、そのファイル。なければ、利用者の設定フォルダの `preferences.json`。
fn preferences_at(config_dir: Option<PathBuf>) -> Preferences {
    std::env::var_os("AOTO_PREFERENCES")
        .map(PathBuf::from)
        .or_else(|| config_dir.map(|dir| dir.join("preferences.json")))
        .map_or_else(Preferences::nowhere, Preferences::at)
}

/// 復旧用の記録に足した編集を、ディスクへ書き出す間隔。編集が続かないあいだに電源が切れても、
/// 失われるのは、この時間ぶんまで (編集が続くあいだは、`aoto_app::SYNC_EVERY` 個ごとにも書き出す)。
const JOURNAL_FLUSH_INTERVAL: Duration = Duration::from_secs(2);

/// 復旧用の記録を置くフォルダ: アプリの状態を置く場所の下 (プロジェクトファイルの隣ではない)。
/// `AOTO_RECOVERY` (aoto の記録だけを置くフォルダ) で上書きできる。決められなければ、その理由。
fn recovery_dir() -> Result<PathBuf, String> {
    recovery_dir_from(std::env::var_os("AOTO_RECOVERY"), std::env::var_os("HOME"))
}

fn recovery_dir_from(chosen: Option<OsString>, home: Option<OsString>) -> Result<PathBuf, String> {
    let absolute = |name: &str, value: OsString| {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            Ok(path)
        } else {
            Err(format!(
                "{name} is \"{}\", which is not an absolute path",
                path.display()
            ))
        }
    };
    match (chosen, home) {
        (Some(chosen), _) => absolute("AOTO_RECOVERY", chosen),
        (None, Some(home)) => Ok(absolute("HOME", home)?
            .join("Library/Application Support/dev.aoto.app/recovery")),
        (None, None) => Err(
            "HOME is not set, so there is no place for the recovery folder (set AOTO_RECOVERY to choose one)"
                .to_owned(),
        ),
    }
}

/// 復旧用の記録を、決まった間隔でディスクへ書き出し続ける。守りの状態が変わったら、そのたびに 1 度だけ、画面と標準エラーに
/// 知らせる (依頼への答えには、いつも状態が出ている: `View.protection`。これは、依頼なしで変わったときのためのもの)。
fn keep_the_journal_flushed(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut watch = ProtectionWatch::START;
        let began = Instant::now();
        loop {
            // 書いた下書きも、すぐあとの書き出しで、ディスクに届く。
            (handle.state::<AppState>()).draft_the_performance(began.elapsed());
            let changed = watch.flush(&mut handle.state::<AppState>().app());
            if let Some(change) = changed {
                match &change.protection {
                    Protection::Protected => {
                        report(format_args!("unsaved work is journalled again"));
                    }
                    Protection::Degraded { reason } | Protection::Off { reason } => report(
                        format_args!("unsaved work is not being journalled: {reason}"),
                    ),
                }
                if let Err(e) = handle.emit("protection_changed", change) {
                    report(format_args!("could not notify the window: {e}"));
                }
            }
            std::thread::sleep(JOURNAL_FLUSH_INTERVAL);
        }
    });
}

/// GUI からも CLI からも、すべての操作は必ずここを通る。
///
/// 音声の設定が変わっていたら、`app` の錠を放したあとで設定ファイルに書き、答えの音声の状態を、書いたあとのものにする
/// (書けなかったら、その注意が入る)。
fn handle(
    state: &AppState,
    request: &Request,
    from: jobs::From,
) -> Result<Numbered, aoto_app::Error> {
    let mut view = {
        let mut app = state.app();
        // 止める・頭出しする前に届いていた動きは、その前のもの。
        let (after, applied) = state.play_before(&mut app, request).unzip();
        let view = app.run(after.as_ref().unwrap_or(request)).map(|view| {
            if let Ok(view) = &view {
                state.job_started(view, request, from);
            }
            view
        });
        drop(app);
        applied.map(deck::Applied::told);
        view.wait()?
    };
    if matches!(request, Request::MidiSend { .. }) {
        // 流したものが割り当てを動かすなら、答える前に当てる: 続けて `show` すれば、もう動いている。
        state.play_deck();
    }
    if let Some(report) = view.audio_mut() {
        if state.save_preferences() {
            report.status = state.audio().status();
        }
    }
    Ok(view)
}

impl AppState {
    fn opened(&self) -> MutexGuard<'_, Opened> {
        self.opened.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 画面に渡す表示 ([`Opened::show`])。
    fn for_window(&self, view: Numbered) -> Windowed {
        self.opened().show(view)
    }
}

/// メニューの「Quit aoto」(⌘Q) の ID。
const QUIT_MENU: &str = "quit";

/// 通った依頼が、アプリを終えるものか。終えるのは、終える依頼 ([`Request::Quit`]) が通ったときだけ:
/// 保存していない変更があるのに、捨てると書いていない依頼は、`App::execute` が断っている。
fn ends_the_app<T, E>(request: &Request, result: &Result<T, E>) -> bool {
    matches!(request, Request::Quit { .. }) && result.is_ok()
}

/// アプリのメニュー。Tauri の既定のメニューと同じ並びで、Quit だけが違う: 既定の Quit は、何も尋ねずにプロセスを
/// 終える (窓を閉じる知らせも来ない) ので、自前の項目にして、赤いボタンと同じ道 ([`closing::ask_to_close`]) を通す。
fn menu(handle: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let quit = MenuItemBuilder::with_id(QUIT_MENU, "Quit aoto")
        .accelerator("CmdOrCtrl+Q")
        .build(handle)?;
    let app = SubmenuBuilder::new(handle, "aoto")
        .about(None)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(handle, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let view = SubmenuBuilder::new(handle, "View").fullscreen().build()?;
    let window = SubmenuBuilder::new(handle, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;
    MenuBuilder::new(handle)
        .items(&[&app, &edit, &view, &window])
        .build()
}

/// 画面への答え。通らなかった理由は、CLI への応答と同じ種類つきの断り (`{"kind":"stale","message":"…"}`) にする。
/// 画面は、種類で反応を選ぶ (前提が違っていたら読み直す。文面は読まない)。
fn answer(state: &AppState, request: &Request) -> Result<Numbered, Refusal> {
    handle(state, request, jobs::From::Window).map_err(|error| aoto_app::refusal(&error))
}

/// 画面への答え。波形の絵には、表示の全体を付けない。
#[derive(serde::Serialize)]
#[serde(untagged)]
enum Given {
    View(Box<Windowed>),
    Read(Box<ReadAnswer>),
}

/// 画面からの依頼。`request` は CLI が送るものと同じ形。
#[tauri::command]
fn execute(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    request: Request,
) -> Result<Given, Refusal> {
    let result = give(&state, &request);
    if ends_the_app(&request, &result) {
        closing::end_the_process(&app);
    }
    result
}

/// 画面からの依頼を実行する。画面がクリップを読んだら、画面はそれを開いている: 次に読むまで、それが変わったら、答えにも知らせにも
/// 新しい中身を付ける。
fn give(state: &AppState, request: &Request) -> Result<Given, Refusal> {
    let view = answer(state, request)?;
    Ok(match request {
        Request::SampleOutline { .. } => Given::Read(Box::new(ReadAnswer::from(view.into_view()))),
        Request::ClipDetail { .. } | Request::LineDetail { .. } => {
            Given::View(Box::new(state.opened().read(view)))
        }
        // 持っていない曲があれば、画面はこれで読み直す: いつもすべてを付ける。
        Request::Show => Given::View(Box::new(state.opened().read_all(view))),
        _ => Given::View(Box::new(state.for_window(view))),
    })
}

/// CLI からの依頼を実行して、応答と、通ったあとの表示を返す。
///
/// 終える依頼が通ったら、応答を接続に書き終えてから `end` を 1 度呼ぶ (渡すのは、最後まで書けたか)。読まない相手を
/// 待つのは `aoto_ipc::Limits::write_timeout` (2 秒) まで: そのときも終える (終えてよいことは、もう決まっている)。
/// CLI は、途中で切れた応答を応答として扱わず、「結果は分からない」と言う (`aoto_ipc::call`)。
fn reply_to_cli(
    state: &AppState,
    request: &Request,
    end: impl FnOnce(bool) + Send + 'static,
) -> (aoto_ipc::Reply, Option<Numbered>) {
    let result = handle(state, request, jobs::From::Cli);
    let reply = aoto_ipc::Reply::new(aoto_app::answer(result.as_deref()));
    if ends_the_app(request, &result) {
        (reply.then(end), None)
    } else {
        (reply, result.ok())
    }
}

/// 返ってきた `Server` を持っているあいだ、待ち受けが続く。
fn serve_cli(handle_: tauri::AppHandle) -> Option<aoto_ipc::Server> {
    let path = aoto_ipc::socket_path();
    let result = aoto_ipc::serve(&path, move |request: Request| {
        let app = handle_.clone();
        let (reply, view) = reply_to_cli(&handle_.state::<AppState>(), &request, move |complete| {
            if !complete {
                report(format_args!(
                    "the command line did not read the whole answer to its quit request"
                ));
            }
            closing::end_the_process(&app);
        });
        if let Some(view) = view {
            notify_window(&handle_, view, request);
        }
        reply
    });
    match result {
        Ok(server) => Some(server),
        Err(e) => {
            report(format_args!("cli connection disabled: {e}"));
            None
        }
    }
}

/// CLI から来た依頼で変わったことを、画面に知らせる。読むだけの依頼と、仕事を始めただけの依頼は知らせない
/// (仕事の結果は、終わったときに知らせる: [`jobs`])。
fn notify_window(handle: &tauri::AppHandle, view: Numbered, request: Request) {
    if view.started.is_some() {
        return;
    }
    match request.class() {
        // 音声の設定が変わったことは、`audio_changed` で届く (状態が変わるたびに。画面の外からでも、ひとりでにでも)。
        // ライブラリは文書の外で、画面にはまだ出ない。
        RequestClass::Read
        | RequestClass::Check
        | RequestClass::Settings
        | RequestClass::Library => {}
        RequestClass::Command(_) | RequestClass::Document => {
            let view = handle.state::<AppState>().for_window(view);
            let change = ExternalChange { view, request };
            if let Err(e) = handle.emit("external_change", change) {
                report(format_args!("could not notify the window: {e}"));
            }
        }
    }
}

/// 画面に出せない不具合を標準エラーに書く (ターミナルから起動したときに見える)。
fn report(message: std::fmt::Arguments<'_>) {
    // 標準エラーが閉じていても、アプリは動かし続ける。
    let _ = writeln!(std::io::stderr(), "{message}");
}

/// 音声の状態が変わるたびに、画面に知らせる。
fn notify_audio(handle: &tauri::AppHandle, status: &AudioStatus) {
    if let Err(e) = handle.emit("audio_changed", status) {
        report(format_args!("could not notify the window: {e}"));
    }
}

/// 録音が変わっていれば、知らせる。ほかの編集で通し番号だけが進んでも、知らせない。
fn tell_recording<E>(
    feed: &mut jobs::Feed<(Option<Recording>, Option<Box<TakeResult>>)>,
    now: RecordingChange,
    send: impl FnOnce(RecordingChange) -> Result<(), E>,
) -> Result<(), E> {
    let RecordingChange {
        document,
        sequence,
        recording,
        take,
    } = now;
    let running = recording.is_some();
    feed.tell((recording, take), running, |(recording, take)| {
        send(RecordingChange {
            document,
            sequence,
            recording,
            take,
        })
    })
}

/// 刻みのスレッドを起こす。アプリが終わるまで、[`TICK_INTERVAL`] ごとに [`AppState::tick_audio`] を呼ぶ。
fn keep_ticking(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut feed = jobs::Feed::default();
        let mut recordings = jobs::Feed::default();
        let began = Instant::now();
        loop {
            std::thread::sleep(TICK_INTERVAL);
            let now = {
                let state = handle.state::<AppState>();
                let app = state.app();
                JobChange {
                    job: app.job(),
                    scan: app.scan(),
                    read: app.read(),
                    export: app.export(),
                }
            };
            let running = [&now.job, &now.scan, &now.read, &now.export]
                .into_iter()
                .any(Option::is_some);
            if let Err(e) = feed.tell(now, running, |now| handle.emit(jobs::JOB_CHANGED, now)) {
                report(format_args!("could not notify the window: {e}"));
            }
            let now = handle.state::<AppState>().app().recording();
            if let Err(e) = tell_recording(&mut recordings, now, |change| {
                handle.emit(jobs::RECORDING_CHANGED, change)
            }) {
                report(format_args!("could not notify the window: {e}"));
            }
            for told in handle.state::<AppState>().tend_lanes(began.elapsed()) {
                jobs::tell(&handle, told);
            }
            let told = handle.state::<AppState>().tend_performance();
            if let Some(Err(e)) =
                (told.change).map(|now| handle.emit(performing::PERFORMANCE_CHANGED, now))
            {
                report(format_args!("could not notify the window: {e}"));
            }
            if let Some((view, request)) = told.view {
                notify_window(&handle, view, request);
            }
            let (written, refused) = handle.state::<AppState>().tend_writing();
            for (view, request) in written {
                notify_window(&handle, view, request);
            }
            let moved = handle.state::<AppState>().tick_audio();
            for change in refused.into_iter().chain(moved) {
                if let Err(e) = handle.emit("playhead_moved", change) {
                    report(format_args!("could not notify the window: {e}"));
                }
            }
        }
    });
}

/// MIDI の入力に届いたものを、画面に知らせる間隔と、つなぎ・抜きを調べる間隔 (その何回に 1 回か)。
const MIDI_INTERVAL: Duration = Duration::from_millis(100);
const MIDI_REFRESH_EVERY: u32 = 10;

/// MIDI の入力のつなぎ・抜きに応じ、状態が変わるたびに、画面に知らせる。弾いた音は、ここを通らない。
fn keep_listening(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        for turn in (0..MIDI_REFRESH_EVERY).cycle() {
            std::thread::sleep(MIDI_INTERVAL);
            let changed = {
                let state = handle.state::<AppState>();
                let mut midi = state.midi();
                if turn == 0 {
                    midi.refresh();
                }
                midi.changed()
            };
            if let Some(Err(e)) = changed.map(|status| handle.emit("midi_changed", status)) {
                report(format_args!("could not notify the window: {e}"));
            }
        }
    });
}

/// 画面のメーターに、音の大きさを送る間隔 (1 秒に 20 回)。エンジンは少なくとも直近 0.4 秒のピークを出し続けるので、
/// この間隔で、1 サンプルのピークも見落とさない。
const METER_INTERVAL: Duration = Duration::from_millis(50);

/// 画面に最後に送ったメーター。変わったときにだけ送るためのもの (止まっているあいだは、何も流れない)。
#[derive(Default)]
struct MeterFeed {
    sent: Option<Meters>,
}

impl MeterFeed {
    /// いま送る値。窓が見えていなければ読まず、見えるようになったら、変わっていなくても 1 度送る。
    /// 読めなかったら (`None`) 何も送らない: 画面は、前の値のまま。
    fn next(&mut self, visible: bool, read: impl FnOnce() -> Option<Meters>) -> Option<Meters> {
        if !visible {
            self.sent = None;
            return None;
        }
        let now = read()?;
        if self.sent.as_ref() == Some(&now) {
            return None;
        }
        self.sent = Some(now.clone());
        Some(now)
    }
}

/// 窓が見えているあいだ、メーターの値を画面に送り続ける。値は CLI の `aoto --live meters` ([`Request::Meters`]) と同じ。
/// 読むだけで、文書も通し番号も音も変えない。プロジェクトは運ばない (1 秒に 20 回、曲ぜんぶを JSON にしない)。
fn keep_metering(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut feed = MeterFeed::default();
        loop {
            std::thread::sleep(METER_INTERVAL);
            let visible = handle.get_webview_window("main").is_some_and(|window| {
                window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false)
            });
            let now = feed.next(visible, || handle.state::<AppState>().meters());
            if let Some(Err(e)) = now.map(|meters| handle.emit("meters", meters)) {
                report(format_args!("could not notify the window: {e}"));
            }
        }
    });
}

fn main() -> ExitCode {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(closing::Closing::default())
        .menu(menu)
        .on_menu_event(|handle, event| {
            if event.id() == QUIT_MENU {
                closing::ask_to_close(handle);
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                closing::ask_to_close(window.app_handle());
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            // 文書を開いてから、設定ファイルの設定でデバイスを開く。開けたときに、いまの文書の計画を、開いたレートで作る。
            let started = Instant::now();
            let mut audio = Controller::new(
                audio_devices::Cpal::default(),
                preferences_at(app.path().app_config_dir().ok()),
                move || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            );
            audio.on_change({
                let handle = handle.clone();
                move |status| notify_audio(&handle, status)
            });
            let recovery = recovery_dir();
            let state = AppState::starting_from(
                Session::demo(),
                audio,
                recovery.as_deref().map_err(String::as_str),
            );
            let (state, works) = state.with_jobs();
            let (state, writings) = state.with_journalist();
            let (state, loads) = state.with_loads();
            let (state, scribings) = state.with_recorder();
            // CLI と同じ決め方: 画面から保存したプリセットは、`aoto preset-list` にも出る。
            let state = state.with_library(LibraryHome::from_env(
                std::env::var_os("AOTO_LIBRARY"),
                std::env::var_os("HOME"),
            ));
            let (state, scans) = state.with_sounds(SoundHome::from_env(
                std::env::var_os("AOTO_SOUNDS"),
                std::env::var_os("HOME"),
            ));
            let (state, reads) = state.with_reads();
            let (state, searches) = state.with_searches();
            let (state, exports) = state.with_exports();
            let rung = state.audio().previews().0.connect();
            previews::keep_previewing(Arc::clone(&state.audio), rung);
            state.launch_audio();
            // メインスレッドで: つなぎ・抜きは、ここの実行ループに届く ([`midi_devices::CoreMidi`])。
            let inputs = midi_devices::CoreMidi::new();
            state
                .midi()
                .connect(inputs.map(|inputs| Box::new(inputs) as Box<dyn midi::Backend>));
            app.manage(state);
            jobs::keep_working(handle.clone(), works);
            journalist::keep_journalling(handle.clone(), writings);
            jobs::keep_scanning(handle.clone(), scans);
            jobs::keep_reading(handle.clone(), reads);
            jobs::keep_searching(handle.clone(), searches);
            jobs::keep_exporting(handle.clone(), exports);
            jobs::keep_loading(handle.clone(), loads);
            recorder::keep_recording(handle.clone(), scribings);
            closing::listen(&handle);
            performing::listen(&handle);
            keep_the_journal_flushed(handle.clone());
            keep_metering(handle.clone());
            keep_listening(handle.clone());
            deck::keep_playing(handle.clone());
            keep_ticking(handle);
            // アプリが終わるまで待ち受ける。
            app.manage(serve_cli(app.handle().clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![execute])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => {
            app.run(|handle, event| {
                // どの道から終わるときも、最後にここを通る (Dock の「終了」・ログアウトも)。
                if let (RunEvent::Exit, Some(state)) = (event, handle.try_state::<AppState>()) {
                    closing::leave(&state);
                }
            });
            ExitCode::SUCCESS
        }
        Err(e) => {
            report(format_args!("failed to run aoto: {e}"));
            ExitCode::FAILURE
        }
    }
}
