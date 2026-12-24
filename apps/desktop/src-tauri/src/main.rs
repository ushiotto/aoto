//! デスクトップアプリ。フロントエンドからの依頼の入口は `execute` だけ。画面も CLI も `aoto_app::App::execute` に届く。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard};

use aoto_app::{App, Document};
use aoto_core::{Generation, Project, Runtime, Session};
use aoto_ipc::{ExternalChange, Request, RequestClass, View};
use arc_swap::ArcSwap;
use tauri::{Emitter, Manager};

/// 音声スレッドに渡す、ある時点のプロジェクトと再生の状態。
#[derive(Default)]
struct Live {
    /// `project` がどの文書のものか。別のプロジェクトに替わると変わり、エンジンがトラックごとの状態を捨てる。
    generation: Generation,
    project: Project,
    /// 何が鳴っているか。`project` と同じ時点のもの。
    runtime: Runtime,
}

impl Live {
    fn of(document: &Document) -> Self {
        Self {
            generation: document.generation(),
            project: document.session().project().clone(),
            runtime: document.session().runtime().clone(),
        }
    }
}

struct AppState {
    app: Mutex<App>,
    /// 音声スレッドが読む最新のプロジェクト。`app` が、変更のたびに差し替える。
    live: Arc<ArcSwap<Live>>,
}

impl AppState {
    /// `session` を開いた状態から始める。音声スレッドが読むものは、ここで `App` につなぐ 1 か所だけが書く。
    fn starting_from(session: Session) -> Self {
        let live = Arc::new(ArcSwap::from_pointee(Live::default()));
        let app = App::new(session, {
            let live = Arc::clone(&live);
            move |document| live.store(Arc::new(Live::of(document)))
        });
        Self {
            app: Mutex::new(app),
            live,
        }
    }

    fn app(&self) -> MutexGuard<'_, App> {
        // 他スレッドの panic で poison されても、状態自体は 1 操作単位で一貫している。
        self.app
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// GUI からも CLI からも、すべての操作は必ずここを通る。
fn handle(state: &AppState, request: &Request) -> Result<View, aoto_app::Error> {
    state.app().execute(request)
}

/// 画面からの依頼。`request` は CLI が送るものと同じ形。
#[tauri::command]
fn execute(state: tauri::State<'_, AppState>, request: Request) -> Result<View, String> {
    handle(&state, &request).map_err(|error| error.to_string())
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
    let state = AppState::starting_from(Session::demo());
    audio::start(Arc::clone(&state.live));

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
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
