//! 音を出さずに、アプリの入口 (`aoto-app`) と本物のエンジンをつなぐ土台。

pub use std::sync::{Arc, Mutex};

pub use aoto_app::surface::{Input, Operator, Ran, Sight, Surface};
pub use aoto_app::{
    Acknowledged, App, AudioAsk, Document, Sound, LATE_MS, LET_GO_HELD_MS, LET_GO_MS, REMEMBERED_MS,
};
pub use aoto_core::{
    Automated, ClipId, Command, EnvelopeTarget, Generation, Grid, LineTarget, MidiMessage,
    MixParam, ParamValue, PointShape, Project, PunchWindow, Ref, Runtime, Session, TakeEnd,
    TrackId,
};
pub use aoto_engine::jot::{Jot, JotOrder, Jotted};
use aoto_engine::live::{LiveDeed, LiveEvent};
pub use aoto_engine::marks::{Marked, PlayedMark};
use aoto_engine::plan::{Dub, Planner};
pub use aoto_engine::record::AskedAt;
use aoto_engine::record::RecordOrder;
pub use aoto_engine::{Engine, Play};
pub use aoto_ipc::{
    AudioRefusal, AudioReport, Expected, HandGrip, HandMove, Heard, Request, View,
    WriteRefusalReason,
};
pub use proptest::prelude::*;

pub const RATE: u32 = 48_000;
/// 10 ms。
pub const BLOCK: u64 = 480;
pub const BLOCK_MS: u64 = 10;
/// アプリの時計が始まった時刻。
pub const EPOCH: u64 = 1_800_000_000_000;

pub struct Stage {
    pub engine: Engine,
    pub playing: (Generation, Project, Runtime, Option<Dub>),
    pub planner: Planner,
    /// 文書を渡された回数。
    pub published: usize,
    pub frames: u64,
    /// 最後のブロックを書いてから過ぎた時間。
    pub late: u64,
    pub out: Vec<f32>,
    /// UNIX 時刻が、直されたぶん。
    pub skew: i64,
    /// 音が途切れたぶん。
    pub stalled: u64,
    /// 音声の流れがあるか。
    pub open: bool,
    /// まだ読まれていない、演奏の印。
    pub marks: Vec<PlayedMark>,
    /// 演奏の印が、報告より 1 回ぶん遅れて届くなら、次に届くもの。
    pub behind: Option<Vec<PlayedMark>>,
    /// これから弾くもの: 届くフレームと、起きること。
    pub keys: std::collections::VecDeque<(u64, LiveDeed)>,
    /// まだ読まれていない、弾いた鍵の印。
    pub jots: Vec<Jot>,
}

impl Stage {
    pub fn now(&self) -> u64 {
        EPOCH + self.frames * 1_000 / u64::from(RATE) + self.late + self.stalled
    }
}

#[derive(Clone)]
pub struct Deck(pub Arc<Mutex<Stage>>);

impl Sound for Deck {
    fn publish(&mut self, document: &Document) {
        let session = document.session();
        let mut stage = self.0.lock().expect("stage");
        stage.published += 1;
        stage.playing = (
            document.generation(),
            session.project().clone(),
            session.runtime().clone(),
            document.dub().cloned(),
        );
    }

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }

    fn playhead(&self, document: &Document) -> Option<Heard> {
        let stage = self.0.lock().expect("stage");
        let at = stage.engine.resume_point()?;
        let own = at.document == document.generation();
        stage.open.then(|| Heard {
            position: at.position.beats(),
            rolling: own && stage.engine.is_rolling(),
            count_in_left: None,
            played_seconds: None,
            at_ms: stage.now() - EPOCH,
            unix_ms: stage.now().saturating_add_signed(stage.skew),
            grain_ms: BLOCK_MS,
            pending: false,
            launches: if own {
                at.launches.report()
            } else {
                aoto_core::LaunchReport::default()
            },
        })
    }

    fn start_performance(&mut self, document: &Document) -> Result<(), AudioRefusal> {
        let transport = document.session().runtime().transport();
        let mut stage = self.0.lock().expect("stage");
        stage.marks.clear();
        stage.engine.mark_played(AskedAt {
            document: document.generation(),
            starts: transport.starts(),
            seeks: transport.seeks(),
            stops: transport.stops(),
        });
        Ok(())
    }

    /// 終わりの印は、流れが最後に書いた位置に付く。
    fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        let mut stage = self.0.lock().expect("stage");
        let mut left = stage.behind.take().unwrap_or_default();
        left.append(&mut stage.marks);
        let ended = |own: &PlayedMark| matches!(own.what, Marked::Ended(_));
        let at = stage.engine.resume_point();
        if let Some(at) = at.filter(|_| !left.iter().any(ended)) {
            left.push(PlayedMark {
                frame: aoto_core::SampleFrame::ZERO,
                beat: at.position.beats(),
                what: Marked::Ended(why),
            });
        }
        left
    }

    fn performed(&mut self) -> Vec<PlayedMark> {
        let mut stage = self.0.lock().expect("stage");
        let marks = std::mem::take(&mut stage.marks);
        match &mut stage.behind {
            Some(behind) => std::mem::replace(behind, marks),
            None => marks,
        }
    }

    fn start_notes(
        &mut self,
        document: &Document,
        track: TrackId,
        into: Option<ClipId>,
    ) -> Result<(), AudioRefusal> {
        let transport = document.session().runtime().transport();
        let project = document.session().project();
        let mut stage = self.0.lock().expect("stage");
        let grid = |rolling: bool| if rolling { Grid::Bar } else { Grid::None };
        let when = RecordOrder {
            document: document.generation(),
            starts: transport.starts(),
            seeks: transport.seeks(),
            stops: transport.stops(),
            start: grid(stage.engine.is_rolling()),
            stop: Grid::Bar,
            punch: PunchWindow::of(&project.transport).map(PunchWindow::range),
        };
        stage.jots.clear();
        stage.engine.jot_down(JotOrder { when, track, into });
        Ok(())
    }

    fn stop_notes(&mut self) {
        self.0.lock().expect("stage").engine.stop_jotting();
    }

    fn end_notes(&mut self, why: TakeEnd) -> Vec<Jot> {
        let mut stage = self.0.lock().expect("stage");
        let mut left = std::mem::take(&mut stage.jots);
        if let Some(at) = stage.engine.jotting_at() {
            left.push(Jot {
                frame: aoto_core::SampleFrame::ZERO,
                at,
                what: Jotted::Ended(why),
            });
        }
        stage.engine.cancel_jotting();
        left
    }

    fn noted(&mut self) -> Vec<Jot> {
        std::mem::take(&mut self.0.lock().expect("stage").jots)
    }

    fn noting_at(&self) -> Option<aoto_core::Beats> {
        self.0.lock().expect("stage").engine.jotting_at()
    }

    fn launches(&self, document: &Document) -> Acknowledged {
        let heard = self.playhead(document);
        Acknowledged {
            report: heard.map_or_default(|heard| heard.launches),
            idle: false,
        }
    }
}

/// ブロック 1 つの頭の時刻と、そこでトラック 1 が鳴らしていたところ。
pub type Block = (u64, Option<Sounded>);

/// 鳴っていたところ。エンジンの報告だけから読む (アプリの読み方には、依らない)。
#[derive(Debug, Clone, Copy)]
pub struct Sounded {
    pub launch: u64,
    pub clip: ClipId,
    /// クリップの頭から進んだ拍と、1 ms に進む拍。
    pub elapsed: f64,
    pub pace: f64,
}

pub struct Rig {
    pub app: App,
    pub deck: Deck,
    pub log: Vec<Block>,
    /// トラック 1 の、起動の世代と、頼んだクリップ。
    launched: Vec<(u64, ClipId)>,
    /// 鳴らしたブロックの数。
    blocks: u64,
}

pub const PAN: Automated = EnvelopeTarget::TrackMix {
    param: MixParam::Pan,
};
pub const VOLUME: Automated = EnvelopeTarget::TrackMix {
    param: MixParam::VolumeDb,
};

pub fn dispatch(command: Command) -> Request {
    Request::dispatch(command)
}

impl Rig {
    /// トラック 2 つ、シーン 2 つ。どのスロットにも、頭から鳴り続けるノートのある、長さ `beats` のクリップ。
    pub fn new(beats: f64) -> Self {
        let mut session = Session::default();
        let mut add = |command: Command| session.dispatch(&command).expect("setup");
        add(Command::SceneAdd { name: "A".into() });
        add(Command::SceneAdd { name: "B".into() });
        for track in 1..=2_usize {
            add(Command::TrackAdd {
                name: format!("T{track}"),
            });
        }
        let empty = session.project().clone();
        let mut add = |command: Command| session.dispatch(&command).expect("setup");
        for track in 1..=empty.tracks.len() {
            for scene in 1..=empty.scenes.len() {
                if empty.tracks[track - 1].clips[scene - 1].is_none() {
                    add(Command::ClipSet {
                        track: track.into(),
                        scene: scene.into(),
                        name: "c".into(),
                    });
                    add(Command::ClipSetLength {
                        track: track.into(),
                        scene: scene.into(),
                        beats,
                    });
                }
                add(Command::NoteAdd {
                    track: track.into(),
                    scene: scene.into(),
                    pitch: 60,
                    start: 0.0,
                    length: beats * 0.9,
                    velocity: 100,
                });
            }
        }
        Self::of(session)
    }

    /// `session` を開いたアプリと、本物のエンジン。
    pub fn of(session: Session) -> Self {
        Self::kept_in(session, None)
    }

    /// [`Rig::of`] に加えて、保存していない作業を `recovery` に書き留める。
    pub fn kept_in(session: Session, recovery: Option<&std::path::Path>) -> Self {
        let playing = (
            Generation::FIRST,
            session.project().clone(),
            session.runtime().clone(),
            None,
        );
        let deck = Deck(Arc::new(Mutex::new(Stage {
            engine: Engine::playing(RATE, Play::Song),
            playing,
            planner: Planner::new(RATE),
            published: 0,
            frames: 0,
            late: 0,
            out: Vec::new(),
            skew: 0,
            stalled: 0,
            open: true,
            marks: Vec::new(),
            behind: None,
            keys: std::collections::VecDeque::new(),
            jots: Vec::new(),
        })));
        Self {
            app: match recovery {
                None => App::with_sound(session, deck.clone()),
                Some(folder) => App::with_sound_and_recovery(session, deck.clone(), Ok(folder)),
            },
            deck,
            log: Vec::new(),
            launched: Vec::new(),
            blocks: 0,
        }
    }

    /// 頼む側の時計。
    pub fn now(&self) -> u64 {
        let stage = self.deck.0.lock().expect("stage");
        stage.now().saturating_add_signed(stage.skew)
    }

    /// ブロック 1 つぶん鳴らす。
    pub fn block(&mut self) {
        self.log.push(self.head());
        let mut stage = self.deck.0.lock().expect("stage");
        let stage = &mut *stage;
        let from = stage.out.len();
        let frames = usize::try_from(BLOCK).expect("small");
        stage.out.resize(from + frames * 2, 0.0);
        let (generation, project, runtime, dub) = &stage.playing;
        let lent = (&aoto_pcm::Samples::NONE, dub.as_ref());
        let plan = stage
            .planner
            .plan_dubbed(*generation, project, runtime, lent)
            .expect("room");
        let mut events = Vec::new();
        while let Some((at, deed)) = stage
            .keys
            .pop_front_if(|(at, _)| *at < stage.frames + BLOCK)
        {
            let offset = usize::try_from(at.saturating_sub(stage.frames)).expect("small");
            events.push(LiveEvent { offset, deed });
        }
        let out = &mut stage.out[from..];
        stage.engine.render_live(&plan, &events, out);
        stage.jots.extend_from_slice(stage.engine.jots());
        let marks = stage.engine.played_marks().to_vec();
        stage.marks.extend(marks);
        stage.frames += BLOCK;
        stage.late = 0;
    }

    /// 次のブロックの頭で、トラック 1 が鳴らしているところ。
    pub fn sounded(&self) -> Option<Sounded> {
        let document = self.app.document();
        let heard = self.deck.playhead(document).filter(|own| own.rolling)?;
        let project = document.session().project();
        let mut lanes = heard.launches.lanes.iter();
        let lane = lanes.find(|own| own.track == project.tracks[0].id)?;
        let own = lane.active?;
        let asked = self
            .launched
            .iter()
            .find(|(launch, _)| *launch == own.launch);
        Some(Sounded {
            launch: own.launch,
            clip: own
                .moved
                .unwrap_or_else(|| asked.expect("a launch of ours").1),
            elapsed: own.origin.elapsed(heard.position).to_f64(),
            pace: project.tempo_at_start() / 60_000.0,
        })
    }

    /// 次のブロック。
    pub fn head(&self) -> Block {
        let at = self.deck.0.lock().expect("stage").now();
        (at, self.sounded())
    }

    /// `ms` ミリ秒鳴らし、50 ms ごとに、アプリ本体と同じ見回りをする。
    pub fn play(&mut self, ms: u64) -> Vec<(View, Request)> {
        let mut told = Vec::new();
        for _ in 0..ms / BLOCK_MS {
            self.block();
            self.blocks += 1;
            // アプリと同じ、50 ms ごと (`feeds::TICK_INTERVAL`)。短く何度も呼ばれても、間は空かない。
            if self.blocks.is_multiple_of(5) {
                told.extend(self.app.tend_performance());
                told.extend(self.app.tend_notes());
                told.extend(self.app.tend_writing());
            }
        }
        told.into_iter()
            .map(|(view, request)| (view.as_news(), request))
            .collect()
    }

    pub fn run(&mut self, command: Command) -> View {
        self.attempt(command).expect("command")
    }

    /// 断られるかもしれない依頼。
    pub fn attempt(&mut self, command: Command) -> Result<View, aoto_app::Error> {
        let scene = match &command {
            Command::ClipLaunch { scene, .. } => Some(*scene),
            Command::SceneLaunch { scene } => Some((*scene).into()),
            _ => None,
        };
        let done = self.app.execute(&dispatch(command))?;
        if let Some(scene) = scene {
            let session = self.app.document().session();
            let track = &session.project().tracks[0];
            let clip = session.project().clip(1.into(), scene);
            let asked = session.runtime().requests_of(track.id).last();
            if let (Ok((_, clip)), Some(asked)) = (clip, asked) {
                self.launched.push((asked.launch, clip.id));
            }
        }
        Ok(done)
    }

    pub fn armed(beats: f64) -> Self {
        let mut rig = Self::new(beats);
        rig.run(Command::EnvelopeArm { armed: true });
        rig.run(Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        });
        rig.play(20);
        rig
    }

    pub fn hand(
        &mut self,
        gesture: &str,
        grip: HandGrip,
        param: MixParam,
        moves: &[(u64, f32)],
    ) -> View {
        let commands = moves.last().map(|(_, value)| turn(param, *value));
        let moves = moves.iter().map(|(at, value)| HandMove {
            command: 1,
            at: *at,
            value: ParamValue::Number(*value),
        });
        self.app
            .execute(&Request::Touch {
                gesture: gesture.into(),
                grip,
                commands: commands.into_iter().collect(),
                moves: moves.collect(),
                expected: Expected::NOTHING,
            })
            .expect("touch")
    }

    pub fn turn_now(&mut self, gesture: &str, value: f32) -> View {
        let now = self.now();
        self.hand(gesture, HandGrip::Held, MixParam::Pan, &[(now, value)])
    }

    pub fn release(&mut self, gesture: &str) -> View {
        let at = self.now();
        self.hand(gesture, HandGrip::Released { at }, MixParam::Pan, &[])
    }

    pub fn project(&self) -> Project {
        self.app.document().session().project().clone()
    }

    /// いま触っているものの数。
    pub fn hands(&self) -> usize {
        let writing = self.app.playhead().playhead.writing;
        writing.map_or_default(|own| own.hands).len()
    }

    /// トラック 1 のクリップの線: 何番めのシーン (0 始まり) の、どの先か。
    pub fn lines(&self) -> Vec<(usize, Automated)> {
        let project = self.project();
        let clips = project.tracks[0].clips.iter().enumerate();
        clips
            .flat_map(|(scene, own)| own.iter().map(move |own| (scene, own)))
            .flat_map(|(scene, own)| own.envelopes.iter().map(move |own| (scene, own)))
            .map(|(scene, own)| (scene, own.target.straight().expect("not a macro")))
            .collect()
    }

    /// トラック 1 の、`scene` 番め (0 始まり) のクリップ。
    pub fn clip(&self, scene: usize) -> aoto_core::Clip {
        let project = self.project();
        project.tracks[0].clips[scene].clone().expect("clip")
    }

    /// `1/cc/20` を、トラック 1 のパンに割り当てる。
    pub fn map_pan(&mut self) {
        self.run(Command::MappingAdd {
            source: "1/cc/20".parse().expect("source"),
            target: "track_mix/1/pan".parse().expect("target"),
        });
    }

    /// トラック 1 のシーン 1 のクリップに、あと `room` 個だけ足せるまで、デバイスの線を足す。
    pub fn fill_envelopes(&mut self, room: usize) {
        let wanted = aoto_core::MAX_ENVELOPES_PER_CLIP - room;
        for _ in 0..wanted {
            if self.lines().len() == wanted {
                return;
            }
            let position = self.project().tracks[0].devices.len() + 1;
            self.run(Command::DeviceInsert {
                track: aoto_core::Host::Track(1.into()),
                position,
                kind: aoto_core::DeviceKind::Eq,
                chain: None,
            });
            let device = self.project().tracks[0].devices[position - 1];
            for param in device.kind().params() {
                let own = param.descriptor();
                let value = device
                    .settings
                    .get(*param)
                    .and_then(aoto_core::ParamValue::number);
                let (true, Some(value)) = (
                    own.automation != aoto_core::Automation::Never && self.lines().len() < wanted,
                    value,
                ) else {
                    continue;
                };
                self.run(Command::EnvelopeSet {
                    track: 1.into(),
                    scene: 1.into(),
                    target: EnvelopeTarget::DeviceParam {
                        device: Ref::Id { id: device.id },
                        param: *param,
                    },
                    points: vec![aoto_core::EnvelopePoint {
                        beat: 0.0,
                        value: value.into(),
                        shape: PointShape::Hold,
                    }],
                });
            }
        }
    }

    /// `first` からの 1 周と、`second` からの 1 周の、10 ms ごとの大きさの違いの、いちばん大きいもの。`skip` のブロックは除く。
    pub fn worst_difference(
        &self,
        first: usize,
        second: usize,
        skip: impl Fn(usize) -> bool,
    ) -> f64 {
        let stage = self.deck.0.lock().expect("stage");
        let frames = 480 * 2;
        let level = |from: usize| {
            let own = stage.out[from..from + frames].iter();
            let sum: f64 = own.map(|own| f64::from(*own).powi(2)).sum();
            10.0 * sum.max(1e-12).log10()
        };
        // ノートの鳴っている 1.8 秒のうち、頭と、離すところを除く。
        let blocks = (5..170).filter(|block| !skip(*block));
        let off = blocks.map(|block| {
            let from = block * frames;
            (level(first + from) - level(second + from)).abs()
        });
        off.fold(0.0, f64::max)
    }

    pub fn refusals(&self) -> Vec<(WriteRefusalReason, Option<Automated>)> {
        let writing = self.app.playhead().playhead.writing;
        let refused = writing.map_or_default(|own| own.refused);
        let knob = |own: LineTarget| own.straight().expect("not a macro");
        let told = |own: &aoto_ipc::WriteRefusal| (own.reason, own.target.map(knob));
        refused.iter().map(told).collect()
    }

    /// 書いたマクロの知らせ。
    pub fn macros(&self) -> Vec<aoto_ipc::MacroWritten> {
        let writing = self.app.playhead().playhead.writing;
        writing.map_or_default(|own| own.macros)
    }

    pub fn refused(&self) -> Option<WriteRefusalReason> {
        let writing = self.app.playhead().playhead.writing?;
        writing.refused.last().map(|own| own.reason)
    }

    /// 手のものになっている値の、持ち主。
    pub fn by_hand(&self) -> Vec<aoto_core::Host<aoto_core::TrackId>> {
        let overrides = self.app.playhead().playhead.overrides;
        overrides.iter().map(|own| own.track).collect()
    }

    /// トラック 1 の、`scene` 番め (0 始まり) のクリップ。マクロの線は、先ごとの線に開いて。
    pub fn opened(&self, scene: usize) -> aoto_core::Clip {
        let mut clip = self.clip(scene);
        let racks = &self.project().tracks[0].racks;
        let line = |own: aoto_core::OpenLine| aoto_core::Envelope {
            target: own.target.into(),
            points: own.points,
        };
        let open = aoto_core::opened(&clip.envelopes, racks);
        clip.envelopes = open.into_iter().map(line).collect();
        clip
    }

    /// トラック 1 のシーン 1 のクリップの、`target` の値。
    pub fn at(&self, target: Automated, beat: f64) -> Option<f64> {
        value_at(&self.opened(0), target, beat)
    }
}

pub fn turn(param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param,
        value,
    }
}

/// エンベロープの、`beat` での値 (この試験で動かす値は、どれも目盛りどおりの線)。
pub fn value_at(clip: &aoto_core::Clip, target: Automated, beat: f64) -> Option<f64> {
    let points = &clip.envelope(target.into())?.points;
    let number = |at: usize| f64::from(points[at].value.number().expect("number"));
    let after = points.partition_point(|own| own.beat <= beat);
    if after == 0 {
        return Some(number(0));
    }
    let from = &points[after - 1];
    if after == points.len() || matches!(from.shape, PointShape::Hold) {
        return Some(number(after - 1));
    }
    let along = (beat - from.beat) / (points[after].beat - from.beat);
    Some(number(after - 1) + (number(after) - number(after - 1)) * along)
}

pub fn close(found: Option<f64>, wanted: f64) -> bool {
    found.is_some_and(|found| (found - wanted).abs() < 0.01)
}

/// このプロセスだけのファイル。
pub fn scratch(name: &str) -> aoto_cases::Held {
    aoto_cases::Folder::new(&format!("knob-{name}")).holding("song.aoto")
}

/// MIDI のつまみ `1/cc/20`。
#[derive(Default)]
pub struct Midi {
    surface: Surface,
    operator: Operator,
}

impl Midi {
    /// `value` が届いた。`apply` なら、待っているものと一緒に当てる。
    pub fn send(&mut self, rig: &mut Rig, value: u8, apply: bool) {
        self.turn(rig, 20, value);
        if apply {
            self.apply(rig);
        }
    }

    /// つまみ `controller` に、`value` が届いた。
    pub fn turn(&mut self, rig: &mut Rig, controller: u8, value: u8) {
        let ns = (rig.now() - EPOCH) * 1_000_000;
        self.surface.follow(&Sight::of(rig.app.document()));
        let message = MidiMessage::Control {
            channel: 0,
            controller,
            value,
        };
        self.surface.receive(&Input::INJECTED, None, ns, message);
    }

    /// 待っているものを、いま当てる。1 つも断られない。
    pub fn apply(&mut self, rig: &mut Rig) {
        let ran = self.run(rig);
        assert!(ran.failed.is_empty(), "{:?}", ran.failed);
    }

    /// 再生位置を動かす `command` を、アプリ本体と同じに: 待っている動きを、その前に当てて。
    pub fn end(&mut self, rig: &mut Rig, command: Command) {
        let request = dispatch(command);
        let after = rig.app.after_moves(&request).expect("ends the touch");
        let ns = (rig.now() - EPOCH) * 1_000_000;
        self.surface.follow(&Sight::of(rig.app.document()));
        let portion = self.surface.take_turn(&mut rig.app, ns);
        let ran = self.operator.run(portion.expect("a move waits"));
        assert!(ran.failed.is_empty(), "{:?}", ran.failed);
        self.surface.follow(&Sight::of(rig.app.document()));
        self.surface.settle(&self.operator);
        rig.app.execute(&after).expect("command");
    }

    /// 待っているものを、いま当てる。
    pub fn run(&mut self, rig: &mut Rig) -> Ran {
        let ns = (rig.now() - EPOCH) * 1_000_000;
        self.surface.follow(&Sight::of(rig.app.document()));
        let portion = self.surface.take(&mut rig.app, usize::MAX, ns);
        let ran = self.operator.run(portion);
        // アプリ本体では、依頼が通るたびに写す: 自分が変えた先は、つかんだまま。
        self.surface.follow(&Sight::of(rig.app.document()));
        self.surface.settle(&self.operator);
        ran
    }
}
