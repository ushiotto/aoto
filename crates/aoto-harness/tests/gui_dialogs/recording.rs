//! 録音の画面の台本: 本物の `App` に録音させ、デバイスの側と書くスレッドの側は、1 ブロックずつ手で進める (デバイスは開かない)。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use aoto_app::{AudioAsk, Document, InputEnd, Scribe, Scribing, Sound};
use aoto_core::{Beats, Generation, RecordEdge, SampleFrame, TakeEnd};
use aoto_engine::meters::{Board, Gauge};
use aoto_ipc::{
    AudioRefusal, AudioRefusalReason, AudioReport, RecordState, SlotRef, StoredTakeState, TakeFate,
};
use aoto_recording::{
    record, Format, Husk, InputSide, Microphone, OutputSide, Pick, Reel, Speaker,
};

use super::{
    expecting, json, run, step, whole, App, Command, Place, Request, Session, Value, View,
};
use super::{Holding, JOBS, LAST_NIGHT_MS, NOW};

const RATE: u32 = 48_000;
const BLOCK: u16 = 480;
/// 台本に出す、テイクの名前の、起動ごとに変わるところ。
const TAKES: &str = "00000000000000d1";
/// 読めないテイクの名前。
const BROKEN: &str = "00000000000000d0.4";
/// 録っている音。
const TONE: f32 = 0.25;

/// デバイスの側: 開いている入力と出力。
#[derive(Default)]
struct Device {
    input: Option<InputSide>,
    output: Option<OutputSide>,
    failure: Option<AudioRefusal>,
    xruns: u32,
}

type Shared<T> = Arc<Mutex<T>>;

struct Fake(Shared<Device>);

impl Sound for Fake {
    fn publish(&mut self, _: &Document) {}

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn start_recording(&mut self, _: &Document) -> Result<Reel, AudioRefusal> {
        let (input, output, reel) = record(Format {
            channels: 1,
            pick: Pick { first: 0, count: 1 },
            input_rate: RATE,
            output_rate: RATE,
            offset: 0,
        });
        let mut device = self.0.lock().expect("lock");
        device.input = Some(input);
        device.output = Some(output);
        Ok(reel)
    }

    fn stop_recording(&mut self) {}

    fn end_recording(&mut self, _: Husk) -> InputEnd {
        let mut device = self.0.lock().expect("lock");
        device.input = None;
        device.output = None;
        InputEnd {
            refusal: device.failure.take(),
            xruns: std::mem::take(&mut device.xruns),
        }
    }
}

/// 書くスレッドの代わり。
struct Pen(Shared<Option<Scribing>>);

impl Scribe for Pen {
    fn start(&mut self, scribing: Scribing) -> Result<(), Box<Scribing>> {
        *self.0.lock().expect("lock") = Some(scribing);
        Ok(())
    }
}

struct Studio {
    place: Place,
    app: App,
    device: Shared<Device>,
    pen: Shared<Option<Scribing>>,
    /// 進めたブロックの数 (時計)。
    block: u64,
    /// 録音するトラックとシーンの番号 (どちらも、足したもの)。
    track: usize,
    scene: usize,
}

impl Studio {
    /// デモに、録音の対象にしたオーディオトラック `track` と、空のシーン `scene` を足した曲。
    fn new(name: &str, track: &str, scene: &str) -> Self {
        let mut place = Place::new(name);
        let device = Shared::<Device>::default();
        let pen = Shared::<Option<Scribing>>::default();
        let app = App::with_sound_and_recovery(
            Session::demo(),
            Fake(Arc::clone(&device)),
            Ok(&place.recovery()),
        )
        .with_scribe(Pen(Arc::clone(&pen)));
        place.name_run(&app.view().document.to_string(), NOW);
        let project = app.view().project;
        let (at, last) = (project.tracks.len() + 1, project.scenes.len() + 1);
        let mut studio = Self {
            place,
            app,
            device,
            pen,
            block: 0,
            track: at,
            scene: last,
        };
        for command in [
            Command::AudioTrackAdd {
                name: track.to_owned(),
            },
            Command::SceneAdd {
                name: scene.to_owned(),
            },
            Command::TrackSetArm {
                track: at.into(),
                armed: true,
            },
        ] {
            studio.edit(command);
        }
        studio
    }

    fn edit(&mut self, command: Command) {
        let expected = expecting(&self.app.view());
        let request = Request::Dispatch {
            command,
            expected,
            gesture: None,
        };
        run(&mut self.app, &request);
    }

    /// `track` で、入力の音をいつも聞くことにしてある曲。
    fn monitored(name: &str, track: &str, scene: &str) -> Self {
        let mut studio = Self::new(name, track, scene);
        studio.edit(Command::TrackSetMonitor {
            track: studio.track.into(),
            monitor: aoto_core::Monitor::In,
        });
        studio
    }

    /// 録音するスロット (画面が送るのと同じく、ID で指す)。
    fn slot(&self) -> SlotRef {
        let project = self.app.view().project;
        SlotRef {
            track: project.tracks[self.track - 1].id.into(),
            scene: project.scenes[self.scene - 1].id.into(),
        }
    }

    fn start(&mut self) {
        let (slot, expected) = (self.slot(), expecting(&self.app.view()));
        let started = run(
            &mut self.app,
            &Request::RecordStart {
                slot,
                quantize: None,
                expected,
            },
        );
        let take = started.recording.expect("a recording").take;
        self.place.name_run(&take, TAKES);
    }

    /// `blocks` ブロックぶん、流れと書く側を進める。`edge` は、最初のブロックの頭の印。`heard` が無ければ、入力は届かない。
    fn roll(&mut self, blocks: u64, mut edge: Option<RecordEdge>, heard: Option<f32>) {
        for _ in 0..blocks {
            let at = 1_000_000_000 + self.block * 10_000_000;
            let mut device = self.device.lock().expect("lock");
            if let Some(output) = &mut device.output {
                let frame = self.block * u64::from(BLOCK);
                output.clock(frame, Speaker::leaves_at(at), Beats::ZERO);
                if let Some(edge) = edge.take() {
                    output.edge(edge);
                }
            }
            if let (Some(input), Some(level)) = (&mut device.input, heard) {
                input.fill(&[level; BLOCK as usize], Microphone::reached_at(at));
            }
            if let Some(scribing) = self.pen.lock().expect("lock").as_mut() {
                scribing.step(Duration::from_millis(self.block * 10));
            }
            self.block += 1;
        }
    }

    fn edge(&self, end: Option<TakeEnd>) -> RecordEdge {
        RecordEdge {
            frame: SampleFrame::new(self.block * u64::from(BLOCK)),
            latency: 0,
            closed: end.map(|_| Beats::ZERO),
            complete: false,
            opened: end.is_none().then_some(Beats::ZERO),
            end,
        }
    }

    /// 入力が開き、曲の境界を待っている。
    fn wait(&mut self) {
        self.start();
        self.roll(5, None, Some(TONE));
    }

    /// 境界に着いて、`blocks` ブロックぶん録った。
    fn begin(&mut self, blocks: u64, level: f32) {
        self.wait();
        let edge = self.edge(None);
        self.roll(blocks, Some(edge), Some(level));
    }

    /// 頼まれた境界で終わり、書く側が残りを書き終えた。
    fn end(&mut self) {
        let edge = self.edge(Some(TakeEnd::Asked));
        self.roll(250, Some(edge), Some(TONE));
    }

    /// 結果がアプリに届く。
    fn deliver(&mut self) -> View {
        let now = Duration::from_millis(self.block * 10);
        let mut scribing = self.pen.lock().expect("lock").take().expect("scribing");
        assert!(scribing.step(now), "録音が終わっていません");
        let view = self.app.execute(scribing.finish()).expect("recorded");
        // 録った音はいつも同じ値なので、中身の指紋もいつも同じ。
        let sounds = view.project.assets.iter().map(|asset| asset.source.content);
        self.place.sounds.extend(sounds);
        view
    }

    /// いまの画面から始まる台本。`requests` は、画面が順に送るもの。
    fn script(mut self, requests: &[Request]) -> Value {
        let start = self.app.view();
        // 入力が開いていて、音が届いているあいだだけ。
        let level = start
            .recording
            .as_ref()
            .filter(|now| matches!(now.state, RecordState::Waiting | RecordState::Recording))
            .map(|_| input_level(TONE));
        let steps: Vec<Value> = requests
            .iter()
            .map(|request| step(&mut self.place, &mut self.app, request))
            .collect();
        let mut script = json!({ "start": self.place.settle(&whole(&start)), "steps": steps });
        if let Some(level) = level {
            script["input"] = level;
        }
        script
    }
}

/// `level` の音が届いているときの、入力のメーター (`aoto_ipc::Meter` と同じ形)。dB は、整数に丸める。
fn input_level(level: f32) -> Value {
    let mut gauge = Gauge::new(RATE);
    gauge.measure(&vec![[level; 2]; RATE as usize]);
    let board = Board::default();
    gauge.publish(&board, Generation::FIRST);
    let read = board.read().expect("written").master();
    let db = |side: f32| (side > 0.0).then(|| (20.0 * side.log10()).round());
    json!({"peak_db": read.peak.map(db), "rms_db": read.rms.map(db), "samples_over_0db": read.over, "samples_not_finite": read.non_finite})
}

/// テイクの一覧の、毎回変わるもの (録った時刻と、場所の長さで変わる大きさ) を、決まった値に置き換える。
pub(super) fn settle_takes(list: &mut Value) {
    const HOUR_MS: u64 = 60 * 60 * 1000;
    let mut total = list["unreadable"][0]["bytes"].as_u64().unwrap_or(0);
    let takes = list["takes"].as_array_mut().expect("takes");
    for (at, take) in (0_u64..).zip(takes) {
        let frames = take["frames"].as_u64().expect("frames");
        let bytes = frames * take["channels"].as_u64().expect("channels") * 4 + 1_024;
        take["started_ms"] = json!(LAST_NIGHT_MS + at * HOUR_MS);
        take["bytes"] = json!(bytes);
        total += bytes;
    }
    list["bytes"] = json!(total);
}

/// 段階 1 つずつと、結果 1 つずつと、テイクの一覧。名前が `map_` で始まるものは、機能地図用。
pub(super) fn scripts() -> Vec<(&'static str, Value)> {
    let new = |name| Studio::new(name, "Voice", "Verse");
    let ready = new("rec-ready");
    let mut opening = new("rec-opening");
    opening.start();
    let mut waiting = new("rec-waiting");
    waiting.wait();
    let mut live = new("rec-live");
    live.begin(1_250, TONE);
    let mut finishing = new("rec-finishing");
    finishing.begin(420, TONE);
    finishing.end();
    // 入れる仕事が、まだ終わらない。
    let mut publishing = new("rec-publishing");
    publishing.app = publishing.app.with_worker(Holding(Vec::new()));
    publishing.begin(420, TONE);
    publishing.end();
    publishing.deliver();
    let view = publishing.app.view();
    let now = view.recording.expect("a recording");
    assert!(now.state == RecordState::Publishing && now.frames > 0);
    let job = view.job.expect("a running job").id;
    publishing.place.name_run(&job.to_string(), JOBS);
    let mut placed = new("rec-placed");
    placed.begin(420, TONE);
    placed.end();
    let view = placed.deliver();
    assert!(matches!(
        view.take.expect("take").fate,
        TakeFate::Placed { .. }
    ));
    let map = || Studio::new("rec-map", "<track>", "<scene>");
    let mut map_live = map();
    map_live.begin(420, TONE);
    vec![
        ("record_ready", ready.script(&[])),
        ("record_opening", opening.script(&[])),
        ("record_waiting", waiting.script(&[])),
        ("record_live", live.script(&[])),
        ("record_finishing", finishing.script(&[])),
        ("record_publishing", publishing.script(&[])),
        ("record_placed", placed.script(&[])),
        ("record_refused", refused(new("rec-refused"))),
        ("takes", takes(new("rec-takes"))),
        (
            "monitor",
            Studio::monitored("rec-monitor", "Voice", "Verse").script(&[]),
        ),
        (
            "takes_monitored",
            takes(Studio::monitored("rec-both", "Voice", "Verse")),
        ),
        (
            "map_monitor",
            Studio::monitored("rec-map", "<track>", "<scene>").script(&[]),
        ),
        ("map_record_ready", map().script(&[Request::TakeList])),
        ("map_record_live", map_live.script(&[])),
        ("map_takes", takes(map())),
        ("takes_laps", laps(new("rec-laps"))),
        ("map_takes_laps", laps(map())),
    ]
}

/// macOS がマイクを使わせない。
fn refused(mut studio: Studio) -> Value {
    studio.start();
    {
        let mut device = studio.device.lock().expect("lock");
        device.failure = Some(AudioRefusal {
            reason: AudioRefusalReason::PermissionDenied,
            message: "macOS does not let aoto use the microphone".to_owned(),
        });
        device.input = None;
    }
    studio.roll(1, None, None);
    let expected = expecting(&studio.app.view());
    run(
        &mut studio.app,
        &Request::RecordStop {
            take: None,
            expected,
        },
    );
    studio.roll(1, None, None);
    let view = studio.deliver();
    assert_eq!(view.take.expect("take").fate, TakeFate::Nothing);
    studio.script(&[])
}

/// 1 つめはクリップにした。2 つめは、欠けのある無音のテイクで、録っているあいだにスロットが埋まり、テイクのまま残った。
/// ほかに、読めないテイクが 1 つ。画面から、一覧を読む。
fn takes(mut studio: Studio) -> Value {
    studio.begin(420, TONE);
    studio.end();
    studio.deliver();
    studio.edit(Command::Undo);
    studio.begin(420, 0.0);
    // 入力だけが、しばらく届かなかった。
    studio.roll(12, None, None);
    studio.roll(200, None, Some(0.0));
    let edge = studio.edge(Some(TakeEnd::Asked));
    studio.roll(250, Some(edge), Some(0.0));
    studio.device.lock().expect("lock").xruns = 3;
    studio.edit(Command::Redo);
    let view = studio.deliver();
    let result = view.take.expect("take");
    assert!(
        matches!(result.fate, TakeFate::Kept { .. }) && !result.gaps.is_empty(),
        "{result:?}"
    );
    assert!(result.summary.expect("summary").silent);
    // 入れる先が選べるように、スロットは空に戻しておく。
    studio.edit(Command::Undo);
    let broken = studio.place.recovery().join("takes").join(BROKEN);
    std::fs::create_dir_all(&broken).expect("dir");
    std::fs::write(broken.join("take.log"), "this is not a take").expect("write");
    let listed = run(&mut studio.app, &Request::TakeList)
        .takes
        .expect("takes");
    let states: Vec<StoredTakeState> = listed.takes.iter().map(|take| take.state).collect();
    assert_eq!(
        states,
        [StoredTakeState::Published, StoredTakeState::Finished]
    );
    assert_eq!(listed.unreadable.len(), 1);
    studio.script(&[Request::TakeList])
}

/// ループしながら録った 4 周。4 周めは途中まで。スロットは空に戻しておく。画面から、一覧を読む。
fn laps(mut studio: Studio) -> Value {
    studio.begin(150, TONE);
    for blocks in [150, 150, 60] {
        let turn = RecordEdge {
            closed: Some(Beats::ZERO),
            complete: true,
            opened: Some(Beats::ZERO),
            ..studio.edge(None)
        };
        studio.roll(blocks, Some(turn), Some(TONE));
    }
    studio.end();
    studio.deliver();
    studio.edit(Command::Undo);
    let listed = run(&mut studio.app, &Request::TakeList).takes;
    let laps = listed.expect("takes").takes[0].laps.clone();
    let complete: Vec<bool> = laps.iter().map(|lap| lap.complete).collect();
    assert_eq!(complete, [true, true, true, false]);
    studio.script(&[Request::TakeList])
}
