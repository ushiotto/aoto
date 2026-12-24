//! デスクトップアプリ。フロントエンドが状態を変える入口は `dispatch` だけ。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;

use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard};

use aoto_core::{Command, Project, Session};
use aoto_file::Document;
use aoto_ipc::{Failure, Request, Response};
use arc_swap::ArcSwap;
use tauri::{Emitter, Manager};

struct AppState {
    document: Mutex<Document>,
    /// 音声スレッドが読む最新のプロジェクト。変更のたびに差し替える。
    live: Arc<ArcSwap<Project>>,
}

impl AppState {
    fn document(&self) -> MutexGuard<'_, Document> {
        // 他スレッドの panic で poison されても、状態自体は 1 操作単位で一貫している。
        self.document
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// 画面が描くのに必要なものすべて。
#[derive(Clone, serde::Serialize)]
struct View {
    project: Project,
    /// 開いているファイル。まだ保存していなければ null。
    path: Option<String>,
    /// 保存していない変更があるか。
    dirty: bool,
}

impl View {
    fn of(document: &Document) -> Self {
        Self {
            project: document.session.project().clone(),
            path: document
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            dirty: document.dirty,
        }
    }
}

/// GUI からも CLI からも、すべての操作は必ずここを通る。
fn handle(state: &AppState, request: &Request) -> Result<View, String> {
    let mut document = state.document();
    match request {
        Request::Show => return Ok(View::of(&document)),
        Request::Dispatch { command } => document.dispatch(command).map_err(|e| e.to_string())?,
        Request::New => document.reset(),
        Request::Open { path } => document.open(path).map_err(|e| e.to_string())?,
        Request::Save { path } => document.save(path.as_deref()).map_err(|e| e.to_string())?,
    }
    if !matches!(request, Request::Save { .. }) {
        state
            .live
            .store(Arc::new(document.session.project().clone()));
    }
    Ok(View::of(&document))
}

#[tauri::command]
fn get_view(state: tauri::State<'_, AppState>) -> View {
    View::of(&state.document())
}

#[tauri::command]
fn dispatch(state: tauri::State<'_, AppState>, command: Command) -> Result<View, String> {
    handle(&state, &Request::Dispatch { command })
}

/// 新規・開く・保存。`request` は CLI が送るものと同じ形。
#[tauri::command]
fn file(state: tauri::State<'_, AppState>, request: Request) -> Result<View, String> {
    match request {
        Request::New | Request::Open { .. } | Request::Save { .. } => handle(&state, &request),
        Request::Show | Request::Dispatch { .. } => Err("not a file request".to_owned()),
    }
}

/// CLI など、画面の外から来た操作をフロントエンドに知らせるイベント。
#[derive(Clone, serde::Serialize)]
struct ExternalChange {
    view: View,
    request: Request,
}

/// 返ってきた `Server` を持っているあいだ、待ち受けが続く。
fn serve_cli(handle_: tauri::AppHandle) -> Option<aoto_ipc::Server> {
    let path = aoto_ipc::socket_path();
    let result = aoto_ipc::serve(&path, move |request| {
        let state = handle_.state::<AppState>();
        match handle(&state, &request) {
            Ok(view) => {
                let project = view.project.clone();
                if request != Request::Show {
                    let change = ExternalChange { view, request };
                    if let Err(e) = handle_.emit("external_change", change) {
                        report(format_args!("could not notify the window: {e}"));
                    }
                }
                Response::Ok(project)
            }
            Err(message) => Response::Error(Failure::Rejected { message }),
        }
    });
    match result {
        Ok(server) => Some(server),
        Err(e) => {
            report(format_args!("cli connection disabled: {e}"));
            None
        }
    }
}

/// 画面に出せない不具合を標準エラーに書く (ターミナルから起動したときに見える)。
fn report(message: std::fmt::Arguments<'_>) {
    // 標準エラーが閉じていても、アプリは動かし続ける。
    let _ = writeln!(std::io::stderr(), "{message}");
}

fn main() -> ExitCode {
    let project = Project::demo();
    let live = Arc::new(ArcSwap::from_pointee(project.clone()));
    audio::start(Arc::clone(&live));

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            document: Mutex::new(Document::unsaved(Session::new(project))),
            live,
        })
        .setup(|app| {
            // アプリが終わるまで待ち受ける。
            app.manage(serve_cli(app.handle().clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_view, dispatch, file])
        .run(tauri::generate_context!());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            report(format_args!("failed to run aoto: {e}"));
            ExitCode::FAILURE
        }
    }
}
