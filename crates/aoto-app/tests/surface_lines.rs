//! 線が動かしている値を、MIDI のつまみで取る (`aoto_app::surface`): 鳴っている値から始まり、跳ばない。位置は、音声の代わりが言う。

#![cfg(test)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use aoto_app::surface::{Input, Operator, Sight, Surface, NEAR};
use aoto_app::{Acknowledged, App, AudioAsk, Document, Sound};
use aoto_core::{
    share_of, Beats, Command, Host, LaunchReport, LineHome, MidiMessage, MixParam, ParamId,
    ParamValue, ResumeScope, Session,
};
use aoto_ipc::{AudioRefusal, AudioReport, Heard, Request};
use proptest::prelude::*;

const MS: u64 = 1_000_000;
const PAN: &str = "track_mix/1/pan";

/// 音声の代わり: 言われた位置を言う。
#[derive(Clone, Default)]
struct Ear(Arc<Said>);

#[derive(Default)]
struct Said {
    /// 位置 (tick)。0 なら、流れがない: 曲の頭は 1 とする。
    tick: AtomicU64,
    pending: AtomicBool,
}

impl Sound for Ear {
    fn publish(&mut self, _: &Document) {}
    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        panic!("音声の依頼はしない")
    }
    fn launches(&self, _: &Document) -> Acknowledged {
        Acknowledged {
            idle: true,
            report: LaunchReport::default(),
        }
    }
    fn playhead(&self, _: &Document) -> Option<Heard> {
        let tick = self.0.tick.load(Ordering::Relaxed).checked_sub(1)?;
        Some(Heard {
            position: Beats::from_ticks(tick),
            rolling: true,
            count_in_left: None,
            played_seconds: None,
            at_ms: 1,
            unix_ms: 1_000_000,
            grain_ms: 1,
            pending: self.0.pending.load(Ordering::Relaxed),
            launches: LaunchReport::default(),
        })
    }
}

struct Stage {
    app: App,
    ear: Ear,
    surface: Surface,
    operator: Operator,
    now: u64,
    done: Vec<Request>,
}

impl Stage {
    /// トラック 1 に、曲のパンの線 (0 拍で 0 から 16 拍で 1。つまみの目盛りで 0.5 から 1)。パンは、つまみの目盛りで 0.5。
    fn new(mappings: &[(&str, &str)]) -> Self {
        let mut session = Session::demo();
        for (source, target) in mappings {
            let source = source.parse().expect("source");
            let target = target.parse().expect("target");
            let command = Command::MappingAdd { source, target };
            session.dispatch(&command).expect("map");
        }
        let ear = Ear::default();
        let mut stage = Self {
            app: App::with_sound(session, ear.clone()),
            ear,
            surface: Surface::default(),
            operator: Operator::default(),
            now: 0,
            done: Vec::new(),
        };
        stage.follow();
        stage.draw("track_mix/pan", "0:0 16:1");
        stage
    }

    fn follow(&mut self) {
        self.surface.follow(&Sight::of(self.app.document()));
    }

    fn edit(&mut self, command: Command) {
        self.app.execute(&Request::dispatch(command)).expect("edit");
        self.follow();
    }

    fn draw(&mut self, target: &str, points: &str) {
        let points = points.split(' ').map(|own| own.parse().expect("point"));
        self.edit(Command::EnvelopeSet {
            track: 1.into(),
            scene: LineHome::Song,
            target: target.parse().expect("target"),
            points: points.collect(),
        });
    }

    /// 曲は、いま `beat` 拍のところ。
    fn at(&self, beat: f64) {
        let tick = Beats::from_f64(beat).expect("beat").ticks();
        self.ear.0.tick.store(tick + 1, Ordering::Relaxed);
    }

    fn cc(&mut self, controller: u8, value: u8) {
        let input = Input::device(1, Arc::from("101"));
        let message = MidiMessage::Control {
            channel: 0,
            controller,
            value,
        };
        assert!(self.surface.receive(&input, None, self.now, message));
    }

    /// 16 ms 待って、当てる。
    fn run(&mut self) {
        self.now += 16 * MS;
        let portion = self.surface.take(&mut self.app, usize::MAX, self.now);
        let ran = self.operator.run(portion);
        assert!(ran.failed.is_empty(), "{:?}", ran.failed);
        self.done.extend(ran.done.into_iter().map(|(_, own)| own));
        self.follow();
        self.surface.settle(&self.operator);
    }

    fn turn(&mut self, controller: u8, value: u8) {
        self.cc(controller, value);
        self.run();
    }

    /// トラック 1 のパンを、0 から 1 で。
    fn pan(&self) -> f64 {
        let project = self.app.document().session().project();
        f64::midpoint(f64::from(project.tracks[0].strip.pan), 1.0)
    }

    fn taken(&self) -> usize {
        self.app.document().session().runtime().overrides().len()
    }

    fn depth(&self) -> usize {
        self.app.document().session().undo_depth()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn an_encoder_starts_from_what_the_line_plays() {
    let mut stage = Stage::new(&[("1/cc-twos/16", PAN)]);
    let depth = stage.depth();
    stage.at(8.0);
    stage.turn(16, 1);
    assert!(near(stage.pan(), 0.75 + 1.0 / 128.0), "{}", stage.pan());
    assert_eq!(stage.taken(), 1);
    // そこからは手のもの: 線が進んでも、しまってある値から続く。
    stage.at(12.0);
    stage.turn(16, 2);
    assert!(near(stage.pan(), 0.75 + 3.0 / 128.0), "{}", stage.pan());
    assert_eq!(stage.depth(), depth + 1);
    stage.edit(Command::Undo);
    assert!(near(stage.pan(), 0.5));
}

/// 拾い上げが待つのは、鳴っている値。しまってある値を通っても、つかまない。
#[test]
fn a_knob_is_picked_up_where_the_line_is() {
    let mut stage = Stage::new(&[("1/cc/16", PAN)]);
    stage.at(8.0);
    for value in [40, 63, 64, 80, 90] {
        stage.turn(16, value);
        assert_eq!(
            (stage.taken(), stage.surface.waiting().len()),
            (0, 1),
            "{value}"
        );
    }
    assert_eq!(stage.done, []);
    stage.turn(16, 96);
    assert!(near(stage.pan(), share_of(96)));
    assert_eq!((stage.taken(), stage.surface.waiting().len()), (1, 0));
}

/// 回し終えたところが、しまってある値でも、線から取る。編集は何も変わらないので、Undo の段は増えず、そのまま回せば 1 段。
#[test]
fn a_turn_that_ends_on_the_stored_value_takes_it_from_the_line() {
    let mut stage = Stage::new(&[("1/cc-twos/16", PAN)]);
    let depth = stage.depth();
    // 線は、つまみの目盛りで 0.5 + 1/128。
    stage.at(0.25);
    stage.turn(16, 127);
    assert_eq!((stage.pan(), stage.taken(), stage.depth()), (0.5, 1, depth));
    stage.at(8.0);
    stage.turn(16, 4);
    stage.turn(16, 4);
    assert!(near(stage.pan(), 0.5 + 8.0 / 128.0), "{}", stage.pan());
    assert_eq!(stage.depth(), depth + 1);
}

/// ほかのつまみと一緒に回しても、同じ。1 つのバッチの中では、値の変わらない編集は、動かしたことにならない。
#[test]
fn a_turn_that_ends_on_the_stored_value_counts_beside_another_knob_too() {
    let knobs = [
        ("1/cc-twos/16", PAN),
        ("1/cc-twos/17", "track_mix/1/volume_db"),
    ];
    let mut stage = Stage::new(&knobs);
    let depth = stage.depth();
    stage.at(0.25);
    stage.cc(16, 127);
    stage.cc(17, 1);
    stage.run();
    // 音量に線はない: 上書きになるのは、パンだけ。
    assert_eq!((stage.pan(), stage.taken()), (0.5, 1));
    stage.edit(Command::Undo);
    assert_eq!(stage.depth(), depth);
}

/// 線は、動かないつまみの上を通る。同じ位置がもう 1 度届いても、何も送らず、線から取らない。
#[test]
fn a_knob_that_stays_sends_nothing_while_the_line_passes() {
    let mut stage = Stage::new(&[("1/cc/16", PAN)]);
    for beat in [0.0, 4.0, 7.9, 8.0, 8.1, 12.0] {
        stage.at(beat);
        stage.turn(16, 95);
    }
    assert_eq!((stage.done.len(), stage.taken(), stage.pan()), (0, 0, 0.5));
}

/// 位置が分からなければ (音声の流れがない、移ったばかり)、いままでどおり、しまってある値から。
#[test]
fn without_a_known_position_it_starts_from_the_stored_value() {
    for pending in [false, true] {
        let mut stage = Stage::new(&[("1/cc-twos/16", PAN), ("1/cc/17", PAN)]);
        if pending {
            stage.at(8.0);
            stage.ear.0.pending.store(true, Ordering::Relaxed);
        }
        stage.turn(17, 50);
        stage.turn(17, 70);
        assert!(near(stage.pan(), share_of(70)), "{}", stage.pan());
        stage.edit(Command::Undo);
        stage.turn(16, 1);
        assert!(near(stage.pan(), 0.5 + 1.0 / 128.0), "{}", stage.pan());
    }
}

/// 線に戻したら、つまみはもう離れている: 続けて回しても、鳴っている値を通るまで待つ。
#[test]
fn a_knob_lets_go_when_the_line_takes_the_value_back() {
    let mut stage = Stage::new(&[("1/cc/16", PAN)]);
    stage.at(0.0);
    stage.turn(16, 60);
    stage.turn(16, 70);
    assert_eq!(stage.taken(), 1);
    stage.edit(Command::EnvelopeResume {
        scope: ResumeScope::All,
    });
    stage.at(8.0);
    let before = stage.done.len();
    stage.turn(16, 72);
    assert_eq!((stage.done.len(), stage.taken()), (before, 0));
    stage.turn(16, 97);
    assert_eq!(stage.taken(), 1);
    assert!(near(stage.pan(), share_of(97)));
}

/// ループの終わりちょうどは、始まり。
#[test]
fn the_end_of_the_loop_is_its_start() {
    let mut stage = Stage::new(&[("1/cc-twos/16", PAN)]);
    let (start, end) = ("2:1", "3:1");
    stage.edit(Command::LoopSet {
        start: start.parse().expect("a position"),
        end: end.parse().expect("a position"),
    });
    stage.edit(Command::LoopSetEnabled { enabled: true });
    stage.at(8.0);
    stage.turn(16, 1);
    assert!(near(stage.pan(), 0.625 + 1.0 / 128.0), "{}", stage.pan());
}

/// マクロの線。マクロのつまみは線の位置から、先のつまみは、線が回している値から。一緒に回せば、先は、マクロが回したところから。
#[test]
fn a_line_of_a_macro_is_where_both_knobs_start() {
    let track = Host::Track(1.into());
    let (rack, device, param) = (1.into(), 2.into(), ParamId::DriveDb);
    let knobs = [
        ("1/cc-twos/16", "macro/1/1.1"),
        ("1/cc-twos/17", "device_param/1/2/drive_db"),
    ];
    for (own, other) in [(true, false), (false, true), (true, true)] {
        let mut stage = Stage::new(&[]);
        let (first, last, name) = (2.into(), 4.into(), None);
        stage.edit(Command::RackGroup { track, first, last });
        stage.edit(Command::MacroAdd { track, rack, name });
        stage.edit(Command::MacroMap {
            track,
            r#macro: "1.1".parse().expect("macro"),
            device,
            param,
            from: None,
            to: None,
        });
        for (source, target) in knobs {
            let source = source.parse().expect("source");
            let target = target.parse().expect("target");
            stage.edit(Command::MappingAdd { source, target });
        }
        stage.draw("macro/1.1", "0:0 16:1");
        stage.at(8.0);
        if own {
            stage.cc(16, 8);
        }
        if other {
            stage.cc(17, 4);
        }
        stage.run();
        let project = stage.app.document().session().project();
        let place = f64::from(project.tracks[0].racks[0].macros[0].value);
        let drive = project.tracks[0].devices[1].settings.get(param);
        let drive = f64::from(drive.and_then(ParamValue::number).expect("number"));
        let turned = f64::from(u8::from(own)) * 8.0 / 128.0;
        let descriptor = param.descriptor().range;
        let aoto_core::Range::Number { min, max, .. } = descriptor else {
            panic!("{descriptor:?}")
        };
        let share = (drive - f64::from(min)) / f64::from(max - min);
        let wanted = 0.5 + turned + f64::from(u8::from(other)) * 4.0 / 128.0;
        assert!(
            (share - wanted).abs() < 1e-4,
            "{own} {other}: {share} {wanted}"
        );
        if own {
            assert!((place - 0.5 - turned).abs() < 1e-5, "{place}");
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// どこを鳴らしていても、線から取るところで跳ばない: エンコーダーは回したぶんだけ、つまみは、通ったところから動いたぶんまで。
    #[test]
    fn taking_a_value_from_a_line_never_jumps(
        points in prop::collection::vec((0.0f32..1.0, 0.1..3.0f64), 2..5),
        stored in -1.0f32..1.0,
        turns in prop::collection::vec((0.0..12.0f64, 0u8..128, any::<bool>(), any::<bool>()), 1..30),
    ) {
        let mut stage = Stage::new(&[("1/cc-twos/16", PAN), ("1/cc/17", PAN)]);
        let (track, param) = (1.into(), MixParam::Pan);
        stage.edit(Command::TrackSetMix { track, param, value: stored });
        let mut beat = 0.0;
        let drawn: Vec<(f64, f64)> = points.iter().map(|(value, gap)| {
            beat += gap;
            (beat, f64::from(*value))
        }).collect();
        let text: Vec<String> = drawn.iter().map(|(beat, value)| format!("{beat}:{value}")).collect();
        stage.draw("track_mix/pan", &text.join(" "));
        let line = |beat: f64| {
            let after = drawn.iter().position(|own| own.0 > beat);
            let value = match after {
                None => drawn[drawn.len() - 1].1,
                Some(0) => drawn[0].1,
                Some(at) => {
                    let (from, to) = (drawn[at - 1], drawn[at]);
                    from.1 + (to.1 - from.1) * (beat - from.0) / (to.0 - from.0)
                }
            };
            f64::midpoint(value, 1.0)
        };
        let mut knob: Option<u8> = None;
        for (beat, value, encoder, back) in turns {
            stage.at(beat);
            if back {
                let scope = ResumeScope::All;
                stage.edit(Command::EnvelopeResume { scope });
            }
            let on_the_line = stage.taken() == 0;
            let heard = line(beat);
            let (taken, most) = if encoder {
                let steps = value % 4 + 1;
                stage.turn(16, steps);
                prop_assert_eq!(stage.taken(), 1);
                (true, f64::from(steps) / 128.0)
            } else {
                let moved = knob.map_or(0.0, |own| (share_of(own) - share_of(value)).abs());
                knob = Some(value);
                stage.turn(17, value);
                (stage.taken() == 1, moved + NEAR)
            };
            if on_the_line && taken {
                let jump = (stage.pan() - heard).abs();
                prop_assert!(jump <= most + 1e-3, "{beat} {value} {encoder}: {heard} -> {}", stage.pan());
            }
        }
    }
}
