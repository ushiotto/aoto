//! 音声の設定と立て直しの決まり (`audio_control` の先頭のコメント)。
//!
//! 本物のデバイスは開かず、音も出さない: デバイスの層はテスト用のもの (`audio_devices::mock`)、時計はにせもの
//! (待たない。開き直しの間隔は、時計を進めて確かめる)。コールバックの中身は `Mock::pump` が `assert_no_alloc` の中で呼ぶ。
//! 本物の既定のデバイスを開くのは、最後の `#[ignore]` のテスト 1 つだけ (無音の文書で、2 秒未満)。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use aoto_core::{
    Bpm, Command, DeviceKind, Generation, SampleFrame, Session, SlotPhase, TICKS_PER_BEAT,
};
use aoto_engine::launch::Launches;
use aoto_engine::plan::RenderPlan;
use aoto_engine::transport::{Applied, Resume};
use aoto_ipc::{
    AudioChange, AudioDevice, AudioEventKind, AudioFailure, AudioOutcome, AudioRefusalReason,
    AudioReport, AudioSettings, AudioState, AudioStatus, AudioWarning, BufferChoice, ChannelPair,
    DeviceChoice, Expected, Failure, RateChoice, Request,
};
use proptest::prelude::*;

use super::audio::Fault;
use super::audio_control::{
    carry_over, delay_before, resolve, Controller, Fit, MAX_ATTEMPTS, STABLE_MS,
};
use super::audio_devices::mock::{device, Mock};
use super::audio_devices::{selectable_rates, OpenConfig};
use super::midi;
use super::preferences::Preferences;
use super::tests::handle;
use super::AppState;

/// 左右を出す、出力チャンネルの組 (#91)。
mod pairs;

/// 鳴らしながら測るマスターの大きさ (#340)。
mod loudness;

/// テストのアプリが、保存していない編集を書き留めない理由 (復旧用の記録は `aoto-app/tests/unsaved.rs` が確かめる)。
const NO_RECOVERY: &str = "this is a test";

/// アプリ (`main` が作るものと同じつなぎ方) と、テスト用のデバイスの層、にせの時計、画面に届いた状態。
struct Rig {
    state: AppState,
    mock: Mock,
    clock: Arc<AtomicU64>,
    seen: Arc<Mutex<Vec<AudioStatus>>>,
}

/// `mock:a` (システムの既定。48 kHz) と `mock:b` (44.1 kHz)。
fn two_devices() -> Vec<AudioDevice> {
    vec![
        device("mock:a"),
        AudioDevice {
            sample_rate: 44_100,
            ..device("mock:b")
        },
    ]
}

impl Rig {
    /// まだ起動していない状態 (デモのプロジェクト)。
    fn stopped(devices: Vec<AudioDevice>, preferences: Preferences) -> Self {
        Self::over(Session::demo(), devices, preferences)
    }

    /// `session` を開いた、まだ起動していない状態。
    fn over(session: Session, devices: Vec<AudioDevice>, preferences: Preferences) -> Self {
        let mock = Mock::with(devices);
        let clock = Arc::new(AtomicU64::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut audio = Controller::new(mock.clone(), preferences, {
            let clock = Arc::clone(&clock);
            move || clock.load(Ordering::SeqCst)
        });
        audio.on_change({
            let seen = Arc::clone(&seen);
            move |status| seen.lock().expect("lock").push(status.clone())
        });
        Self {
            state: AppState::starting_from(session, audio, Err(NO_RECOVERY)),
            mock,
            clock,
            seen,
        }
    }

    /// 動いている流れが、次に鳴らす拍 (tick)。
    fn heard_ticks(&self) -> u64 {
        let audio = self.state.audio.lock().expect("lock");
        audio.heard_beats().expect("a clock").ticks()
    }

    /// 起動して、シーン 3 を鳴らしている状態。
    fn playing(devices: Vec<AudioDevice>) -> Self {
        let rig = Self::stopped(devices, Preferences::nowhere());
        rig.state.launch_audio();
        rig.edit(Command::SceneLaunch { scene: 3.into() });
        rig
    }

    fn status(&self) -> AudioStatus {
        self.state.audio.lock().expect("lock").status()
    }

    /// 画面に届いた状態を、取り出す。
    fn told(&self) -> Vec<AudioStatus> {
        std::mem::take(&mut *self.seen.lock().expect("lock"))
    }

    /// 時計を進めて、刻みを 1 度。
    fn after(&self, milliseconds: u64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
        self.state.tick_audio();
    }

    fn edit(&self, command: Command) {
        let request = Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        };
        handle(&self.state, &request).expect("edit");
    }

    /// 音声の依頼を、画面や CLI と同じ入口から。
    fn ask(&self, request: &Request) -> Result<AudioReport, AudioRefusalReason> {
        match handle(&self.state, request) {
            Ok(view) => Ok(view.audio.expect("音声の依頼への答え")),
            Err(aoto_app::Error::Audio(refusal)) => Err(refusal.reason),
            Err(other) => panic!("音声の依頼が、別の理由で通らなかった: {other}"),
        }
    }

    fn set(&self, change: AudioChange) -> Result<AudioReport, AudioRefusalReason> {
        self.ask(&Request::audio_set(change))
    }

    /// いまの文書を、`sample_rate` Hz で鳴らす計画。
    fn plan_at(&self, sample_rate: u32) -> RenderPlan {
        let app = self.state.app();
        let document = app.document();
        let session = document.session();
        RenderPlan::new(
            document.generation(),
            session.project(),
            session.runtime(),
            sample_rate,
        )
    }

    /// どのテストでも成り立つこと: 流れは 1 つまで、状態はデバイスの層と食い違わない、動いている流れは、いまの文書を鳴らす。
    fn assert_consistent(&self) {
        let status = self.status();
        let running = self.mock.running();
        assert_eq!(self.mock.overlaps(), 0, "流れを 2 つ同時に開いた");
        assert_eq!(
            self.mock.opened() - self.mock.closed().len(),
            usize::from(running.is_some()),
            "開いた流れと閉じた流れの数が合わない"
        );
        assert_eq!(status.state == AudioState::Running, running.is_some());
        assert_eq!(status.stream.is_some(), running.is_some());
        assert!(status.events.len() <= AudioStatus::EVENTS);
        let (Some(stream), Some(config)) = (status.stream, running) else {
            return;
        };
        assert_eq!(
            config,
            OpenConfig {
                device: stream.device.clone(),
                as_default: stream.follows_default,
                sample_rate: stream.sample_rate,
                channels: stream.channels,
                buffer: config.buffer,
            }
        );
        assert_eq!(
            stream.follows_default,
            status.settings.device == DeviceChoice::Default
        );
        let listed = self.mock.listed();
        let device = listed
            .iter()
            .find(|device| device.id == stream.device)
            .expect("動いている流れのデバイスは、一覧にある");
        assert!(device.sample_rates.contains(&stream.sample_rate));
        assert_eq!(stream.channels, device.channels);
        // 選んである組があれば、それ。無ければ最初の組。モノラルなら、組は無い。
        let chosen = status.settings.pair;
        assert_eq!(
            stream.pair,
            ChannelPair::all(device.channels)
                .find(|pair| *pair == chosen)
                .or_else(|| ChannelPair::all(device.channels).next())
        );
        assert_eq!(
            self.mock.latest().expect("a plan"),
            self.plan_at(stream.sample_rate),
            "動いている流れが鳴らすのは、いまの文書を、流れのレートで作った計画"
        );
    }
}

fn kinds(status: &AudioStatus) -> Vec<AudioEventKind> {
    status.events.iter().map(|event| event.kind).collect()
}

fn device_id(id: &str) -> AudioChange {
    AudioChange {
        device: Some(DeviceChoice::Id(id.to_owned())),
        ..AudioChange::default()
    }
}

fn pair(text: &str) -> AudioChange {
    AudioChange {
        pair: Some(text.parse().expect("pair")),
        ..AudioChange::default()
    }
}

/// `channels` チャンネルのデバイス。
fn wide(id: &str, channels: u16) -> AudioDevice {
    AudioDevice {
        channels,
        ..device(id)
    }
}

/// 組の外のチャンネルに書かれた、無音 (0.0 そのもの) でない最初のサンプル。無ければ `None`。
/// モノラル (組が無い) なら、確かめるチャンネルも無い。
fn stray(heard: &[f32], channels: u16, pair: Option<ChannelPair>) -> Option<(usize, f32)> {
    let left = usize::from(pair?.offset());
    heard
        .iter()
        .enumerate()
        .find(|(index, sample)| {
            !(left..left + 2).contains(&(index % usize::from(channels))) && sample.to_bits() != 0
        })
        .map(|(index, sample)| (index, *sample))
}

fn rate(hz: u32) -> AudioChange {
    AudioChange {
        sample_rate: Some(RateChoice::Hz(hz)),
        ..AudioChange::default()
    }
}

const FAILED_LOST: AudioState = AudioState::Failed {
    reason: AudioFailure::DeviceLost,
};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aoto-audio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    dir
}

// ---- 決める関数 (デバイスなし) ----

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

// ---- 立て直し ----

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
    assert_eq!(rig.mock.latest().expect("a plan").bpm(), Bpm::clamped(99.0));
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
    assert_eq!(plan.bpm(), Bpm::clamped(77.0));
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

// ---- 設定する ----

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
    let _ = std::fs::remove_dir_all(&dir);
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
    assert_eq!(rig.mock.latest().expect("a plan").bpm(), Bpm::clamped(88.0));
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

// ---- 流れを止める・つなぐ (レビュー #90) ----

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

/// 1 つのノート (ノコギリ波、拍 1 から 2 拍ぶん) だけのプロジェクトを、120 BPM で鳴らしている状態。
fn one_note_at_beat_one() -> Rig {
    let mut session = Session::default();
    for command in [
        Command::TrackAdd {
            name: "saw".to_owned(),
        },
        Command::SceneAdd {
            name: "scene".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "clip".to_owned(),
        },
        Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats: 8.0,
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 57,
            start: 1.0,
            length: 2.0,
            velocity: 100,
        },
        Command::TempoSet { bpm: 120.0 },
    ] {
        session.dispatch(&command).expect("build");
    }
    let rig = Rig::over(session, vec![device("mock:a")], Preferences::nowhere());
    rig.state.launch_audio();
    rig.edit(Command::SceneLaunch { scene: 1.into() });
    rig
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

// ---- 開き直しの勘定 (レビュー #90) ----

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

// ---- デバイスの層が知らせてこないこと (レビュー #90) ----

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

// ---- 設定ファイル ----

/// 通った設定は、設定ファイルに残り、次に起動したアプリが、その設定で開く。
#[test]
fn a_setting_survives_a_restart_of_the_app() {
    let dir = temp("survives");
    let path = dir.join("nested/preferences.json");
    let chosen = AudioChange {
        device: Some(DeviceChoice::Id("mock:b".to_owned())),
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(256)),
        pair: None,
        input: aoto_ipc::InputChange::default(),
    };
    let settings = {
        let rig = Rig::stopped(two_devices(), Preferences::at(path.clone()));
        rig.state.launch_audio();
        assert!(!path.exists(), "設定を変えるまで、ファイルは作らない");
        rig.set(chosen).expect("set").status.settings
    };
    // 起動し直したアプリ。
    let rig = Rig::stopped(two_devices(), Preferences::at(path));
    assert_eq!(rig.status().settings, settings);
    assert_eq!(rig.status().events, []);
    rig.state.launch_audio();
    assert_eq!(
        rig.mock.running().expect("a stream"),
        OpenConfig {
            device: "mock:b".to_owned(),
            as_default: false,
            sample_rate: 96_000,
            channels: 2,
            buffer: Some(256),
        }
    );
    rig.assert_consistent();
    let _ = std::fs::remove_dir_all(&dir);
}

/// 読めない設定ファイル (壊れている、知らない版) でも、起動は止まらない: 既定の設定で始めて、そう知らせる。
/// 設定ファイルに書けなくても、設定は通り、そう知らせる。
#[test]
fn a_corrupt_or_unwritable_preferences_file_is_reported_and_does_not_stop_the_app() {
    let dir = temp("corrupt");
    let path = dir.join("preferences.json");
    for text in [
        "{\"format\":\"aoto-pre",
        "{\"format\":\"aoto-preferences\",\"version\":99,\"audio\":{}}",
    ] {
        std::fs::write(&path, text).expect("write");
        let rig = Rig::stopped(two_devices(), Preferences::at(path.clone()));
        assert_eq!(rig.status().settings, AudioSettings::default());
        assert_eq!(kinds(&rig.status()), [AudioEventKind::PreferencesReset]);
        assert_eq!(rig.status().warnings, [AudioWarning::PreferencesReset]);
        rig.state.launch_audio();
        assert_eq!(rig.status().state, AudioState::Running);
        assert_eq!(
            kinds(&rig.status()),
            [AudioEventKind::PreferencesReset, AudioEventKind::Started]
        );
        // あとから起きたことで、注意は消えない。
        assert_eq!(rig.status().warnings, [AudioWarning::PreferencesReset]);
        rig.assert_consistent();
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
    }
    // 書けない場所 (ファイルの下)。
    std::fs::write(&path, "x").expect("write");
    let rig = Rig::stopped(
        two_devices(),
        Preferences::at(path.join("under-a-file.json")),
    );
    rig.state.launch_audio();
    let report = rig.set(rate(96_000)).expect("the setting still applies");
    assert_eq!(report.status.settings.sample_rate, RateChoice::Hz(96_000));
    assert_eq!(rig.mock.running().expect("a stream").sample_rate, 96_000);
    // 書けなかったことは、依頼への答えにも入っている (書くのは、`App` の錠の外。答えは、書いたあとの状態)。
    assert_eq!(report.status, rig.status());
    assert_eq!(report.outcome, Some(AudioOutcome::Applied));
    let kinds = kinds(&report.status);
    assert_eq!(
        kinds[kinds.len() - 2..],
        [
            AudioEventKind::Reconfigured,
            AudioEventKind::PreferencesNotSaved
        ]
    );
    // (この場所は、読むこともできなかった。)
    assert_eq!(
        report.status.warnings,
        [
            AudioWarning::PreferencesReset,
            AudioWarning::PreferencesNotSaved
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 設定ファイルについての注意 (読めなかった・書けなかった) は、あとから何が起きても、設定ファイルに書けるまで出し続ける。
/// 出来事 (最近起きたことの並び) は押し出されるが、注意は押し出されない。
#[test]
fn a_preferences_warning_stays_until_a_save_succeeds() {
    let dir = temp("warnings");
    let path = dir.join("preferences.json");
    std::fs::write(&path, "garbage").expect("write");
    let rig = Rig::stopped(two_devices(), Preferences::at(path.clone()));
    rig.state.launch_audio();
    // 出来事が、覚えておく数を超えるまで起こす。
    for round in 0..AudioStatus::EVENTS {
        rig.ask(&Request::audio_restart()).expect("restart");
        rig.mock
            .set_rate("mock:a", if round % 2 == 0 { 44_100 } else { 96_000 });
        rig.after(STABLE_MS);
    }
    let status = rig.status();
    assert!(!kinds(&status).contains(&AudioEventKind::PreferencesReset));
    assert_eq!(status.warnings, [AudioWarning::PreferencesReset]);
    assert_eq!(std::fs::read_to_string(&path).expect("read"), "garbage");
    // 断られた設定は、書かない: 注意は、そのまま。
    assert_eq!(
        rig.set(rate(12_345)),
        Err(AudioRefusalReason::UnsupportedSampleRate)
    );
    assert_eq!(rig.status().warnings, [AudioWarning::PreferencesReset]);
    // 設定が通って、書けた: 読めなかったファイルは置き換わり、注意は消える。画面にも、消えた状態が届く。
    rig.told();
    let report = rig.set(rate(96_000)).expect("96 kHz");
    assert_eq!(report.status.warnings, []);
    assert_eq!(rig.told().last().expect("told").warnings, []);
    assert_eq!(
        Preferences::at(path.clone())
            .load()
            .settings
            .audio
            .sample_rate,
        RateChoice::Hz(96_000)
    );

    // 書けなくなった (設定ファイルの場所が、フォルダになっている): 注意が出て、開き直しても、消えない。
    std::fs::remove_file(&path).expect("remove");
    std::fs::create_dir(&path).expect("dir");
    let report = rig.set(rate(48_000)).expect("48 kHz");
    assert_eq!(report.status.warnings, [AudioWarning::PreferencesNotSaved]);
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.after(STABLE_MS);
    assert_eq!(rig.status().warnings, [AudioWarning::PreferencesNotSaved]);
    // また書けるようになって、次の設定が書けたら、消える。
    std::fs::remove_dir(&path).expect("remove");
    let report = rig.set(rate(44_100)).expect("44.1 kHz");
    assert_eq!(report.status.warnings, []);
    assert_eq!(
        Preferences::at(path).load().settings.audio.sample_rate,
        RateChoice::Hz(44_100)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 音声の設定は、プロジェクトにも Undo の履歴にも入らない: revision も、未保存の印も、履歴の段も、保存したファイルも変わらない。
#[test]
fn no_audio_setting_ever_enters_the_project_file_or_the_undo_history() {
    let dir = temp("project");
    let file = dir.join("song.aoto");
    let rig = Rig::playing(vec![device("mock:a"), wide("mock:b", 4)]);
    let save = Request::Save {
        path: Some(file.clone()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    rig.edit(Command::TempoSet { bpm: 133.0 });
    handle(&rig.state, &save).expect("save");
    let saved = std::fs::read(&file).expect("read");
    let before = handle(&rig.state, &Request::Show).expect("show");
    let depths = |rig: &Rig| {
        let app = rig.state.app();
        let session = app.document().session();
        (
            session.undo_depth(),
            session.redo_depth(),
            session.position(),
        )
    };
    let history = depths(&rig);

    rig.set(AudioChange {
        device: Some(DeviceChoice::Id("mock:b".to_owned())),
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(256)),
        pair: None,
        input: aoto_ipc::InputChange::default(),
    })
    .expect("set");
    rig.set(pair("3/4")).expect("the pair");
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.ask(&Request::AudioDevices).expect("devices");
    rig.mock.unplug("mock:b");
    rig.after(50);

    let after = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(
        (
            &after.project,
            after.revision,
            &after.runtime,
            after.dirty,
            &after.path
        ),
        (
            &before.project,
            before.revision,
            &before.runtime,
            false,
            &before.path
        )
    );
    assert_eq!(depths(&rig), history);
    // 2 つの設定と開き直しは、通し番号を 1 つずつ使う (読むだけの依頼と、ひとりでに起きたことは使わない)。
    assert_eq!(after.sequence, before.sequence + 3);
    handle(&rig.state, &save).expect("save");
    let resaved = std::fs::read(&file).expect("read");
    assert_eq!(resaved, saved);
    for word in ["audio", "sample_rate", "mock:", "buffer", "pair", "3/4"] {
        assert!(!String::from_utf8_lossy(&resaved).contains(word), "{word}");
    }
    // Undo が取り消すのは、編集 (テンポ)。音声の設定は、そのまま。
    let settings = rig.status().settings;
    rig.edit(Command::Undo);
    assert_ne!(
        handle(&rig.state, &Request::Show)
            .expect("show")
            .project
            .tempo,
        133.0
    );
    assert_eq!(rig.status().settings, settings);
    let _ = std::fs::remove_dir_all(&dir);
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

// ---- どんな順でも ----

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

// ---- 画面のスクリーンショット用の台本 ----

/// 画面のスクリーンショット (apps/desktop/visual) が使う、音声の台本 1 つ: 最初の状態と一覧、依頼とその答えの並び。
/// 答えは、ここで `Controller` がテスト用のデバイスの層に対して出したもの。ブラウザの中の偽の API は、それを返すだけ。
fn audio_script(rig: &Rig, steps: &[Request]) -> serde_json::Value {
    // 鍵盤 2 台: 1 台は弾いてあり、もう 1 台は使わない。画面は、欄を開いたときに `midi_status` で読む。
    let midi = midi::mock::Mock::with(&["keys", "pads"]);
    rig.state
        .midi()
        .connect(Ok(Box::new(midi.clone()) as Box<dyn midi::Backend>));
    let only = aoto_ipc::MidiInputs::Only(vec!["keys".to_owned()]);
    rig.ask(&Request::midi_set(only)).expect("inputs");
    midi.play("keys", 1, &[0x90, 60, 100, 60, 0, 0xB0, 1, 64]);
    let midi = Some(rig.state.midi().status());
    let devices = rig.ask(&Request::AudioDevices).expect("devices");
    let report = AudioReport { midi, ..devices };
    let steps: Vec<serde_json::Value> = steps
        .iter()
        .map(|request| match handle(&rig.state, request) {
            Ok(view) => {
                // 画面は、状態と一緒に一覧も受け取っておく (偽の API は、次に一覧を読まれたときにも、これを返す)。
                let answered = view.audio.expect("音声の依頼への答え");
                let listed = rig.ask(&Request::AudioDevices).expect("devices");
                let report = AudioReport {
                    devices: listed.devices,
                    inputs: listed.inputs,
                    midi: report.midi.clone(),
                    ..answered
                };
                serde_json::json!({ "request": request, "report": report })
            }
            Err(error) => serde_json::json!({ "request": request, "error": error.to_string() }),
        })
        .collect();
    serde_json::json!({ "report": report, "steps": steps })
}

/// 台本に出すデバイス (名前は、画面に出る)。
fn named(id: &str, name: &str, sample_rate: u32) -> AudioDevice {
    AudioDevice {
        name: name.to_owned(),
        sample_rate,
        ..device(id)
    }
}

/// 入力の音が聞こえているところ。
fn heard_input(devices: Vec<AudioDevice>) -> Rig {
    let rig = Rig::stopped(devices, Preferences::nowhere());
    rig.mock.plug_input("built-in microphone", 1, 48_000);
    rig.state.launch_audio();
    rig.edit(Command::AudioTrackAdd {
        name: "Voice".to_owned(),
    });
    let track = handle(&rig.state, &Request::Show).expect("show").project;
    rig.edit(Command::TrackSetMonitor {
        track: track.tracks.len().into(),
        monitor: aoto_core::Monitor::In,
    });
    let document = handle(&rig.state, &Request::Show).expect("show").document;
    rig.ask(&Request::MonitorListen {
        listening: true,
        turn: Some(0),
        expected: Expected {
            document: Some(document),
            ..Expected::NOTHING
        },
    })
    .expect("listen");
    for block in 100..150u64 {
        let now = block * 10_000_000;
        let speaker = aoto_recording::Speaker::leaves_at(now + 8_000_000);
        rig.mock.pump_out(480, speaker);
        let reached = aoto_recording::Microphone::reached_at(now - 4_000_000);
        rig.mock.hear(&[0.25; 480], reached);
        if block % 5 == 0 {
            rig.after(50);
        }
    }
    assert_eq!(rig.status().monitoring.state, aoto_ipc::MonitorState::On);
    rig
}

/// 見つけた音 (文書の台本 `sounds_imported` の Amen) を鳴らしたところ。台本には、その場所の音として書く。
fn heard_sound(devices: Vec<AudioDevice>, name: &str, parts: &[(usize, f32)]) -> serde_json::Value {
    let rig = Rig::stopped(devices, Preferences::nowhere());
    let _rung = rig.state.audio().previews().0.connect();
    rig.state.launch_audio();
    let path = std::env::temp_dir().join(format!("aoto-heard-{}-{name}", std::process::id()));
    let sound = super::preview_tests::wav(48_000, parts);
    std::fs::write(&path, sound).expect("wav");
    rig.ask(&Request::SoundPlay {
        path: path.clone(),
        seen: None,
        over: false,
    })
    .expect("play");
    let errand = rig.state.audio().previews().0.next().expect("an errand");
    super::previews::preview_through(&rig.state.audio, errand);
    rig.mock.pump(4_800);
    rig.after(50);
    let mut script = audio_script(&rig, &[]);
    script["report"]["status"]["preview"]["sound"]["path"] =
        "/Users/demo/Music/shared/Breaks/174 bpm/Amen.wav".into();
    std::fs::remove_file(path).expect("remove");
    script
}

/// 聞くのをやめて、渡したものが制御側へ返るまで進める: 残したまま片づけると、解放するのがコールバックになる。
fn leave_input(rig: &Rig) {
    let request = Request::MonitorListen {
        listening: false,
        turn: None,
        expected: Expected::NOTHING,
    };
    rig.ask(&request).expect("leave");
    for block in 200..230u64 {
        let speaker = aoto_recording::Speaker::leaves_at(block * 10_000_000);
        rig.mock.pump_out(480, speaker);
        rig.after(50);
    }
}

fn audio_scripts_text() -> String {
    let devices = || {
        vec![
            named("mock:built-in", "Built-in Output", 48_000),
            AudioDevice {
                channels: 8,
                ..named("mock:interface", "USB Audio Interface", 44_100)
            },
        ]
    };
    // 画面が送る依頼は、いつも 4 項目とも書いてある (apps/desktop/src/logic/audio.ts)。
    let all = |device: DeviceChoice, sample_rate: RateChoice, buffer: BufferChoice, pair: &str| {
        Request::audio_set(AudioChange {
            device: Some(device),
            sample_rate: Some(sample_rate),
            buffer: Some(buffer),
            pair: Some(pair.parse().expect("pair")),
            input: aoto_ipc::InputChange::default(),
        })
    };
    // 既定の出力で動いている。サンプルレートを選び、デバイスを固定する。
    let running = Rig::stopped(devices(), Preferences::nowhere());
    running.state.launch_audio();
    let running = audio_script(
        &running,
        &[
            all(
                DeviceChoice::Default,
                RateChoice::Hz(96_000),
                BufferChoice::Default,
                "1/2",
            ),
            all(
                DeviceChoice::Id("mock:interface".to_owned()),
                RateChoice::Hz(96_000),
                BufferChoice::Default,
                "1/2",
            ),
        ],
    );
    // 固定したデバイスが抜かれて、止まっている。開き直しても、まだいない。既定についていくことにすれば、鳴る。
    let lost = Rig::stopped(devices(), Preferences::nowhere());
    lost.state.launch_audio();
    lost.set(AudioChange {
        device: Some(DeviceChoice::Id("mock:interface".to_owned())),
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(256)),
        pair: None,
        input: aoto_ipc::InputChange::default(),
    })
    .expect("fix");
    for _ in 0..3 {
        lost.mock.xrun();
    }
    lost.mock.unplug("mock:interface");
    lost.after(50);
    let lost = audio_script(
        &lost,
        &[
            Request::audio_restart(),
            all(
                DeviceChoice::Default,
                RateChoice::Hz(96_000),
                BufferChoice::Frames(256),
                "1/2",
            ),
        ],
    );
    // 8 チャンネルのデバイスに固定して、3/4 に出している。5/6 に替える。
    let pairs = Rig::stopped(devices(), Preferences::nowhere());
    pairs.state.launch_audio();
    pairs.set(device_id("mock:interface")).expect("fix");
    pairs.set(pair("3/4")).expect("3/4");
    let pairs = audio_script(
        &pairs,
        &[all(
            DeviceChoice::Id("mock:interface".to_owned()),
            RateChoice::Default,
            BufferChoice::Default,
            "5/6",
        )],
    );
    // 3/4 を選んであるのに、2 チャンネルのデバイスへ移って、1/2 に出ている。
    let missing = Rig::stopped(devices(), Preferences::nowhere());
    missing.mock.set_default("mock:interface");
    missing.state.launch_audio();
    missing.set(pair("3/4")).expect("3/4");
    missing.mock.unplug("mock:interface");
    missing.after(50);
    let missing = audio_script(&missing, &[]);
    // 入力が 2 台。4 チャンネルのほうの 3/4 を録り、ずらしてある。既定のマイク (1 チャンネル) に替える: 無いチャンネルは、同じ依頼で 1 に戻す。
    let input = Rig::stopped(devices(), Preferences::nowhere());
    input.mock.plug_input("built-in microphone", 1, 48_000);
    input.mock.plug_input("usb audio interface", 4, 44_100);
    input.state.launch_audio();
    let recording = |input| AudioChange {
        input,
        ..AudioChange::default()
    };
    input
        .set(recording(aoto_ipc::InputChange {
            device: Some(DeviceChoice::Id("usb audio interface".to_owned())),
            channels: Some("3/4".parse().expect("channels")),
            offset_frames: Some(-128),
        }))
        .expect("an input");
    let input = audio_script(
        &input,
        &[Request::audio_set(recording(aoto_ipc::InputChange {
            device: Some(DeviceChoice::Default),
            channels: Some("1".parse().expect("channels")),
            offset_frames: None,
        }))],
    );
    let rig = heard_input(devices());
    let monitoring = audio_script(&rig, &[]);
    leave_input(&rig);
    // 聞いている途中で、入力が抜けた。
    let rig = heard_input(devices());
    rig.mock.input_fault(Fault::DeviceLost);
    rig.after(50);
    let deaf = audio_script(&rig, &[]);
    leave_input(&rig);
    // CLI が `midi-learn` で、マスターの音量に割り当てるつまみを待っている。
    let rig = Rig::stopped(devices(), Preferences::nowhere());
    rig.state.launch_audio();
    let target = "master_volume".parse().expect("target");
    rig.ask(&Request::midi_learn(Some(target))).expect("learn");
    let learning = audio_script(&rig, &[]);
    // 見つけた音が鳴っている。もう 1 つは、大きすぎて手前で止まった。
    let heard = heard_sound(devices(), "heard.wav", &[(48_000, 0.5)]);
    let too_loud = heard_sound(devices(), "loud.wav", &[(2_400, 0.5), (2_400, 100.0)]);
    format!(
        "// This file was generated by apps/desktop/src-tauri/src/audio_tests.rs (scripts/update-visual.sh). Do not edit this file manually.\n\
         import type {{ AudioScript }} from \"../stage\";\n\n\
         export const AUDIO_SCRIPTS = {{\n  running: {running},\n  lost: {lost},\n  pairs: {pairs},\n  missing: {missing},\n  input: {input},\n  monitoring: {monitoring},\n  deaf: {deaf},\n  learning: {learning},\n  heard: {heard},\n  too_loud: {too_loud},\n}} satisfies Record<string, AudioScript>;\n"
    )
}

/// 音声の台本 (apps/desktop/visual/scripts/audio.ts) は、いまの `Controller` が出す答えと同じ。
/// ほかの台本 (`aoto-harness/tests/gui_scripts.rs`) と同じく、手で書き換えない: `scripts/update-visual.sh` で作り直す。
#[test]
fn the_audio_script_for_the_screenshots_matches_the_controller() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../visual/scripts/audio.ts");
    let actual = audio_scripts_text();
    if std::env::var_os("AOTO_UPDATE_GUI_SCRIPTS").is_some() {
        std::fs::write(&path, &actual).expect("write the audio script");
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == actual,
        "\n画面のスクリーンショット用の音声の台本 (apps/desktop/visual/scripts/audio.ts) が、いまの音声の持ち主の答えと違います。\n\
         音声の状態・依頼・台本 (apps/desktop/src-tauri/src/audio_tests.rs) を変えたなら、macOS で scripts/update-visual.sh を実行し、\n\
         台本と画像の差分をコミットしてください。\n"
    );
}

// ---- 本物のデバイス (音は出さない) ----

/// 本物の既定の出力デバイスを、無音の文書で 3 秒未満だけ開く (開く・開き直す・バッファを変える)。音は出ない (何も鳴らしていない空のプロジェクト)。
/// ふだんは走らせない: `cargo test -p aoto-desktop -- --ignored real_default_device`。
/// 書き出すのは、レート・バッファ・チャンネル数だけ (デバイスの名前は、書かない)。
#[test]
#[ignore = "本物の音声デバイスを開く (無音)。手で走らせる"]
fn real_default_device_opens_silently_and_closes() {
    use super::audio_devices::Cpal;

    let started = std::time::Instant::now();
    let audio = Controller::new(Cpal::default(), Preferences::nowhere(), move || {
        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
    });
    // 空のプロジェクト: トラックも、鳴っているクリップもない。
    let state = AppState::starting_from(Session::default(), audio, Err(NO_RECOVERY));
    let listed = handle(&state, &Request::AudioDevices).expect("devices");
    let devices = listed.audio.expect("audio").devices.expect("a list");
    // `App` の錠を持つ時間を測る: どの操作も、錠を持ったまま、流れを止めて (止まったと確かめて) 開く。
    // 設定ファイルへの書き込みは、錠の外 (ここでは、書く場所が無い)。
    let timed = |what: &str, run: &dyn Fn()| {
        let before = std::time::Instant::now();
        run();
        let held = before.elapsed();
        eprintln!("smoke: the App lock was held for {held:?} by {what}");
        held
    };
    let mut longest = timed("the first open", &|| state.launch_audio());
    let mut slowest_tick = std::time::Duration::ZERO;
    let mut ticks = |count: usize| {
        for _ in 0..count {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let before = std::time::Instant::now();
            state.tick_audio();
            slowest_tick = slowest_tick.max(before.elapsed());
        }
    };
    ticks(6);
    longest = longest.max(timed("audio_restart (stop, confirm, open)", &|| {
        handle(&state, &Request::audio_restart()).expect("restart");
    }));
    ticks(6);
    longest = longest.max(timed("audio_set (stop, confirm, open)", &|| {
        handle(
            &state,
            &Request::audio_set(AudioChange {
                buffer: Some(BufferChoice::Frames(256)),
                ..AudioChange::default()
            }),
        )
        .expect("set");
    }));
    ticks(6);
    eprintln!(
        "smoke: the longest hold was {longest:?}; the slowest of 18 idle ticks (one read of the device's rate) took {slowest_tick:?}"
    );
    let status = state.audio.lock().expect("lock").status();
    eprintln!(
        "smoke: {} output device(s) listed; state {:?}; xruns {}; events {:?}",
        devices.len(),
        status.state,
        status.xruns,
        status
            .events
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>()
    );
    if let Some(stream) = &status.stream {
        eprintln!(
            "smoke: opened at {} Hz, {} channel(s), buffer {:?} frames, follows the default: {}",
            stream.sample_rate, stream.channels, stream.buffer_frames, stream.follows_default
        );
    }
    drop(state);
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
    assert_eq!(status.state, AudioState::Running);
}

// 位置の粒は、音声スレッドが最後に書いたブロックの長さ。数えた時刻が、どこまで信じられるかを決める (つまみの動きを書く)。
#[test]
fn the_grain_of_the_playhead_is_the_block_the_audio_thread_wrote() {
    let rig = Rig::playing(two_devices());
    let grain = |frames| {
        rig.mock.pump(frames).expect("a running stream");
        let app = rig.state.app();
        let audio = rig.state.audio.lock().expect("lock");
        audio.playhead(app.document()).expect("heard").grain_ms
    };
    assert_eq!(grain(480), 10);
    assert_eq!(grain(512), 11);
    assert_eq!(grain(4_800), 100);
}

// 再生位置は、答えに添える (位置のための通信は、それだけ)。音声の流れが動いていれば、コールバックが書いた位置と、
// 読んだ時刻。動いていなければ、最後に止まった流れの位置。1 度も動いていなければ、命じた位置 (時刻なし)。
#[test]
fn every_answer_carries_the_playhead_the_audio_thread_last_wrote() {
    let rig = Rig::stopped(two_devices(), Preferences::nowhere());
    let show = || handle(&rig.state, &Request::Show).expect("show").playhead;
    // 起動する前: 音声スレッドは、まだ何も書いていない。
    rig.edit(Command::TransportSeek {
        position: "2:3:0".parse().expect("position"),
    });
    let commanded = show();
    assert_eq!(
        (commanded.beats, commanded.rolling, commanded.at_ms),
        (6.0, false, None)
    );
    assert_eq!(commanded.position.to_string(), "2:3:0");

    rig.state.launch_audio();
    rig.edit(Command::SceneLaunch { scene: 3.into() });
    rig.after(250);
    // 起動は、直前の小節の頭 (4 拍め) へ戻って始まる。デモは 174 BPM。48 kHz で 1 秒 (48000 フレーム) 鳴らすと、2.9 拍進む。
    rig.mock.pump(48_000).expect("a running stream");
    let playhead = show();
    assert!(playhead.rolling && playhead.count_in_left.is_none());
    assert_eq!(playhead.at_ms, Some(250));
    assert!((playhead.beats - 6.9).abs() < 1e-6, "{playhead:?}");
    // 3/4 にすると、同じ拍が別の小節になる。
    rig.edit(Command::TimeSignatureSet {
        numerator: 3,
        denominator: 4,
    });
    assert_eq!(show().position.bar, 3);

    // 止める: 次のコールバックから、位置は動かない。
    rig.edit(Command::TransportStop);
    rig.mock.pump(480).expect("a running stream");
    let stopped = show();
    assert!(!stopped.rolling);
    rig.mock.pump(48_000).expect("a running stream");
    rig.after(1_000);
    let later = show();
    assert_eq!(later.beats, stopped.beats);
    assert_eq!(later.at_ms, Some(1_250));

    // 流れを立て直しても (別のデバイス、別のレート)、位置は続く。
    rig.set(AudioChange {
        device: Some(DeviceChoice::Id("mock:b".to_owned())),
        ..AudioChange::default()
    })
    .expect("switch");
    rig.mock.pump(441).expect("a running stream");
    let moved = show();
    assert!(!moved.rolling);
    assert!(
        (moved.beats - stopped.beats).abs() < 1e-3,
        "{moved:?} {stopped:?}"
    );
}

/// 流れがないあいだの頭出しは、次の流れで効く (前の流れが止まった位置へ、戻らない)。
#[test]
fn a_seek_made_while_the_stream_was_gone_is_where_the_next_stream_starts() {
    let rig = one_note_at_beat_one();
    rig.mock.pump(24_000).expect("a stream");
    rig.edit(Command::TransportStop);
    rig.mock.pump(480).expect("a stream");
    rig.mock.unplug("mock:a");
    rig.after(50);
    assert!(rig.mock.pump(1).is_none(), "流れがない");
    rig.edit(Command::TransportSeek {
        position: 8.0.into(),
    });
    rig.mock.plug(AudioDevice {
        sample_rate: 44_100,
        ..device("mock:c")
    });
    rig.mock.set_default("mock:c");
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.mock.pump(441).expect("a stream");
    assert_eq!(rig.heard_ticks(), 8 * TICKS_PER_BEAT);
}

/// 数えている途中で流れを開き直しても、残りを数えてから始まる。
#[test]
fn a_count_in_goes_on_across_a_reopen() {
    let rig = one_note_at_beat_one();
    let show = || handle(&rig.state, &Request::Show).expect("show").playhead;
    rig.edit(Command::TransportStop);
    rig.edit(Command::CountInSet { bars: 1 });
    rig.mock.pump(480).expect("a stream");
    rig.edit(Command::TransportStart);
    // 4 拍のうちの 1 拍ぶんを数えた。
    rig.mock.pump(24_000).expect("a stream");
    assert_eq!(show().count_in_left, Some(3.0));
    rig.set(rate(44_100)).expect("44.1 kHz");
    rig.mock.pump(22_050).expect("a stream");
    let counting = show();
    assert!(!counting.rolling);
    assert!((counting.count_in_left.expect("counting") - 2.0).abs() < 1e-3);
    rig.mock.pump(2 * 22_050 + 1).expect("a stream");
    assert!(show().rolling);
}

/// 計画がまだ音声スレッドに届いていないあいだの答えは、位置が変更の前のものだと言う。
#[test]
fn an_answer_says_when_its_position_is_from_before_the_change() {
    let rig = one_note_at_beat_one();
    rig.mock.pump(480).expect("a stream");
    let ask = |command: Option<Command>| {
        let request = command.map_or(Request::Show, |command| Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        });
        let view = handle(&rig.state, &request).expect("request");
        serde_json::to_value(view.playhead).expect("json")
    };
    assert_eq!(ask(None)["pending"], serde_json::Value::Null);
    let sought = ask(Some(Command::TransportSeek {
        position: 6.0.into(),
    }));
    assert_eq!(sought["pending"], serde_json::json!(true));
    rig.mock.pump(480).expect("a stream");
    assert_eq!(ask(None)["pending"], serde_json::Value::Null);
}

/// 位置の訂正は、位置に関わる変更が音声スレッドに当たったあとで、1 度だけ。待っているあいだも、動いているあいだも、
/// 位置に関わらない編集のあとも、知らせない。
#[test]
fn a_change_of_the_transport_is_told_once_after_it_took_effect() {
    let rig = one_note_at_beat_one();
    let told = || rig.state.tick_audio();
    rig.mock.pump(480).expect("a stream");
    assert!(told().is_some(), "流れを開いたあと");
    assert!(told().is_none());

    rig.edit(Command::TransportSeek {
        position: 6.0.into(),
    });
    assert!(told().is_none(), "まだ当たっていない");
    rig.mock.pump(480).expect("a stream");
    let moved = told().expect("the seek took effect");
    let shown = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(
        (moved.document, moved.sequence),
        (shown.document, shown.sequence)
    );
    assert!(moved.playhead.rolling && !moved.playhead.pending);
    assert_eq!(moved.playhead.beats, 6.0 + 480.0 / 24_000.0);

    // 鳴り続けても、位置に関わらない編集をしても、知らせない。
    for db in [-3.0, -6.0] {
        rig.mock.pump(4_800).expect("a stream");
        assert!(told().is_none());
        rig.edit(Command::MetronomeSetLevel { db });
    }
    rig.mock.pump(480).expect("a stream");
    assert!(told().is_none());

    // 止めたら、止まった位置で。
    rig.edit(Command::TransportStop);
    rig.mock.pump(480).expect("a stream");
    let stopped = told().expect("the stop took effect");
    assert!(!stopped.playhead.rolling);
    assert!(told().is_none());
}

/// 流れを開き直しても、最初のコールバックのあとで 1 度。流れがなくなったときも 1 度 (曲は動いていない)。
#[test]
fn a_reopened_stream_tells_its_position_once() {
    let rig = one_note_at_beat_one();
    let told = || rig.state.tick_audio();
    rig.mock.pump(24_000).expect("a stream");
    assert!(told().is_some());
    rig.set(rate(44_100)).expect("44.1 kHz");
    assert!(told().is_none(), "新しい流れは、まだ 1 度も鳴らしていない");
    rig.mock.pump(441).expect("a stream");
    let reopened = told().expect("reopened").playhead;
    assert!(reopened.rolling);
    assert!((reopened.beats - (1.0 + 441.0 / 22_050.0)).abs() < 1e-3);
    assert!(told().is_none());

    rig.mock.unplug("mock:a");
    let gone = (0..4).find_map(|_| rig.state.tick_audio()).expect("gone");
    assert!(!gone.playhead.rolling);
}

/// 進み具合は、書いている途中に読んでも、別々のコールバックの数が混ざらない。
#[test]
fn progress_is_read_as_one_set_while_it_is_being_written() {
    use super::audio::{Board, Words};
    const WORDS: usize = size_of::<Words>() / size_of::<u64>();
    let board = Board::default();
    assert_eq!(board.read(), None);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for round in 1..=200_000u64 {
                board.write(&[round; WORDS]);
            }
        });
        let mut last = 0;
        while last < 200_000 {
            let Some(words) = board.read() else { continue };
            assert!(words.iter().all(|word| *word == words[0]), "{words:?}");
            assert!(words[0] >= last);
            last = words[0];
        }
    });
}

// ---- 起動の予約 (R15) ----

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

/// 画面が見る、トラック 1 (Kick) の止まっていないスロット: 状態と、始まるか止まる拍と、頭の拍。
fn first_track(playhead: &aoto_ipc::Playhead) -> Vec<(SlotPhase, Option<f64>, Option<f64>)> {
    let first = playhead.slots.iter().filter(|slot| slot.track.get() == 7);
    first
        .map(|slot| (slot.phase, slot.target, slot.origin))
        .collect()
}

/// 待っている起動は、受け取られたとき (始まる拍が決まる) と、起きたときに、1 度ずつ画面に届く。
/// 音声のコールバックは、確保も解放もしない (`Mock::pump` が `assert_no_alloc` の中で呼ぶ)。
#[test]
fn a_queued_launch_is_told_when_it_is_taken_and_when_it_fires() {
    // 174 BPM、48 kHz: 4 拍は 66,206.9 フレーム。
    let rig = Rig::playing(vec![device("mock:a")]);
    let told = || {
        rig.state
            .tick_audio()
            .map(|change| first_track(&change.playhead))
    };
    let show = || first_track(&handle(&rig.state, &Request::Show).expect("show").playhead);
    assert_eq!(
        show(),
        [(SlotPhase::Queued, None, None)],
        "まだ当たっていない"
    );
    rig.mock.pump(480).expect("a stream");
    let playing = (SlotPhase::Playing, None, Some(0.0));
    assert_eq!(told(), Some(vec![playing]));

    rig.edit(launch(1, 2));
    assert_eq!(show(), [playing, (SlotPhase::Queued, None, None)]);
    assert_eq!(told(), None);
    rig.mock.pump(480).expect("a stream");
    assert_eq!(
        told(),
        Some(vec![playing, (SlotPhase::Queued, Some(4.0), None)])
    );
    assert_eq!(told(), None);
    rig.mock.pump(66_206 - 960).expect("a stream");
    assert_eq!(told(), None);
    rig.mock.pump(1).expect("a stream");
    assert_eq!(told(), Some(vec![(SlotPhase::Playing, None, Some(4.0))]));

    rig.edit(Command::TrackStop { track: 1.into() });
    rig.mock.pump(480).expect("a stream");
    assert_eq!(
        told(),
        Some(vec![(SlotPhase::Stopping, Some(8.0), Some(4.0))])
    );
    rig.edit(Command::TrackStopNow { track: 1.into() });
    rig.mock.pump(480).expect("a stream");
    assert_eq!(told(), Some(Vec::new()));
}

/// 音声スレッドが受け取る前に溜められる依頼には、上限がある。超えた依頼は断られ、何も変えない (次に送る計画も)。
/// 受け取られたあとは、また通り、用の済んだ依頼は残らない。
#[test]
fn too_many_launches_before_a_callback_are_refused_and_the_next_callback_makes_room() {
    use aoto_core::{CommandError, MAX_PENDING_LAUNCHES};
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.pump(480).expect("a stream");
    let send = |command: Command| {
        let request = Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        };
        handle(&rig.state, &request)
    };
    // 鳴っている 1 つを含めて、上限まで。
    for index in 1..MAX_PENDING_LAUNCHES {
        send(launch(1, 1 + index % 2)).expect("queued");
    }
    let before = handle(&rig.state, &Request::Show).expect("show");
    let refused = send(launch(1, 1)).expect_err("too many");
    assert!(matches!(
        refused,
        aoto_app::Error::Command(CommandError::TooManyLaunches { .. })
    ));
    let after = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(
        (after.sequence, after.runtime),
        (before.sequence, before.runtime)
    );
    // ほかのトラックと、待たない停止は、いつでも通る。
    send(launch(2, 2)).expect("another track");

    rig.mock.pump(0).expect("a stream");
    rig.state.tick_audio();
    rig.mock.pump(480).expect("a stream");
    let view = send(launch(1, 2)).expect("there is room again");
    let first = view.project.tracks[0].id;
    // 鳴っているもの、待っているもの、いまの依頼。
    assert_eq!(view.runtime.requests_of(first).len(), 3);
}

/// 断られた依頼の前に消した「用の済んだ依頼」は、戻る: 同じ番号の表示は、同じ中身。
#[test]
fn a_refused_command_does_not_even_forget_settled_requests() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.pump(480).expect("a stream");
    rig.edit(launch(1, 1));
    rig.edit(launch(1, 2));
    rig.mock.pump(480).expect("a stream");
    let before = handle(&rig.state, &Request::Show).expect("show");
    let refused = Request::Dispatch {
        command: launch(1, 99),
        expected: Expected::NOTHING,
        gesture: None,
    };
    assert!(handle(&rig.state, &refused).is_err());
    let after = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(after.runtime, before.runtime);
}

/// 流れがないあいだは、受け取るものがないので、溜まらない。流れを開き直しても、待っている起動と、鳴っているクリップの頭は続く。
#[test]
fn launches_do_not_pile_up_without_a_stream_and_survive_a_new_one() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.mock.pump(480).expect("a stream");
    rig.edit(launch(1, 2));
    rig.mock.pump(480).expect("a stream");
    rig.set(rate(44_100)).expect("44.1 kHz");
    rig.mock.pump(0).expect("a stream");
    let show = || handle(&rig.state, &Request::Show).expect("show");
    let queued = (SlotPhase::Queued, Some(4.0), None);
    let playing = (SlotPhase::Playing, None, Some(0.0));
    assert_eq!(first_track(&show().playhead), [playing, queued]);

    rig.mock.unplug("mock:a");
    for _ in 0..4 {
        rig.state.tick_audio();
    }
    assert!(rig.mock.running().is_none());
    for index in 0..100 {
        rig.edit(launch(1, 1 + index % 2));
    }
    let first = show().project.tracks[0].id;
    assert!(show().runtime.requests_of(first).len() <= 4);
}

/// フォローアクションが止めた・移したことは、そのあとに何も操作しなくても、`show` の再生の状態に出る: いま鳴っているものの
/// 書き出しは、表示と同じ報告のものを鳴らす。何度読んでも、同じ。
#[test]
fn what_show_says_is_sounding_is_what_a_live_export_plays() {
    use aoto_core::{FollowDeed, FollowUnit};
    let follow = |scene: usize, a| Command::ClipSetFollow {
        track: 1.into(),
        scene: scene.into(),
        count: 1,
        unit: FollowUnit::Beats,
        a,
        chance_a: 100,
        b: FollowDeed::Nothing,
        chance_b: 0,
    };
    // 174 BPM、48 kHz: 1 拍は 16,551.7 フレーム。
    for (deed, sounding) in [(FollowDeed::Stop, None), (FollowDeed::Next, Some(1))] {
        let rig = Rig::stopped(vec![device("mock:a")], Preferences::nowhere());
        rig.state.launch_audio();
        rig.edit(follow(1, deed));
        rig.edit(launch(1, 1));
        rig.mock.pump(480).expect("a stream");
        let show = || handle(&rig.state, &Request::Show).expect("show");
        assert_eq!(show().runtime.playing().len(), 1);
        for _ in 0..40 {
            rig.mock.pump(480).expect("a stream");
        }
        let view = show();
        let clip = sounding.map(|scene: usize| {
            let clip = view.project.tracks[0].clips[scene].as_ref();
            clip.expect("a clip").id
        });
        let slots: Vec<_> = view.playhead.slots.iter().map(|slot| slot.clip).collect();
        assert_eq!(slots, Vec::from_iter(clip));
        let playing: Vec<_> = view.runtime.playing().iter().map(|own| own.clip).collect();
        assert_eq!(playing, slots);
        let heard = aoto_engine::render_offline(&view.project, &view.runtime, 48_000, 20_000);
        assert_eq!(heard.iter().any(|x| *x != 0.0), clip.is_some());
        let again = show();
        assert_eq!(
            (again.runtime, again.sequence),
            (view.runtime, view.sequence)
        );

        // 起動したクリップを消しても、移った先は続く。それが止まれば、どちらも空。
        if clip.is_some() {
            rig.edit(Command::ClipClear {
                track: 1.into(),
                scene: 1.into(),
            });
            assert_eq!(show().runtime.playing().len(), 1);
            rig.edit(follow(2, FollowDeed::Stop));
            for _ in 0..80 {
                rig.mock.pump(480).expect("a stream");
            }
            let view = show();
            assert_eq!(view.playhead.slots, []);
            assert_eq!(view.runtime.playing(), []);
        }
    }
}

/// 前の文書について当てたことは、次の文書の依頼を消さない (世代は、文書ごとに 1 から数え直す)。
#[test]
fn what_was_applied_for_the_last_document_says_nothing_about_the_next() {
    let rig = Rig::playing(vec![device("mock:a")]);
    for _ in 0..5 {
        rig.edit(launch(1, 1));
        rig.mock.pump(480).expect("a stream");
    }
    let new = Request::New {
        expected: Expected::NOTHING,
    };
    handle(&rig.state, &new).expect("new");
    for command in [
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "c".to_owned(),
        },
        launch(1, 1),
        launch(1, 1),
    ] {
        rig.edit(command);
    }
    let view = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(view.runtime.requests().len(), 2);
    let phases: Vec<_> = view.playhead.slots.iter().map(|slot| slot.phase).collect();
    // どちらもまだ受け取られていない: 前の文書の報告で「鳴っている」と言わない。
    assert_eq!(phases, [SlotPhase::Queued]);
}
