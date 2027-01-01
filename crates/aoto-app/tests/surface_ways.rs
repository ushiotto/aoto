//! 14 bit の位置と、回した量で送るつまみ (`aoto_app::surface`)。機器がしたことから、値を素直に数えたものと比べる。時計は手で進める。

#![cfg(test)]

use std::sync::Arc;

use aoto_app::surface::{Input, Operator, Sight, Surface};
use aoto_app::App;
use aoto_core::{
    share_of, share_of_pair, Command, Host, LineHome, MidiMessage, ParamId, ParamValue, Session,
};
use aoto_ipc::Request;
use proptest::prelude::*;

const MS: u64 = 1_000_000;
const PAN: &str = "track_mix/1/pan";

struct Stage {
    app: App,
    surface: Surface,
    operator: Operator,
    now: u64,
    /// 通った依頼の数。
    done: usize,
}

impl Stage {
    fn new(mappings: &[(&str, &str)]) -> Self {
        let mut session = Session::demo();
        for (source, target) in mappings {
            let source = source.parse().expect("source");
            let target = target.parse().expect("target");
            session
                .dispatch(&Command::MappingAdd { source, target })
                .expect("map");
        }
        let mut stage = Self {
            app: App::new(session, |_| {}),
            surface: Surface::default(),
            operator: Operator::default(),
            now: 0,
            done: 0,
        };
        stage.follow();
        stage
    }

    fn follow(&mut self) {
        self.surface.follow(&Sight::of(self.app.document()));
    }

    fn edit(&mut self, command: Command) {
        self.app.execute(&Request::dispatch(command)).expect("edit");
        self.follow();
    }

    /// 届いて、受け取られた。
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
        self.done += ran.done.len();
        self.follow();
        self.surface.settle(&self.operator);
    }

    /// トラック 1 のパンを、0 から 1 で。
    fn pan(&self) -> f64 {
        let project = self.app.document().session().project();
        f64::midpoint(f64::from(project.tracks[0].strip.pan), 1.0)
    }

    fn depth(&self) -> usize {
        self.app.document().session().undo_depth()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

/// 上だけが届いたところでは、前の位置と次の位置のあいだにいる。下が届けば、ちょうど。
#[test]
fn the_upper_half_alone_never_overshoots() {
    let mut stage = Stage::new(&[("1/cc14/7", PAN)]);
    for (upper, lower) in [
        (0, 0),
        (64, 5),
        (70, 100),
        (71, 3),
        (70, 120),
        (70, 2),
        (3, 9),
    ] {
        let before = stage.pan();
        stage.cc(7, upper);
        stage.run();
        let (between, aim) = (stage.pan(), share_of_pair(upper, lower));
        // はじめの 1 度は、下をまだ知らない。
        if before != 0.5 {
            let (low, high) = (before.min(aim), before.max(aim));
            assert!(
                (low - 1e-5..=high + 1e-5).contains(&between),
                "{upper}:{lower} {between}"
            );
        }
        stage.cc(39, lower);
        stage.run();
        assert!(
            near(stage.pan(), aim) || (upper, lower) == (0, 0),
            "{upper}:{lower}"
        );
    }
    // 下だけ動いても、ついていく。
    stage.cc(39, 90);
    stage.run();
    assert!(near(stage.pan(), share_of_pair(3, 90)));
}

/// 下をけっして送らない機器は、7 bit のつまみとして、両端まで届く。
#[test]
fn a_device_that_sends_only_the_upper_half_reaches_both_ends() {
    let mut both = Stage::new(&[("1/cc14/7", PAN)]);
    for value in (0..=127).chain((0..127).rev()) {
        both.cc(7, value);
        both.run();
        if value >= 64 || both.done > 64 {
            assert!(near(both.pan(), share_of(value)), "{value}");
        }
    }
    assert!(near(both.pan(), 0.0));
}

/// 下を送るのをやめた機器も、上が 8 つ続けば、端まで届く。また送れば、14 bit に戻る。
#[test]
fn a_device_that_stops_sending_the_lower_half_still_reaches_the_end() {
    let mut stage = Stage::new(&[("1/cc14/7", PAN)]);
    for upper in 0..=100 {
        stage.cc(7, upper);
        stage.cc(39, 64);
    }
    stage.run();
    assert!(near(stage.pan(), share_of_pair(100, 64)));
    for upper in 120..=126 {
        stage.cc(7, upper);
        stage.run();
        assert!(near(stage.pan(), share_of_pair(upper, 0)), "{upper}");
    }
    stage.cc(7, 127);
    stage.run();
    assert!(near(stage.pan(), 1.0));
    stage.cc(39, 1);
    stage.run();
    assert!(near(stage.pan(), share_of_pair(127, 1)));
}

/// 上を知らないうちに下だけが届いても、値は動かず、拾い上げを待っていることにもならない。
#[test]
fn a_lower_half_without_an_upper_one_does_nothing() {
    let mut stage = Stage::new(&[("1/cc14/7", PAN)]);
    stage.cc(39, 64);
    stage.run();
    assert_eq!((stage.pan(), stage.done), (0.5, 0));
    assert_eq!(stage.surface.waiting(), &[]);
}

/// 14 bit でも、いまの値を通り過ぎるまで動かない。
#[test]
fn fourteen_bits_pick_the_value_up_like_seven() {
    let mut stage = Stage::new(&[("1/cc14/7", PAN)]);
    stage.cc(7, 10);
    stage.cc(39, 3);
    stage.run();
    assert_eq!((stage.pan(), stage.done), (0.5, 0));
    assert_eq!(stage.surface.waiting().len(), 1);
    stage.cc(7, 80);
    stage.cc(39, 3);
    stage.run();
    assert!(near(stage.pan(), share_of_pair(80, 3)));
    assert_eq!(stage.surface.waiting(), &[]);
}

/// 回した量は、画面が変えた値からも、そのまま続く: 拾い上げはない。
#[test]
fn an_encoder_goes_on_from_wherever_the_value_is() {
    let mut stage = Stage::new(&[("1/cc-sign/16", PAN)]);
    stage.cc(16, 65);
    stage.run();
    assert!(near(stage.pan(), 0.5 - 1.0 / 128.0));
    stage.edit(Command::TrackSetMix {
        track: 1.into(),
        param: aoto_core::MixParam::Pan,
        value: 0.5,
    });
    stage.cc(16, 2);
    stage.run();
    assert!(near(stage.pan(), 0.75 + 2.0 / 128.0));
    assert_eq!(stage.surface.waiting(), &[]);
}

/// 1 度回すのが、Undo 1 回。2 つのつまみで同じ先を回せば、どちらの量も効く。
#[test]
fn two_encoders_on_one_target_add_up_in_one_step_of_undo() {
    let mut stage = Stage::new(&[("1/cc-twos/16", PAN), ("1/cc-offset/17", PAN)]);
    let depth = stage.depth();
    for _ in 0..5 {
        stage.cc(16, 3);
        stage.cc(17, 63);
        stage.cc(16, 1);
        stage.run();
    }
    assert!(near(stage.pan(), 0.5 + 15.0 / 128.0));
    assert_eq!(stage.depth(), depth + 1);
    stage.edit(Command::Undo);
    assert_eq!(stage.pan(), 0.5);
}

/// 音声の流れがなければ、線がいまどこか分からないので、しまってある値から数える。触ったところから、手の上書き。流れがあるときは
/// `surface_lines.rs`。
#[test]
fn an_encoder_on_a_line_counts_from_the_stored_value_without_a_stream() {
    let mut stage = Stage::new(&[("1/cc-twos/16", PAN)]);
    // 曲の線は、止まっていても動かしている。
    stage.edit(Command::EnvelopeSet {
        track: 1.into(),
        scene: LineHome::Song,
        target: "track_mix/pan".parse().expect("target"),
        points: vec!["0:0.5".parse().expect("point")],
    });
    let taken = |stage: &Stage| stage.app.document().session().runtime().overrides().len();
    assert_eq!((stage.pan(), taken(&stage)), (0.5, 0));
    stage.cc(16, 1);
    stage.run();
    assert!(near(stage.pan(), 0.5 + 1.0 / 128.0), "{}", stage.pan());
    assert_eq!(taken(&stage), 1);
}

/// マクロとその先を 2 つのつまみで回す: どちらも自分の値から数え、先のつまみはマクロの位置を動かさない。先は、マクロが回したところから
/// 続く。どこで区切って当てても同じ。
#[test]
fn encoders_on_a_macro_and_its_target_do_not_pull_each_other() {
    let track = Host::Track(1.into());
    let (rack, device, param) = (1.into(), 2.into(), ParamId::DriveDb);
    let knobs = [
        ("1/cc-twos/16", "macro/1/1.1"),
        ("1/cc-twos/17", "device_param/1/2/drive_db"),
    ];
    for (split, macro_first) in [(false, true), (true, true), (false, false), (true, false)] {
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
        let order = if macro_first {
            [(16, 32), (17, 3)]
        } else {
            [(17, 3), (16, 32)]
        };
        for (controller, steps) in order {
            stage.cc(controller, steps);
            if split {
                stage.run();
            }
        }
        stage.run();
        let project = stage.app.document().session().project();
        let own = &project.tracks[0].racks[0].macros[0];
        assert_eq!(own.value, 0.25, "{split} {macro_first}");
        let led = ParamValue::Number(own.targets[0].at(0.25));
        let expected = if macro_first {
            project.mappings[1].stepped(led, 3)
        } else {
            Some(led)
        };
        let found = project.tracks[0].devices[1].settings.get(param);
        assert_eq!(found, expected, "{split} {macro_first}");
    }
}

/// 覚えるあいだに動かしたものは、いつも、ふつうの CC になる。もう動かせるつまみなら、足さない。
#[test]
fn learning_makes_a_plain_cc_and_no_second_mapping_of_the_same_knob() {
    for (controller, expected) in [(7, 1), (39, 1), (8, 2)] {
        let mut stage = Stage::new(&[("1/cc14/7", PAN)]);
        let target = stage.app.document().session().project().mappings[0].target;
        stage.surface.learn(Some(target), None);
        stage.cc(controller, 3);
        stage.run();
        let mappings = &stage.app.document().session().project().mappings;
        assert_eq!(mappings.len(), expected, "{controller}");
        if expected == 2 {
            assert_eq!(mappings[1].source.to_string(), "1/cc/8/101");
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 上、下の順に送る機器: どこで当てても、行き過ぎず、2 つそろえば、ちょうどその位置。
    #[test]
    fn a_fourteen_bit_fader_is_followed_exactly(
        places in prop::collection::vec((0u8..128, 0u8..128, any::<bool>(), any::<bool>()), 1..60)
    ) {
        let mut stage = Stage::new(&[("1/cc14/7", PAN)]);
        // 両端を通って、つかむ。
        for value in [0u8, 127] {
            stage.cc(7, value);
            stage.cc(39, value);
        }
        stage.run();
        prop_assert!(near(stage.pan(), 1.0));
        // フェーダーが、前にいたところ。まだ当てていないこともある。
        let mut before = 1.0f64;
        for (upper, lower, halfway, whole) in places {
            let aim = share_of_pair(upper, lower);
            stage.cc(7, upper);
            if halfway {
                stage.run();
                let own = stage.pan();
                prop_assert!(own >= before.min(aim) - 1e-5 && own <= before.max(aim) + 1e-5);
            }
            stage.cc(39, lower);
            // 当てないで続けても、次に当てたときには、いちばん新しい位置。
            if whole {
                stage.run();
                prop_assert!(near(stage.pan(), aim));
            }
            before = aim;
        }
    }

    /// 回した量の列: 当てる区切りがどこにあっても、端で止まりながら足したものと同じ。
    #[test]
    fn an_encoder_is_the_sum_of_what_it_said(
        bursts in prop::collection::vec(prop::collection::vec(0u8..128, 0..6), 1..30),
        way in 0usize..3,
    ) {
        let (word, steps): (&str, fn(i32) -> i32) = [
            ("cc-twos", (|v| if v > 63 { v - 128 } else { v }) as fn(i32) -> i32),
            ("cc-sign", |v| if v > 63 { 64 - v } else { v }),
            ("cc-offset", |v| v - 64),
        ][way];
        let source = format!("1/{word}/16");
        let mut stage = Stage::new(&[(source.as_str(), PAN)]);
        let mut at = 64;
        for burst in bursts {
            let sum: i32 = burst.iter().map(|value| steps(i32::from(*value))).sum();
            for value in burst {
                stage.cc(16, value);
            }
            stage.run();
            at = (at + sum).clamp(0, 128);
            prop_assert!(near(stage.pan(), f64::from(at) / 128.0), "{} {}", stage.pan(), at);
        }
    }
}
