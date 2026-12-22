//! デスクトップアプリ。フロントエンドが状態を変える入口は `dispatch` だけ。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;

use std::sync::{Arc, Mutex, MutexGuard};

use aoto_core::{Command, Project, Session};
use arc_swap::ArcSwap;

struct AppState {
    session: Mutex<Session>,
    /// 音声スレッドが読む最新のプロジェクト。dispatch のたびに差し替える。
    live: Arc<ArcSwap<Project>>,
}

impl AppState {
    fn session(&self) -> MutexGuard<'_, Session> {
        // 他スレッドの panic で poison されても、状態自体は dispatch 単位で一貫している。
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[tauri::command]
fn get_project(state: tauri::State<'_, AppState>) -> Project {
    state.session().project.clone()
}

#[tauri::command]
fn dispatch(state: tauri::State<'_, AppState>, command: Command) -> Result<Project, String> {
    let mut session = state.session();
    session.dispatch(&command).map_err(|e| e.to_string())?;
    state.live.store(Arc::new(session.project.clone()));
    Ok(session.project.clone())
}

fn main() {
    let project = Project::demo();
    let live = Arc::new(ArcSwap::from_pointee(project.clone()));
    audio::start(Arc::clone(&live));

    tauri::Builder::default()
        .manage(AppState {
            session: Mutex::new(Session::new(project)),
            live,
        })
        .invoke_handler(tauri::generate_handler![get_project, dispatch])
        .run(tauri::generate_context!())
        .expect("failed to run aoto");
}
