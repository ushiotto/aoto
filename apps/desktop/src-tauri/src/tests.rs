//! 依頼 (`Request`) の処理が、ドキュメントと音声スレッドの両方に正しく届くこと。
//! ウィンドウも音声デバイスも使わない。

use std::path::PathBuf;

use aoto_core::{Command, Project, Runtime, Session};
use aoto_ipc::{Expected, Request};

use super::{handle, AppState};

/// 起動直後と同じ状態 (`main` が作るもの)。
fn state() -> AppState {
    AppState::starting_from(Session::demo())
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    }
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aoto-desktop-{name}-{}.aoto", std::process::id()))
}

/// 音声スレッドが読んでいるプロジェクトと再生の状態。
fn live(state: &AppState) -> (Project, Runtime) {
    let live = state.live.load();
    (live.project.clone(), live.runtime.clone())
}

#[test]
fn a_dispatched_command_reaches_the_view_and_the_audio_thread() {
    let state = state();
    let view = handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");
    assert_ne!(view.runtime.playing(), []);
    // 起動は文書を変えない。
    assert!(!view.dirty);
    assert_eq!(view.path, None);
    // 音声スレッドが読むプロジェクトと再生の状態は、画面に返したものと同じ。
    assert_eq!(live(&state), (view.project.clone(), view.runtime.clone()));
    assert_eq!(handle(&state, &Request::Show).expect("show"), view);
}

#[test]
fn a_refused_command_changes_neither_the_document_nor_the_sound() {
    let state = state();
    let before = handle(&state, &Request::Show).expect("show");
    let error =
        handle(&state, &dispatch(Command::TrackRemove { track: 99.into() })).expect_err("refused");
    assert_eq!(error.to_string(), "track 99 does not exist");
    assert_eq!(handle(&state, &Request::Show).expect("show"), before);
    assert_eq!(live(&state), (before.project, before.runtime));
}

#[test]
fn undo_goes_through_the_same_door_and_restores_the_sound() {
    let state = state();
    handle(&state, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("tempo");
    assert_eq!(state.live.load().project.tempo, 99.0);
    let view = handle(&state, &dispatch(Command::Undo)).expect("undo");
    assert_eq!(view.project, Project::demo());
    assert_eq!(state.live.load().project, Project::demo());
}

#[test]
fn saving_keeps_playing_and_opening_starts_silent() {
    let path = temp("save-open");
    let state = state();
    let launched =
        handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");

    let saved = handle(
        &state,
        &Request::Save {
            path: Some(path.clone()),
            expected: Expected::NOTHING,
        },
    )
    .expect("save");
    assert_eq!((saved.path.as_deref(), saved.dirty), (path.to_str(), false));
    // 保存しても、鳴っている音は止まらない (同じ文書のまま)。
    assert_ne!(launched.runtime.playing(), []);
    assert_eq!(
        live(&state),
        (launched.project.clone(), launched.runtime.clone())
    );
    let first = state.live.load().generation;
    assert_eq!(first, state.app().document().generation());

    let empty = handle(
        &state,
        &Request::New {
            expected: Expected::NOTHING,
        },
    )
    .expect("new");
    assert_eq!((&empty.project, &empty.path), (&Project::default(), &None));
    assert_eq!(state.live.load().project, Project::default());
    // 別のプロジェクトに替わったことが、音声スレッドにも届く (エンジンがトラックごとの状態を捨てる)。
    let emptied = state.live.load().generation;
    assert_ne!(emptied, first);

    let opened = handle(
        &state,
        &Request::Open {
            path: path.clone(),
            expected: Expected::NOTHING,
        },
    )
    .expect("open");
    let _ = std::fs::remove_file(&path);
    assert_eq!(opened.path.as_deref(), path.to_str());
    assert!(!opened.dirty);
    // 開いた直後は鳴り出さない。音声スレッドにも止まった状態が届く。
    assert_eq!(opened.project, launched.project);
    assert_eq!(opened.runtime, Runtime::default());
    assert_eq!(live(&state), (opened.project, Runtime::default()));
    let reopened = state.live.load().generation;
    assert!(reopened != emptied && reopened != first);
}

#[test]
fn a_failed_open_or_save_reports_the_file_and_changes_nothing() {
    let state = state();
    let before =
        handle(&state, &dispatch(Command::SceneLaunch { scene: 3.into() })).expect("launch");

    let missing = temp("missing");
    let error = handle(
        &state,
        &Request::Open {
            path: missing,
            expected: Expected::NOTHING,
        },
    )
    .expect_err("no such file")
    .to_string();
    assert!(error.contains("aoto-desktop-missing"), "{error}");
    let error = handle(
        &state,
        &Request::Save {
            path: None,
            expected: Expected::NOTHING,
        },
    )
    .expect_err("no file yet")
    .to_string();
    assert!(error.contains("give a path"), "{error}");

    assert_eq!(handle(&state, &Request::Show).expect("show"), before);
    assert_eq!(live(&state), (before.project, before.runtime));
}

/// 画面からアプリへの入口は 1 つ。`src/api.ts` が呼ぶ名前と引数は、`main` が登録した `execute` と同じ。
#[test]
fn the_frontend_has_one_door_and_it_is_the_registered_command() {
    const FIX: &str = "画面からの依頼は、apps/desktop/src/api.ts の execute (invoke<View>(\"execute\", { request })) だけを通します。\
        Tauri のコマンドを足さずに、aoto_ipc::Request に variant を足してください (docs/development.md「操作を足す」)。";
    let api = include_str!("../../src/api.ts");
    let invoked: Vec<&str> = api
        .split("invoke<")
        .skip(1)
        .filter_map(|rest| rest.split('"').nth(1))
        .collect();
    assert_eq!(invoked, ["execute"], "{FIX}");
    assert!(
        api.contains(r#"invoke<View>("execute", { request })"#),
        "{FIX}"
    );
    assert!(
        include_str!("main.rs").contains("tauri::generate_handler![execute]"),
        "{FIX}"
    );
}
