//! デスクトップアプリ。フロントエンドからの依頼の入口は `execute` だけ。画面も CLI も `aoto_app::App::execute` に届く。
//!
//! 窓を閉じる (赤いボタン・⌘W・メニューの Quit = ⌘Q) は、ここでは閉じない: 画面に知らせるだけ ([`closing`])。
//! 閉じてよいか (保存していない変更・送り終えていない操作) を決めるのは画面 (`apps/desktop/src/logic/close.ts`) で、
//! 終えるのは、終える依頼 ([`Request::Quit`]) が通ったときだけ ([`ends_the_app`])。CLI の `aoto --live quit` も同じ依頼。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "スレッドの置き場所の決まりは、テストには求めない (製品のコードは、テストなしのビルドで確かめる)"
    )
)]

mod answers;
#[cfg(test)]
mod answers_tests;
mod audio;
mod audio_control;
mod audio_devices;
mod audio_input;
#[cfg(test)]
mod audio_tests;
mod background;
mod closing;
mod consent;
mod deck;
#[cfg(test)]
mod deck_tests;
mod feeds;
#[cfg(test)]
mod job_tests;
mod jobs;
mod journalist;
#[cfg(test)]
mod journalist_tests;
mod live;
mod long_sounds;
#[cfg(test)]
mod long_sounds_tests;
mod looking;
mod menu;
mod midi;
mod midi_devices;
#[cfg(test)]
mod midi_tests;
#[cfg(test)]
mod moving_tests;
mod performing;
mod places;
mod preferences;
#[cfg(test)]
mod preview_tests;
mod previews;
mod private_file;
mod recorder;
#[cfg(test)]
mod recorder_tests;
mod reopening;
#[cfg(test)]
mod reopening_tests;
#[cfg(test)]
mod saving_tests;
mod scroll;
#[cfg(test)]
mod scroll_tests;
#[cfg(test)]
mod search_tests;
mod seeing;
#[cfg(test)]
mod seeing_tests;
mod silence;
mod state;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::process::ExitCode;
use std::time::Instant;

use aoto_app::{KeyHome, LibraryHome, SoundHome};
use aoto_ipc::{AudioStatus, Refusal, Request, SendTurn};
use tauri::{Emitter, Manager, RunEvent};

use answers::{ends_the_app, give, notify_window, serve_cli, Given};
use audio_control::Controller;
use background::Inbox;
use menu::{menu, QUIT_MENU};
use places::{memory_at, preferences_at, recovery_dir};
use state::AppState;

/// 画面からの依頼。`request` は CLI が送るものと同じ形。答えを待つのは、画面のスレッドではない ([`answers::apart`])。
#[tauri::command]
async fn execute(
    app: tauri::AppHandle,
    request: Request,
    turn: SendTurn,
) -> Result<Given, Refusal> {
    answers::apart(move || {
        let result = give(&app.state::<AppState>(), &request, Some(&turn));
        if ends_the_app(&request, &result) {
            closing::end_the_process(&app);
        }
        result
    })
    .await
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

/// アプリを組み立てる: 文書を開き、音声と MIDI をつなぎ、背景の仕事と CLI の待ち受けを始める。
fn set_up(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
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
    let memory = memory_at(app.path().app_config_dir().ok());
    let start = memory.load();
    let state = AppState::starting_from(
        start.session(),
        audio,
        recovery.as_deref().map_err(String::as_str),
    );
    let (state, reopening) = state.with_memory(memory, start);
    let (state, works) = state.with_jobs();
    let (state, writings) = state.with_journalist();
    let (state, loads) = state.with_loads();
    let (state, scribings) = state.with_recorder();
    // CLI と同じ決め方: 画面から保存したプリセットは、`aoto preset-list` にも出る。
    let state = state.with_library(LibraryHome::from_env(
        std::env::var_os("AOTO_LIBRARY"),
        std::env::var_os("HOME"),
    ));
    let state = state.with_keys(KeyHome::from_env(
        std::env::var_os("AOTO_KEYS"),
        std::env::var_os("HOME"),
    ));
    let (state, scans) = state.with_sounds(SoundHome::from_env(
        std::env::var_os("AOTO_SOUNDS"),
        std::env::var_os("HOME"),
    ));
    let (state, reads) = state.with_reads();
    let (state, searches) = state.with_searches();
    let (state, exports) = state.with_exports();
    let (state, saves) = state.with_saves();
    let rung = state.audio().previews().0.connect();
    state.launch_audio();
    state.seeing.told_to({
        let handle = handle.clone();
        move |seen| answers::tell_sounds_seen(&handle, &seen)
    });
    // メインスレッドで: つなぎ・抜きは、ここの実行ループに届く ([`midi_devices::CoreMidi`])。
    let inputs = midi_devices::CoreMidi::new();
    state
        .midi()
        .connect(inputs.map(|inputs| Box::new(inputs) as Box<dyn midi::Backend>));
    app.manage(state);
    closing::listen(&handle);
    performing::listen(&handle);
    feeds::listen(&handle);
    let inbox = Inbox {
        works,
        writings,
        loads,
        scribings,
        scans,
        reads,
        searches,
        exports,
        saves,
        rung,
        reopening,
    };
    background::start(&handle, inbox)?;
    // アプリが終わるまで待ち受ける。
    app.manage(serve_cli(app.handle().clone()));
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "tauri のマクロが、起動のあいだだけ使うスレッド"
)]
fn context() -> tauri::Context {
    tauri::generate_context!()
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
        .setup(set_up)
        .invoke_handler(tauri::generate_handler![execute])
        .build(context());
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
