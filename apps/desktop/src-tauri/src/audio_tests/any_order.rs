//! どんな順でも。

use super::*;

/// 起きること 1 つ。
#[derive(Debug, Clone)]
enum Step {
    Launch,
    Set(AudioChange),
    Restart,
    Unplug(&'static str),
    Plug(&'static str),
    DefaultChange(&'static str),
    RateChange(&'static str, u32),
    ChannelsChange(&'static str, u16),
    Edit(u32),
    FailOpens(usize),
    Xrun,
    Pump(usize),
    Wait(u64),
}

fn step() -> impl Strategy<Value = Step> {
    let id = || prop::sample::select(vec!["mock:a", "mock:b", "mock:c"]);
    let hz = || prop::sample::select(vec![44_100u32, 48_000, 96_000, 22_050]);
    prop_oneof![
        1 => Just(Step::Launch),
        6 => aoto_ipc::strategies::audio_change().prop_map(Step::Set),
        2 => Just(Step::Restart),
        3 => id().prop_map(Step::Unplug),
        3 => id().prop_map(Step::Plug),
        2 => id().prop_map(Step::DefaultChange),
        2 => (id(), hz()).prop_map(|(id, hz)| Step::RateChange(id, hz)),
        3 => (id(), prop::sample::select(vec![1u16, 2, 3, 4, 6]))
            .prop_map(|(id, channels)| Step::ChannelsChange(id, channels)),
        4 => (60u32..200).prop_map(Step::Edit),
        1 => (0usize..3).prop_map(Step::FailOpens),
        1 => Just(Step::Xrun),
        3 => (0usize..6_000).prop_map(Step::Pump),
        6 => prop::sample::select(vec![0u64, 1, 50, 249, 250, 1_000, 4_000, 6_000]).prop_map(Step::Wait),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 設定・切断・既定の変更・外からのレートとチャンネル数の変更・開き直し・編集・起動を、どんな順で混ぜても:
    /// 流れは 1 つまで、状態はデバイスの層と食い違わず、動いている流れは、いまの文書を鳴らす。
    /// 断った依頼は、状態も設定も変えない。設定は、通った依頼のとおり。編集は、いつでも通る。
    #[test]
    fn any_sequence_of_events_keeps_one_stream_a_consistent_state_and_the_current_document(
        steps in prop::collection::vec(step(), 0..60),
    ) {
        let rig = Rig::stopped(two_devices(), Preferences::nowhere());
        let mut settings = AudioSettings::default();
        let mut launched = false;
        let mut serial = 0;
        for step in steps {
            let document = rig.state.app().document().clone();
            match &step {
                Step::Launch => {
                    rig.state.launch_audio();
                    launched = true;
                }
                Step::Set(change) => {
                    let before = rig.status();
                    let opened = rig.mock.opened();
                    let request = Request::audio_set(change.clone());
                    // 断った依頼は、何も変えない (状態も、番号も、開き直しの予定も)。
                    let answered = rig.ask(&request);
                    if answered.is_err() {
                        prop_assert_eq!(&rig.status(), &before, "{:?}", request);
                    }
                    let report = answered.unwrap_or_else(|_| AudioReport {
                        midi: None,
                        outcome: None,
                        audible: None,
                        status: before.clone(),
                        devices: None,
                        inputs: None,
                        meters: None,
                    });
                    prop_assert_eq!(&report.status, &rig.status());
                    if report.outcome.is_none() {
                        // (断られた。上で確かめてある。)
                    } else if report.outcome == Some(AudioOutcome::Applied) {
                        settings = change.applied_to(&settings);
                        let output_changed = AudioSettings {
                            input: before.settings.input.clone(),
                            ..report.status.settings.clone()
                        } != before.settings;
                        if !output_changed {
                            // 出力の設定が同じなら、出力に触らない: 動いていても、失われていても、そのまま。
                            prop_assert_eq!(&report.status.state, &before.state);
                            prop_assert_eq!(&report.status.stream, &before.stream);
                            prop_assert_eq!(rig.mock.opened(), opened);
                        } else if launched {
                            // 起動していて、出力の設定が変わったなら、その設定で動いている。
                            prop_assert_eq!(report.status.state, AudioState::Running);
                        }
                    } else {
                        // 受け付けたのに開けなかった: 動いていた流れを 1 度止めたときだけ。設定は変えない。
                        prop_assert_eq!(report.outcome, Some(AudioOutcome::Reverted));
                        prop_assert!(before.stream.is_some(), "{:?}", request);
                        prop_assert!(report.status.serial > before.serial);
                    }
                }
                Step::Restart => {
                    let report = rig.ask(&Request::audio_restart()).expect("restart");
                    prop_assert_eq!(&report.status, &rig.status());
                    launched = true;
                }
                Step::Unplug(id) => rig.mock.unplug(id),
                Step::Plug(id) => {
                    if !rig.mock.listed().iter().any(|device| device.id == *id) {
                        let alone = rig.mock.listed().is_empty();
                        rig.mock.plug(AudioDevice { is_default: alone, ..device(id) });
                    }
                }
                Step::DefaultChange(id) => rig.mock.set_default(id),
                Step::RateChange(id, hz) => rig.mock.set_rate(id, *hz),
                Step::ChannelsChange(id, channels) => rig.mock.set_channels(id, *channels),
                Step::Edit(bpm) => rig.edit(Command::TempoSet { bpm: f64::from(*bpm) }),
                Step::FailOpens(count) => rig.mock.fail_opens(*count),
                Step::Xrun => rig.mock.xrun(),
                Step::Pump(frames) => {
                    if let (Some(heard), Some(stream)) = (rig.mock.pump(*frames), rig.status().stream) {
                        let strayed = stray(&heard, stream.channels, stream.pair);
                        prop_assert_eq!(strayed, None);
                    }
                }
                Step::Wait(milliseconds) => rig.after(*milliseconds),
            }
            let status = rig.status();
            prop_assert_eq!(&status.settings, &settings, "{:?}", step);
            prop_assert!(status.serial >= serial, "{:?}", step);
            serial = status.serial;
            if !launched {
                prop_assert_eq!(status.state, AudioState::Stopped, "{:?}", step);
                prop_assert_eq!(rig.mock.opened(), 0);
            }
            // 音声のことで、文書は変わらない。
            if !matches!(step, Step::Edit(_)) {
                let now = rig.state.app().document().clone();
                prop_assert_eq!(&now, &document, "{:?}", step);
            }
            // 知らせを読む前 (抜いた直後など) は、状態がまだ追いついていない。刻みのあとで確かめる。
            rig.after(0);
            rig.assert_consistent();
        }
        // 最後に、デバイスをつなぎ直して開き直せば、必ず鳴る: いまの文書が、開いたレートで。
        rig.mock.fail_opens(0);
        if !rig.mock.listed().iter().any(|device| device.is_default) {
            for id in ["mock:a", "mock:b", "mock:c"] {
                rig.mock.unplug(id);
            }
            rig.mock.plug(AudioDevice { is_default: true, ..device("mock:a") });
        }
        if let DeviceChoice::Id(id) = &settings.device {
            if !rig.mock.listed().iter().any(|device| device.id == *id) {
                rig.mock.plug(device(id));
            }
        }
        let report = rig.ask(&Request::audio_restart()).expect("restart");
        prop_assert_eq!(report.status.state, AudioState::Running);
        prop_assert_eq!(&report.status.settings, &settings);
        rig.assert_consistent();
    }
}
