//! 左右を出す、出力チャンネルの組の決まり。
//!
//! 手本は、2 チャンネルのデバイスで同じ文書を鳴らしたもの: どのチャンネル数の、どの組でも、組の 2 チャンネルは手本の左右と
//! 1 ビットも違わず、ほかのチャンネルは 0.0 そのもの。(コールバックは、`Mock::pump` が、1.0 で埋めたバッファに対して、
//! `assert_no_alloc` の中で呼ぶ: 書き忘れたチャンネルは 1.0 のまま残り、確保すれば止まる。)

use super::*;
use crate::audio::{Link, Renderer};

/// 1 フレームから、エンジンの 1 ブロック (4096) を超えるものまで。
const CALLBACKS: [usize; 9] = [1, 7, 64, 511, 512, 4_096, 4_097, 8_193, 3];

const FAILED_OPEN: AudioState = AudioState::Failed {
    reason: AudioFailure::OpenFailed,
};

/// `heard` を、手本 `stereo` を `pair` に置いたもの (モノラルなら左右の平均) と、ビットで比べる。
fn assert_routed(heard: &[f32], stereo: &[f32], channels: u16, pair: Option<ChannelPair>) {
    let channels = usize::from(channels);
    assert_eq!(heard.len() / channels, stereo.len() / 2);
    let expected: Vec<u32> = stereo
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|[left, right]| {
            let mut frame = vec![0.0f32; channels];
            match pair {
                None => frame[0] = f32::midpoint(*left, *right),
                Some(pair) => {
                    let at = usize::from(pair.offset());
                    frame[at] = *left;
                    frame[at + 1] = *right;
                }
            }
            frame
        })
        .map(f32::to_bits)
        .collect();
    let heard: Vec<u32> = heard.iter().map(|sample| sample.to_bits()).collect();
    let differs = heard.iter().zip(&expected).position(|(a, b)| a != b);
    assert_eq!(differs, None, "{channels} ch, {pair:?}");
}

/// トラックを左右に振って、左と右の音を違うものにする (取り違えたら分かる)。
fn panned(channels: u16) -> Rig {
    let rig = Rig::playing(vec![wide("mock:a", channels)]);
    rig.edit(Command::TrackSetMix {
        track: 1.into(),
        param: aoto_core::MixParam::Pan,
        value: -0.8,
    });
    rig
}

/// どのチャンネル数の、どの組でも、音はその組にだけ、正しい並びで出る。組を替えても、流れは開き直されず、音は続く:
/// 替えるたびに、手本の続きが、新しい組に、頭のフレームから出る。
#[test]
fn every_pair_of_every_device_carries_the_sound_alone_across_every_callback_size() {
    for channels in [1u16, 2, 3, 4, 6, 8, 32] {
        let (reference, rig) = (panned(2), panned(channels));
        let pairs: Vec<ChannelPair> = ChannelPair::all(channels).collect();
        assert_eq!(pairs.len(), usize::from(channels / 2));
        let (mut left_differs, mut sounded) = (false, false);
        for chosen in pairs.iter().copied().map(Some).chain([None]) {
            // `None` は、いまのまま (モノラルでは、これだけ)。
            if let Some(pair) = chosen {
                let report = rig
                    .set(AudioChange {
                        pair: Some(pair),
                        ..AudioChange::default()
                    })
                    .expect("set");
                assert_eq!(report.outcome, Some(AudioOutcome::Applied));
                assert_eq!(report.status.settings.pair, pair);
                assert_eq!(report.status.stream.expect("a stream").pair, Some(pair));
            }
            let actual = rig.status().stream.expect("a stream").pair;
            assert_eq!(actual.is_none(), channels == 1);
            for frames in CALLBACKS {
                let stereo = reference.mock.pump(frames).expect("a stream");
                let heard = rig.mock.pump(frames).expect("a stream");
                assert_routed(&heard, &stereo, channels, actual);
                sounded |= stereo.iter().any(|sample| *sample != 0.0);
                left_differs |= stereo.as_chunks::<2>().0.iter().any(|[l, r]| l != r);
            }
            rig.assert_consistent();
        }
        assert!(
            sounded && left_differs,
            "手本が、左右の違う音を出していない"
        );
        assert_eq!(rig.mock.opened(), 1, "組を替えるだけで、流れを開き直した");
        // その次の組は、無い (3 チャンネルの 3/4、モノラルの 3/4 も)。
        let next = format!("{}/{}", channels / 2 * 2 + 1, channels / 2 * 2 + 2);
        if channels > 1 {
            let before = rig.status();
            assert_eq!(
                rig.set(pair(&next)),
                Err(AudioRefusalReason::UnsupportedPair)
            );
            assert_eq!(rig.status(), before);
        }
    }
}

/// デバイスに無い組は、選べる組を添えて断る。立て直しのときは、最初の組で開く。モノラルの 1/2 は、断らない。
#[test]
fn resolving_a_pair_refuses_what_the_device_does_not_have_and_defines_mono_and_odd_counts() {
    let cases = [
        (1, "1/2", Some(None), ""),
        (1, "3/4", None, "it is mono, so only 1/2"),
        (2, "3/4", None, "it only has 1/2"),
        (3, "1/2", Some(Some("1/2")), ""),
        (3, "3/4", None, "it only has 1/2"),
        (4, "3/4", Some(Some("3/4")), ""),
        (5, "5/6", None, "it has 1/2 to 3/4"),
        (32, "31/32", Some(Some("31/32")), ""),
        (32, "65533/65534", None, "it has 1/2 to 31/32"),
    ];
    for (channels, chosen, expected, says) in cases {
        let devices = Mock::with(vec![wide("mock:a", channels)]).listed();
        let settings = pair(chosen).applied_to(&AudioSettings::default());
        let parsed =
            |pair: Option<&str>| pair.map(|pair| pair.parse::<ChannelPair>().expect("pair"));
        let exact = resolve(&settings, &devices, Fit::Exact);
        let lenient = resolve(&settings, &devices, Fit::BestEffort).expect("best effort");
        assert_eq!(lenient.fell_back, expected.is_none(), "{chosen} {channels}");
        if let Some(pair) = expected {
            assert_eq!(exact.expect("fits").pair, parsed(pair));
            assert_eq!(lenient.pair, parsed(pair));
        } else {
            let refused = exact.expect_err("refused");
            assert_eq!(refused.reason, AudioRefusalReason::UnsupportedPair);
            assert!(refused.message.contains(says), "{}", refused.message);
            assert_eq!(lenient.pair, parsed((channels > 1).then_some("1/2")));
        }
    }
}

/// 組だけを替えるとき、流れは止まらない: 開き直しの勘定も、再生の位置も、そのまま。知らせは 1 度。設定ファイルに書く。
/// ほかの項目も一緒に替わるときや、デバイスが開いたときと違うときは、開き直して、新しい組で開く。
#[test]
fn changing_only_the_pair_keeps_the_stream_and_anything_more_reopens_it() {
    let dir = temp("pair-only");
    let path = dir.join("preferences.json");
    let rig = Rig::stopped(vec![wide("mock:a", 6)], Preferences::at(path.clone()));
    rig.state.launch_audio();
    rig.edit(Command::SceneLaunch { scene: 3.into() });
    rig.mock.pump(5_000);
    rig.told();
    let (before, heard) = (rig.status(), rig.heard_ticks());
    // 開こうとすれば失敗する状態でも、通る (開かないので)。
    rig.mock.fail_opens(1);
    let after = rig.set(pair("5/6")).expect("5/6").status;
    rig.mock.fail_opens(0);
    assert_eq!((rig.mock.opened(), rig.mock.closed().len()), (1, 0));
    assert_eq!(rig.heard_ticks(), heard);
    assert_eq!(after.serial, before.serial + 1);
    assert_eq!(
        kinds(&after),
        [AudioEventKind::Started, AudioEventKind::Reconfigured]
    );
    assert_eq!(rig.told(), [after]);
    assert_eq!(
        Preferences::at(path).load().settings.audio.pair,
        "5/6".parse().expect("pair")
    );
    // 同じ組をもう 1 度頼んでも、何も起きない。
    rig.set(pair("5/6")).expect("same");
    assert_eq!(rig.told(), []);

    rig.set(AudioChange {
        sample_rate: Some(RateChoice::Hz(96_000)),
        ..pair("3/4")
    })
    .expect("both");
    assert_eq!(rig.mock.opened(), 2);
    let heard = rig.mock.pump(512).expect("a stream");
    assert_eq!(stray(&heard, 6, "3/4".parse().ok()), None);
    rig.assert_consistent();

    // 刻みが読む前に、デバイスのチャンネル数が替わっていた: いまの数に照らして、開き直す。
    rig.mock.set_channels("mock:a", 8);
    rig.set(pair("7/8")).expect("7/8");
    assert_eq!(rig.mock.opened(), 3);
    let heard = rig.mock.pump(512).expect("a stream");
    assert_eq!(stray(&heard, 8, "7/8".parse().ok()), None);
    assert!(heard.iter().any(|sample| *sample != 0.0));
    rig.assert_consistent();
    let _ = std::fs::remove_dir_all(&dir);
}

/// 開けなかったら、前の組のまま: 動いていれば前の設定で開き直し、止まっていれば何も変えずに断る。
#[test]
fn a_pair_that_comes_with_settings_that_do_not_open_is_not_taken() {
    let rig = Rig::playing(vec![wide("mock:a", 4)]);
    rig.set(pair("3/4")).expect("3/4");
    let slower = || AudioChange {
        sample_rate: Some(RateChoice::Hz(44_100)),
        ..pair("1/2")
    };
    rig.mock.fail_opens(1);
    let report = rig.set(slower()).expect("accepted");
    assert_eq!(report.outcome, Some(AudioOutcome::Reverted));
    let three_four = "3/4".parse().expect("pair");
    assert_eq!(report.status.settings.pair, three_four);
    assert_eq!(
        report.status.stream.expect("a stream").pair,
        Some(three_four)
    );
    let heard = rig.mock.pump(2_048).expect("a stream");
    assert_eq!(stray(&heard, 4, Some(three_four)), None);
    rig.assert_consistent();

    rig.mock.fail_opens(3);
    rig.set(slower()).expect("accepted");
    let before = rig.status();
    assert_eq!(before.state, FAILED_OPEN);
    assert_eq!(rig.set(pair("1/2")), Err(AudioRefusalReason::OpenFailed));
    assert_eq!(rig.status(), before);
    // 止まっているあいだに選んだ組は、開いた流れが使う。
    assert_eq!(
        rig.set(pair("1/2")).expect("opens").status.state,
        AudioState::Running
    );
    rig.assert_consistent();
}

/// 選んだ組の無いデバイスへ移ったら、1/2 で開いて、そう知らせる (設定は変えない)。組のあるデバイスが戻れば、選んだ組に戻る。
#[test]
fn a_lost_device_falls_back_to_the_first_pair_and_the_chosen_one_returns_with_the_device() {
    let rig = Rig::playing(vec![wide("mock:a", 8), device("mock:b"), wide("mock:c", 1)]);
    let chosen: ChannelPair = "7/8".parse().expect("pair");
    let settings = rig.set(pair("7/8")).expect("7/8").status.settings;
    for (gone, now) in [("mock:a", "1/2"), ("mock:b", "")] {
        rig.mock.unplug(gone);
        rig.after(STABLE_MS);
        let status = rig.status();
        assert_eq!(status.settings, settings);
        assert_eq!(
            status.stream.as_ref().expect("a stream").pair,
            now.parse().ok()
        );
        assert_eq!(
            kinds(&status).last(),
            Some(&AudioEventKind::SettingUnavailable)
        );
        rig.assert_consistent();
    }
    rig.mock.plug(wide("mock:a", 8));
    rig.mock.set_default("mock:a");
    rig.after(STABLE_MS);
    let status = rig.status();
    assert_eq!(status.stream.expect("a stream").pair, Some(chosen));
    assert_eq!(status.settings, settings);
    let kinds = kinds(&rig.status());
    assert_eq!(kinds.last(), Some(&AudioEventKind::Recovered));
    let heard = rig.mock.pump(4_096).expect("a stream");
    assert_eq!(stray(&heard, 8, Some(chosen)), None);
    assert!(heard.iter().any(|sample| *sample != 0.0));
    rig.assert_consistent();
}

/// 動いているデバイスのチャンネル数が外から変えられたら (機器セットの組み替え。OS は知らせてこない)、刻みが気づいて開き直す:
/// 選んだ組が無くなれば 1/2、また現れれば選んだ組。レートの設定は、手放さない。
#[test]
fn a_device_whose_channel_count_changes_is_reopened_and_the_chosen_pair_comes_back() {
    let rig = Rig::playing(vec![wide("mock:a", 4)]);
    rig.set(rate(96_000)).expect("96 kHz");
    rig.set(pair("3/4")).expect("3/4");
    for (channels, now) in [(2, "1/2"), (6, "3/4"), (3, "1/2"), (4, "3/4")] {
        let opened = rig.mock.opened();
        rig.mock.set_channels("mock:a", channels);
        rig.after(STABLE_MS);
        assert_eq!(rig.mock.opened(), opened + 1);
        let status = rig.status();
        let stream = status.stream.clone().expect("a stream");
        assert_eq!((stream.channels, stream.pair), (channels, now.parse().ok()));
        assert_eq!(stream.sample_rate, 96_000);
        let expected = if now == "3/4" {
            vec![AudioEventKind::ChannelsChanged, AudioEventKind::Recovered]
        } else {
            vec![
                AudioEventKind::ChannelsChanged,
                AudioEventKind::Recovered,
                AudioEventKind::SettingUnavailable,
            ]
        };
        let kinds = kinds(&status);
        assert_eq!(kinds[kinds.len() - expected.len()..], expected);
        let heard = rig.mock.pump(1_024).expect("a stream");
        assert_eq!(stray(&heard, channels, stream.pair), None);
        rig.assert_consistent();
    }
}

/// 選んだ組は、次に起動したアプリも使う。設定ファイルにあっても、つながっているデバイスに無ければ、1/2 で始めて、そう知らせる。
#[test]
fn a_pair_survives_a_restart_of_the_app_even_when_the_device_does_not_have_it() {
    let dir = temp("pair-survives");
    let path = dir.join("preferences.json");
    let rig = Rig::stopped(vec![wide("mock:a", 4)], Preferences::at(path.clone()));
    // まだ始めていなくても、検査して、覚える。
    assert_eq!(
        rig.set(pair("5/6")),
        Err(AudioRefusalReason::UnsupportedPair)
    );
    rig.set(pair("3/4")).expect("3/4");
    assert_eq!(rig.mock.opened(), 0);
    let chosen: ChannelPair = "3/4".parse().expect("pair");
    for (channels, now, last) in [
        (4, chosen, AudioEventKind::Started),
        (2, ChannelPair::FIRST, AudioEventKind::SettingUnavailable),
    ] {
        let rig = Rig::stopped(
            vec![wide("mock:a", channels)],
            Preferences::at(path.clone()),
        );
        rig.state.launch_audio();
        let status = rig.status();
        assert_eq!(status.settings.pair, chosen);
        assert_eq!(status.stream.as_ref().expect("a stream").pair, Some(now));
        assert_eq!(kinds(&status).last(), Some(&last));
        rig.assert_consistent();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 組が替わるのは、コールバックの頭だけ: 書いている最中に、別のスレッドが組を替え続けても、1 度の呼び出しの音は、
/// 1 つの組にだけ出る。その中身は、確保も解放もしない。
#[test]
fn a_pair_changed_while_the_callback_writes_never_splits_one_callback() {
    use std::sync::atomic::AtomicBool;

    const CHANNELS: usize = 6;
    let rig = Rig::playing(vec![device("mock:a")]);
    let link = Arc::new(Link::from(None, ChannelPair::FIRST));
    let (mut sender, receiver) =
        aoto_engine::exchange::exchange(aoto_engine::exchange::Capacity::of::<4>());
    sender.send(rig.plan_at(48_000));
    let (mut renderer, _returned) = Renderer::new(
        receiver,
        crate::live::Hub::default().attach(),
        48_000,
        CHANNELS,
        Arc::clone(&link),
        crate::consent::Watch::default(),
    );
    let done = AtomicBool::new(false);
    let mut used = [false; CHANNELS / 2];
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let pairs: Vec<ChannelPair> = ChannelPair::all(6).collect();
            for pair in pairs.iter().cycle() {
                if done.load(Ordering::Relaxed) {
                    break;
                }
                link.route(*pair);
                std::hint::spin_loop();
            }
        });
        // エンジンの 1 ブロックを何度も超える長さ: 組をブロックごとに読めば、途中で替わる。
        let mut data = vec![0.0f32; 20_000 * CHANNELS];
        let mut split = false;
        for _ in 0..40 {
            data.fill(1.0);
            assert_no_alloc::assert_no_alloc(|| renderer.fill(&mut data, None, None));
            let mut sounding = [false; CHANNELS / 2];
            for (index, sample) in data.iter().enumerate() {
                sounding[index % CHANNELS / 2] |= *sample != 0.0;
            }
            split |= sounding.iter().filter(|pair| **pair).count() > 1;
            for (used, sounding) in used.iter_mut().zip(sounding) {
                *used |= sounding;
            }
        }
        done.store(true, Ordering::Relaxed);
        assert!(!split, "1 度のコールバックの音が、2 つ以上の組に分かれた");
    });
    assert!(used.iter().filter(|pair| **pair).count() > 1, "{used:?}");
}
