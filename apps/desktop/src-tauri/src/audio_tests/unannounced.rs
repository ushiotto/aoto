//! デバイスの層が知らせてこないこと (レビュー #90)。

use super::*;

/// 流れを開いている最中に (見張りを始める前に) 既定の出力が替わると、替わったことは届かない。開いたあとで、
/// いまの既定を 1 度確かめて、替わっていたら、そちらへ移る。
#[test]
fn a_default_that_changes_while_the_stream_is_opening_is_followed() {
    let rig = Rig::stopped(two_devices(), Preferences::nowhere());
    rig.mock.set_default_during_the_next_open("mock:b");
    rig.state.launch_audio();
    rig.after(50);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    assert_eq!(rig.mock.running().expect("a stream").device, "mock:b");
    assert_eq!(
        kinds(&status),
        [
            AudioEventKind::Started,
            AudioEventKind::DefaultChanged,
            AudioEventKind::Recovered
        ]
    );
    rig.assert_consistent();
}

/// 何も起きていないあいだの刻みは、デバイスの一覧を調べない (動いていても、止まっていても)。
#[test]
fn idle_ticks_never_enumerate_the_devices() {
    let rig = Rig::playing(two_devices());
    let (listings, shape_reads) = (rig.mock.listings(), rig.mock.shape_reads());
    for _ in 0..500 {
        rig.after(50);
    }
    assert_eq!(rig.mock.listings(), listings);
    // 刻みごとに読むのは、動いている流れのデバイスの、いまの形だけ。
    assert_eq!(rig.mock.shape_reads(), shape_reads + 500);
    let stopped = Rig::stopped(two_devices(), Preferences::nowhere());
    for _ in 0..500 {
        stopped.after(50);
    }
    assert_eq!(stopped.mock.listings(), 0);
}

/// 開き直しを使い切ったあとでも、設定が「既定についていく」なら、既定の出力が替わったときに、もう 1 度だけ試す:
/// つなぎ直したヘッドホンは、開き直しを頼まなくても戻る。だめなら、また、替わるのを待つ (試し続けない)。
/// 待っているあいだの刻みは、デバイスの一覧を調べない。
#[test]
fn after_giving_up_a_new_default_output_is_tried_once_when_following_the_default() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.unplug("mock:a");
    rig.after(50);
    for attempt in 2..=MAX_ATTEMPTS {
        rig.after(delay_before(attempt).expect("a delay"));
    }
    let gave_up = rig.status();
    assert_eq!(
        gave_up.state,
        AudioState::Failed {
            reason: AudioFailure::NoDevice
        }
    );
    assert_eq!(kinds(&gave_up).last(), Some(&AudioEventKind::GaveUp));
    assert_eq!(gave_up.retry, None);
    // 何も替わらなければ、何もしない (一覧も調べない)。
    let listings = rig.mock.listings();
    for _ in 0..100 {
        rig.after(1_000);
    }
    assert_eq!(rig.status(), gave_up);
    assert_eq!(rig.mock.listings(), listings);

    // 既定の出力が現れたが、開かない: 1 度だけ試して、また、やめる。
    rig.mock.fail_opens(1_000);
    rig.mock.plug(AudioDevice {
        is_default: true,
        ..device("mock:phones")
    });
    rig.after(50);
    let attempts = rig.mock.attempts().len();
    let status = rig.status();
    assert_eq!(kinds(&status).last(), Some(&AudioEventKind::GaveUp));
    assert_eq!(status.retry, None);
    for _ in 0..100 {
        rig.after(1_000);
    }
    assert_eq!(rig.mock.attempts().len(), attempts, "試し続けた");
    assert_eq!(rig.mock.listings(), listings + 1);

    // 既定の出力が、また替わった (つなぎ直した): 開く。
    rig.mock.fail_opens(0);
    rig.mock.unplug("mock:phones");
    rig.after(50);
    rig.mock.plug(AudioDevice {
        is_default: true,
        ..device("mock:phones")
    });
    rig.after(50);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    assert_eq!(rig.mock.running().expect("a stream").device, "mock:phones");
    let kinds = kinds(&status);
    assert_eq!(
        kinds[kinds.len() - 2..],
        [AudioEventKind::DefaultChanged, AudioEventKind::Recovered]
    );
    rig.assert_consistent();
}

/// OS が音声デバイスを使うことを許可していないときは、そうと分かる理由で知らせる (開けなかった、とは別)。
/// 開くときに断られても、動いている流れが断られても。
#[test]
fn a_denied_permission_is_reported_as_such() {
    const DENIED: AudioState = AudioState::Failed {
        reason: AudioFailure::PermissionDenied,
    };
    let rig = Rig::stopped(two_devices(), Preferences::nowhere());
    rig.mock.fail_opens_with(1, AudioFailure::PermissionDenied);
    rig.state.launch_audio();
    let status = rig.status();
    assert_eq!(status.state, DENIED);
    assert_eq!(rig.told().last().expect("told").state, DENIED);
    // 許可されたら、次の開き直しで開く。
    rig.after(250);
    assert_eq!(rig.status().state, AudioState::Running);

    // 動いている流れが断られた。
    rig.after(STABLE_MS);
    rig.mock.fail_opens_with(1, AudioFailure::PermissionDenied);
    rig.mock.fault(Fault::PermissionDenied);
    rig.after(50);
    let status = rig.status();
    assert_eq!(status.state, DENIED);
    assert_eq!(
        kinds(&status).last(),
        Some(&AudioEventKind::PermissionDenied)
    );
    assert_eq!(status.retry.map(|retry| retry.attempt), Some(2));
    rig.assert_consistent();
}

/// 「レートが外から変えられた」のは、そのデバイスの話: ほかのデバイスへ移ったら、選んであるレートで開く。
#[test]
fn a_rate_changed_from_outside_is_remembered_only_for_the_device_it_happened_on() {
    let rig = Rig::playing(two_devices());
    rig.set(rate(96_000)).expect("96 kHz");
    rig.mock.set_rate("mock:a", 44_100);
    rig.after(50);
    assert_eq!(rig.mock.running().expect("a stream").sample_rate, 44_100);
    rig.after(STABLE_MS);
    // mock:a がいなくなって、既定は mock:b に: 選んである 96 kHz で開く (mock:b のいまのレート 44.1 kHz ではなく)。
    rig.mock.unplug("mock:a");
    rig.after(50);
    let config = rig.mock.running().expect("a stream");
    assert_eq!(
        (config.device.as_str(), config.sample_rate),
        ("mock:b", 96_000)
    );
    rig.assert_consistent();
}

/// デバイスのいまのレートが、エンジンの扱える範囲の外なら、「デバイスに任せる」でも開かない (入口で断る)。
/// 開いてしまうと、エンジンは端のレートで鳴らし、デバイスは別のレートで出す。
#[test]
fn a_device_whose_own_rate_the_engine_cannot_render_is_refused_at_the_entry() {
    for hz in [
        aoto_core::MIN_SAMPLE_RATE_HZ - 1,
        aoto_core::MAX_SAMPLE_RATE_HZ + 1,
    ] {
        let odd = AudioDevice {
            sample_rate: hz,
            ..device("mock:odd")
        };
        let devices = Mock::with(vec![odd.clone()]).listed();
        for fit in [Fit::Exact, Fit::BestEffort] {
            let refused = resolve(&AudioSettings::default(), &devices, fit).expect_err("refused");
            assert_eq!(refused.reason, AudioRefusalReason::UnsupportedSampleRate);
        }
        // レートを選べば、開ける。
        let chosen = AudioSettings {
            sample_rate: RateChoice::Hz(48_000),
            ..AudioSettings::default()
        };
        assert_eq!(
            resolve(&chosen, &devices, Fit::Exact)
                .expect("48 kHz")
                .config
                .sample_rate,
            48_000
        );
        // 起動しても、開かない。
        let rig = Rig::stopped(vec![odd], Preferences::nowhere());
        rig.state.launch_audio();
        assert_eq!(
            rig.status().state,
            AudioState::Failed {
                reason: AudioFailure::Unsupported
            }
        );
        assert_eq!(rig.mock.opened(), 0);
    }
}
