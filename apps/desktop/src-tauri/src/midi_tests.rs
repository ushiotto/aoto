//! MIDI の入力から音まで。機器も音声デバイスも、テスト用のもの ([`midi::mock`]、[`audio_devices::mock`])。

use std::sync::{Arc, Mutex};

use aoto_core::{Command, Instrument, MidiMessage, ParamId, Session};
use aoto_engine::live::{LiveDeed, LiveEvent};
use aoto_ipc::{
    AudioRefusalReason, AudioReport, AudioSettings, Expected, MidiInputs, MidiPortState,
    MidiStatus, Request,
};

use super::audio_control::Controller;
use super::audio_devices::mock::{device, Mock as Devices};
use super::live::CAPACITY;
use super::midi::{mock::Mock, Backend};
use super::preferences::Preferences;
use super::{jobs, AppState};

struct Rig {
    state: AppState,
    devices: Devices,
    midi: Mock,
}

/// ノコギリ波のトラック 1 本を、録音の対象にしてある。
fn armed() -> Session {
    let mut session = Session::default();
    for command in [
        Command::TrackAdd {
            name: "Lead".to_owned(),
        },
        Command::tune(1, ParamId::Instrument, Instrument::Saw),
        Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        },
    ] {
        session.dispatch(&command).expect("command");
    }
    session
}

fn only(ids: &[&str]) -> MidiInputs {
    MidiInputs::Only(ids.iter().map(|id| (*id).to_owned()).collect())
}

impl Rig {
    fn with(preferences: Preferences) -> Self {
        let devices = Devices::with(vec![device("mock:a"), device("mock:b")]);
        let audio = Controller::new(devices.clone(), preferences, || 0);
        let state = AppState::starting_from(armed(), audio, Err("no journal in this test"));
        state.launch_audio();
        let midi = Mock::with(&["keys", "pads"]);
        state
            .midi()
            .connect(Ok(Box::new(midi.clone()) as Box<dyn Backend>));
        Self {
            state,
            devices,
            midi,
        }
    }

    fn new() -> Self {
        Self::with(Preferences::nowhere())
    }

    fn ask(&self, request: &Request) -> Result<AudioReport, AudioRefusalReason> {
        match super::answers::handle(&self.state, request, jobs::From::Cli) {
            Ok(view) => Ok(view.into_view().audio.expect("音声の答え")),
            Err(aoto_app::Error::Audio(refusal)) => Err(refusal.reason),
            Err(other) => panic!("{other}"),
        }
    }

    fn set(&self, inputs: MidiInputs) -> Result<MidiStatus, AudioRefusalReason> {
        let report = self.ask(&Request::midi_set(inputs))?;
        Ok(report.midi.expect("midi"))
    }

    fn status(&self) -> MidiStatus {
        self.state.midi().status()
    }

    fn states(&self) -> Vec<(String, MidiPortState)> {
        let ports = self.status().ports.into_iter();
        ports.map(|port| (port.id, port.state)).collect()
    }

    /// 次の 512 フレームに音があるか。
    fn sounds(&self) -> bool {
        let heard = self.devices.pump(512).expect("a stream");
        heard.iter().any(|x| *x != 0.0)
    }

    /// 余韻 (1 バッファに収まる) を捨ててから、鳴り続けているか。
    fn hangs(&self) -> bool {
        self.sounds();
        self.sounds()
    }

    fn edit(&self, command: Command) {
        let request = Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        };
        super::answers::handle(&self.state, &request, jobs::From::Window).expect("edit");
    }
}

const ON: &[u8] = &[0x90, 60, 100];
const OFF: &[u8] = &[0x80, 60, 0];

#[test]
fn a_key_sounds_from_its_press_to_its_release_without_touching_the_document() {
    let rig = Rig::new();
    let before = rig.state.app().document().clone();
    assert!(!rig.sounds());
    rig.midi.play("keys", 5, ON);
    assert!(rig.hangs());
    rig.midi.play("keys", 6, OFF);
    assert!(!rig.hangs());
    // 依頼からも、同じ道で。
    let send = |bytes: &[u8]| rig.ask(&Request::midi_send(bytes.to_vec()));
    assert!(send(ON).expect("sent").midi.is_some());
    assert!(rig.hangs());
    assert_eq!(send(&[0x80, 60]), Err(AudioRefusalReason::BadMidi));
    assert!(rig.hangs());
    send(OFF).expect("sent");
    assert!(!rig.hangs());
    assert_eq!(*rig.state.app().document(), before);
}

/// 届いた時刻から音まで: 間隔を保って、ちょうどバッファ 1 つぶんあとのフレームで鳴り、オフラインのエンジンと 1 ビットも違わない。
/// バッファは、エンジンの 1 ブロックより大きい。
#[test]
fn a_timed_key_sounds_on_its_own_frame_as_the_offline_engine_renders_it() {
    const FRAMES: usize = 9_600;
    let at = |ms: u64| ms * 1_000_000;
    // 区間 (4,096 フレーム) の境の前後と、バッファの頭と終わりを含む。
    for frames in [
        [576, 6_576, 12_000],
        [4_095, 4_096, 8_192],
        [0, 4_097, 9_599],
        [9_599, 9_600, 19_199],
    ] {
        let rig = Rig::new();
        // 1 度めのコールバックは 1,000 ms、2 度めは 1,200 ms に起きる。バッファは 200 ms。鳴るのは、届いてから 200 ms あと。
        let arrival = |frame: u64| at(1_200) - (2 * FRAMES as u64 - frame) * 1_000_000_000 / 48_000;
        for (frame, bytes) in frames.into_iter().zip([ON, OFF, ON]) {
            rig.midi.play("keys", arrival(frame), bytes);
        }
        let moment = |now| super::live::Moment {
            output: at(now + 6),
            now: at(now),
        };
        let first = rig.devices.pump_at(FRAMES, moment(1_000)).expect("audio");
        let second = rig.devices.pump_at(FRAMES, moment(1_200)).expect("audio");
        let heard = [first, second].concat();

        let session = armed();
        let generation = aoto_core::Generation::FIRST;
        let (project, runtime) = (session.project(), session.runtime());
        let plan = aoto_engine::plan::RenderPlan::new(generation, project, runtime, 48_000);
        let source = aoto_engine::live::LiveSource(1);
        let message = |bytes| {
            let message = aoto_ipc::midi_messages(bytes).expect("midi").remove(0);
            LiveDeed::Message { source, message }
        };
        let events = [0, 1, 2].map(|n| LiveEvent {
            offset: usize::try_from(frames[n]).expect("fits"),
            deed: message([ON, OFF, ON][n]),
        });
        let mut expected = vec![0.0; FRAMES * 4];
        aoto_engine::Engine::new(48_000).render_live(&plan, &events, &mut expected);
        let differs = heard.iter().zip(&expected).position(|(a, b)| a != b);
        assert_eq!(differs, None, "{frames:?}");
        assert!(expected.iter().any(|x| *x != 0.0));
    }
}

#[test]
fn what_arrives_is_counted_even_when_it_does_not_play() {
    let rig = Rig::new();
    rig.state.midi().changed();
    assert_eq!(rig.state.midi().changed(), None);
    rig.midi.play("pads", 1, &[0xB3, 1, 9, 0xFE, 0xC0, 5]);
    let port = rig.state.midi().changed().expect("changed").ports[1].clone();
    assert_eq!((port.received, port.state), (1, MidiPortState::Open));
    let last = MidiMessage::Control {
        channel: 3,
        controller: 1,
        value: 9,
    };
    assert_eq!(port.last, Some(last));
    assert_eq!(rig.state.midi().changed(), None);
}

#[test]
fn an_input_that_is_unplugged_releases_its_notes_and_comes_back() {
    let rig = Rig::new();
    rig.midi.play("keys", 1, ON);
    assert!(rig.hangs());
    rig.midi.unplug("keys");
    rig.state.midi().refresh();
    // 閉じたあとに遅れて来たコールバックは、何も鳴らさない。
    rig.midi.play("keys", 2, ON);
    assert!(!rig.hangs());
    assert_eq!(rig.midi.closed(), ["keys"]);
    assert_eq!(rig.states(), [("pads".to_owned(), MidiPortState::Open)]);
    rig.midi.plug("keys");
    rig.state.midi().refresh();
    rig.state.midi().refresh();
    assert_eq!(rig.midi.opened("keys"), 2);
    rig.midi.play("keys", 3, ON);
    assert!(rig.hangs());
}

#[test]
fn the_choice_of_inputs_opens_closes_and_remembers() {
    let rig = Rig::new();
    let state = |id: &str, state| (id.to_owned(), state);
    rig.midi.play("pads", 1, ON);
    assert!(rig.hangs());
    // 使わない設定にした入力の音は、離れる。
    rig.set(only(&["keys"])).expect("set");
    assert!(!rig.hangs());
    let kept = [
        state("keys", MidiPortState::Open),
        state("pads", MidiPortState::Off),
    ];
    assert_eq!(rig.states(), kept);
    // 断られたら、何も変わらない。
    assert_eq!(
        rig.set(only(&["keys", "gone"])),
        Err(AudioRefusalReason::UnknownMidiInput)
    );
    rig.midi.fail_listing(true);
    assert_eq!(
        rig.set(only(&["gone"])),
        Err(AudioRefusalReason::MidiUnavailable)
    );
    assert_eq!(rig.status().unavailable.as_deref(), Some("no MIDI server"));
    rig.midi.fail_listing(false);
    rig.state.midi().refresh();
    assert_eq!(rig.status().unavailable, None);
    assert_eq!(rig.states(), kept);
    assert_eq!(rig.midi.opened("keys"), 1, "開いたまま");
    // 抜けた入力は、選んだまま残る。選んだままなら、いなくても選び直せる。
    rig.midi.unplug("keys");
    rig.state.midi().refresh();
    let gone = [
        state("pads", MidiPortState::Off),
        state("keys", MidiPortState::Missing),
    ];
    assert_eq!(rig.states(), gone);
    rig.set(only(&["keys", "pads"])).expect("still chosen");
    rig.midi.plug("keys");
    rig.state.midi().refresh();
    assert!(rig
        .states()
        .iter()
        .all(|(_, state)| *state == MidiPortState::Open));
    rig.set(only(&[])).expect("none");
    assert!(rig
        .states()
        .iter()
        .all(|(_, state)| *state == MidiPortState::Off));
}

#[test]
fn an_input_that_cannot_be_opened_is_tried_again_only_when_asked_or_replugged() {
    let rig = Rig::new();
    rig.midi.fail_opening(true);
    rig.midi.plug("busy");
    rig.state.midi().refresh();
    let state = |rig: &Rig| rig.states().pop().expect("a port").1;
    assert_eq!(state(&rig), MidiPortState::Failed);
    rig.midi.fail_opening(false);
    rig.state.midi().refresh();
    assert_eq!(state(&rig), MidiPortState::Failed);
    rig.set(MidiInputs::All).expect("set");
    assert_eq!(state(&rig), MidiPortState::Open);
    // 開けなかったものを、挿し直した。
    rig.midi.fail_opening(true);
    rig.midi.plug("again");
    rig.state.midi().refresh();
    assert_eq!(state(&rig), MidiPortState::Failed);
    rig.midi.fail_opening(false);
    rig.midi.unplug("again");
    rig.state.midi().refresh();
    rig.midi.plug("again");
    rig.state.midi().refresh();
    assert_eq!(state(&rig), MidiPortState::Open);
}

/// 選んだ入力は、設定ファイルに残り、次に起動したときに効く。音声の設定は、そのまま。
#[test]
fn the_choice_is_kept_in_the_preferences_next_to_the_audio_settings() {
    let dir = std::env::temp_dir().join(format!("aoto-midi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let preferences = Preferences::at(dir.join("preferences.json"));
    let rig = Rig::with(preferences.clone());
    rig.set(MidiInputs::All).expect("same");
    assert!(!dir.exists(), "変わらなければ、書かない");
    rig.set(only(&["pads"])).expect("set");
    let saved = preferences.load();
    assert_eq!(saved.warning, None);
    assert_eq!(saved.settings.midi, only(&["pads"]));
    assert_eq!(saved.settings.audio, AudioSettings::default());
    let again = Rig::with(preferences);
    assert_eq!(again.midi.opened("keys"), 0);
    assert_eq!(again.midi.opened("pads"), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 流れを開き直しても、アームを外しても、列があふれても、鳴りっぱなしにならない。
#[test]
fn nothing_hangs_when_the_stream_the_arm_or_the_queue_gives_way() {
    let rig = Rig::new();
    let press = || {
        rig.midi.play("keys", 1, ON);
        assert!(rig.hangs());
    };
    press();
    rig.ask(&Request::audio_restart()).expect("restart");
    assert!(!rig.sounds());
    rig.midi.play("keys", 2, OFF);
    press();
    rig.ask(&Request::audio_set(aoto_ipc::AudioChange {
        sample_rate: Some(aoto_ipc::RateChoice::Hz(96_000)),
        ..aoto_ipc::AudioChange::default()
    }))
    .expect("rate");
    assert!(!rig.sounds());
    press();
    let arm = |armed| Command::TrackSetArm {
        track: 1.into(),
        armed,
    };
    rig.edit(arm(false));
    assert!(!rig.hangs());
    rig.edit(arm(true));
    assert!(!rig.hangs());
    press();
    // 離すメッセージの前に、列をあふれさせる。
    for _ in 0..CAPACITY {
        rig.midi.play("pads", 3, &[0xE0, 0, 64]);
    }
    rig.midi.play("keys", 4, OFF);
    assert_eq!(rig.status().lost, 1);
    assert!(!rig.hangs());
    press();
}

/// 編集の実行が長くかかっても (`App` の錠が取られていても)、弾いた音は待たない。
#[test]
fn playing_does_not_wait_for_the_app() {
    let rig = Rig::new();
    let app = rig.state.app();
    let heard = Arc::new(Mutex::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            rig.midi.play("keys", 1, ON);
            *heard.lock().expect("lock") = rig.hangs();
        });
    });
    drop(app);
    assert!(*heard.lock().expect("lock"));
}

/// 機器の層を使えなくても、`midi-send` は鳴る。
#[test]
fn without_a_midi_system_the_reason_is_shown_and_sending_still_plays() {
    let rig = Rig::new();
    let mut alone =
        super::midi::Controller::new(rig.state.audio().hub(), Arc::default(), MidiInputs::All);
    alone.connect(Err("no CoreMIDI".to_owned()));
    alone.refresh();
    assert_eq!(alone.status().unavailable.as_deref(), Some("no CoreMIDI"));
    let on = MidiMessage::NoteOn {
        channel: 0,
        key: 60,
        velocity: 100,
    };
    alone.request(aoto_app::MidiAsk::Send(&[on])).expect("sent");
    assert!(rig.hangs());
}

/// 一覧を調べ直す前に抜いて戻しても、抜く前に押さえていた鍵は離れ、新しい接続で弾ける。
#[test]
fn an_input_that_goes_away_and_comes_back_between_two_listings_starts_afresh() {
    let rig = Rig::new();
    rig.midi.play("keys", 1, ON);
    rig.midi.play("pads", 1, &[0x90, 64, 100]);
    assert!(rig.hangs());
    rig.midi.unplug("keys");
    rig.midi.plug("keys");
    rig.state.midi().refresh();
    assert_eq!((rig.midi.opened("keys"), rig.midi.opened("pads")), (2, 1));
    assert_eq!(rig.midi.closed(), ["keys"]);
    // もう片方の鍵は、押さえたまま。
    assert!(rig.hangs());
    rig.midi.play("pads", 2, &[0x80, 64, 0]);
    assert!(!rig.hangs());
    rig.midi.play("keys", 2, ON);
    assert!(rig.hangs());
}

/// 断った選択は、つながりを 1 つも変えない (新しくつないだものも、開かない)。
#[test]
fn a_refused_choice_opens_and_closes_nothing() {
    let rig = Rig::new();
    rig.midi.play("keys", 1, ON);
    rig.midi.plug("new");
    rig.midi.unplug("pads");
    let refused = rig.set(only(&["keys", "nobody"]));
    assert_eq!(refused, Err(AudioRefusalReason::UnknownMidiInput));
    assert_eq!(rig.midi.opened("new"), 0);
    assert_eq!(rig.midi.closed(), Vec::<String>::new());
    assert_eq!(rig.status().inputs, MidiInputs::All);
    assert!(rig.hangs());
}

/// 一覧を取れなくても、使うのをやめた入力は閉じて、鍵を離す。残した入力は、そのまま使える。
#[test]
fn inputs_can_be_given_up_while_the_listing_fails() {
    let rig = Rig::new();
    rig.midi.play("keys", 1, ON);
    rig.midi.fail_listing(true);
    rig.set(only(&["pads"])).expect("pads is known");
    assert_eq!(rig.midi.closed(), ["keys"]);
    assert!(!rig.hangs());
    rig.midi.play("pads", 1, ON);
    assert!(rig.hangs());
    rig.set(only(&[])).expect("none");
    assert_eq!(rig.midi.closed(), ["keys", "pads"]);
    assert!(!rig.hangs());
    // 開くのは、一覧が取れてから。
    rig.set(MidiInputs::All).expect("all");
    assert_eq!(rig.midi.opened("keys"), 1);
    rig.midi.fail_listing(false);
    rig.state.midi().refresh();
    assert_eq!(rig.midi.opened("keys"), 2);
}

/// 次のコールバックまでに R を切って入れ直しても (取り消して戻しても)、鳴っていた音は離れる。
#[test]
fn an_arm_that_goes_off_and_on_between_two_callbacks_releases_what_plays() {
    let rig = Rig::new();
    let arm = |armed| Command::TrackSetArm {
        track: 1.into(),
        armed,
    };
    rig.midi.play("keys", 1, ON);
    assert!(rig.hangs());
    rig.edit(arm(false));
    rig.edit(arm(true));
    assert!(!rig.hangs());
    rig.midi.play("keys", 2, OFF);
    rig.midi.play("keys", 3, ON);
    assert!(rig.hangs());
}

/// `midi-send` は、どのクライアントから送っても同じ 1 つの入力: 片方が押した鍵を、もう片方が離せる。機器の鍵は、別のもの。
#[test]
fn clients_that_send_share_one_input_apart_from_the_devices() {
    let rig = Rig::new();
    let send = |from, bytes: &[u8]| {
        let request = Request::midi_send(bytes.to_vec());
        super::answers::handle(&rig.state, &request, from).expect("sent");
    };
    send(jobs::From::Cli, ON);
    send(jobs::From::Window, OFF);
    assert!(!rig.hangs());
    send(jobs::From::Cli, ON);
    rig.midi.play("keys", 1, ON);
    send(jobs::From::Window, OFF);
    assert!(rig.hangs());
    rig.midi.play("keys", 2, OFF);
    assert!(!rig.hangs());
}
