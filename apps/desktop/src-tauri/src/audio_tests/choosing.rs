//! 設定とデバイスから、開く流れを決める関数 (デバイスなし)。

use super::*;

#[test]
fn resolving_picks_the_device_and_refuses_what_it_does_not_take() {
    let devices = Mock::with(two_devices()).listed();
    let settings = |device: DeviceChoice, sample_rate, buffer| AudioSettings {
        device,
        sample_rate,
        buffer,
        ..AudioSettings::default()
    };
    let id = |id: &str| DeviceChoice::Id(id.to_owned());
    // 既定についていく: 既定のデバイスの、いまのレートと既定のバッファ。
    let resolved = resolve(&AudioSettings::default(), &devices, Fit::Exact).expect("default");
    assert_eq!(
        resolved.config,
        OpenConfig {
            device: "mock:a".to_owned(),
            as_default: true,
            sample_rate: 48_000,
            channels: 2,
            buffer: None,
        }
    );
    assert_eq!(
        (resolved.name.as_str(), resolved.fell_back),
        ("MOCK:A", false)
    );
    // 固定: そのデバイスの、選んだレートとバッファ。
    let chosen = settings(
        id("mock:b"),
        RateChoice::Hz(96_000),
        BufferChoice::Frames(64),
    );
    let resolved = resolve(&chosen, &devices, Fit::Exact).expect("fixed");
    assert_eq!(
        resolved.config,
        OpenConfig {
            device: "mock:b".to_owned(),
            as_default: false,
            sample_rate: 96_000,
            channels: 2,
            buffer: Some(64),
        }
    );
    // 固定して、レートを任せる: そのデバイスのいまのレート。
    let resolved = resolve(
        &settings(id("mock:b"), RateChoice::Default, BufferChoice::Default),
        &devices,
        Fit::Exact,
    );
    assert_eq!(resolved.expect("fixed").config.sample_rate, 44_100);

    // 受け付けないものは、種類つきで断る。立て直しのときは、デバイスの既定にして開く (デバイスは替えない)。
    let cases = [
        (
            settings(id("mock:gone"), RateChoice::Default, BufferChoice::Default),
            AudioRefusalReason::UnknownDevice,
            None,
        ),
        (
            settings(
                id("mock:b"),
                RateChoice::Hz(22_050),
                BufferChoice::Frames(256),
            ),
            AudioRefusalReason::UnsupportedSampleRate,
            Some((44_100, Some(256))),
        ),
        (
            settings(
                id("mock:b"),
                RateChoice::Hz(48_000),
                BufferChoice::Frames(63),
            ),
            AudioRefusalReason::UnsupportedBuffer,
            Some((48_000, None)),
        ),
        (
            settings(
                DeviceChoice::Default,
                RateChoice::Default,
                BufferChoice::Frames(2049),
            ),
            AudioRefusalReason::UnsupportedBuffer,
            Some((48_000, None)),
        ),
    ];
    for (settings, reason, best_effort) in cases {
        let refused = resolve(&settings, &devices, Fit::Exact).expect_err("refused");
        assert_eq!(refused.reason, reason, "{settings:?}");
        assert_ne!(refused.message, "");
        let lenient = resolve(&settings, &devices, Fit::BestEffort);
        match best_effort {
            None => assert_eq!(lenient.expect_err("no device").reason, reason),
            Some((sample_rate, buffer)) => {
                let resolved = lenient.expect("best effort");
                assert!(resolved.fell_back);
                assert_eq!(
                    (resolved.config.sample_rate, resolved.config.buffer),
                    (sample_rate, buffer)
                );
            }
        }
    }
    // 範囲を言わないデバイスは、既定の大きさだけ。
    let silent = vec![AudioDevice {
        is_default: true,
        buffer_frames: None,
        ..device("mock:c")
    }];
    let sized = settings(
        DeviceChoice::Default,
        RateChoice::Default,
        BufferChoice::Frames(256),
    );
    assert_eq!(
        resolve(&sized, &silent, Fit::Exact)
            .expect_err("refused")
            .reason,
        AudioRefusalReason::UnsupportedBuffer
    );
    // 出力がない・既定がない。
    for devices in [Vec::new(), vec![device("mock:not-default")]] {
        for fit in [Fit::Exact, Fit::BestEffort] {
            let refused = resolve(&AudioSettings::default(), &devices, fit).expect_err("none");
            assert_eq!(refused.reason, AudioRefusalReason::NoDevice);
        }
    }
}

#[test]
fn retries_wait_longer_each_time_and_stop() {
    let delays: Vec<Option<u64>> = (0..=MAX_ATTEMPTS + 2).map(delay_before).collect();
    assert_eq!(
        delays,
        [
            None,
            Some(0),
            Some(250),
            Some(500),
            Some(1_000),
            Some(2_000),
            Some(4_000),
            None,
            None
        ]
    );
    assert_eq!(delay_before(u32::MAX), None);
}

#[test]
fn the_position_is_carried_over_as_the_beat_itself() {
    use aoto_core::{BeatPosition, Beats};
    // 拍は、端数まで、そのまま。フレーム (再生を始めてからの時間) は、レートの比で直す。
    let position = BeatPosition::new(Beats::from_ticks(9_677_203), 0x3333_3333_3333_3333);
    let stopped = Resume {
        frame: SampleFrame::new(24_001),
        position,
        counted: Some(position),
        document: Generation::FIRST.next(),
        applied: Applied {
            playing: true,
            starts: 3,
            seeks: 2,
            stops: 1,
        },
        launches: Launches::default(),
    };
    for (to, frame) in [(48_000, 24_001), (44_100, 22_050), (96_000, 48_002)] {
        let frame = SampleFrame::new(frame);
        assert_eq!(
            carry_over(&stopped, 48_000, to),
            Resume { frame, ..stopped }
        );
    }
}

#[test]
fn ranges_of_rates_become_a_list_to_choose_from() {
    assert_eq!(
        selectable_rates(&[(44_100, 44_100), (48_000, 48_000)], 48_000),
        [44_100, 48_000]
    );
    // 範囲は、端と、その中の標準的なレートと、いまのレート。
    assert_eq!(
        selectable_rates(&[(40_000, 100_000)], 50_000),
        [40_000, 44_100, 48_000, 50_000, 88_200, 96_000, 100_000]
    );
    // エンジンが扱えないレート (8 kHz 未満、768 kHz 超) は入れない。
    assert_eq!(selectable_rates(&[(4_000, 9_000)], 4_000), [8_000, 9_000]);
    assert_eq!(
        selectable_rates(&[(1_000_000, 2_000_000)], 1_000_000),
        [0u32; 0]
    );
    assert_eq!(selectable_rates(&[], 48_000), [0u32; 0]);
}
