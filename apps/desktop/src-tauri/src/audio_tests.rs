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

/// 設定とデバイスから、開く流れを決める関数 (デバイスなし)。
mod choosing;

/// 立て直しと、開き直しの勘定 (レビュー #90)。
mod recovering;

/// デバイスの層が知らせてこないこと (レビュー #90)。
mod unannounced;

/// 設定する。
mod setting;

/// 流れを止める・つなぐ (レビュー #90)。
mod streams;

/// 設定ファイル。
mod saving;

/// どんな順でも。
mod any_order;

/// 答えに添える再生位置と、その訂正。
mod playhead;

/// 起動の予約 (R15)。
mod launches;

/// 画面のスクリーンショット用の台本 (`apps/desktop/visual/scripts/audio.ts`)。
mod screenshots;

/// 本物のデバイス (音は出さない)。
mod real_device;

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
