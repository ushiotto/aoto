//! メモリに入らない音が、アプリの中で鳴るところ: 読み込み、出力の流れ、読むスレッドのすること。デバイスは開かない。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use aoto_app::{Load, SAMPLE_BUDGET_BYTES};
use aoto_core::{asset_file_name, AssetSource, Command, Identity, Session, SongPosition};
use aoto_file::Identify;
use aoto_ipc::{Request, SampleStatus};
use aoto_pcm::PIECE_FRAMES;

use super::audio_control::Controller;
use super::audio_devices::mock::{device, Mock};
use super::preferences::Preferences;
use super::state::AppState;
use super::tests::handle;

/// コールバック 1 回のフレーム数。刻み 1 つぶん (50 ms) より短い。
const BLOCK: usize = 480;
const FRAMES: usize = 10 * PIECE_FRAMES;

struct Rig {
    _dir: aoto_cases::Folder,
    state: AppState,
    mock: Mock,
    clock: Arc<AtomicU64>,
    loads: Receiver<Load>,
    file: PathBuf,
}

/// 長い音を、曲の頭と、12 秒めに (塊 6 つめから) 置いた曲。鳴らし始めに先に貸すのは、8 秒先まで。
fn song(bytes: &[u8]) -> Session {
    let mut session = Session::default();
    let (track, scene) = (1.into(), 1.into());
    let name = || "L".to_owned();
    for command in [
        Command::AudioTrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::AssetAdd {
            source: Box::new(AssetSource {
                name: "long.wav".to_owned(),
                content: Identity::of(bytes),
                channels: 1,
                sample_rate: 48_000,
                frames: FRAMES as u64,
            }),
        },
        Command::ClipSetAudio {
            track,
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
        Command::ArrangeAdd {
            track,
            scene,
            start: SongPosition::Beats(0.0),
            length: Some(2.0),
        },
        Command::ClipSetStart {
            track,
            scene: 1.into(),
            frame: 6 * PIECE_FRAMES as u64,
        },
        Command::ArrangeAdd {
            track,
            scene: 1.into(),
            start: SongPosition::Beats(24.0),
            length: Some(2.0),
        },
        // スロットに残すと、その頭の塊は、いつも貸してあることになる。
        Command::ClipClear {
            track,
            scene: 1.into(),
        },
    ] {
        session.dispatch(&command).expect("command");
    }
    session
}

impl Rig {
    fn new(name: &str, budget: u64) -> Self {
        let dir = aoto_cases::Folder::new(name);
        let mut state = 5_u32;
        let noise = std::iter::repeat_with(|| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_le_bytes()[3]
        });
        let samples: Vec<u8> = noise.take(FRAMES * 2).collect();
        let bytes = aoto_cases::wav(aoto_cases::Shape::MONO, &samples);
        let mock = Mock::with(vec![device("mock:out")]);
        let clock = Arc::new(AtomicU64::new(0));
        let audio = Controller::new(mock.clone(), Preferences::nowhere(), {
            let clock = Arc::clone(&clock);
            move || clock.load(Ordering::SeqCst)
        });
        let state = AppState::starting_from(song(&bytes), audio, Ok(&dir.join("recovery")));
        let view = handle(&state, &Request::Show).expect("show");
        let folder = PathBuf::from(view.asset_folder.expect("a folder"));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join(asset_file_name(&Identity::of(&bytes)));
        std::fs::write(&file, bytes).expect("write");
        let (sender, loads) = channel();
        let state = state.with(|app| app.with_loader(sender, budget));
        state.launch_audio();
        let rig = Self {
            _dir: dir,
            state,
            mock,
            clock,
            loads,
            file,
        };
        rig.run(&Request::Show);
        while let Ok(load) = rig.loads.try_recv() {
            rig.state.app().loaded(load.run());
        }
        rig
    }

    fn run(&self, request: &Request) -> SampleStatus {
        let view = handle(&self.state, request).expect("request");
        view.samples[0].state
    }

    /// 刻みを 1 度と、読むスレッドが、読むものがなくなるまでにすること。
    fn tick(&self) {
        self.clock.fetch_add(50, Ordering::SeqCst);
        self.state.tick_audio();
        let sounds = self.state.audio().long_sounds();
        while sounds.step().expect("goes on").is_zero() {}
    }

    /// 曲を `blocks` ブロック鳴らす。5 ブロック (50 ms) ごとに、刻みを 1 度。
    fn play(&self, blocks: usize) -> Vec<f32> {
        let mut heard = Vec::new();
        for block in 0..blocks {
            if block % 5 == 0 {
                self.tick();
            }
            heard.extend(self.mock.pump(BLOCK).expect("a stream"));
        }
        heard
    }
}

/// 入らない音は `streamed` で、まるごと入るときと 1 ビットも違わずに鳴る。流れを開き直しても、続きから鳴る。
#[test]
fn a_sound_past_the_budget_plays_in_the_app_as_the_whole_one_does() {
    let [whole, long] = [("long-whole", SAMPLE_BUDGET_BYTES), ("long-pieces", 0)]
        .map(|(name, budget)| Rig::new(name, budget));
    let start = Request::dispatch(Command::TransportStart);
    assert_eq!(whole.run(&start), SampleStatus::Ready);
    assert_eq!(long.run(&start), SampleStatus::Streamed);
    // 24 拍は 12 秒 = 1,200 ブロック。
    let (expected, found) = (whole.play(1_250), long.play(1_250));
    assert!(expected[1_200 * BLOCK * 2..].iter().any(|own| *own != 0.0));
    assert!(expected == found);
    for rig in [&whole, &long] {
        rig.run(&Request::AudioRestart {
            refused: aoto_ipc::Expected::default(),
        });
    }
    let (expected, found) = (whole.play(20), long.play(20));
    assert!(expected.iter().any(|own| *own != 0.0));
    assert!(expected == found);
    let sounds = long.state.audio().long_sounds();
    assert_eq!(sounds.reading().troubles().count(), 0);
}

/// 鳴らしているあいだにファイルがなくなれば、その音だけが黙り、わけが分かる。
#[test]
fn a_file_that_goes_away_while_it_plays_is_named() {
    let rig = Rig::new("long-gone", 0);
    rig.run(&Request::dispatch(Command::TransportStart));
    rig.play(5);
    std::fs::remove_file(&rig.file).expect("remove");
    rig.play(100);
    let sounds = rig.state.audio().long_sounds();
    let reading = sounds.reading();
    let found: Vec<_> = reading.troubles().collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0.name, "long.wav");
    assert_eq!(found[0].1.why, Some(aoto_file::Unloaded::Missing));
}
