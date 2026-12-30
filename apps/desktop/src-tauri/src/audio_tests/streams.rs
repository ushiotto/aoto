//! 流れを止める・つなぐ (レビュー #90)。

use super::*;

/// `pumped` のうち、`number` 番めに開いた流れが、0 でない音を書いたか。
fn sounded(pumped: &[(usize, Vec<f32>)], number: usize) -> bool {
    pumped
        .iter()
        .any(|(stream, data)| *stream == number && data.iter().any(|sample| *sample != 0.0))
}

/// デバイスの層が、取っ手を捨てられたあとも、前の流れのコールバックを呼び続ける (cpal で、既定の出力を見張るスレッドが
/// 最後の参照を持っているあいだ)。それでも:
///
/// - 次の流れを開くのは、前の流れのコールバックが「止まった」と答えたあと。答えたあとの前の流れは、無音しか書かない
///   (前の流れと次の流れが、どちらも音を出すことはない)。
/// - 前の流れのコールバックが持っていたもの (エンジン、計画の受け口、残っていた計画) は、制御側が引き取って解放する。
///   デバイスの層が、あとで別のスレッドでコールバックを壊しても、そこでは確保も解放も起きない
///   (`Mock::release` が `assert_no_alloc` の中で壊す)。
#[test]
fn a_stream_destroyed_late_is_silent_before_its_successor_opens_and_is_freed_by_the_control_side() {
    use std::sync::Barrier;

    let rig = Arc::new(Rig::playing(vec![device("mock:a")]));
    assert!(sounded(&rig.mock.pump_all(512), 1));
    rig.mock.linger(true);
    // このテストは、コールバックのスレッドが答えるまで待つ (遅い機械でも、待ちきれずに諦めない)。
    rig.state
        .audio()
        .wait_for_stop(std::time::Duration::from_secs(60));

    // コールバックのスレッド: 合図を待って、前の流れの「最後のコールバック」を呼ぶ。
    let go = Arc::new(Barrier::new(2));
    let callback = std::thread::spawn({
        let (rig, go) = (Arc::clone(&rig), Arc::clone(&go));
        move || {
            go.wait();
            let opened = rig.mock.opened();
            (opened, rig.mock.pump_all(512))
        }
    });
    // 制御側のスレッド: 開き直す。
    let control = std::thread::spawn({
        let rig = Arc::clone(&rig);
        move || rig.ask(&Request::audio_restart()).map(drop)
    });
    // 取っ手が捨てられた (デバイスの層は、まだコールバックを壊していない)。
    while rig.mock.lingering() == 0 {
        std::thread::yield_now();
    }
    go.wait();
    let (opened, last) = callback.join().expect("the callback thread");
    assert_eq!(
        opened, 1,
        "前の流れが止まったと答える前に、次の流れを開いた"
    );
    assert!(
        !sounded(&last, 1),
        "止めると言われたあとのコールバックが、音を書いた"
    );
    control
        .join()
        .expect("the control thread")
        .expect("restart");
    assert_eq!(rig.mock.opened(), 2);
    assert_eq!(rig.status().state, AudioState::Running);

    // デバイスの層が前の流れのコールバックを呼び続けても、音を出すのは、次の流れだけ。
    for _ in 0..5 {
        let pumped = rig.mock.pump_all(512);
        assert_eq!(pumped.len(), 2);
        assert!(
            !sounded(&pumped, 1),
            "前の流れと次の流れが、どちらも音を出した"
        );
        assert!(sounded(&pumped, 2));
    }

    // デバイスの層が、別のスレッドで、前の流れのコールバックを壊す。そこでは、確保も解放も起きない。
    let releasing = std::thread::spawn({
        let rig = Arc::clone(&rig);
        move || rig.mock.release()
    });
    // それまでは、制御側が、前の流れの残り (分け合っていたもの) を持っている。
    assert_eq!(rig.state.audio().retired(), 1);
    assert_eq!(releasing.join().expect("the releasing thread"), 1);
    rig.mock.linger(false);
    rig.after(50);
    assert_eq!(rig.state.audio().retired(), 0);
    assert!(sounded(&rig.mock.pump_all(512), 2));
    rig.assert_consistent();
}

/// 取っ手を捨てても、コールバックが「止まった」と答えない (デバイスの層がコールバックを壊さず、呼びもしない) あいだは、
/// 次の流れを開かない。理由は、種類つきで状態に出る (`not_stopped`)。答えたら、ふつうの開き直しの手順で開く。
#[test]
fn a_stream_that_does_not_confirm_it_stopped_keeps_the_next_one_from_opening_with_a_typed_reason() {
    const NOT_STOPPED: AudioState = AudioState::Failed {
        reason: AudioFailure::NotStopped,
    };
    let rig = Rig::playing(two_devices());
    rig.mock.pump(512).expect("a stream");
    rig.mock.linger(true);
    rig.state
        .audio()
        .wait_for_stop(std::time::Duration::from_millis(5));

    // 開き直し: 依頼は通るが、流れは開かない。
    let report = rig.ask(&Request::audio_restart()).expect("restart");
    assert_eq!(report.status.state, NOT_STOPPED);
    assert_eq!(report.status.retry.map(|retry| retry.attempt), Some(2));
    assert_eq!(rig.mock.opened(), 1);
    assert_eq!(rig.mock.running(), None);
    // 設定の依頼: 流れが動いていないので、開けなければ、何も変えずに断る。
    let before = rig.status();
    assert_eq!(
        rig.set(device_id("mock:b")),
        Err(AudioRefusalReason::OpenFailed)
    );
    assert_eq!(rig.status(), before);
    // 開き直しの時刻が来ても、まだ答えていなければ、開かない。
    rig.after(250);
    assert_eq!(rig.status().state, NOT_STOPPED);
    assert_eq!(rig.mock.opened(), 1);
    assert_eq!(rig.mock.overlaps(), 0);

    // デバイスの層が、前の流れのコールバックを呼んだ: 止まったと答える (無音を書く)。次の開き直しで、開く。
    assert!(!sounded(&rig.mock.pump_all(512), 1));
    rig.after(500);
    let status = rig.status();
    assert_eq!(status.state, AudioState::Running);
    assert_eq!(kinds(&status).last(), Some(&AudioEventKind::Recovered));
    assert_eq!(rig.mock.opened(), 2);
    let pumped = rig.mock.pump_all(512);
    assert!(!sounded(&pumped, 1) && sounded(&pumped, 2));
    assert_eq!(rig.mock.release(), 1);
    rig.mock.linger(false);
    rig.after(50);
    assert_eq!(rig.state.audio().retired(), 0);
    rig.assert_consistent();

    // 動いている流れを止めて設定を替えるときも、同じ: 止まったと確かめられなければ、設定は変えず、`reverted` と答える。
    rig.mock.linger(true);
    let report = rig.set(device_id("mock:b")).expect("accepted");
    assert_eq!(report.outcome, Some(AudioOutcome::Reverted));
    assert_eq!(report.status.state, NOT_STOPPED);
    assert_eq!(report.status.settings.device, DeviceChoice::Default);
    assert_eq!(rig.mock.opened(), 2);
    rig.mock.pump_all(64);
    rig.after(250);
    assert_eq!(rig.status().state, AudioState::Running);
    assert_eq!(rig.mock.running().expect("a stream").device, "mock:a");
    assert_eq!(rig.mock.overlaps(), 0);
}

/// 流れごとに、知らせの置き場は別: もう閉じた流れのエラーのコールバックが (デバイスの層の都合で) あとから呼ばれても、
/// 次の流れは、何も知らされない。
#[test]
fn a_fault_from_a_stream_that_was_already_closed_does_not_touch_its_successor() {
    let rig = Rig::playing(two_devices());
    let old = rig.mock.link().expect("a stream");
    rig.ask(&Request::audio_restart()).expect("restart");
    let before = rig.status();
    old.faults.record(Fault::DeviceLost);
    old.faults.record(Fault::ConfigChanged);
    rig.after(50);
    assert_eq!(rig.status(), before);
    assert_eq!(rig.mock.opened(), 2);
    rig.assert_consistent();
}

/// 開き直した流れが 1 度も鳴らないうちにテンポを変えても、拍は動かない: 引き継ぐのは拍そのもので、
/// 「前のテンポで数えたフレーム」ではない。期待する拍は、ここで別に計算する (フレーム数 × テンポ ÷ レート)。
#[test]
fn a_tempo_edit_before_the_first_callback_of_a_reopened_stream_does_not_move_the_beat() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.edit(Command::TempoSet { bpm: 120.0 });
    // 120 BPM・48 kHz で 24,001 フレーム = 1 拍と 1 フレーム。
    rig.mock.pump(24_001).expect("a stream");
    rig.set(rate(44_100)).expect("44.1 kHz");
    rig.edit(Command::TempoSet { bpm: 60.0 });
    // 60 BPM・44.1 kHz で 1,000 フレーム。
    rig.mock.pump(1_000).expect("a stream");

    let tpb = u128::from(TICKS_PER_BEAT);
    // 24,001 / 24,000 拍 + 1,000 / 44,100 拍 (tick。端数は切り捨て)。
    let expected = (24_001 * tpb * 44_100 + 1_000 * tpb * 24_000) / (24_000 * 44_100);
    let heard = u128::from(rig.heard_ticks());
    assert!(
        heard <= expected && expected - heard <= 1,
        "拍が {heard} tick になった。期待は {expected} tick (1 tick 未満の切り捨てだけを許す)"
    );
    rig.assert_consistent();
}

/// コールバックが来ないまま、長い履歴を持つデバイスを消しては戻しても、履歴の数には上限がある: 作れない計画は飛ばし、コールバックが
/// 前の計画を手放したあとの刻みで、そのときの文書の計画を送る。
#[test]
fn plans_with_too_many_histories_wait_until_the_audio_thread_lets_go_and_then_only_the_newest_is_sent(
) {
    let mut session = Session::default();
    // 6 トラックに 14 個ずつ。消して戻すたびに 14 個が新しくなるので、受け渡しの列 (16 枚) がいっぱいになる前に、上限を超える。
    for track in 1..=6usize {
        let add = Command::TrackAdd {
            name: "x".to_owned(),
        };
        session.dispatch(&add).expect("a track");
        for _ in 0..4 {
            let device = 2.into();
            let remove = Command::DeviceRemove {
                track: track.into(),
                device,
            };
            session.dispatch(&remove).expect("a device");
        }
        for _ in 0..14 {
            let insert = Command::DeviceInsert {
                track: track.into(),
                position: 2,
                kind: DeviceKind::Delay,
                chain: None,
            };
            session.dispatch(&insert).expect("a delay");
        }
    }
    let rig = Rig::over(session, vec![device("mock:a")], Preferences::nowhere());
    rig.state.launch_audio();
    let bytes = || rig.state.audio.lock().expect("lock").history_bytes();
    let one = bytes();
    let mut most = 0;
    for _ in 0..15 {
        rig.edit(Command::TrackRemove { track: 1.into() });
        rig.edit(Command::Undo);
        most = most.max(bytes());
        assert!(bytes() * 84 <= one * 192, "{} / {one}", bytes());
    }
    assert_eq!(
        most * 84,
        one * (84 + 7 * 14),
        "前提: 上限の手前で止まっている"
    );
    let newest = rig.plan_at(48_000);
    rig.mock.pump(64).expect("a stream");
    assert!(
        rig.mock.latest().expect("a plan") != newest,
        "前提: まだ届いていない"
    );
    rig.after(10);
    assert_eq!(rig.mock.latest().expect("a plan"), newest);
    rig.mock.pump(64).expect("a stream");
    rig.after(10);
    assert_eq!(bytes(), one, "前の計画は、履歴ごと解放されています");
}

/// アプリは、曲の配置を鳴らす。クリップを起動したトラックは曲を離れ、流れを開き直しても離れたままで、`arrange-return` で戻る。
#[test]
fn the_app_plays_the_song_until_a_track_is_stopped_and_after_its_return() {
    let rig = one_note_at_beat_one();
    rig.edit(Command::TransportStop);
    rig.edit(Command::TransportStop);
    rig.edit(Command::ArrangeReturn {
        track: None,
        now: true,
    });
    rig.edit(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: aoto_core::SongPosition::Beats(0.0),
        length: Some(64.0),
    });
    rig.edit(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    let sounds = |frames| {
        let heard = rig.mock.pump(frames).expect("a stream");
        heard.iter().any(|sample| *sample != 0.0)
    };
    // 前の起動の余韻を、出しきる。
    sounds(96_000);
    assert!(!sounds(1_000));
    rig.edit(Command::TransportStart);
    // 拍 1〜3 のノート。
    assert!(sounds(36_000));
    let sources = || {
        let app = rig.state.app();
        let audio = rig.state.audio.lock().expect("lock");
        let heard = audio.playhead(app.document()).expect("heard");
        let session = app.document().session();
        session
            .runtime()
            .sources(session.project(), &heard.launches)
    };
    assert_eq!(sources(), []);
    rig.edit(Command::TrackStopNow { track: 1.into() });
    sounds(24_000);
    assert_eq!(sources()[0].source, aoto_core::SourceKind::Stopped);
    rig.set(rate(44_100)).expect("44.1 kHz");
    // 8 拍で 1 周: 拍 9〜11 を通っても、止めたまま。
    assert!(!sounds(44_100 * 5));
    assert_eq!(sources()[0].source, aoto_core::SourceKind::Stopped);
    rig.edit(Command::ArrangeReturn {
        track: Some(1.into()),
        now: true,
    });
    assert!(sounds(44_100 * 4));
    assert_eq!(sources(), []);
}

/// 流れのつなぎ目にあるノートは、2 度発音しない。前の流れの最後のフレームで発音したノートは、次の流れでは
/// 「もう鳴っているノート」で、頭から鳴らし直さない。引き継ぐ拍は、止まった拍そのもの (その拍を含むフレームの頭へ
/// 切り下げると、直前の発音の拍を、もう 1 度含んでしまう)。
#[test]
fn a_note_at_the_seam_of_a_reopen_is_not_triggered_twice() {
    use aoto_engine::Engine;

    let rig = one_note_at_beat_one();
    // 48 kHz・120 BPM で 24,001 フレーム: 拍 1 のノートは、最後のフレーム (24,000) で発音した。
    let before = rig.mock.pump(24_001).expect("a stream");
    assert!(before[..24_000 * 2].iter().all(|sample| *sample == 0.0));
    rig.set(rate(44_100)).expect("44.1 kHz");

    // 発音し直したら、こう聞こえる: 44.1 kHz のエンジンを、拍 1 ちょうど (22,050 フレーム) に置いて鳴らしたもの。
    let mut retriggering = Engine::new(44_100);
    retriggering.locate(SampleFrame::new(22_050));
    let mut retriggered = vec![0.0f32; 64 * 2];
    retriggering.render(&rig.plan_at(44_100), &mut retriggered);
    assert!(retriggered.iter().any(|sample| *sample != 0.0));

    let heard = rig.mock.pump(64).expect("a stream");
    assert_ne!(heard, retriggered, "つなぎ目のノートを、頭から鳴らし直した");
    // 拍は、止まったところから 64 フレームぶん進んでいる (切り下げていない)。
    let tpb = u128::from(TICKS_PER_BEAT);
    let expected = (24_001 * tpb * 44_100 + 64 * 2 * tpb * 24_000) / (24_000 * 44_100);
    let ticks = u128::from(rig.heard_ticks());
    assert!(
        ticks <= expected && expected - ticks <= 1,
        "拍が {ticks} tick になった。期待は {expected} tick"
    );
    rig.assert_consistent();
}

/// 流れを開き直したあとのコールバックの中身も、確保も解放もしない: 開き直した直後の最初の呼び出し (新しい計画を受け取る)、
/// 4096 フレームを超えるバッファ、計画が替わった直後の呼び出しでも。(`Mock::pump` が `assert_no_alloc` の中で呼ぶ。)
#[test]
fn the_callback_body_never_allocates_after_a_reconfiguration_or_a_recovery() {
    let rig = Rig::playing(two_devices());
    rig.mock.pump(5_000);
    let reopen: [&dyn Fn(); 4] = [
        &|| drop(rig.set(rate(96_000)).expect("set")),
        &|| drop(rig.set(device_id("mock:b")).expect("set")),
        &|| drop(rig.ask(&Request::audio_restart()).expect("restart")),
        &|| {
            rig.mock.set_rate("mock:b", 44_100);
            rig.after(STABLE_MS);
        },
    ];
    for (round, reopen) in reopen.into_iter().enumerate() {
        let opened = rig.mock.opened();
        reopen();
        assert_eq!(rig.mock.opened(), opened + 1, "{round}");
        let mut sounded = false;
        for frames in [1usize, 480, 4_096, 4_097, 10_000] {
            let heard = rig.mock.pump(frames).expect("a stream");
            sounded |= heard.iter().any(|sample| *sample != 0.0);
        }
        assert!(sounded, "{round}");
        for step in 0..10u8 {
            rig.edit(Command::TempoSet {
                bpm: 90.0 + f64::from(step),
            });
            assert!(rig
                .mock
                .pump(5_000)
                .expect("a stream")
                .iter()
                .any(|sample| *sample != 0.0));
            rig.after(1);
        }
        rig.assert_consistent();
    }
}
