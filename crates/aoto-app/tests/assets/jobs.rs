//! 仕事 (長い準備と、短い確定) を、ほかの依頼と織り合わせる。
//!
//! 準備は、テストのスレッドとは別のスレッドで進め、ファイルを読む・書く・書き出すところで止められる ([`Watched`])。
//! 「短い」は、時計ではなく、したことの量で見る: 止まっている準備を待たずに終わることと、音声の中身を
//! 1 バイトも読み書きしないこと。どちらも、ディスクが速くても遅くても同じ結果になる。

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use aoto_app::{App, Error, Finished, Stopped, Work};
use aoto_core::{asset_file_name, AssetSource, ClipContent, Command, Project};
use aoto_file::{Dir, Disk, Files, Identify, Identity};
use aoto_ipc::{
    FailureKind, FileIdentity, ImportTarget, JobId, JobState, Request, SliceBy, TableCutOrder,
    TableCycle, TableSource, View,
};
use aoto_props::{Op, Over};

use crate::studio::*;

/// 音声の中身を読み書きしていないと言える量 (プロジェクトファイルと記録は、これより小さい)。
const SMALL: u64 = 20_000;

/// 止まった準備を、テストが放すまで待つ、いちばん長い時間。過ぎたら、テストが準備を待ってしまっている。
const STUCK: Duration = Duration::from_secs(20);

thread_local! {
    /// 準備を進めているスレッドか。
    static PREPARING: Cell<bool> = const { Cell::new(false) };
}

/// 止めるところと、止まった・放したことを伝える口。
struct Stop {
    at: usize,
    arrived: Sender<()>,
    go: Receiver<()>,
}

#[expect(
    clippy::disallowed_types,
    reason = "準備を、テストとは別のスレッドで進めて、途中で止める"
)]
type Parking = Arc<std::sync::Mutex<Option<Stop>>>;

/// 確定の途中 (依頼を実行するスレッドが、次に記録へ書く直前) に、1 度だけすること。
#[expect(clippy::disallowed_types, reason = "テストの道具。App は持たない")]
type Between = Arc<std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>>;

/// 量を数え、準備を、決めた回数めの操作の直前で止めるファイルシステム。
#[derive(Clone, Default)]
pub struct Watched {
    /// 準備がした操作の数。
    steps: Arc<AtomicUsize>,
    stop: Parking,
    between: Between,
    /// 準備のほか (依頼を実行するスレッド) が、読み書きしたバイト数と、書き出しを待った回数。
    short_bytes: Arc<AtomicU64>,
    short_syncs: Arc<AtomicUsize>,
    /// 準備が、次に読むところで panic する。
    breaks: Arc<AtomicUsize>,
}

impl Watched {
    fn step(&self) {
        if !PREPARING.get() {
            return;
        }
        let step = self.steps.fetch_add(1, Ordering::SeqCst);
        let reached = self
            .stop
            .lock()
            .expect("lock")
            .take_if(|stop| stop.at == step);
        if let Some(Stop { arrived, go, .. }) = reached {
            arrived.send(()).expect("the test is waiting");
            go.recv_timeout(STUCK)
                .expect("テストが、止まっている準備を待っています");
        }
    }

    fn moved(&self, bytes: usize) {
        if !PREPARING.get() {
            self.short_bytes.fetch_add(bytes as u64, Ordering::SeqCst);
        }
    }

    /// 前に尋ねてから、依頼を実行するスレッドがしたこと。
    pub fn spent(&self) -> (u64, usize) {
        (
            self.short_bytes.swap(0, Ordering::SeqCst),
            self.short_syncs.swap(0, Ordering::SeqCst),
        )
    }
}

aoto_props::files!(Watched);
impl Over for Watched {
    fn around<T>(&self, _: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        self.step();
        act()
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.step();
        assert_eq!(
            self.breaks.swap(0, Ordering::SeqCst),
            0,
            "broken on purpose"
        );
        let read = Disk.read(file, buffer)?;
        self.moved(read);
        Ok(read)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.step();
        self.moved(bytes.len());
        if !PREPARING.get() {
            let between = self.between.lock().expect("lock").take();
            if let Some(act) = between {
                act();
            }
        }
        Disk.write(file, bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.step();
        if !PREPARING.get() {
            self.short_syncs.fetch_add(1, Ordering::SeqCst);
        }
        // 数えるだけで、待たない (電源が切れたときのことは `aoto-file/tests/durable` が見る)。
        let _ = file;
        Ok(())
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.step();
        if !PREPARING.get() {
            self.short_syncs.fetch_add(1, Ordering::SeqCst);
        }
        let _ = dir;
        Ok(())
    }
}

/// どの仕事か。仕事になる依頼のすべて。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Import,
    /// 2 つを、まとめて取り込む (1 つは、もうある中身)。
    Several,
    /// 取り込んで、打音の頭で切り分ける。
    Slice,
    /// プロジェクトの外の音から、表を切る。
    Cut,
    /// プロジェクトの音から、表を切る。
    CutOwn,
    Locate,
    Swap,
    Collect,
    Verify,
    Unused,
    Purge,
    Restore,
    SaveAs,
    Recover,
}

pub const KINDS: [Kind; 14] = [
    Kind::Import,
    Kind::Several,
    Kind::Slice,
    Kind::Cut,
    Kind::CutOwn,
    Kind::Locate,
    Kind::Swap,
    Kind::Collect,
    Kind::Verify,
    Kind::Unused,
    Kind::Purge,
    Kind::Restore,
    Kind::SaveAs,
    Kind::Recover,
];

/// 仕事 `kind` を始められる状態のアプリ。
pub struct Scene<F = Watched> {
    pub workspace: Workspace,
    pub app: App,
    pub works: Receiver<Work>,
    pub files: F,
    request: Request,
}

pub const FOLDER: &str = "songs/one.aoto.assets";

impl Scene {
    /// 量を数え、準備を止められるディスクの上の、[`Scene::on`]。
    pub fn new(kind: Kind, bytes: usize) -> Self {
        let scene = Self::on(kind, bytes, Watched::default());
        scene.files.spent();
        scene
    }
}

impl<F: Files + Clone + Send + Sync + 'static> Scene<F> {
    /// 音声ファイルを 2 つ使う、保存した曲 (`Recover` では、保存していない曲を残して落ちたあと)。
    pub fn on(kind: Kind, bytes: usize, files: F) -> Self {
        let workspace = Workspace::new("jobs");
        for (name, seed) in [("kick.wav", 1), ("hat.wav", 2), ("snare.wav", 3)] {
            let whole = long_wav(seed, bytes);
            // 値の変わらない音は、無音として断られる。
            let cut = matches!(kind, Kind::Cut | Kind::CutOwn);
            let whole = if cut { struck(whole) } else { whole };
            std::fs::write(workspace.at(name), whole).expect("wav");
        }
        let mut app = workspace.app_on(files.clone());
        // ほかの曲。音声ファイルを 1 つ使う。
        run(&mut app, &save(Some(workspace.at("songs/other.aoto"))));
        run(&mut app, &import(workspace.at("snare.wav")));
        run(&mut app, &save(None));
        run(&mut app, &Request::New { expected: ANY });
        if kind != Kind::Recover {
            run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
        }
        run(&mut app, &import(workspace.at("kick.wav")));
        run(&mut app, &import(workspace.at("hat.wav")));
        if kind == Kind::Recover {
            app.flush();
            drop(app);
            app = workspace.app_on(files.clone());
        } else {
            run(&mut app, &save(None));
        }
        let request = Self::request(kind, &workspace, &mut app);
        let (works, received) = channel();
        Self {
            app: app.with_worker(works),
            works: received,
            files,
            request,
            workspace,
        }
    }

    fn request(kind: Kind, workspace: &Workspace, app: &mut App) -> Request {
        let stored = |source: &str| {
            let bytes = std::fs::read(workspace.at(source)).expect("read");
            workspace
                .at(FOLDER)
                .join(asset_file_name(&Identity::of(&bytes)))
        };
        // どこからも使われていない音声ファイルを置く。
        let litter = || std::fs::copy(workspace.at("snare.wav"), stored("snare.wav"));
        match kind {
            Kind::Import => import(workspace.at("snare.wav")),
            Kind::Several => import_several(
                vec![workspace.at("snare.wav"), workspace.at("kick.wav")],
                None,
            ),
            Kind::Slice => {
                let whole = std::fs::read(workspace.at("snare.wav")).expect("read");
                std::fs::write(workspace.at("snare.wav"), struck(whole)).expect("write");
                run(app, &dispatch(Command::SceneAdd { name: "S".into() }));
                run(app, &save(None));
                import_into(workspace.at("snare.wav"), SLICED)
            }
            Kind::Cut | Kind::CutOwn => {
                run(app, &dispatch(Command::TrackAdd { name: "T".into() }));
                run(app, &save(None));
                table_cut(if kind == Kind::Cut {
                    TableSource::File {
                        path: workspace.at("snare.wav"),
                        seen: None,
                    }
                } else {
                    TableSource::Asset { asset: 1.into() }
                })
            }
            Kind::Locate => {
                std::fs::remove_file(stored("kick.wav")).expect("remove");
                locate(workspace.at("kick.wav"), false)
            }
            Kind::Swap => locate(workspace.at("snare.wav"), true),
            Kind::Collect => {
                let old = workspace.at("old.assets");
                std::fs::create_dir(&old).expect("dir");
                for source in ["kick.wav", "hat.wav"] {
                    let stored = stored(source);
                    let name = stored.file_name().expect("name");
                    std::fs::rename(&stored, old.join(name)).expect("rename");
                }
                Request::AssetCollect {
                    folder: old,
                    expected: ANY,
                }
            }
            Kind::Verify => Request::AssetVerify,
            Kind::Unused => {
                litter().expect("copy");
                Request::AssetUnused
            }
            Kind::Purge => {
                litter().expect("copy");
                PURGE
            }
            Kind::Restore => {
                litter().expect("copy");
                run(app, &PURGE);
                Request::AssetRestore {
                    folder: None,
                    expected: ANY,
                }
            }
            Kind::SaveAs => save(Some(workspace.at("songs/two.aoto"))),
            Kind::Recover => recover_first(app),
        }
    }

    /// 次に始める仕事の依頼を替える。
    pub fn ask(&mut self, request: Request) {
        self.request = request;
    }

    /// 仕事を始める。
    pub fn begin(&mut self) -> (JobId, Work) {
        let view = run(&mut self.app, &self.request.clone());
        let id = view.started.expect("a job");
        let work = self.works.try_recv().expect("the work");
        assert_eq!(work.job(), id);
        (id, work)
    }

    pub fn project(&self) -> Project {
        self.app.document().session().project().clone()
    }

    /// いま頼もうとしている依頼。
    pub fn asked(&self) -> Request {
        self.request.clone()
    }
}

impl Scene {
    /// 準備を別のスレッドで進め、`at` 番めの操作の直前で止める。そこまで行かずに終わったら `None`。
    pub fn park(&mut self, work: Work, at: usize) -> Result<Parked, Box<Finished>> {
        self.files.steps.store(0, Ordering::SeqCst);
        let (arrived, has_arrived) = channel();
        let (go, may_go) = channel();
        *self.files.stop.lock().expect("lock") = Some(Stop {
            at,
            arrived,
            go: may_go,
        });
        let running = prepare(work);
        // 止まらずに終わると、口が閉じる。
        let stop = Arc::clone(&self.files.stop);
        loop {
            if has_arrived.recv_timeout(Duration::from_millis(1)).is_ok() {
                return Ok(Parked { go, running });
            }
            if running.is_finished() {
                stop.lock().expect("lock").take();
                return Err(Box::new(running.join().expect("join")));
            }
        }
    }

    /// 仕事が通ったあとの、この仕事らしい結果。
    fn landed(&self, kind: Kind, view: &View) {
        let there = |name: &str| {
            let bytes = std::fs::read(self.workspace.at(name)).expect("read");
            asset_file_name(&Identity::of(&bytes))
        };
        let sources: Vec<&str> = view
            .project
            .assets
            .iter()
            .map(|asset| asset.source.name.as_str())
            .collect();
        let expected: &[&str] = match kind {
            Kind::Import | Kind::Slice => &["kick.wav", "hat.wav", "snare.wav"],
            Kind::Cut => &["kick.wav", "hat.wav", "snare table.wav"],
            Kind::CutOwn => &["kick.wav", "hat.wav", "kick table.wav"],
            Kind::Several => &["kick.wav", "hat.wav", "snare.wav", "kick.wav"],
            Kind::Swap => &["snare.wav", "hat.wav"],
            _ => &["kick.wav", "hat.wav"],
        };
        assert_eq!(sources, expected, "{kind:?}");
        assert!(
            states(view)
                .iter()
                .all(|state| *state == aoto_ipc::AssetStatus::Ok),
            "{kind:?}: {:?}",
            view.assets
        );
        let litter = self.workspace.at(FOLDER).join(there("snare.wav"));
        match kind {
            Kind::Unused => assert_eq!(report(view).unused.len(), 1),
            Kind::Purge => {
                assert_eq!(report(view).unused.len(), 1);
                assert!(!litter.exists());
            }
            Kind::Restore => assert!(litter.exists()),
            Kind::SaveAs => {
                assert_eq!(
                    view.path.as_deref(),
                    self.workspace.at("songs/two.aoto").to_str()
                );
                assert_eq!(self.workspace.wavs("songs/two.aoto.assets"), 2);
            }
            Kind::Recover => assert!(view.recovered.is_some()),
            Kind::Slice => {
                let track = view.project.tracks.last().expect("a track");
                assert!(track.pads.len() > 1, "{:?}", track.pads);
                assert!(track.clips.iter().any(Option::is_some));
            }
            Kind::Cut | Kind::CutOwn => {
                let made = view.table_cut.as_ref().expect("the cuts");
                assert_eq!(made.waves.len(), 3);
                assert_eq!(made.asset, view.project.assets.last().map(|own| own.id));
            }
            Kind::Import
            | Kind::Several
            | Kind::Locate
            | Kind::Swap
            | Kind::Collect
            | Kind::Verify => {}
        }
    }
}

/// 準備を、別のスレッドで進める。
#[expect(
    clippy::disallowed_methods,
    reason = "準備を、テストとは別のスレッドで進めて、途中で止める"
)]
fn prepare(work: Work) -> JoinHandle<Finished> {
    std::thread::spawn(move || {
        PREPARING.set(true);
        work.run()
    })
}

/// ファイルの操作の直前で止まっている準備。
pub struct Parked {
    go: Sender<()>,
    running: JoinHandle<Finished>,
}

impl Parked {
    /// 放して、終わりまで進める。
    pub fn finish(self) -> Finished {
        // もう待つのをやめていたら、ここで分かる。
        self.go.send(()).expect("the preparation is still waiting");
        self.running.join().expect("join")
    }
}

/// `bytes` バイトの中身の WAV。`seed` が違えば中身も違う。
pub fn long_wav(seed: u8, bytes: usize) -> Vec<u8> {
    aoto_cases::wav(aoto_cases::Shape::MONO, &vec![seed; bytes / 2 * 2])
}

/// 1 番めのトラックへ、500 フレームずつ、3 つ切る。
pub fn table_cut(source: TableSource) -> Request {
    Request::TableCut {
        order: TableCutOrder {
            source,
            track: 1.into(),
            start: None,
            end: None,
            cycle: TableCycle::Frames { frames: 500 },
            waves: 3,
            fade: 0.125,
            dry_run: false,
            outline: false,
        },
        expected: ANY,
    }
}

const SLICED: ImportTarget = ImportTarget::Sliced {
    scene: aoto_core::Ref::Position(1),
    by: SliceBy::Hits,
};

/// [`long_wav`] の `wav` を、長さは同じままで、1,000 フレームめから 4,800 フレームごとに、9 つまで打音のある音にする。
pub fn struck(mut wav: Vec<u8>) -> Vec<u8> {
    let (samples, _) = wav[44..].as_chunks_mut::<2>();
    for (at, sample) in samples.iter_mut().enumerate() {
        let hits = ((at + 3_800) / 4_800).min(9);
        *sample = [0_i16, 9_000][hits % 2].to_le_bytes();
    }
    wav
}

/// 作業フォルダにあるファイルすべてと、その中身。排他のためのファイル (残ってよい) は除く。
pub fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(dir).expect("list").flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if path.extension() != Some(OsStr::new("lock")) {
                let bytes = std::fs::read(&path).expect("read");
                found.insert(path, bytes);
            }
        }
    }
    found
}

/// 仕事が通らなかった、もとの理由。
pub fn cause(error: &Error) -> &Error {
    match error {
        Error::Job(cause) => cause,
        other => other,
    }
}

/// 仕事がやめになった理由。ほかの結果なら panic する。
pub fn why(result: Result<View, Error>) -> Stopped {
    let error = result
        .map(|view| view.sequence)
        .expect_err("it went through");
    match cause(&error) {
        Error::Cancelled { why } => *why,
        other => panic!("{other}"),
    }
}

const EDIT: Command = Command::TempoSet { bpm: 77.0 };

/// #109 の終わりの条件 1。準備が、ファイルを読む・書く途中で止まっていても、停止・編集・Undo・`show`・上書き保存は、
/// 待たずに終わる (待てば、[`STUCK`] で落ちる)。音声の中身は、そのあいだ、依頼を実行するスレッドからは読み書きされない。
#[test]
fn stop_edit_show_and_save_answer_while_a_job_is_inside_a_read_or_a_write() {
    for kind in KINDS {
        for at in [0, 1, 3] {
            let mut scene = Scene::new(kind, 200_000);
            let (id, work) = scene.begin();
            let Ok(parked) = scene.park(work, at) else {
                continue;
            };
            scene.files.spent();
            for request in [
                dispatch(Command::TransportStop),
                Request::Show,
                dispatch(EDIT),
                dispatch(Command::Undo),
            ] {
                let view = run(&mut scene.app, &request);
                assert_eq!(view.job.expect("the job").id, id, "{kind:?} {request:?}");
            }
            // 復旧用の記録に足した行だけ。
            assert!(scene.files.spent().0 < SMALL, "{kind:?}");
            if kind != Kind::Recover {
                run(&mut scene.app, &save(None));
                // プロジェクトファイルだけ。
                assert!(scene.files.spent().0 < SMALL, "{kind:?}");
            }
            let finished = parked.finish();
            let result = through(&mut scene.app, &scene.works, finished);
            if kind == Kind::Recover {
                // いまの文書を捨てることになるので、編集されたらやめる。
                assert_eq!(why(result), Stopped::Edited);
            } else {
                scene.landed(kind, &result.expect("landed"));
            }
        }
    }
}

/// 始めるのと確定するのは、短い: ファイルの大きさによらず、音声の中身を読み書きせず、書き出しを待つ回数も決まっている。
#[test]
fn beginning_and_committing_never_touch_the_contents_and_wait_for_few_syncs() {
    const BIG: usize = 3_000_000;
    for kind in KINDS {
        let mut scene = Scene::new(kind, BIG);
        let (_, work) = scene.begin();
        assert_eq!(scene.files.spent(), (0, 0), "{kind:?}: 始めるところ");
        let finished = prepare(work).join().expect("join");
        let view = scene.app.execute(finished).expect("commit");
        let (bytes, syncs) = scene.files.spent();
        assert!(
            bytes < SMALL,
            "{kind:?}: 確定が {bytes} バイトを読み書きしました"
        );
        assert!(
            syncs <= 8,
            "{kind:?}: 確定が {syncs} 回、書き出しを待ちました"
        );
        let view = match scene.works.try_recv() {
            // 片付けは、決めてから、もう 1 度準備する。
            Ok(work) => {
                let finished = prepare(work).join().expect("join");
                let view = scene.app.execute(finished).expect("moved");
                assert!(scene.files.spent().0 < SMALL, "{kind:?}: 移したあと");
                view
            }
            Err(_) => view,
        };
        scene.landed(kind, &view);
    }
}

/// #109 の終わりの条件 2。準備のあいだ (始まる前・途中・終わったあと) に、いまの文書が別のものに替わったら、
/// 仕事は、どちらの文書にも、どのファイルにも、何もしない。
#[test]
fn a_job_never_adds_a_reference_to_another_document() {
    let other = |scene: &Scene| open(scene.workspace.at("songs/other.aoto"));
    for kind in KINDS {
        for moment in ["before", "during", "after"] {
            for change in ["new", "open", "reopen", "quit"] {
                let mut scene = Scene::new(kind, 5_000);
                let (_, work) = scene.begin();
                let meanwhile = |scene: &mut Scene| {
                    match change {
                        "new" => drop(run(&mut scene.app, &Request::New { expected: ANY })),
                        "quit" => drop(run(
                            &mut scene.app,
                            &Request::Quit {
                                discard: true,
                                expected: ANY,
                            },
                        )),
                        _ => {
                            let request = other(scene);
                            run(&mut scene.app, &request);
                        }
                    }
                    if change == "reopen" && kind != Kind::Recover {
                        // 同じファイルを開き直しても、頼まれた文書とは別のもの。
                        run(&mut scene.app, &open(scene.workspace.at("songs/one.aoto")));
                    }
                    (scene.project(), tree(&scene.workspace.dir))
                };
                let (finished, (project, files)) = match moment {
                    "before" => {
                        let now = meanwhile(&mut scene);
                        (prepare(work).join().expect("join"), now)
                    }
                    "during" => match scene.park(work, 1) {
                        Ok(parked) => {
                            let (project, _) = meanwhile(&mut scene);
                            let finished = parked.finish();
                            // 書きかけは、止まっているあいだだけある。
                            (finished, (project, BTreeMap::new()))
                        }
                        Err(finished) => (*finished, meanwhile(&mut scene)),
                    },
                    _ => {
                        let finished = prepare(work).join().expect("join");
                        let (project, _) = meanwhile(&mut scene);
                        (finished, (project, BTreeMap::new()))
                    }
                };
                let label = format!("{kind:?} {moment} {change}");
                let expected = match change {
                    "quit" => Stopped::Quitting,
                    _ => Stopped::Replaced,
                };
                let before = scene.app.view();
                if kind == Kind::Restore && moment == "after" {
                    // 準備の中で、頼まれた文書のフォルダに、もう戻してある。参照は変わらない。
                    let view = scene.app.execute(finished).expect("put back");
                    assert_eq!(report(&view).restored.len(), 1, "{label}");
                    assert_eq!(scene.project(), project, "{label}");
                    assert_eq!(view.revision, before.revision, "{label}");
                    continue;
                }
                assert_eq!(why(scene.app.execute(finished)), expected, "{label}");
                let after = scene.app.view();
                assert_eq!(scene.project(), project, "{label}");
                assert_eq!(after.revision, before.revision, "{label}");
                assert_eq!(after.sequence, before.sequence, "{label}");
                assert_eq!(after.job, None, "{label}");
                let now = tree(&scene.workspace.dir);
                if !files.is_empty() {
                    assert_eq!(now, files, "{label}");
                }
                assert_no_leftovers(&now, &label);
            }
        }
    }
}

/// 書きかけと、その書き置きが、どこにもない。
pub fn assert_no_leftovers(files: &BTreeMap<PathBuf, Vec<u8>>, label: &str) {
    for path in files.keys() {
        let name = path.file_name().expect("name").to_string_lossy();
        assert!(
            !name.contains("aoto-tmp") && !name.contains("aoto-note"),
            "{label}: 書きかけが残りました: {}",
            path.display()
        );
    }
}

/// 別の場所に保存したら、もとの場所に置くはずだった音声ファイルは、いまの文書のものにならない。
/// 音声ファイルのない曲だけが、短い保存で場所を替えられる (あれば、保存も仕事で、仕事は 1 度に 1 つ)。
#[test]
fn an_import_is_dropped_when_the_project_is_saved_elsewhere_even_if_it_comes_back() {
    for comes_back in [false, true] {
        for saved_before in [false, true] {
            let workspace = Workspace::new("jobs-moved");
            let (works, received) = channel();
            let mut app = workspace.app().with_worker(works);
            if saved_before {
                run(&mut app, &save(Some(workspace.at("one.aoto"))));
            }
            run(&mut app, &import(workspace.at("kick.wav")));
            let finished = received.try_recv().expect("work").run();
            run(&mut app, &save(Some(workspace.at("two.aoto"))));
            if comes_back && saved_before {
                let overwrite =
                    Identity::of(&std::fs::read(workspace.at("one.aoto")).expect("read"));
                run(
                    &mut app,
                    &Request::Save {
                        path: Some(workspace.at("one.aoto")),
                        overwrite: Some(FileIdentity {
                            bytes: overwrite.bytes(),
                            sha256: overwrite.sha256(),
                        }),
                        expected: ANY,
                    },
                );
            }
            assert_eq!(why(app.execute(finished)), Stopped::Moved);
            assert_eq!(app.view().project.assets, []);
            assert_no_leftovers(&tree(&workspace.dir), "moved");
            for folder in ["one.aoto.assets", "two.aoto.assets"] {
                assert_eq!(workspace.wavs(folder), 0);
            }
        }
    }
}

/// 準備のあいだの編集は、そのまま残る。取り込みは、そのあとの 1 つの編集として入り、Undo で戻るのは取り込みだけ。
#[test]
fn an_import_lands_as_one_edit_after_the_edits_made_meanwhile() {
    let mut scene = Scene::new(Kind::Import, 5_000);
    let before = scene.app.view();
    let (id, work) = scene.begin();
    assert_eq!(
        scene.app.view().sequence,
        before.sequence,
        "始めただけでは、何も変わらない"
    );
    run(&mut scene.app, &dispatch(EDIT));
    let edited = run(
        &mut scene.app,
        &dispatch(Command::AssetRemove { asset: 2.into() }),
    );
    let view = scene.app.execute(work.run()).expect("landed");
    assert_eq!(view.revision.get(), edited.revision.get() + 1);
    assert_eq!(view.sequence, edited.sequence + 1);
    assert_eq!(view.project.assets.len(), 2);
    let undone = run(&mut scene.app, &dispatch(Command::Undo));
    assert_eq!(undone.project, edited.project);
    // 終わった仕事の結果は、あとからも同じ形で読める。いまの状態と一緒に。
    let status = run(&mut scene.app, &Request::JobStatus { job: id });
    assert_eq!(status.job.expect("job").state, JobState::Done);
    assert_eq!(status.project, undone.project);
}

/// 準備のあいだに、直そうとしていたアセットがなくなる・替わると、直さない。
#[test]
fn a_locate_is_dropped_when_its_asset_is_gone_or_already_another_file() {
    let other = AssetSource {
        name: "other.wav".to_owned(),
        content: Identity::of(b"other"),
        channels: 1,
        sample_rate: 48_000,
        frames: 1,
    };
    for kind in [Kind::Locate, Kind::Swap] {
        for command in [
            Command::AssetRemove { asset: 1.into() },
            Command::AssetReplace {
                asset: 1.into(),
                source: Box::new(other.clone()),
            },
        ] {
            let mut scene = Scene::new(kind, 5_000);
            let (_, work) = scene.begin();
            let finished = work.run();
            let edited = run(&mut scene.app, &dispatch(command));
            scene.app.execute(finished).expect_err("dropped");
            assert_eq!(scene.project(), *edited.project, "{kind:?}");
            assert_no_leftovers(&tree(&scene.workspace.dir), "retargeted");
        }
    }
}

/// 別の場所への保存は、確定するときの中身を書く。写したあとで増えた音声ファイルがあれば、保存しない
/// (保存先に、足りない音声ファイルを指すプロジェクトを作らない)。
#[test]
fn a_save_elsewhere_writes_what_is_there_at_the_end_but_never_without_its_audio() {
    let mut scene = Scene::new(Kind::SaveAs, 5_000);
    let (_, work) = scene.begin();
    let finished = work.run();
    run(&mut scene.app, &dispatch(EDIT));
    let view = scene.app.execute(finished).expect("saved");
    assert!(!view.dirty);
    let saved = aoto_file::load(&scene.workspace.at("songs/two.aoto")).expect("load");
    assert_eq!(saved.project(), &*view.project);
    assert!((view.project.tempo_at_start() - 77.0).abs() < 1e-9);

    let mut scene = Scene::new(Kind::SaveAs, 5_000);
    let (_, work) = scene.begin();
    let finished = work.run();
    let content = Identity::of(&std::fs::read(scene.workspace.at("snare.wav")).expect("read"));
    let source = AssetSource {
        name: "snare.wav".to_owned(),
        content,
        channels: 1,
        sample_rate: 48_000,
        frames: 2_500,
    };
    let more = Command::AssetAdd {
        source: Box::new(source),
    };
    run(&mut scene.app, &dispatch(more));
    scene
        .app
        .execute(finished)
        .expect_err("more assets than were copied");
    assert!(!scene.workspace.at("songs/two.aoto").exists());
    assert_eq!(scene.workspace.wavs("songs/two.aoto.assets"), 0);
}

/// 写しているあいだに、保存先にファイルができたら、置き換えずに断る。
#[test]
fn a_save_elsewhere_does_not_replace_a_file_that_appeared_meanwhile() {
    let mut scene = Scene::new(Kind::SaveAs, 5_000);
    let two = scene.workspace.at("songs/two.aoto");
    let (_, work) = scene.begin();
    let finished = work.run();
    std::fs::write(&two, "someone else's").expect("write");
    let error = scene.app.execute(finished).map(drop).expect_err("conflict");
    assert!(error.is_conflict(), "{error}");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Conflict);
    assert_eq!(std::fs::read(&two).expect("read"), b"someone else's");
    assert_no_leftovers(&tree(&scene.workspace.dir), "conflict");
}

/// #109 の終わりの条件 3。準備のどの操作の直前でやめても、終わってからやめても、書きかけも参照も残らず、
/// 作業フォルダは 1 バイトも変わらない。そのあと同じ依頼をすれば、通る。
#[test]
fn wherever_it_is_cancelled_neither_temporary_files_nor_references_remain() {
    for kind in KINDS {
        let mut last = false;
        let mut at = 0;
        while !last {
            let mut scene = Scene::new(kind, 5_000);
            let files = tree(&scene.workspace.dir);
            let before = scene.app.view();
            let (id, work) = scene.begin();
            let cancel = Request::JobCancel { job: Some(id) };
            let label = format!("{kind:?} を {at} 番めの操作でやめる");
            let (answer, finished) = match scene.park(work, at) {
                Ok(parked) => (scene.app.execute(&cancel), parked.finish()),
                Err(finished) => {
                    // 準備は、もう終わっている。
                    last = true;
                    (scene.app.execute(&cancel), *finished)
                }
            };
            at += 1;
            if let Ok(view) = answer {
                assert_eq!(view.job.expect("job").state, JobState::Cancelling);
            } else {
                // 戻しはじめたら、もうやめられない。そう言って断る。
                assert_eq!(kind, Kind::Restore, "{label}");
                let view = scene.app.execute(finished).expect("put back");
                scene.landed(kind, &view);
                continue;
            }
            assert_eq!(why(scene.app.execute(finished)), Stopped::Asked, "{label}");
            let after = scene.app.view();
            assert_eq!(after.project, before.project, "{label}");
            assert_eq!(after.revision, before.revision, "{label}");
            assert_eq!(
                (after.dirty, &after.path),
                (before.dirty, &before.path),
                "{label}"
            );
            assert_eq!(tree(&scene.workspace.dir), files, "{label}");
            let status = scene.app.execute(&Request::JobStatus { job: id });
            assert_eq!(why(status), Stopped::Asked, "{label}");

            let (_, work) = scene.begin();
            let view = through(&mut scene.app, &scene.works, work.run()).expect("again");
            scene.landed(kind, &view);
        }
        assert!(at > 1, "{kind:?}: 途中で止められるところがありません");
    }
}

/// 準備のどこで落ちても (後始末なし)、参照は増えず、書きかけは、次にそのフォルダへ書くときに片づく。
/// 残りうるのは、作った直後、書き留める前に落ちた、空の書きかけ 1 つだけ (誰のものか、あとからは言えない)。
#[test]
fn a_crash_during_the_preparation_adds_no_reference_and_the_next_import_cleans_up() {
    for left in 0..12 {
        let workspace = Workspace::new("jobs-crash");
        let files = Dying::healthy();
        let (works, received) = channel();
        let mut app = workspace.app_on(files.clone()).with_worker(works);
        run(&mut app, &save(Some(workspace.at("one.aoto"))));
        let saved = std::fs::read(workspace.at("one.aoto")).expect("read");
        run(&mut app, &import(workspace.at("kick.wav")));
        files.left.store(left, Ordering::SeqCst);
        let finished = received.try_recv().expect("work").run();
        drop((finished, app));
        assert_eq!(
            std::fs::read(workspace.at("one.aoto")).expect("read"),
            saved
        );

        let mut app = workspace.app();
        run(&mut app, &open(workspace.at("one.aoto")));
        let view = run(&mut app, &import(workspace.at("hat.wav")));
        assert_eq!(view.project.assets.len(), 1);
        let folder = tree(&workspace.at("one.aoto.assets"));
        let loose = folder.keys().filter(|path| {
            path.parent() == Some(&*workspace.at("one.aoto.assets"))
                && path.extension() != Some(OsStr::new("wav"))
        });
        let loose: Vec<_> = loose.collect();
        let unnoted = matches!(left, 2 | 3);
        assert_eq!(loose.len(), usize::from(unnoted), "{left}: {loose:?}");
        assert!(loose.iter().all(|path| folder[*path].is_empty()), "{left}");
    }
}

/// 仕事は 1 度に 1 つ。進んでいるあいだに頼まれた仕事は、何も変えずに断られ、どの仕事が進んでいるかが分かる。
/// やめるのも、名前の合う仕事だけ。
#[test]
fn one_job_runs_at_a_time_and_only_the_named_one_is_cancelled() {
    let mut scene = Scene::new(Kind::Verify, 5_000);
    let (id, work) = scene.begin();
    let before = scene.app.view();
    let elsewhere = save(Some(scene.workspace.at("songs/two.aoto")));
    for request in [
        import(scene.workspace.at("snare.wav")),
        locate(scene.workspace.at("snare.wav"), true),
        Request::AssetVerify,
        Request::AssetUnused,
        PURGE,
        elsewhere,
    ] {
        let error = scene.app.execute(&request).map(drop).expect_err("refused");
        assert!(
            matches!(error, Error::JobRunning { job, .. } if job == id),
            "{request:?}: {error}"
        );
        let refusal = aoto_app::refusal(&error);
        assert_eq!(refusal.kind, FailureKind::JobRunning);
        // 何が、どのドライブで進んでいるか。
        let song = scene.app.view().path.expect("saved");
        assert!(refusal.message.contains(&song), "{error}");
        let why = refusal.app.expect("a reason");
        assert!(
            matches!(&*why, aoto_ipc::AppReason::JobRunning { places, .. }
                if places.contains(&song)),
            "{why:?}"
        );
    }
    assert!(scene.works.try_recv().is_err());
    let other = Request::JobCancel {
        job: Some("0000000000000001.0".parse().expect("id")),
    };
    let error = scene
        .app
        .execute(&other)
        .map(drop)
        .expect_err("another job");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::NoSuchJob);
    assert_eq!(scene.app.view(), before);

    let view = scene.app.execute(work.run()).expect("verified");
    assert_eq!(view.job, None);
    let error = scene.app.execute(&Request::JobCancel { job: Some(id) });
    let error = error.map(drop).expect_err("it is over");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::NoSuchJob);
}

/// 進み具合は、戻らず、合計を超えず、通ったら合計ちょうどになる。
#[test]
fn progress_never_goes_back_or_past_the_end() {
    for kind in KINDS {
        let mut scene = Scene::new(kind, 200_000);
        let (id, mut work) = scene.begin();
        let mut last = 0;
        let mut at = 0;
        let finished = loop {
            match scene.park(work, at) {
                Ok(parked) => {
                    let job = scene.app.job().expect("job");
                    assert!(job.done_bytes >= last, "{kind:?}: {job:?}");
                    if let Some(total) = job.total_bytes {
                        assert!(job.done_bytes <= total, "{kind:?}: {job:?}");
                    }
                    last = job.done_bytes;
                    // 同じ仕事を、次の操作でもう 1 度止めることはできないので、はじめから。
                    let finished = parked.finish();
                    let done = scene.app.job().expect("job");
                    assert_eq!(
                        Some(done.done_bytes),
                        done.total_bytes,
                        "{kind:?}: {done:?}"
                    );
                    drop(scene.app.execute(finished).expect("landed"));
                    scene = Scene::new(kind, 200_000);
                    work = scene.begin().1;
                    at += 1;
                }
                Err(finished) => break finished,
            }
        };
        assert!(last > 0, "{kind:?}: 途中の進み具合が見えません ({id})");
        drop(finished);
    }
}

/// 仕事が押さえているフォルダは、ほかの aoto から片付けられない: 準備の途中でも、終わって確定を待っているあいだも。
#[test]
fn another_aoto_cannot_purge_the_folder_a_job_is_writing_to() {
    let mut scene = Scene::new(Kind::SaveAs, 5_000);
    let two = scene.workspace.at("songs/two.aoto");
    // 同じ場所を開いている、もう 1 つの aoto (保存先には、もう曲がある)。
    let mut other = App::with_recovery(
        aoto_core::Session::default(),
        &scene.workspace.at("r2"),
        |_| {},
    );
    let (_, work) = scene.begin();
    let finished = work.run();
    run(&mut other, &save(Some(two.clone())));
    let error = other.execute(&PURGE).map(drop).expect_err("in use");
    assert!(is_not_purged(&error), "{error}");
    drop(finished);
}

/// 準備が panic しても、仕事は失敗として終わり、次の仕事を始められる。渡す先がなければ、始まらなかったことになる。
#[test]
fn a_job_that_breaks_or_cannot_start_does_not_block_the_next_one() {
    let mut scene = Scene::new(Kind::Import, 5_000);
    let files = tree(&scene.workspace.dir);
    let (id, work) = scene.begin();
    scene.files.breaks.store(1, Ordering::SeqCst);
    let error = scene.app.execute(work.run()).map(drop).expect_err("broken");
    assert!(matches!(cause(&error), Error::JobBroke), "{error}");
    assert_eq!(tree(&scene.workspace.dir), files);
    scene
        .app
        .execute(&Request::JobStatus { job: id })
        .map(drop)
        .expect_err("it failed");
    let (_, work) = scene.begin();
    scene.app.execute(work.run()).expect("the next job");

    let Scene {
        mut app,
        works,
        request,
        ..
    } = scene;
    drop(works);
    let error = app.execute(&request).map(drop).expect_err("no worker");
    assert!(matches!(error, Error::NoWorker(_)), "{error}");
    assert_eq!(app.job(), None);
}

/// 中身の名前にもうあったファイルが、確かめたあとで (同じ長さの) 別の中身に替わったら、それを指す参照は足さない。
#[test]
fn a_destination_that_changed_after_it_was_checked_is_not_referenced() {
    let mut scene = Scene::new(Kind::Import, 5_000);
    let source = scene.workspace.at("snare.wav");
    let bytes = std::fs::read(&source).expect("read");
    let there = scene
        .workspace
        .at(FOLDER)
        .join(asset_file_name(&Identity::of(&bytes)));
    std::fs::write(&there, &bytes).expect("write");
    let (_, work) = scene.begin();
    let copied = work.prepare();
    let other = long_wav(9, 5_000);
    assert_eq!(other.len(), bytes.len());
    std::fs::write(&there, &other).expect("write");
    scene.app.execute(copied.placed()).expect_err("it changed");
    assert_eq!(scene.project().assets.len(), 2);
    assert_eq!(std::fs::read(&there).expect("read"), other);
    assert_no_leftovers(&tree(&scene.workspace.dir), "changed");
}

/// 写しているあいだに、フォルダが別のものに替わったら (名前は同じ)、写した先は、いまの文書のフォルダではない。
#[test]
fn a_folder_that_was_swapped_meanwhile_gets_no_reference() {
    let mut scene = Scene::new(Kind::Import, 5_000);
    let folder = scene.workspace.at(FOLDER);
    let (_, work) = scene.begin();
    let copied = work.prepare();
    std::fs::rename(&folder, scene.workspace.at("moved")).expect("rename");
    std::fs::create_dir(&folder).expect("dir");
    scene
        .app
        .execute(copied.placed())
        .expect_err("another folder");
    assert_eq!(scene.project().assets.len(), 2);
    assert_eq!(scene.workspace.wavs(FOLDER), 0);
    assert_no_leftovers(&tree(&scene.workspace.dir), "swapped");
}

/// 置いたあとで替わったフォルダには、気付かずに参照を足す。答えが、足りない音だと言う: 保存した曲の音を、あとで動かしたときと同じ。
#[test]
fn a_folder_that_was_swapped_after_the_sound_was_placed_is_told_in_the_answer() {
    let mut scene = Scene::new(Kind::Import, 5_000);
    let folder = scene.workspace.at(FOLDER);
    let (_, work) = scene.begin();
    let finished = work.run();
    std::fs::rename(&folder, scene.workspace.at("moved")).expect("rename");
    std::fs::create_dir(&folder).expect("dir");
    let view = scene.app.execute(finished).expect("added");
    assert_eq!(states(&view), [aoto_ipc::AssetStatus::Missing; 3]);
    assert_eq!(scene.workspace.wavs("moved"), 3);
    assert_no_leftovers(&tree(&scene.workspace.dir), "swapped later");
}

/// 使われているかは、移す直前に数え直す: 調べているあいだに使われはじめたファイルは、並べないし、移さない。
#[test]
fn a_file_that_came_into_use_during_the_survey_stays() {
    for kind in [Kind::Unused, Kind::Purge] {
        let mut scene = Scene::new(kind, 5_000);
        let bytes = std::fs::read(scene.workspace.at("snare.wav")).expect("read");
        let content = Identity::of(&bytes);
        let (_, work) = scene.begin();
        let finished = work.run();
        let source = AssetSource {
            name: "snare.wav".to_owned(),
            content,
            channels: 1,
            sample_rate: 48_000,
            frames: 2_500,
        };
        let used = Command::AssetAdd {
            source: Box::new(source),
        };
        run(&mut scene.app, &dispatch(used));
        let view = through(&mut scene.app, &scene.works, finished).expect("done");
        assert_eq!(report(&view).unused, [], "{kind:?}");
        let there = scene.workspace.at(FOLDER).join(asset_file_name(&content));
        assert!(there.exists(), "{kind:?}");
    }
}

/// やめると言われた準備は、残りを読まずに終わる。やめた理由は、最初のもの。
#[test]
fn a_cancelled_preparation_stops_reading_and_keeps_the_first_reason() {
    for kind in [Kind::Import, Kind::Verify, Kind::SaveAs, Kind::Purge] {
        let mut scene = Scene::new(kind, 4_000_000);
        let (_, work) = scene.begin();
        let Ok(parked) = scene.park(work, 4) else {
            panic!("{kind:?}: 4 回も読まずに終わりました");
        };
        run(&mut scene.app, &Request::JobCancel { job: None });
        run(&mut scene.app, &Request::New { expected: ANY });
        let finished = parked.finish();
        let steps = scene.files.steps.load(Ordering::SeqCst);
        // 止めたところの続きの 1 回と、書きかけの片付け。
        assert!(
            steps <= 9,
            "{kind:?}: やめたあとも、{steps} 回まで進みました"
        );
        assert_eq!(why(scene.app.execute(finished)), Stopped::Asked);
    }
}

/// 別の `App` が始めた仕事の結果は、進んでいる仕事のものとして受け取らない。
#[test]
fn a_result_of_another_job_is_dropped_and_the_running_job_goes_on() {
    let mut scene = Scene::new(Kind::Import, 5_000);
    let mut elsewhere = Scene::new(Kind::Import, 5_000);
    let (_, foreign) = elsewhere.begin();
    let (id, work) = scene.begin();
    let error = scene
        .app
        .execute(foreign.run())
        .map(drop)
        .expect_err("foreign");
    assert!(matches!(error, Error::NoSuchJob), "{error}");
    assert_eq!(scene.app.job().expect("still running").id, id);
    assert_no_leftovers(&tree(&elsewhere.workspace.dir), "foreign");
    let view = scene.app.execute(work.run()).expect("landed");
    scene.landed(Kind::Import, &view);
}

/// 名前を付けてから参照を書き留めるまでのあいだに、ほかの aoto が片付けようとしても、断られる。
/// (そのフォルダは、この取り込みが初めて作ったもの: それまで、誰も押さえていない。)
#[test]
fn a_purge_by_another_aoto_in_the_middle_of_a_commit_is_refused() {
    let workspace = Workspace::new("jobs-between");
    let files = Watched::default();
    let (works, received) = channel();
    let mut app = workspace.app_on(files.clone()).with_worker(works);
    let song = workspace.at("one.aoto");
    run(&mut app, &save(Some(song.clone())));
    let mut other = App::with_recovery(aoto_core::Session::default(), &workspace.at("r2"), |_| {});
    run(&mut other, &open(song));
    run(&mut app, &import(workspace.at("kick.wav")));
    let finished = received.try_recv().expect("work").run();
    let (said, heard) = channel();
    *files.between.lock().expect("lock") = Some(Box::new(move || {
        let purged = other.execute(&PURGE).map(drop);
        said.send(purged.map_err(|error| is_not_purged(&error)))
            .expect("send");
    }));
    app.execute(finished).expect("landed");
    assert_eq!(heard.try_recv().expect("the purge was tried"), Err(true));
    assert_eq!(workspace.wavs("one.aoto.assets"), 1);
}

/// 1 番めにオーディオトラックと、シーンが 2 つある曲で、空のスロットへの取り込みを始めるところ。
fn importing_to_a_slot() -> Scene {
    let mut scene = Scene::new(Kind::Import, 5_000);
    let name = || "L".to_owned();
    for command in [
        Command::AudioTrackAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::SceneAdd { name: name() },
    ] {
        run(&mut scene.app, &dispatch(command));
    }
    let path = scene.workspace.at("snare.wav");
    scene.ask(import_to(path, 1, 2));
    scene
}

fn place(scene: usize) -> Command {
    Command::ClipSetAudio {
        track: 1.into(),
        scene: scene.into(),
        asset: 1.into(),
        name: Some("first".to_owned()),
    }
}

/// 空のスロットへの取り込みは、参照とクリップを、1 つの編集として足す。Undo 1 回で両方が戻り、Redo で両方が、同じ ID で入る。
#[test]
fn an_import_to_a_slot_adds_the_reference_and_the_clip_as_one_edit() {
    let mut scene = importing_to_a_slot();
    let (_, work) = scene.begin();
    // 準備のあいだに並びが変わっても、置くのは、頼んだスロット。
    run(&mut scene.app, &dispatch(EDIT));
    let edited = run(
        &mut scene.app,
        &dispatch(Command::AssetRemove { asset: 2.into() }),
    );
    let view = scene.app.execute(work.run()).expect("landed");
    assert_eq!(view.revision.get(), edited.revision.get() + 1);
    let asset = view.project.assets.last().expect("an asset");
    assert_eq!(asset.source.name, "snare.wav");
    let [first, second] = view.project.tracks[0].clips.as_slice() else {
        panic!("two scenes");
    };
    assert!(first.is_none());
    let clip = second.as_ref().expect("a clip");
    assert_eq!(clip.name, "snare.wav");
    assert!(
        matches!(&clip.content, ClipContent::Audio(audio) if audio.asset == asset.id),
        "{clip:?}"
    );
    let undone = run(&mut scene.app, &dispatch(Command::Undo));
    assert_eq!(undone.project, edited.project);
    let redone = run(&mut scene.app, &dispatch(Command::Redo));
    assert_eq!(redone.project, view.project);
}

/// スロットが空でなくなったら、取り込みはそこでやめる。入っているクリップにも、参照にも、触らない。
#[test]
fn an_import_never_replaces_what_came_into_its_slot_meanwhile() {
    let track = || Command::TrackRemove { track: 1.into() };
    for (command, prepared) in [
        (place(2), false),
        (place(2), true),
        (track(), false),
        (track(), true),
    ] {
        let mut scene = importing_to_a_slot();
        let (_, work) = scene.begin();
        let mut work = Some(work);
        let mut prepare = || work.take().expect("once").run();
        let ready = prepared.then(&mut prepare);
        let edited = run(&mut scene.app, &dispatch(command));
        let job = scene.app.view().job.expect("still there");
        assert_eq!(job.state, JobState::Cancelling, "すぐに、やめはじめる");
        let finished = ready.unwrap_or_else(prepare);
        assert_eq!(why(scene.app.execute(finished)), Stopped::SlotLost);
        assert_eq!(scene.project(), *edited.project);
        assert_no_leftovers(&tree(&scene.workspace.dir), "slot");
    }
}

/// いちど埋まったスロットが、また空になっても、やめた取り込みは入らない。
#[test]
fn an_import_does_not_come_back_when_its_slot_is_emptied_again() {
    let mut scene = importing_to_a_slot();
    let (_, work) = scene.begin();
    let finished = work.run();
    run(&mut scene.app, &dispatch(place(2)));
    let undone = run(&mut scene.app, &dispatch(Command::Undo));
    assert_eq!(why(scene.app.execute(finished)), Stopped::SlotLost);
    assert_eq!(scene.project(), *undone.project);
}

/// 隣のスロットに入ったクリップや、並びの変わったトラックは、取り込みを止めない。
#[test]
fn an_import_finds_its_slot_after_other_tracks_and_clips_change() {
    let mut scene = importing_to_a_slot();
    let (_, work) = scene.begin();
    let track = scene.project().tracks[0].id;
    run(&mut scene.app, &dispatch(place(1)));
    run(
        &mut scene.app,
        &dispatch(Command::TrackRemove { track: 2.into() }),
    );
    let view = scene.app.execute(work.run()).expect("landed");
    let own = view.project.tracks.iter().find(|own| own.id == track);
    let clips = &own.expect("the track").clips;
    let names: Vec<_> = clips.iter().flatten().map(|clip| &clip.name).collect();
    assert_eq!(names, ["first", "snare.wav"]);
}

/// 前のトラックが消えて、頼んだトラックの番号が変わっても、置くのは、頼んだトラック。
#[test]
fn an_import_follows_its_track_when_an_earlier_one_goes_away() {
    let mut scene = importing_to_a_slot();
    let name = || "Second".to_owned();
    run(
        &mut scene.app,
        &dispatch(Command::AudioTrackAdd { name: name() }),
    );
    let target = scene.project().tracks.last().expect("a track").id;
    let position = scene.project().tracks.len();
    scene.ask(import_to(scene.workspace.at("snare.wav"), position, 2));
    let (_, work) = scene.begin();
    run(
        &mut scene.app,
        &dispatch(Command::TrackRemove { track: 1.into() }),
    );
    let view = scene.app.execute(work.run()).expect("landed");
    let with_clips: Vec<_> = view
        .project
        .tracks
        .iter()
        .filter(|track| track.clips.iter().any(Option::is_some))
        .map(|track| track.id)
        .collect();
    assert_eq!(with_clips, [target]);
}

/// 配れる ID か revision が足りなければ、音声ファイルを置く前に断る。
#[test]
fn an_import_without_room_for_its_edit_leaves_no_file() {
    const LAST: u64 = aoto_core::MAX_COUNTER;
    for (field, value, slot, lands) in [
        ("next_id", LAST, false, true),
        ("next_id", LAST, true, false),
        ("next_id", LAST - 1, true, true),
        ("next_id", LAST + 1, false, false),
        ("revision", LAST, false, false),
    ] {
        let mut scene = importing_to_a_slot();
        run(&mut scene.app, &save(None));
        let song = scene.workspace.at("songs/one.aoto");
        let text = std::fs::read_to_string(&song).expect("read");
        let mut file: serde_json::Value = serde_json::from_str(&text).expect("json");
        file["payload"][field] = value.into();
        std::fs::write(&song, file.to_string()).expect("write");
        run(
            &mut scene.app,
            &Request::Open {
                path: song,
                expected: ANY,
            },
        );
        if !slot {
            scene.ask(import(scene.workspace.at("snare.wav")));
        }
        let before = scene.workspace.wavs(FOLDER);
        let (_, work) = scene.begin();
        let landed = scene.app.execute(work.run()).is_ok();
        assert_eq!(landed, lands, "{field} {value} {slot}");
        let added = scene.workspace.wavs(FOLDER) - before;
        assert_eq!(added, usize::from(lands), "{field} {value} {slot}");
    }
}

/// 置けないスロットへの取り込みは、ファイルを読む前に断る。
#[test]
fn an_import_to_a_slot_that_cannot_take_it_reads_nothing() {
    let mut scene = importing_to_a_slot();
    run(&mut scene.app, &dispatch(place(2)));
    let before = scene.app.view();
    for (track, row) in [(1, 2), (2, 1), (9, 1), (1, 9)] {
        let path = scene.workspace.at("nowhere.wav");
        let error = scene.app.execute(&import_to(path, track, row));
        let error = error.map(|view| view.sequence).expect_err("refused");
        assert!(matches!(error, Error::Command(_)), "{error}");
        assert_eq!(scene.app.view().project, before.project);
        assert!(scene.app.view().job.is_none());
    }
}
