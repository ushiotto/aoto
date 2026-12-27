//! つまみの動きを、鳴っているクリップのエンベロープに書く (#50)。アプリの入口 (`aoto-app`) と本物のエンジンを、音を出さずにつなぐ。
//!
//! 時計は、書いたフレームの数で進む。答えは、ブロックごとに「そのとき鳴っていたクリップの、どこで、つまみがいくつだったか」を
//! 書き留めただけのもの ([`Tape`]) と比べる。

#![cfg(test)]

use std::sync::{Arc, Mutex};

use aoto_app::surface::{Input, Operator, Sight, Surface};
use aoto_app::{
    Acknowledged, App, AudioAsk, Document, Sound, JOINED_MS, LET_GO_HELD_MS, LET_GO_MS,
};
use aoto_core::{
    Automated, ClipId, Command, EnvelopeTarget, Generation, MidiMessage, MixParam, ParamValue,
    PointShape, Project, Ref, Runtime, Session, TrackId, STEP,
};
use aoto_engine::Engine;
use aoto_ipc::{
    AudioRefusal, AudioReport, Expected, HandGrip, HandMove, Heard, Request, View,
    WriteRefusalReason,
};
use proptest::prelude::*;

const RATE: u32 = 48_000;
/// 10 ms。
const BLOCK: u64 = 480;
const BLOCK_MS: u64 = 10;
/// アプリの時計が始まった時刻。
const EPOCH: u64 = 1_800_000_000_000;

struct Stage {
    engine: Engine,
    playing: (Generation, Project, Runtime),
    frames: u64,
    /// 最後のブロックを書いてから過ぎた時間。
    late: u64,
    out: Vec<f32>,
    /// UNIX 時刻が、直されたぶん。
    skew: i64,
    /// 音声の流れがあるか。
    open: bool,
}

impl Stage {
    fn now(&self) -> u64 {
        EPOCH + self.frames * 1_000 / u64::from(RATE) + self.late
    }
}

#[derive(Clone)]
struct Deck(Arc<Mutex<Stage>>);

impl Sound for Deck {
    fn publish(&mut self, document: &Document) {
        let session = document.session();
        self.0.lock().expect("stage").playing = (
            document.generation(),
            session.project().clone(),
            session.runtime().clone(),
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
            at_ms: stage.now() - EPOCH,
            unix_ms: stage.now().saturating_add_signed(stage.skew),
            pending: false,
            launches: if own {
                at.launches.report()
            } else {
                aoto_core::LaunchReport::default()
            },
        })
    }

    fn launches(&self, document: &Document) -> Acknowledged {
        let heard = self.playhead(document);
        Acknowledged {
            report: heard.map_or_default(|heard| heard.launches),
            idle: false,
        }
    }
}

struct Rig {
    app: App,
    deck: Deck,
}

const PAN: Automated = EnvelopeTarget::TrackMix {
    param: MixParam::Pan,
};
const VOLUME: Automated = EnvelopeTarget::TrackMix {
    param: MixParam::VolumeDb,
};

fn dispatch(command: Command) -> Request {
    Request::dispatch(command)
}

impl Rig {
    /// トラック 2 つ、シーン 2 つ。どのスロットにも、頭から鳴り続けるノートのある、長さ `beats` のクリップ。
    fn new(beats: f64) -> Self {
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
        let playing = (
            Generation::FIRST,
            session.project().clone(),
            session.runtime().clone(),
        );
        let deck = Deck(Arc::new(Mutex::new(Stage {
            engine: Engine::new(RATE),
            playing,
            frames: 0,
            late: 0,
            out: Vec::new(),
            skew: 0,
            open: true,
        })));
        Self {
            app: App::with_sound(session, deck.clone()),
            deck,
        }
    }

    /// 頼む側の時計。
    fn now(&self) -> u64 {
        let stage = self.deck.0.lock().expect("stage");
        stage.now().saturating_add_signed(stage.skew)
    }

    /// ブロック 1 つぶん鳴らす。
    fn block(&mut self) {
        let mut stage = self.deck.0.lock().expect("stage");
        let stage = &mut *stage;
        let from = stage.out.len();
        let frames = usize::try_from(BLOCK).expect("small");
        stage.out.resize(from + frames * 2, 0.0);
        let (generation, project, runtime) = &stage.playing;
        stage
            .engine
            .render_project(*generation, project, runtime, &mut stage.out[from..]);
        stage.frames += BLOCK;
        stage.late = 0;
    }

    /// `ms` ミリ秒鳴らし、50 ms ごとに、アプリ本体と同じ見回りをする。
    fn play(&mut self, ms: u64) -> Vec<(View, Request)> {
        let mut told = Vec::new();
        for turn in 0..ms / BLOCK_MS {
            self.block();
            if turn % 5 == 4 {
                told.extend(self.app.tend_writing());
            }
        }
        told
    }

    fn run(&mut self, command: Command) -> View {
        self.app.execute(&dispatch(command)).expect("command")
    }

    fn armed(beats: f64) -> Self {
        let mut rig = Self::new(beats);
        rig.run(Command::EnvelopeArm { armed: true });
        rig.run(Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        });
        rig.play(20);
        rig
    }

    fn hand(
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

    fn turn_now(&mut self, gesture: &str, value: f32) -> View {
        let now = self.now();
        self.hand(gesture, HandGrip::Held, MixParam::Pan, &[(now, value)])
    }

    fn release(&mut self, gesture: &str) -> View {
        let at = self.now();
        self.hand(gesture, HandGrip::Released { at }, MixParam::Pan, &[])
    }

    fn project(&self) -> Project {
        self.app.document().session().project().clone()
    }

    fn refused(&self) -> Option<WriteRefusalReason> {
        let writing = self.app.playhead().playhead.writing?;
        Some(writing.refused?.reason)
    }

    /// トラック 1 のシーン 1 のクリップの、`target` の値。
    fn at(&self, target: Automated, beat: f64) -> Option<f64> {
        let project = self.project();
        let clip = project.tracks[0].clips[0].clone().expect("clip");
        value_at(&clip, target, beat)
    }
}

fn turn(param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param,
        value,
    }
}

/// エンベロープの、`beat` での値 (この試験で動かす値は、どれも目盛りどおりの線)。
fn value_at(clip: &aoto_core::Clip, target: Automated, beat: f64) -> Option<f64> {
    let points = &clip.envelope(target)?.points;
    let number = |at: usize| f64::from(points[at].value.number().expect("number"));
    let after = points.partition_point(|own| own.beat <= beat);
    if after == 0 {
        return Some(number(0));
    }
    let from = &points[after - 1];
    if after == points.len() || from.shape == PointShape::Hold {
        return Some(number(after - 1));
    }
    let along = (beat - from.beat) / (points[after].beat - from.beat);
    Some(number(after - 1) + (number(after) - number(after - 1)) * along)
}

fn close(found: Option<f64>, wanted: f64) -> bool {
    found.is_some_and(|found| (found - wanted).abs() < 0.01)
}

#[test]
fn nothing_is_written_until_it_is_armed_and_opening_a_document_disarms() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(20);
    rig.turn_now("a", 0.5);
    rig.play(100);
    rig.release("a");
    rig.play(1_000);
    assert_eq!(rig.at(PAN, 0.0), None);
    assert_eq!(rig.app.playhead().playhead.writing, None);

    let view = rig.run(Command::EnvelopeArm { armed: true });
    assert!(view.playhead.writing.expect("writing").armed);
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    let view = rig.app.execute(&new).expect("new");
    assert_eq!(view.playhead.writing, None);
}

#[test]
fn one_pass_is_what_was_heard_and_one_step_of_undo() {
    let mut rig = Rig::armed(4.0);
    let before = rig.project();
    rig.play(480); // 1 拍め
    for step in 0..=20_u8 {
        rig.turn_now("a", f32::from(step) / 20.0);
        rig.play(50);
    }
    let view = rig.release("a");
    assert_eq!(view.playhead.writing.expect("armed").hands, []);
    assert!(close(rig.at(PAN, 0.5), 0.0));
    assert!(close(rig.at(PAN, 2.0), 0.5), "{:?}", rig.at(PAN, 2.0));
    assert!(close(rig.at(PAN, 3.5), 0.0), "触っていないところは、前の値");
    assert_eq!(view.playhead.overrides, [], "書いた線が鳴る");
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before, "触ってから放すまでが、1 段");
    rig.run(Command::Redo);
    assert!(close(rig.at(PAN, 2.0), 0.5));
}

/// 動かしているあいだの音と、次の周の音を、10 ms ごとの大きさで比べる。
#[test]
fn the_next_turn_sounds_like_the_hand_did() {
    let mut rig = Rig::armed(4.0);
    rig.play(1_980); // 次の周の頭まで (4 拍 = 2 秒)
    let first = rig.deck.0.lock().expect("stage").out.len();
    // -30 dB まで、少しずつ下げてから戻す。動かす時刻は、ブロックの途中。
    let gain = |ms: u64| {
        let along = if ms < 1_000 { ms } else { 2_000 - ms };
        -30.0 * f32::from(u16::try_from(along).expect("small")) / 1_000.0
    };
    for step in 0..200_u64 {
        rig.deck.0.lock().expect("stage").late = 3;
        let now = rig.now();
        let moves = [(now, gain(step * 10))];
        rig.hand("a", HandGrip::Held, MixParam::VolumeDb, &moves);
        rig.block();
    }
    let at = rig.now();
    let grip = HandGrip::Released { at };
    rig.hand("a", grip, MixParam::VolumeDb, &[]);
    let clip = rig.project().tracks[0].clips[0].clone().expect("clip");
    let points = clip.envelope(VOLUME).expect("written").points.len();
    assert!(points < 20, "まっすぐな動きは、少ない点になる: {points}");
    // 書いた線が鳴り始めるところの、つまみの値への切り替わりが終わってから比べる。
    let second = rig.deck.0.lock().expect("stage").out.len();
    rig.play(2_000);
    let stage = rig.deck.0.lock().expect("stage");
    let frames = 480 * 2;
    let level = |from: usize| {
        let sum: f64 = stage.out[from..from + frames]
            .iter()
            .map(|own| f64::from(*own).powi(2))
            .sum();
        10.0 * sum.max(1e-12).log10()
    };
    let mut worst = 0.0_f64;
    // ノートの鳴っている 1.8 秒のうち、頭と、離すところを除く。
    for block in 5..170 {
        let (heard, again) = (
            level(first + block * frames),
            level(second + block * frames),
        );
        worst = worst.max((heard - again).abs());
    }
    // 傾きは 0.3 dB / ブロック。ずれは 1 ブロックまで。
    assert!(worst < 0.45, "{worst} dB");
}

#[test]
fn a_hand_held_over_the_loop_keeps_the_last_turn() {
    let mut rig = Rig::armed(2.0);
    rig.play(480);
    rig.turn_now("a", 0.8); // 1 拍め
    rig.play(1_000);
    rig.turn_now("a", -0.4); // 次の周の 1 拍め
    rig.play(250);
    rig.release("a"); // 1.5 拍
    assert!(close(rig.at(PAN, 0.5), 0.8));
    assert!(close(rig.at(PAN, 1.25), -0.4));
    assert!(close(rig.at(PAN, 1.75), 0.8), "前の周に触ったところ");
}

#[test]
fn a_hand_that_only_presses_writes_nothing() {
    let mut rig = Rig::armed(2.0);
    let before = rig.project();
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[]);
    rig.play(500);
    rig.release("a");
    rig.play(1_000);
    assert_eq!(rig.project(), before);
    assert_eq!(rig.refused(), None);
}

#[test]
fn a_loose_hand_is_let_go_and_the_window_is_told() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    rig.run(turn(MixParam::Pan, 0.5));
    let told = rig.play(LET_GO_MS - 100);
    assert!(told.is_empty() && rig.at(PAN, 1.0).is_none());
    let told = rig.play(200);
    assert_eq!(told.len(), 1);
    let (view, request) = &told[0];
    assert!(matches!(
        request,
        Request::Dispatch {
            command: Command::EnvelopeSet { .. },
            ..
        }
    ));
    assert_eq!(view.playhead.overrides, []);
    assert!(close(rig.at(PAN, 1.5), 0.5));
    assert!(close(rig.at(PAN, 3.5), 0.0));
}

#[test]
fn a_disturbing_request_finds_the_line_written_and_its_premise_kept() {
    let mut rig = Rig::armed(4.0);
    let start = rig.project();
    rig.play(480);
    let view = rig.turn_now("a", 0.5);
    rig.play(300);
    let expected = Expected {
        document: Some(view.document),
        revision: Some(view.revision),
    };
    // 前提は、線が書かれる前のもの。
    let name = Request::Dispatch {
        command: Command::TrackRename {
            track: 1.into(),
            name: "bass".into(),
        },
        expected,
        gesture: None,
    };
    rig.app.execute(&name).expect("the line is ours");
    assert!(close(rig.at(PAN, 1.2), 0.5));
    assert!(rig.app.execute(&name).is_err(), "名前は、ほかの編集");
    rig.run(Command::Undo);
    rig.run(Command::Undo);
    assert_eq!(rig.project(), start);
}

/// エンベロープを書き換える依頼は、書いた線を見ずには通らない。
#[test]
fn an_edit_of_envelopes_must_have_seen_the_line() {
    let mut rig = Rig::armed(4.0);
    let view = rig.turn_now("a", 0.5);
    rig.play(300);
    rig.release("a");
    let clear = Request::Dispatch {
        command: Command::EnvelopeClear {
            track: 1.into(),
            scene: 1.into(),
            target: EnvelopeTarget::TrackMix {
                param: MixParam::Pan,
            },
        },
        expected: Expected {
            document: None,
            revision: Some(view.revision),
        },
        gesture: None,
    };
    assert!(rig.app.execute(&clear).is_err());
    assert!(close(rig.at(PAN, 0.2), 0.5), "線は残る");
}

#[test]
fn the_next_launch_ends_the_pass_at_the_boundary() {
    let mut rig = Rig::armed(4.0);
    rig.play(980); // 2 拍め
    rig.turn_now("a", 0.5);
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 2.into(),
    });
    rig.play(100);
    assert!(rig.at(PAN, 2.1).is_none(), "起動の予約では、終わらない");
    rig.play(1_000); // 小節の頭で移る
    assert!(close(rig.at(PAN, 1.5), 0.0));
    assert!(close(rig.at(PAN, 3.95), 0.5));
    let project = rig.project();
    let next = project.tracks[0].clips[1].as_ref().expect("clip");
    assert_eq!(
        next.envelopes,
        [],
        "動かしていないあいだは、次のクリップに書かない"
    );
    rig.turn_now("a", -0.5);
    rig.play(100);
    rig.release("a");
    let project = rig.project();
    let next = project.tracks[0].clips[1].as_ref().expect("clip");
    assert_eq!(next.envelopes.len(), 1);
}

#[test]
fn refusals_say_why_and_the_knob_still_moves() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::EnvelopeArm { armed: true });
    rig.turn_now("a", 0.5);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Stopped));
    rig.run(Command::ClipLaunch {
        track: 2.into(),
        scene: 1.into(),
    });
    rig.play(20);
    rig.turn_now("a", 0.6);
    assert_eq!(rig.refused(), Some(WriteRefusalReason::NoClip));
    rig.run(Command::MasterSetVolume { volume_db: -3.0 });
    assert_eq!(rig.refused(), Some(WriteRefusalReason::Master));
    let synth = rig.project().tracks[1].devices[0];
    let own = synth.kind().params().iter().copied().find(|param| {
        param.descriptor().automation == aoto_core::Automation::Never
            && synth
                .settings
                .get(*param)
                .is_some_and(|own| own.number().is_some())
    });
    let param = own.expect("a synth has them");
    let now = synth.settings.get(param).expect("value");
    let range = param.descriptor();
    let other = [0.0_f32, 1.0, 0.5, 100.0]
        .map(ParamValue::Number)
        .into_iter()
        .find(|own| *own != now && range.check(*own).is_ok());
    rig.run(Command::DeviceSetParam {
        track: aoto_core::Host::Track(2.into()),
        device: Ref::Id { id: synth.id },
        param,
        value: other.expect("another value"),
    });
    assert_eq!(rig.refused(), Some(WriteRefusalReason::NotAutomatable));
    let project = rig.project();
    assert_eq!(
        f64::from(project.tracks[0].strip.get(MixParam::Pan)),
        f64::from(0.6_f32)
    );
    let clips = project
        .tracks
        .iter()
        .flat_map(|own| own.clips.iter().flatten());
    assert!(clips.into_iter().all(|own| own.envelopes.is_empty()));
    // 次に書けたら、理由は消える。
    rig.run(Command::TrackSetMix {
        track: 2.into(),
        param: MixParam::Pan,
        value: 0.1,
    });
    assert_eq!(rig.refused(), None);
}

#[test]
fn a_move_that_names_nothing_is_refused_before_anything_changes() {
    let mut rig = Rig::armed(4.0);
    let before = rig.project();
    for (command, value) in [(0, 0.1), (2, 0.1), (1, 7.0)] {
        let touch = Request::Touch {
            gesture: "a".into(),
            grip: HandGrip::Held,
            commands: vec![turn(MixParam::Pan, 0.1)],
            moves: vec![HandMove {
                command,
                at: rig.now(),
                value: ParamValue::Number(value),
            }],
            expected: Expected::NOTHING,
        };
        assert!(rig.app.execute(&touch).is_err(), "{command} {value}");
    }
    assert_eq!(rig.project(), before);
}

#[test]
fn a_late_request_writes_where_the_hand_was() {
    let mut rig = Rig::armed(4.0);
    rig.play(480); // 1 拍め
    let moved = rig.now();
    rig.play(300);
    // 300 ms 待たされて届いた。
    rig.hand("a", HandGrip::Held, MixParam::Pan, &[(moved, 0.5)]);
    let grip = HandGrip::Released { at: moved + 250 };
    rig.play(300);
    rig.hand("a", grip, MixParam::Pan, &[]);
    assert!(close(rig.at(PAN, 0.95), 0.0));
    assert!(close(rig.at(PAN, 1.05), 0.5));
    assert!(close(rig.at(PAN, 1.45), 0.5));
    assert!(close(rig.at(PAN, 1.55), 0.0));
}

#[test]
fn leaving_and_losing_the_stream_write_what_was_moved() {
    for leave in [true, false] {
        let mut rig = Rig::armed(4.0);
        rig.play(480);
        rig.turn_now("a", 0.5);
        rig.play(200);
        rig.turn_now("a", 0.7);
        if leave {
            rig.app.leave();
        } else {
            rig.deck.0.lock().expect("stage").open = false;
            assert_eq!(rig.app.tend_writing().len(), 1);
        }
        assert!(close(rig.at(PAN, 1.2), 0.5), "{leave}");
    }
}

#[test]
fn another_hand_on_the_same_knob_ends_the_first() {
    let mut rig = Rig::armed(4.0);
    rig.turn_now("a", 0.5);
    rig.play(200);
    rig.turn_now("b", -0.5);
    assert!(close(rig.at(PAN, 0.2), 0.5));
    rig.play(200);
    rig.release("b");
    assert!(close(rig.at(PAN, 0.2), 0.5));
    assert!(close(rig.at(PAN, 0.6), -0.5));
    rig.run(Command::Undo);
    assert!(close(rig.at(PAN, 0.2), 0.5) && close(rig.at(PAN, 0.6), 0.0));
}

#[test]
fn a_loose_hand_waits_for_a_held_one() {
    let mut rig = Rig::armed(4.0);
    let view = rig.turn_now("a", 0.5);
    let now = rig.now();
    rig.hand("midi", HandGrip::Loose, MixParam::VolumeDb, &[(now, -6.0)]);
    let revision = rig.play(LET_GO_MS + 200);
    assert!(
        revision.is_empty(),
        "掴んでいる手の見ている revision を進めない"
    );
    assert!(view.playhead.writing.is_some());
    rig.release("a");
    rig.play(50);
    assert!(close(rig.at(VOLUME, 1.0), -6.0));
    assert!(
        close(rig.at(VOLUME, 1.95), 0.0),
        "放したことになったところまで"
    );
}

#[test]
fn a_deleted_clip_takes_nothing_with_it() {
    let mut rig = Rig::armed(4.0);
    rig.turn_now("a", 0.5);
    rig.play(200);
    rig.run(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(1_000);
    rig.run(Command::Undo);
    assert!(close(rig.at(PAN, 0.2), 0.5), "消す前に書いてある");
}

/// 触っているものを終わらせる依頼も、断られるなら、触っているままにする。
#[test]
fn a_refused_request_leaves_the_hand_on_the_knob() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    let view = rig.turn_now("a", 0.5);
    rig.play(200);
    let elsewhere = Expected {
        document: Some(aoto_ipc::DocumentId::named(b"another")),
        revision: None,
    };
    let stale = Expected {
        document: None,
        revision: Some((view.revision.get() - 1).into()),
    };
    let ask = |command: &Command, expected| Request::Dispatch {
        command: command.clone(),
        expected,
        gesture: None,
    };
    let refused = [
        ask(&Command::Undo, elsewhere),
        ask(&Command::Undo, stale),
        ask(&Command::TempoSet { bpm: -1.0 }, Expected::NOTHING),
        ask(&Command::Redo, Expected::NOTHING),
        ask(
            &Command::ClipClear {
                track: 9.into(),
                scene: 1.into(),
            },
            Expected::NOTHING,
        ),
        Request::Batch {
            commands: vec![Command::TempoSet { bpm: 90.0 }, Command::Undo],
            expected: Expected::NOTHING,
            gesture: None,
        },
        // 保存先がない。
        Request::Save {
            path: None,
            overwrite: None,
            expected: Expected::NOTHING,
        },
        // 触っているものは、保存していない作業。
        Request::Quit {
            discard: false,
            expected: Expected::NOTHING,
        },
        Request::Open {
            path: "/nowhere/at/all.aoto".into(),
            expected: Expected::NOTHING,
        },
        Request::Touch {
            gesture: "b".into(),
            grip: HandGrip::Held,
            commands: vec![turn(MixParam::Pan, 7.0)],
            moves: Vec::new(),
            expected: Expected::NOTHING,
        },
    ];
    let before = rig.app.document().session().clone();
    for request in &refused {
        assert!(rig.app.execute(request).is_err(), "{request:?}");
        assert_eq!(rig.app.document().session(), &before, "{request:?}");
        let writing = rig.app.playhead().playhead.writing.expect("armed");
        assert_eq!(writing.hands.len(), 1, "{request:?}");
    }
    assert_eq!(rig.app.tend_writing().len(), 0);
    rig.play(200);
    rig.release("a");
    assert!(close(rig.at(PAN, 1.7), 0.5), "1 つの線のまま");
    rig.run(Command::Undo);
    assert!(rig.app.execute(&dispatch(Command::Undo)).is_ok());
}

/// 前提が、書く前の revision でも、保存・編集・Undo は通り、線は自分の知らせを持つ。
#[test]
fn a_premise_from_before_the_line_holds_for_every_kind_of_request() {
    let path = std::env::temp_dir().join(format!("aoto-knob-writing-{}.aoto", std::process::id()));
    drop(std::fs::remove_file(&path));
    for (at, name) in ["save", "edit", "undo", "later"].into_iter().enumerate() {
        let mut rig = Rig::armed(4.0);
        rig.play(480);
        let view = rig.turn_now("a", 0.5);
        rig.play(200);
        let expected = Expected::seen(view.document, view.revision);
        let rename = Command::TrackRename {
            track: 1.into(),
            name: "x".into(),
        };
        let request = match at {
            0 => Request::Save {
                path: Some(path.clone()),
                overwrite: None,
                expected,
            },
            2 => Request::Dispatch {
                command: Command::Undo,
                expected,
                gesture: None,
            },
            _ => Request::Dispatch {
                command: rename,
                expected,
                gesture: None,
            },
        };
        if name == "later" {
            // もう書いたあとに届いた。
            rig.release("a");
        }
        rig.app
            .execute(&request)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let told = rig.app.tend_writing();
        assert_eq!(told.len(), 1, "{name}: 線の知らせは、依頼とは別");
        if name == "undo" {
            assert_eq!(rig.at(PAN, 1.2), None);
        } else {
            assert!(close(rig.at(PAN, 1.2), 0.5), "{name}");
        }
        if name == "save" {
            let saved = aoto_file::load(&path).expect("load");
            assert_eq!(saved.project(), rig.app.document().session().project());
            assert!(!rig.app.dirty());
        }
    }
    drop(std::fs::remove_file(&path));
}

/// 触っている線を変える編集は、触っているものを終わらせない。放したら、変わった線の上に書く。
#[test]
fn an_edit_of_the_line_under_the_hand_is_kept_around_what_the_hand_did() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    let view = rig.turn_now("a", 0.5);
    rig.play(200);
    let set = Request::Dispatch {
        command: Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: EnvelopeTarget::TrackMix {
                param: MixParam::Pan,
            },
            points: vec!["0:-1".parse().expect("point")],
        },
        expected: Expected::seen(view.document, view.revision),
        gesture: None,
    };
    rig.app.execute(&set).expect("nothing was written yet");
    rig.play(200);
    rig.release("a");
    assert!(close(rig.at(PAN, 0.5), -1.0));
    assert!(close(rig.at(PAN, 1.5), 0.5));
    assert!(close(rig.at(PAN, 3.0), -1.0));
}

#[test]
fn a_hand_on_a_knob_is_unsaved_work() {
    let path = std::env::temp_dir().join(format!("aoto-knob-quit-{}.aoto", std::process::id()));
    drop(std::fs::remove_file(&path));
    let mut rig = Rig::armed(4.0);
    let save = |rig: &mut Rig| {
        let path = Some(path.clone());
        let request = Request::Save {
            path,
            overwrite: None,
            expected: Expected::NOTHING,
        };
        rig.app.execute(&request).expect("save")
    };
    let quit = |discard| Request::Quit {
        discard,
        expected: Expected::NOTHING,
    };
    // 掴んだまま保存し、同じ値のまま動かす: 文書は変わらないが、書くものがある。
    rig.turn_now("a", 0.5);
    rig.play(100);
    assert!(!save(&mut rig).dirty);
    let view = rig.turn_now("a", 0.5);
    drop(std::fs::remove_file(&path));
    assert!(view.dirty);
    assert!(rig.app.execute(&quit(false)).is_err());
    rig.play(100);
    let view = rig.release("a");
    assert!(view.dirty);
    rig.turn_now("a", 0.6);
    rig.app.execute(&quit(true)).expect("discarded");
    rig.app.leave();
    assert!(!close(rig.at(PAN, 0.4), 0.6), "捨てると言ったもの");
}

/// 放したと言わずにいなくなった相手の手も、いつまでも残らない。
#[test]
fn a_hand_that_never_says_it_let_go_is_let_go() {
    let mut rig = Rig::armed(4.0);
    rig.play(480);
    rig.turn_now("a", 0.5);
    assert_eq!(rig.play(LET_GO_HELD_MS - 200).len(), 0);
    assert_eq!(rig.play(400).len(), 1);
    assert!(close(rig.at(PAN, 1.2), 0.5));
}

/// 動かしてから届くまでのあいだに、時計が直される。その動きの場所は分からなくなるが、順も、続きも、線も失わない。
#[test]
fn a_wall_clock_that_jumps_on_the_way_keeps_the_order_and_the_rest() {
    for skew in [-3_600_000_i64, -400, -100, 100, 400, 3_600_000] {
        let mut rig = Rig::armed(4.0);
        rig.play(480); // 1 拍め
        rig.turn_now("a", 0.5);
        rig.play(250); // 1.5 拍
        let before = rig.now();
        rig.deck.0.lock().expect("stage").skew = skew;
        // 直される前と後の動きが、1 つの依頼に入る。
        let moves = [(before, 0.4), (rig.now(), 0.2)];
        rig.hand("a", HandGrip::Held, MixParam::Pan, &moves);
        rig.play(250); // 2 拍
        rig.turn_now("a", -0.5);
        rig.play(250);
        rig.release("a");
        assert!(close(rig.at(PAN, 0.9), 0.0), "{skew}");
        assert!(close(rig.at(PAN, 1.8), 0.2), "{skew}");
        assert!(close(rig.at(PAN, 2.2), -0.5), "{skew}");
        assert!(close(rig.at(PAN, 3.0), 0.0), "{skew}");
    }
}

/// 触っているあいだに、時計が直される。
#[test]
fn a_wall_clock_that_jumps_neither_moves_nor_loses_the_line() {
    for skew in [-3_600_000_i64, -400, -100, -5, 5, 100, 400, 3_600_000] {
        for loose in [false, true] {
            let mut rig = Rig::armed(4.0);
            rig.play(480); // 1 拍め
            let grip = if loose {
                HandGrip::Loose
            } else {
                HandGrip::Held
            };
            let go = |rig: &mut Rig, value: f32| {
                let now = rig.now();
                rig.hand("a", grip, MixParam::Pan, &[(now, value)]);
            };
            go(&mut rig, 0.5);
            rig.play(250); // 1.5 拍
            rig.deck.0.lock().expect("stage").skew = skew;
            go(&mut rig, 0.2);
            rig.play(250); // 2 拍
            go(&mut rig, -0.5);
            rig.play(250); // 2.5 拍
            if loose {
                rig.play(LET_GO_MS);
            } else {
                rig.release("a");
            }
            let why = format!("{skew} {loose}");
            assert!(close(rig.at(PAN, 0.9), 0.0), "{why}");
            assert!(close(rig.at(PAN, 1.2), 0.5), "{why}");
            assert!(close(rig.at(PAN, 1.8), 0.2), "{why}");
            assert!(close(rig.at(PAN, 2.2), -0.5), "{why}");
            let project = rig.project();
            let clip = project.tracks[0].clips[0].as_ref().expect("clip");
            let points = &clip.envelope(PAN).expect("line").points;
            assert!(
                points.windows(2).all(|own| own[0].beat < own[1].beat),
                "{why}"
            );
            assert!(
                points.iter().all(|own| (0.0..4.0).contains(&own.beat)),
                "{why}"
            );
        }
    }
}

#[derive(Debug, Clone)]
enum Step {
    Play(u64),
    /// どのつまみ、どの値、どれだけ前に動かしたか。
    Hold(usize, i8, u64),
    Loose(usize, i8),
    Release(usize),
    Launch(usize),
    StopTrack,
    Stop,
    Start,
    Rename,
    Delete,
    Undo,
    New,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => (1_u64..40).prop_map(|own| Step::Play(own * 10)),
        9 => (0_usize..2, -10_i8..=10, 0_u64..10).prop_map(|(knob, value, ago)| Step::Hold(knob, value, ago)),
        3 => (0_usize..2, -10_i8..=10).prop_map(|(knob, value)| Step::Loose(knob, value)),
        3 => (0_usize..2).prop_map(Step::Release),
        2 => (1_usize..=2).prop_map(Step::Launch),
        1 => Just(Step::StopTrack),
        1 => Just(Step::Stop),
        1 => Just(Step::Start),
        1 => Just(Step::Rename),
        1 => Just(Step::Delete),
        2 => Just(Step::Undo),
        1 => Just(Step::New),
    ]
}

/// 触っているあいだに、鳴っていたクリップの頭からの長さと、つまみの値。ブロックごとに書き留める。
#[derive(Debug, Clone)]
struct Tape {
    knob: usize,
    clip: ClipId,
    launch: u64,
    heard: Vec<(f64, f64)>,
    /// 放すときの分からない手が、最後に動いたとき。
    loose: Option<u64>,
    /// 放したことになってからのぶん。また動いたら、続きになる。
    after: Vec<(f64, f64)>,
    old: Vec<Option<f64>>,
    before: f64,
}

const KNOBS: [(MixParam, Automated, f64); 2] =
    [(MixParam::Pan, PAN, 0.1), (MixParam::VolumeDb, VOLUME, 0.5)];
const GRID: usize = 64;
const BEATS: f64 = 2.0;

fn grid(at: usize) -> f64 {
    f64::from(u32::try_from(at).expect("small")) * BEATS / 64.0
}

fn lines(project: &Project, clip: ClipId, target: Automated) -> Option<Vec<Option<f64>>> {
    let clips = project
        .tracks
        .iter()
        .flat_map(|own| own.clips.iter().flatten());
    let clip = clips.into_iter().find(|own| own.id == clip)?;
    Some(
        (0..GRID)
            .map(|at| value_at(clip, target, grid(at)))
            .collect(),
    )
}

impl Tape {
    /// 書かれた線 `now` が、書き留めたものと合うか。
    fn check(&self, now: &[Option<f64>]) -> Result<(), TestCaseError> {
        // 線でつなぐ長さと、ブロック 2 つ。
        let near = (JOINED_MS + 3 * BLOCK_MS) as f64 / 500.0;
        let (Some(first), Some(last)) = (self.heard.first(), self.heard.last()) else {
            return Ok(());
        };
        let slack = STEP * 80.0 + 1e-3;
        for (at, found) in now.iter().enumerate() {
            let beat = grid(at);
            // この場所を通った、いちばん新しいとき。
            let laps = ((last.0 - beat) / BEATS).floor();
            let when = beat + laps * BEATS;
            let edge = |own: f64| {
                let off = (own - beat).rem_euclid(BEATS);
                off.min(BEATS - off) < near
            };
            if edge(first.0) || edge(last.0) {
                continue;
            }
            let found = found.expect("an envelope is everywhere");
            let (low, high) = if when < first.0 {
                let own = self.old[at].unwrap_or(self.before);
                (own, own)
            } else {
                let around = self.heard.iter().filter(|own| (own.0 - when).abs() <= near);
                around.fold((f64::MAX, f64::MIN), |own, (_, value)| {
                    (own.0.min(*value), own.1.max(*value))
                })
            };
            prop_assert!(
                low - slack <= found && found <= high + slack,
                "{beat} 拍: {found} は {low} から {high} のはず: {self:?}"
            );
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// 何をどの順でしても: 線が変わるのは、触っていたものが終わったときだけで、鳴っていたとおりになる。終わったものは、必ず書かれる。
    #[test]
    fn whatever_happens_the_line_is_what_was_heard(steps in prop::collection::vec(step(), 1..40)) {
        let mut rig = Rig::armed(BEATS);
        let mut tapes: Vec<Tape> = Vec::new();
        let gestures = ["hand:pan", "hand:volume"];
        for step in steps {
            let before = rig.project();
            let blocks = match step {
                Step::Play(ms) => ms / BLOCK_MS,
                _ => 1,
            };
            let mut touch = None;
            let ends_all = match &step {
                Step::Play(_) => false,
                Step::Hold(knob, value, _) | Step::Loose(knob, value) => {
                    let (param, target, unit) = KNOBS[*knob];
                    #[expect(clippy::cast_possible_truncation, reason = "小さい数")]
                    let value = (f64::from(*value) * unit) as f32;
                    let at = rig.now();
                    let grip = if let Step::Hold(_, _, ago) = step {
                        let moves = [(at - ago, value)];
                        rig.hand(gestures[*knob], HandGrip::Held, param, &moves);
                        true
                    } else {
                        rig.hand(gestures[*knob], HandGrip::Loose, param, &[(at, value)]);
                        false
                    };
                    touch = Some((*knob, target, grip));
                    false
                }
                Step::Release(knob) => {
                    let at = rig.now();
                    rig.hand(gestures[*knob], HandGrip::Released { at }, KNOBS[*knob].0, &[]);
                    false
                }
                Step::Launch(scene) => {
                    drop(rig.app.execute(&dispatch(Command::ClipLaunch { track: 1.into(), scene: (*scene).into() })));
                    false
                }
                Step::StopTrack => {
                    drop(rig.app.execute(&dispatch(Command::TrackStop { track: 1.into() })));
                    false
                }
                other => {
                    let command = match other {
                        Step::Stop => Command::TransportStop,
                        Step::Start => Command::TransportStart,
                        Step::Rename => Command::TrackRename { track: 1.into(), name: format!("{}", rig.now()) },
                        Step::Delete => Command::ClipClear { track: 1.into(), scene: 2.into() },
                        _ => Command::Undo,
                    };
                    let request = if matches!(other, Step::New) {
                        Request::New { expected: Expected::NOTHING }
                    } else {
                        dispatch(command)
                    };
                    drop(rig.app.execute(&request));
                    true
                }
            };
            let after = rig.project();
            if matches!(step, Step::New) {
                prop_assert_eq!(rig.app.playhead().playhead.writing, None);
                return Ok(());
            }
            // 触り始めたら、書き留め始める。
            let heard = rig.deck.playhead(rig.app.document()).expect("open");
            let runtime = rig.app.document().session().runtime_as_of(&heard.launches);
            let track: TrackId = after.tracks[0].id;
            let own = runtime.sounding_on(track).filter(|_| heard.rolling);
            if let (Some((knob, target, held)), Some(own)) = (touch, own) {
                let goes_on = |tape: &Tape| tape.knob == knob && tape.launch == own.launch;
                let loose = (!held).then(|| rig.now());
                if let Some(tape) = tapes.iter_mut().find(|tape| goes_on(tape)) {
                    tape.loose = loose;
                    let after = std::mem::take(&mut tape.after);
                    tape.heard.extend(after);
                } else {
                    tapes.push(Tape {
                        knob,
                        clip: own.clip,
                        launch: own.launch,
                        heard: Vec::new(),
                        loose,
                        after: Vec::new(),
                        old: lines(&before, own.clip, target).unwrap_or_default(),
                        before: f64::from(before.tracks[0].strip.get(KNOBS[knob].0)),
                    });
                }
            }
            let note = |rig: &Rig, tapes: &mut Vec<Tape>| {
                let heard = rig.deck.playhead(rig.app.document()).expect("open");
                let runtime = rig.app.document().session().runtime_as_of(&heard.launches);
                let Some(own) = runtime.sounding_on(track).filter(|_| heard.rolling) else { return };
                let strip = &rig.app.document().session().project().tracks[0].strip;
                for tape in tapes.iter_mut().filter(|tape| tape.launch == own.launch) {
                    let value = f64::from(strip.get(KNOBS[tape.knob].0));
                    let gone = own.origin.elapsed(heard.position).to_f64();
                    // 見回りは 50 ms ごとではなく、ブロックごと。
                    if tape.loose.is_some_and(|last| rig.now() > last + LET_GO_MS) {
                        tape.after.push((gone, value));
                    } else {
                        tape.heard.push((gone, value));
                    }
                }
            };
            // 終わったものを、書かれた線と比べる。
            let settle = |rig: &Rig, tapes: &mut Vec<Tape>, undone: bool| -> Result<(), TestCaseError> {
                let writing = rig.app.playhead().playhead.writing;
                let hands = writing.map_or_default(|own| own.hands);
                let project = rig.project();
                for tape in std::mem::take(tapes) {
                    let target = KNOBS[tape.knob].1;
                    if hands.iter().any(|own| own.clip == tape.clip && own.target == target) {
                        tapes.push(tape);
                    } else if let Some(now) = lines(&project, tape.clip, target).filter(|_| !undone) {
                        if tape.heard.len() > 1 {
                            prop_assert!(now[0].is_some(), "書かれなかった: {tape:?}");
                            tape.check(&now)?;
                        }
                    }
                }
                Ok(())
            };
            note(&rig, &mut tapes);
            settle(&rig, &mut tapes, matches!(step, Step::Undo))?;
            if ends_all {
                prop_assert!(tapes.is_empty(), "{step:?} の前に、書き終えている");
            }
            for _ in 0..blocks {
                rig.block();
                note(&rig, &mut tapes);
                rig.app.tend_writing();
                settle(&rig, &mut tapes, false)?;
            }
            prop_assert_eq!(&rig.project().scenes, &after.scenes);
        }
        // Undo を、端から端まで。
        rig.run(Command::EnvelopeArm { armed: false });
        let end = rig.project();
        let mut undone = 0;
        while rig.app.execute(&dispatch(Command::Undo)).is_ok() {
            undone += 1;
        }
        for _ in 0..undone {
            rig.run(Command::Redo);
        }
        prop_assert_eq!(rig.project(), end);
    }
}

/// 割り当てたつまみを、16 ms ごとではなく、まとめて 300 ms ぶん当てても、動かしたとおりに書く。
#[test]
fn a_mapped_controller_writes_every_value_it_passed() {
    let mut rig = Rig::new(4.0);
    rig.run(Command::MappingAdd {
        source: "1/cc/20".parse().expect("source"),
        target: "track_mix/1/pan".parse().expect("target"),
    });
    rig.run(Command::EnvelopeArm { armed: true });
    rig.run(Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.play(500); // 1 拍め
    let mut surface = Surface::default();
    let mut operator = Operator::default();
    let ns = |rig: &Rig| (rig.now() - EPOCH) * 1_000_000;
    let mut send = |rig: &mut Rig, value: u8, apply: bool| {
        let document = rig.app.document();
        let sight = Sight::of(document);
        surface.follow(&sight);
        let message = MidiMessage::Control {
            channel: 0,
            controller: 20,
            value,
        };
        surface.receive(&Input::INJECTED, None, ns(rig), message);
        if apply {
            let now = ns(rig);
            let portion = surface.take(&mut rig.app, usize::MAX, now);
            let ran = operator.run(portion);
            assert!(ran.failed.is_empty(), "{:?}", ran.failed);
            surface.settle(&operator);
        }
    };
    send(&mut rig, 64, true); // つかむ (真ん中)
    for step in 0..30_u8 {
        rig.play(10);
        send(&mut rig, if step < 15 { 100 } else { 20 }, step == 29);
    }
    rig.play(LET_GO_MS + 100);
    // 1.0 から 1.3 拍が 100 (パン 0.57)、1.6 拍までが 20 (パン -0.69)。
    assert!(rig.at(PAN, 1.2).is_some_and(|own| own > 0.5));
    assert!(rig.at(PAN, 1.5).is_some_and(|own| own < -0.6));
}
