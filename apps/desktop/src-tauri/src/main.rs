//! デスクトップアプリ。フロントエンドからの依頼の入口は `execute` だけ。画面も CLI も `aoto_app::App::execute` に届く。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod audio_control;
mod audio_devices;
#[cfg(test)]
mod audio_tests;
mod preferences;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::App;
use aoto_core::Session;
use aoto_ipc::{
    AudioStatus, ExternalChange, Meters, Protection, Refusal, Request, RequestClass, View,
};
use audio_control::Controller;
use preferences::Preferences;
use tauri::{Emitter, Manager};

/// 待ちの計画を送り、戻ってきた計画を解放し、音声の流れの知らせを読む間隔。次の依頼を待たずに片づけ、
/// デバイスがいなくなったことなどに、依頼がなくても気づくためのもの。
const TICK_INTERVAL: Duration = Duration::from_millis(50);

struct AppState {
    app: Mutex<App>,
    /// 音声の流れの持ち主。`App` の中の口 (`audio_control::Port`) と、刻みが分け合う。
    /// 取る順番は、いつも `app` が先 (`App::execute` が、`app` を持ったままここを取るため)。
    audio: Arc<Mutex<Controller>>,
    /// 設定ファイルに書いているあいだ持つ錠。書く順番を決めるだけのもの (`app` も `audio` も、持ったまま書かない)。
    saving: Mutex<()>,
}

impl AppState {
    /// `session` を開いた状態から始める。音声スレッドへ渡すのは、ここで `App` につなぐ `audio` の 1 か所だけ:
    /// 変更が通るたびに、世代・プロジェクト・再生の状態を 1 つの計画にまとめて送る。音声の依頼も、同じ口へ届く。
    /// 流れは、まだ開かない ([`AppState::launch_audio`])。
    ///
    /// `recovery` は、保存していない編集を書き留めるフォルダ (`App::with_recovery`)。決められなかったのなら、その理由:
    /// 書き留めずに動き、どの答えにも、その理由つきで「書き留めていない」と出る (`View.protection`)。
    fn starting_from(session: Session, audio: Controller, recovery: Result<&Path, &str>) -> Self {
        let audio = Arc::new(Mutex::new(audio));
        let port = audio_control::Port(Arc::clone(&audio));
        Self {
            app: Mutex::new(App::with_sound_and_recovery(session, port, recovery)),
            audio,
            saving: Mutex::new(()),
        }
    }

    fn app(&self) -> MutexGuard<'_, App> {
        // 他スレッドの panic で poison されても、状態自体は 1 操作単位で一貫している。
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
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

    /// まだ書いていない音声の設定があれば、設定ファイルに書く。返すのは、書こうとしたか。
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

    /// 音声の片づけの刻みを 1 度 ([`Controller::tick`])。
    fn tick_audio(&self) {
        let app = self.app();
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tick(app.document());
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

/// 復旧用の記録を、決まった間隔でディスクへ書き出し続ける。守りの状態が変わったら、そのたびに 1 度だけ知らせる
/// (画面と CLI には、どの答えにも状態が出る: `View.protection`)。
fn keep_the_journal_flushed(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut told = Protection::Protected;
        loop {
            let now = {
                let state = handle.state::<AppState>();
                let mut app = state.app();
                app.flush();
                app.protection()
            };
            if now != told {
                match &now {
                    Protection::Protected => {
                        report(format_args!("unsaved work is journalled again"));
                    }
                    Protection::Degraded { reason } | Protection::Off { reason } => report(
                        format_args!("unsaved work is not being journalled: {reason}"),
                    ),
                }
                told = now;
            }
            std::thread::sleep(JOURNAL_FLUSH_INTERVAL);
        }
    });
}

/// GUI からも CLI からも、すべての操作は必ずここを通る。
///
/// 音声の設定が変わっていたら、`app` の錠を放したあとで設定ファイルに書き、答えの音声の状態を、書いたあとのものにする
/// (書けなかったら、その注意が入る)。
fn handle(state: &AppState, request: &Request) -> Result<View, aoto_app::Error> {
    let mut view = state.app().execute(request)?;
    if let Some(report) = &mut view.audio {
        if state.save_preferences() {
            report.status = state.audio().status();
        }
    }
    Ok(view)
}

/// 画面への答え。通らなかった理由は、CLI への応答と同じ種類つきの断り (`{"kind":"stale","message":"…"}`) にする。
/// 画面は、種類で反応を選ぶ (前提が違っていたら読み直す。文面は読まない)。
fn answer(state: &AppState, request: &Request) -> Result<View, Refusal> {
    handle(state, request).map_err(|error| aoto_app::refusal(&error))
}

/// 画面からの依頼。`request` は CLI が送るものと同じ形。
#[tauri::command]
fn execute(state: tauri::State<'_, AppState>, request: Request) -> Result<View, Refusal> {
    answer(&state, &request)
}

/// 返ってきた `Server` を持っているあいだ、待ち受けが続く。
fn serve_cli(handle_: tauri::AppHandle) -> Option<aoto_ipc::Server> {
    let path = aoto_ipc::socket_path();
    let result = aoto_ipc::serve(&path, move |request| {
        let state = handle_.state::<AppState>();
        let result = handle(&state, &request);
        let response = aoto_app::response(&result);
        if let Ok(view) = result {
            notify_window(&handle_, view, request);
        }
        response
    });
    match result {
        Ok(server) => Some(server),
        Err(e) => {
            report(format_args!("cli connection disabled: {e}"));
            None
        }
    }
}

/// CLI から来た依頼で変わったことを、画面に知らせる。読むだけの依頼は知らせない。
fn notify_window(handle: &tauri::AppHandle, view: View, request: Request) {
    match request.class() {
        // 音声の設定が変わったことは、`audio_changed` で届く (状態が変わるたびに。画面の外からでも、ひとりでにでも)。
        RequestClass::Read | RequestClass::Settings => {}
        RequestClass::Command(_) | RequestClass::Document => {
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

/// 刻みのスレッドを起こす。アプリが終わるまで、[`TICK_INTERVAL`] ごとに [`AppState::tick_audio`] を呼ぶ。
fn keep_ticking(handle: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(TICK_INTERVAL);
        handle.state::<AppState>().tick_audio();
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
            state.launch_audio();
            app.manage(state);
            keep_the_journal_flushed(handle.clone());
            keep_metering(handle.clone());
            keep_ticking(handle);
            // アプリが終わるまで待ち受ける。
            app.manage(serve_cli(app.handle().clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![execute])
        .run(tauri::generate_context!());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            report(format_args!("failed to run aoto: {e}"));
            ExitCode::FAILURE
        }
    }
}
