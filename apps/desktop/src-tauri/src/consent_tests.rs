//! マイクの音がスピーカーに出てよいのは、頼まれているあいだだけ。何が、どの順で起きても。
//!
//! 出力だけが (間違いも言わずに) 止まる・戻る、入力を失う、録音が始まる・終わる、遅れて届いた頼み。1 つずつの筋書きと、
//! でたらめな順の並びの両方で確かめる。

use aoto_core::{Command, Monitor};
use aoto_ipc::{AudioRefusalReason, Expected, MonitorState, Request};
use aoto_recording::{Microphone, Speaker};
use proptest::prelude::*;

use super::super::audio::Fault;
use super::super::tests::handle;
use super::{sound_at, Studio, ANY, BLOCK, IN, MS, OUT, RATE};

impl Studio {
    fn quit_listening(&self) {
        self.run(&Request::MonitorListen {
            listening: false,
            turn: None,
            expected: ANY,
        });
    }

    fn hears(&self, monitor: Monitor) {
        self.edit(Command::TrackSetMonitor {
            track: 1.into(),
            monitor,
        });
    }

    /// 入力のコールバックだけを 1 度。出力は止まっている。
    fn only_the_input(&mut self) {
        let heard = self.now - IN;
        let data: Vec<f32> = (0..BLOCK as u64)
            .flat_map(|frame| [sound_at(heard + frame * 1_000_000_000 / RATE), -0.5])
            .collect();
        self.mock.hear(&data, Microphone::reached_at(heard));
        self.now += 10 * MS;
    }

    /// 出力のコールバックだけを 1 度。
    fn only_the_output(&mut self) -> Vec<f32> {
        let speaker = Speaker::leaves_at(self.now + OUT);
        self.mock.pump_out(BLOCK, speaker).unwrap_or_default()
    }

    /// 聞いているところ。
    fn heard_already(name: &str) -> Self {
        let mut studio = Self::new(name);
        studio.hears(Monitor::In);
        studio.run(&studio.ask(true));
        studio.roll(40);
        assert_eq!(studio.monitoring_state(), MonitorState::On);
        studio
    }

    fn monitoring_state(&self) -> MonitorState {
        let view = self.run(&Request::AudioStatus);
        view.audio.expect("audio").status.monitoring.state
    }

    /// これから `blocks` ブロックのうちに、何か聞こえるか。初めの 1 ミリ秒は、下げているところなので、数えない。
    fn sounds(&mut self, blocks: usize) -> bool {
        (0..blocks).any(|block| {
            let out = self.pump(BLOCK).unwrap_or_default();
            self.state.tick_audio();
            self.write();
            let fading = if block == 0 { 48 * 2 } else { 0 };
            out.iter().skip(fading).any(|it| *it != 0.0)
        })
    }
}

/// 録り終えるのと同時に入力を失う。録音の片づけが先に気づいても、頼まれたことは消える: 戻ってきた入力も、替わりの入力も開かない。
#[test]
fn an_input_lost_as_a_take_ends_is_not_opened_again() {
    let mut studio = Studio::heard_already("lost-at-the-end");
    studio.start();
    studio.roll(10);
    studio.stop();
    studio.mock.input_fault(Fault::DeviceLost);
    // 書く側が、刻みより先に終える。
    for _ in 0..200 {
        if studio.pen.is_none() {
            break;
        }
        studio.now += 10 * MS;
        studio.write();
    }
    assert!(studio.pen.is_none(), "録音が終わらない");
    let opened = studio.mock.inputs_opened().0;
    assert!(!studio.sounds(60));
    assert_eq!(studio.mock.inputs_opened().0, opened, "頼まれずに開いた");
    assert!(matches!(
        studio.monitoring_state(),
        MonitorState::Failed { .. }
    ));
}

/// 録り始めるのと同時に入力を失っても、同じ。
#[test]
fn an_input_lost_as_a_take_begins_is_not_opened_again() {
    let mut studio = Studio::heard_already("lost-at-the-start");
    studio.mock.input_fault(Fault::DeviceLost);
    assert!(handle(&studio.state, &Studio::record(1)).is_err());
    let opened = studio.mock.inputs_opened().0;
    assert!(!studio.sounds(60));
    assert_eq!(studio.mock.inputs_opened().0, opened, "頼まれずに開いた");
}

/// 出力のコールバックが黙り込んでいても、やめれば、その場でマイクは閉じる。文書を替えても同じ。戻ってきた出力からは、何も出ない。
#[test]
fn a_silent_output_does_not_keep_the_microphone_open() {
    for another_document in [false, true] {
        let mut studio = Studio::heard_already("silent-output");
        studio.only_the_input();
        if another_document {
            studio.run(&Request::New { expected: ANY });
        } else {
            studio.quit_listening();
        }
        assert_eq!(studio.mock.input(), None, "{another_document}");
        assert_eq!(studio.monitoring_state(), MonitorState::Off);
        studio.now += 1_000 * MS;
        studio.state.tick_audio();
        // 下げる 1 ミリ秒だけ。
        let back = studio.only_the_output();
        assert!(back[48 * 2..].iter().all(|it| *it == 0.0));
        assert!(!studio.sounds(20));
        studio.assert_put_away();
    }
}

/// 出力が止まっているあいだに、録音を何度始めてやめても、「聞くのをやめる」は届く。
#[test]
fn asking_to_stop_is_never_lost_behind_recordings() {
    let mut studio = Studio::heard_already("crowded");
    for _ in 0..8 {
        // 前の録音の片づけを待つ。
        for _ in 0..3 {
            studio.only_the_input();
            studio.state.tick_audio();
        }
        if handle(&studio.state, &Studio::record(1)).is_err() {
            continue;
        }
        studio.pen = Some(studio.scribings.try_recv().expect("a recording"));
        studio.stop();
        for _ in 0..200 {
            if studio.pen.is_none() {
                break;
            }
            studio.now += 10 * MS;
            studio.write();
        }
        assert!(studio.pen.is_none(), "録音が終わらない");
    }
    studio.quit_listening();
    let back = studio.only_the_output();
    assert!(back[48 * 2..].iter().all(|it| *it == 0.0));
    assert!(!studio.sounds(20));
    studio.assert_put_away();
}

/// 遅れて届いた・送り直された「聞き始める」は、やめたあとにも、入力を失ったあとにも、通らない。何を見て頼んだかがなければ、断る。
#[test]
fn a_late_ask_never_starts_listening_again() {
    let mut studio = Studio::new("late");
    studio.hears(Monitor::In);
    let late = studio.ask(true);
    // 行き違いで先に着いた「やめる」は、まだ聞いていなくても、前の頼みを古くする。
    studio.quit_listening();
    assert_eq!(studio.refused(&late), AudioRefusalReason::StaleListen);
    let late = studio.ask(true);
    studio.run(&late);
    studio.roll(40);
    studio.quit_listening();
    assert_eq!(studio.refused(&late), AudioRefusalReason::StaleListen);
    let late = studio.ask(true);
    studio.run(&late);
    studio.roll(40);
    // 失った知らせを、刻みがまだ読んでいなくても。
    studio.mock.input_fault(Fault::DeviceLost);
    assert_eq!(studio.refused(&late), AudioRefusalReason::StaleListen);
    assert!(!studio.sounds(40));
    for (turn, document) in [(None, true), (Some(0), false)] {
        let blind = Request::MonitorListen {
            listening: true,
            turn,
            expected: Expected {
                document: document.then(|| studio.run(&Request::Show).document),
                ..ANY
            },
        };
        assert_eq!(studio.refused(&blind), AudioRefusalReason::StaleListen);
    }
    assert_eq!(studio.mock.input(), None);
    studio.run(&studio.ask(true));
    studio.roll(40);
    assert_eq!(studio.monitoring_state(), MonitorState::On);
}

/// 録りながら聞くのをやめ、前に渡したものが返ってくる前に、また頼む。渡してあるのは取り消された同意のものなので、まだ聞こえて
/// いない: 「聞いている」と言うのは、新しい同意で渡し直してから。
#[test]
fn asked_again_before_the_old_ear_is_back_it_is_opening_and_not_on() {
    let mut studio = Studio::new("asked-again");
    studio.hears(Monitor::In);
    studio.run(&studio.ask(true));
    studio.roll(40);
    studio.start();
    studio.roll(10);
    assert_eq!(studio.monitoring_state(), MonitorState::On);
    studio.quit_listening();
    studio.run(&studio.ask(true));
    // 出力はまだ 1 度も回っていない。
    for _ in 0..3 {
        studio.only_the_input();
        studio.state.tick_audio();
        assert_eq!(studio.monitoring_state(), MonitorState::Opening);
    }
    studio.roll(40);
    assert_eq!(studio.monitoring_state(), MonitorState::On);
    assert!(studio.sounds(10));
    studio.stop();
    studio.finish();
    studio.quit_listening();
    studio.assert_put_away();
}

/// でたらめな並びの、1 手。
#[derive(Debug, Clone, Copy)]
enum Move {
    Listen,
    /// 前に送ったのと同じ「聞き始める」が、遅れてもう 1 度届く。
    ListenLate,
    Quit,
    Monitor(Monitor),
    Record,
    Stop,
    LoseInput,
    /// 既定の入力が抜かれ、別のものに替わる。
    SwapInput,
    /// 出力のコールバックが、何も言わずに止まる・戻る。
    Stall(bool),
    Restart,
    OtherDocument,
    Arm(bool),
    Roll(usize),
    /// 刻みなしで、書く側だけが進む。
    Write,
}

fn moves() -> impl Strategy<Value = Vec<Move>> {
    let one = prop_oneof![
        4 => Just(Move::Listen),
        2 => Just(Move::ListenLate),
        3 => Just(Move::Quit),
        2 => prop_oneof![Just(Monitor::Off), Just(Monitor::Auto), Just(Monitor::In)]
            .prop_map(Move::Monitor),
        4 => Just(Move::Record),
        4 => Just(Move::Stop),
        2 => Just(Move::LoseInput),
        2 => Just(Move::SwapInput),
        3 => any::<bool>().prop_map(Move::Stall),
        1 => Just(Move::Restart),
        1 => Just(Move::OtherDocument),
        1 => any::<bool>().prop_map(Move::Arm),
        5 => (1usize..20).prop_map(Move::Roll),
        3 => Just(Move::Write),
    ];
    proptest::collection::vec(one, 1..40)
}

/// テストの側が覚えていること: 頼まれているか。アプリには尋ねない。
struct Witness {
    studio: Studio,
    stalled: bool,
    asked: bool,
    /// 入力を失った。アプリが気づくのは、次に見たとき。
    lost: bool,
    /// 頼まれなくなってから、出力のコールバックが回った数。
    quiet: usize,
    sent: Option<Request>,
    inputs: usize,
}

impl Witness {
    fn withdraw(&mut self) {
        (self.asked, self.lost, self.quiet) = (false, false, 0);
    }

    fn tick(&mut self) {
        self.studio.state.tick_audio();
        self.noticed();
    }

    /// アプリが、入力の知らせを読んだ。
    fn noticed(&mut self) {
        if self.lost {
            self.withdraw();
        }
    }

    fn block(&mut self) {
        if self.stalled {
            self.studio.only_the_input();
        } else {
            let out = self.studio.pump(BLOCK).unwrap_or_default();
            if !self.asked {
                // 下げる 1 ミリ秒は、やめてから最初の 1 度だけ。
                let from = if self.quiet == 0 { 48 * 2 } else { 0 };
                let silent = out.iter().skip(from).all(|it| *it == 0.0);
                assert!(silent, "頼まれていないのに聞こえた");
                self.quiet += 1;
            }
        }
    }

    fn play(&mut self, step: Move) {
        let studio = &mut self.studio;
        match step {
            Move::Listen => {
                let request = studio.ask(true);
                let done = handle(&studio.state, &request).is_ok();
                self.noticed();
                self.asked |= done;
                self.sent = Some(request);
            }
            Move::ListenLate => {
                if let Some(request) = &self.sent {
                    let before = self.asked;
                    let _ = handle(&studio.state, request);
                    self.noticed();
                    // もう終わった頼みを、生き返らせない。
                    self.asked &= before;
                }
            }
            Move::Quit => {
                studio.quit_listening();
                self.withdraw();
            }
            Move::Monitor(monitor) => {
                let _ = handle(
                    &studio.state,
                    &Request::Dispatch {
                        command: Command::TrackSetMonitor {
                            track: 1.into(),
                            monitor,
                        },
                        expected: ANY,
                        gesture: None,
                    },
                );
                self.noticed();
            }
            Move::Record => {
                if studio.pen.is_none() && handle(&studio.state, &Studio::record(2)).is_ok() {
                    studio.pen = Some(studio.scribings.try_recv().expect("a recording"));
                    self.noticed();
                }
            }
            Move::Stop => {
                let _ = handle(
                    &studio.state,
                    &Request::RecordStop {
                        take: None,
                        expected: ANY,
                    },
                );
            }
            Move::LoseInput => {
                self.lost |= studio.mock.input().is_some();
                studio.mock.input_fault(Fault::DeviceLost);
            }
            Move::SwapInput => {
                self.inputs += 1;
                let old = format!("mock:mic{}", self.inputs - 1);
                self.lost |= studio.mock.input().is_some();
                studio.mock.input_fault(Fault::DeviceLost);
                studio.mock.unplug_input(&old);
                let new = format!("mock:mic{}", self.inputs);
                studio.mock.plug_input(&new, 2, 48_000);
            }
            Move::Stall(stalled) => self.stalled = stalled,
            Move::Restart => {
                studio.run(&Request::AudioRestart { expected: ANY });
                self.tick();
            }
            Move::OtherDocument => {
                let path = studio.dir.join("song.aoto");
                studio.run(&Request::Open {
                    path,
                    expected: ANY,
                });
                self.withdraw();
            }
            Move::Arm(armed) => {
                studio.edit(Command::TrackSetArm {
                    track: 1.into(),
                    armed,
                });
                self.noticed();
            }
            Move::Roll(blocks) => {
                for block in 0..blocks {
                    self.block();
                    if block % 5 == 4 {
                        self.tick();
                    }
                    self.studio.write();
                }
            }
            Move::Write => {
                studio.now += 100 * MS;
                let was = studio.pen.is_some();
                studio.write();
                if was && studio.pen.is_none() {
                    self.noticed();
                }
            }
        }
    }

    fn check(&self, step: Move) {
        let recording = self.studio.pen.is_some();
        let open = self.studio.mock.input().is_some();
        assert!(
            !open || self.asked || recording,
            "{step:?} のあと、頼まれてもいず、録ってもいないのに、マイクが開いている"
        );
        assert_eq!(self.studio.mock.inputs_opened().1, 0, "2 つ開いた");
    }

    /// 出力が戻れば、どこまで来ていても、録音は終わり、次が録れて、すべて片づく。
    fn settle(mut self) {
        self.stalled = false;
        self.play(Move::Stop);
        for _ in 0..1_000 {
            if self.studio.pen.is_none() {
                break;
            }
            self.play(Move::Roll(5));
        }
        assert!(self.studio.pen.is_none(), "録音が終わらない");
        self.play(Move::Quit);
        self.play(Move::Arm(true));
        self.play(Move::Roll(20));
        while let Ok(work) = self.studio.works.try_recv() {
            self.studio.state.work_through(work);
        }
        self.studio.start();
        self.play(Move::Roll(10));
        self.play(Move::Stop);
        self.studio.finish();
        self.studio.assert_put_away();
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn whatever_happens_the_microphone_is_open_only_while_asked_or_recording(moves in moves()) {
        let studio = Studio::new("model");
        studio.mock.unplug_input("mock:mic");
        studio.mock.plug_input("mock:mic0", 2, 48_000);
        studio.hears(Monitor::In);
        studio.run(&Request::Save { path: None, overwrite: None, expected: ANY });
        let mut witness = Witness {
            studio, stalled: false, asked: false, lost: false, quiet: 1, sent: None, inputs: 0,
        };
        for step in moves {
            witness.play(step);
            witness.check(step);
        }
        witness.settle();
    }
}
