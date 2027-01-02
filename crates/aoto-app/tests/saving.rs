//! 保存を錠の外で書くあいだに、何がどの順で起こっても、「保存してある」と言うのは、ファイルがちょうどいまの状態のときだけ。
//!
//! どこで止まるかは `aoto-harness/tests/hung_save.rs`、どこで落ちるかは `src/recovery/tests/saves.rs`。

#![cfg(test)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use aoto_app::{App, Error, Store, Stored, Work};
use aoto_core::{Command, Project, Session};
use aoto_file::Dir;
use aoto_ipc::{AppReason, Expected, JobId, Request};
use aoto_props::{Op, Over};
use proptest::prelude::*;

const ANY: Expected = Expected::NOTHING;

/// 書くスレッドの、決めた回数めの操作が失敗するディスク。0 なら、失敗しない。装置に届くのは、待たない (電源は切れない)。
#[derive(Clone, Default)]
struct Failing(Arc<AtomicUsize>);

aoto_props::files!(Failing);
impl Over for Failing {
    fn around<T>(&self, _: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let left = self.0.load(Ordering::Relaxed);
        self.0.store(left.saturating_sub(1), Ordering::Relaxed);
        if left == 1 {
            return Err(std::io::Error::other("the disk failed"));
        }
        act()
    }

    fn sync(&self, _: &File) -> std::io::Result<()> {
        self.around(Op::Sync, || Ok(()))
    }

    fn sync_dir(&self, _: &Dir) -> std::io::Result<()> {
        self.around(Op::SyncDir, || Ok(()))
    }
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Edit,
    Undo,
    Redo,
    /// 音を取り込む。
    Sound,
    /// 使われていない音を片付ける。
    Purge,
    /// 保存を始める。`Some` なら、その番号の場所へ。
    Save(Option<usize>),
    /// 始めた保存のうち、この番号のものを書く。`fails` 回めの操作が失敗する。
    Write {
        which: usize,
        fails: usize,
    },
    /// 書いた保存のうち、この番号のものを渡す。
    Tell(usize),
    /// まだ書いていない保存のうち、この番号のものをやめる。
    Cancel(usize),
    New,
    Open(usize),
    /// ほかのソフトが、この番号の場所に書く。
    Foreign(usize),
}

const PLACES: [&str; 3] = ["a.aoto", "b.aoto", "c.aoto"];

fn step() -> impl Strategy<Value = Step> {
    let place = 0..PLACES.len();
    prop_oneof![
        6 => Just(Step::Edit),
        3 => Just(Step::Undo),
        2 => Just(Step::Redo),
        3 => Just(Step::Sound),
        2 => Just(Step::Purge),
        5 => Just(Step::Save(None)),
        3 => place.clone().prop_map(|own| Step::Save(Some(own))),
        6 => (0_usize..4, prop_oneof![3 => Just(0), 1 => 1_usize..20])
            .prop_map(|(which, fails)| Step::Write { which, fails }),
        6 => (0_usize..4).prop_map(Step::Tell),
        2 => (0_usize..4).prop_map(Step::Cancel),
        1 => Just(Step::New),
        1 => place.clone().prop_map(Step::Open),
        1 => place.prop_map(Step::Foreign),
    ]
}

struct Scene {
    folder: aoto_cases::Folder,
    disk: Failing,
    app: App,
    given: Receiver<Store>,
    works: Receiver<Work>,
    begun: Vec<(JobId, Store)>,
    /// 始めた保存の、行き先。
    bound: Vec<(JobId, PathBuf)>,
    written: Vec<Stored>,
    /// ほかのソフトが書いて、まだ開いていない場所。
    foreign: [bool; PLACES.len()],
    bpm: f64,
}

fn project_in(path: &Path) -> Option<Project> {
    let text = std::fs::read_to_string(path).ok()?;
    let session = aoto_file::format::decode(&text).expect("a whole file");
    Some(session.project().clone())
}

fn sounds_are_beside(path: &Path) {
    let Some(project) = project_in(path) else {
        return;
    };
    let folder = PathBuf::from(format!("{}.assets", path.display()));
    for own in &project.assets {
        let sound = folder.join(aoto_core::asset_file_name(&own.source.content));
        assert!(
            sound.exists(),
            "{} has no {}",
            path.display(),
            sound.display()
        );
    }
}

impl Scene {
    fn new() -> Self {
        let folder = aoto_cases::Folder::new("saving");
        std::fs::create_dir(folder.join("songs")).expect("a folder");
        let disk = Failing::default();
        let recovery = folder.join("recovery");
        let app = App::with_recovery_on(Session::default(), &recovery, disk.clone(), |_| {});
        let (storer, given) = channel();
        let (worker, works) = channel();
        Self {
            folder,
            disk,
            app: app.with_storer(storer).with_worker(worker),
            given,
            works,
            begun: Vec::new(),
            bound: Vec::new(),
            written: Vec::new(),
            foreign: [false; PLACES.len()],
            bpm: 60.0,
        }
    }

    fn place(&self, which: usize) -> PathBuf {
        self.folder.join("songs").join(PLACES[which])
    }

    /// 依頼する。仕事 (音を読む、写す) なら、そこまでは、すぐに済ませる。
    fn ask(&mut self, request: &Request) -> bool {
        let done = self.app.execute(request).is_ok();
        // 片付けは、2 度準備する。
        let rest = self.works.try_iter().map(aoto_app::Work::run);
        let app = &mut self.app;
        rest.fold(done, |_, finished| app.execute(finished).is_ok())
    }

    fn sound(&mut self) {
        self.bpm += 1.0;
        let path = self.folder.join(format!("{}.wav", self.bpm));
        let shape = aoto_cases::Shape::MONO;
        let bytes = aoto_cases::wav(shape, &self.bpm.to_le_bytes().map(|own| own | 1));
        std::fs::write(&path, bytes).expect("a sound");
        let import = Request::AssetImport {
            path,
            into: None,
            seen: None,
            expected: ANY,
        };
        self.ask(&import);
    }

    /// まだ書いていない保存のうち、`path` へのもの。
    fn bound_for(&self, path: &Path) -> Option<usize> {
        let bound = |job: JobId| self.bound.iter().any(|own| own.0 == job && own.1 == path);
        self.begun.iter().position(|own| bound(own.0))
    }

    fn save(&mut self, path: Option<PathBuf>) -> bool {
        // 音を写す仕事は、同じ場所へ音を持っていく前の保存が書き終えるのを待つ (錠の外で、10 秒まで): そのあいだに、前のものは進む。
        let sounds = self.app.document().session().asset_contents();
        if let Some(path) = path.as_ref().filter(|_| !sounds.is_empty()) {
            while let Some(which) = self.bound_for(path) {
                self.write(which, 0);
            }
        }
        let aim = path
            .clone()
            .or(self.app.document().path().map(Path::to_owned));
        let request = Request::Save {
            path,
            overwrite: None,
            expected: ANY,
        };
        let begun = self.ask(&request);
        for own in self.given.try_iter() {
            self.bound.extend(aim.clone().map(|aim| (own.job(), aim)));
            self.begun.push((own.job(), own));
        }
        begun
    }

    fn write(&mut self, which: usize, fails: usize) {
        if which >= self.begun.len() {
            return;
        }
        let (_, store) = self.begun.remove(which);
        let places = (0..PLACES.len()).map(|own| self.place(own));
        let before: Vec<_> = places.map(|own| std::fs::read(own).ok()).collect();
        self.disk.0.store(fails, Ordering::Relaxed);
        self.written.push(store.run());
        self.disk.0.store(0, Ordering::Relaxed);
        for (own, before) in before.iter().enumerate().filter(|own| self.foreign[own.0]) {
            let now = std::fs::read(self.place(own)).ok();
            assert_eq!(&now, before, "the work of somebody else is gone");
        }
    }

    /// 書いた結果を渡しても、曲そのものは変わらない。返すのは、済んだと言われたか。
    fn tell(&mut self, which: usize) -> bool {
        if which >= self.written.len() {
            return false;
        }
        let stored = self.written.remove(which);
        let before = self.app.document().session().clone();
        let done = self.app.execute(stored).is_ok();
        let now = self.app.document().session();
        assert_eq!(now.project(), before.project());
        assert_eq!(now.revision(), before.revision());
        done
    }

    fn take(&mut self, step: Step) {
        let request = match step {
            Step::Edit => {
                self.bpm += 1.0;
                Request::dispatch(Command::TempoSet { bpm: self.bpm })
            }
            Step::Undo => Request::dispatch(Command::Undo),
            Step::Redo => Request::dispatch(Command::Redo),
            Step::Sound => return self.sound(),
            Step::Purge => Request::AssetPurge { expected: ANY },
            Step::Save(path) => {
                let path = path.map(|own| self.place(own));
                self.save(path);
                return;
            }
            Step::Write { which, fails } => return self.write(which, fails),
            Step::Tell(which) => {
                self.tell(which);
                return;
            }
            Step::Cancel(which) => {
                let Some((job, _)) = self.begun.get(which) else {
                    return;
                };
                Request::JobCancel { job: Some(*job) }
            }
            Step::New => Request::New { expected: ANY },
            Step::Open(which) => {
                let path = self.place(which);
                let open = Request::Open {
                    path,
                    expected: ANY,
                };
                if self.app.execute(&open).is_ok() {
                    self.foreign[which] = false;
                }
                return;
            }
            Step::Foreign(which) => {
                let mut other = Session::default();
                // いつも違う中身: 同じなら、開いたものの上に書いてよい。
                self.bpm += 1.0;
                let command = Command::TrackAdd {
                    name: format!("theirs {}", self.bpm),
                };
                other.dispatch(&command).expect("a track");
                let text = aoto_file::format::encode(&other).expect("text");
                std::fs::write(self.place(which), text).expect("the other writer");
                self.foreign[which] = true;
                return;
            }
        };
        self.ask(&request);
    }

    /// アプリの書いたファイルの指す音は、いつも、その隣にある。「保存してある」と言うなら、ファイルは、ちょうどいまの状態。
    fn check(&self) {
        for own in (0..PLACES.len()).filter(|own| !self.foreign[*own]) {
            sounds_are_beside(&self.place(own));
        }
        let document = self.app.document();
        let Some(path) = document.path() else {
            return;
        };
        let which = (0..PLACES.len()).find(|own| self.place(*own).file_name() == path.file_name());
        if document.dirty() || which.is_some_and(|own| self.foreign[own]) {
            return;
        }
        let holds = project_in(path).expect("the file it says it is saved in");
        assert_eq!(&holds, document.session().project(), "said to be saved");
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(300))]

    /// 書いている途中の保存の音を片付けないことは、ここではめったに試されない: 見るのは `tests/assets/ahead.rs` の
    /// `a_purge_during_a_save_keeps_the_sounds_that_the_save_will_point_to`。
    #[test]
    fn saved_is_said_only_of_what_is_in_the_file(
        steps in proptest::collection::vec(step(), 1..40),
    ) {
        let mut scene = Scene::new();
        for step in &steps {
            scene.take(*step);
            scene.check();
        }
        // すべて返れば、残る仕事はなく、また保存できる。
        while !scene.begun.is_empty() {
            scene.write(0, 0);
            scene.check();
        }
        while !scene.written.is_empty() {
            scene.tell(0);
            scene.check();
        }
        prop_assert!(!scene.app.is_saving());
        let fresh = scene.folder.join("songs/fresh.aoto");
        prop_assert!(scene.save(Some(fresh.clone())));
        scene.write(0, 0);
        scene.tell(0);
        prop_assert!(!scene.app.document().dirty());
        let holds = project_in(&fresh).expect("a file");
        prop_assert_eq!(&holds, scene.app.document().session().project());
        sounds_are_beside(&fresh);
        scene.check();
    }
}

/// 書いているあいだに、前に保存したところまで取り消した。ファイルは、もう書いたほうかもしれないので、「保存してある」とは言わない。
/// 書いているファイルは、済むまで開けない。
#[test]
fn back_at_the_old_save_is_not_saved_while_the_new_one_is_being_written() {
    let mut scene = Scene::new();
    let all = [
        Step::Save(Some(0)),
        Step::Write { which: 0, fails: 0 },
        Step::Tell(0),
    ];
    for step in all
        .into_iter()
        .chain([Step::Edit, Step::Save(None), Step::Undo])
    {
        scene.take(step);
    }
    assert!(scene.app.document().dirty());
    let open = Request::Open {
        path: scene.place(0),
        expected: ANY,
    };
    let refused = scene.app.execute(&open).expect_err("being written");
    assert!(matches!(refused, Error::SaveRunning { .. }), "{refused}");
    // 別の名前から開いても、同じファイル。
    let link = scene.folder.join("link.aoto");
    std::os::unix::fs::symlink(scene.place(0), &link).expect("a link");
    let through = Request::Open {
        path: link,
        expected: ANY,
    };
    scene.write(0, 0);
    let refused = scene.app.execute(&through).expect_err("the same file");
    assert!(matches!(refused, Error::SaveRunning { .. }), "{refused}");
    assert!(scene.tell(0), "written");
    scene.app.execute(&through).expect("opened");
}

/// 長びいていると言われた保存だけを、どこに書いているかと一緒に見せる。代わられた・やめた・済んだあとは、見せない。
#[test]
fn only_a_save_that_takes_long_is_shown_and_only_while_it_goes_on() {
    let mut scene = Scene::new();
    scene.take(Step::Save(Some(0)));
    let first = scene.begun[0].0;
    assert_eq!(scene.app.saving(), None);
    scene.app.save_takes_long(first);
    let shown = scene.app.saving().expect("shown");
    let place = scene.place(0).to_string_lossy().into_owned();
    assert_eq!((shown.job, shown.path), (first, place));

    scene.take(Step::Save(Some(1)));
    assert_eq!(scene.app.saving(), None, "another one took its place");
    let second = scene.begun[1].0;
    scene.app.save_takes_long(second);
    scene.app.save_takes_long(first);
    assert_eq!(scene.app.saving().map(|own| own.job), Some(second));
    let cancel = Request::JobCancel { job: Some(second) };
    scene.app.execute(&cancel).expect("given up");
    assert_eq!(scene.app.saving(), None);
}

/// 書いている途中でやめれば、前に保存したものが、そのまま残っている。
#[test]
fn a_save_given_up_leaves_the_old_one_and_it_can_be_opened() {
    let mut scene = Scene::new();
    for step in [
        Step::Save(Some(0)),
        Step::Write { which: 0, fails: 0 },
        Step::Tell(0),
        Step::Edit,
        Step::Save(None),
        Step::Undo,
    ] {
        scene.take(step);
    }
    let open = Request::Open {
        path: scene.place(0),
        expected: ANY,
    };
    scene.take(Step::Cancel(0));
    assert!(!scene.app.document().dirty(), "the old one is still there");
    scene.app.execute(&open).expect("opened");
}

/// 先に始めた保存の返事が、あとから始めた保存の返事より遅れて届いても、「保存してある」のは、ファイルにあるほう。
#[test]
fn an_older_save_heard_of_later_does_not_say_what_is_in_the_file() {
    let mut scene = Scene::new();
    let write = Step::Write { which: 0, fails: 0 };
    // 1 つめは、書いてあるが、まだ聞いていない。
    let first = [
        Step::Save(Some(0)),
        write,
        Step::Tell(0),
        Step::Edit,
        Step::Save(None),
        write,
    ];
    // 別の場所への保存に代わられ、それをやめて、もとの場所へ。
    let second = [Step::Edit, Step::Save(Some(1)), Step::Save(None)];
    for step in first.into_iter().chain(second) {
        scene.take(step);
    }
    assert_eq!((scene.begun.len(), scene.written.len()), (2, 1));
    scene.write(1, 0);
    assert!(scene.tell(1), "the newer one");
    assert!(!scene.app.document().dirty());
    scene.tell(0);
    scene.check();
    assert!(!scene.app.document().dirty());
    scene.take(Step::Undo);
    assert!(scene.app.document().dirty(), "the file holds the newer one");
}

/// どの操作が失敗しても、済んだと言われたときだけ、保存してある。置き換えたあとで、書き出しを確かめられなかったときも。
#[test]
fn a_save_that_failed_anywhere_is_not_called_saved() {
    let mut shaky = 0;
    for fails in 1..20 {
        let mut scene = Scene::new();
        for step in [
            Step::Save(Some(0)),
            Step::Write { which: 0, fails: 0 },
            Step::Tell(0),
        ] {
            scene.take(step);
        }
        scene.take(Step::Edit);
        assert!(scene.save(None));
        scene.write(0, fails);
        let done = scene.tell(0);
        assert_eq!(scene.app.document().dirty(), !done, "fails at {fails}");
        let holds = project_in(&scene.place(0)).expect("a file");
        let written = holds == *scene.app.document().session().project();
        shaky += usize::from(written && !done);
        // もう 1 度保存すれば、通る。
        assert!(scene.save(None));
        scene.write(0, 0);
        assert!(scene.tell(0), "after the failure at {fails}");
        assert!(!scene.app.document().dirty());
    }
    assert!(shaky > 0, "no failure came after the replacement");
}

impl Scene {
    fn journals(&self) -> usize {
        let entries = std::fs::read_dir(self.folder.join("recovery")).expect("list");
        let names = entries.map(|own| own.expect("entry").file_name());
        let journals = names.filter(|own| own.to_string_lossy().ends_with(".journal"));
        journals.count()
    }
}

/// 書いているあいだに文書を捨てても (新規・終える)、記録は、書けたと分かるまで残る。書けなければ、次の起動で、最後の編集まで戻る。
#[test]
fn a_project_left_during_its_save_keeps_its_journal_until_the_save_is_known() {
    let new = Request::New { expected: ANY };
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    for leave in [new, quit] {
        for fails in [0, 1] {
            let mut scene = Scene::new();
            for step in [Step::Edit, Step::Save(Some(0))] {
                scene.take(step);
            }
            let bpm = scene.bpm;
            scene.app.execute(&leave).expect("left");
            assert_eq!(scene.journals(), 1, "nobody knows yet: {leave:?}");
            scene.write(0, fails);
            assert_eq!(scene.tell(0), fails == 0);
            assert_eq!(scene.journals(), fails, "{leave:?}, fails at {fails}");
            let Scene { folder, app, .. } = scene;
            drop(app);

            let recovery = folder.join("recovery");
            let mut app = App::with_recovery(Session::default(), &recovery, |_| {});
            let listed = app.view().recovery;
            assert_eq!(listed.len(), fails);
            for own in listed {
                let recover = Request::Recover {
                    journal: own.journal,
                    force: false,
                    expected: ANY,
                };
                let view = app.execute(&recover).expect("recovered");
                assert!(view.dirty);
                assert_eq!(view.project.tempo_at_start().to_bits(), bpm.to_bits());
            }
        }
    }
}

/// 別の場所に書いているあいだに音を足したら、そこへは移らない: 足した音が、隣にない。もう 1 度保存すれば、音も持って移る。
#[test]
fn a_sound_added_during_a_save_elsewhere_keeps_the_project_where_it_was() {
    let mut scene = Scene::new();
    let write = Step::Write { which: 0, fails: 0 };
    for step in [
        Step::Save(Some(0)),
        write,
        Step::Tell(0),
        Step::Edit,
        Step::Save(Some(1)),
    ] {
        scene.take(step);
    }
    let sound = scene.folder.join("kick.wav");
    std::fs::write(&sound, aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100])).expect("a sound");
    let import = Request::AssetImport {
        path: sound,
        into: None,
        seen: None,
        expected: ANY,
    };
    assert!(scene.ask(&import), "imported");
    scene.write(0, 0);
    let stored = scene.written.remove(0);
    let refused = scene
        .app
        .execute(stored)
        .expect_err("the sound is not there");
    let why = aoto_app::refusal(&refused).app;
    let without = matches!(
        why.as_deref(),
        Some(AppReason::SavedWithoutNewSounds { .. })
    );
    assert!(without, "{why:?}");
    let document = scene.app.document();
    assert!(document.dirty());
    assert!(document.path().is_some_and(|own| own.ends_with("a.aoto")));
}
