//! 止めたトラックの余韻: 何をすると鳴り終わるまで鳴り、何をすると切れるか (`docs/architecture.md`「余韻」の表)。
//!
//! 表の 1 行に、名前のついたテストが 1 つある。余韻を持つのは、110 Hz・レゾナンス 1 のローパス (止めた瞬間に 0 dBFS を超えている)。

#![cfg(test)]

use aoto_core::{
    ChainPart, Command, DelaySync, DeviceKind, Filter, Generation, HostRef, LaunchQuantize,
    MixParam, ParamId, ParamValue, Session, SongPosition, MAX_GROUP_DEPTH, MAX_RETURNS,
};
use aoto_engine::chain::{TailBound, INAUDIBLE};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{render_offline, Engine};
use proptest::prelude::*;

const RATE: u32 = 48_000;
/// 鳴らしてから止めるまで。
const HEARD: usize = 24_000;
/// 発音の余韻 (5 ms)。
const RELEASE: usize = 240;

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn set(device: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn insert(position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    }
}

fn remove(device: usize) -> Command {
    Command::DeviceRemove {
        track: 1.into(),
        device: device.into(),
    }
}

fn bypass(device: usize, bypassed: bool) -> Command {
    Command::DeviceSetBypass {
        track: 1.into(),
        device: device.into(),
        bypassed,
    }
}

fn launch(scene: usize) -> Command {
    Command::ClipLaunch {
        track: 1.into(),
        scene: scene.into(),
    }
}

const STOP: Command = Command::TransportStop;

fn stop_now() -> Command {
    Command::TrackStopNow { track: 1.into() }
}

fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

/// 音源と `chain` だけのトラック 1 つ。シーン 1 は 8 拍のクリップの頭から 4 拍鳴るノート (120 BPM で 96,000 フレーム)、
/// シーン 2 は何も鳴らないクリップ、シーン 3 は空き。起動は待たない。
fn playing(chain: &[Command]) -> Session {
    let mut commands = vec![Command::TrackAdd {
        name: "Voice".to_owned(),
    }];
    commands.extend(["A", "B", "C"].map(|name| Command::SceneAdd {
        name: name.to_owned(),
    }));
    for scene in [1usize, 2] {
        commands.push(Command::ClipSet {
            track: 1.into(),
            scene: scene.into(),
            name: "Clip".to_owned(),
        });
        commands.push(Command::ClipSetLength {
            track: 1.into(),
            scene: scene.into(),
            beats: 8.0,
        });
    }
    commands.push(Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 45,
        start: 0.0,
        length: 4.0,
        velocity: 110,
    });
    commands.push(Command::LaunchSetQuantize {
        quantize: LaunchQuantize::None,
    });
    commands.push(Command::TempoSet { bpm: 120.0 });
    commands.extend([(); 4].map(|()| remove(2)));
    commands.extend_from_slice(chain);
    commands.push(launch(1));
    edited(&Session::default(), &commands)
}

fn resonant() -> Vec<Command> {
    vec![
        insert(2, DeviceKind::Filter),
        set(2, ParamId::Filter, Filter::Lowpass),
        set(2, ParamId::CutoffHz, 110.0),
        set(2, ParamId::Resonance, 1.0),
    ]
}

fn bell(position: usize, hz: f32, db: f32, q: f32) -> Vec<Command> {
    vec![
        insert(position, DeviceKind::Eq),
        set(position, ParamId::EqBell1Hz, hz),
        set(position, ParamId::EqBell1Db, db),
        set(position, ParamId::EqBell1Q, q),
    ]
}

fn plan_at(session: &Session, rate: u32) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        rate,
    )
}

/// 音を出しているエンジン。
struct Player {
    engine: Engine,
    rate: u32,
}

impl Player {
    fn new(rate: u32) -> Self {
        Self {
            engine: Engine::new(rate),
            rate,
        }
    }

    /// 余韻を待つ長さだけが違うエンジン。
    fn bounded(rate: u32, tail: TailBound) -> Self {
        Self {
            engine: Engine::new(rate).with_tail(tail),
            rate,
        }
    }

    /// `session` にして、`frames` フレームを、`sizes` の大きさのブロックに (繰り返して) 分けて。左右を交互に並べて返す。
    fn hear_in(&mut self, session: &Session, frames: usize, sizes: &[usize]) -> Vec<f32> {
        let mut heard = Vec::new();
        let mut left = frames;
        let mut sizes = sizes.iter().cycle();
        while left > 0 {
            let size = (*sizes.next().expect("sizes")).min(left);
            heard.extend(self.hear_both(session, size));
            left -= size;
        }
        heard
    }

    /// `session` にして、`frames` フレーム。左右を交互に並べて返す。
    fn hear_both(&mut self, session: &Session, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        self.engine.render(&plan_at(session, self.rate), &mut out);
        out
    }

    /// `session` にして、`frames` フレーム。左だけを返す (音源はモノラル)。
    fn hear(&mut self, session: &Session, frames: usize) -> Vec<f32> {
        let out = self.hear_both(session, frames);
        assert!(out.as_chunks::<2>().0.iter().all(|[l, r]| l == r));
        out.iter().copied().step_by(2).collect()
    }
}

/// `before` を鳴らしてから `after` にした、そのあとの音。
fn after(before: &Session, after: &Session, frames: usize) -> Vec<f32> {
    let mut player = Player::new(RATE);
    assert!(peak(&player.hear(before, HEARD)) > 0.1, "前提: 鳴っている");
    player.hear(after, frames)
}

fn peak(samples: &[f32]) -> f64 {
    samples
        .iter()
        .fold(0.0, |peak, x| peak.max(f64::from(x.abs())))
}

/// 最後の、0 でないサンプルの位置と大きさ。
fn last(samples: &[f32]) -> (usize, f64) {
    let at = samples.iter().rposition(|x| *x != 0.0).expect("sound");
    (at, f64::from(samples[at].abs()))
}

/// 余韻は、発音の余韻のあとも続き、聞こえない大きさになってから、ちょうど 0 になる。
#[track_caller]
fn assert_rings_out(heard: &[f32]) {
    assert!(
        peak(&heard[RELEASE..RELEASE + 2_400]) > 0.5,
        "余韻が切れています"
    );
    let (at, level) = last(heard);
    assert!(at + 64 < heard.len(), "鳴り終わっていません ({at})");
    assert!(
        level < INAUDIBLE,
        "{at} フレームめで {level:e} から 0 に飛びました"
    );
}

const LONG: usize = 4 * RATE as usize;

fn rings_out_after(commands: &[Command]) {
    let before = playing(&resonant());
    assert_rings_out(&after(&before, &edited(&before, commands), LONG));
}

// ---- 表: 鳴り終わるまで鳴るもの ----

#[test]
fn a_transport_stop_lets_the_tail_ring_out() {
    rings_out_after(&[STOP]);
}

#[test]
fn a_track_stop_lets_the_tail_ring_out_from_its_boundary() {
    let quantized = Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    };
    let before = edited(&playing(&resonant()), &[quantized]);
    let stopped = edited(&before, &[Command::TrackStop { track: 1.into() }]);
    let mut player = Player::new(RATE);
    player.hear(&before, HEARD - 1_000);
    // 境界 (1 拍め = 24,000 フレーム) までは鳴り続け、そこから余韻だけになる。
    let kept = player.hear(&stopped, 1_000);
    assert!(peak(&kept) > 0.5);
    assert_rings_out(&player.hear(&stopped, LONG));
}

#[test]
fn a_track_stop_now_lets_the_tail_ring_out() {
    rings_out_after(&[stop_now()]);
}

#[test]
fn a_scene_with_an_empty_slot_lets_the_tail_ring_out() {
    rings_out_after(&[Command::SceneLaunch { scene: 3.into() }]);
}

#[test]
fn launching_another_clip_lets_the_tail_ring_out_under_it() {
    let before = playing(&resonant());
    let next = edited(&before, &[launch(2)]);
    let heard = after(&before, &next, LONG);
    assert!(peak(&heard[RELEASE..RELEASE + 2_400]) > 0.5);
    // クリップが鳴っているあいだ、チェーンは切らずに通す: 止めたときの余韻と、終わりまで同じ音。
    let stopped = after(&before, &edited(&before, &[stop_now()]), LONG);
    let (end, _) = last(&stopped);
    assert_eq!(heard[..=end], stopped[..=end]);
}

#[test]
fn a_seek_lets_the_tail_ring_out() {
    // ノートのないところ (クリップの後ろ半分) へ。
    let before = playing(&resonant());
    let heard = after(&before, &edited(&before, &[seek(5.0)]), LONG / 4);
    let stopped = after(&before, &edited(&before, &[stop_now()]), LONG / 4);
    assert_eq!(heard, stopped);
}

#[test]
fn deleting_the_playing_clip_lets_the_tail_ring_out() {
    rings_out_after(&[Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    }]);
}

#[test]
fn a_count_in_after_a_stop_lets_the_tail_ring_out() {
    let before = playing(&resonant());
    let counting = [
        STOP,
        Command::CountInSet { bars: 2 },
        Command::MetronomeSetLevel { db: -60.0 },
        Command::TransportStart,
    ];
    // 2 小節 = 192,000 フレーム。数えているあいだは、余韻とカウントインの音だけ。
    let heard = after(&before, &edited(&before, &counting), LONG);
    assert!(peak(&heard[RELEASE..RELEASE + 2_400]) > 0.5);
    assert!(peak(&heard[LONG - 10_000..]) < 0.01);
}

#[test]
fn muting_closes_the_gate_and_the_tail_goes_on_behind_it() {
    other_track_closes_the_gate(
        &[Command::TrackSetMute {
            track: 1.into(),
            muted: true,
        }],
        &[Command::TrackSetMute {
            track: 1.into(),
            muted: false,
        }],
    );
}

#[test]
fn soloing_another_track_closes_the_gate_and_the_tail_goes_on_behind_it() {
    let solo = |soloed| Command::TrackSetSolo {
        track: 2.into(),
        soloed,
    };
    other_track_closes_the_gate(&[solo(true)], &[solo(false)]);
}

/// 余韻の途中で門を閉じると、門の時間 (5 ms) で無音になり、開くと、閉じなかったのと同じ余韻の続きが聞こえる。
fn other_track_closes_the_gate(close: &[Command], open: &[Command]) {
    let before = edited(
        &playing(&resonant()),
        &[Command::TrackAdd {
            name: "Other".to_owned(),
        }],
    );
    let stopped = edited(&before, &[stop_now()]);
    let closed = edited(&stopped, close);
    let opened = edited(&closed, open);
    let (mut gated, mut plain) = (Player::new(RATE), Player::new(RATE));
    for player in [&mut gated, &mut plain] {
        player.hear(&before, HEARD);
        player.hear(&stopped, 1_000);
    }
    let silent = gated.hear(&closed, 5_000);
    assert!(peak(&silent[..100]) > 0.1, "門は、飛ばずに閉じる");
    assert!(silent[240..].iter().all(|x| *x == 0.0));
    plain.hear(&stopped, 5_000);
    let (gated, plain) = (gated.hear(&opened, LONG), plain.hear(&stopped, LONG));
    assert_eq!(
        gated[240..],
        plain[240..],
        "閉じていたあいだに、余韻が進んでいません"
    );
    assert!(peak(&plain[240..]) > 0.1);
}

// ---- 表: 切れるもの ----

#[test]
fn deleting_the_track_leaves_nothing_even_after_undo() {
    let before = playing(&resonant());
    for stopped in [false, true] {
        let ringing = if stopped {
            edited(&before, &[stop_now()])
        } else {
            before.clone()
        };
        let removed = edited(&ringing, &[Command::TrackRemove { track: 1.into() }]);
        let back = edited(&removed, &[Command::Undo]);
        let mut player = Player::new(RATE);
        player.hear(&before, HEARD);
        assert!(peak(&player.hear(&ringing, 1_000)) > 0.1);
        assert_eq!(peak(&player.hear(&removed, 1_000)), 0.0);
        assert_eq!(peak(&player.hear(&back, 1_000)), 0.0);
    }
}

#[test]
fn opening_another_document_leaves_nothing() {
    let before = playing(&resonant());
    let stopped = edited(&before, &[stop_now()]);
    let mut player = Player::new(RATE);
    player.hear(&before, HEARD);
    assert!(peak(&player.hear(&stopped, 1_000)) > 0.1);
    let mut out = vec![0.0f32; 2_000];
    let other = RenderPlan::new(
        Generation::FIRST.next(),
        stopped.project(),
        stopped.runtime(),
        RATE,
    );
    player.engine.render(&other, &mut out);
    assert_eq!(peak(&out), 0.0);
}

#[test]
fn removing_a_device_takes_its_tail_and_leaves_the_others() {
    // フィルターと、別の高さで鳴る EQ。フィルターを抜くと、EQ の余韻だけが鳴り終わるまで続く。
    let mut both = resonant();
    both.extend(bell(3, 1_760.0, 24.0, 20.0));
    let before = playing(&both);
    let stopped = edited(&before, &[stop_now()]);
    let mut player = Player::new(RATE);
    player.hear(&before, HEARD);
    assert!(peak(&player.hear(&stopped, RELEASE)) > 0.5);
    let without = edited(&stopped, &[remove(2)]);
    let rest = player.hear(&without, LONG);
    assert!(
        peak(&rest[..500]) > 1e-3,
        "残したデバイスの余韻まで消えました"
    );
    assert!(last(&rest).1 < INAUDIBLE);
    // 抜いたデバイスの状態だけが、つなぎ終わる (5 ms) までに消えている: 110 Hz のうねりは残らない。
    let slow = rest[240..5_040].iter().map(|x| f64::from(*x));
    let slow: f64 = slow.sum::<f64>() / 4_800.0;
    assert!(slow.abs() < 1e-3, "{slow}");

    // 余韻を持つデバイスがなくなれば、5 ms かけて消えて、何も残らない。
    let mut player = Player::new(RATE);
    player.hear(&before, HEARD);
    player.hear(&stopped, RELEASE);
    let none = edited(&without, &[remove(2)]);
    let closing = player.hear(&none, 1_000);
    assert!(peak(&closing[..100]) > 1e-3, "飛ばずに閉じる");
    assert_eq!(peak(&closing[240..]), 0.0);
    assert_eq!(peak(&player.hear(&none, 1_000)), 0.0);
    assert_eq!(player.engine.work().mixed_frames, 0);
}

#[test]
fn bypassing_a_ringing_device_fades_its_tail_out_for_good() {
    let before = playing(&resonant());
    let stopped = edited(&before, &[stop_now()]);
    let off = edited(&stopped, &[bypass(2, true)]);
    let mut player = Player::new(RATE);
    player.hear(&before, HEARD);
    player.hear(&stopped, 1_000);
    let closing = player.hear(&off, 1_000);
    assert!(peak(&closing[..100]) > 0.1, "飛ばずに閉じる");
    assert!(closing[240..].iter().all(|x| *x == 0.0));
    assert_eq!(peak(&player.hear(&stopped, 1_000)), 0.0);
}

/// 書き出しは、頼んだ長さちょうどで切る: 長く書き出したものの頭と 1 ビットも違わず、余韻のために伸びもしない。
#[test]
fn an_export_is_cut_at_the_length_asked_for() {
    let session = playing(&resonant());
    let render = |frames| render_offline(session.project(), session.runtime(), RATE, frames);
    let (short, long) = (render(HEARD), render(HEARD * 2));
    assert_eq!(short.len(), HEARD * 2);
    assert_eq!(short[..], long[..HEARD * 2]);
    assert!(
        peak(&short[short.len() - 1_000..]) > 0.5,
        "前提: 終わりで鳴っている"
    );
}

// ---- 終わり方 ----

/// #102 の表: 止めたあと、ちょうど 0 になる直前の最後のサンプル。うしろに音を大きくするデバイスがあっても、聞こえない大きさ。
/// 鳴り終わったあとの仕事は 0。
#[test]
fn the_last_sample_before_silence_is_inaudible_whatever_follows_the_resonance() {
    let eq = |db, q| bell(2, 110.0, db, q);
    let shelf = vec![
        insert(2, DeviceKind::Eq),
        set(2, ParamId::EqLowShelfDb, 6.0),
    ];
    let followed = |more: Vec<Command>| [resonant(), more].concat();
    let louder = vec![insert(3, DeviceKind::Gain), set(3, ParamId::GainDb, 24.0)];
    let bent = vec![
        insert(3, DeviceKind::Saturator),
        set(3, ParamId::SatDriveDb, 48.0),
        set(3, ParamId::SatOutputDb, 24.0),
    ];
    let folded = vec![insert(3, DeviceKind::Drive), set(3, ParamId::DriveDb, 48.0)];
    let held = vec![
        insert(3, DeviceKind::Crush),
        set(3, ParamId::CrushRateHz, 50.0),
        insert(4, DeviceKind::Gain),
        set(4, ParamId::GainDb, 24.0),
    ];
    for (name, chain) in [
        ("なし", vec![]),
        ("ローシェルフ +6 dB", shelf),
        ("ベル +12 dB、Q 1", eq(12.0, 1.0)),
        ("ベル +24 dB、Q 20", eq(24.0, 20.0)),
        ("Filter", resonant()),
        ("Filter → Gain +24 dB", followed(louder)),
        ("Filter → Saturator +48/+24 dB", followed(bent)),
        ("Filter → Drive +48 dB", followed(folded)),
        ("Filter → Crush 50 Hz → Gain +24 dB", followed(held)),
    ] {
        let before = playing(&chain);
        let stopped = edited(&before, &[stop_now()]);
        let mut player = Player::new(RATE);
        player.hear(&before, HEARD);
        let heard = player.hear(&stopped, 3 * LONG);
        let (at, level) = last(&heard);
        println!("{name}: {level:.2e} ({at} フレーム)");
        // 余韻のないチェーンは、発音の余韻の最後のサンプルで終わる。
        if chain.is_empty() {
            assert!(at < RELEASE);
        } else {
            assert!(level < INAUDIBLE, "{name}: {level:e}");
        }
        player.hear(&stopped, 512);
        assert_eq!(player.engine.work().mixed_frames, 0, "{name}");
    }
}

/// 20 Hz・Q 20・+24 dB のベル 12 個: 30 秒経っても 0 dBFS を超えて鳴っている。上限に着いたら、飛びを作らずに 100 ms で消える。
/// 消えかけたところで鳴らし直しても、飛ばない。
#[test]
fn a_tail_that_never_dies_fades_out_at_the_limit_without_a_step() {
    const SLOW: u32 = 8_000;
    let before = playing(&endless());
    let stopped = edited(&before, &[stop_now()]);
    let mut player = Player::new(SLOW);
    player.hear(&before, SLOW as usize / 2);
    let release = SLOW as usize / 200;
    // 30 秒。定数から作らない: 定数を変えたら、ここも考え直す。
    let limit = 240_000 + release;
    player.hear(&stopped, limit - 4_000);
    let ringing = player.hear(&stopped, 4_000);
    let level = peak(&ringing);
    assert!(level > 1.0, "前提: 上限でまだ鳴っている ({level})");
    let step = |samples: &[f32]| {
        let steps = samples.windows(2).map(|w| f64::from((w[1] - w[0]).abs()));
        steps.fold(0.0, f64::max)
    };
    let fade = SLOW as usize / 10;
    let mut again = Player::new(SLOW);
    again.hear(&before, SLOW as usize / 2);
    again.hear(&stopped, limit);

    let fading = player.hear(&stopped, 2 * fade);
    let (end, _) = last(&fading);
    assert!((fade - 2..fade).contains(&end), "{end}");
    let joined = [&ringing[3_999..], &fading].concat();
    assert!(step(&joined) <= step(&ringing) + 2.0 * level / fade as f64);
    player.hear(&stopped, 512);
    assert_eq!(player.engine.work().mixed_frames, 0);

    let half = again.hear(&stopped, fade / 2);
    // 何も鳴らないクリップを起動して、残っている余韻だけを聴く。戻すのは 5 ms (40 フレーム)。
    let back = again.hear(&edited(&stopped, &[launch(2)]), 4_000);
    let joined = [&half[fade / 2 - 1..], &back].concat();
    assert!(step(&joined) <= step(&ringing) + 2.0 * level / 40.0);
    assert!(peak(&back[40..]) > level / 4.0);
}

/// 遅れのあるデバイスを末尾に挿しても、止めて鳴らし直した音は、遅れのぶんを除いて同じ (#102 の受け入れ条件)。
/// 発音の余韻の途中、チェーンの余韻の途中、挿さないほうだけが鳴り終わったところ、どちらも鳴り終わったあとで、鳴らし直す。
#[test]
fn a_late_track_restarts_like_the_same_track_without_the_delay() {
    const LATE: usize = 38;
    // 余韻のないクラッシャーだけのチェーン (鳴り終わりは、保持した値が抜けたところ) と、そのうしろにフィルターのあるチェーン。
    let crush = vec![
        insert(2, DeviceKind::Crush),
        set(2, ParamId::CrushRateHz, 3_000.0),
    ];
    let mut filtered = crush.clone();
    filtered.extend([
        insert(3, DeviceKind::Filter),
        set(3, ParamId::Filter, Filter::Lowpass),
        set(3, ParamId::CutoffHz, 900.0),
        set(3, ParamId::Resonance, 0.9),
    ]);
    for chain in [crush, filtered] {
        let plain = playing(&chain);
        let end = plain.project().tracks[0].devices.len() + 1;
        let delay = [
            insert(end, DeviceKind::Saturator),
            set(end, ParamId::SatMix, 0.0),
        ];
        let late = edited(&plain, &delay);
        let stopped = edited(&plain, &[stop_now()]);
        let quiet = last(&after(&plain, &stopped, LONG)).0 + 1;
        let near = (0..200).step_by(9).map(|frames| quiet - 20 + frames);
        for gap in [1, 100, 239, 241, 260, 300, 1_000].into_iter().chain(near) {
            let heard = |session: &Session| {
                let stopped = edited(session, &[stop_now()]);
                let mut player = Player::new(RATE);
                let mut heard = player.hear(session, HEARD);
                heard.extend(player.hear(&stopped, gap));
                heard.extend(player.hear(&edited(&stopped, &[launch(1)]), 3_000));
                heard
            };
            let (plain, late) = (heard(&plain), heard(&late));
            for (frame, (a, b)) in plain.iter().zip(&late[LATE..]).enumerate() {
                assert!((a - b).abs() < 1e-6, "間 {gap}、{frame}: {a} / {b}");
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 止める・鳴らす・デバイスを触るのを余韻の途中で繰り返しても、ブロックをどう切っても、音は 1 ビットも変わらない。
    #[test]
    fn tails_do_not_depend_on_how_the_blocks_are_cut(
        steps in prop::collection::vec((0usize..8, 1usize..6_000), 2..10),
        sizes in prop::collection::vec(1usize..700, 1..6),
        kinds in prop::collection::vec(0..DeviceKind::ALL.len(), 0..3),
        limit in 0u32..3_000,
        fade in 0u32..700,
    ) {
        let mut chain = resonant();
        chain.push(set(2, ParamId::CutoffHz, 1_500.0));
        for kind in kinds {
            if DeviceKind::ALL[kind].part() == ChainPart::Audio {
                chain.push(insert(3, DeviceKind::ALL[kind]));
            }
        }
        let mut session = playing(&chain);
        // 途中で上限に着いて、消える。
        let bound = TailBound { limit, fade };
        let (mut whole, mut cut) = (Player::bounded(RATE, bound), Player::bounded(RATE, bound));
        whole.hear_both(&session, 5_000);
        cut.hear_both(&session, 5_000);
        for (step, frames) in steps {
            let command = match step {
                0..=2 => stop_now(),
                3 => STOP,
                4 => launch(1),
                5 => bypass(2, true),
                6 => bypass(2, false),
                _ => set(2, ParamId::Resonance, 0.5),
            };
            session = edited(&session, &[command]);
            let expected = whole.hear_both(&session, frames);
            let heard = cut.hear_in(&session, frames, &sizes);
            prop_assert!(heard == expected);
        }
    }
}

// ---- 消えきったあとと、鳴らし直し ----

/// 20 Hz・Q 20・+24 dB のベル 12 個: 30 秒経っても 0 dBFS を超えて鳴っている。
fn endless() -> Vec<Command> {
    let mut chain = Vec::new();
    for _ in 0..6 {
        chain.extend(bell(2, 20.0, 24.0, 20.0));
        chain.extend([
            set(2, ParamId::EqBell2Hz, 20.0),
            set(2, ParamId::EqBell2Db, 24.0),
            set(2, ParamId::EqBell2Q, 20.0),
        ]);
    }
    chain
}

/// 8 kHz で `endless` を鳴らして止め、`gap` フレーム後にシーン `scene` を鳴らし直した音。1 つめは、鳴らしてあったもの、
/// 2 つめは、それまで 1 度も音を出していないもの。
fn after_the_fade(
    bound: Option<TailBound>,
    gap: usize,
    scene: usize,
    block: usize,
) -> [Vec<f32>; 2] {
    const SLOW: u32 = 8_000;
    let before = playing(&endless());
    let never = edited(&before, &[launch(2)]);
    [before, never].map(|first| {
        let stopped = edited(&first, &[stop_now()]);
        let mut player = bound.map_or_else(|| Player::new(SLOW), |b| Player::bounded(SLOW, b));
        player.hear(&first, SLOW as usize / 2);
        player.hear_in(&stopped, gap, &[block]);
        player.hear(&edited(&stopped, &[launch(scene)]), 500)
    })
}

/// 上限で消しきるフレームは、ちょうど決まっている。その 1 フレーム前に鳴らし直せば、飛ばずに戻る。そのフレームから先は、
/// 何を鳴らしても、前に音を出したことのないエンジンと 1 ビットも違わない。
#[test]
fn nothing_comes_back_once_the_fade_has_ended() {
    // 発音の余韻 5 ms、上限、消す時間。終わりは、64 フレームごとの区切りの 32 フレーム手前。
    let bound = TailBound {
        limit: 2_496,
        fade: 800,
    };
    let end = 40 + 2_496 + 800;
    for scene in [1, 2] {
        for block in [end + 100, 333, 1] {
            for gap in [end - 1, end, end + 1, end + 31, end + 32, end + 33] {
                let [again, fresh] = after_the_fade(Some(bound), gap, scene, block);
                if gap < end {
                    // 消えかけていた余韻が、5 ms (40 フレーム) かけて戻る。
                    assert!(peak(&again[..1]) < peak(&again[40..]) / 10.0);
                    continue;
                }
                assert!(
                    again == fresh,
                    "終わりから {} フレーム、シーン {scene}、ブロック {block}: 消えた余韻が {:e} で戻りました",
                    gap - end,
                    peak(&again)
                );
            }
        }
    }
}

/// アプリが使う長さ (止めてから 5 ms + 30 秒 + 100 ms) でも同じ。
#[test]
fn nothing_comes_back_after_the_limit_the_application_uses() {
    let end = 40 + 240_000 + 800;
    let [again, fresh] = after_the_fade(None, end, 2, 4_096);
    assert!(again == fresh, "{:e}", peak(&again));
    let [again, _] = after_the_fade(None, end - 1, 2, 4_096);
    assert!(
        peak(&again) > 1.0,
        "前提: その 1 フレーム前は、まだ消えきっていない"
    );
}

/// 止めてから `gap` フレーム後に `change` をして、`rest` フレーム後にシーン 1 を鳴らし直した、そのあとの音。
fn relaunched(session: &Session, gap: usize, change: &[Command], rest: usize) -> Vec<f32> {
    let stopped = edited(session, &[stop_now()]);
    let changed = edited(&stopped, change);
    let mut player = Player::new(RATE);
    player.hear(session, HEARD);
    player.hear(&stopped, gap);
    player.hear(&changed, rest);
    player.hear(&edited(&changed, &[launch(1)]), 3_000)
}

/// 余韻のないチェーンは、発音の余韻 (240 フレーム) が終わったところで休む。そのあと (か、終わる前) に変えた値は、鳴らし直したとき、
/// 向かう途中なしで効いている: 最初からその値だったのと 1 ビットも違わない。
#[test]
fn a_chain_without_a_tail_restarts_at_the_values_it_was_given_in_silence() {
    let chain = [
        insert(2, DeviceKind::Gain),
        insert(2, DeviceKind::Drive),
        insert(2, DeviceKind::Crush),
        set(2, ParamId::CrushBits, 8.0),
    ];
    let change = [
        set(2, ParamId::CrushBits, 12.0),
        set(3, ParamId::DriveDb, 12.0),
        set(4, ParamId::GainDb, 24.0),
        bypass(3, true),
    ];
    let plain = playing(&chain);
    let from_the_start = edited(&plain, &change);
    for (gap, rest) in [
        (230, 11),
        (239, 2),
        (240, 1),
        (241, 0),
        (300, 1),
        (1_000, 7),
    ] {
        let heard = relaunched(&plain, gap, &change, rest);
        let expected = relaunched(&from_the_start, gap, &[], rest);
        assert!(
            heard == expected,
            "止めて {gap} フレーム後に変え、{rest} フレーム後に鳴らし直した: {:e} / {:e}",
            peak(&heard[..64]),
            peak(&expected[..64])
        );
    }
}

/// 鳴らし直すと、サンプルホールドは最初のフレームから拾い直す: 発音の余韻のあとなら、いつ鳴らし直しても、
/// 1 度も鳴らしていないトラックと 1 ビットも違わない。
#[test]
fn a_relaunch_samples_its_first_frame_wherever_the_held_value_was() {
    let chain = [
        insert(2, DeviceKind::Crush),
        set(2, ParamId::CrushRateHz, 3_000.0),
    ];
    let before = playing(&chain);
    let never = edited(&before, &[launch(2)]);
    for gap in 240..330 {
        let heard = relaunched(&before, gap, &[], 0);
        assert!(heard == relaunched(&never, gap, &[], 0), "間 {gap}");
    }
}

/// うしろに遅れのあるデバイスを足しても、休んだデバイスの値の効き方は変わらない: 止めているあいだに値を変えて鳴らし直した音は、
/// 遅れのぶんを除いて同じ。
#[test]
fn a_late_device_behind_a_chain_does_not_change_how_new_values_take_effect() {
    const LATE: usize = 38;
    let gain = vec![insert(2, DeviceKind::Gain)];
    let ringing = [resonant(), vec![insert(3, DeviceKind::Gain)]].concat();
    for (chain, change) in [
        (gain, vec![set(2, ParamId::GainDb, 24.0)]),
        (
            ringing,
            vec![
                set(2, ParamId::CutoffHz, 4_000.0),
                set(3, ParamId::GainDb, 12.0),
            ],
        ),
    ] {
        let plain = playing(&chain);
        let end = plain.project().tracks[0].devices.len() + 1;
        let delay = [
            insert(end, DeviceKind::Saturator),
            set(end, ParamId::SatMix, 0.0),
        ];
        let late = edited(&plain, &delay);
        let quiet = last(&after(&plain, &edited(&plain, &[stop_now()]), LONG)).0 + 1;
        let near = (0..200).step_by(9).map(|frames| quiet + frames);
        for gap in [100, 230, 241, 1_000].into_iter().chain(near) {
            for rest in [0, 11, 300] {
                let plain = relaunched(&plain, gap, &change, rest);
                let late = relaunched(&late, gap, &change, rest);
                for (frame, (a, b)) in plain.iter().zip(&late[LATE..]).enumerate() {
                    let same = (a - b).abs() <= 1e-6 * a.abs().max(1.0);
                    assert!(same, "間 {gap} + {rest}、{frame}: {a} / {b}");
                }
            }
        }
    }
}

/// 余韻が終わったかを見るフレームちょうどでブロックを切っても、終わりは同じ。余韻を持つデバイスが並ぶと、前のものが休んだ
/// そのフレームで、次のものも休めることがある。
#[test]
fn cutting_a_block_exactly_where_the_tail_is_checked_changes_nothing() {
    for hz in (100u16..1_000).step_by(20) {
        let chain: Vec<Command> = [0.0, 10.0, 20.0]
            .iter()
            .flat_map(|more| {
                [
                    insert(2, DeviceKind::Filter),
                    set(2, ParamId::Filter, Filter::Lowpass),
                    set(2, ParamId::CutoffHz, f32::from(hz) + more),
                    set(2, ParamId::Resonance, 0.5),
                ]
            })
            .collect();
        let before = playing(&chain);
        let stopped = edited(&before, &[stop_now()]);
        let heard = |size: usize| {
            let mut player = Player::new(RATE);
            player.hear(&before, 2_000);
            player.hear(&stopped, RELEASE);
            player.hear_in(&stopped, 12_800, &[size])
        };
        let (whole, cut) = (heard(12_800), heard(64));
        assert_eq!(last(&whole), last(&cut), "{hz} Hz");
        assert!(whole == cut, "{hz} Hz");
    }
}

/// 余韻の途中で挿したデバイスも、音が来るまでは休んでいる: 挿してすぐに変えた値は、向かう途中なしで効く。
#[test]
fn a_device_inserted_into_a_late_tail_takes_new_values_at_once() {
    let plain = playing(&[]);
    let delay = [
        insert(2, DeviceKind::Saturator),
        set(2, ParamId::SatMix, 0.0),
    ];
    let late = edited(&plain, &delay);
    let heard = |session: &Session| {
        let stopped = edited(session, &[stop_now()]);
        let inserted = edited(&stopped, &[insert(2, DeviceKind::Gain)]);
        let louder = edited(&inserted, &[set(2, ParamId::GainDb, 24.0)]);
        let mut player = Player::new(RATE);
        player.hear(session, HEARD);
        player.hear(&stopped, 250);
        player.hear(&inserted, 5);
        player.hear(&louder, 3);
        player.hear(&edited(&louder, &[launch(1)]), 2_000)
    };
    let (plain, late) = (heard(&plain), heard(&late));
    for (frame, (a, b)) in plain.iter().zip(&late[38..]).enumerate() {
        assert!(
            (a - b).abs() <= 1e-6 * a.abs().max(1.0),
            "{frame}: {a} / {b}"
        );
    }
}

/// 休んでいたデバイスを、鳴っているデバイスのうしろへ動かすと、また働く。
#[test]
fn a_resting_device_moved_behind_a_ringing_one_works_again() {
    let chain = [
        resonant(),
        vec![insert(2, DeviceKind::Gain), set(2, ParamId::GainDb, 12.0)],
    ]
    .concat();
    let before = playing(&chain);
    let stopped = edited(&before, &[stop_now()]);
    let moved = edited(
        &stopped,
        &[Command::DeviceMove {
            track: 1.into(),
            device: 2.into(),
            position: 3,
            chain: None,
        }],
    );
    // 続けて 0 dB にすると、鳴っている音に効くので、飛ばずに (5 ms かけて) 動く。
    let lowered = edited(&moved, &[set(3, ParamId::GainDb, 0.0)]);
    let heard = |then: [&Session; 2]| {
        let mut player = Player::new(RATE);
        player.hear(&before, HEARD);
        player.hear(&stopped, 1_000);
        then.map(|session| player.hear(session, 2_000))
    };
    let ([still, rest], [louder, lower]) = (heard([&stopped; 2]), heard([&moved, &lowered]));
    assert!(peak(&still) > 0.1);
    let gain = 10f64.powf(12.0 / 20.0);
    // 動かした音量は、飛ばずに (5 ms かけて) 効きはじめる。
    let near = |a: f32, gain: f64, b: f32| (f64::from(a) * gain - f64::from(b)).abs();
    assert!(near(still[0], 1.0, louder[0]) < 0.02 * f64::from(still[0].abs()));
    for (a, b) in still.iter().zip(&louder).skip(2 * 240) {
        assert!(
            (f64::from(*a) * gain - f64::from(*b)).abs() < 1e-5,
            "{a} / {b}"
        );
    }
    assert!(near(rest[0], gain, lower[0]) < 0.02 * f64::from(rest[0].abs()) * gain);
    assert!(near(rest[300], 1.0, lower[300]) < 1e-5);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// 決まり: 消えきったトラックがそれまでに出した音は、そのあとのどのサンプルにも影響しない。どんなチェーンでも、どこで
    /// 鳴らし直しても、黙っているあいだに何を変えても、1 度も音を出していないエンジンと 1 ビットも違わない。
    #[test]
    fn a_track_that_has_faded_out_sounds_like_one_that_never_sounded(
        kinds in prop::collection::vec(0..DeviceKind::ALL.len(), 0..5),
        loud in 0usize..3,
        limit in 0u32..2_000,
        fade in 0u32..600,
        late in prop_oneof![Just(0usize), Just(1), 0usize..70, 0usize..3_000],
        change in 0usize..5,
        rest in 0usize..80,
        scene in 1usize..3,
        sizes in prop::collection::vec(1usize..900, 1..5),
    ) {
        let mut chain = vec![];
        for kind in kinds {
            let kind = DeviceKind::ALL[kind];
            if kind.part() == ChainPart::Audio {
                chain.push(insert(2, kind));
            }
        }
        for _ in 0..loud {
            chain.extend(bell(2, 20.0, 24.0, 20.0));
        }
        chain.extend(resonant());
        let before = playing(&chain);
        let never = edited(&before, &[launch(2)]);
        let bound = TailBound { limit, fade };
        let end = RELEASE + (limit + fade) as usize;
        let change = match change {
            0 => set(2, ParamId::CutoffHz, 4_000.0),
            1 => bypass(2, true),
            2 => insert(3, DeviceKind::Gain),
            3 => remove(2),
            _ => Command::TrackSetMix {
                track: 1.into(),
                param: MixParam::VolumeDb,
                value: -12.0,
            },
        };
        let heard = |first: &Session| {
            let stopped = edited(first, &[stop_now()]);
            let changed = edited(&stopped, std::slice::from_ref(&change));
            let mut player = Player::bounded(RATE, bound);
            player.hear_in(first, 6_000, &sizes);
            player.hear_in(&stopped, end, &sizes);
            let mut heard = player.hear_in(&stopped, late, &sizes);
            heard.extend(player.hear_in(&changed, rest, &sizes));
            heard.extend(player.hear_in(&edited(&changed, &[launch(scene)]), 2_000, &sizes));
            heard
        };
        let (again, fresh) = (heard(&before), heard(&never));
        prop_assert!(again == fresh, "{:e} / {:e}", peak(&again), peak(&fresh));
    }
}

// ---- 道の全体 (#131) ----

/// いちばん長い道: トラック → グループ 8 段 → リターン 12 本 → マスター。どの段にも、鳴りやまないディレイが 1 つある。
/// 前の段が鳴り終わるまで、次の段の余韻は始まらない。
fn the_longest_path() -> (Session, usize) {
    let own = |track: HostRef, position: usize| {
        let set = move |param, value: ParamValue| Command::DeviceSetParam {
            track,
            device: position.into(),
            param,
            value,
        };
        [
            Command::DeviceInsert {
                track,
                position,
                kind: DeviceKind::Delay,
                chain: None,
            },
            set(ParamId::DelaySync, DelaySync::Free.into()),
            set(ParamId::DelayTimeMs, 5.0.into()),
            set(ParamId::DelayFeedback, 1.2.into()),
        ]
    };
    let name = || "Bus".to_owned();
    let buses = MAX_GROUP_DEPTH + MAX_RETURNS;
    let mut commands: Vec<Command> = (0..MAX_GROUP_DEPTH)
        .map(|_| Command::GroupAdd { name: name() })
        .chain((0..MAX_RETURNS).map(|_| Command::ReturnAdd { name: name() }))
        .collect();
    commands.extend(own(1.into(), 2));
    for bus in 2..=buses + 1 {
        commands.extend(own(bus.into(), 1));
    }
    // トラック 1 → グループ 2 → … → 9。いちばん外のグループ → リターン 10 → … → 21。
    for track in 1..=MAX_GROUP_DEPTH {
        commands.push(Command::TrackSetOutput {
            track: track.into(),
            group: Some((track + 1).into()),
        });
    }
    for track in MAX_GROUP_DEPTH + 1..=buses {
        commands.push(Command::SendSet {
            track: track.into(),
            to: (track + 1).into(),
            level_db: 0.0,
        });
    }
    commands.extend(own(HostRef::Master, 1));
    (edited(&playing(&[]), &commands), buses + 2)
}

/// 止めてから、出力と仕事がどちらもちょうど 0 になるまでの上限は、段の数 × (上限 + 消す時間) と、発音の余韻。
/// いちばん長い道 (22 段) では、本当にそこまでかかる。鳴り終わったあとは、何フレーム待っても 0。
#[test]
fn the_longest_path_ends_after_every_stage_has_had_its_limit() {
    const SLOW: u32 = 8_000;
    let bound = TailBound {
        limit: 2_400,
        fade: 80,
    };
    let (session, stages) = the_longest_path();
    assert_eq!(stages, 22);
    let mut player = Player::bounded(SLOW, bound);
    let before = player.hear_both(&session, SLOW as usize / 2);
    assert!(peak(&before) > 0.1, "前提: 鳴っている");
    let stopped = edited(&session, &[stop_now()]);
    // 発音の余韻 5 ms (40 フレーム)。
    let each = (bound.limit + bound.fade) as usize;
    let most = 40 + stages * each;
    let plan = plan_at(&stopped, SLOW);
    let mut end = None;
    for frame in 0..(most + 2 * each) / 8 {
        let mut out = [0.0f32; 16];
        player.engine.render(&plan, &mut out);
        let busy = player.engine.work().mixed_frames > 0 || out.iter().any(|x| *x != 0.0);
        if busy {
            end = Some((frame + 1) * 8);
        }
    }
    let end = end.expect("a tail");
    assert!(end <= most, "{end} フレーム。上限は {most}");
    assert!(
        end > most - each / 2,
        "{end} フレーム: 道が、上限まで鳴っていない ({most})"
    );
}
