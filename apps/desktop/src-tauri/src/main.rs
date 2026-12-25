//! デスクトップアプリ。フロントエンドからの依頼の入口は `execute` だけ。画面も CLI も `aoto_app::App::execute` に届く。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use aoto_app::App;
use aoto_core::Session;
use aoto_ipc::{ExternalChange, Protection, Refusal, Request, RequestClass, View};
use tauri::{Emitter, Manager};

struct AppState {
    app: Mutex<App>,
}

impl AppState {
    /// `session` を開いた状態から始める。音声スレッドへ渡すのは、ここで `App` につなぐ `feed` の 1 か所だけ:
    /// 変更が通るたびに、世代・プロジェクト・再生の状態を 1 つの計画にまとめて送る。
    ///
    /// `recovery` は、保存していない編集を書き留めるフォルダ (`App::with_recovery`)。決められなかったのなら、その理由:
    /// 書き留めずに動き、どの答えにも、その理由つきで「書き留めていない」と出る (`View.protection`)。
    fn starting_from(
        session: Session,
        mut feed: audio::Feed,
        recovery: Result<&Path, &str>,
    ) -> Self {
        let publish = move |document: &aoto_app::Document| feed.publish(document);
        let app = match recovery {
            Ok(recovery) => App::with_recovery(session, recovery, publish),
            Err(reason) => App::unprotected(session, reason, publish),
        };
        Self {
            app: Mutex::new(app),
        }
    }

    fn app(&self) -> MutexGuard<'_, App> {
        // 他スレッドの panic で poison されても、状態自体は 1 操作単位で一貫している。
        self.app
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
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
fn handle(state: &AppState, request: &Request) -> Result<View, aoto_app::Error> {
    state.app().execute(request)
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
        RequestClass::Read => {}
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

fn main() -> ExitCode {
    // 文書を開いてから、デバイスを開く (待たない)。最初の計画は仮のレートで作り、デバイスのレートが
    // 分かったときに違っていれば、音声用スレッドがいまの文書を送り直させる。
    let (feed, output) = audio::feed();
    let state = AppState::starting_from(
        Session::demo(),
        feed,
        recovery_dir().as_deref().map_err(String::as_str),
    );

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            let handle = app.handle().clone();
            audio::start(output, move || {
                handle.state::<AppState>().app().republish();
            });
            keep_the_journal_flushed(app.handle().clone());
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
