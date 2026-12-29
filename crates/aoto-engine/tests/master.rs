//! マスターのデバイスチェーン (`docs/architecture.md`「マスターのデバイス」): マスターの音量のあと、メーターの前。
//! ブロックの切り方・黙ったあと・確保しないことは、ほかのチェーンと一緒に `tests/dynamics.rs`・`routing.rs`・`realtime.rs` が見る。

#![cfg(test)]

use aoto_core::{
    AssetSource, ClipParam, ClipRef, Command, DeviceId, DeviceKind, Generation, Host, HostRef,
    Identity, LaunchQuantize, MixParam, ParamId, ParamValue, SampleRate, Session, SongPosition,
};
use aoto_engine::meters::{Board, Reading};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::route::{key_waits, max_compensation_frames};
use aoto_engine::{render_offline, Engine};
use aoto_pcm::{Loader, Samples, Shelf, SoundKey};
use proptest::prelude::*;

const RATE: u32 = 48_000;
const MASTER: HostRef = Host::Master;
const TRACKS: usize = 3;

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn insert(track: impl Into<HostRef>, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

fn set(device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: MASTER,
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn remove(device: usize) -> Command {
    Command::DeviceRemove {
        track: MASTER,
        device: device.into(),
    }
}

fn key(device: usize, source: usize) -> Command {
    Command::DeviceSetKey {
        track: MASTER,
        device: device.into(),
        source: Some(source.into()),
    }
}

fn mute(track: usize, muted: bool) -> Command {
    Command::TrackSetMute {
        track: track.into(),
        muted,
    }
}

fn volume(volume_db: f32) -> Command {
    Command::MasterSetVolume { volume_db }
}

fn click(enabled: bool) -> Command {
    Command::MetronomeSetEnabled { enabled }
}

/// 音源だけのトラック `TRACKS` 本と、シーン 3 つ (3 つめは空)。シーン 1 が鳴っている。
fn band() -> Session {
    let name = || "x".to_owned();
    let mut commands = vec![Command::LaunchSetQuantize {
        quantize: LaunchQuantize::None,
    }];
    commands.extend((0..3).map(|_| Command::SceneAdd { name: name() }));
    for track in 1..=TRACKS {
        commands.push(Command::TrackAdd { name: name() });
        commands.extend((0..4).map(|_| Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }));
        for scene in 1..=2usize {
            commands.push(Command::ClipSet {
                track: track.into(),
                scene: scene.into(),
                name: name(),
            });
            let low = u8::try_from(30 * scene + 5 * track).expect("a pitch");
            commands.extend([(0.0, 0.9), (1.0, 0.4), (1.5, 2.0)].map(|(start, length)| {
                Command::NoteAdd {
                    track: track.into(),
                    scene: scene.into(),
                    pitch: low,
                    start,
                    length,
                    velocity: 110,
                }
            }));
        }
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    edited(&Session::default(), &commands)
}

/// オーディオトラックの番号 ([`with_loop`])。
const AUDIO: usize = TRACKS + 1;

/// [`band`] に、オーディオトラックを足したものと、その音。大きさがいっぱいまで振れる、左右の違うループが、シーン 1 と 2 で鳴る。
fn with_loop() -> (Session, Samples) {
    let swing = |at: f64| at.sin() * (at * 0.01).cos();
    let wave: Vec<f64> = (0..9_000u32)
        .flat_map(|n| [0.21, 0.034].map(|turn| swing(f64::from(n) * turn)))
        .collect();
    let mut loader = Loader::new(9_000, 2, SampleRate::clamped(RATE)).expect("memory");
    loader.push(&wave);
    let pcm = loader.finish().expect("sound");
    let source = AssetSource {
        name: "loop.wav".to_owned(),
        content: Identity::from_digest(1 << 24, [1; 32]),
        channels: 2,
        sample_rate: RATE,
        frames: 9_000,
    };
    let key = SoundKey::from(&source);
    let mut shelf = Shelf::new(1 << 30);
    let room = shelf.reserve(pcm.bytes()).expect("room");
    shelf.insert(room, source.content, pcm).expect("its room");
    let mut commands = vec![
        Command::AssetAdd {
            source: Box::new(source),
        },
        Command::AudioTrackAdd {
            name: "loop".to_owned(),
        },
    ];
    for scene in 1..=2usize {
        commands.extend([
            Command::ClipSetAudio {
                track: AUDIO.into(),
                scene: scene.into(),
                asset: 1.into(),
                name: None,
            },
            Command::ClipSetLoopEnabled {
                track: AUDIO.into(),
                scene: scene.into(),
                enabled: true,
            },
        ]);
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    (edited(&band(), &commands), shelf.lend([key]))
}

/// アプリと同じに、1 つの [`Planner`] で続けて作った計画を鳴らすもの。
struct Player {
    engine: Engine,
    planner: Planner,
    /// オーディオクリップの音。
    samples: Samples,
}

impl Player {
    fn new() -> Self {
        Self {
            engine: Engine::new(RATE),
            planner: Planner::new(RATE),
            samples: Samples::NONE,
        }
    }

    fn with(samples: &Samples) -> Self {
        Self {
            samples: samples.clone(),
            ..Self::new()
        }
    }

    fn plan(&mut self, session: &Session) -> RenderPlan {
        self.planner
            .plan_with(
                Generation::FIRST,
                session.project(),
                session.runtime(),
                &self.samples,
            )
            .expect("room")
    }

    fn play(&mut self, session: &Session, frames: usize) -> Vec<f32> {
        let plan = self.plan(session);
        let mut out = vec![0.0; frames * 2];
        self.engine.render(&plan, &mut out);
        out
    }

    fn reading(&self) -> Reading {
        let board = Board::default();
        self.engine.publish_meters(&board);
        board.read().expect("published")
    }
}

fn once(session: &Session, frames: usize) -> Vec<f32> {
    Player::new().play(session, frames)
}

fn latency(session: &Session) -> usize {
    Player::new().plan(session).latency_frames() as usize
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|x| x.to_bits()).collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

fn device(session: &Session, at: usize) -> DeviceId {
    session.project().master.devices[at].id
}

/// 天井 `ceiling` dB のリミッターを、マスターの最後に挿す。
fn limiter(at: usize, ceiling: f32) -> [Command; 2] {
    [
        insert(MASTER, at, DeviceKind::Limiter),
        set(at, ParamId::LimCeilingDb, ceiling),
    ]
}

/// 天井を、出力の 32-bit の数に丸めたもの。
#[expect(clippy::cast_possible_truncation, reason = "出力の数に丸める")]
fn ceiling_of(db: f32) -> f32 {
    10f64.powf(f64::from(db) / 20.0) as f32
}

/// 音の編集 (マスターのデバイスは、天井を守るもののほかは触る)。
fn motion() -> impl Strategy<Value = Command> {
    let track = || 1usize..=AUDIO;
    let mix = |track: usize, param, value| Command::TrackSetMix {
        track: track.into(),
        param,
        value,
    };
    prop_oneof![
        4 => (-20.0f32..6.0).prop_map(volume),
        3 => (track(), -20.0f32..6.0).prop_map(move |(t, db)| mix(t, MixParam::VolumeDb, db)),
        1 => (track(), -1.0f32..1.0).prop_map(move |(t, pan)| mix(t, MixParam::Pan, pan)),
        3 => (track(), any::<bool>()).prop_map(|(t, muted)| mute(t, muted)),
        1 => (track(), any::<bool>()).prop_map(|(t, soloed)| Command::TrackSetSolo {
            track: t.into(), soloed,
        }),
        3 => (1usize..=3).prop_map(|scene| Command::SceneLaunch { scene: scene.into() }),
        1 => Just(Command::TransportStop),
        2 => Just(Command::TransportStart),
        1 => (0.0f64..4.0).prop_map(|at| Command::TransportSeek { position: SongPosition::Beats(at) }),
        2 => (track(), prop::sample::select(&[DeviceKind::Gain, DeviceKind::Drive, DeviceKind::Saturator, DeviceKind::Delay][..]))
            .prop_map(|(t, kind)| insert(t, 2, kind)),
        2 => (-20.0f32..24.0).prop_map(|db| set(1, ParamId::GainDb, db)),
        1 => any::<bool>().prop_map(|bypassed| Command::DeviceSetBypass {
            track: MASTER, device: 1.into(), bypassed,
        }),
        1 => track().prop_map(|source| key(2, source)),
        1 => (1usize..=2, -12.0f32..12.0).prop_map(|(scene, value)| Command::ClipSetSound {
            track: AUDIO.into(), scene: ClipRef::from(scene), param: ClipParam::GainDb, value,
        }),
        1 => prop::sample::select(&[DeviceKind::Gain, DeviceKind::Drive, DeviceKind::Delay][..])
            .prop_map(|kind| insert(AUDIO, 1, kind)),
        1 => (-60.0f32..0.0).prop_map(|db| set(2, ParamId::CompThresholdDb, db)),
        1 => (0.0f32..36.0).prop_map(|db| set(3, ParamId::LimInputDb, db)),
        1 => (1.0f32..500.0).prop_map(|ms| set(3, ParamId::LimReleaseMs, ms)),
        4 => (1usize..=4, 1usize..=4).prop_map(|(from, to)| Command::DeviceMove {
            track: MASTER, device: from.into(), position: to, chain: None }),
        2 => (1usize..=3, prop::sample::select(&[DeviceKind::Gain, DeviceKind::Saturator, DeviceKind::Limiter][..]))
            .prop_map(|(at, kind)| insert(MASTER, at, kind)),
        1 => (1usize..=4).prop_map(remove),
        1 => (-20.0f32..0.0).prop_map(|db| Command::DeviceSetParam {
            // 最後のリミッターの天井 (場所は、実行するときに決める)。
            track: MASTER, device: usize::MAX.into(), param: ParamId::LimCeilingDb, value: db.into(),
        }),
    ]
}

/// `command` を、いまの `session` に合わせる: 最後のリミッターは、動かさず、抜かず、バイパスせず、うしろに何も置かない。
fn fitted(session: &Session, command: &Command) -> Option<Command> {
    let count = session.project().master.devices.len();
    let last = count.into();
    let harmless = match command {
        Command::DeviceMove {
            track: Host::Master,
            device,
            position,
            ..
        } => *device != last && *position < count,
        Command::DeviceInsert {
            track: Host::Master,
            position,
            ..
        } => *position <= count,
        Command::DeviceRemove {
            track: Host::Master,
            device,
        }
        | Command::DeviceSetBypass {
            track: Host::Master,
            device,
            ..
        } => *device != last,
        _ => true,
    };
    let mut command = command.clone();
    if let Command::DeviceSetParam { device, .. } = &mut command {
        if *device == usize::MAX.into() {
            *device = last.into();
        }
    }
    harmless.then_some(command)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// マスターの最後のリミッターは、音量を動かしても、ミュートしても、シーンを替えても、手前のデバイスを触っても、並べ替えても、
    /// それをいくつ 1 つの計画にまとめても、出力のどのサンプルでも天井を守る (フレームごとの天井は `chain/ceiling.rs` が見る)。メトロノームは、そのあとで足す: 出力は、守られた音とクリックの和にちょうどなり、クリックは
    /// リミッターにもメーターにも届かない。
    #[test]
    fn a_limiter_on_the_master_holds_its_ceiling_on_every_sample_of_the_song(
        ceiling in -12.0f32..0.0,
        steps in prop::collection::vec((prop::collection::vec(motion(), 1..5), 1usize..2_000), 1..24),
    ) {
        let (band, samples) = with_loop();
        let mut session = edited(&band, &[
            insert(MASTER, 1, DeviceKind::Gain),
            insert(MASTER, 2, DeviceKind::Compressor),
        ]);
        session = edited(&session, &limiter(3, ceiling));
        let silenced = |session: &Session| {
            let commands: Vec<Command> = (1..=AUDIO)
                .map(|t| mute(t, true))
                .chain((1..=AUDIO).map(|t| Command::TrackSetSolo { track: t.into(), soloed: false }))
                .chain([click(true)])
                .collect();
            edited(session, &commands)
        };
        // 天井を動かすと、`LimCeilingDb` の時間 (20 ms まで) かけて着く。着くまでは、通ってきたいちばん高い天井で見る。
        let mut most = ceiling_of(ceiling);
        // メーターは直近 0.4 秒のピークなので、天井を下げる前の音も、まだ映る。
        let mut highest = most;
        let (mut plain, mut clicked, mut clicks) = (Player::with(&samples), Player::with(&samples), Player::with(&samples));
        for (command, frames) in &steps {
            for command in command {
                if let Some(command) = fitted(&session, command) {
                    let _ = session.dispatch(&command);
                }
            }
            let last = session.project().master.devices.len() - 1;
            let Some(ParamValue::Number(top)) =
                session.project().master.devices[last].settings.get(ParamId::LimCeilingDb)
            else {
                panic!("the last device is the limiter");
            };
            most = most.max(ceiling_of(top));
            highest = highest.max(most);
            let song = plain.play(&session, *frames);
            prop_assert!(peak(&song) <= most, "{:?}: {} > {most}", command, peak(&song));
            let both = clicked.play(&edited(&session, &[click(true)]), *frames);
            let alone = clicks.play(&silenced(&session), *frames);
            for ((song, click), both) in song.iter().zip(&alone).zip(&both) {
                prop_assert!((song + click - both).abs() <= 1e-6, "{command:?}");
            }
            let (one, other) = (plain.reading(), clicked.reading());
            prop_assert_eq!(one.master(), other.master());
            prop_assert!(peak(&one.master().peak) <= highest);
            let limiter = device(&session, last);
            prop_assert_eq!(one.reduction_db(limiter), other.reduction_db(limiter));
            if *frames >= 960 {
                most = ceiling_of(top);
            }
        }
    }
}

/// オーディオクリップの音も、マスターのチェーンに届き、天井で止まる。オーディオトラックは、ほかのトラックと同じに、マスターの鍵になる。
#[test]
fn an_audio_clip_reaches_the_master_and_can_key_it() {
    let (band, samples) = with_loop();
    let alone: Vec<Command> = (1..=TRACKS).map(|track| mute(track, true)).collect();
    let alone = edited(&band, &alone);
    let play = |session: &Session| {
        let mut player = Player::with(&samples);
        let heard = player.play(session, 20_000);
        (heard, player.reading())
    };
    let loud = peak(&play(&alone).0);
    assert!(loud > 0.5, "{loud}");
    let held = edited(&alone, &limiter(1, -12.0));
    let heard = peak(&play(&held).0);
    let most = ceiling_of(-12.0);
    assert!(heard <= most && heard > most * 0.99, "{heard}");

    // ループだけを鍵にすると、ループが鳴っているあいだだけ下がる。
    let keyed = [
        insert(MASTER, 1, DeviceKind::Compressor),
        set(1, ParamId::CompThresholdDb, -30.0),
        key(1, AUDIO),
    ];
    let keyed = edited(&band, &keyed);
    let silent = Command::TrackStop {
        track: AUDIO.into(),
    };
    let reduced = |session: &Session| play(session).1.reduction_db(device(session, 0));
    assert!(reduced(&keyed) > 6.0);
    assert_eq!(reduced(&edited(&keyed, &[silent])), 0.0);
}

/// リミッターがなければ、0 dB を超える音はそのまま出る。挿せば、マスターの音量で押し込んだ音も、天井で止まる。
#[test]
fn the_ceiling_is_held_after_the_master_volume_and_only_when_asked_for() {
    let loud = edited(&band(), &[volume(6.0)]);
    assert!(peak(&once(&loud, 20_000)) > 1.0);
    let held = edited(&loud, &limiter(1, -1.0));
    let heard = peak(&once(&held, 20_000));
    let most = ceiling_of(-1.0);
    assert!(heard <= most && heard > most * 0.99, "{heard}");
}

/// 何も挿していないマスターは、和に触らない。挿して抜いたあとも、つなぎ終えれば、挿したことのないエンジンと 1 ビットも違わない。
#[test]
fn a_master_that_holds_nothing_changes_nothing() {
    let session = edited(&band(), &[volume(3.0)]);
    let reference = once(&session, 60_000);
    let with = edited(
        &session,
        &[
            insert(MASTER, 1, DeviceKind::Eq),
            set(1, ParamId::EqBell1Db, 9.0),
        ],
    );
    let without = edited(&with, &[remove(1)]);
    let mut player = Player::new();
    let mut heard = player.play(&session, 10_000);
    heard.extend(player.play(&with, 10_000));
    heard.extend(player.play(&without, 40_000));
    let part = |sound: &[f32], from: usize, to: usize| bits(&sound[from * 2..to * 2]);
    assert_eq!(part(&heard, 0, 10_000), part(&reference, 0, 10_000));
    assert_ne!(
        part(&heard, 12_000, 20_000),
        part(&reference, 12_000, 20_000)
    );
    // 挿し抜きのつなぎ (5 ms) のあと。
    assert_eq!(
        part(&heard, 21_000, 60_000),
        part(&reference, 21_000, 60_000)
    );
}

/// マスターのデバイスは、マスターの音量のあと: 音量を下げると、コンプレッサーが下げる量も減る。
#[test]
fn the_devices_hear_the_sound_after_the_master_volume() {
    let reduced = |db: f32| {
        let session = edited(
            &band(),
            &[
                insert(MASTER, 1, DeviceKind::Compressor),
                set(1, ParamId::CompThresholdDb, -20.0),
                volume(db),
            ],
        );
        let mut player = Player::new();
        player.play(&session, 12_000);
        player.reading().reduction_db(device(&session, 0))
    };
    assert!(reduced(0.0) > 3.0, "{}", reduced(0.0));
    assert_eq!(reduced(-60.0), 0.0);
}

/// マスターのデバイスの遅れは、全体の遅れに足され、曲の音も書き出しも、そのぶんずれるだけ。メトロノームも一緒に遅れる。
#[test]
fn the_latency_of_the_master_is_reported_and_everything_stays_aligned() {
    let late = [
        insert(MASTER, 1, DeviceKind::Saturator),
        set(1, ParamId::SatMix, 0.0),
    ];
    let plain = band();
    let moved = edited(&plain, &late);
    assert_eq!((latency(&plain), latency(&moved)), (0, 38));
    // トラックの遅れにも足される。
    assert_eq!(
        latency(&edited(&moved, &[insert(1, 2, DeviceKind::Saturator)])),
        76
    );
    for clicking in [false, true] {
        let [plain, moved] = [&plain, &moved].map(|session| edited(session, &[click(clicking)]));
        let (reference, heard) = (once(&plain, 30_000), once(&moved, 30_038));
        assert_eq!(peak(&heard[..76]), 0.0);
        assert!(bits(&heard[76..]) == bits(&reference), "click: {clicking}");
    }
    let [reference, exported] = [&plain, &moved]
        .map(|session| render_offline(session.project(), session.runtime(), RATE, 20_000));
    assert!(
        bits(&reference) == bits(&exported),
        "書き出しがずれています"
    );
}

/// マスターのコンプレッサーの鍵は、鍵のトラックと同じ拍の音で測る: 鳴っているのが鍵のトラックだけなら、自分の入力を鍵にするのと
/// 同じ音。鍵のトラックに遅いデバイスがあっても、ほかのトラックが遅くても、待つことはない。
#[test]
fn a_key_on_the_master_meets_the_same_beat_and_never_waits() {
    let compress = [
        insert(MASTER, 1, DeviceKind::Compressor),
        set(1, ParamId::CompThresholdDb, -40.0),
        set(1, ParamId::CompRatio, 20.0),
        mute(2, true),
        mute(3, true),
    ];
    let own = edited(&band(), &compress);
    let aligned = |session: &Session| {
        let late = latency(session);
        once(session, 30_000 + late).split_off(late * 2)
    };
    let late = |track: usize| {
        [
            insert(track, 2, DeviceKind::Saturator),
            Command::DeviceSetParam {
                track: track.into(),
                device: 2.into(),
                param: ParamId::SatMix,
                value: 0.0.into(),
            },
        ]
    };
    for more in [vec![], late(1).to_vec(), late(2).to_vec()] {
        let keyed = edited(&own, &[vec![key(1, 1)], more].concat());
        // 鍵は丸める前の音、自分の入力は 32-bit に丸めた和なので、そのぶんだけ違う。
        let pairs = aligned(&keyed).into_iter().zip(aligned(&own));
        let apart = pairs.fold(0.0f32, |most, (a, b)| most.max((a - b).abs()));
        assert!(apart < 1e-6, "{apart}");
        let waits = key_waits(keyed.project(), SampleRate::clamped(RATE));
        assert_eq!(waits, [(device(&keyed, 0), 0)]);
    }
    // 聞こえないトラックでも、鍵になる。
    let ducked = edited(&own, &[key(1, 2)]);
    assert_ne!(bits(&aligned(&ducked)), bits(&aligned(&own)));
    let mut player = Player::new();
    player.play(&ducked, 10_000);
    assert!(player.reading().reduction_db(device(&ducked, 0)) > 6.0);
}

fn hall() -> [Command; 3] {
    [
        insert(MASTER, 1, DeviceKind::Reverb),
        set(1, ParamId::ReverbMix, 1.0),
        set(1, ParamId::ReverbSize, 0.3),
    ]
}

/// マスターの残響は、曲を止めたあとも鳴り、消えれば仕事が終わる。鳴らし直した音に、前の余韻は残らない。
#[test]
fn the_tail_on_the_master_rings_out_and_then_leaves_nothing() {
    let playing = edited(&band(), &hall());
    let stopped = edited(&playing, &[Command::TransportStop]);
    let mut player = Player::new();
    player.play(&playing, 20_000);
    let tail = player.play(&stopped, 4_000);
    assert!(peak(&tail[2_000..]) > 1e-3, "余韻が切れました");
    player.play(&stopped, RATE as usize * 20);
    assert_eq!(peak(&player.play(&stopped, 1_000)), 0.0);
    // 黙ったあとなので、動かした音量も、途中なしで効く。
    let again = edited(
        &stopped,
        &[
            volume(-6.0),
            Command::TransportSeek {
                position: SongPosition::Beats(0.0),
            },
            Command::SceneLaunch { scene: 1.into() },
        ],
    );
    assert!(
        bits(&player.play(&again, 20_000)) == bits(&once(&again, 20_000)),
        "前の余韻が残っています"
    );
}

/// 頭に戻したエンジンと、消して戻したデバイスは、前の音を覚えていない (消したことがエンジンに届かなくても)。
#[test]
fn a_reset_or_a_deletion_leaves_nothing_of_the_devices_on_the_master() {
    let playing = edited(&band(), &hall());
    let mut player = Player::new();
    let first = player.play(&playing, 20_000);
    player.engine.reset();
    assert!(
        bits(&player.play(&playing, 20_000)) == bits(&first),
        "reset"
    );

    let stopped = edited(&playing, &[Command::TransportStop]);
    let gone = edited(&stopped, &[remove(1)]);
    let back = edited(&gone, &[Command::Undo]);
    for seen in [true, false] {
        let mut player = Player::new();
        player.play(&playing, 20_000);
        assert!(peak(&player.play(&stopped, 1_000)) > 1e-3);
        if seen {
            player.play(&gone, 2_000);
        }
        let heard = player.play(&back, 6_000);
        // 消したものは、つなぎ (5 ms) のあいだに消える。
        assert_eq!(peak(&heard[1_000..]), 0.0, "seen: {seen}");
    }
}

/// メーターの置き場は、トラックもマスターも満杯で足りる。
#[test]
fn a_full_house_with_a_full_master_reports_every_reduction() {
    let mut commands = Vec::new();
    for _ in TRACKS..aoto_core::MAX_TRACKS {
        commands.push(Command::TrackAdd {
            name: "x".to_owned(),
        });
    }
    let hosts = (1..=aoto_core::MAX_TRACKS)
        .map(HostRef::from)
        .chain([MASTER]);
    // 新しいトラックには、もうエフェクトが 4 つある。音を下げないので、抜いて、リミッターで満たす。
    commands.extend((TRACKS + 1..=aoto_core::MAX_TRACKS).flat_map(|track| {
        (0..4).map(move |_| Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        })
    }));
    let mut session = edited(&band(), &commands);
    for host in hosts {
        while session
            .dispatch(&insert(
                host,
                1 + usize::from(host != MASTER),
                DeviceKind::Limiter,
            ))
            .is_ok()
        {}
    }
    let last = aoto_core::MAX_EFFECTS_PER_TRACK;
    let session = edited(&session, &[set(last, ParamId::LimInputDb, 24.0)]);
    let mut player = Player::new();
    player.play(&session, 12_000);
    let reduced = player.reading().reduction_db(device(&session, last - 1));
    assert!(reduced > 6.0, "{reduced}");
}

/// マスターの、違う鍵を聞くコンプレッサー 2 つを入れ替えても、つなぎのあいだも、それぞれが自分の鍵を聞く: 下げる量は鍵だけで
/// 決まるので、順番が替わっても音は同じ。
#[test]
fn moving_devices_on_the_master_keeps_the_key_of_each() {
    let fast = |at: usize| {
        [
            set(at, ParamId::CompThresholdDb, -50.0),
            set(at, ParamId::CompRatio, 20.0),
            set(at, ParamId::CompAttackMs, 0.05),
        ]
    };
    let mut commands = vec![
        insert(MASTER, 1, DeviceKind::Compressor),
        insert(MASTER, 2, DeviceKind::Compressor),
        key(1, 2),
        key(2, 3),
        mute(2, true),
        mute(3, true),
    ];
    commands.extend([1, 2].into_iter().flat_map(fast));
    let before = edited(&band(), &commands);
    let after = edited(
        &before,
        &[Command::DeviceMove {
            track: MASTER,
            device: 1.into(),
            position: 2,
            chain: None,
        }],
    );
    let mut player = Player::new();
    let mut moved = player.play(&before, 10_000);
    moved.extend(player.play(&after, 10_000));
    let still = once(&before, 20_000);
    assert!(peak(&still) > 1e-4);
    let apart = moved.iter().zip(&still);
    let apart = apart.fold(0.0f32, |most, (a, b)| most.max((a - b).abs()));
    // 鍵を読む位置も、デバイス 1 つぶんの遅れだけ、つなぎながら動く: ビットまでは同じにならない (鍵を取り違えれば 0.04 違う)。
    assert!(apart < 1e-4, "{apart}");
}

/// 鳴っているクリップの、音のないところが長くても、マスターのチェーンは、ブロックの切り方で決まるところでは休まない。
#[test]
fn a_silence_inside_a_song_sounds_the_same_however_the_blocks_are_cut() {
    let ringing = edited(
        &band(),
        &[
            insert(MASTER, 1, DeviceKind::Eq),
            set(1, ParamId::EqBell1Hz, 1000.0),
            set(1, ParamId::EqBell1Db, 24.0),
            set(1, ParamId::EqBell1Q, 2.0),
        ],
    );
    let frames = RATE as usize * 4;
    let whole = once(&ringing, frames);
    for cut in [64, 333] {
        let mut player = Player::new();
        let plan = player.plan(&ringing);
        let mut heard = vec![0.0; frames * 2];
        for block in heard.chunks_mut(cut * 2) {
            player.engine.render(&plan, block);
        }
        assert!(bits(&heard) == bits(&whole), "{cut} フレームずつ");
    }
}

/// いちばん長い遅れ: 遅れを詰めたトラックを上限の数だけ鍵で数珠つなぎにし、その端を、同じように詰めたマスターの鍵にする。
/// クリックをそろえる線は、この長さまで確保してある。
#[test]
fn the_longest_latency_through_the_master_fits_the_reserved_lines() {
    let hosts = (1..=aoto_core::MAX_TRACKS).map(HostRef::from);
    let mut commands: Vec<Command> = (0..aoto_core::MAX_TRACKS)
        .map(|_| Command::GroupAdd {
            name: "x".to_owned(),
        })
        .collect();
    for (at, host) in hosts.chain([MASTER]).enumerate() {
        for _ in 0..aoto_core::MAX_EFFECTS_PER_TRACK {
            commands.push(insert(host, 1, DeviceKind::Compressor));
        }
        commands.extend((at > 0).then(|| Command::DeviceSetKey {
            track: host,
            device: 1.into(),
            source: Some(at.into()),
        }));
    }
    let session = edited(&Session::default(), &commands);
    let bound = max_compensation_frames(SampleRate::clamped(RATE));
    assert_eq!(latency(&session), bound as usize);
}

/// 並べ替えと同時に、末尾のリミッターの天井を下げても、挿しても、バイパスから戻しても、前の並びの音は天井を超えて戻らない。
#[test]
fn a_reorder_together_with_other_changes_stays_under_the_ceiling() {
    let level = |at: usize, db: f32| set(at, ParamId::LimCeilingDb, db);
    let shift = Command::DeviceMove {
        track: MASTER,
        device: 1.into(),
        position: 2,
        chain: None,
    };
    let bypass = |bypassed| Command::DeviceSetBypass {
        track: MASTER,
        device: 3.into(),
        bypassed,
    };
    let start = [
        volume(6.0),
        insert(MASTER, 1, DeviceKind::Gain),
        insert(MASTER, 2, DeviceKind::Gain),
    ];
    let open = [insert(MASTER, 3, DeviceKind::Limiter), level(3, 0.0)];
    let low = [insert(MASTER, 3, DeviceKind::Limiter), level(3, -30.0)];
    let shut = [low.to_vec(), vec![bypass(true)]].concat();
    for (before, after) in [
        (open.to_vec(), vec![shift.clone(), level(3, -30.0)]),
        (vec![], [vec![shift.clone()], low.to_vec()].concat()),
        (shut, vec![shift.clone(), bypass(false)]),
    ] {
        let before = edited(&edited(&band(), &start), &before);
        let after = edited(&before, &after);
        let mut player = Player::new();
        assert!(peak(&player.play(&before, 2_000)) > 0.1);
        let heard = player.play(&after, 4_000);
        // 天井の値も、効き始めも、5 ms (240 フレーム) かけて動く。どのフレームも、というのは `chain/ceiling.rs` が見る。
        let most = peak(&heard[240 * 2..]);
        assert!(
            most <= ceiling_of(-30.0),
            "{most}: {after:?}",
            after = after.project().master
        );
    }
}

/// 左右は、混ざらず、入れ替わらない。
#[test]
fn the_sides_of_the_master_stay_apart() {
    let pan = |track: usize, value: f32| Command::TrackSetMix {
        track: track.into(),
        param: MixParam::Pan,
        value,
    };
    let wide = edited(&band(), &[pan(1, -1.0), pan(2, 1.0), pan(3, 0.4)]);
    let bare = once(&wide, 12_000);
    let sides = |samples: &[f32]| -> [f32; 2] {
        let side = |at: usize| samples.iter().skip(at).step_by(2);
        [0, 1].map(|at| side(at).fold(0.0f32, |most, x| most.max(x.abs())))
    };
    assert_ne!(sides(&bare)[0], sides(&bare)[1]);
    let halved = [
        insert(MASTER, 1, DeviceKind::Gain),
        set(1, ParamId::GainDb, -6.0),
    ];
    let heard = once(&edited(&wide, &halved), 12_000);
    let gain = 10f32.powf(-6.0 / 20.0);
    for (at, (bare, heard)) in bare.iter().zip(&heard).enumerate() {
        assert!((bare * gain - heard).abs() < 1e-6, "{at}: {bare} → {heard}");
    }
}

/// 遅れのあるデバイスを並べ替えた直後に全部を抜いても、つなぎ終えれば、何も挿していないときの音に、ビットまで戻る。
#[test]
fn a_reorder_followed_by_removing_everything_ends_at_the_bare_sound() {
    let held = [
        insert(MASTER, 1, DeviceKind::Gain),
        insert(MASTER, 2, DeviceKind::Saturator),
        limiter(3, -20.0)[0].clone(),
        limiter(3, -20.0)[1].clone(),
    ];
    let full = edited(&band(), &held);
    let shift = Command::DeviceMove {
        track: MASTER,
        device: 3.into(),
        position: 1,
        chain: None,
    };
    let moved = edited(&full, &[shift]);
    let bare = edited(&moved, &[remove(1), remove(1), remove(1)]);
    for gap in [1, 50, 150, 400] {
        let mut player = Player::new();
        let mut heard = player.play(&full, 3_000);
        heard.extend(player.play(&moved, gap));
        heard.extend(player.play(&bare, 6_000));
        let still = once(&bare, 9_000 + gap);
        let settled = (3_000 + gap + 1_000) * 2;
        assert!(bits(&heard[settled..]) == bits(&still[settled..]), "{gap}");
    }
}
