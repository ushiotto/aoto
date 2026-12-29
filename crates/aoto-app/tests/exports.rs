//! 音の書き出しの仕事 (`aoto_app::Exporting`): 頼まれたときの音を書き、やめられ、文書も再生も変えない。

#![cfg(test)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use aoto_app::{
    Acknowledged, App, AudioAsk, Document, Error, Exporter, Exporting, RenderError, Sound,
};
use aoto_core::{
    ActiveReport, Beats, ClipOrigin, Command, Identity, LaneReport, LaunchMode, LaunchReport,
    SceneRef, Session,
};
use aoto_file::{ExportError, Identify as _};
use aoto_ipc::{
    AudioRefusal, AudioReport, ExportFormat, ExportOrder, ExportWhat, FileIdentity, Heard, JobId,
    JobKind, JobState, Request,
};

struct Thread(Sender<Exporting>);

impl Exporter for Thread {
    fn start(&mut self, export: Exporting) -> Result<(), String> {
        self.0.send(export).map_err(|error| error.to_string())
    }
}

/// 音声の流れが開いていないエンジン ([`Engine`])。
const CLOSED: u64 = u64::MAX;

/// トラック 1 で鳴っている起動の世代だけを報告する、音の代わり。そこまでの依頼を当てている。0 なら、まだ何も当てていない。
#[derive(Clone)]
struct Engine(Arc<AtomicU64>);

impl Engine {
    fn report(&self, document: &Document) -> Option<LaunchReport> {
        let launch = self.0.load(Ordering::SeqCst);
        let track = document.session().project().tracks.first()?.id;
        let active = (launch > 0).then_some(ActiveReport {
            launch,
            origin: ClipOrigin::SONG_START,
            moved: None,
        });
        (launch != CLOSED).then(|| LaunchReport {
            applied: launch,
            lanes: vec![LaneReport {
                song: None,
                track,
                active,
                queued: None,
            }],
        })
    }
}

impl Sound for Engine {
    fn publish(&mut self, _: &Document) {}
    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        panic!("音声の依頼はしない")
    }
    fn launches(&self, document: &Document) -> Acknowledged {
        let report = self.report(document);
        Acknowledged {
            idle: report.is_none(),
            report: report.unwrap_or_default(),
        }
    }
    fn playhead(&self, document: &Document) -> Option<Heard> {
        Some(Heard {
            launches: self.report(document)?,
            position: Beats::ZERO,
            rolling: true,
            count_in_left: None,
            at_ms: 0,
            unix_ms: 0,
            grain_ms: 1,
            pending: false,
        })
    }
}

struct Rig {
    app: App,
    works: Receiver<Exporting>,
    engine: Engine,
    dir: PathBuf,
}

impl Rig {
    /// トラック 1 に、音の違うクリップ 3 つ (シーン 1〜3。2 は toggle)。
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-exports-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let (sender, works) = channel();
        let engine = Engine(Arc::new(AtomicU64::new(CLOSED)));
        let app = App::with_sound(Session::default(), engine.clone()).with_exporter(Thread(sender));
        let mut rig = Self {
            app,
            works,
            engine,
            dir,
        };
        rig.run(Command::TrackAdd {
            name: "T".to_owned(),
        });
        for (scene, pitch) in [(1, 36), (2, 48), (3, 60)] {
            rig.run(Command::SceneAdd {
                name: "S".to_owned(),
            });
            rig.run(Command::ClipSet {
                track: 1.into(),
                scene: scene.into(),
                name: "C".to_owned(),
            });
            rig.run(Command::NoteAdd {
                track: 1.into(),
                scene: scene.into(),
                pitch,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            });
        }
        rig.run(Command::ClipSetLaunchMode {
            track: 1.into(),
            scene: 2.into(),
            mode: LaunchMode::Toggle,
        });
        rig
    }

    fn run(&mut self, command: Command) {
        self.app
            .execute(&Request::dispatch(command))
            .expect("the command");
    }

    fn launch(&mut self, scene: usize) {
        self.run(Command::ClipLaunch {
            track: 1.into(),
            scene: scene.into(),
        });
    }

    fn out(&self) -> PathBuf {
        self.dir.join("out.wav")
    }

    fn start(&mut self, what: ExportWhat) -> Result<JobId, Error> {
        let order = ExportOrder {
            out: self.out(),
            what,
            click: false,
            seed: None,
            sample_rate: 8_000,
            format: ExportFormat::F32,
        };
        let view = self.app.execute(&Request::Export { order })?;
        assert!(view.exported.is_none());
        Ok(view.started.expect("a job"))
    }

    /// 書き出して、書かれたもの。
    fn export(&mut self, what: ExportWhat) -> Vec<u8> {
        self.start(what).expect("started");
        let done = self.works.recv().expect("the work").run();
        let view = self.app.execute(done).expect("written");
        assert!(view.exported.is_some());
        std::fs::read(self.out()).expect("the file")
    }

    fn files(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.dir).expect("list").flatten();
        entries
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn scene(scene: usize) -> ExportWhat {
    ExportWhat::Launched {
        scene: Some(SceneRef::from(scene)),
        clips: Vec::new(),
        bars: 0.25,
    }
}

const PLAYING: ExportWhat = ExportWhat::Playing { bars: 0.25 };

/// 頼んだあとの編集・Undo・別のプロジェクトは、書かれる音を変えない。書き出しも、文書と再生を変えない。
#[test]
fn edits_during_an_export_change_nothing_in_it() {
    let mut rig = Rig::new("edits");
    let plain = rig.export(scene(1));
    let before = rig.app.view();
    rig.start(scene(1)).expect("started");
    assert_eq!(rig.app.view().sequence, before.sequence);
    rig.run(Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 80,
        start: 0.0,
        length: 1.0,
        velocity: 127,
    });
    rig.app
        .execute(&Request::dispatch(Command::Undo))
        .expect("undo");
    rig.run(Command::TrackRemove { track: 1.into() });
    let new = Request::New {
        expected: aoto_ipc::Expected::NOTHING,
    };
    rig.app.execute(&new).expect("another project");
    let document = rig.app.document().clone();
    let done = rig.works.recv().expect("the work").run();
    rig.app.execute(done).expect("written");
    assert_eq!(rig.app.document(), &document);
    assert!(std::fs::read(rig.out()).expect("the file") == plain);
}

/// 進んでいる書き出しは、どの答えにも出る。2 つめは断られ、名指しでやめると、すぐに答え、前のファイルが残る。
/// 名前のない「やめる」は、書き出しをやめない。
#[test]
fn a_cancelled_export_leaves_the_old_file_and_the_next_one_waits_for_the_thread() {
    let mut rig = Rig::new("cancel");
    let old = rig.export(scene(1));
    let id = rig.start(scene(2)).expect("started");
    let work = rig.works.recv().expect("the work");
    let job = rig.app.view().export.expect("shown");
    assert_eq!(
        (job.id, job.kind, job.state),
        (id, JobKind::Export, JobState::Running)
    );
    let refused = rig.start(scene(3)).expect_err("one at a time");
    assert!(matches!(refused, Error::ExportRunning { job } if job == id));
    let cancel = |job| Request::JobCancel { job };
    assert!(rig.app.execute(&cancel(None)).is_err());
    assert!(rig.app.view().export.is_some());
    let view = rig.app.execute(&cancel(Some(id))).expect("cancelled");
    assert!(view.export.is_none());
    assert!(rig.app.is_exporting(), "スレッドは、まだ返っていない");
    let ended = rig.app.tend_lanes(std::time::Duration::ZERO);
    assert_eq!(ended.iter().map(|own| own.0).collect::<Vec<_>>(), [id]);

    // 次の頼みは、スレッドが返ってから渡る。
    let next = rig.start(scene(3)).expect("queued");
    assert!(rig.works.try_recv().is_err());
    assert!(rig.app.execute(work.run()).is_err());
    assert!(std::fs::read(rig.out()).expect("the file") == old);
    assert_eq!(rig.files(), ["out.wav"]);
    let done = rig.works.recv().expect("the next").run();
    assert_eq!(done.job(), next);
    rig.app.execute(done).expect("written");
    assert!(std::fs::read(rig.out()).expect("the file") != old);
    assert!(!rig.app.is_exporting());
    let status = rig.app.execute(&Request::JobStatus { job: next });
    let status = status.expect("remembered");
    assert!(status.exported.is_some());
    assert_eq!(status.export.expect("the job").state, JobState::Done);
}

/// アプリが止まっていると言われるのは、スレッドが長く答えないとき。書き出しは、何分かかっても、そうみなさない。
#[test]
fn a_long_export_is_never_given_up() {
    let mut rig = Rig::new("long");
    let id = rig.start(scene(1)).expect("started");
    for tick in 0..2_000 {
        let now = std::time::Duration::from_millis(tick * 50);
        assert!(rig.app.tend_lanes(now).is_empty());
    }
    assert_eq!(rig.app.export().expect("still going").id, id);
}

/// 長さ・レートの誤りは、始める前に分かる。
#[test]
fn a_wrong_order_is_refused_before_it_starts() {
    let mut rig = Rig::new("wrong");
    for what in [
        ExportWhat::Playing { bars: 0.0 },
        ExportWhat::Playing { bars: 1.0e9 },
        ExportWhat::Song { tail: 0.0 },
        scene(9),
    ] {
        assert!(rig.start(what.clone()).is_err(), "{what:?}");
        assert!(rig.app.export().is_none());
        assert!(rig.works.try_recv().is_err());
    }
    assert_eq!(rig.files(), [""; 0]);
}

/// #282: A を押し、toggle の B、もう一度 B。A が待っていただけなら、何も鳴らない。もう鳴っていたなら、A が鳴り続ける。
#[test]
fn what_is_playing_is_what_the_app_will_play() {
    let mut rig = Rig::new("playing");
    let one = rig.export(scene(1));
    let two = rig.export(scene(2));
    assert!(one != two);
    // 何も起動していなければ、無音を書かずに断る。
    let nothing = |rig: &mut Rig| {
        let refused = rig.start(PLAYING).expect_err("nothing to play");
        matches!(refused, Error::Render(RenderError::NothingLaunched))
    };
    assert!(nothing(&mut rig));
    let sound = Arc::clone(&rig.engine.0);
    let hears = |launch| sound.store(launch, Ordering::SeqCst);
    rig.run(Command::TransportStart);
    hears(0);
    rig.launch(1);
    assert!(rig.export(PLAYING) == one);
    rig.launch(2);
    assert!(rig.export(PLAYING) == two);
    rig.launch(2);
    assert!(nothing(&mut rig), "置き換えられた起動が書き出された");
    hears(1);
    assert!(rig.export(PLAYING) == one, "鳴っているものが書き出されない");
}

/// 書き出しているあいだに、その先へプロジェクトを保存したら、保存したほうが残る。先に何かが置いてあっても、なくても。
#[test]
fn a_project_saved_onto_the_target_of_an_export_stays() {
    for occupied in [false, true] {
        let mut rig = Rig::new("save-as");
        if occupied {
            rig.export(scene(2));
        }
        rig.start(scene(1)).expect("started");
        let work = rig.works.recv().expect("the work");
        let there = std::fs::read(rig.out()).ok();
        let request = Request::Save {
            path: Some(rig.out()),
            overwrite: there.map(|bytes| FileIdentity {
                bytes: bytes.len() as u64,
                sha256: Identity::of(&bytes).sha256(),
            }),
            expected: aoto_ipc::Expected::NOTHING,
        };
        rig.app.execute(&request).expect("saved");
        let saved = std::fs::read(rig.out()).expect("the project");
        let refused = rig.app.execute(work.run()).expect_err("the file changed");
        let Error::Job(why) = &refused else {
            panic!("{refused:?}");
        };
        let changed = Error::Render(RenderError::File(ExportError::Changed { path: rig.out() }));
        assert_eq!(why.to_string(), changed.to_string());
        assert!(std::fs::read(rig.out()).expect("the project") == saved);
    }
}
