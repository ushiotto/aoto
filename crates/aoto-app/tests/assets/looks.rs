//! 音声ファイルを見るのは、アプリの錠を放してから。時計では測らず、見た回数を数える。

use std::ffi::OsStr;
use std::fs::File;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;

use aoto_app::App;
use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace};
use aoto_ipc::strategies::{aim, any_request};
use aoto_ipc::{AssetStatus, Numbers, Opened, Request, View};
use proptest::prelude::*;

use crate::studio::*;

/// ファイルを見た (長さを尋ねた) 回数を数えるディスク。
#[derive(Clone, Default)]
struct Counted(Arc<AtomicUsize>);

impl Counted {
    /// 前に尋ねてから、見た回数。
    fn looks(&self) -> usize {
        self.0.swap(0, Ordering::SeqCst)
    }
}

impl Files for Counted {
    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Disk.length_of(dir, name)
    }
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        Disk.write(file, bytes)
    }
    fn sync(&self, _: &File) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, _: &Dir) -> std::io::Result<()> {
        Ok(())
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

/// 音声ファイルを 3 つ使う、保存したプロジェクト。
fn song(workspace: &Workspace, files: &Counted) -> App {
    let mut app = workspace.app_on(files.clone());
    run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
    for name in ["kick.wav", "hat.wav", "snare.wav"] {
        run(&mut app, &import(workspace.at(name)));
    }
    run(&mut app, &save(None));
    files.looks();
    app
}

fn stored(workspace: &Workspace) -> std::path::PathBuf {
    workspace.at("songs/one.aoto.assets")
}

/// フォルダの中の、どれか 1 つを消す。
fn lose_one(workspace: &Workspace) {
    let files = std::fs::read_dir(stored(workspace)).expect("the folder");
    let mut files = files.map(|file| file.expect("a file").path());
    let wav = files.find(|file| file.extension() == Some(OsStr::new("wav")));
    std::fs::remove_file(wav.expect("a sound")).expect("gone");
}

fn missing(view: &View) -> usize {
    let states = states(view).into_iter();
    states
        .filter(|state| *state == AssetStatus::Missing)
        .count()
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どの依頼も、錠を持っているあいだ (`execute_apart` が返るまで) は 1 つも見ない。取り出すときに、使っている音 1 つにつき、多くて
    /// 1 度だけ見る。見えたものは、錠の中で見たのと同じ。
    #[test]
    fn no_request_looks_at_the_sounds_under_the_lock(
        requests in prop::collection::vec(any_request(vec!["one.aoto".into(), "two.aoto".into()]), 1..12),
    ) {
        let workspace = Workspace::new("looks");
        let files = Counted::default();
        let (works, _waiting) = channel();
        let mut app = song(&workspace, &files).with_worker(Queue(works));
        for request in requests {
            let request = aim(&request, app.document().id());
            let answer = app.execute_apart(&request);
            prop_assert_eq!(files.looks(), 0, "under the lock: {:?}", request);
            let used = app.document().session().project().assets.len();
            let answer = answer.wait();
            let looks = files.looks();
            prop_assert!(looks <= used, "{} looks at {} sounds: {:?}", looks, used, request);
            if let Ok(view) = answer {
                let now = app.view();
                prop_assert_eq!(&view.assets, &now.assets);
                prop_assert_eq!(&view.asset_folder, &now.asset_folder);
                prop_assert_eq!(&view.asset_help, &now.asset_help);
            }
            files.looks();
        }
    }
}

/// 見えたものは、いつも、取り出すときのもの。2 度の `show` のあいだに消えたファイルは、番号の付いた表示でも、消えたと出る。
#[test]
fn a_sound_that_vanishes_between_two_shows_is_told_to_the_window() {
    let workspace = Workspace::new("vanish");
    let files = Counted::default();
    let mut app = song(&workspace, &files);
    let (mut numbers, mut opened) = (Numbers::default(), Opened::default());
    let mut shown = || {
        let answer = app.execute_apart(&Request::Show);
        let answer = answer.map(|view| view.map(|view| numbers.number(view)));
        let view = answer.wait().expect("shown");
        serde_json::to_value(opened.show(view)).expect("json")["asset_files"].clone()
    };
    let before = shown();
    lose_one(&workspace);
    let after = shown();
    let gone = |assets: &serde_json::Value| {
        let assets = assets.as_array().expect("the sounds").iter();
        assets.filter(|asset| asset["state"] == "missing").count()
    };
    assert_eq!((gone(&before), gone(&after)), (0, 1));
}

/// 答えを作ってから取り出すまでに、フォルダが動いても、プロジェクトが別のところに保存されても、「ない」とは言わない。
#[test]
fn a_folder_that_moves_before_the_look_is_still_the_one_that_is_looked_at() {
    let workspace = Workspace::new("moves");
    let files = Counted::default();
    let mut app = song(&workspace, &files);
    let answer = app.execute_apart(&Request::Show);
    run(&mut app, &save(Some(workspace.at("songs/two.aoto"))));
    std::fs::rename(stored(&workspace), workspace.at("elsewhere")).expect("moved");
    assert_eq!(missing(&answer.wait().expect("shown")), 0);
    assert_eq!(missing(&app.view()), 0, "the new place has its own");
}

/// 知らせとして取り出す答えも、取り出すときに見る。
#[test]
fn an_answer_taken_as_news_looks_when_it_is_taken() {
    let workspace = Workspace::new("news");
    let files = Counted::default();
    let mut app = song(&workspace, &files);
    let answer = app.execute_apart(&Request::Show);
    assert_eq!(files.looks(), 0);
    assert_eq!(states(&answer.as_news().expect("shown")).len(), 3);
    assert_eq!(files.looks(), 3);
}

/// プロジェクトのフォルダが、まるごと見えなくなっても (外付けのディスクを抜いた、など)、音の数だけ見に行くことはない。
#[test]
fn without_the_folder_nothing_is_looked_at() {
    let workspace = Workspace::new("unplugged");
    let files = Counted::default();
    let mut app = song(&workspace, &files);
    std::fs::rename(stored(&workspace), workspace.at("elsewhere")).expect("moved");
    let view = app.execute_apart(&Request::Show).wait().expect("shown");
    assert_eq!((missing(&view), files.looks()), (3, 0));
}
