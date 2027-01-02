//! メモリに入らない音が、アプリの中で鳴るところ: 読み込み、出力の流れ、読むスレッドのすること。デバイスは開かない。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use aoto_app::{Load, SAMPLE_BUDGET_BYTES};
use aoto_core::{
    asset_file_name, AssetSource, ClipParam, ClipRef, Command, Identity, Session, SongPosition,
    MAX_TRACKS,
};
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
        Self::playing(name, budget, FRAMES, song)
    }

    /// `frames` フレームの雑音を使う曲 `song` を開いて、読み込み終えたところ。
    fn playing(name: &str, budget: u64, frames: usize, song: fn(&[u8]) -> Session) -> Self {
        let dir = aoto_cases::Folder::new(name);
        let mut state = 5_u32;
        let noise = std::iter::repeat_with(|| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_le_bytes()[3]
        });
        let samples: Vec<u8> = noise.take(frames * 2).collect();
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
    assert_eq!(parting(&expected, &found), None);
    for rig in [&whole, &long] {
        rig.run(&Request::AudioRestart {
            refused: aoto_ipc::Expected::default(),
        });
    }
    let (expected, found) = (whole.play(20), long.play(20));
    assert!(expected.iter().any(|own| *own != 0.0));
    assert_eq!(parting(&expected, &found), None);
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
    drop(reading);
    // `show` にも、画面に届く音声の状態にも、同じものが出る。届くのは、変わったとき。
    rig.tick();
    let seen = handle(&rig.state, &Request::Show)
        .expect("show")
        .long_sounds;
    assert_eq!(seen.drive, aoto_ipc::LongDrive::Answers);
    let [own] = &seen.troubles[..] else {
        panic!("{seen:?}")
    };
    assert_eq!(own.name, "long.wav");
    assert_eq!(own.unread, Some(SampleStatus::Missing));
    let status = rig.state.audio().status();
    assert_eq!(status.long_sounds, seen);
    rig.tick();
    assert_eq!(
        rig.state.audio().status().serial,
        status.serial,
        "変わらない"
    );
}

/// 2 つの音が、初めて違うところ (何番めのサンプルか)。
fn parting(expected: &[f32], found: &[f32]) -> Option<usize> {
    assert_eq!(expected.len(), found.len());
    (0..expected.len()).find(|at| expected[*at].to_bits() != found[*at].to_bits())
}

/// 曲の 12 秒めの配置 (24 拍から) の途中へ跳ぶか、それを再生位置の真下へ動かす。どちらも、先に貸してあるところではない。
fn jumps() -> [Command; 2] {
    let at = SongPosition::Beats;
    [
        Command::TransportSeek { position: at(24.5) },
        Command::ArrangeMove {
            track: 1.into(),
            placement: 2.into(),
            start: at(5.0),
            to_track: None,
        },
    ]
}

/// 曲の頭の配置が鳴り終わって、どこにも音のない 6 拍めの手前 (5.6 拍) まで進める。
fn both(name: &str) -> [Rig; 2] {
    let rigs = [
        (format!("{name}-whole"), SAMPLE_BUDGET_BYTES),
        (name.to_owned(), 0),
    ];
    rigs.map(|(name, budget)| {
        let rig = Rig::new(&name, budget);
        rig.run(&Request::dispatch(Command::TransportStart));
        rig.play(280);
        rig
    })
}

fn late(rig: &Rig) -> u64 {
    let sounds = rig.state.audio().long_sounds();
    let reading = sounds.reading();
    reading.troubles().map(|own| own.1.late).sum()
}

/// 遠くへ跳んでも、頼んだときに読み始めている。次のコールバックより先に読めれば、まるごとの音と 1 ビットも違わず、遅れも数えない。
/// 刻みは待たない。
#[test]
fn a_jump_asks_for_its_pieces_before_the_engine_gets_there() {
    for (n, jump) in jumps().into_iter().enumerate() {
        let [whole, long] = both(&format!("long-jump-{n}"));
        for rig in [&whole, &long] {
            rig.run(&Request::dispatch(jump.clone()));
        }
        let sounds = long.state.audio().long_sounds();
        // 1 つめと 2 つめに読むのが、跳んだ先のもの。
        for _ in 0..2 {
            assert!(sounds.step().expect("goes on").is_zero(), "{n}");
        }
        let pump = |rig: &Rig| rig.mock.pump(BLOCK).expect("a stream");
        for block in 0..4 {
            let (expected, found) = (pump(&whole), pump(&long));
            assert!(expected.iter().any(|own| *own != 0.0), "{n}: {block}");
            assert_eq!(parting(&expected, &found), None, "{n}: {block}");
        }
        assert_eq!(late(&long), 0, "{n}");
    }
}

/// 読むのが遅ければ、そのあいだだけ無音で、そのぶんを数える。届いたら、先に見て消してあった 5 ms のあとで、5 ms かけて立ち上がり、曲と合った
/// 位置から、まるごとの音と同じになる。
#[test]
fn a_jump_with_a_slow_reader_is_silent_until_the_piece_is_there() {
    const SLOW: usize = 3;
    for (n, jump) in jumps().into_iter().enumerate() {
        let [whole, long] = both(&format!("long-slow-{n}"));
        for rig in [&whole, &long] {
            rig.run(&Request::dispatch(jump.clone()));
        }
        let pump = |rig: &Rig| rig.mock.pump(BLOCK).expect("a stream");
        for block in 0..SLOW {
            pump(&whole);
            assert!(pump(&long).iter().all(|own| *own == 0.0), "{n}: {block}");
        }
        let sounds = long.state.audio().long_sounds();
        while sounds.step().expect("goes on").is_zero() {}
        let (expected, found) = (pump(&whole), pump(&long));
        let (quiet, whole_from) = (239 * 2, 480 * 2);
        assert!(found[..quiet].iter().all(|own| *own == 0.0), "{n}");
        for (found, expected) in found.iter().zip(&expected) {
            assert!(found.abs() <= expected.abs(), "{n}");
        }
        assert_eq!(
            parting(&expected[whole_from..], &found[whole_from..]),
            None,
            "{n}"
        );
        let (expected, found) = (pump(&whole), pump(&long));
        assert_eq!(parting(&expected, &found), None, "{n}");
        while sounds.step().expect("goes on").is_zero() {}
        assert_eq!(late(&long), (SLOW * BLOCK) as u64, "{n}");
        long.tick();
        let seen = handle(&long.state, &Request::Show)
            .expect("show")
            .long_sounds;
        assert_eq!(seen.troubles[0].late_ms, 30, "{n}");
        assert_eq!(seen.troubles[0].unread, None, "{n}");
    }
}

/// 跳んだら、休んでいるスレッドも、いま休もうとしているスレッドも、すぐ読み始める。1 度呼べば、1 度だけ。
#[test]
fn a_jump_wakes_the_reader() {
    let rig = Rig::new("long-wakes", 0);
    rig.run(&Request::dispatch(Command::TransportStart));
    rig.play(5);
    let sounds = rig.state.audio().long_sounds();
    let rest = |pause| {
        let began = std::time::Instant::now();
        sounds.rest(pause);
        began.elapsed() < pause
    };
    let long = std::time::Duration::from_secs(20);
    let short = std::time::Duration::from_millis(1);
    // 刻みのぶん。
    rest(short);
    assert!(!rest(short));
    let [jump, _] = jumps();
    rig.run(&Request::dispatch(jump.clone()));
    assert!(rest(long));
    assert!(!rest(short));
    std::thread::scope(|scope| {
        let resting = scope.spawn(|| rest(long));
        rig.run(&Request::dispatch(jump));
        assert!(resting.join().expect("rests"));
    });
}

/// 塊の終わり近くから 4 オクターブ上で始まるクリップは、次の塊まで 0.04 秒しかない。鳴っているあいだの休みが長いと遅れ、短ければ遅れない。
/// 止まっているあいだは、長く休む。
#[test]
fn the_reader_looks_often_only_while_something_plays() {
    let fast = |name: &str, budget| {
        let rig = Rig::new(name, budget);
        let view = handle(&rig.state, &Request::Show).expect("show");
        let clip = aoto_core::ClipRef::Clip {
            clip: view.project.tracks[0].song[1].clip.id,
        };
        for command in [
            Command::ClipSetSound {
                track: 1.into(),
                scene: clip,
                param: aoto_core::ClipParam::Transpose,
                value: 48.0,
            },
            Command::ClipSetStart {
                track: 1.into(),
                scene: clip,
                frame: 3 * PIECE_FRAMES as u64 - 300,
            },
            // 刻みの、すぐあとで始まる。
            Command::ArrangeMove {
                track: 1.into(),
                placement: 2.into(),
                start: SongPosition::Beats(4.002),
                to_track: None,
            },
        ] {
            rig.run(&Request::dispatch(command));
        }
        rig.tick();
        rig
    };
    let pause = |rig: &Rig| rig.state.audio().long_sounds().step().expect("goes on");
    let [whole, often, seldom] = [
        ("long-fast-whole", SAMPLE_BUDGET_BYTES),
        ("long-fast-often", 0),
        ("long-fast-seldom", 0),
    ]
    .map(|(name, budget)| fast(name, budget));
    assert_eq!(pause(&often).as_millis(), 50, "止まっている");
    for rig in [&whole, &often, &seldom] {
        rig.run(&Request::dispatch(Command::TransportStart));
        rig.tick();
    }
    assert!(pause(&often).as_millis() <= 10, "鳴っている");
    let expected = whole.play(240);
    let mut found = Vec::new();
    for _ in 0..240 {
        found.extend(often.play(1));
    }
    assert_eq!(parting(&expected, &found), None);
    assert_eq!(late(&often), 0);
    seldom.play(240);
    assert!(late(&seldom) > 0, "50 ms ごとでは、間に合わない");
    often.run(&Request::dispatch(Command::TransportStop));
    often.tick();
    assert_eq!(pause(&often).as_millis(), 50, "止めた");
}

/// 違うところから始まる、スロットのクリップの上限 (`aoto-app/src/samples.rs`)。
const PLACES: usize = 48;
/// +24 半音で 2 拍 (1 秒) に読む長さ: 4 倍の速さなので、4 秒。
const TURN_FRAMES: usize = 4 * 48_000;

/// どのトラックでも、2 拍のクリップが +24 半音で鳴り、2 拍ごとに頭へ戻る。読むところは、`PLACES` か所で重ならない。
fn many(bytes: &[u8]) -> Session {
    let mut commands = vec![
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::AssetAdd {
            source: Box::new(AssetSource {
                name: "long.wav".to_owned(),
                content: Identity::of(bytes),
                channels: 1,
                sample_rate: 48_000,
                frames: (PLACES * TURN_FRAMES) as u64,
            }),
        },
    ];
    for track in 1..=MAX_TRACKS {
        let place = (track - 1) % PLACES;
        let (track, scene) = (track.into(), ClipRef::from(1));
        commands.extend([
            Command::AudioTrackAdd {
                name: "L".to_owned(),
            },
            Command::ClipSetAudio {
                track,
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            },
            Command::ClipSetLength {
                track,
                scene,
                beats: 2.0,
            },
            Command::ClipSetStart {
                track,
                scene,
                frame: (place * TURN_FRAMES) as u64,
            },
            Command::ClipSetSound {
                track,
                scene,
                param: ClipParam::Transpose,
                value: 24.0,
            },
        ]);
    }
    let mut session = Session::default();
    for command in commands {
        session.dispatch(&command).expect("command");
    }
    session
}

/// 上限の 64 本が +24 半音で鳴り、2 拍ごとに頭へ戻っても、1 フレームも欠けない (#143)。読む手は、50 ms に 32 個まで: 塊 1 つに
/// 1.6 ms かかるドライブでも足りる。
#[test]
fn every_track_two_octaves_up_back_to_its_head_each_second_misses_nothing() {
    let rig = Rig::playing("long-many", 0, PLACES * TURN_FRAMES, many);
    let sounds = rig.state.audio().long_sounds();
    let tick = || {
        rig.clock.fetch_add(50, Ordering::SeqCst);
        rig.state.tick_audio();
        for _ in 0..32 {
            if !sounds.step().expect("goes on").is_zero() {
                break;
            }
        }
    };
    // 鳴らす前に、頭が貸してある。
    for _ in 0..8 {
        tick();
        rig.mock.pump(BLOCK).expect("a stream");
    }
    let launch = Request::dispatch(Command::SceneLaunch { scene: 1.into() });
    assert_eq!(rig.run(&launch), SampleStatus::Streamed);
    // 4 拍と少し: 頭へ 2 度戻る。
    let mut loud = 0;
    for block in 0..215 {
        if block % 5 == 0 {
            tick();
        }
        let out = rig.mock.pump(BLOCK).expect("a stream");
        loud += usize::from(out.iter().any(|own| own.abs() > 0.1));
    }
    assert_eq!(late(&rig), 0);
    assert!(loud > 210, "{loud}");
}
