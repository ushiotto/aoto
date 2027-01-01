//! 音の書き出しの仕事 (`aoto_app::Exporting`): 頼まれたときの音を書き、やめられ、文書も再生も変えない。

#![cfg(test)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use aoto_app::{
    Acknowledged, App, AudioAsk, Disk, Document, Error, Exporting, Leveling, RenderError,
    Rendering, Sound, Span, WavFormat,
};
use aoto_core::{
    ActiveReport, Beats, ClipOrigin, Command, HostRef, Identity, LaneReport, LaunchMode,
    LaunchReport, LfoRate, LfoShape, LineHome, MixParam, Runtime, SceneRef, Session, SongPosition,
};
use aoto_file::{Before, ExportError, Identify as _, Progress};
use aoto_ipc::{
    AudioRefusal, AudioReport, ExportFormat, ExportOrder, ExportReport, ExportTail, ExportWhat,
    FileIdentity, Heard, JobId, JobKind, JobState, Request, StemSilence, StemsReport,
};
use aoto_pcm::Samples;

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
            counted: aoto_core::Beats::ZERO,
            moved: None,
        });
        (launch != CLOSED).then(|| LaunchReport {
            row: aoto_core::RowReport::default(),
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
            played_seconds: None,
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
    dir: aoto_cases::Folder,
}

impl Rig {
    /// トラック 1 に、音の違うクリップ 3 つ (シーン 1〜3。2 は toggle)。
    fn new(name: &str) -> Self {
        Self::of(name, Session::default())
    }

    /// 同じものを、空の `session` に。
    fn of(name: &str, session: Session) -> Self {
        let dir = aoto_cases::Folder::new(&format!("exports-{name}"));
        let (sender, works) = channel();
        let engine = Engine(Arc::new(AtomicU64::new(CLOSED)));
        let app = App::with_sound(session, engine.clone()).with_exporter(sender);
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
        self.start_with(what, ExportTail::NONE)
    }

    fn start_with(&mut self, what: ExportWhat, tail: ExportTail) -> Result<JobId, Error> {
        let order = ExportOrder {
            out: self.out(),
            what,
            tail,
            click: false,
            seed: None,
            sample_rate: 8_000,
            format: ExportFormat::F32,
            stems: false,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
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
        ExportWhat::SONG,
        scene(9),
    ] {
        assert!(rig.start(what.clone()).is_err(), "{what:?}");
        assert!(rig.app.export().is_none());
        assert!(rig.works.try_recv().is_err());
    }
    assert_eq!(rig.files(), [""; 0]);
}

/// トラック 1 の `beats` 拍の曲。
fn placed(rig: &mut Rig, beats: f64) {
    rig.run(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: SongPosition::START,
        length: Some(beats),
    });
}

/// 曲の、`from` からの範囲。
fn from(from: f64) -> ExportWhat {
    ExportWhat::Song {
        from: Some(SongPosition::Beats(from)),
        to: None,
    }
}

/// 範囲と余韻の誤りも、始める前に分かる。
#[test]
fn a_wrong_range_or_tail_is_refused_before_it_starts() {
    let mut rig = Rig::new("wrong-range");
    placed(&mut rig, 4.0);
    let seconds = |seconds| ExportTail::Seconds { seconds };
    let silent = |limit| ExportTail::Silent { limit };
    for (what, tail) in [
        (from(4.0), ExportTail::NONE),
        (from(-1.0), ExportTail::NONE),
        (from(f64::NAN), ExportTail::NONE),
        (ExportWhat::SONG, seconds(-1.0)),
        (ExportWhat::SONG, silent(f64::NAN)),
        (ExportWhat::SONG, silent(1.0e9)),
        (scene(1), seconds(f64::INFINITY)),
    ] {
        let refused = rig.start_with(what.clone(), tail);
        assert!(
            matches!(refused, Err(Error::Render(_))),
            "{what:?} {tail:?}"
        );
        assert!(rig.app.export().is_none());
    }
    assert_eq!(rig.files(), [""; 0]);
    rig.start_with(from(3.0), silent(1.0)).expect("started");
}

/// 終わりの拍がフレームの途中に来るテンポでも、余韻に、折り返した次の回の頭は混ざらない。
#[test]
fn the_next_round_of_a_loop_never_leaks_into_the_tail() {
    let mut rig = Rig::new("leak");
    rig.run(Command::TempoSet { bpm: 124.0 });
    let what = ExportWhat::Launched {
        scene: Some(1.into()),
        clips: Vec::new(),
        bars: 1.0,
    };
    let tail = ExportTail::Silent { limit: 1.0 };
    rig.start_with(what, tail).expect("started");
    let done = rig.works.recv().expect("the work").run();
    rig.app.execute(done).expect("written");
    // 8 kHz の 4 拍は 15,483.87 フレーム: 次の回は、15,483 フレームめに始まる。
    let sound = std::fs::read(rig.out()).expect("the file").split_off(44);
    let (frames, _) = sound.as_chunks::<8>();
    assert!(frames.len() >= 15_484);
    assert!(frames[..8_000].iter().any(|frame| *frame != [0; 8]));
    assert!(frames[15_483..].iter().all(|frame| *frame == [0; 8]));
}

/// 書き始める前の、鳴らして捨てるところも、進み具合に数える。やめると言われたら、書くところまで行かずに、そこで止まる。
#[test]
fn the_way_to_the_start_of_a_range_counts_and_can_be_cancelled() {
    let mut rig = Rig::new("range");
    let old = rig.export(scene(2));
    placed(&mut rig, 20.0);
    let session = rig.app.document().session();
    let out = rig.out();
    let render = |progress: &Arc<Progress>| {
        let order = Rendering {
            out: &out,
            span: Span::Song {
                from: Some(SongPosition::Beats(19.0)),
                to: None,
            },
            tail: ExportTail::NONE,
            click: false,
            sample_rate: 8_000,
            format: WavFormat::F32,
            stems: false,
            aim: Leveling::default(),
            dither: false,
        };
        let (from, before) = (
            (session.project(), None),
            Before::at(&aoto_file::Disk, &out),
        );
        let runtime = Runtime::default();
        order.write(Disk, from, &runtime, &Samples::NONE, (progress, before))
    };
    let progress = Arc::new(Progress::default());
    assert!(progress.cancel());
    let refused = render(&progress).expect_err("cancelled");
    assert!(matches!(refused, RenderError::File(ExportError::Cancelled)));
    // 120 BPM・8 kHz の 1 拍は 4,000 フレーム、1 フレームは 8 バイト。
    let total = 20 * 4_000 * 8 + 44;
    assert_eq!(progress.bytes(), (0, Some(total)));
    assert!(std::fs::read(&out).expect("the file") == old);
    assert_eq!(rig.files(), ["out.wav"]);

    let progress = Arc::new(Progress::default());
    assert_eq!(render(&progress).expect("written").mix.stats.frames, 4_000);
    assert_eq!(progress.bytes(), (total, Some(total)));
}

/// ステムも、書き始める前の、鳴らして捨てるところで止まる。何も残さない。
#[test]
fn stems_stop_on_the_way_to_the_start_of_a_range() {
    let mut rig = Rig::new("stems-range");
    placed(&mut rig, 20.0);
    let out = rig.dir.join("stems");
    let order = Rendering {
        out: &out,
        span: Span::Song {
            from: Some(SongPosition::Beats(19.0)),
            to: None,
        },
        tail: ExportTail::NONE,
        click: false,
        sample_rate: 8_000,
        format: WavFormat::F32,
        stems: true,
        aim: Leveling::default(),
        dither: false,
    };
    let progress = Arc::new(Progress::default());
    assert!(progress.cancel());
    let from = (rig.app.document().session().project(), None);
    let own = (&progress, Before::at(&aoto_file::Disk, &out));
    let refused = order.write(Disk, from, &Runtime::default(), &Samples::NONE, own);
    let refused = refused.expect_err("cancelled");
    assert!(matches!(refused, RenderError::File(ExportError::Cancelled)));
    let total = 2 * (20 * 4_000 * 8 + 44);
    assert_eq!(progress.bytes(), (0, Some(total)));
    assert_eq!(rig.files(), [""; 0]);
}

/// 起動したものの長さは、変化をたどって決める: 120 BPM の 1 小節 (2 秒) のあとの 60 BPM の 1 小節は 4 秒で、合わせて、120 BPM の 3 小節ぶん。
#[test]
fn the_length_of_an_export_goes_over_a_change_of_tempo() {
    let slower = aoto_core::TempoChange {
        at: aoto_core::Beats::from_f64(4.0).expect("beats"),
        bpm: aoto_core::Bpm::new(60.0).expect("a tempo"),
    };
    let song = Session::default().with_tempos(vec![slower]);
    let mut changing = Rig::of("slower", song.expect("in order"));
    let mut steady = Rig::new("as fast");
    let launched = |bars| ExportWhat::Launched {
        scene: Some(SceneRef::from(1)),
        clips: Vec::new(),
        bars,
    };
    for (own, same) in [(0.5, 0.5), (1.0, 1.0), (2.0, 3.0), (1.25, 1.5)] {
        let told = changing.export(launched(own)).len();
        assert_eq!(told, steady.export(launched(same)).len(), "{own} bars");
    }
}

/// 小節で言った長さは、曲の頭からの、本当の小節で数える: 4/4 が 1 小節、3/4 が 2 小節なら 10 拍で、4/4 の 2.5 小節と同じファイル。
#[test]
fn the_bars_of_an_export_are_the_bars_of_the_song() {
    let mut song = Session::default();
    song.dispatch(&Command::SignatureChangeSet {
        at: 4.0.into(),
        numerator: 3,
        denominator: 4,
    })
    .expect("a change");
    let mut changing = Rig::of("changing", song);
    let mut steady = Rig::new("steady");
    let launched = |bars| ExportWhat::Launched {
        scene: Some(SceneRef::from(1)),
        clips: Vec::new(),
        bars,
    };
    for (own, same) in [(0.5, 0.5), (1.0, 1.0), (3.0, 2.5), (1.5, 1.375)] {
        let told = changing.export(launched(own));
        assert!(told == steady.export(launched(same)), "{own} bars");
    }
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

/// ステムのレポートは、どのファイルが、どこへ行き、なぜ無音で、どこで割れ、どこで切れたかを言う。
#[test]
fn the_report_of_the_stems_says_what_became_of_each_track() {
    let mut rig = Rig::new("stems");
    // トラック 2 はグループ 3 の中、4 はリターン。
    let name = |own: &str| own.to_owned();
    rig.run(Command::TrackAdd { name: name("In") });
    rig.run(Command::GroupAdd { name: name("Bus") });
    rig.run(Command::ReturnAdd { name: name("Echo") });
    rig.run(Command::TrackSetOutput {
        track: 2.into(),
        group: Some(3.into()),
    });
    rig.run(Command::ClipSet {
        track: 2.into(),
        scene: 1.into(),
        name: name("C"),
    });
    // 0 dB を超える和音。
    for pitch in [40, 41, 42, 43, 44, 45] {
        rig.run(Command::NoteAdd {
            track: 2.into(),
            scene: 1.into(),
            pitch,
            start: 0.0,
            length: 4.0,
            velocity: 127,
        });
    }
    rig.run(Command::TrackSetMix {
        track: 2.into(),
        param: MixParam::VolumeDb,
        value: 6.0,
    });
    let mut at = 0;
    let mut export = |rig: &mut Rig, tail| -> (ExportReport, StemsReport) {
        at += 1;
        let order = ExportOrder {
            out: rig.dir.join(format!("stems {at}")),
            what: scene(1),
            tail,
            click: false,
            seed: None,
            sample_rate: 8_000,
            format: ExportFormat::I16,
            stems: true,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
        };
        let started = rig.app.execute(&Request::Export { order });
        assert!(started.expect("started").started.is_some());
        let done = rig.works.recv().expect("the work").run();
        let view = rig.app.execute(done).expect("written");
        let report = *view.exported.expect("a report");
        let stems = report.stems.clone().expect("the stems");
        (report, stems)
    };
    let cut = ExportTail::Seconds { seconds: 0.01 };

    let (_, plain) = export(&mut rig, ExportTail::NONE);
    let files: Vec<_> = plain.files.iter().map(|own| own.file.as_str()).collect();
    assert_eq!(plain.mix, "00 Master.wav");
    assert_eq!(
        files,
        ["01 T.wav", "02 In.wav", "03 Bus.wav", "04 Echo.wav"]
    );
    let tracks = &rig.app.document().session().project().tracks;
    let ids: Vec<_> = tracks.iter().map(|track| track.id).collect();
    assert_eq!(
        plain.files.iter().map(|own| own.track).collect::<Vec<_>>(),
        ids
    );
    let groups: Vec<_> = plain.files.iter().map(|own| own.group).collect();
    assert_eq!(groups, [None, Some(ids[2]), None, None]);
    assert!(!plain.mastered);
    // 聞こえないわけがあるときだけ、わけを言う。送られていないリターンは、ただ無音。
    assert!(plain.files.iter().all(|own| own.silenced.is_none()));
    assert_eq!(plain.files[3].peak_db, None);
    assert!(plain.files[1].samples_over_0db > 0, "{plain:?}");
    // 余韻のない書き出しは、切れたと言わない。
    assert!(plain.files.iter().all(|own| own.cut_off_db.is_none()));

    // マスターを絞ると、ミックスは割れも切れもしないのに、ステムは割れて切れる。
    rig.run(Command::MasterSetVolume { volume_db: -60.0 });
    let (mix, quiet) = export(&mut rig, cut);
    assert_eq!((mix.samples_over_0db, mix.cut_off_db), (0, None));
    assert!(quiet.mastered);
    assert!(quiet.files[1].samples_over_0db > 0);
    assert!(quiet.files[1].cut_off_db.is_some(), "{quiet:?}");
    rig.run(Command::MasterSetVolume { volume_db: 0.0 });

    // つまみが 0 dB でも、線が動かしていれば、ミックスだけが違う。
    rig.run(Command::EnvelopeSet {
        track: HostRef::Master,
        scene: LineHome::Song,
        target: "track_mix/volume_db".parse().expect("a target"),
        points: vec!["0:-60".parse().expect("a point")],
    });
    let (mix, faded) = export(&mut rig, cut);
    assert_eq!(mix.samples_over_0db, 0);
    assert!(faded.mastered && faded.files[1].samples_over_0db > 0);
    rig.run(Command::EnvelopeClear {
        track: HostRef::Master,
        scene: LineHome::Song,
        target: "track_mix/volume_db".parse().expect("a target"),
    });

    // LFO が動かしていても、ミックスだけが違う。量が 0 の先と、先のない LFO は、何も変えない。
    rig.run(Command::LfoAdd {
        track: HostRef::Master,
        shape: LfoShape::Square,
        rate: LfoRate::Beats(256.0),
    });
    let depth = |depth| Command::LfoSetDepth {
        track: HostRef::Master,
        lfo: 1.into(),
        target: "track_mix/volume_db".parse().expect("a target"),
        depth,
    };
    let (_, still) = export(&mut rig, cut);
    assert!(!still.mastered);
    rig.run(depth(0.0));
    let (level, still) = export(&mut rig, cut);
    assert!(!still.mastered);
    assert!(level.samples_over_0db > 0);
    // 四角の頭の半分は上。逆の向きに、いっぱいに引く。
    rig.run(depth(-1.0));
    let (mix, swayed) = export(&mut rig, cut);
    assert_eq!(mix.samples_over_0db, 0);
    assert!(swayed.mastered && swayed.files == still.files, "{swayed:?}");
    rig.run(Command::LfoRemove {
        track: HostRef::Master,
        lfo: 1.into(),
    });

    rig.run(Command::TrackSetMute {
        track: 1.into(),
        muted: true,
    });
    rig.run(Command::TrackSetSolo {
        track: 1.into(),
        soloed: true,
    });
    let (_, silent) = export(&mut rig, cut);
    let why: Vec<_> = silent.files.iter().map(|own| own.silenced).collect();
    let solo = Some(StemSilence::Solo);
    assert_eq!(why, [Some(StemSilence::Muted), solo, solo, None]);
    assert!(silent.files.iter().all(|own| own.peak_db.is_none()));

    // オフなら、ほかのわけより先に、そう言う。
    rig.run(Command::TrackSetOff {
        track: 1.into(),
        off: true,
    });
    let (_, silent) = export(&mut rig, cut);
    assert_eq!(silent.files[0].silenced, Some(StemSilence::Off));
    assert_eq!(silent.files[1].silenced, solo);
}

/// 復旧用のフォルダには、書き出さない (aoto が自分で片付けるところ)。ステムのフォルダも。中のフォルダでも、始める前に断る。
#[test]
fn nothing_is_exported_into_the_recovery_folder() {
    let mut rig = Rig::new("recovery");
    let recovery = rig.dir.join("recovery");
    let inside = recovery.join("inside");
    std::fs::create_dir_all(&inside).expect("dir");
    let (sender, works) = channel();
    let session = rig.app.document().session().clone();
    let app = App::with_sound_and_recovery(session, rig.engine.clone(), Ok(&recovery));
    rig.app = app.with_exporter(sender);
    let order = |out: PathBuf, stems| ExportOrder {
        out,
        what: scene(1),
        tail: ExportTail::NONE,
        click: false,
        seed: None,
        sample_rate: 8_000,
        format: ExportFormat::F32,
        stems,
        normalize: None,
        lufs: None,
        true_peak: None,
        dither: false,
    };
    for (folder, stems) in [(&recovery, false), (&inside, false), (&inside, true)] {
        let order = order(folder.join(if stems { "new" } else { "out.wav" }), stems);
        let refused = rig.app.execute(&Request::Export { order });
        let refused = refused.map(drop).expect_err("the recovery folder");
        let is_managed = matches!(refused, Error::File(aoto_file::FileError::Managed { .. }));
        assert!(is_managed, "{refused:?}");
    }
    assert!(works.try_recv().is_err());
    assert_eq!(std::fs::read_dir(&inside).expect("list").count(), 0);
    let order = order(rig.dir.join("new"), true);
    rig.app
        .execute(&Request::Export { order })
        .expect("beside it");
}
