//! 立て直しと、開き直しの勘定 (レビュー #90)。

use super::*;

/// 再生中にデバイスが抜かれた: `failed(device_lost)` → いまの既定の出力へ移る → `running`。
/// いまの文書の計画が、移った先のレートで作り直されて届き、最初のコールバックから鳴る。流れは、いつも 1 つまで。
/// 前の流れは、ちょうど 1 度、制御側のスレッドで捨てられる (コールバックの中身と、受け渡しの受け口ごと)。
#[test]
fn a_device_unplugged_while_playing_fails_over_to_the_default_and_plays_the_document_at_its_rate() {
    let rig = Rig::playing(two_devices());
    assert_eq!(rig.status().state, AudioState::Running);
    assert_eq!(kinds(&rig.status()), [AudioEventKind::Started]);
    // コールバックは、別のスレッド (音声デバイスのスレッドの代わり) から来る。
    let heard = std::thread::scope(|scope| {
        scope
            .spawn(|| rig.mock.pump(3_000).expect("a stream"))
            .join()
            .expect("pump")
    });
    assert!(heard.iter().any(|sample| *sample != 0.0));
    rig.told();

    rig.mock.unplug("mock:a");
    // 刻みが来るまで、状態は変わらない (コールバックからは、数えるだけ)。
    assert_eq!(rig.status().state, AudioState::Running);
    rig.after(50);

    let told = rig.told();
    let passed: Vec<AudioState> = told.iter().map(|told| told.state).collect();
    assert_eq!(passed, [FAILED_LOST, AudioState::Running]);
    assert_eq!(
        told.iter()
            .map(|status| status.stream.is_some())
            .collect::<Vec<_>>(),
        [false, true]
    );
    assert!(told.windows(2).all(|pair| pair[0].serial < pair[1].serial));
    let status = rig.status();
    assert_eq!(told.last(), Some(&status));
    assert_eq!(
        kinds(&status),
        [
            AudioEventKind::Started,
            AudioEventKind::DeviceLost,
            AudioEventKind::Recovered
        ]
    );
    let stream = status.stream.clone().expect("a stream");
    assert_eq!(
        (
            stream.device.as_str(),
            stream.sample_rate,
            stream.follows_default
        ),
        ("mock:b", 44_100, true)
    );
    assert_eq!(status.retry, None);
    // 設定は変わらない (既定についていく、のまま)。
    assert_eq!(status.settings, AudioSettings::default());

    // 計画は、新しいレートで作り直されている。最初のコールバックから鳴る。
    assert_eq!(rig.mock.latest().expect("a plan"), rig.plan_at(44_100));
    assert!(rig
        .mock
        .pump(2_000)
        .expect("a stream")
        .iter()
        .any(|sample| *sample != 0.0));
    // 流れは 1 つずつ: 2 つめを開く前に、1 つめを、このスレッド (制御側) で捨てている。
    assert_eq!(rig.mock.opened(), 2);
    assert_eq!(rig.mock.closed(), [(1, std::thread::current().id())]);
    rig.assert_consistent();

    // そのあとの編集も、新しい流れに届く。
    rig.edit(Command::TempoSet { bpm: 99.0 });
    assert_eq!(
        rig.mock
            .latest()
            .expect("a plan")
            .time()
            .tempo()
            .at(aoto_core::Beats::ZERO),
        Bpm::clamped(99.0)
    );
    rig.assert_consistent();
}

/// 出力が 1 つもなくなった: `failed(no_device)` のまま、間隔を倍々にして開き直し、戻ってきたら鳴る。
/// 止まっているあいだも編集でき、立て直せたときに鳴るのは、そのときの文書。
#[test]
fn with_no_output_left_it_stays_failed_edits_still_work_and_the_next_start_plays_the_current_document(
) {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.unplug("mock:a");
    rig.after(50);
    let status = rig.status();
    assert_eq!(
        status.state,
        AudioState::Failed {
            reason: AudioFailure::NoDevice
        }
    );
    assert_eq!(status.stream, None);
    assert_eq!(
        status.retry.map(|retry| (retry.attempt, retry.attempts)),
        Some((2, MAX_ATTEMPTS))
    );
    assert_eq!(
        kinds(&status),
        [
            AudioEventKind::Started,
            AudioEventKind::DeviceLost,
            AudioEventKind::OpenFailed
        ]
    );
    rig.assert_consistent();
    assert_eq!(rig.mock.pump(64), None);

    // 止まっているあいだの編集は通り、計画は作られない (渡す先がない)。
    rig.edit(Command::TempoSet { bpm: 77.0 });
    rig.edit(Command::TrackStop { track: 1.into() });
    rig.assert_consistent();

    // 249 ms では、まだ開き直さない。250 ms で 1 度。
    let listings = rig.mock.listings();
    rig.after(249);
    assert_eq!(rig.mock.listings(), listings);
    rig.mock.plug(AudioDevice {
        is_default: true,
        sample_rate: 96_000,
        ..device("mock:c")
    });
    rig.after(1);
    assert_eq!(rig.mock.listings(), listings + 1);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    assert_eq!(status.retry, None);
    assert_eq!(kinds(&status).last(), Some(&AudioEventKind::Recovered));
    // 鳴るのは、止まっているあいだに編集した、いまの文書。
    let plan = rig.mock.latest().expect("a plan");
    assert_eq!(plan, rig.plan_at(96_000));
    assert_eq!(
        plan.time().tempo().at(aoto_core::Beats::ZERO),
        Bpm::clamped(77.0)
    );
    rig.assert_consistent();
}

/// デバイスを固定してあれば、いなくなっても、ほかのデバイスへは移らない。同じデバイスを、間隔を倍々にして待ち、
/// 回数を使い切ったら、やめる (刻みが来ても、もう調べない)。`audio_restart` で、また試す。
#[test]
fn a_fixed_device_that_is_lost_is_retried_with_backoff_a_bounded_number_of_times_and_never_replaced(
) {
    let rig = Rig::playing(two_devices());
    rig.set(device_id("mock:b")).expect("fix");
    assert_eq!(rig.mock.running().expect("a stream").device, "mock:b");
    rig.told();

    rig.mock.unplug("mock:b");
    rig.after(50);
    // 1 度めは、すぐ (この刻みの中で)。既定の出力 (mock:a) は生きているが、そちらへは移らない。
    assert_eq!(rig.status().state, FAILED_LOST);
    assert_eq!(rig.mock.running(), None);
    let mut listings = rig.mock.listings();
    // 2 度めから: 250, 500, 1000, 2000, 4000 ms 待って 1 度ずつ。待っているあいだの刻みでは、調べない。
    for (attempt, wait) in [(2u32, 250u64), (3, 500), (4, 1_000), (5, 2_000), (6, 4_000)] {
        let retry = rig.status().retry.expect("a retry is scheduled");
        assert_eq!((retry.attempt, retry.attempts), (attempt, MAX_ATTEMPTS));
        for _ in 0..3 {
            rig.after(0);
        }
        rig.after(wait - 1);
        assert_eq!(
            rig.mock.listings(),
            listings,
            "{attempt} 度めを、早くやった"
        );
        rig.after(1);
        listings += 1;
        assert_eq!(
            rig.mock.listings(),
            listings,
            "{attempt} 度めを、やらなかった"
        );
        assert_eq!(rig.status().state, FAILED_LOST);
    }
    // 使い切った。もう予定はなく、いくら待っても調べない。
    let status = rig.status();
    assert_eq!(status.retry, None);
    assert_eq!(
        kinds(&status)[kinds(&status).len() - 2..],
        [AudioEventKind::DeviceLost, AudioEventKind::GaveUp]
    );
    for _ in 0..100 {
        rig.after(10_000);
    }
    assert_eq!(rig.mock.listings(), listings);
    assert_eq!(
        rig.mock.attempts().len(),
        2,
        "開こうとしたのは、起動と固定の 2 度だけ"
    );
    assert_eq!(rig.status(), status, "何も起きていないのに、状態が変わった");
    rig.assert_consistent();

    // デバイスが戻っても、ひとりでには開かない。開き直しを頼めば、開く。
    rig.mock.plug(device("mock:b"));
    rig.after(10_000);
    assert_eq!(rig.status().state, FAILED_LOST);
    let report = rig.ask(&Request::audio_restart()).expect("restart");
    assert_eq!(report.status.state, AudioState::Running);
    assert_eq!(rig.mock.running().expect("a stream").device, "mock:b");
    assert_eq!(
        kinds(&report.status).last(),
        Some(&AudioEventKind::Restarted)
    );
    rig.assert_consistent();
}

/// 待っているあいだに固定したデバイスが戻ってくれば、次の開き直しで鳴る。
#[test]
fn a_fixed_device_that_comes_back_in_time_is_reopened() {
    let rig = Rig::playing(two_devices());
    rig.set(device_id("mock:b")).expect("fix");
    rig.mock.unplug("mock:b");
    rig.after(50);
    rig.after(250);
    assert_eq!(rig.status().state, FAILED_LOST);
    rig.mock.plug(device("mock:b"));
    rig.after(499);
    assert_eq!(rig.status().state, FAILED_LOST);
    rig.after(1);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    assert_eq!(status.stream.expect("a stream").device, "mock:b");
    assert_eq!(status.retry, None);
    rig.assert_consistent();
}

/// 既定についていく設定なら、システムの既定の出力が替わったら、そちらへ移る。固定していれば、何も起きない。
#[test]
fn a_new_system_default_is_followed_only_when_the_preference_says_so() {
    let rig = Rig::playing(two_devices());
    rig.told();
    rig.mock.set_default("mock:b");
    rig.after(50);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    let stream = status.stream.clone().expect("a stream");
    assert_eq!(
        (stream.device.as_str(), stream.sample_rate),
        ("mock:b", 44_100)
    );
    assert_eq!(
        kinds(&status)[1..],
        [AudioEventKind::DefaultChanged, AudioEventKind::Recovered]
    );
    let passed: Vec<AudioState> = rig.told().iter().map(|told| told.state).collect();
    assert_eq!(
        passed,
        [
            AudioState::Failed {
                reason: AudioFailure::Invalidated
            },
            AudioState::Running
        ]
    );
    assert_eq!(rig.mock.latest().expect("a plan"), rig.plan_at(44_100));
    rig.assert_consistent();

    // 固定する。既定が替わっても、流れはそのまま。
    rig.set(device_id("mock:b")).expect("fix");
    let opened = rig.mock.opened();
    let before = rig.status();
    rig.mock.set_default("mock:a");
    rig.after(50);
    assert_eq!(rig.mock.opened(), opened);
    assert_eq!(rig.status(), before);
    rig.assert_consistent();
}

/// デバイスのレートが外から変えられたら、新しいレートで開き直す。選んであるレートへ、勝手に戻さない
/// (設定は変えない。開き直しを頼まれたら、選んであるレートで開く)。
#[test]
fn a_rate_changed_from_outside_is_followed_and_the_chosen_rate_is_not_forced_back() {
    let rig = Rig::playing(two_devices());
    rig.set(rate(96_000)).expect("96 kHz");
    assert_eq!(rig.mock.running().expect("a stream").sample_rate, 96_000);

    rig.mock.set_rate("mock:a", 44_100);
    rig.after(50);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    assert_eq!(status.stream.clone().expect("a stream").sample_rate, 44_100);
    assert_eq!(status.settings.sample_rate, RateChoice::Hz(96_000));
    let kinds = kinds(&status);
    assert_eq!(
        kinds[kinds.len() - 2..],
        [AudioEventKind::RateChanged, AudioEventKind::Recovered]
    );
    assert_eq!(rig.mock.latest().expect("a plan"), rig.plan_at(44_100));
    rig.assert_consistent();

    // そのあとでデバイスが抜き差しされても、選んであるレートへは戻さない (デバイスのいまのレートで開く)。
    rig.mock.set_rate("mock:a", 48_000);
    rig.after(STABLE_MS);
    assert_eq!(rig.mock.running().expect("a stream").sample_rate, 48_000);

    // 開き直しを頼めば、選んであるレート。
    let report = rig.ask(&Request::audio_restart()).expect("restart");
    assert_eq!(report.status.stream.expect("a stream").sample_rate, 96_000);
    rig.assert_consistent();
}

/// 移った先のデバイスが、選んであるレート・バッファを受け付けなければ、デバイスの既定で開いて、そう知らせる。
/// 設定は変えない。
#[test]
fn settings_the_new_device_does_not_take_fall_back_to_its_defaults_without_changing_the_preference()
{
    let narrow = AudioDevice {
        sample_rate: 44_100,
        sample_rates: vec![44_100],
        buffer_frames: None,
        ..device("mock:narrow")
    };
    let rig = Rig::playing(vec![device("mock:a"), narrow]);
    let chosen = AudioChange {
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(128)),
        ..AudioChange::default()
    };
    let settings = rig.set(chosen).expect("set").status.settings;
    rig.mock.unplug("mock:a");
    rig.after(50);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    let config = rig.mock.running().expect("a stream");
    assert_eq!((config.sample_rate, config.buffer), (44_100, None));
    assert_eq!(status.settings, settings);
    let kinds = kinds(&status);
    assert_eq!(
        kinds[kinds.len() - 3..],
        [
            AudioEventKind::DeviceLost,
            AudioEventKind::Recovered,
            AudioEventKind::SettingUnavailable
        ]
    );
    rig.assert_consistent();
}

/// 開いては、すぐ無効になる流れ (知らせが止まらない) でも、開き直しは回数を使い切って止まる。
/// 流れがしばらく動き続ければ、数え直す。
#[test]
fn a_stream_that_keeps_failing_right_after_it_opens_stops_being_reopened() {
    let rig = Rig::playing(two_devices());
    let flip = |round: u32| {
        rig.mock.set_rate(
            "mock:a",
            if round.is_multiple_of(2) {
                44_100
            } else {
                96_000
            },
        );
    };
    let mut reopened = 0;
    for round in 0..200 {
        flip(round);
        let before = rig.mock.opened();
        rig.after(4_000);
        reopened += rig.mock.opened() - before;
        if rig.status().retry.is_none() && rig.status().state != AudioState::Running {
            break;
        }
    }
    assert_eq!(reopened, MAX_ATTEMPTS as usize);
    let status = rig.status();
    assert_eq!(
        status.state,
        AudioState::Failed {
            reason: AudioFailure::Invalidated
        }
    );
    assert_eq!(kinds(&status).last(), Some(&AudioEventKind::GaveUp));
    rig.assert_consistent();

    // 開き直して、しばらく動き続ければ、次の知らせには、またすぐ応じる。
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.after(STABLE_MS);
    flip(0);
    flip(1);
    rig.after(50);
    assert_eq!(rig.status().state, AudioState::Running);
    assert_eq!(rig.status().retry, None);
    rig.assert_consistent();
}

/// 処理が間に合わなかった回数は、刻みで数えられて、画面に届く。流れは、そのまま。
#[test]
fn xruns_are_counted_and_reported_without_touching_the_stream() {
    let rig = Rig::playing(two_devices());
    rig.told();
    for _ in 0..3 {
        rig.mock.xrun();
    }
    assert_eq!(rig.status().xruns, 0);
    rig.after(50);
    assert_eq!(rig.status().xruns, 3);
    let told = rig.told();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].xruns, 3);
    rig.after(50);
    assert_eq!(rig.told(), []);
    assert_eq!(rig.mock.opened(), 1);
    // 流れを替えても、数は続く。
    rig.mock.xrun();
    rig.set(rate(96_000)).expect("96 kHz");
    assert_eq!(rig.status().xruns, 4);
    rig.assert_consistent();
}

/// 固定した `mock:b` を抜いて、開き直しを `attempts` 度やり終えた (どれも失敗した) 状態にする。
fn lost_fixed_device(attempts: u32) -> Rig {
    let rig = Rig::playing(two_devices());
    rig.set(device_id("mock:b")).expect("fix");
    rig.mock.unplug("mock:b");
    rig.after(50);
    for attempt in 2..=attempts {
        rig.after(delay_before(attempt).expect("a delay"));
    }
    rig
}

/// 開き直しを使い切ったあとでも、設定を変えて開けたら、回数は数え直す: 次の知らせには、またすぐ応じる。
#[test]
fn a_setting_that_opens_after_giving_up_starts_the_retry_count_afresh() {
    let rig = lost_fixed_device(MAX_ATTEMPTS);
    assert_eq!(kinds(&rig.status()).last(), Some(&AudioEventKind::GaveUp));

    rig.set(device_id("mock:a")).expect("fix mock:a");
    assert_eq!(rig.status().state, AudioState::Running);
    rig.after(50);
    rig.mock.set_rate("mock:a", 44_100);
    rig.after(50);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running, "{:?}", kinds(&status));
    assert_eq!(status.stream.expect("a stream").sample_rate, 44_100);
    rig.assert_consistent();
}

/// 開き直しを待っているあいだに、通らなかった設定の依頼は、何も変えない: 状態も、状態の番号も、開き直しの予定も。
/// (止めた流れが無いので、元に戻すものも無い。)
#[test]
fn a_setting_that_does_not_open_while_a_retry_is_pending_changes_nothing_at_all() {
    let rig = lost_fixed_device(2);
    let before = rig.status();
    assert_eq!(before.state, FAILED_LOST);
    assert_eq!(before.retry.map(|retry| retry.attempt), Some(3));
    rig.told();

    rig.mock.fail_opens(1);
    assert_eq!(
        rig.set(device_id("mock:a")),
        Err(AudioRefusalReason::OpenFailed)
    );
    assert_eq!(rig.status(), before);
    assert_eq!(rig.told(), []);
    // 予定していた 3 度めは、予定どおり (500 ms 後) に来る。
    let listings = rig.mock.listings();
    rig.after(delay_before(3).expect("a delay") - 1);
    assert_eq!(rig.mock.listings(), listings);
    rig.after(1);
    assert_eq!(rig.mock.listings(), listings + 1);
    assert_eq!(rig.status().retry.map(|retry| retry.attempt), Some(4));
    rig.assert_consistent();
}
