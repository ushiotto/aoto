//! 音声ファイルのフォルダを開くのは、アプリの錠の中か、外か。時計では測らず、開いた回数を数える。
//!
//! 開くところで止まるディスクで、だれが待たされるかは `aoto-harness/tests/hung_open.rs`。

use std::fs::File;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use aoto_app::{App, Load, SAMPLE_BUDGET_BYTES};
use aoto_core::{asset_file_name, AssetSource, Command};
use aoto_file::{Dir, Disk, Files, Identify, Identity, Which};
use aoto_ipc::{Request, SampleStatus};
use aoto_props::Over;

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

/// ふだんの依頼 1 つが、錠を持っているあいだ (`execute_apart` が返るまで) に開く回数。音の数にはよらない。
///
/// **まだ 0 ではない** (#482)。
#[test]
fn an_everyday_request_opens_the_folder_a_fixed_number_of_times_under_the_lock() {
    for (count, readable, opens) in [
        (1, true, 6),
        (1, false, 8),
        (1_000, true, 6),
        (1_000, false, 8),
    ] {
        let workspace = Workspace::new("opens");
        let door = Door::default();
        let (mut app, loads) = song(&workspace, &door, count, readable);
        for request in everyday() {
            let answer = app.execute_apart(&request);
            let named = format!("{count} sounds, readable: {readable}, {request:?}");
            assert_eq!(door.opens(), opens, "{named}");
            drop(answer);
            // 頼まれた見直しを済ませて、次の依頼も、同じところから始める。
            each_load(&loads, |load| {
                app.loaded(load.run());
            });
            door.opens();
        }
    }
}
