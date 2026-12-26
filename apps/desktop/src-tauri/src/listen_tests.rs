//! 入力を聞く (モニター) のを、アプリ本体のつなぎ方のまま、端から端まで。道具は録音のテスト ([`Studio`]) と同じ。

use aoto_core::Monitor;
use aoto_ipc::{DeviceChoice, MonitorState, Monitoring};

use super::*;

const SILENCE: [f32; 2] = [0.0; 2];

impl Studio {
    /// 聞き始める・やめる依頼。いまの文書と、いまの番号を見て送る。
    pub(super) fn ask(&self, listening: bool) -> Request {
        let view = self.run(&Request::AudioStatus);
        Request::MonitorListen {
            listening,
            turn: Some(view.audio.expect("audio").status.monitoring.turn),
            expected: Expected {
                document: Some(view.document),
                ..ANY
            },
        }
    }

    /// 聞いている途中で終わるテストの片づけ。アプリは、終わるまで持ち主を壊さないが、テストでは、コールバックより先に壊れる。
    pub(super) fn leave_the_input(&mut self) {
        if self.mock.input().is_some() && self.monitoring() != Monitoring::default() {
            self.run(&self.ask(false));
            self.heard(20);
        }
    }

    fn monitor(&self, monitor: Monitor) {
        self.edit(Command::TrackSetMonitor {
            track: 1.into(),
            monitor,
        });
    }

    fn monitoring(&self) -> Monitoring {
        let view = self.run(&Request::AudioStatus);
        let monitoring = view.audio.expect("audio").status.monitoring;
        Monitoring {
            // 番号は、頼むたびに進む ([`Studio::ask`] が見る)。
            turn: 0,
            ..monitoring
        }
    }

    /// `blocks` ブロック進めて、スピーカーに出たものを返す。
    fn heard(&mut self, blocks: usize) -> Vec<[f32; 2]> {
        let mut heard = Vec::new();
        for _ in 0..blocks {
            let out = self.pump(BLOCK).unwrap_or_default();
            heard.extend_from_slice(out.as_chunks::<2>().0);
            self.blocks += 1;
            if self.blocks.is_multiple_of(5) {
                self.state.tick_audio();
            }
            self.write();
        }
        heard
    }

    /// 聞くよう頼んで、聞こえているところ。
    fn listening(name: &str, monitor: Monitor) -> Self {
        let mut studio = Self::new(name);
        studio.monitor(monitor);
        studio.run(&studio.ask(true));
        studio.heard(50);
        assert_eq!(studio.monitoring().state, MonitorState::On);
        studio
    }

    fn opened(&self) -> usize {
        let (opened, overlaps) = self.mock.inputs_opened();
        assert_eq!(overlaps, 0);
        opened
    }
}

fn is_silent(heard: &[[f32; 2]]) -> bool {
    heard.iter().all(|frame| *frame == SILENCE)
}

/// マイクの音 ([`sound_at`]) が、1 フレームも抜けず、1 ビットも変わらずに、両側から続いているか。
fn is_the_microphone(heard: &[[f32; 2]]) -> bool {
    let step = 1.0 / 131_072.0;
    let wraps = |a: f32, b: f32| a > 0.49 && b < 0.01;
    heard
        .iter()
        .all(|[left, right]| left == right && *left > 0.0)
        && heard
            .windows(2)
            .all(|pair| pair[1][0] - pair[0][0] == step || wraps(pair[0][0], pair[1][0]))
}

fn failure(monitoring: &Monitoring) -> Option<AudioRefusalReason> {
    match &monitoring.state {
        MonitorState::Failed { refusal } => Some(refusal.reason),
        _ => None,
    }
}

/// 聞くことにして保存してある曲は、開いても、取り消しても、録音待ちにしても、出力を開き直しても、マイクを開かない。
#[test]
fn a_song_saved_with_monitoring_never_opens_the_microphone_by_itself() {
    let mut studio = Studio::new("saved-in");
    for monitor in [Monitor::Auto, Monitor::In] {
        studio.monitor(monitor);
        studio.run(&Request::Save {
            path: None,
            overwrite: None,
            expected: ANY,
        });
        let path = studio.dir.join("song.aoto");
        studio.run(&Request::Open {
            path,
            expected: ANY,
        });
        assert!(is_silent(&studio.heard(20)));
        for armed in [false, true] {
            studio.edit(Command::TrackSetArm {
                track: 1.into(),
                armed,
            });
        }
        studio.edit(Command::Undo);
        studio.edit(Command::Redo);
        studio.edit(Command::TransportStart);
        studio.run(&Request::AudioRestart { expected: ANY });
        studio.set_input(InputChange {
            offset_frames: Some(3),
            ..InputChange::default()
        });
        assert!(is_silent(&studio.heard(20)));
        assert_eq!(studio.monitoring(), Monitoring::default());
        assert_eq!(studio.opened(), 0);
    }
}

/// 頼むと聞こえ、録った音の位置を決める時計から、遅れが分かる。やめると、閉じる。
#[test]
fn asked_for_it_is_heard_bit_for_bit_and_closes_when_no_longer_wanted() {
    let mut studio = Studio::new("asked");
    studio.monitor(Monitor::In);
    assert_eq!(studio.monitoring().state, MonitorState::Off);
    studio.run(&studio.ask(true));
    assert_eq!(studio.monitoring().state, MonitorState::Opening);
    studio.heard(50);
    let monitoring = studio.monitoring();
    assert_eq!(monitoring.state, MonitorState::On);
    assert_eq!((monitoring.underruns, monitoring.overruns), (0, 0));
    let speaker = studio.now + OUT;
    let heard = studio.heard(50);
    assert!(is_the_microphone(&heard));
    // 出てきた最初のフレームは、いつマイクに届いたものか。
    let is_first = |frame: &u16| (f32::from(*frame) + 1.0) / 131_072.0 == heard[0][0];
    let frames = u64::from(
        (0..=u16::MAX)
            .find(is_first)
            .expect("a frame of the microphone"),
    );
    let now = (speaker + 10_000) * RATE / 1_000_000_000 % 65_536;
    let late = (now + 65_536 - frames) % 65_536;
    let told = u64::from(monitoring.latency_ms.expect("latency"));
    assert!(told * 48 >= late && told * 48 <= late + 96, "{told} {late}");
    // もう 1 度頼んでも、何も起きない。
    studio.run(&studio.ask(true));
    assert!(is_the_microphone(&studio.heard(10)));
    assert_eq!(studio.opened(), 1);
    studio.run(&studio.ask(false));
    let fading = studio.heard(10);
    let steps = fading
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).abs());
    assert!(steps.fold(0.0f32, f32::max) < 0.02, "下げてから止める");
    assert!(is_silent(&fading[BLOCK * 2..]));
    assert_eq!(studio.monitoring(), Monitoring::default());
    studio.assert_put_away();
}

/// 別の文書に替わったら、次のコールバックから 1 フレームも出さない。同じファイルを開き直しても同じで、頼み直すまで開かない。
#[test]
fn another_document_never_hears_the_microphone() {
    let mut studio = Studio::listening("other-document", Monitor::In);
    studio.run(&Request::Save {
        path: None,
        overwrite: None,
        expected: ANY,
    });
    let path = studio.dir.join("song.aoto");
    for request in [
        Request::Open {
            path: path.clone(),
            expected: ANY,
        },
        Request::New { expected: ANY },
    ] {
        studio.run(&request);
        assert!(is_silent(&studio.heard(30)), "{request:?}");
        assert_eq!(studio.monitoring(), Monitoring::default());
        assert_eq!(studio.mock.input(), None);
        studio.run(&Request::Open {
            path: path.clone(),
            expected: ANY,
        });
        assert!(is_silent(&studio.heard(30)));
        studio.run(&studio.ask(true));
        studio.heard(50);
        assert!(is_the_microphone(&studio.heard(5)));
    }
    assert_eq!(studio.opened(), 3);
}

/// 前の文書を見て頼んだものは、いまの文書では聞き始めない。
#[test]
fn an_ask_for_another_document_is_refused() {
    let studio = Studio::new("stale-ask");
    studio.monitor(Monitor::In);
    let old = studio.run(&Request::Show).document;
    studio.run(&Request::New { expected: ANY });
    let request = Request::MonitorListen {
        listening: true,
        turn: Some(0),
        expected: Expected {
            document: Some(old),
            ..ANY
        },
    };
    assert!(handle(&studio.state, &request).is_err());
    assert_eq!(studio.monitoring().state, MonitorState::Off);
    assert_eq!(studio.opened(), 0);
}

/// `auto` は、録音の対象のあいだだけ。頼まれていれば、対象にしたり外したりするだけで、開いて閉じる。
#[test]
fn auto_follows_the_arm_button_within_what_was_asked() {
    let mut studio = Studio::listening("auto", Monitor::Auto);
    let arm = |armed| Command::TrackSetArm {
        track: 1.into(),
        armed,
    };
    studio.edit(arm(false));
    studio.heard(10);
    assert!(is_silent(&studio.heard(10)));
    assert_eq!(studio.monitoring().state, MonitorState::Idle);
    assert_eq!(studio.mock.input(), None);
    studio.edit(arm(true));
    studio.heard(50);
    assert!(is_the_microphone(&studio.heard(5)));
    // すばやく外して戻しても、1 つずつ。
    for _ in 0..5 {
        studio.edit(arm(false));
        studio.edit(arm(true));
        studio.heard(1);
    }
    studio.heard(50);
    assert!(is_the_microphone(&studio.heard(5)));
    studio.edit(Command::TrackSetMonitor {
        track: 1.into(),
        monitor: Monitor::Off,
    });
    studio.assert_put_away();
}

/// 録った音は、聞いていてもいなくても、途中で切り替えても、位置の補正や欠けがあっても、1 ビットも違わない。
#[test]
fn what_is_recorded_is_the_same_whether_it_is_heard_or_not() {
    // 録っているあいだに切り替えるもの: 10 ブロックごとに 1 つ。
    fn switch(studio: &Studio, round: usize) {
        match round % 5 {
            0 => drop(studio.run(&studio.ask(true))),
            1 => studio.monitor(Monitor::Auto),
            2 => drop(studio.run(&studio.ask(false))),
            3 => studio.monitor(Monitor::In),
            _ => studio.monitor(Monitor::Off),
        }
    }
    let take = |name: &str, monitor, listening, switching: bool, offset: i32, missed: bool| {
        let mut studio = Studio::new(name);
        studio.set_input(InputChange {
            offset_frames: Some(offset),
            ..InputChange::default()
        });
        studio.monitor(monitor);
        studio.run(&studio.ask(listening));
        studio.heard(50);
        studio.start();
        studio.roll(10);
        studio.edit(Command::TransportStart);
        for round in 0..10 {
            studio.roll(10);
            if switching {
                switch(&studio, round);
            }
            if missed && round == 5 {
                // 入力の 1 ブロックが、届かなかった。
                studio.now += BLOCK as u64 * 1_000_000_000 / RATE;
                studio
                    .mock
                    .pump_out(BLOCK, Speaker::leaves_at(studio.now - 10 * MS + OUT));
            }
        }
        studio.stop();
        let result = studio.finish();
        assert!(matches!(result.fate, TakeFate::Placed { .. }));
        assert_eq!(result.gaps.is_empty(), !missed, "{:?}", result.gaps);
        (result.frames, result.gaps, studio.sound())
    };
    for (offset, missed) in [(0, false), (480, false), (-300, true)] {
        let plain = take("bits-plain", Monitor::Off, false, false, offset, missed);
        assert!(plain.0 > RATE);
        for (monitor, listening, switching) in [
            (Monitor::Off, true, false),
            (Monitor::Auto, true, false),
            (Monitor::In, true, false),
            (Monitor::In, false, false),
            (Monitor::In, true, true),
        ] {
            let heard = take("bits", monitor, listening, switching, offset, missed);
            assert!(heard == plain, "{monitor} {listening} {switching} {offset}");
        }
    }
}

/// 聞きながら録ったまま終えたテイクも、聞かずに録ったものと、記録に同じ長さと欠けが残る。
#[test]
fn a_take_left_behind_is_the_same_whether_it_was_heard_or_not() {
    let left = |name: &str, monitor| {
        let mut studio = Studio::new(name);
        studio.monitor(monitor);
        studio.run(&studio.ask(true));
        studio.heard(50);
        studio.start();
        studio.roll(10);
        studio.edit(Command::TransportStart);
        studio.roll(100);
        // 別の文書を開くと、テイクだけが残る。
        studio.run(&Request::New { expected: ANY });
        let result = studio.finish();
        assert!(matches!(result.fate, TakeFate::Kept { .. }), "{result:?}");
        let takes = studio.takes();
        assert_eq!(takes.len(), 1);
        // 残った音の、ファイルそのまま (いちばん大きいもの)。
        let mut folders = vec![studio.dir.join("recovery")];
        let mut sounds = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    sounds.push(std::fs::read(path).expect("read"));
                }
            }
        }
        let sound = sounds.into_iter().max_by_key(Vec::len).expect("a sound");
        assert!(sound.len() as u64 >= RATE * 4);
        (takes[0].frames, takes[0].gaps.clone(), sound)
    };
    let same = left("left-in", Monitor::In) == left("left-off", Monitor::Off);
    assert!(same, "音か、記録が違う");
}

/// 聞きながら録り始めても、録り終えても、入力は開き直さず、聞こえている音は途切れない。
#[test]
fn a_take_begins_and_ends_inside_what_is_heard() {
    let mut studio = Studio::listening("inside", Monitor::In);
    for _ in 0..2 {
        studio.start();
        assert!(is_the_microphone(&studio.heard(10)));
        assert_eq!(studio.state(), Some(RecordState::Waiting));
        studio.edit(Command::TransportStart);
        assert!(is_the_microphone(&studio.heard(100)));
        assert_eq!(studio.state(), Some(RecordState::Recording));
        studio.edit(Command::TransportStop);
        assert!(is_the_microphone(&studio.heard(20)));
        let result = studio.finish();
        assert!(matches!(result.fate, TakeFate::Placed { .. }));
        studio.edit(Command::ClipClear {
            track: 1.into(),
            scene: 1.into(),
        });
        assert!(is_the_microphone(&studio.heard(20)));
    }
    assert_eq!(studio.opened(), 1);
    // 録っている途中で聞くのをやめても、録音は続く。録り終えると閉じる。
    studio.start();
    studio.roll(10);
    studio.edit(Command::TransportStart);
    studio.roll(50);
    studio.run(&studio.ask(false));
    studio.roll(50);
    assert_eq!(studio.state(), Some(RecordState::Recording));
    assert!(is_silent(&studio.heard(5)));
    // また聞き始めても、同じ入力。
    studio.run(&studio.ask(true));
    studio.roll(20);
    assert_eq!(studio.monitoring().state, MonitorState::On);
    studio.run(&studio.ask(false));
    studio.stop();
    let result = studio.finish();
    assert_eq!(result.gaps, []);
    assert_eq!(studio.opened(), 1);
    studio.assert_put_away();
}

/// 録音で開いた入力を聞き始め、録り終えても聞き続ける。
#[test]
fn listening_that_began_during_a_take_goes_on_after_it() {
    let mut studio = Studio::recording("during");
    studio.monitor(Monitor::In);
    assert!(is_silent(&studio.heard(20)));
    studio.run(&studio.ask(true));
    studio.heard(50);
    assert!(is_the_microphone(&studio.heard(10)));
    studio.stop();
    studio.edit(Command::TransportStop);
    studio.finish();
    studio.edit(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    assert!(is_the_microphone(&studio.heard(10)));
    assert_eq!(studio.opened(), 1);
}

/// 入力を失ったら、理由を言って、頼まれていないところへ戻る: つなぎ直しても、勝手には鳴り出さない。
#[test]
fn a_lost_input_stays_quiet_until_it_is_asked_for_again() {
    for fault in [Fault::DeviceLost, Fault::ConfigChanged] {
        let mut studio = Studio::listening("lost-listening", Monitor::In);
        studio.mock.input_fault(fault);
        studio.heard(20);
        assert_eq!(
            failure(&studio.monitoring()),
            Some(AudioRefusalReason::InputLost)
        );
        assert!(is_silent(&studio.heard(100)));
        assert_eq!((studio.opened(), studio.mock.input()), (1, None));
        studio.run(&studio.ask(true));
        studio.heard(50);
        assert!(is_the_microphone(&studio.heard(5)));
        assert_eq!(studio.opened(), 2);
    }
    // 録りながらなら、録音も終わる。
    let mut studio = Studio::listening("lost-both", Monitor::In);
    studio.start();
    studio.roll(10);
    studio.edit(Command::TransportStart);
    studio.roll(50);
    studio.mock.input_fault(Fault::DeviceLost);
    let result = studio.finish();
    assert_eq!(end_of(&result), TakeEnd::InputLost);
    assert_eq!(
        failure(&studio.monitoring()),
        Some(AudioRefusalReason::InputLost)
    );
    studio.assert_put_away();
}

/// 聞くところができて開こうとしたら、入力がもうなかった。理由を言って、頼まれていないところへ戻り、つないでも勝手には開かない。
#[test]
fn an_input_that_is_gone_when_it_is_needed_is_not_opened_later_by_itself() {
    let mut studio = Studio::listening("gone-before-use", Monitor::In);
    studio.monitor(Monitor::Off);
    studio.assert_put_away();
    assert_eq!(studio.opened(), 1);
    studio.mock.unplug_input("mock:mic");
    studio.monitor(Monitor::In);
    studio.heard(5);
    assert_eq!(
        failure(&studio.monitoring()),
        Some(AudioRefusalReason::NoDevice)
    );
    studio.mock.plug_input("mock:mic", 2, 48_000);
    assert!(is_silent(&studio.heard(50)));
    assert_eq!((studio.opened(), studio.mock.input()), (1, None));
    studio.run(&studio.ask(true));
    studio.heard(50);
    assert!(is_the_microphone(&studio.heard(5)));
}

/// 使ってよいかを尋ねられているあいだは「開いている途中」で、断られたら、どうすればよいかを言う。
#[test]
fn a_denied_microphone_is_not_asked_for_again_by_itself() {
    let mut studio = Studio::new("denied-listening");
    studio.monitor(Monitor::In);
    studio.mock.ask_for_permission();
    studio.run(&studio.ask(true));
    assert!(is_silent(&studio.heard(100)));
    assert_eq!(studio.monitoring().state, MonitorState::Opening);
    studio.mock.answer(false);
    studio.heard(100);
    assert_eq!(
        failure(&studio.monitoring()),
        Some(AudioRefusalReason::PermissionDenied)
    );
    assert_eq!(studio.opened(), 1);
    studio.assert_put_away();
    // 理由は、その文書のもの: 別の文書には持ち越さない。
    studio.run(&Request::New { expected: ANY });
    studio.heard(5);
    assert_eq!(studio.monitoring(), Monitoring::default());
}

/// 尋ねられているあいだにやめても、待たせず、答えのあとで聞こえ出さない。
#[test]
fn giving_up_while_macos_asks_leaves_nothing_open() {
    let mut studio = Studio::new("gave-up-listening");
    studio.monitor(Monitor::In);
    studio.mock.ask_for_permission();
    studio.run(&studio.ask(true));
    studio.heard(10);
    studio.run(&studio.ask(false));
    studio.heard(10);
    studio.mock.answer(true);
    assert!(is_silent(&studio.heard(50)));
    studio.assert_put_away();
}

/// 出力を開き直しても (レートが替わっても)、頼まれたままなら、開き直して聞き続ける。
#[test]
fn reopening_the_output_goes_on_listening() {
    let mut studio = Studio::listening("reopened-listening", Monitor::In);
    studio.run(&Request::AudioRestart { expected: ANY });
    studio.heard(60);
    assert!(is_the_microphone(&studio.heard(5)));
    assert_eq!(studio.opened(), 2);
    studio.run(&Request::audio_set(AudioChange {
        sample_rate: Some(RateChoice::Hz(96_000)),
        ..AudioChange::default()
    }));
    studio.heard(60);
    assert_eq!(studio.monitoring().state, MonitorState::On);
    assert!(!is_silent(&studio.heard(5)));
    assert_eq!(studio.opened(), 3);
}

/// 前の出力のコールバックが、なかなか壊れなくても、残りはコールバックの側で解放されない (`Mock` が見ている)。
#[test]
fn an_output_that_lingers_does_not_hold_what_is_heard() {
    let mut studio = Studio::listening("lingering-listening", Monitor::In);
    studio.mock.linger(true);
    studio.state.audio().wait_for_stop(Duration::ZERO);
    studio.run(&Request::AudioRestart { expected: ANY });
    // 前の流れが止まったと分かるまで、次の出力は開かない。
    studio.heard(20);
    assert_eq!(studio.monitoring().state, MonitorState::Idle);
    assert_eq!(
        studio.mock.input(),
        None,
        "聞けないあいだ、マイクを開けておかない"
    );
    studio.mock.pump_all(BLOCK);
    studio.mock.linger(false);
    studio.run(&Request::AudioRestart { expected: ANY });
    studio.mock.release();
    studio.heard(60);
    assert_eq!(studio.monitoring().state, MonitorState::On);
    assert!(is_the_microphone(&studio.heard(5)));
    studio.run(&studio.ask(false));
    studio.assert_put_away();
}

/// 入力の設定を替えると、その入力で開き直す。ずらしだけなら、そのまま。なくなった入力なら、理由を言って止まる。
#[test]
fn changing_the_input_reopens_what_is_heard() {
    let mut studio = Studio::listening("switched-listening", Monitor::In);
    studio.mock.plug_input("mock:other", 2, 44_100);
    studio.set_input(InputChange {
        offset_frames: Some(10),
        ..InputChange::default()
    });
    assert!(is_the_microphone(&studio.heard(10)));
    assert_eq!(studio.opened(), 1);
    studio.set_input(InputChange {
        device: Some(DeviceChoice::Id("mock:other".to_owned())),
        ..InputChange::default()
    });
    studio.heard(60);
    assert_eq!(studio.opened(), 2);
    let used = studio.mock.input().expect("input");
    assert_eq!(used.sample_rate, 44_100);
    assert_eq!(studio.monitoring().state, MonitorState::On);
    assert!(!is_silent(&studio.heard(5)));
    // 録るチャンネルを替えても開き直して、そのチャンネルを聞く (2 番めは、いつも −0.5)。
    studio.set_input(InputChange {
        channels: Some("2".parse().expect("channels")),
        ..InputChange::default()
    });
    studio.heard(60);
    assert_eq!(studio.opened(), 3);
    assert!(studio.heard(5).iter().all(|it| (it[0] + 0.5).abs() < 1e-3));
}

/// 録音が終わるのと同時に入力の設定を替えても、録音は片づき、聞くのは新しい入力で続く。
#[test]
fn an_input_changed_as_a_take_ends_loses_neither_the_take_nor_the_listening() {
    for late in 0..6 {
        let mut studio = Studio::listening("raced", Monitor::In);
        studio.start();
        studio.roll(10);
        studio.edit(Command::TransportStart);
        studio.roll(50);
        studio.edit(Command::TransportStop);
        studio.roll(late);
        let change = Request::audio_set(AudioChange {
            input: InputChange {
                channels: Some("2".parse().expect("channels")),
                ..InputChange::default()
            },
            ..AudioChange::default()
        });
        // 録っているあいだは断られてよい。終わったら通る。
        let changed = handle(&studio.state, &change).is_ok();
        let result = studio.finish();
        assert!(!matches!(result.fate, TakeFate::Nothing), "{result:?}");
        if !changed {
            studio.run(&change);
        }
        studio.heard(60);
        assert_eq!(studio.monitoring().state, MonitorState::On, "{late}");
        studio.run(&studio.ask(false));
        studio.assert_put_away();
    }
}

/// 音の出口がなければ、頼まれた時点で断る。使える入力がないときも同じ。どちらも、何も開かず、頼まれなかったことになる。
#[test]
fn listening_needs_an_output_and_an_input() {
    let mut studio = Studio::new("nothing-to-hear");
    studio.monitor(Monitor::In);
    studio.mock.unplug_input("mock:mic");
    assert_eq!(
        studio.refused(&studio.ask(true)),
        AudioRefusalReason::NoDevice
    );
    studio.mock.plug_input("mock:mic", 2, 48_000);
    studio.mock.fail_opens(100);
    studio.mock.fault(Fault::DeviceLost);
    studio.heard(5);
    assert_eq!(
        studio.refused(&studio.ask(true)),
        AudioRefusalReason::NotPlaying
    );
    assert_eq!(studio.monitoring(), Monitoring::default());
    assert_eq!(studio.opened(), 0);
}

/// 途切れたら数え、画面に知らせる。
#[test]
fn a_starved_speaker_is_counted_and_told() {
    let mut studio = Studio::listening("starved", Monitor::In);
    let before = studio.run(&Request::AudioStatus);
    let before = before.audio.expect("audio").status.serial;
    for _ in 0..10 {
        let speaker = Speaker::leaves_at(studio.now + OUT);
        studio.mock.pump_out(BLOCK, speaker);
        studio.now += 10 * MS;
    }
    studio.heard(10);
    let status = studio
        .run(&Request::AudioStatus)
        .audio
        .expect("audio")
        .status;
    assert_eq!(status.monitoring.underruns, 1);
    assert!(status.serial > before);
    studio.heard(50);
    assert!(is_the_microphone(&studio.heard(5)));
}

/// 入力が 1 度も回らないうちに録り終えても、録音の側は返ってきて、聞こえている音は続き、次も録れる。
#[test]
fn a_take_that_ends_before_the_input_ran_again_is_given_back() {
    let mut studio = Studio::listening("too-short", Monitor::In);
    studio.start();
    studio.stop();
    for _ in 0..100 {
        studio.write();
        if studio.pen.is_none() {
            break;
        }
        studio.now += 10 * MS;
    }
    assert!(studio.pen.is_none());
    studio.heard(60);
    assert!(is_the_microphone(&studio.heard(5)));
    studio.start();
    studio.roll(10);
    assert_eq!(studio.state(), Some(RecordState::Waiting));
    studio.stop();
    studio.finish();
    assert_eq!(studio.opened(), 1);
}
