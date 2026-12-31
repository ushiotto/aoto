//! 設定する。

use super::*;

/// 受け付けない組み合わせは、種類つきで断り、何も変えない: 設定も、設定ファイルも、状態の番号も。
/// 動いていた流れは、開き直されもせず、動いたまま。
#[test]
fn an_unsupported_setting_is_refused_with_its_kind_and_the_running_stream_is_untouched() {
    let dir = temp("refused");
    let path = dir.join("preferences.json");
    let rig = Rig::stopped(two_devices(), Preferences::at(path.clone()));
    rig.state.launch_audio();
    rig.edit(Command::SceneLaunch { scene: 3.into() });
    rig.set(rate(44_100)).expect("44.1 kHz");
    let saved = std::fs::read(&path).expect("preferences");
    rig.mock.pump(1_000);
    rig.told();
    let before = rig.status();
    let view_before = handle(&rig.state, &Request::Show).expect("show");

    // 一覧を見たあとで、デバイスが抜かれた。
    let listed = rig.ask(&Request::AudioDevices).expect("devices");
    let devices = listed.devices.expect("a list");
    assert_eq!(
        devices
            .iter()
            .map(|device| device.id.as_str())
            .collect::<Vec<_>>(),
        ["mock:a", "mock:b"]
    );
    assert_eq!(listed.status, before);
    rig.mock.unplug("mock:b");

    let cases = [
        (AudioChange::default(), AudioRefusalReason::EmptyChange),
        (device_id("mock:b"), AudioRefusalReason::UnknownDevice),
        (rate(22_050), AudioRefusalReason::UnsupportedSampleRate),
        (
            AudioChange {
                buffer: Some(BufferChoice::Frames(4_096)),
                ..AudioChange::default()
            },
            AudioRefusalReason::UnsupportedBuffer,
        ),
        (
            // 通る項目と一緒でも、1 つでも受け付けなければ、どれも変えない。
            AudioChange {
                device: Some(DeviceChoice::Id("mock:a".to_owned())),
                sample_rate: Some(RateChoice::Hz(96_000)),
                buffer: Some(BufferChoice::Frames(1)),
                pair: None,
                input: aoto_ipc::InputChange::default(),
            },
            AudioRefusalReason::UnsupportedBuffer,
        ),
        (pair("3/4"), AudioRefusalReason::UnsupportedPair),
        (
            AudioChange {
                sample_rate: Some(RateChoice::Hz(96_000)),
                ..pair("3/4")
            },
            AudioRefusalReason::UnsupportedPair,
        ),
    ];
    for (change, reason) in cases {
        let request = Request::audio_set(change);
        assert_eq!(rig.ask(&request), Err(reason), "{request:?}");
        // CLI への応答にも、同じ種類が入る。
        let response = aoto_app::response(&handle(&rig.state, &request));
        assert!(
            matches!(&response, aoto_ipc::Response::Error(Failure::Audio { reason: r, message })
                if *r == reason && !message.is_empty()),
            "{response:?}"
        );
        assert_eq!(rig.status(), before, "{request:?}");
        assert_eq!(rig.told(), [], "{request:?}");
        assert_eq!(std::fs::read(&path).expect("preferences"), saved);
        assert_eq!((rig.mock.opened(), rig.mock.closed().len()), (2, 1));
        assert_eq!(
            handle(&rig.state, &Request::Show).expect("show"),
            view_before
        );
    }
    // 一覧を取れないときも。
    rig.mock.fail_listing(true);
    for request in [Request::AudioDevices, Request::audio_set(rate(96_000))] {
        assert_eq!(
            rig.ask(&request),
            Err(AudioRefusalReason::DevicesUnavailable)
        );
        assert_eq!(rig.status(), before);
    }
    rig.mock.fail_listing(false);
    // 流れは、ずっと同じもの: 止まっても開き直されてもいない。
    assert!(rig
        .mock
        .pump(1_000)
        .expect("a stream")
        .iter()
        .any(|sample| *sample != 0.0));
    rig.assert_consistent();
}

/// 検査を通ったのに、デバイスが開かなかった (ほかのアプリが占有している、など): 動いていた流れは、もう止めてある。
/// 設定は変えず、前の設定で開き直す。「何も変わっていない」わけではないので、断りではなく、種類つきの答え
/// (`outcome: reverted`) で知らせる。
#[test]
fn a_setting_the_device_refuses_to_open_is_answered_as_reverted_and_the_previous_stream_is_put_back(
) {
    let rig = Rig::playing(two_devices());
    let before = rig.status();
    rig.told();
    rig.mock.fail_opens(1);
    let report = rig.set(device_id("mock:b")).expect("accepted");
    assert_eq!(report.outcome, Some(AudioOutcome::Reverted));
    let status = rig.status();
    assert_eq!(report.status, status);
    assert_eq!(status.state, AudioState::Running);
    assert_eq!(status.settings, before.settings);
    assert_eq!(status.stream, before.stream);
    // 流れを開き直したことは、出来事に残り、画面に届く。
    assert_eq!(
        kinds(&status),
        [AudioEventKind::Started, AudioEventKind::Reverted]
    );
    assert_eq!(rig.told().last(), Some(&status));
    assert_eq!(rig.mock.opened(), 2);
    assert_eq!(rig.mock.latest().expect("a plan"), rig.plan_at(48_000));
    rig.assert_consistent();
    // 通った設定の答えは `applied`。同じ設定をもう 1 度頼んでも (何もしない)。
    for _ in 0..2 {
        let report = rig.set(rate(96_000)).expect("96 kHz");
        assert_eq!(report.outcome, Some(AudioOutcome::Applied));
    }
    rig.set(rate(48_000)).expect("48 kHz");

    // 前の設定でも開かなければ、failed になって、開き直しを予定する。設定は、変えない。
    rig.mock.fail_opens(2);
    let report = rig.set(device_id("mock:b")).expect("accepted");
    assert_eq!(report.outcome, Some(AudioOutcome::Reverted));
    let status = rig.status();
    assert_eq!(
        status.state,
        AudioState::Failed {
            reason: AudioFailure::OpenFailed
        }
    );
    assert_eq!(status.settings.device, DeviceChoice::Default);
    assert_eq!(status.retry.map(|retry| retry.attempt), Some(2));
    rig.assert_consistent();
    rig.after(250);
    assert_eq!(rig.status().state, AudioState::Running);
    assert_eq!(rig.mock.running().expect("a stream").device, "mock:a");
    rig.assert_consistent();
    // 読むだけの依頼と開き直しの答えには、`outcome` は無い。
    for request in [
        Request::AudioStatus,
        Request::AudioDevices,
        Request::audio_restart(),
    ] {
        assert_eq!(rig.ask(&request).expect("answered").outcome, None);
    }
}

/// まだ始めていないあいだの設定は、覚えるだけ (流れを開かない)。検査は、する。始めたときに、その設定で開く。
#[test]
fn settings_changed_while_stopped_are_validated_kept_and_used_by_the_next_start() {
    let rig = Rig::stopped(two_devices(), Preferences::nowhere());
    assert_eq!(rig.status().state, AudioState::Stopped);
    assert_eq!(rig.status().serial, 0);
    assert_eq!(
        rig.set(rate(7)),
        Err(AudioRefusalReason::UnsupportedSampleRate)
    );
    assert_eq!(rig.status().serial, 0);

    let chosen = AudioChange {
        device: Some(DeviceChoice::Id("mock:b".to_owned())),
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(128)),
        pair: None,
        input: aoto_ipc::InputChange::default(),
    };
    let report = rig.set(chosen.clone()).expect("set");
    assert_eq!(report.status.state, AudioState::Stopped);
    assert_eq!(report.status.stream, None);
    assert_eq!(
        report.status.settings,
        chosen.applied_to(&AudioSettings::default())
    );
    assert_eq!(kinds(&report.status), [AudioEventKind::Reconfigured]);
    assert_eq!(rig.mock.opened(), 0);
    // 編集はできる。
    rig.edit(Command::SceneLaunch { scene: 3.into() });
    rig.after(10_000);
    assert_eq!(rig.mock.opened(), 0);

    rig.state.launch_audio();
    assert_eq!(
        rig.mock.running().expect("a stream"),
        OpenConfig {
            device: "mock:b".to_owned(),
            as_default: false,
            sample_rate: 96_000,
            channels: 2,
            buffer: Some(128),
        }
    );
    assert_eq!(
        rig.status().stream.expect("a stream").buffer_frames,
        Some(128)
    );
    assert!(rig
        .mock
        .pump(512)
        .expect("a stream")
        .iter()
        .any(|sample| *sample != 0.0));
    rig.assert_consistent();

    // 同じ設定をもう 1 度頼んでも、何も起きない (流れを開き直さない)。
    let before = rig.status();
    assert_eq!(rig.set(chosen).expect("same").status, before);
    assert_eq!(rig.mock.opened(), 1);
}

/// 止まっている (failed) あいだの設定も、検査して、通れば、その設定で開く。
#[test]
fn a_setting_made_while_failed_starts_the_stream_with_it() {
    let rig = Rig::playing(two_devices());
    rig.set(device_id("mock:b")).expect("fix");
    rig.mock.unplug("mock:b");
    rig.after(50);
    assert_eq!(rig.status().state, FAILED_LOST);
    rig.edit(Command::TempoSet { bpm: 88.0 });
    let report = rig
        .set(AudioChange {
            device: Some(DeviceChoice::Default),
            ..AudioChange::default()
        })
        .expect("back to the default");
    assert_eq!(report.status.state, AudioState::Running);
    assert_eq!(report.status.retry, None);
    assert_eq!(rig.mock.running().expect("a stream").device, "mock:a");
    assert_eq!(
        rig.mock
            .latest()
            .expect("a plan")
            .time()
            .tempo()
            .at(aoto_core::Beats::ZERO),
        Bpm::clamped(88.0)
    );
    rig.assert_consistent();
    // 予定していた開き直しは、もう起きない。
    let opened = rig.mock.opened();
    rig.after(60_000);
    assert_eq!(rig.mock.opened(), opened);
}

/// 続けざまに設定を替えても、流れは 1 つずつで、漏れも行き止まりもなく、最後の依頼の設定になる。
#[test]
fn rapid_reconfiguration_ends_on_the_last_request_with_one_stream_and_nothing_left_over() {
    let rig = Rig::playing(two_devices());
    let rates = [44_100u32, 48_000, 96_000];
    let mut last = AudioSettings::default();
    for round in 0..300usize {
        let change = AudioChange {
            device: Some(if round % 3 == 0 {
                DeviceChoice::Default
            } else {
                DeviceChoice::Id(["mock:a", "mock:b"][round % 2].to_owned())
            }),
            sample_rate: Some(RateChoice::Hz(rates[round % rates.len()])),
            buffer: Some(BufferChoice::Frames(64 << (round % 5))),
            pair: None,
            input: aoto_ipc::InputChange::default(),
        };
        last = change.applied_to(&last);
        let report = rig.set(change).expect("set");
        assert_eq!(report.status.settings, last);
        assert_eq!(report.status.state, AudioState::Running);
        if round % 7 == 0 {
            rig.edit(Command::TempoSet {
                bpm: 100.0 + (round % 50) as f64,
            });
            rig.mock.pump(256);
        }
        if round % 11 == 0 {
            rig.after(1);
        }
    }
    let config = rig.mock.running().expect("a stream");
    assert_eq!(
        (config.device.as_str(), config.sample_rate, config.buffer),
        ("mock:b", 96_000, Some(1_024))
    );
    // 開いた流れは、最後の 1 つを除いて、どれも 1 度ずつ、制御側のスレッドで捨てた。
    let closed = rig.mock.closed();
    let me = std::thread::current().id();
    assert_eq!(rig.mock.opened(), 301);
    assert_eq!(
        closed,
        (1..=300).map(|number| (number, me)).collect::<Vec<_>>()
    );
    rig.assert_consistent();
    assert!(rig
        .mock
        .pump(4_096)
        .expect("a stream")
        .iter()
        .any(|sample| *sample != 0.0));
}

/// 流れを替えても、再生は同じ拍から続く: 新しい流れの音は、新しいレートのエンジンを、手本のエンジンが止まった位置
/// (拍。tick に満たない端数まで) に置いて鳴らしたものと、1 ビットも違わない。途中でテンポを変えていても
/// (フレームからは、拍が求まらない)。手本の位置は、制御側とは別に、手本のエンジンから読む。
#[test]
fn reconfiguring_keeps_the_beat_even_after_a_tempo_change() {
    use aoto_engine::{Engine, Play};

    let rig = Rig::playing(vec![device("mock:a")]);
    // 48 kHz で鳴らし、途中でテンポを変えて、さらに鳴らす。同じことを、手本のエンジンにもさせる。
    let mut reference = Engine::playing(48_000, Play::Song);
    let mut sound = |frames: usize| {
        let heard = rig.mock.pump(frames).expect("a stream");
        let mut expected = vec![0.0f32; frames * 2];
        reference.render(&rig.plan_at(48_000), &mut expected);
        assert_eq!(heard, expected);
    };
    sound(30_000);
    rig.edit(Command::TempoSet { bpm: 97.0 });
    sound(41_234);
    let from = reference.resume_point().expect("a plan was applied");
    let stopped = from.position;
    assert_eq!(rig.heard_ticks(), stopped.beats().ticks());

    for to in [96_000u32, 44_100] {
        rig.set(rate(to)).expect("set");
        let frame = reference.position().get() * u64::from(to) / 48_000;
        let mut expected_engine = Engine::playing(to, Play::Song);
        expected_engine.resume(&Resume {
            frame: SampleFrame::new(frame),
            ..from
        });
        let mut expected = vec![0.0f32; 2_000 * 2];
        expected_engine.render(&rig.plan_at(to), &mut expected);
        // 流れを替えた直後 (1 フレームも鳴らしていない) に、もう 1 度替えても、同じ拍から。
        if to == 96_000 {
            assert_eq!(rig.mock.pump(0).expect("a stream"), [0.0f32; 0]);
            assert_eq!(rig.heard_ticks(), stopped.beats().ticks());
        } else {
            let heard = rig.mock.pump(2_000).expect("a stream");
            assert!(heard.iter().any(|sample| *sample != 0.0));
            assert_eq!(heard, expected);
        }
    }
    rig.assert_consistent();
}

/// 入力だけの設定変更は、出力に触らない: 失われた出力を開き直しもしないし、動いている流れを止めもしない。設定は残る。
#[test]
fn changing_only_the_input_leaves_a_lost_or_running_output_as_it_is() {
    let offset = |frames| AudioChange {
        input: aoto_ipc::InputChange {
            offset_frames: Some(frames),
            ..aoto_ipc::InputChange::default()
        },
        ..AudioChange::default()
    };
    let rig = Rig::stopped(two_devices(), Preferences::nowhere());
    rig.state.launch_audio();
    for (lost, frames) in [(false, 480), (true, -480)] {
        if lost {
            rig.mock.set_channels("mock:a", 3);
            rig.after(0);
            rig.mock.unplug("mock:a");
            rig.after(0);
        }
        let before = rig.status();
        assert_eq!(before.state == AudioState::Running, !lost, "{before:?}");
        let opened = rig.mock.opened();
        let report = rig.set(offset(frames)).expect("set");
        assert_eq!(report.outcome, Some(AudioOutcome::Applied));
        assert_eq!(report.status.settings.input.offset_frames, frames);
        assert_eq!(report.status.state, before.state);
        assert_eq!(report.status.stream, before.stream);
        assert_eq!(rig.mock.opened(), opened);
        rig.assert_consistent();
    }
}
