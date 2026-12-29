//! 割り当てたつまみ・パッドの契約 (`aoto_app::surface`)。時計は手で進める。機器も音声デバイスも開かない。

#![cfg(test)]

use std::sync::Arc;

use aoto_app::surface::{
    Due, Input, Operator, Ran, Sight, Surface, MAX_PRESSES, TOGETHER_NS, TURN_ENDS_NS,
};
use aoto_app::App;
use aoto_core::{
    ClipRef, Command, DeviceKind, Host, MapSource, MapTargetRef, MidiMessage, MixParam, ParamId,
    ParamValue, Project, Session, TrackRef,
};
use aoto_ipc::{Expected, Request};
use proptest::prelude::*;

const MS: u64 = 1_000_000;

struct Stage {
    app: App,
    surface: Surface,
    operator: Operator,
    now: u64,
    /// つなぎ直した回数。
    connections: u32,
}

fn edit(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    }
}

impl Stage {
    fn new(mappings: &[(&str, &str)]) -> Self {
        let mut session = Session::demo();
        for (source, target) in mappings {
            session.dispatch(&map(source, target)).expect("map");
        }
        let mut stage = Self {
            app: App::new(session, |_| {}),
            surface: Surface::default(),
            operator: Operator::default(),
            now: 0,
            connections: 0,
        };
        stage.follow();
        stage
    }

    /// 文書を [`Surface`] に写す。アプリ本体では、依頼が通るたびに `Port` がする。
    fn follow(&mut self) {
        self.surface.follow(&Sight::of(self.app.document()));
    }

    fn project(&self) -> &Project {
        self.app.document().session().project()
    }

    fn depth(&self) -> usize {
        self.app.document().session().undo_depth()
    }

    fn edit(&mut self, command: Command) {
        self.app.execute(&edit(command)).expect("edit");
        self.follow();
    }

    fn receive(&mut self, input: Option<&str>, message: MidiMessage) -> bool {
        let input = self.input(input);
        self.surface.receive(&input, None, self.now, message)
    }

    /// いまつながっている入力。`None` は `midi-send`。
    fn input(&self, name: Option<&str>) -> Input {
        name.map_or(Input::INJECTED, |name| {
            let number: u32 = name.parse().expect("a number");
            Input::device(number * 100 + self.connections, Arc::from(name))
        })
    }

    fn cc(&mut self, controller: u8, value: u8) -> bool {
        let message = MidiMessage::Control {
            channel: 0,
            controller,
            value,
        };
        self.receive(Some("101"), message)
    }

    fn note(&mut self, key: u8, velocity: u8) -> bool {
        let message = match velocity {
            0 => MidiMessage::NoteOff { channel: 0, key },
            _ => MidiMessage::NoteOn {
                channel: 0,
                key,
                velocity,
            },
        };
        self.receive(Some("101"), message)
    }

    /// 入力を抜いて、つなぎ直す。
    fn reconnect(&mut self, input: &str) {
        self.surface.forget(&self.input(Some(input)));
        self.connections += 1;
    }

    fn run(&mut self) -> Ran {
        let portion = self.surface.take(&mut self.app, usize::MAX, self.now);
        let ran = self.operator.run(portion);
        self.follow();
        self.surface.settle(&self.operator);
        ran
    }

    /// `ms` 待ってから当てて、通った依頼を返す。1 つも断られない。
    fn after(&mut self, ms: u64) -> Vec<Request> {
        self.now += ms * MS;
        let ran = self.run();
        assert!(ran.failed.is_empty(), "{:?}", ran.failed);
        ran.done.into_iter().map(|(_, request)| request).collect()
    }

    /// 割り当て `index` (0 始まり) の先のいまの値が、つまみ `value` の値か。
    fn at(&self, index: usize, value: u8) -> bool {
        let mapping = &self.project().mappings[index];
        mapping.current(self.project()) == mapping.value_at(value)
    }

    fn waiting(&self) -> usize {
        self.surface.waiting().len()
    }

    /// つまみを、下の端から上の端まで動かす (いまの値を必ず通る)。
    fn catch(&mut self, controller: u8) {
        self.cc(controller, 0);
        self.cc(controller, 127);
        self.after(1);
    }
}

fn map(source: &str, target: &str) -> Command {
    let source: MapSource = source.parse().expect("source");
    let target: MapTargetRef = target.parse().expect("target");
    Command::MappingAdd { source, target }
}

fn volume(track: usize, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param: MixParam::VolumeDb,
        value,
    }
}

const VOLUME: (&str, &str) = ("1/cc/7", "track_mix/1/volume_db");
const PAN: (&str, &str) = ("1/cc/10", "track_mix/1/pan");
const MASTER: (&str, &str) = ("1/cc/20", "master_volume");

/// 速く回しても、当てるのは最新の値だけ。1 度の回しは Undo 1 回で戻る。
#[test]
fn a_flood_becomes_the_newest_value_and_one_turn_is_one_undo_step() {
    let mut stage = Stage::new(&[VOLUME]);
    let (before, depth) = (stage.project().clone(), stage.depth());
    let mut sent = 0;
    for step in 0..60u32 {
        for n in 0..500u32 {
            assert!(stage.cc(7, u8::try_from((step * 7 + n) % 128).expect("7 bit")));
        }
        let last = u8::try_from((step * 7 + 499) % 128).expect("7 bit");
        let requests = stage.after(16);
        assert!(requests.len() <= 1, "{requests:?}");
        sent += requests.len();
        assert!(stage.at(0, last));
    }
    assert!(sent > 50);
    assert_eq!(stage.depth(), depth + 1);
    stage.edit(Command::Undo);
    assert_eq!(*stage.project(), before);
}

/// 触れただけでは跳ばない: いまの値を通り過ぎるまで待ち、待っていることが分かる。
#[test]
fn a_knob_picks_the_value_up_where_it_passes_it() {
    let mut stage = Stage::new(&[PAN]);
    // パンは中央 (つまみの 64)。
    assert!(stage.cc(10, 100));
    assert_eq!(stage.after(16), []);
    assert_eq!(stage.waiting(), 1);
    stage.cc(10, 80);
    assert_eq!(stage.after(16), []);
    // 中央を通り過ぎた。
    stage.cc(10, 60);
    assert_eq!(stage.after(16).len(), 1);
    assert!(stage.at(0, 60));
    assert_eq!(stage.waiting(), 0);
    // そのあとは、離れた値へもついていく。
    stage.cc(10, 127);
    stage.after(16);
    assert!(stage.at(0, 127));
    // 画面が値を変えたら、また拾い上げから。
    stage.edit(Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value: -1.0,
    });
    stage.cc(10, 120);
    assert_eq!(stage.after(16), []);
    assert_eq!(stage.waiting(), 1);
    stage.cc(10, 0);
    stage.after(16);
    assert!(stage.at(0, 0));
}

/// いまの値のすぐそば (1 目盛り) から始めたら、通り過ぎなくてもつかむ。2 目盛りでは、つかまない。
#[test]
fn a_knob_next_to_the_value_catches_it() {
    for (start, catches) in [(65, true), (63, true), (66, false), (62, false)] {
        let mut stage = Stage::new(&[PAN]);
        stage.cc(10, start);
        assert_eq!(stage.after(16).len(), usize::from(catches), "{start}");
    }
}

/// マスターのデバイスのつまみも、同じように拾い上げて動き、1 度の回しは Undo 1 回で戻る。
#[test]
fn a_knob_turns_a_device_on_the_master() {
    let mut stage = Stage::new(&[]);
    stage.edit(Command::DeviceInsert {
        track: Host::Master,
        position: 1,
        kind: DeviceKind::Limiter,
        chain: None,
    });
    stage.edit(map("1/cc/21", "device_param/master/1/lim_ceiling_db"));
    let depth = stage.depth();
    stage.catch(21);
    stage.cc(21, 40);
    stage.after(1);
    assert!(stage.at(0, 40));
    assert_eq!(stage.depth(), depth + 1);
    // デバイスを抜けば、割り当ても一緒に消える。
    stage.edit(Command::DeviceRemove {
        track: Host::Master,
        device: 1.into(),
    });
    assert_eq!(stage.project().mappings, []);
}

/// 止まってから時間がたつか、ほかの編集が挟まると、別の回し。Undo は 1 度の回しずつ戻る。
#[test]
fn a_pause_or_another_edit_ends_the_turn() {
    let idle = TURN_ENDS_NS / MS;
    let mut stage = Stage::new(&[MASTER]);
    stage.catch(20);
    let depth = stage.depth();
    stage.now += (idle - 2) * MS;
    stage.cc(20, 90);
    stage.after(1);
    assert_eq!(stage.depth(), depth);
    stage.now += (idle - 1) * MS;
    stage.cc(20, 80);
    stage.after(0);
    assert_eq!(stage.depth(), depth + 1);
    stage.edit(volume(1, -3.0));
    stage.cc(20, 70);
    stage.after(1);
    assert_eq!(stage.depth(), depth + 3);
    stage.edit(Command::Undo);
    assert!(stage.at(0, 80));
    // Undo のあとのつまみは、値と合っていない: 触れても跳ばない。
    stage.cc(20, 69);
    assert_eq!(stage.after(1), []);
}

/// 同時に回している 2 つのつまみは、交互に届いても Undo 1 回。続けて回した 2 つは、別々。
#[test]
fn knobs_turned_together_are_one_step_and_one_after_the_other_are_two() {
    let mut stage = Stage::new(&[VOLUME, MASTER]);
    stage.catch(7);
    stage.after(5_000);
    stage.catch(20);
    stage.after(5_000);
    let (before, depth) = (stage.project().clone(), stage.depth());
    for value in 1..40 {
        stage.cc(7, 127 - value);
        stage.after(8);
        stage.cc(20, 127 - value);
        stage.after(8);
    }
    assert!(stage.at(0, 88) && stage.at(1, 88));
    assert_eq!(stage.depth(), depth + 1);
    stage.edit(Command::Undo);
    assert_eq!(*stage.project(), before);
    stage.edit(Command::Redo);

    let depth = stage.depth();
    stage.now += 5_000 * MS;
    stage.catch(7);
    stage.after(TOGETHER_NS / MS);
    stage.catch(20);
    assert_eq!(stage.depth(), depth + 2);
}

/// 一緒に回しているあいだに、画面が片方を動かした。もう片方を回し続けても、画面が置いた値は戻らない。
#[test]
fn a_turn_never_puts_back_what_the_screen_set_meanwhile() {
    let mut stage = Stage::new(&[VOLUME, MASTER]);
    stage.catch(7);
    stage.catch(20);
    stage.cc(7, 100);
    stage.cc(20, 100);
    assert!(matches!(stage.after(5)[..], [Request::Batch { .. }]));
    stage.edit(Command::MasterSetVolume { volume_db: -20.0 });
    stage.cc(7, 90);
    stage.after(5);
    assert!(stage.at(0, 90));
    assert_eq!(
        stage.project().master.volume_db.to_bits(),
        (-20f32).to_bits()
    );
}

/// 1 つのつまみに 2 つの先。どちらも動き、1 度の回しは Undo 1 回。
#[test]
fn one_knob_can_drive_two_targets() {
    let mut stage = Stage::new(&[VOLUME, ("1/cc/7", "master_volume")]);
    let before = stage.project().clone();
    let depth = stage.depth();
    stage.cc(7, 0);
    stage.cc(7, 127);
    stage.after(1);
    stage.cc(7, 50);
    stage.after(1);
    assert!(stage.at(0, 50) && stage.at(1, 50));
    assert_eq!(stage.depth(), depth + 1);
    stage.edit(Command::Undo);
    assert_eq!(*stage.project(), before);
}

/// 値が変わらないあいだ、何も送らない (止まったつまみの雑音で、画面のジェスチャーを終わらせない)。
#[test]
fn an_unchanged_value_is_not_sent() {
    let mut stage = Stage::new(&[MASTER]);
    stage.catch(20);
    let revision = stage.app.document().session().revision();
    for _ in 0..10 {
        stage.cc(20, 127);
        assert_eq!(stage.after(16), []);
    }
    assert_eq!(stage.app.document().session().revision(), revision);
}

/// パッドは、届いた数だけ、順に当たる。切り替えは、押すたびに反転する。
#[test]
fn every_press_counts_in_order() {
    let mut stage = Stage::new(&[
        ("1/note/36", "track_mute/1"),
        ("1/cc/64", "track_solo/2"),
        ("1/note/40", "clip_launch/1/1"),
        ("1/note/41", "clip_launch/1/3"),
        ("1/note/42", "play_stop"),
    ]);
    let muted = |stage: &Stage| stage.project().tracks[0].strip.muted;
    assert!(stage.note(36, 100));
    // 離したことは、弾いた音にも渡る。
    assert!(!stage.note(36, 0));
    assert_eq!(stage.after(0).len(), 1);
    assert!(muted(&stage));
    for _ in 0..4 {
        stage.note(36, 1);
        stage.note(36, 0);
    }
    assert_eq!(stage.after(0).len(), 4);
    assert!(muted(&stage));

    // CC のボタンは、64 以上になったとき。押したままの揺れは数えない。
    for (value, taken) in [(63, false), (64, true), (127, true), (90, true), (0, false)] {
        assert_eq!(stage.cc(64, value), taken, "{value}");
    }
    assert_eq!(stage.after(0).len(), 1);
    assert!(stage.project().tracks[1].strip.soloed);

    let names = |requests: Vec<Request>| -> Vec<Command> {
        let command = |request| match request {
            Request::Dispatch { command, .. } => command,
            other => panic!("{other:?}"),
        };
        requests.into_iter().map(command).collect()
    };
    let lead = &stage.project().tracks[0];
    let clip = lead.clips[0].as_ref().expect("a clip").id;
    let (track, scene): (TrackRef, ClipRef) = (lead.id.into(), clip.into());
    stage.note(40, 9);
    stage.note(42, 9);
    assert_eq!(
        names(stage.after(0)),
        [
            Command::ClipLaunch { track, scene },
            Command::TransportToggle
        ]
    );
}

/// 起動は、押した時刻を持っていく。時刻の分からないもの (`midi-send`) は、画面の依頼と同じ。
#[test]
fn a_launch_carries_the_time_of_the_press() {
    let mut stage = Stage::new(&[("1/note/40", "clip_launch/1/1")]);
    let track = stage.project().tracks[0].id;
    let on = MidiMessage::NoteOn {
        channel: 0,
        key: 40,
        velocity: 1,
    };
    for at in [Some(12_345), None] {
        stage.surface.receive(&Input::INJECTED, at, 0, on);
        stage.after(0);
        let runtime = stage.app.document().session().runtime();
        let request = runtime.requests_of(track).last().expect("a launch");
        assert_eq!(request.pressed, at);
    }
}

/// 待たせすぎた押しは、捨てて数える。値は、いくら届いても 1 つ。
#[test]
fn what_waits_is_bounded() {
    let mut stage = Stage::new(&[("1/note/36", "track_mute/1"), VOLUME]);
    for _ in 0..MAX_PRESSES + 3 {
        stage.note(36, 1);
    }
    for value in (0..128).cycle().take(10_000) {
        stage.cc(7, value);
    }
    assert_eq!(stage.surface.missed(), 3);
    let mut stage = stage;
    assert_eq!(stage.after(0).len(), MAX_PRESSES + 1);
}

/// 割り当てのないものは、受け取らない。決まった入力の割り当ては、ほかの入力では動かない。
#[test]
fn only_mapped_controls_are_taken() {
    let mut stage = Stage::new(&[("1/note/36/101", "track_mute/1"), ("1/cc/64", "play_stop")]);
    let on = |channel| MidiMessage::NoteOn {
        channel,
        key: 36,
        velocity: 1,
    };
    assert!(stage.receive(Some("101"), on(0)));
    assert!(!stage.receive(Some("101"), on(1)));
    assert!(!stage.receive(Some("102"), on(0)));
    assert!(!stage.receive(None, on(0)));
    assert!(!stage.cc(65, 127));
    assert!(!stage.note(37, 1));
}

/// 抜いた入力の、押したままのボタンは忘れる: つなぎ直して押したら、数える。
#[test]
fn a_button_held_while_its_input_goes_away_can_be_pressed_again() {
    let mut stage = Stage::new(&[("1/cc/64", "play_stop")]);
    stage.cc(64, 127);
    assert_eq!(stage.after(0).len(), 1);
    stage.reconnect("101");
    stage.cc(64, 127);
    assert_eq!(stage.after(0).len(), 1);
}

/// 覚える: 次に動いたものが割り当てになる。動かした機器の入力だけを指し、`midi-send` からなら、どの入力でも。
#[test]
fn the_next_control_that_fits_becomes_the_mapping() {
    let mut stage = Stage::new(&[]);
    let learn = |stage: &mut Stage, target: &str| {
        let target: MapTargetRef = target.parse().expect("target");
        let target = stage.project().map_target(target).expect("target");
        stage.surface.learn(Some(target), None);
    };
    learn(&mut stage, "track_mix/1/volume_db");
    // ノートは値を動かせないので、覚えない。待つあいだは、鳴らしもしない。
    assert!(stage.note(60, 100));
    assert!(stage.cc(74, 3));
    assert_eq!(stage.surface.due(), Due::Now);
    assert_eq!(stage.after(0).len(), 1);
    let source = |stage: &Stage, index: usize| stage.project().mappings[index].source.to_string();
    assert_eq!(source(&stage, 0), "1/cc/74/101");
    assert_eq!(stage.surface.learning(), None);

    // 操作は、押したときに。離したこと (ボタンの 0) では覚えない。
    learn(&mut stage, "track_mute/1");
    assert!(stage.cc(80, 0));
    assert_eq!(stage.after(0), []);
    stage.receive(
        None,
        MidiMessage::NoteOn {
            channel: 9,
            key: 36,
            velocity: 5,
        },
    );
    stage.after(0);
    assert_eq!(source(&stage, 1), "10/note/36");
    // 覚えた 1 回は、操作としては数えない。
    assert!(!stage.project().tracks[0].strip.muted);

    // 同じ組をもう 1 度覚えても、増えない。
    learn(&mut stage, "track_mix/1/volume_db");
    stage.cc(74, 5);
    assert_eq!(stage.after(0), []);
    assert_eq!(stage.project().mappings.len(), 2);
    // Undo で外れる。
    stage.edit(Command::Undo);
    assert_eq!(stage.project().mappings.len(), 1);
}

/// もう同じ先を動かすつまみで覚えても、増えない (決まった入力の分を足すと、範囲を決めた割り当てを隠してしまう)。待っているあいだに
/// やめたら、もう動かしたつまみでも覚えない。
#[test]
fn learning_a_control_that_already_works_adds_nothing_and_stopping_forgets_it() {
    let mut stage = Stage::new(&[VOLUME]);
    let target = stage.project().mappings[0].target;
    stage.surface.learn(Some(target), None);
    stage.cc(7, 3);
    assert_eq!(stage.after(0), []);
    assert_eq!(stage.surface.learning(), None);

    stage.surface.learn(Some(target), None);
    stage.cc(8, 3);
    stage.surface.learn(None, Some(stage.surface.learns()));
    assert_eq!(stage.surface.due(), Due::Nothing);
    assert_eq!(stage.after(0), []);
    assert_eq!(stage.project().mappings.len(), 1);
}

/// 断られた依頼は、何も変えない: 終える依頼が通ったあとの動きと押しは、理由だけを残す。
#[test]
fn a_refused_request_changes_nothing() {
    let mut stage = Stage::new(&[VOLUME, ("1/note/36", "track_mute/1")]);
    stage.catch(7);
    let (before, depth) = (stage.project().clone(), stage.depth());
    let quit = Request::Quit {
        discard: true,
        expected: Expected::NOTHING,
    };
    stage.app.execute(&quit).expect("quit");
    for value in [100, 90] {
        stage.cc(7, value);
        stage.note(36, 100);
        let ran = stage.run();
        assert_eq!((ran.done.len(), ran.failed.len()), (0, 2));
    }
    assert_eq!((stage.project(), stage.depth()), (&before, depth));
}

/// 覚える先が消えたか、別の文書になったら、待つのをやめる。
#[test]
fn learning_ends_when_its_target_goes_away() {
    for request in [
        edit(Command::TrackRemove { track: 1.into() }),
        Request::New {
            expected: Expected::NOTHING,
        },
    ] {
        let mut stage = Stage::new(&[]);
        let target: MapTargetRef = "track_mute/1".parse().expect("target");
        let target = stage.project().map_target(target).expect("target");
        stage.surface.learn(Some(target), None);
        stage.app.execute(&request).expect("request");
        stage.follow();
        assert_eq!(stage.surface.learning(), None);
        assert!(!stage.cc(1, 127));
    }
}

/// 前の文書に向けて動かしたものは、次の文書に当たらない。
#[test]
fn what_was_meant_for_the_last_document_never_reaches_the_next() {
    let mut stage = Stage::new(&[("1/note/36", "track_mute/1")]);
    stage.note(36, 1);
    let expected = Expected::NOTHING;
    stage.app.execute(&Request::New { expected }).expect("new");
    stage.follow();
    stage.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    stage.edit(map("1/note/36", "track_mute/1"));
    assert_eq!(stage.after(0), []);
}

// ---- 届いたものは、届いたときに指していたものにだけ当たる (レビュー #139) ----

fn on(key: u8) -> MidiMessage {
    MidiMessage::NoteOn {
        channel: 0,
        key,
        velocity: 100,
    }
}

fn cc_message(controller: u8, value: u8) -> MidiMessage {
    MidiMessage::Control {
        channel: 0,
        controller,
        value,
    }
}

fn unmap(index: usize) -> Command {
    Command::MappingRemove {
        mapping: index.into(),
    }
}

fn pan(value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value,
    }
}

impl Stage {
    fn muted(&self) -> Vec<bool> {
        let tracks = self.project().tracks.iter();
        tracks.map(|track| track.strip.muted).collect()
    }

    fn redo_depth(&self) -> usize {
        self.app.document().session().redo_depth()
    }
}

/// 1. 押したあとで作った割り当てには、前に押したことが届かない。消して作り直しても、Undo で戻しても、同じ。
#[test]
fn a_press_never_reaches_a_mapping_that_was_made_later() {
    let mut stage = Stage::new(&[("1/note/36", "track_mute/1")]);
    stage.note(36, 100);
    stage.edit(unmap(1));
    stage.edit(map("1/note/36", "track_mute/2"));
    assert_eq!(stage.after(0), []);
    assert!(stage.muted().iter().all(|muted| !muted));
    // 新しい割り当ては、次に押したときから。
    stage.note(36, 100);
    assert_eq!(stage.after(0).len(), 1);
    assert_eq!(stage.muted()[..2], [false, true]);

    // 消えて、同じ ID で戻ったものにも。
    let mut stage = Stage::new(&[("1/note/36", "track_mute/1"), PAN]);
    stage.note(36, 100);
    stage.cc(10, 64);
    stage.edit(unmap(1));
    stage.edit(unmap(1));
    stage.edit(Command::Undo);
    stage.edit(Command::Undo);
    assert_eq!(stage.after(0), []);
}

/// 2. 当てる前に Undo や画面の編集で値が変わったら、それより前の動きも、通った範囲も、なかったことになる。Redo は残る。
#[test]
fn an_undo_or_an_edit_beats_the_movement_that_was_waiting() {
    let mut stage = Stage::new(&[PAN]);
    stage.catch(10);
    assert!(stage.at(0, 127));
    stage.cc(10, 0);
    stage.edit(Command::Undo);
    assert_eq!(stage.redo_depth(), 1);
    assert_eq!(stage.after(16), []);
    assert!(stage.at(0, 64));
    stage.edit(Command::Redo);
    assert!(stage.at(0, 127));

    // 画面が動かした。
    stage.cc(10, 0);
    stage.edit(pan(0.0));
    assert_eq!(stage.after(16), []);
    assert!(stage.at(0, 64));
    // 変えて、もとの値に戻しても。
    let mut stage = Stage::new(&[PAN]);
    stage.catch(10);
    stage.cc(10, 0);
    stage.edit(pan(0.0));
    stage.edit(pan(1.0));
    assert_eq!(stage.after(16), []);
    // ほかのものの編集は、つまみを止めない。
    stage.cc(10, 0);
    stage.cc(10, 127);
    stage.edit(volume(1, -3.0));
    assert_eq!(stage.after(16).len(), 0);
    stage.cc(10, 90);
    stage.edit(volume(1, -4.0));
    assert_eq!(stage.after(16).len(), 1);
    assert!(stage.at(0, 90));
}

/// 3. 拾い上げは、入力ごと、つながりごと、割り当てごと。
#[test]
fn a_catch_belongs_to_one_input_one_connection_and_one_mapping() {
    let from = |stage: &mut Stage, input: &str, value: u8| {
        stage.receive(Some(input), cc_message(10, value));
        stage.after(16)
    };
    // 別の入力。
    let mut stage = Stage::new(&[PAN]);
    stage.catch(10);
    assert_eq!(from(&mut stage, "102", 1), []);
    assert!(stage.at(0, 127));
    assert_eq!(stage.waiting(), 1);
    // つなぎ直した入力。
    let mut stage = Stage::new(&[PAN]);
    stage.catch(10);
    stage.reconnect("101");
    assert_eq!(from(&mut stage, "101", 1), []);
    assert!(stage.at(0, 127));
    // 別の文書の、同じつまみの割り当て。
    let mut stage = Stage::new(&[PAN]);
    stage.catch(10);
    let expected = Expected::NOTHING;
    stage.app.execute(&Request::New { expected }).expect("new");
    stage.follow();
    stage.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    stage.edit(map(PAN.0, PAN.1));
    assert_eq!(from(&mut stage, "101", 1), []);
    assert!(stage.at(0, 64));
    // 範囲か、出どころを変えたら、つかみ直す。
    let ranged = Command::MappingSetRange {
        mapping: 1.into(),
        from: 1.0,
        to: -1.0,
    };
    let moved = Command::MappingSetSource {
        mapping: 1.into(),
        source: "1/cc/10/101".parse().expect("source"),
    };
    for change in [ranged, moved] {
        let mut stage = Stage::new(&[PAN]);
        stage.catch(10);
        stage.edit(change);
        let was = stage.project().tracks[0].strip.pan;
        let place = stage.project().mappings[0]
            .place(stage.project())
            .expect("a place");
        let far = if place > 0.5 { 1 } else { 126 };
        assert_eq!(from(&mut stage, "101", far), []);
        assert_eq!(stage.project().tracks[0].strip.pan.to_bits(), was.to_bits());
    }
}

/// 忘れた入力の位置と、押したままのボタンは残らない (同じ番号のつながりから届いても、初めてのものとして扱う)。
#[test]
fn a_forgotten_input_leaves_nothing_behind() {
    let mut stage = Stage::new(&[PAN, ("1/cc/20", "clip_launch/1/1")]);
    stage.catch(10);
    stage.cc(20, 127);
    assert_eq!(stage.after(0).len(), 1);
    let input = stage.input(Some("101"));
    stage.surface.forget(&input);
    assert_eq!(stage.after(0), []);
    stage.cc(10, 1);
    stage.cc(20, 127);
    assert_eq!(stage.after(0).len(), 1);
    assert!(stage.at(0, 127));
}

/// 3. 同じファイルを開き直しても、別の文書: 割り当ての ID も中身も値も同じでも、つかみ直し、待っていたものは当たらない。
#[test]
fn reopening_the_same_file_starts_over() {
    let folder = std::env::temp_dir().join(format!("aoto-surface-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join("song.aoto");
    let mut stage = Stage::new(&[PAN]);
    stage.catch(10);
    let expected = Expected::NOTHING;
    let save = Request::Save {
        path: Some(path.clone()),
        overwrite: None,
        expected,
    };
    stage.app.execute(&save).expect("save");
    stage.cc(10, 100);
    stage
        .app
        .execute(&Request::Open { path, expected })
        .expect("open");
    std::fs::remove_dir_all(&folder).expect("clean up");
    stage.follow();
    assert_eq!(stage.after(0), []);
    stage.cc(10, 1);
    assert_eq!(stage.after(0), []);
    assert!(stage.at(0, 127));
}

/// 4. 2 つの入力が同じ先を動かしたら、最後に届いた値が残る。どこで当てても同じ。
#[test]
fn the_last_value_in_time_wins_wherever_the_run_falls() {
    let sent = [("101", 110), ("102", 127), ("102", 80), ("101", 120)];
    for runs in 0u8..8 {
        let mut stage = Stage::new(&[PAN]);
        stage.catch(10);
        for (index, (input, value)) in sent.into_iter().enumerate() {
            stage.receive(Some(input), cc_message(10, value));
            if runs >> index & 1 == 1 {
                stage.after(5);
            }
        }
        stage.after(5);
        assert!(stage.at(0, 120), "{runs:03b}");
    }
}

/// 4. 値と押しは、届いた順に当たる: Undo は、あとに押したほうから戻る。起動も、前に回したつまみを追い越さない。
#[test]
fn values_and_presses_are_applied_in_the_order_they_arrived() {
    let mut stage = Stage::new(&[
        PAN,
        ("1/note/36", "track_mute/1"),
        ("1/note/40", "clip_launch/1/1"),
    ]);
    stage.cc(10, 64);
    stage.cc(10, 100);
    stage.note(36, 100);
    assert_eq!(stage.after(16).len(), 2);
    stage.edit(Command::Undo);
    assert!(stage.at(0, 100) && !stage.muted()[0]);

    stage.cc(10, 95);
    stage.note(40, 100);
    stage.cc(10, 90);
    stage.note(40, 100);
    let kinds: Vec<bool> = stage
        .after(16)
        .iter()
        .map(|request| {
            matches!(
                request,
                Request::Dispatch {
                    gesture: Some(_),
                    ..
                }
            )
        })
        .collect();
    assert_eq!(kinds, [true, false, true, false]);
}

/// 5. 同じ先に、決まった入力の割り当てと、どの入力でもよい割り当てがあれば、決まったほうだけが動く: 1 度押して、1 度。
#[test]
fn a_mapping_of_one_input_wins_over_the_one_of_any_input() {
    let mut stage = Stage::new(&[
        ("1/note/36", "track_mute/1"),
        ("1/note/36/101", "track_mute/1"),
        ("1/note/36", "track_mute/2"),
    ]);
    stage.note(36, 100);
    stage.after(0);
    assert_eq!(stage.muted()[..2], [true, true]);
    // 起動も 1 度。
    let mut twice = Stage::new(&[
        ("1/note/40", "clip_launch/1/1"),
        ("1/note/40/101", "clip_launch/1/1"),
    ]);
    twice.note(40, 100);
    assert_eq!(twice.after(0).len(), 1);
    // ほかの入力では、どの入力でもよいほうが動く。
    stage.receive(Some("102"), on(36));
    stage.after(0);
    assert_eq!(stage.muted()[..2], [false, false]);
}

/// 6. 休んだかどうかは、つまみごと: ほかのつまみが回り続けていても、休んだつまみを回し直したら、別の段。
#[test]
fn a_knob_that_rested_starts_a_new_step_while_another_keeps_turning() {
    let mut stage = Stage::new(&[PAN, VOLUME]);
    stage.catch(10);
    stage.after(5_000);
    stage.catch(7);
    stage.after(5_000);
    let depth = stage.depth();
    stage.cc(10, 100);
    stage.cc(7, 100);
    stage.after(16);
    for step in 0..10 {
        stage.cc(7, 99 - step);
        stage.after(100);
    }
    assert_eq!(stage.depth(), depth + 1);
    stage.cc(10, 90);
    stage.after(16);
    assert_eq!(stage.depth(), depth + 2);
    stage.edit(Command::Undo);
    assert!(stage.at(0, 100) && stage.at(1, 90));
}

/// 8. 覚えるのを待つあいだは、割り当てたものも、新しく弾いた音も、止める。離したことは通す。
#[test]
fn while_learning_nothing_acts_or_sounds_but_releases_pass() {
    let mut stage = Stage::new(&[("1/note/36", "track_mute/1"), VOLUME]);
    let target: MapTargetRef = "track_mix/1/pan".parse().expect("target");
    let target = stage.project().map_target(target).expect("target");
    stage.surface.learn(Some(target), None);
    for held in [36, 60] {
        assert!(stage.note(held, 100));
        assert!(!stage.note(held, 0));
    }
    assert_eq!(stage.after(0), []);
    // サステインを上げたことも。
    assert!(!stage.cc(64, 0));
}

/// 前の曲で回したつまみの動きは、次の曲の、同じつまみの割り当てに当たらない。
#[test]
fn movement_that_waited_for_the_last_document_never_reaches_the_next() {
    let mut stage = Stage::new(&[PAN]);
    stage.cc(10, 0);
    stage.cc(10, 127);
    let expected = Expected::NOTHING;
    stage.app.execute(&Request::New { expected }).expect("new");
    stage.follow();
    stage.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    stage.edit(map(PAN.0, PAN.1));
    assert_eq!(stage.after(0), []);
    assert!(stage.at(0, 64));
}

/// 押さえているあいだに割り当てが増えても減っても、離したことは、いつも弾いた音に届く。
#[test]
fn a_key_that_is_held_while_the_mappings_change_is_always_released() {
    let mut stage = Stage::new(&[]);
    assert!(!stage.note(36, 100));
    stage.edit(map("1/note/36", "track_mute/1"));
    assert!(!stage.note(36, 0));
    assert_eq!(stage.after(0), []);
    assert!(stage.note(36, 100));
    stage.edit(unmap(1));
    assert!(!stage.note(36, 0));
    assert_eq!(stage.after(0), []);
}

/// 画面が切り替えたら、その前に押した切り替えは、向きが変わるので当てない。
#[test]
fn a_switch_that_the_screen_flipped_meanwhile_is_left_alone() {
    let mut stage = Stage::new(&[("1/note/36", "track_mute/1")]);
    stage.note(36, 100);
    stage.edit(Command::TrackSetMute {
        track: 1.into(),
        muted: true,
    });
    assert_eq!(stage.after(0), []);
    assert!(stage.muted()[0]);
}

#[derive(Debug, Clone)]
enum Deed {
    Cc(u8, u8),
    Note(u8, bool),
    Run(u16),
    Screen(usize, f32),
    Undo,
    Redo,
    Remove(usize),
    Unmap(usize),
    Map(usize),
    Ungroup,
    New,
}

const TARGETS: [&str; 9] = [
    "track_mix/1/volume_db",
    "track_mix/2/pan",
    "master_volume",
    "device_param/1/1/instrument",
    "track_mute/1",
    "clip_launch/2/1",
    "track_mix/1/volume_db",
    PUSH.1,
    DRIVE.1,
];

fn mapping_at(index: usize) -> Command {
    let source = if TARGETS[index].contains("mute") || TARGETS[index].contains("clip") {
        format!("1/note/{index}")
    } else {
        format!("1/cc/{}", index % 3)
    };
    map(&source, TARGETS[index])
}

fn deed() -> impl Strategy<Value = Deed> {
    prop_oneof![
        12 => (0u8..4, 0u8..128).prop_map(|(cc, value)| Deed::Cc(cc, value)),
        3 => (4u8..7, any::<bool>()).prop_map(|(key, on)| Deed::Note(key, on)),
        10 => (0u16..1_200).prop_map(Deed::Run),
        3 => (1usize..4, -60f32..6.0).prop_map(|(track, db)| Deed::Screen(track, db)),
        2 => Just(Deed::Undo),
        2 => Just(Deed::Redo),
        1 => (1usize..5).prop_map(Deed::Remove),
        1 => (1usize..9).prop_map(Deed::Unmap),
        2 => (0usize..9).prop_map(Deed::Map),
        1 => Just(Deed::Ungroup),
        1 => Just(Deed::New),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// つまみ、画面の編集、Undo、消すこと、文書の取り替えが、どんな順で来ても:
    /// どの依頼も断られず、つかんだ値はつまみのとおりで、履歴は端まで行って戻れる。
    #[test]
    fn any_order_of_knobs_edits_undo_and_swaps_is_consistent(
        deeds in prop::collection::vec(deed(), 1..80)
    ) {
        let first: Vec<(&str, &str)> = vec![
            ("1/cc/0", TARGETS[0]), ("1/cc/1", TARGETS[1]), ("1/cc/2", TARGETS[2]),
            ("1/cc/0", TARGETS[3]), ("1/note/4", TARGETS[4]), ("1/note/5", TARGETS[5]),
            ("1/cc/1", TARGETS[7]), ("1/cc/2", TARGETS[8]),
        ];
        let mut stage = racked(&first);
        let mut pressed = 0;
        for deed in deeds {
            let depth = stage.depth();
            match deed {
                Deed::Cc(cc, value) => { stage.cc(cc, value); }
                Deed::Note(key, on) => { pressed += usize::from(on); stage.note(key, u8::from(on)); }
                Deed::Run(ms) => {
                    stage.now += u64::from(ms) * MS;
                    let ran = stage.run();
                    prop_assert!(ran.failed.is_empty(), "{:?}", ran.failed);
                    // 値は、押したことを挟まなければ、たまったぶんがいくつあっても 1 つの依頼。
                    let kinds = ran.done.iter().map(|(_, request)| matches!(
                        request,
                        Request::Dispatch { gesture: Some(_), .. } | Request::Batch { gesture: Some(_), .. }
                    ));
                    prop_assert!(kinds.filter(|turned| *turned).count() <= pressed + 1);
                    pressed = 0;
                    prop_assert!(stage.depth() <= depth + ran.done.len());
                }
                Deed::Screen(track, db) => { let _ = stage.app.execute(&edit(volume(track, db))); }
                Deed::Undo => { let _ = stage.app.execute(&edit(Command::Undo)); }
                Deed::Redo => { let _ = stage.app.execute(&edit(Command::Redo)); }
                Deed::Remove(track) => {
                    let _ = stage.app.execute(&edit(Command::TrackRemove { track: track.into() }));
                }
                Deed::Unmap(index) => {
                    let remove = Command::MappingRemove { mapping: index.into() };
                    let _ = stage.app.execute(&edit(remove));
                }
                Deed::Map(index) => { let _ = stage.app.execute(&edit(mapping_at(index))); }
                Deed::Ungroup => {
                    let track = Host::Track(1.into());
                    let _ = stage.app.execute(&edit(Command::RackUngroup { track, rack: 1.into() }));
                }
                Deed::New => {
                    stage.app.execute(&Request::New { expected: Expected::NOTHING }).expect("new");
                }
            }
            stage.follow();
            let session = stage.app.document().session();
            prop_assert_eq!(aoto_file::validation::validate(session), Ok(()));
            let mappings = &session.project().mappings;
            for id in stage.surface.waiting() {
                prop_assert!(mappings.iter().any(|mapping| mapping.id == *id));
            }
        }
        // 端まで戻って、進んで、同じところへ。
        let end = stage.project().clone();
        let mut steps = 0;
        while stage.app.execute(&edit(Command::Undo)).is_ok() { steps += 1; }
        for _ in 0..steps { stage.edit(Command::Redo); }
        prop_assert_eq!(stage.project(), &end);
    }

    /// どう届いても、つまみが動かす値は、いまの値か、つまみのいまの位置の値だけ (古い値や、途中の値にならない)。
    #[test]
    fn a_target_is_only_ever_left_alone_or_set_to_where_the_knob_is(
        turns in prop::collection::vec((prop::collection::vec(0u8..128, 1..6), -70f32..6.0, 0u8..6), 1..30)
    ) {
        let mut stage = Stage::new(&[VOLUME]);
        for (values, db, screen) in turns {
            if screen == 0 { stage.edit(volume(1, db)); }
            let was = stage.project().mappings[0].current(stage.project());
            for value in &values { stage.cc(7, *value); }
            stage.after(16);
            let now: Option<ParamValue> = stage.project().mappings[0].current(stage.project());
            let last = values.last().expect("a value");
            if stage.waiting() == 1 {
                prop_assert_eq!(now, was);
            } else {
                prop_assert!(stage.at(0, *last));
            }
        }
    }
}

// ---- ラックのマクロ ----

const PUSH: (&str, &str) = ("1/cc/30", "macro/1/1.1");
const SPARE: (&str, &str) = ("1/cc/31", "macro/1/1.2");
const DRIVE: (&str, &str) = ("1/cc/32", "device_param/1/2/drive_db");

/// トラック 1 のエフェクトをラックにし、マクロ 1 に Drive と Cutoff、2 に Resonance を付けて、`mappings` を割り当てたもの。
fn racked(mappings: &[(&str, &str)]) -> Stage {
    let mut stage = Stage::new(&[]);
    let track = Host::Track(1.into());
    let mut run = |command| stage.edit(command);
    run(Command::RackGroup {
        track,
        first: 2.into(),
        last: 4.into(),
    });
    for _ in 0..2 {
        run(Command::MacroAdd {
            track,
            rack: 1.into(),
            name: None,
        });
    }
    for (own, device, param) in [
        ("1.1", 2, ParamId::DriveDb),
        ("1.1", 4, ParamId::CutoffHz),
        ("1.2", 4, ParamId::Resonance),
    ] {
        run(Command::MacroMap {
            track,
            r#macro: own.parse().expect("macro"),
            device: device.into(),
            param,
            from: None,
            to: None,
        });
    }
    for (own, value) in [("1.1", 0.5), ("1.2", 0.5)] {
        run(Command::MacroSet {
            track,
            r#macro: own.parse().expect("macro"),
            value,
        });
    }
    for (source, target) in mappings {
        run(map(source, target));
    }
    stage
}

fn drive(project: &Project) -> Option<ParamValue> {
    project.tracks[0].devices[1].settings.get(ParamId::DriveDb)
}

/// つまみでマクロを回すと、画面のつまみで回したのと同じプロジェクトになる。拾い上げてからで、1 度の回しは Undo 1 回。
#[test]
fn a_knob_turns_a_macro_like_macro_set_and_picks_it_up_first() {
    let mut stage = racked(&[PUSH]);
    let (before, depth) = (stage.project().clone(), stage.depth());
    stage.cc(30, 20);
    assert_eq!(stage.after(16), []);
    assert_eq!(
        (stage.project(), stage.waiting()),
        (&before, 1),
        "待っている"
    );
    let mut by_hand = stage.app.document().session().clone();
    for value in [80, 100, 127] {
        stage.cc(30, value);
        assert_eq!(stage.after(16).len(), 1);
        assert!(stage.at(0, value));
        let found = stage.project().mappings[0].value_at(value).expect("value");
        let set = Command::MacroSet {
            track: Host::Track(1.into()),
            r#macro: "1.1".parse().expect("macro"),
            value: found.number().expect("number"),
        };
        by_hand.dispatch(&set).expect("set");
        assert_eq!(stage.project(), by_hand.project());
    }
    assert_eq!(stage.depth(), depth + 1);
    stage.edit(Command::Undo);
    assert_eq!(stage.project(), &before);
}

/// マクロと、その先を、別のつまみで一緒に回す: どこで当てても、あとに届いたほうが残る。1 度の回しは、Undo 1 回。
#[test]
fn of_a_macro_and_its_target_the_last_to_arrive_stays() {
    for runs in 0u8..32 {
        for macro_last in [false, true] {
            let mut stage = racked(&[PUSH, DRIVE]);
            stage.catch(30);
            stage.catch(32);
            let mut sent = vec![(30, 70), (32, 90), (30, 60), (32, 20)];
            if macro_last {
                sent.push((30, 40));
            }
            for (index, (controller, value)) in sent.into_iter().enumerate() {
                stage.cc(controller, value);
                if runs >> index & 1 == 1 {
                    stage.after(5);
                }
            }
            stage.after(5);
            assert!(stage.at(0, if macro_last { 40 } else { 60 }), "{runs:05b}");
            let project = stage.project();
            let by_macro = {
                let own = &project.tracks[0].racks[0].macros[0];
                ParamValue::Number(own.targets[0].at(own.value))
            };
            let by_knob = project.mappings[1].value_at(20);
            let expected = if macro_last { Some(by_macro) } else { by_knob };
            assert_eq!(drive(project), expected, "{runs:05b} {macro_last}");
        }
    }
}

/// 別々の先を動かすつまみが交ざって届いたら、並びは動いた順。もう 1 度動いたものだけが、うしろへ移る。
#[test]
fn only_what_moved_again_goes_to_the_end_of_the_batch() {
    let names = |requests: Vec<Request>| -> Vec<String> {
        let [Request::Batch { commands, .. }] = &requests[..] else {
            panic!("{requests:?}");
        };
        let name = |own: &Command| match own {
            Command::MacroSet { r#macro, .. } => r#macro.to_string(),
            Command::TrackSetMix { param, .. } => param.to_string(),
            other => panic!("{other:?}"),
        };
        commands.iter().map(name).collect()
    };
    let mut stage = racked(&[PUSH, SPARE, PAN]);
    let ids: Vec<String> = stage.project().tracks[0].racks[0]
        .macros
        .iter()
        .map(|own| own.id.to_string())
        .collect();
    let (push, spare, pan) = (ids[0].clone(), ids[1].clone(), "pan".to_owned());
    for controller in [30, 31, 10] {
        stage.cc(controller, 64);
    }
    // 1 度に、交ぜて: 最後に動いた順。
    for (controller, value) in [(30, 70), (10, 70), (31, 70), (30, 72)] {
        stage.cc(controller, value);
    }
    assert_eq!(
        names(stage.after(16)),
        [pan.clone(), spare.clone(), push.clone()]
    );
    // 動いていないものどうしの並びは、そのまま。
    stage.cc(31, 80);
    assert_eq!(names(stage.after(16)), [pan, push, spare]);
}

/// 待っているあいだにマクロが消えたら、動きも、覚えるのも、終わる。
#[test]
fn a_macro_that_goes_takes_its_movement_and_its_learning_along() {
    let ungroup = || Command::RackUngroup {
        track: Host::Track(1.into()),
        rack: 1.into(),
    };
    let mut stage = racked(&[PUSH]);
    stage.catch(30);
    stage.cc(30, 90);
    stage.edit(ungroup());
    assert_eq!(stage.after(16), []);
    assert_eq!((stage.project().mappings.len(), stage.waiting()), (0, 0));

    let mut stage = racked(&[]);
    let target: MapTargetRef = PUSH.1.parse().expect("target");
    let target = stage.project().map_target(target).expect("target");
    stage.surface.learn(Some(target), None);
    stage.note(36, 100);
    assert_eq!(stage.after(16), [], "ノートは、値を覚えない");
    stage.edit(ungroup());
    assert_eq!(stage.surface.learning(), None);

    let mut stage = racked(&[]);
    let target: MapTargetRef = PUSH.1.parse().expect("target");
    let target = stage.project().map_target(target).expect("target");
    stage.surface.learn(Some(target), None);
    stage.cc(44, 3);
    assert_eq!(stage.after(16).len(), 1);
    assert_eq!(stage.project().mappings[0].target, target);
}
