//! 割り当てたつまみ・パッドの契約 (`aoto_app::surface`)。時計は手で進める。機器も音声デバイスも開かない。

#![cfg(test)]

use std::sync::{Arc, Mutex};

use aoto_app::surface::{Due, Operator, Ran, Surface, MAX_PRESSES, TOGETHER_NS, TURN_ENDS_NS};
use aoto_app::{App, AudioAsk, Document, Sound};
use aoto_core::{
    ClipRef, Command, MapSource, MapTargetRef, MidiMessage, MixParam, ParamValue, Project, Session,
    TrackRef,
};
use aoto_ipc::{AudioRefusal, AudioReport, Expected, Request};
use proptest::prelude::*;

const MS: u64 = 1_000_000;

/// 文書を [`Surface`] に写すだけの、音を鳴らす側 (アプリ本体の `Port` と同じことをする)。
struct Follow(Arc<Mutex<Surface>>);

impl Sound for Follow {
    fn publish(&mut self, document: &Document) {
        self.0.lock().expect("lock").follow(document);
    }

    fn audio(&mut self, _: AudioAsk<'_>, _: &Document) -> Result<AudioReport, AudioRefusal> {
        Err(AudioRefusal::needs_app())
    }
}

struct Stage {
    app: App,
    surface: Arc<Mutex<Surface>>,
    operator: Operator,
    now: u64,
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
        let surface = Arc::new(Mutex::new(Surface::default()));
        Self {
            app: App::with_sound(session, Follow(Arc::clone(&surface))),
            surface,
            operator: Operator::default(),
            now: 0,
        }
    }

    fn project(&self) -> &Project {
        self.app.document().session().project()
    }

    fn depth(&self) -> usize {
        self.app.document().session().undo_depth()
    }

    fn edit(&mut self, command: Command) {
        self.app.execute(&edit(command)).expect("edit");
    }

    fn receive(&self, input: Option<&str>, message: MidiMessage) -> bool {
        let input = input.map(Arc::from);
        let mut surface = self.surface.lock().expect("lock");
        surface.receive(input.as_ref(), None, message)
    }

    fn cc(&self, controller: u8, value: u8) -> bool {
        let message = MidiMessage::Control {
            channel: 0,
            controller,
            value,
        };
        self.receive(Some("101"), message)
    }

    fn note(&self, key: u8, velocity: u8) -> bool {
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

    fn run(&mut self) -> Ran {
        let taken = self.surface.lock().expect("lock").take();
        let ran = self.operator.run(&mut self.app, taken, self.now);
        let mut surface = self.surface.lock().expect("lock");
        surface.wait_for(self.operator.waiting());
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
        self.surface.lock().expect("lock").waiting().len()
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

/// 止まってから時間がたつか、ほかの編集が挟まると、別の回し。Undo は 1 度の回しずつ戻る。
#[test]
fn a_pause_or_another_edit_ends_the_turn() {
    let idle = TURN_ENDS_NS / MS;
    let mut stage = Stage::new(&[MASTER]);
    stage.catch(20);
    let depth = stage.depth();
    stage.cc(20, 90);
    stage.after(idle - 1);
    assert_eq!(stage.depth(), depth);
    stage.cc(20, 80);
    stage.after(idle);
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
    let (track, scene) = (stage.project().tracks[0].id, stage.project().scenes[0].id);
    let (track, scene): (TrackRef, ClipRef) = (track.into(), scene.into());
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
        let mut surface = stage.surface.lock().expect("lock");
        surface.receive(None, at, on);
        drop(surface);
        stage.after(0);
        let runtime = stage.app.document().session().runtime();
        let request = runtime.requests_of(track).last().expect("a launch");
        assert_eq!(request.pressed, at);
    }
}

/// 待たせすぎた押しは、捨てて数える。値は、いくら届いても 1 つ。
#[test]
fn what_waits_is_bounded() {
    let stage = Stage::new(&[("1/note/36", "track_mute/1"), VOLUME]);
    for _ in 0..MAX_PRESSES + 3 {
        stage.note(36, 1);
    }
    for value in (0..128).cycle().take(10_000) {
        stage.cc(7, value);
    }
    assert_eq!(stage.surface.lock().expect("lock").missed(), 3);
    let mut stage = stage;
    assert_eq!(stage.after(0).len(), MAX_PRESSES + 1);
}

/// 割り当てのないものは、受け取らない。決まった入力の割り当ては、ほかの入力では動かない。
#[test]
fn only_mapped_controls_are_taken() {
    let stage = Stage::new(&[("1/note/36/101", "track_mute/1"), ("1/cc/64", "play_stop")]);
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
    stage.surface.lock().expect("lock").forget("101");
    stage.cc(64, 127);
    assert_eq!(stage.after(0).len(), 1);
}

/// 覚える: 次に動いたものが割り当てになる。動かした機器の入力だけを指し、`midi-send` からなら、どの入力でも。
#[test]
fn the_next_control_that_fits_becomes_the_mapping() {
    let mut stage = Stage::new(&[]);
    let learn = |stage: &Stage, target: &str| {
        let target: MapTargetRef = target.parse().expect("target");
        let target = stage.project().map_target(target).expect("target");
        stage.surface.lock().expect("lock").learn(Some(target));
    };
    learn(&stage, "track_mix/1/volume_db");
    // ノートは値を動かせないので、弾いた音のまま。
    assert!(!stage.note(60, 100));
    assert!(stage.cc(74, 3));
    assert_eq!(stage.surface.lock().expect("lock").due(), Due::Now);
    assert_eq!(stage.after(0).len(), 1);
    let source = |stage: &Stage, index: usize| stage.project().mappings[index].source.to_string();
    assert_eq!(source(&stage, 0), "1/cc/74/101");
    assert_eq!(stage.surface.lock().expect("lock").learning(), None);

    // 操作は、押したときに。離したこと (ボタンの 0) では覚えない。
    learn(&stage, "track_mute/1");
    assert!(!stage.cc(80, 0));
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
    learn(&stage, "track_mix/1/volume_db");
    stage.cc(74, 5);
    assert_eq!(stage.after(0), []);
    assert_eq!(stage.project().mappings.len(), 2);
    // Undo で外れる。
    stage.edit(Command::Undo);
    assert_eq!(stage.project().mappings.len(), 1);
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
        stage.surface.lock().expect("lock").learn(Some(target));
        stage.app.execute(&request).expect("request");
        assert_eq!(stage.surface.lock().expect("lock").learning(), None);
        assert!(!stage.cc(1, 127));
    }
}

/// 前の文書に向けて動かしたものは、次の文書に当たらない。
#[test]
fn what_was_meant_for_the_last_document_never_reaches_the_next() {
    let mut stage = Stage::new(&[("1/note/36", "track_mute/1")]);
    stage.note(36, 1);
    let taken = stage.surface.lock().expect("lock").take();
    stage.note(36, 1);
    let expected = Expected::NOTHING;
    stage.app.execute(&Request::New { expected }).expect("new");
    stage.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    stage.edit(map("1/note/36", "track_mute/1"));
    let late = stage.operator.run(&mut stage.app, taken, 0);
    assert!(late.done.is_empty() && late.failed.is_empty());
    assert_eq!(stage.after(0), []);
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
    New,
}

const TARGETS: [&str; 7] = [
    "track_mix/1/volume_db",
    "track_mix/2/pan",
    "master_volume",
    "device_param/1/1/instrument",
    "track_mute/1",
    "clip_launch/2/1",
    "track_mix/1/volume_db",
];

fn mapping_at(index: usize) -> Command {
    let source = if index < 4 {
        format!("1/cc/{}", index % 3)
    } else {
        format!("1/note/{index}")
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
        1 => (1usize..6).prop_map(Deed::Unmap),
        2 => (0usize..6).prop_map(Deed::Map),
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
        ];
        let mut stage = Stage::new(&first);
        for deed in deeds {
            let depth = stage.depth();
            match deed {
                Deed::Cc(cc, value) => { stage.cc(cc, value); }
                Deed::Note(key, on) => { stage.note(key, u8::from(on)); }
                Deed::Run(ms) => {
                    stage.now += u64::from(ms) * MS;
                    let ran = stage.run();
                    prop_assert!(ran.failed.is_empty(), "{:?}", ran.failed);
                    // 値は、たまったぶんがいくつあっても 1 つの依頼で、履歴は 1 段まで。
                    let turns = ran.done.iter().filter(|(_, request)| matches!(
                        request, Request::Dispatch { gesture: Some(_), .. } | Request::Batch { .. }
                    ));
                    prop_assert!(turns.count() <= 1);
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
                Deed::New => {
                    stage.app.execute(&Request::New { expected: Expected::NOTHING }).expect("new");
                }
            }
            let session = stage.app.document().session();
            prop_assert_eq!(aoto_file::validation::validate(session), Ok(()));
            let mappings = &session.project().mappings;
            let surface = stage.surface.lock().expect("lock");
            for id in surface.waiting() {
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
