//! 保存するドライブが、OS の呼び出しの中でほんとうに止まっているとき、だれが待たされるか。
//!
//! 止めるのは、書くスレッドがする操作の、どれか 1 つ。そのあいだに、アプリのスレッドがそのドライブに触れば、そこでも止まるはずなので、
//! 触ったことを数える。

#![cfg(test)]

use std::cell::Cell;
use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::io::Result as Io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_app::{App, Error, Order, Store};
use aoto_core::{Command, Session};
use aoto_file::{Dir, Disk, Files, Which};
use aoto_ipc::{Expected, Request, View};
use aoto_props::{Op, Over};

const ANY: Expected = Expected::NOTHING;
/// テストが、来ないものを待っているとみなすまで。
const DEADLINE: Duration = Duration::from_secs(60);

thread_local! {
    /// ここは、保存を書くスレッドか。
    static WRITES: Cell<bool> = const { Cell::new(false) };
}

#[derive(Default)]
struct Inside {
    /// 書くスレッドがした操作の数。
    done: usize,
    /// 止まる操作と、着いたと言う口と、放されるまで待つ口。
    stop: Option<(usize, Sender<()>, Receiver<()>)>,
    /// ほかのスレッドが、ドライブの上でしたこと。
    touched: Vec<String>,
}

/// `drive` というフォルダが、途中から答えなくなるディスク。
#[derive(Clone, Default)]
struct Drive(Arc<Mutex<Inside>>);

impl Drive {
    /// これから `at` 回めの操作で止める。返すのは、着いたと聞く口と、落とすと放すもの。
    fn stop_at(&self, at: usize) -> (Receiver<()>, Sender<()>) {
        let ((here, arrived), (free, freed)) = (channel(), channel());
        let mut inside = self.0.lock().expect("lock");
        let at = inside.done + at;
        inside.stop = Some((at, here, freed));
        inside.touched.clear();
        (arrived, free)
    }

    fn done(&self) -> usize {
        self.0.lock().expect("lock").done
    }

    fn touched(&self) -> Vec<String> {
        self.0.lock().expect("lock").touched.clone()
    }

    fn at(&self, what: &str, path: Option<&Path>) {
        let mut inside = self.0.lock().expect("lock");
        if !WRITES.get() {
            if path.is_some_and(|own| own.components().any(|part| part.as_os_str() == "drive")) {
                inside.touched.push(format!("{what} {path:?}"));
            }
            return;
        }
        inside.done += 1;
        let now = inside.done;
        let stop = inside.stop.take_if(|own| own.0 == now);
        drop(inside);
        if let Some((_, here, freed)) = stop {
            let _ = here.send(());
            let _ = freed.recv_timeout(DEADLINE);
        }
    }
}

aoto_props::files!(Drive);
impl Over for Drive {
    /// 場所の分からない操作 (開いてあるファイルへの)。書くスレッドのものは、すべてドライブの上。
    fn around<T>(&self, op: Op, act: impl FnOnce() -> Io<T>) -> Io<T> {
        self.at(&format!("{op:?}"), None);
        act()
    }

    fn open_folder(&self, which: Which<'_>) -> Io<Dir> {
        match which {
            Which::At(path) | Which::Exactly(path) => self.at("open", Some(path)),
            _ => self.at("open", None),
        }
        Disk.open_folder(which)
    }

    fn open_file(&self, path: &Path) -> Io<File> {
        self.at("open", Some(path));
        Disk.open_file(path)
    }

    fn metadata(&self, path: &Path) -> Io<Metadata> {
        self.at("look", Some(path));
        Disk.metadata(path)
    }

    fn real_path(&self, path: &Path) -> Io<PathBuf> {
        self.at("resolve", Some(path));
        Disk.real_path(path)
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> Io<usize> {
        self.at("read", None);
        Disk.read(file, buffer)
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> Io<File> {
        self.at("create", Some(dir.path()));
        Disk.create(dir, name, mode)
    }
}

/// 書く側に渡されたものを、止まるスレッドで書く。
fn write(store: Store) -> aoto_app::Stored {
    WRITES.set(true);
    store.run()
}

fn save(path: Option<PathBuf>) -> Request {
    Request::Save {
        path,
        overwrite: None,
        expected: ANY,
    }
}

fn tempo(bpm: f64) -> Request {
    Request::dispatch(Command::TempoSet { bpm })
}

struct Scene {
    folder: aoto_cases::Folder,
    drive: Drive,
    app: App,
    stores: Receiver<Store>,
}

impl Scene {
    /// ドライブの上の `song.aoto` に保存してあり、そのあと 1 つ編集した (テンポ 90)。
    fn new(name: &str) -> Self {
        let folder = aoto_cases::Folder::new(name);
        for own in ["drive", "here"] {
            std::fs::create_dir(folder.join(own)).expect("a folder");
        }
        let drive = Drive::default();
        let recovery = folder.join("recovery");
        let app = App::with_recovery_on(Session::default(), &recovery, drive.clone(), |_| {});
        let (given, stores) = channel();
        let app = app.with_storer(given);
        let mut own = Self {
            folder,
            drive,
            app,
            stores,
        };
        let song = own.song();
        own.save_through(Some(song)).expect("saved");
        own.app.execute(&tempo(90.0)).expect("an edit");
        own
    }

    fn song(&self) -> PathBuf {
        self.folder.join("drive/song.aoto")
    }

    fn here(&self, name: &str) -> PathBuf {
        self.folder.join("here").join(name)
    }

    /// 保存を始める。保存先は、アプリ本体と同じく、錠を取る前に見る。
    fn begin(&mut self, path: Option<PathBuf>) -> Result<Store, Error> {
        let request = save(path);
        let seen = self.app.ahead(&request).map(aoto_app::Ahead::read);
        let view = self.app.execute_apart(Order::with(&request, seen)).wait()?;
        assert!(view.started.is_some(), "the save runs apart");
        Ok(self.stores.try_recv().expect("something to write"))
    }

    fn save_through(&mut self, path: Option<PathBuf>) -> Result<View, Error> {
        let store = self.begin(path)?;
        let stored = std::thread::scope(|scope| scope.spawn(|| write(store)).join());
        self.app.execute(stored.expect("joined"))
    }
}

/// `path` のプロジェクトの、テンポ。
fn tempo_in(path: &Path) -> f64 {
    let text = std::fs::read_to_string(path).expect("a file");
    let session = aoto_file::format::decode(&text).expect("a project");
    session.project().tempo_at_start()
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("list");
    let names = entries.map(|own| own.expect("entry").file_name().into_string().expect("text"));
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

/// 保存 1 つの、操作の数。`name` があれば、ドライブの上のその名前への、別の場所への保存。
fn operations_of_a_save(name: Option<&str>) -> usize {
    let mut scene = Scene::new("hung-count");
    let before = scene.drive.done();
    let path = name.map(|own| scene.folder.join("drive").join(own));
    scene.save_through(path).expect("saved");
    let operations = scene.drive.done() - before;
    assert!(
        operations > 10,
        "a save has more operations than {operations}"
    );
    operations
}

/// 書いているどこで止まっても、編集も停止も見るのも通り、同じ場所への次の保存は待たずに断られ、別の場所へは保存できる。
#[test]
fn a_save_that_hangs_anywhere_leaves_the_app_working_and_another_place_to_save() {
    let (mut given_up, mut landed) = (0, 0);
    for at in 1..=operations_of_a_save(None) {
        let mut scene = Scene::new("hung-save");
        let store = scene.begin(None).expect("begun");
        let (arrived, free) = scene.drive.stop_at(at);
        let writing = std::thread::spawn(|| write(store));
        arrived.recv_timeout(DEADLINE).expect("it hangs");

        let stop = Request::dispatch(Command::TransportStop);
        for request in [&tempo(91.0), &stop, &Request::Show] {
            let view = scene.app.execute(request).expect("the app works");
            assert!(view.dirty, "nothing is saved yet: {request:?}");
        }
        let again = scene.begin(None).err().expect("one at a time");
        assert!(matches!(again, Error::SaveRunning { .. }), "{again}");
        let other = scene.here("song.aoto");
        let view = scene.save_through(Some(other.clone())).expect("elsewhere");
        assert!(!view.dirty);
        assert_eq!(tempo_in(&other).to_bits(), 91.0_f64.to_bits());
        assert_eq!(
            scene.drive.touched(),
            Vec::<String>::new(),
            "stopped at {at}"
        );

        assert!(!writing.is_finished());
        drop(free);
        let late = scene.app.execute(writing.join().expect("joined"));
        let holds = tempo_in(&scene.song());
        if late.is_ok() {
            landed += 1;
            assert_eq!(holds.to_bits(), 90.0_f64.to_bits(), "stopped at {at}");
        } else {
            given_up += 1;
            assert!(
                holds.to_bits() != 90.0_f64.to_bits(),
                "given up, but written: {at}"
            );
        }
        assert_eq!(scene.drive.touched(), Vec::<String>::new(), "confirmed");
        // 文書は、移った先のまま。書きかけも残らない。
        let view = scene.app.execute(&Request::Show).expect("shown");
        assert!(!view.dirty);
        assert!(scene
            .app
            .document()
            .path()
            .is_some_and(|own| own.ends_with("here/song.aoto")));
        assert_eq!(
            names_in(&scene.folder.join("drive")),
            [".song.aoto.lock", "song.aoto"]
        );
    }
    assert!(
        given_up > 0 && landed > 0,
        "{given_up} given up, {landed} landed"
    );
}

/// あとからドライブが答えたら、保存は済む。保存してあるのは始めたときの中身で、そのあとの編集は「変更あり」。取り消せば、保存してある。
#[test]
fn a_save_that_comes_back_late_saved_what_was_there_when_it_began() {
    for at in 1..=operations_of_a_save(None) {
        let mut scene = Scene::new("hung-late");
        let store = scene.begin(None).expect("begun");
        let (arrived, free) = scene.drive.stop_at(at);
        let writing = std::thread::spawn(|| write(store));
        arrived.recv_timeout(DEADLINE).expect("it hangs");
        scene.app.execute(&tempo(91.0)).expect("an edit");
        drop(free);
        let view = scene.app.execute(writing.join().expect("joined"));
        assert!(view.expect("saved").dirty, "stopped at {at}");
        assert_eq!(tempo_in(&scene.song()).to_bits(), 90.0_f64.to_bits());
        let undo = Request::dispatch(Command::Undo);
        assert!(!scene.app.execute(&undo).expect("undone").dirty);
        scene.app.execute(&tempo(92.0)).expect("an edit");
        assert!(!scene.save_through(None).expect("saved again").dirty);
        assert_eq!(tempo_in(&scene.song()).to_bits(), 92.0_f64.to_bits());
    }
}

/// 名前を付け替えたあとで止まった保存 (もうやめられない) と、それに代わる、まだ書いていない保存。
fn replaced_too_late(scene: &mut Scene, name: Option<&str>) -> (Late, Store) {
    let path = name.map(|own| scene.folder.join("drive").join(own));
    let store = scene.begin(path.clone()).expect("begun");
    let (arrived, free) = scene.drive.stop_at(operations_of_a_save(name));
    let thread = std::thread::spawn(|| write(store));
    arrived.recv_timeout(DEADLINE).expect("it hangs");
    let written = path.unwrap_or_else(|| scene.song());
    assert_eq!(tempo_in(&written).to_bits(), 90.0_f64.to_bits(), "renamed");
    let here = scene.here("song.aoto");
    let instead = scene.begin(Some(here)).expect("instead");
    (Late { thread, free }, instead)
}

struct Late {
    thread: std::thread::JoinHandle<aoto_app::Stored>,
    free: Sender<()>,
}

/// 代わられた保存が、あとから済んでも、文書はその場所へは移らない。
#[test]
fn a_replaced_save_that_lands_late_does_not_move_the_project() {
    let mut scene = Scene::new("hung-replaced");
    let (late, instead) = replaced_too_late(&mut scene, Some("other.aoto"));
    drop(late.free);
    drop(scene.app.execute(late.thread.join().expect("joined")));
    let at = |app: &App, end: &str| app.document().path().is_some_and(|own| own.ends_with(end));
    assert!(at(&scene.app, "drive/song.aoto"));
    assert!(!scene.app.execute(instead.run()).expect("saved").dirty);
    assert!(at(&scene.app, "here/song.aoto"));
}

/// 代わりの保存が済む前に、もとの場所に保存し直す。そこにある、あとから届いた自分の中身を、人の変更とはみなさない。
#[test]
fn our_own_late_write_is_not_the_work_of_somebody_else() {
    let mut scene = Scene::new("hung-own");
    let (late, instead) = replaced_too_late(&mut scene, None);
    scene.app.execute(&tempo(91.0)).expect("an edit");
    let again = scene.begin(None);
    drop(late.free);
    let first = late.thread.join().expect("joined");
    let again = again.expect("the one that hangs was replaced").run();
    drop(scene.app.execute(first));
    drop(scene.app.execute(instead.run()));
    assert!(!scene.app.execute(again).expect("saved").dirty);
    assert_eq!(tempo_in(&scene.song()).to_bits(), 91.0_f64.to_bits());
}

/// 返ってこない保存が残るのは 4 つまで。その次は、始めずに断る。1 つ返れば、また保存できる。
#[test]
fn only_so_many_saves_wait_for_a_drive_that_does_not_answer() {
    let mut scene = Scene::new("hung-many");
    let mut stuck = Vec::new();
    for name in ["a.aoto", "b.aoto", "c.aoto", "d.aoto"] {
        let path = scene.folder.join("drive").join(name);
        let store = scene.begin(Some(path)).expect("begun");
        // 保存先を見たのは、ここのスレッド: 触れば、数えられている。
        assert_ne!(scene.drive.touched(), Vec::<String>::new());
        let (arrived, free) = scene.drive.stop_at(1);
        let thread = std::thread::spawn(|| write(store));
        arrived.recv_timeout(DEADLINE).expect("it hangs");
        stuck.push((thread, free));
    }
    let before = scene.app.document().session().revision();
    let here = scene.here("song.aoto");
    let refused = scene.begin(Some(here.clone())).err().expect("too many");
    assert!(
        matches!(refused, Error::SavesStuck { count: 4 }),
        "{refused}"
    );
    assert_eq!(scene.app.document().session().revision(), before);
    assert!(!here.exists());

    // いちばん新しいものは、だれにも代わられていないので、済む。
    let (thread, free) = stuck.pop().expect("one");
    drop(free);
    let view = scene.app.execute(thread.join().expect("joined"));
    assert!(!view.expect("saved").dirty);
    assert!(!scene.save_through(Some(here)).expect("saved").dirty);
    for (thread, free) in stuck {
        drop(free);
        let given_up = scene.app.execute(thread.join().expect("joined"));
        assert!(given_up.is_err());
    }
    let drive = names_in(&scene.folder.join("drive"));
    let left = [".d.aoto.lock", ".song.aoto.lock", "d.aoto", "song.aoto"];
    assert_eq!(drive, left);
}

/// 音 2 つを使う曲が、答えるところに保存してあり、どこからも使われていない音が 1 つ、その隣にある。
struct Sounds {
    scene: Scene,
    works: Receiver<aoto_app::Work>,
}

impl Sounds {
    fn new() -> Self {
        let mut scene = Scene::new("hung-sounds");
        let own = scene.here("own.aoto");
        scene.save_through(Some(own)).expect("saved");
        let (given, works) = channel();
        scene.app = std::mem::replace(&mut scene.app, App::new(Session::default(), |_| {}))
            .with_worker(given);
        let mut own = Self { scene, works };
        for seed in [1, 2, 3] {
            own.import(seed).expect("imported");
        }
        // 3 つめは、取り消して、やり直せなくする。
        own.ask(&Request::dispatch(Command::Undo)).expect("undone");
        own.ask(&tempo(91.0)).expect("an edit");
        own.scene.save_through(None).expect("saved");
        own
    }

    /// 仕事なら、ここのスレッドで済ませる: ドライブに触れば、数えられる。
    fn ask(&mut self, request: &Request) -> Result<View, Error> {
        let mut view = self.scene.app.execute(request)?;
        // 片付けは、2 度出る。
        while let Ok(work) = self.works.try_recv() {
            view = self.scene.app.execute(work.run())?;
        }
        Ok(view)
    }

    fn import(&mut self, seed: u8) -> Result<View, Error> {
        let path = self.scene.folder.join(format!("{seed}.wav"));
        std::fs::write(
            &path,
            aoto_cases::wav(aoto_cases::Shape::MONO, &[seed; 100]),
        )
        .expect("wav");
        self.ask(&Request::AssetImport {
            path,
            into: None,
            seen: None,
            expected: ANY,
        })
    }

    /// ドライブへの保存を始めて、音を写し終える。返すのは、書くところ。
    fn copied(&mut self) -> Store {
        let request = save(Some(self.scene.folder.join("drive/new.aoto")));
        let seen = self.scene.app.ahead(&request).map(aoto_app::Ahead::read);
        let order = Order::with(&request, seen);
        let begun = self.scene.app.execute_apart(order).wait().expect("begun");
        let work = self.works.try_recv().expect("the copying");
        let finished = std::thread::scope(|scope| {
            let copying = scope.spawn(|| {
                WRITES.set(true);
                work.run()
            });
            copying.join().expect("joined")
        });
        let view = self.scene.app.execute(finished).expect("copied");
        assert!(view.started.is_some() && view.started == begun.started);
        self.scene.stores.try_recv().expect("the writing")
    }

    fn operations() -> usize {
        let mut own = Self::new();
        let store = own.copied();
        let before = own.scene.drive.done();
        let stored = std::thread::spawn(|| write(store)).join().expect("joined");
        own.scene.app.execute(stored).expect("saved");
        own.scene.drive.done() - before
    }
}

/// 曲 `path` の音が、すべてそろっているか。中身まで見る。
fn sounds_are_whole(path: &Path, count: usize) {
    let session = aoto_file::load(path).expect("a project");
    let contents = session.asset_contents();
    assert_eq!(contents.len(), count, "{}", path.display());
    let folder = aoto_file::AssetFolder::of_project(&Disk, path).expect("a folder");
    let states = folder.check(&Disk, &contents, aoto_file::Depth::Full);
    assert!(
        states.iter().all(|own| *own == aoto_file::AssetCheck::Ok),
        "{states:?}"
    );
}

/// 音を写し終えた保存が、書いているどこで止まっても、いまの曲の音は片付けられ、戻せ、取り込める。どれもドライブに触らず、
/// 保存の指す音は、どちらの場所でもそろっている。取り込んだ音は新しい場所にないので、曲は、そのときはもとの場所に残る。
#[test]
fn sounds_are_tidied_restored_and_imported_while_a_save_with_sounds_hangs_anywhere() {
    for at in 1..=Sounds::operations() {
        for imports in [false, true] {
            let case = format!("stopped at {at}, imports: {imports}");
            let mut own = Sounds::new();
            let store = own.copied();
            let (arrived, free) = own.scene.drive.stop_at(at);
            let writing = std::thread::spawn(|| write(store));
            arrived.recv_timeout(DEADLINE).expect("it hangs");

            let purged = own.ask(&Request::AssetPurge { expected: ANY });
            let report = purged.expect(&case).asset_report.expect("a report");
            let folder = report.moved_to.expect("something was tidied");
            let restored = own.ask(&Request::AssetRestore {
                folder: Some(folder),
                expected: ANY,
            });
            let report = restored.expect(&case).asset_report.expect("a report");
            assert_eq!(report.restored.len(), 1, "{case}");
            if imports {
                assert_eq!(own.import(4).expect(&case).assets.len(), 3);
            }
            assert_eq!(own.scene.drive.touched(), Vec::<String>::new(), "{case}");

            drop(free);
            let answer = own.scene.app.execute(writing.join().expect("joined"));
            let refused = matches!(&answer, Err(Error::Job(error))
                if matches!(**error, Error::SavedWithoutNewSounds { .. }));
            assert_eq!(refused, imports, "{case}: {:?}", answer.err());
            let (old, new) = (
                own.scene.here("own.aoto"),
                own.scene.folder.join("drive/new.aoto"),
            );
            let now = own.scene.app.document().path().map(Path::to_owned);
            assert_eq!(now.as_ref(), Some(if imports { &old } else { &new }));
            for path in [&old, &new] {
                sounds_are_whole(path, 2);
            }
            if imports {
                own.scene.save_through(None).expect("saved");
                sounds_are_whole(&old, 3);
            }
        }
    }
}
