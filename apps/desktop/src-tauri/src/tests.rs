//! 依頼 (`Request`) の処理が、ドキュメントと音声スレッドの両方に正しく届くこと。
//! ウィンドウも音声デバイスも使わない。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aoto_core::{Command, Project, Session};
use aoto_file::Document;
use aoto_ipc::Request;
use arc_swap::ArcSwap;

use super::{handle, AppState};

/// 起動直後と同じ状態 (`main` が作るもの)。
fn state() -> AppState {
    let project = Project::demo();
    AppState {
        document: Mutex::new(Document::unsaved(Session::new(project.clone()))),
        live: Arc::new(ArcSwap::from_pointee(project)),
    }
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch { command }
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aoto-desktop-{name}-{}.aoto", std::process::id()))
}

fn playing(project: &Project) -> usize {
    project
        .tracks
        .iter()
        .filter(|track| track.playing.is_some())
        .count()
}

#[test]
fn a_dispatched_command_reaches_the_view_and_the_audio_thread() {
    let state = state();
    let view = handle(&state, &dispatch(Command::SceneLaunch { scene: 3 })).expect("launch");
    assert!(playing(&view.project) > 0);
    assert!(view.dirty);
    assert_eq!(view.path, None);
    // 音声スレッドが読むプロジェクトは、画面に返したものと同じ。
    assert_eq!(**state.live.load(), view.project);
    assert_eq!(handle(&state, &Request::Show).expect("show"), view);
}

#[test]
fn a_refused_command_changes_neither_the_document_nor_the_sound() {
    let state = state();
    let before = handle(&state, &Request::Show).expect("show");
    let error = handle(&state, &dispatch(Command::TrackRemove { track: 99 })).expect_err("refused");
    assert_eq!(error, "track 99 does not exist");
    assert_eq!(handle(&state, &Request::Show).expect("show"), before);
    assert_eq!(**state.live.load(), before.project);
}

#[test]
fn undo_goes_through_the_same_door_and_restores_the_sound() {
    let state = state();
    handle(&state, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("tempo");
    assert_eq!(state.live.load().tempo, 99.0);
    let view = handle(&state, &dispatch(Command::Undo)).expect("undo");
    assert_eq!(view.project, Project::demo());
    assert_eq!(**state.live.load(), Project::demo());
}

#[test]
fn saving_keeps_playing_and_opening_starts_silent() {
    let path = temp("save-open");
    let state = state();
    let launched = handle(&state, &dispatch(Command::SceneLaunch { scene: 3 })).expect("launch");

    let saved = handle(
        &state,
        &Request::Save {
            path: Some(path.clone()),
        },
    )
    .expect("save");
    assert_eq!((saved.path.as_deref(), saved.dirty), (path.to_str(), false));
    // 保存しても、鳴っている音は止まらない。
    assert_eq!(**state.live.load(), launched.project);

    let empty = handle(&state, &Request::New).expect("new");
    assert_eq!((&empty.project, &empty.path), (&Project::default(), &None));
    assert_eq!(**state.live.load(), Project::default());

    let opened = handle(&state, &Request::Open { path: path.clone() }).expect("open");
    let _ = std::fs::remove_file(&path);
    assert_eq!(opened.path.as_deref(), path.to_str());
    assert!(!opened.dirty);
    // 開いた直後は鳴り出さない。音声スレッドにも止まった状態が届く。
    assert_eq!(opened.project.tracks, {
        let mut stopped = launched.project.tracks.clone();
        for track in &mut stopped {
            track.playing = None;
        }
        stopped
    });
    assert_eq!(playing(&state.live.load()), 0);
    assert_eq!(**state.live.load(), opened.project);
}

#[test]
fn a_failed_open_or_save_reports_the_file_and_changes_nothing() {
    let state = state();
    let before = handle(&state, &dispatch(Command::SceneLaunch { scene: 3 })).expect("launch");

    let missing = temp("missing");
    let error = handle(&state, &Request::Open { path: missing }).expect_err("no such file");
    assert!(error.contains("aoto-desktop-missing"), "{error}");
    let error = handle(&state, &Request::Save { path: None }).expect_err("no file yet");
    assert!(error.contains("give a path"), "{error}");

    assert_eq!(handle(&state, &Request::Show).expect("show"), before);
    assert_eq!(**state.live.load(), before.project);
}
