//! デスクトップアプリ。フロントエンドが状態を変える入口は `dispatch` だけ。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard};

use aoto_core::{Command, Generation, Project, ProjectView, Revision, Runtime, Session};
use aoto_file::Document;
use aoto_ipc::{Answer, ExternalChange, Failure, Request, Response, View};
use arc_swap::ArcSwap;
use tauri::{Emitter, Manager};

/// 音声スレッドに渡す、ある時点のプロジェクトと再生の状態。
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
            project: document.session.project().clone(),
            runtime: document.session.runtime().clone(),
        }
    }
}

struct AppState {
    document: Mutex<Document>,
    /// 音声スレッドが読む最新のプロジェクト。変更のたびに差し替える。
    live: Arc<ArcSwap<Live>>,
}

impl AppState {
    fn document(&self) -> MutexGuard<'_, Document> {
        // 他スレッドの panic で poison されても、状態自体は 1 操作単位で一貫している。
        self.document
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn view_of(document: &Document) -> View {
    View {
        project: document.session.project().clone(),
        revision: document.session.revision(),
        runtime: document.session.runtime().clone(),
        path: document
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
        dirty: document.dirty,
    }
}

/// GUI からも CLI からも、すべての操作は必ずここを通る。
fn handle(state: &AppState, request: &Request) -> Result<View, String> {
    let mut document = state.document();
    match request {
        Request::Show => return Ok(view_of(&document)),
        Request::Dispatch {
            command,
            expected_revision,
        } => document
            .dispatch_expecting(command, *expected_revision)
            .map_err(|e| e.to_string())?,
        Request::New => document.reset(),
        Request::Open { path } => document.open(path).map_err(|e| e.to_string())?,
        Request::Save { path } => document.save(path.as_deref()).map_err(|e| e.to_string())?,
    }
    if !matches!(request, Request::Save { .. }) {
        state.live.store(Arc::new(Live::of(&document)));
    }
    Ok(view_of(&document))
}

#[tauri::command]
fn get_view(state: tauri::State<'_, AppState>) -> View {
    view_of(&state.document())
}

#[tauri::command]
fn dispatch(
    state: tauri::State<'_, AppState>,
    command: Command,
    expected_revision: Option<Revision>,
) -> Result<View, String> {
    let request = Request::Dispatch {
        command,
        expected_revision,
    };
    handle(&state, &request)
}

/// 新規・開く・保存。`request` は CLI が送るものと同じ形。
#[tauri::command]
fn file(state: tauri::State<'_, AppState>, request: Request) -> Result<View, String> {
    match request {
        Request::New | Request::Open { .. } | Request::Save { .. } => handle(&state, &request),
        Request::Show | Request::Dispatch { .. } => Err("not a file request".to_owned()),
    }
}

/// 返ってきた `Server` を持っているあいだ、待ち受けが続く。
fn serve_cli(handle_: tauri::AppHandle) -> Option<aoto_ipc::Server> {
    let path = aoto_ipc::socket_path();
    let result = aoto_ipc::serve(&path, move |request| {
        let state = handle_.state::<AppState>();
        match handle(&state, &request) {
            Ok(view) => {
                let shown = Answer {
                    view: ProjectView {
                        revision: view.revision,
                        project: view.project.clone(),
                        runtime: view.runtime.clone(),
                    },
                    path: view.path.as_deref().map(PathBuf::from),
                };
                if request != Request::Show {
                    let change = ExternalChange { view, request };
                    if let Err(e) = handle_.emit("external_change", change) {
                        report(format_args!("could not notify the window: {e}"));
                    }
                }
                Response::Ok(shown)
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
    let document = Document::unsaved(Session::demo());
    let live = Arc::new(ArcSwap::from_pointee(Live::of(&document)));
    audio::start(Arc::clone(&live));

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            document: Mutex::new(document),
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
