//! デスクトップアプリ。フロントエンドが状態を変える入口は `dispatch` だけ。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Mutex, MutexGuard};

use aoto_core::{Command, Project, Session};

struct AppState(Mutex<Session>);

impl AppState {
    fn session(&self) -> MutexGuard<'_, Session> {
        // 他スレッドの panic で poison されても、状態自体は dispatch 単位で一貫している。
        self.0.lock().unwrap_or_else(|e| e.into_inner())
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
    Ok(session.project.clone())
}

fn main() {
    tauri::Builder::default()
        .manage(AppState(Mutex::new(Session::new(Project::demo()))))
        .invoke_handler(tauri::generate_handler![get_project, dispatch])
        .run(tauri::generate_context!())
        .expect("failed to run aoto");
}
