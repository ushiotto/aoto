//! 音を持っていく保存の、書くところ (音に名前を付けて、プロジェクトファイルを置き換える) の、どこで落ちても、どこで失敗しても。
//!
//! どこで止まるかは `aoto-harness/tests/hung_save.rs`。

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};

use aoto_app::{App, Store, Stored};
use aoto_core::asset_file_name;
use aoto_file::{Identify as _, Identity};
use aoto_ipc::{AssetStatus, Request};

use crate::studio::*;

/// まだ保存していない曲。音は 2 つで、1 つは、写すときだけ読めなくて、持っていけない。中身は正しいので、書き付けがなければ、次の起動が
/// 片付ける。
struct Scene {
    workspace: Workspace,
    files: Dying,
    app: App,
    /// 読めなかった音。
    left: PathBuf,
}

impl Scene {
    /// `heals` なら、失敗するのは 1 度だけ。そうでなければ、そこから先はすべて (落ちた)。
    fn new(heals: bool) -> Self {
        let workspace = Workspace::new("storing");
        let files = Dying {
            heals,
            ..Dying::healthy()
        };
        let mut app = workspace.app_on(files.clone());
        for name in ["kick.wav", "hat.wav"] {
            run(&mut app, &import(workspace.at(name)));
        }
        app.flush();
        let name = asset_file_name(&Identity::of(&wav(1)));
        let left = workspace.staging().join(name);
        assert!(left.exists());
        Self {
            workspace,
            files,
            app,
            left,
        }
    }

    fn target(&self) -> PathBuf {
        self.workspace.at("songs/new.aoto")
    }

    /// 写し終えて、書くところまで進める。
    fn copied(&mut self) -> Store {
        let (worker, works) = channel();
        let (given, stores): (_, Receiver<Store>) = channel();
        let app = std::mem::replace(&mut self.app, self.workspace.app_on(Dying::healthy()));
        self.app = app.with_worker(worker).with_storer(given);
        let target = self.target();
        let started = run(&mut self.app, &save(Some(target))).started;
        readable(&self.left, false);
        let finished = works.try_recv().expect("the copying").run();
        readable(&self.left, true);
        let view = run_finished(&mut self.app, finished);
        // 写し終えても、同じ 1 つの仕事の途中。
        assert!(view.started.is_some() && view.started == started);
        assert!(view.dirty && view.path.is_none());
        stores.try_recv().expect("the writing")
    }

    /// 書く。`at` 番めの操作から失敗する。
    fn write(&self, store: Store, at: usize) -> Stored {
        self.files.left.store(at, Ordering::SeqCst);
        let stored = store.run();
        self.files.left.store(usize::MAX, Ordering::SeqCst);
        stored
    }

    fn is_noted(&self) -> bool {
        self.left.with_file_name("kept.json").exists()
    }

    fn brought(&self) -> usize {
        self.workspace.wavs("songs/new.aoto.assets")
    }
}

fn readable(path: &Path, readable: bool) {
    let mode = if readable { 0o600 } else { 0 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("permissions");
}

fn run_finished(app: &mut App, finished: aoto_app::Finished) -> aoto_ipc::View {
    app.execute(finished).expect("copied")
}

/// 失敗しない保存の、書くところの操作の数。
fn operations() -> usize {
    let mut scene = Scene::new(false);
    let store = scene.copied();
    scene.files.left.store(usize::MAX, Ordering::SeqCst);
    let stored = store.run();
    let operations = usize::MAX - scene.files.left.load(Ordering::SeqCst);
    let view = scene.app.execute(stored).expect("saved");
    assert_eq!(states(&view), [AssetStatus::Missing, AssetStatus::Ok]);
    assert_eq!(view.left_behind.expect("left").files.len(), 1);
    assert!(operations > 5, "{operations}");
    operations
}

/// どこで落ちても、置き換わったファイルの指す音はそろっていて、置いてきた音は、作業を捨てたあとの起動も片付けない。
/// 置き換わっていなければ、作業は戻り、同じ場所に保存し直せる。
#[test]
fn a_crash_anywhere_in_the_writing_loses_no_sound() {
    let (mut before, mut after) = (0, 0);
    for at in 0..=operations() {
        let mut scene = Scene::new(false);
        let store = scene.copied();
        drop(scene.write(store, at));
        // 確かめる前に落ちた。
        let Scene {
            workspace,
            app,
            left,
            ..
        } = scene;
        drop(app);
        let target = workspace.at("songs/new.aoto");
        let landed = target.exists();
        let mut app = workspace.app();
        assert!(left.exists(), "the next start, {at}");
        if landed {
            after += 1;
            let request = Request::RecoveryDiscard {
                journal: app.view().recovery[0].journal,
                expected: ANY,
            };
            run(&mut app, &request);
            drop(app);
            let mut app = workspace.app();
            assert!(left.exists(), "after the work was thrown away, {at}");
            let view = run(&mut app, &open(target));
            assert_eq!(states(&view), [AssetStatus::Missing, AssetStatus::Ok]);
        } else {
            before += 1;
            let request = recover_first(&app);
            assert_eq!(run(&mut app, &request).assets.len(), 2);
            // こんどは読めるので、どちらも持っていく。
            let view = run(&mut app, &save(Some(target)));
            assert!(!view.dirty);
            assert_eq!(states(&view), [AssetStatus::Ok; 2]);
            assert_eq!(workspace.wavs("songs/new.aoto.assets"), 2);
        }
    }
    assert!(before > 0 && after > 0, "{before} before, {after} after");
}

/// どこで失敗しても、置き換わらなかったなら、保存先に音を残さず、置いてきた音の書き付けも取り下げる。もう 1 度保存すれば、通る。
#[test]
fn a_failure_anywhere_in_the_writing_takes_back_what_it_placed() {
    let (mut refused, mut written) = (0, 0);
    for at in 0..operations() {
        let mut scene = Scene::new(true);
        let store = scene.copied();
        assert!(scene.is_noted(), "before the writing");
        let stored = scene.write(store, at);
        let landed = scene.target().exists();
        let answer = scene.app.execute(stored);
        assert!(landed || answer.is_err(), "{at}");
        assert_eq!(scene.is_noted(), landed, "{at}");
        assert_eq!(scene.brought(), usize::from(landed), "{at}");
        if landed {
            written += 1;
        } else {
            refused += 1;
            assert!(scene.app.view().dirty && scene.app.document().path().is_none());
        }
        let store = if landed {
            continue;
        } else {
            scene.copied()
        };
        let stored = scene.write(store, usize::MAX);
        assert!(!scene.app.execute(stored).expect("saved").dirty);
        assert!(scene.is_noted() && scene.brought() == 1, "{at}");
    }
    assert!(
        refused > 0 && written > 0,
        "{refused} refused, {written} written"
    );
}

/// 写し終えてから、書く前にやめた。仕事は、始めたときの名前のままやめられ、保存先には何も残らない。
#[test]
fn a_save_with_sounds_can_be_cancelled_until_the_file_is_replaced() {
    let mut scene = Scene::new(false);
    let store = scene.copied();
    let job = store.job();
    let cancel = Request::JobCancel { job: Some(job) };
    run(&mut scene.app, &cancel);
    let stored = scene.write(store, usize::MAX);
    drop(scene.app.execute(stored));
    let status = scene.app.execute(&Request::JobStatus { job });
    let why = status.expect_err("cancelled");
    assert!(
        aoto_app::refusal(&why).kind == aoto_ipc::FailureKind::Cancelled,
        "{why}"
    );
    assert!(!scene.target().exists() && !scene.is_noted());
    assert_eq!(scene.brought(), 0);
    assert!(scene.app.view().dirty);
}
