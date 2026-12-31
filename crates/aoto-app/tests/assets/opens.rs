//! 音声ファイルのフォルダを開くのは、アプリの錠の中か、外か。時計では測らず、開いた回数を数える。
//!
//! 開くところで止まるディスクで、だれが待たされるかは `aoto-harness/tests/hung_open.rs`。

use std::fs::File;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use aoto_app::{App, Load, SAMPLE_BUDGET_BYTES};
use aoto_core::{asset_file_name, AssetSource, Command, Session};
use aoto_file::{Dir, Disk, Files, Identify, Identity, Which};
use aoto_ipc::strategies::{aim, any_request};
use aoto_ipc::{AssetStatus, Request, RequestClass, SampleStatus};
use aoto_props::Over;
use proptest::prelude::*;

use crate::studio::*;

/// フォルダを開いた回数を数えるディスク。
#[derive(Clone, Default)]
struct Door(Arc<AtomicUsize>);

impl Door {
    /// 前に尋ねてから、開いた回数。
    fn opens(&self) -> usize {
        self.0.swap(0, Ordering::SeqCst)
    }
}

aoto_props::files!(Door);
impl Over for Door {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Disk.open_folder(which)
    }

    fn sync(&self, _: &File) -> std::io::Result<()> {
        Ok(())
    }

    fn sync_dir(&self, _: &Dir) -> std::io::Result<()> {
        Ok(())
    }
}

/// `n` 番めの音の中身。どれも違う。
fn sound(n: usize) -> Vec<u8> {
    let own = u16::try_from(n).expect("a small number").to_le_bytes();
    aoto_cases::wav(aoto_cases::Shape::MONO, &own.repeat(8))
}

/// 音を `count` 使い、1 つめをサンプラーで鳴らす、保存したプロジェクト。`readable` でなければ、どの音のファイルもない。
/// 読み込みは、もう済んでいる (読めないものは、読めなかったと分かっている)。
fn song(workspace: &Workspace, door: &Door, count: usize, readable: bool) -> (App, Receiver<Load>) {
    let mut app = workspace.app_on(door.clone());
    run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
    let folder = workspace.at("songs/one.aoto.assets");
    std::fs::create_dir(&folder).expect("the folder");
    let add = (0..count).map(|n| {
        let bytes = sound(n);
        let content = Identity::of(&bytes);
        if readable {
            std::fs::write(folder.join(asset_file_name(&content)), bytes).expect("a sound");
        }
        let source = AssetSource {
            name: format!("{n}.wav"),
            content,
            channels: 1,
            sample_rate: 48_000,
            frames: 8,
        };
        Command::AssetAdd {
            source: Box::new(source),
        }
    });
    let track = Command::TrackAdd {
        name: "T".to_owned(),
    };
    let choose = Command::TrackSetSample {
        track: 1.into(),
        asset: 1.into(),
    };
    let commands = add.chain([track, choose]).collect();
    let batch = Request::Batch {
        commands,
        expected: ANY,
        gesture: None,
    };
    run(&mut app, &batch);
    let (asked, loads) = channel();
    let mut app = app.with_loader(asked, SAMPLE_BUDGET_BYTES);
    each_load(&loads, |load| {
        app.loaded(load.run());
    });
    let state = if readable {
        SampleStatus::Ready
    } else {
        SampleStatus::Missing
    };
    assert_eq!(app.view().samples[0].state, state);
    door.opens();
    (app, loads)
}

/// 編集、停止、見るだけ。
fn everyday() -> [Request; 3] {
    [
        dispatch(Command::TempoSet { bpm: 99.0 }),
        dispatch(Command::TransportStop),
        Request::Show,
    ]
}

/// ふだんの依頼 1 つは、錠を持っているあいだ (`execute_apart` が返るまで)、フォルダを 1 度も開かない。開くのは、答えを取り出すとき。
#[test]
fn an_everyday_request_opens_no_folder_under_the_lock() {
    for (count, readable) in [(1, true), (1, false), (1_000, true), (1_000, false)] {
        let workspace = Workspace::new("opens");
        let door = Door::default();
        let (mut app, loads) = song(&workspace, &door, count, readable);
        for request in everyday() {
            let answer = app.execute_apart(&request);
            let named = format!("{count} sounds, readable: {readable}, {request:?}");
            assert_eq!(door.opens(), 0, "{named}");
            let view = answer.wait().expect("done");
            assert_eq!((view.assets.len(), door.opens()), (count, 3), "{named}");
            each_load(&loads, |load| {
                let loaded = load.run();
                door.opens();
                app.loaded(loaded);
                assert_eq!(door.opens(), 0, "while taking what was loaded: {named}");
            });
            app.flush();
            assert_eq!(door.opens(), 0, "while flushing: {named}");
        }
    }
}

/// 錠の中でフォルダに触ってよい依頼か: 文書を替える・保存する、仕事を始める、クリップの一部を読んで鳴らす。
fn touches_the_disk(request: &Request) -> bool {
    let editing = matches!(
        request,
        Request::Dispatch { .. } | Request::Batch { .. } | Request::Touch { .. }
    );
    // 始まりでは、何も開かない。確定は、ここでは試さない。
    let surveying = matches!(request, Request::AssetUnused | Request::AssetPurge { .. });
    let class = request.class();
    let reading = class == RequestClass::Read;
    let sound = class == RequestClass::Settings && !matches!(request, Request::ClipHear { .. });
    !(editing || reading || sound || surveying)
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どの編集も、再生も、読むだけの依頼も、同じ。文書がどこへ移ったあとでも。
    #[test]
    fn no_edit_opens_the_folder_under_the_lock(
        requests in prop::collection::vec(any_request(vec!["/nowhere/one.aoto".into()]), 1..12),
        moves in prop::collection::vec(0..4_u8, 12),
    ) {
        let workspace = Workspace::new("opens-any");
        let door = Door::default();
        let (works, _waiting) = channel();
        let (app, loads) = song(&workspace, &door, 2, false);
        let mut app = app.with_worker(works);
        for (request, place) in requests.into_iter().zip(moves) {
            match place {
                0 => drop(app.execute(&Request::New { expected: ANY })),
                1 => drop(app.execute(&open(workspace.at("songs/one.aoto")))),
                _ => {}
            }
            let request = aim(&request, app.document().id());
            door.opens();
            let answer = app.execute_apart(&request);
            if !touches_the_disk(&request) {
                prop_assert_eq!(door.opens(), 0, "under the lock: {:?}", request);
            }
            drop(answer);
            if let Ok(load) = loads.try_recv() {
                let loaded = load.run();
                door.opens();
                app.loaded(loaded);
                prop_assert_eq!(door.opens(), 0, "while taking what was loaded");
            }
        }
    }
}

/// 答えを作ってから見るまでに、保存せずにフォルダの名前だけが変わったら、「ない」と言う: 言うときには、ほんとうにない。戻れば、開き直さなくても、
/// 次の答えで見つかる。
#[test]
fn a_folder_renamed_before_the_look_is_missing_until_it_is_back() {
    let workspace = Workspace::new("renamed-folder");
    let door = Door::default();
    let (mut app, _loads) = song(&workspace, &door, 2, true);
    let (here, away) = (workspace.at("songs/one.aoto.assets"), workspace.at("away"));
    let answer = app.execute_apart(&Request::Show);
    std::fs::rename(&here, &away).expect("away");
    let view = answer.wait().expect("shown");
    assert_eq!(states(&view), [AssetStatus::Missing; 2]);
    assert!(view.asset_help.is_some());
    std::fs::rename(&away, &here).expect("back");
    let view = app.execute_apart(&Request::Show).wait().expect("shown");
    assert_eq!(states(&view), [AssetStatus::Ok; 2]);
}

/// 前の行き先のフォルダを手放すのは、答えを取り出すとき (錠の外)。錠の中では、押さえも外さない。
#[test]
fn the_folder_of_the_document_before_is_let_go_with_the_answer() {
    let workspace = Workspace::new("parting");
    let door = Door::default();
    let (mut app, _loads) = song(&workspace, &door, 1, true);
    let elsewhere = workspace.at("other-recovery");
    let mut other = App::with_recovery(Session::default(), &elsewhere, |_| {});
    run(&mut other, &open(workspace.at("songs/one.aoto")));
    let answer = app.execute_apart(&Request::New { expected: ANY });
    other.execute(&PURGE).expect_err("still held");
    answer.wait().expect("new");
    run(&mut other, &PURGE);
}

/// いまは使っていなくても、やり直せば使う音があるなら、戻ってきたフォルダを、次の答えが押さえる。
#[test]
fn a_folder_that_only_the_history_needs_is_held_again_when_it_is_back() {
    let workspace = Workspace::new("history");
    let door = Door::default();
    let mut app = workspace.app_on(door.clone());
    run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    run(&mut app, &save(None));
    run(&mut app, &dispatch(Command::Undo));
    let (here, away) = (workspace.at("songs/one.aoto.assets"), workspace.at("away"));
    std::fs::rename(&here, &away).expect("away");
    run(&mut app, &Request::Show);
    // 戻ってくるのは、写しから作り直した、別のフォルダ。同じフォルダなら、前の押さえが効いたままで、何も確かめられない。
    std::fs::create_dir(&here).expect("a new one");
    for entry in std::fs::read_dir(&away).expect("away") {
        let from = entry.expect("entry").path();
        if from.is_file() {
            std::fs::copy(&from, here.join(from.file_name().expect("name"))).expect("copied");
        }
    }
    run(&mut app, &Request::Show);
    let elsewhere = workspace.at("other-recovery");
    let mut other = App::with_recovery(Session::default(), &elsewhere, |_| {});
    run(&mut other, &open(workspace.at("songs/one.aoto")));
    let error = other.execute(&PURGE).expect_err("open elsewhere");
    assert!(error.to_string().contains("another aoto"), "{error}");
}
