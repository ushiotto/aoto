//! 音声ファイルを見るのは、アプリの錠を放してから。時計では測らず、見た回数を数える。

use std::ffi::OsStr;
use std::fs::File;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use aoto_app::{App, Load, SAMPLE_BUDGET_BYTES};
use aoto_core::Command;
use aoto_file::{Dir, Disk, Files, Identify};
use aoto_ipc::strategies::{aim, any_request};
use aoto_ipc::{AssetStatus, Numbers, Opened, Request, SampleStatus, View};
use aoto_props::Over;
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

aoto_props::files!(Counted);
impl Over for Counted {
    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Disk.length_of(dir, name)
    }

    fn sync(&self, _: &File) -> std::io::Result<()> {
        Ok(())
    }

    fn sync_dir(&self, _: &Dir) -> std::io::Result<()> {
        Ok(())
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

/// 作られることのない書き先: テストを動かしたフォルダに、何も残さない。
fn nowhere() -> Vec<std::path::PathBuf> {
    vec!["/nowhere/one.aoto".into(), "/nowhere/two.aoto".into()]
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どの依頼も、錠を持っているあいだ (`execute_apart` が返るまで) は 1 つも見ない。取り出すときに、使っている音 1 つにつき、多くて
    /// 1 度だけ見る。見えたものは、錠の中で見たのと同じ。
    #[test]
    fn no_request_looks_at_the_sounds_under_the_lock(
        requests in prop::collection::vec(any_request(nowhere()), 1..12),
    ) {
        let workspace = Workspace::new("looks");
        let files = Counted::default();
        let (works, _waiting) = channel();
        let mut app = song(&workspace, &files).with_worker(works);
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
        serde_json::to_value(opened.show(view)).expect("json")["on_disk"]["seen"]["files"].clone()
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

/// 3 つの音をサンプラーで使い、どのファイルもなくなっていて、読めなかったと分かったあとのアプリ。
fn lost(workspace: &Workspace, files: &Counted) -> (App, Receiver<Load>) {
    let (asked, loads) = channel();
    let mut app = song(workspace, files);
    for n in 1..=3_usize {
        run(
            &mut app,
            &dispatch(Command::TrackAdd {
                name: "T".to_owned(),
            }),
        );
        let (track, asset) = (n.into(), n.into());
        run(
            &mut app,
            &dispatch(Command::TrackSetSample { track, asset }),
        );
    }
    run(&mut app, &save(None));
    for _ in 0..3 {
        lose_one(workspace);
    }
    let mut app = app.with_loader(asked, SAMPLE_BUDGET_BYTES);
    each_load(&loads, |load| {
        app.loaded(load.run());
    });
    assert_eq!(unheard(&app), 3);
    files.looks();
    (app, loads)
}

fn unheard(app: &App) -> usize {
    let samples = app.view().samples.into_iter();
    samples
        .filter(|it| it.state == SampleStatus::Missing)
        .count()
}

/// 頼まれているものを、いまあるぶんだけ数える: 見るだけのものと、読むもの。
fn begun(loads: &Receiver<Load>) -> (usize, usize) {
    let (looks, reads): (Vec<Load>, Vec<Load>) = loads.try_iter().partition(Load::only_looks);
    (looks.len(), reads.len())
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 読めなかった音があっても、同じ: 依頼も、時間ごとの書き出しも、終わった読み込みの受け取りも、錠の中では 1 つも見ない。
    #[test]
    fn a_lost_sound_is_not_looked_for_under_the_lock(
        steps in prop::collection::vec(
            (any_request(nowhere()), any::<bool>(), any::<bool>()),
            1..12,
        ),
    ) {
        let workspace = Workspace::new("lost");
        let files = Counted::default();
        let (works, _waiting) = channel();
        let (app, loads) = lost(&workspace, &files);
        let mut app = app.with_worker(works);
        for (request, back, ends) in steps {
            if back {
                restore(&workspace);
            }
            let request = aim(&request, app.document().id());
            let _ = app.execute_apart(&request);
            prop_assert_eq!(files.looks(), 0, "under the lock: {:?}", request);
            app.flush();
            prop_assert_eq!(files.looks(), 0, "while flushing");
            if let Some(load) = loads.try_recv().ok().filter(|_| ends) {
                let loaded = load.run();
                files.looks();
                app.loaded(loaded);
                prop_assert_eq!(files.looks(), 0, "while taking what was loaded");
            }
        }
    }
}

/// 3 つの音声ファイルを、もとの名前で戻す。
fn restore(workspace: &Workspace) {
    for name in ["kick.wav", "hat.wav", "snare.wav"] {
        let bytes = std::fs::read(workspace.at(name)).expect("read");
        let file = aoto_core::asset_file_name(&aoto_core::Identity::of(&bytes));
        std::fs::write(stored(workspace).join(file), bytes).expect("restored");
    }
}

/// 依頼 1 つにつき、まとめて 1 度だけ見る。見ているあいだに来た依頼は、いくつでも、もう 1 度だけ。見終わったことや時間の経過からは、
/// 何も始まらない: 誰も触っていないアプリは、ディスクを見つづけない。
#[test]
fn a_look_for_lost_sounds_is_asked_for_by_requests_only() {
    let workspace = Workspace::new("asked");
    let files = Counted::default();
    let (mut app, loads) = lost(&workspace, &files);
    app.flush();
    assert_eq!(begun(&loads), (0, 0), "nobody asked");
    let sequence = app.view().sequence;
    run(&mut app, &Request::Show);
    let first = loads.try_recv().expect("a look");
    for _ in 0..5 {
        run(&mut app, &Request::Show);
    }
    assert_eq!(begun(&loads), (0, 0), "one at a time");
    files.looks();
    let looked = first.run();
    assert_eq!(files.looks(), 3, "each lost sound once");
    app.loaded(looked);
    let second = loads.try_recv().expect("the five requests want one more");
    assert!(second.only_looks());
    app.loaded(second.run());
    app.flush();
    assert_eq!(begun(&loads), (0, 0), "a look that ends starts nothing");
    assert_eq!(app.view().sequence, sequence, "nothing to tell the window");
    assert_eq!(unheard(&app), 3);
}

/// 戻ってきたファイルは、次の依頼のあとに、依頼を重ねなくても鳴るところまで進む。
#[test]
fn sounds_that_came_back_are_read_after_one_request() {
    let workspace = Workspace::new("back");
    let files = Counted::default();
    let (mut app, loads) = lost(&workspace, &files);
    restore(&workspace);
    run(&mut app, &Request::Show);
    let mut kinds = Vec::new();
    each_load(&loads, |load| {
        kinds.push(load.only_looks());
        app.loaded(load.run());
    });
    assert_eq!(kinds, [true, false, false, false]);
    let samples = app.view().samples;
    assert!(samples.iter().all(|it| it.state == SampleStatus::Ready));
}

/// 新しく要る音は、読めなかった音を見終わるのを待たない。見残したぶんは、読んだあとで見る。
#[test]
fn a_new_sound_goes_before_the_look_for_lost_ones() {
    let workspace = Workspace::new("before");
    let files = Counted::default();
    let (mut app, loads) = lost(&workspace, &files);
    // 取り込みは、読めなかった音を直したかもしれないので、もう 1 度読んでみる。それが片づいてから。
    run(&mut app, &import(tone(&workspace)));
    each_load(&loads, |load| {
        app.loaded(load.run());
    });
    run(&mut app, &Request::Show);
    let look = loads.try_recv().expect("a look");
    let (track, asset) = (1.into(), 4.into());
    run(
        &mut app,
        &dispatch(Command::TrackSetSample { track, asset }),
    );
    files.looks();
    let looked = look.run();
    assert_eq!(files.looks(), 0, "told to stop");
    app.loaded(looked);
    let read = loads.try_recv().expect("the new sound");
    assert!(!read.only_looks());
    app.loaded(read.run());
    assert_eq!(begun(&loads), (1, 0), "and then the look");
}

/// ほかの 3 つと違う音のファイル。
fn tone(workspace: &Workspace) -> std::path::PathBuf {
    let path = workspace.at("tone.wav");
    let mut bytes = std::fs::read(workspace.at("kick.wav")).expect("read");
    let last = bytes.last_mut().expect("a byte");
    *last ^= 1;
    std::fs::write(&path, bytes).expect("written");
    path
}

/// 絵だけを受け取る画面への答えは、音のファイルを 1 つも見ない。絵は付く。CLI への答えは、いつもどおり見る。
#[test]
fn a_picture_for_the_window_looks_at_no_file() {
    let workspace = Workspace::new("picture");
    let files = Counted::default();
    let (asked, loads) = channel();
    let mut app = song(&workspace, &files).with_loader(asked, SAMPLE_BUDGET_BYTES);
    run(
        &mut app,
        &dispatch(Command::TrackAdd {
            name: "T".to_owned(),
        }),
    );
    let (track, asset) = (1.into(), 1.into());
    run(
        &mut app,
        &dispatch(Command::TrackSetSample { track, asset }),
    );
    each_load(&loads, |load| {
        app.loaded(load.run());
    });
    files.looks();
    let picture = Request::SampleOutline { asset, part: None };
    let answer = app.execute_apart(&picture).without_look().wait();
    assert!(answer.expect("drawn").sample_outline.is_some());
    assert_eq!(files.looks(), 0);
    let answer = app.execute_apart(&picture).wait().expect("drawn");
    assert_eq!((files.looks(), answer.assets.len()), (3, 3));
}

/// 片付けは、使っている音をすべて見てから始める。見るのは仕事の中で、錠の中ではない。
#[test]
fn a_purge_looks_at_what_is_used_in_its_job() {
    let workspace = Workspace::new("purge-looks");
    let files = Counted::default();
    let (works, received) = channel();
    let mut app = song(&workspace, &files).with_worker(works);
    drop(app.execute_apart(&PURGE));
    assert_eq!(files.looks(), 0, "under the lock");
    let finished = received.try_recv().expect("the work").run();
    assert_eq!(files.looks(), 3, "in the job");
    app.execute(finished).expect("purged");
}
