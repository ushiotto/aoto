//! パッドが名指しするチェーン ([`Command::PadSetChain`]) を、エンジンを通して確かめる。
//!
//! 比べる相手は、名指しのないエンジン: チェーンごとに、ほかのチェーンと、そこに入らないパッドをミュートして鳴らし、足したもの。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use aoto_core::{BandSwitch, Command, DeviceKind, Host, HostRef, ParamId, ParamValue};
use aoto_engine::live::{LiveDeed, LiveEvent};
use aoto_engine::Engine;
use aoto_pcm::Pcm;
use proptest::prelude::*;
use sampler_support::*;

const TRACK: HostRef = Host::Track(aoto_core::Ref::Position(1));
/// 1 拍のフレーム数 (120 BPM)。
const BEAT: usize = 24_000;
const PADS: usize = 4;

fn sound_of(seed: usize, frames: usize) -> Pcm {
    let cycles = 0.003 + seed as f64 * 0.0017;
    let wave = |n: usize| {
        let fall = 1.0 - n as f64 / frames as f64;
        0.3 * fall * (std::f64::consts::TAU * cycles * n as f64).sin()
    };
    sound(48_000, &[(0..frames).map(wave).collect()])
}

fn effect(kind: DeviceKind) -> Vec<(ParamId, f32)> {
    match kind {
        DeviceKind::Drive => vec![(ParamId::DriveDb, 18.0)],
        DeviceKind::Saturator => vec![(ParamId::SatDriveDb, 12.0)],
        DeviceKind::Gain => vec![(ParamId::GainDb, -3.0)],
        _ => Vec::new(),
    }
}

const KINDS: [DeviceKind; 5] = [
    DeviceKind::Drive,
    DeviceKind::Saturator,
    DeviceKind::Gain,
    DeviceKind::Delay,
    DeviceKind::Filter,
];

/// パッド 4 枚のキット。音源のすぐうしろに、`lanes` (中のデバイス 1 つ。`None` なら空) のラックだけがある。
fn kit(notes: &[NoteSpec], lanes: &[Option<DeviceKind>]) -> Studio {
    let mut studio = Studio::new(4.0, notes);
    for at in 0..PADS {
        let asset = studio.add(sound_of(at, 9_000));
        studio.run(&[Command::PadAdd {
            track: 1.into(),
            note: 36 + u8::try_from(at).expect("small"),
            asset: Some(asset.into()),
            low: None,
            high: None,
            name: None,
        }]);
    }
    let count = studio.session.project().tracks[0].devices.len();
    let gone = (1..count).map(|_| Command::DeviceRemove {
        track: TRACK,
        device: 2.into(),
    });
    let gone: Vec<_> = gone.collect();
    studio.run(&gone);
    // ラックには、はじめに 1 つ要る: 空の 1 本めには、何もしない Gain を置く。
    let mut position = 2;
    for (at, kind) in lanes.iter().enumerate() {
        if at == 0 {
            let kind = kind.unwrap_or(DeviceKind::Gain);
            studio.run(&[
                insert(position, kind, None),
                Command::RackGroup {
                    track: TRACK,
                    first: 2.into(),
                    last: 2.into(),
                },
            ]);
        } else {
            studio.run(&[
                Command::RackChainAdd {
                    track: TRACK,
                    rack: 1.into(),
                    name: None,
                },
                mute(at, false),
            ]);
            let Some(kind) = kind else { continue };
            let place = serde_json::json!({"rack": 1, "chain": at + 1});
            studio.run(&[insert(position, *kind, Some(place))]);
        }
        if let Some(kind) = kind {
            for (param, value) in effect(*kind) {
                studio.run(&[Command::DeviceSetParam {
                    track: TRACK,
                    device: position.into(),
                    param,
                    value: ParamValue::Number(value),
                }]);
            }
        }
        position += 1;
    }
    studio.run(&[LAUNCH]);
    studio
}

fn insert(position: usize, kind: DeviceKind, chain: Option<serde_json::Value>) -> Command {
    let mut json = serde_json::json!({
        "type": "device_insert", "track": 1, "position": position, "kind": kind,
    });
    if let Some(chain) = chain {
        json["chain"] = chain;
    }
    serde_json::from_value(json).expect("a command")
}

fn mute(lane: usize, muted: bool) -> Command {
    let (rack, chain) = (1.into(), (lane + 1).into());
    Command::RackChainSetMute {
        track: TRACK,
        rack,
        chain,
        muted,
    }
}

fn bypass(bypassed: bool) -> Command {
    Command::RackSetBypass {
        track: TRACK,
        rack: 1.into(),
        bypassed,
    }
}

fn exit(pad: usize, lane: Option<usize>) -> Command {
    Command::PadSetChain {
        track: 1.into(),
        pad: (pad + 1).into(),
        chain: lane.map(|lane| (lane + 1).into()),
    }
}

fn silence(pad: usize) -> Command {
    Command::DeviceSetParam {
        track: TRACK,
        device: aoto_core::ParamHome::Pad {
            pad: (pad + 1).into(),
        },
        param: ParamId::PadMute,
        value: BandSwitch::Enabled.into(),
    }
}

fn render(studio: &Studio, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; frames * 2];
    Engine::new(SR).render(&studio.plan(), &mut out);
    out
}

/// パッド `pad` が `lane` に入るか。決まりを、エンジンとは別に書いたもの。
fn enters(exits: &[Option<usize>], pad: usize, lane: usize) -> bool {
    match exits[pad] {
        Some(named) => named == lane,
        None => lane == 0 || !exits.contains(&Some(lane)),
    }
}

fn beat() -> impl Strategy<Value = NoteSpec> {
    let pitch = 36u8..36 + 4;
    (pitch, 0u8..8, 1u8..=127).prop_map(|(note, at, hit)| (note, f64::from(at) / 4.0, 0.2, hit))
}

fn lanes() -> impl Strategy<Value = Vec<Option<DeviceKind>>> {
    let kind = prop::option::weighted(0.7, prop::sample::select(KINDS.to_vec()));
    prop::collection::vec(kind, 1..=4)
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// 名指しのあるキットは、チェーンごとに分けて鳴らしたものの和。
    #[test]
    fn a_kit_with_exits_is_the_sum_of_its_chains(
        notes in prop::collection::vec(beat(), 1..8),
        lanes in lanes(),
        dice in prop::collection::vec(prop::option::weighted(0.6, 0usize..4), PADS),
    ) {
        let exits: Vec<_> = dice.iter().map(|own| own.map(|lane| lane % lanes.len())).collect();
        let mut whole = kit(&notes, &lanes);
        for (pad, lane) in exits.iter().enumerate() {
            whole.run(&[exit(pad, *lane)]);
        }
        let heard = render(&whole, BEAT * 3);
        let mut sum = vec![0.0_f64; heard.len()];
        for lane in 0..lanes.len() {
            let mut alone = kit(&notes, &lanes);
            let others = (0..lanes.len()).filter(|own| *own != lane);
            alone.run(&others.map(|own| mute(own, true)).collect::<Vec<_>>());
            let out = (0..PADS).filter(|pad| !enters(&exits, *pad, lane));
            alone.run(&out.map(silence).collect::<Vec<_>>());
            for (sum, own) in sum.iter_mut().zip(render(&alone, BEAT * 3)) {
                *sum += f64::from(own);
            }
        }
        let apart = heard.iter().zip(&sum).map(|(a, b)| (f64::from(*a) - b).abs());
        let apart = apart.fold(0.0, f64::max);
        prop_assert!(apart < 1e-5, "{apart} with {exits:?} in {lanes:?}");
    }
}

/// 名指しされたチェーンだけが鳴るとき (いつもの入口は無音) も、余韻まで鳴りきる。
#[test]
fn a_named_chain_rings_out_while_the_rest_is_silent() {
    let lanes = [None, Some(DeviceKind::Delay)];
    let studio = |named: bool| {
        let mut studio = kit(&[(37, 0.0, 0.2, 100)], &lanes);
        if named {
            studio.run(&[exit(1, Some(1))]);
        } else {
            studio.run(&[mute(0, true)]);
        }
        studio.run(&[Command::TrackStop { track: 1.into() }]);
        studio
    };
    let render = |studio: &mut Studio| {
        let mut engine = Engine::new(SR);
        let mut out = vec![0.0_f32; BEAT * 2];
        studio.run(&[LAUNCH]);
        engine.render(&studio.plan(), &mut out);
        studio.run(&[Command::TrackStopNow { track: 1.into() }]);
        let mut tail = vec![0.0_f32; BEAT * 12];
        engine.render(&studio.plan(), &mut tail);
        out.extend(tail);
        out
    };
    let (named, old) = (render(&mut studio(true)), render(&mut studio(false)));
    let last = |out: &[f32]| out.iter().rposition(|x| *x != 0.0);
    assert!(last(&named) > Some(BEAT * 3), "{:?}", last(&named));
    assert_eq!(last(&named), last(&old));
    assert!(named.iter().zip(&old).all(|(a, b)| (a - b).abs() < 1e-6));
}

/// 鳴っている途中の編集。
#[derive(Debug, Clone, Copy)]
enum Turn {
    Exit(usize, Option<usize>),
    Mute(usize, bool),
    Add,
    Copy(usize),
    Remove(usize),
    /// ラックの前にエフェクトを挿す・抜く: 名指しが休む・戻る。
    Before(bool),
    /// ラックをまるごとバイパスする・戻す。
    Bypass(bool),
}

fn turn() -> impl Strategy<Value = Turn> {
    let exits = (0..PADS, prop::option::weighted(0.7, 0usize..4));
    prop_oneof![
        6 => exits.prop_map(|(pad, lane)| Turn::Exit(pad, lane)),
        2 => (0usize..4, any::<bool>()).prop_map(|(lane, muted)| Turn::Mute(lane, muted)),
        1 => Just(Turn::Add),
        1 => (0usize..4).prop_map(Turn::Copy),
        2 => (1usize..4).prop_map(Turn::Remove),
        2 => any::<bool>().prop_map(Turn::Before),
        2 => any::<bool>().prop_map(Turn::Bypass),
    ]
}

/// `turn` を当てる。できない編集は、何も変えない。
fn take(studio: &mut Studio, turn: Turn) {
    let rack = 1.into();
    let front = studio.session.project().tracks[0].racks.first();
    let front = front.and_then(|own| own.devices().next());
    let behind = studio.session.project().tracks[0]
        .devices
        .get(1)
        .map(|own| own.id);
    let rests = front.is_some() && front != behind;
    let command = match turn {
        Turn::Exit(pad, lane) => exit(pad, lane),
        Turn::Mute(lane, muted) => mute(lane, muted),
        Turn::Add => Command::RackChainAdd {
            track: TRACK,
            rack,
            name: None,
        },
        Turn::Copy(lane) => Command::RackChainDuplicate {
            track: TRACK,
            rack,
            chain: (lane + 1).into(),
        },
        Turn::Remove(lane) => Command::RackChainRemove {
            track: TRACK,
            rack,
            chain: (lane + 1).into(),
        },
        Turn::Before(true) if !rests => insert(2, DeviceKind::Gain, None),
        Turn::Before(false) if rests => Command::DeviceRemove {
            track: TRACK,
            device: 2.into(),
        },
        Turn::Before(_) => return,
        Turn::Bypass(bypassed) => bypass(bypassed),
    };
    let _ = studio.session.dispatch(&command);
}

/// 長く鳴る、ゆっくりした音のキットで、`turns` (フレームと編集) を鳴らしながら行う。`cut` は、ブロックの長さ。
fn edited(turns: &[(usize, Turn)], cut: usize) -> Vec<f32> {
    let notes = [
        (36, 0.0, 0.2, 100),
        (37, 0.25, 0.2, 100),
        (38, 0.5, 0.2, 100),
    ];
    let lanes = [None, Some(DeviceKind::Gain), Some(DeviceKind::Saturator)];
    let mut studio = kit(&notes, &lanes);
    studio.run(&[exit(1, Some(1)), exit(2, Some(2))]);
    let mut engine = Engine::new(SR);
    let (mut heard, mut at) = (Vec::new(), 0);
    let ends = turns.iter().map(|(at, turn)| (*at, Some(*turn)));
    for (end, turn) in ends.chain([(BEAT * 2, None)]) {
        let plan = studio.plan();
        while at < end {
            let frames = cut.min(end - at);
            let mut out = vec![0.0_f32; frames * 2];
            engine.render(&plan, &mut out);
            heard.extend(out);
            at += frames;
        }
        if let Some(turn) = turn {
            take(&mut studio, turn);
        }
    }
    heard
}

/// 左の、隣のフレームとの差。
fn steps(heard: &[f32]) -> Vec<f32> {
    let left = heard.as_chunks::<2>().0.iter().map(|own| own[0]);
    let next = left.clone().skip(1);
    left.zip(next).map(|(a, b)| (a - b).abs()).collect()
}

/// いちばん大きな、隣のフレームとの差。
fn steepest(heard: &[f32]) -> f32 {
    steps(heard).into_iter().fold(0.0, f32::max)
}

/// `turns` を鳴らしながら行った音 `heard` が、鳴っている音そのものより、いちばん大きく跳ぶところ: (越えたぶん, およそのフレーム)。
///
/// 比べる相手は、同じ編集を、そのとき鳴っている音のすぐあとに済ませたキットの、同じところ (そこまでの編集の、1 つずつ)。歪んだ道がいくつも重なれば、音そのものが
/// 急なので、決まった数とは比べられない。
fn leap(turns: &[(usize, Turn)], heard: &[f32]) -> (f32, usize) {
    let peak = |own: &[f32]| own.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
    // `NEAR` フレームごとの、いちばん大きな動きと、いちばん大きな音。
    let stills: Vec<Vec<(f32, f32)>> = (0..=turns.len())
        .map(|done| {
            let done = turns[..done].iter().map(|(at, turn)| (struck(*at), *turn));
            let done: Vec<_> = done.collect();
            let still = edited(&done, 512);
            let steps = steps(&still);
            let loud = still.chunks(NEAR * 2).map(peak);
            steps.chunks(NEAR).map(peak).zip(loud).collect()
        })
        .collect();
    let leaps = steps(heard)
        .chunks(NEAR)
        .enumerate()
        .map(|(at, own)| {
            let done = turns.partition_point(|(turn, _)| *turn < (at + 1) * NEAR);
            // 道の遅れは編集で変わるので、隣も見る。
            let near = stills[..=done]
                .iter()
                .flat_map(|still| &still[at.saturating_sub(1)..(at + 2).min(still.len())]);
            let (step, loud) = near.fold((0.0_f32, 0.0_f32), |most, own| {
                (most.0.max(own.0), most.1.max(own.1))
            });
            // 5 ms で切り替わるので、1 フレームに、音量の 1/240 だけ余分に動ける。歪みの手前で切り替わる道では、その倍まで。
            (peak(own) - step - loud / 120.0, at * NEAR)
        })
        .collect::<Vec<_>>();
    let most = leaps.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
    most.expect("a sound")
}

/// `at` フレームの編集を、いつ済ませておくか: そのとき鳴っている音の、鳴り始めのすぐあと。鳴っている音は、鳴り始めたときの出口で
/// 鳴り終わるので、鳴り始めより前には動かせない。
fn struck(at: usize) -> usize {
    let start = at / EVERY * EVERY;
    if at == start {
        at
    } else {
        start + 1
    }
}

/// [`edited`] のキットの、音の間隔。
const EVERY: usize = BEAT / 4;

/// 音を比べる 1 区切りのフレーム数。
const NEAR: usize = 64;

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 名指しとラックの形を、鳴っている途中でどう変えても、ブロックの切り方で音は変わらず、プチッとも言わない。
    #[test]
    fn edits_in_the_middle_of_hits_are_smooth_in_any_blocks(
        turns in prop::collection::vec((0usize..BEAT * 2, turn()), 1..8),
        cut in prop::sample::select(vec![64usize, 173, 480, 1_024]),
    ) {
        let mut turns = turns;
        turns.sort_by_key(|own| own.0);
        let heard = edited(&turns, 512);
        let again = edited(&turns, cut);
        let bits = |own: &[f32]| own.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        prop_assert!(bits(&heard) == bits(&again), "blocks of {cut}");
        let (most, at) = leap(&turns, &heard);
        prop_assert!(most <= 0.0, "a leap of {most} at {at}");
    }
}

/// CI で見つかった例: 名指しが休み、歪みのチェーンの写しも鳴り出すと、音そのものが、1 フレームに 0.11 動く。プチッとは言っていない。
#[test]
fn a_kit_that_is_steep_by_itself_is_no_click() {
    let turns = [
        (0, Turn::Before(true)),
        (0, Turn::Copy(2)),
        (2_330, Turn::Mute(3, false)),
    ];
    let heard = edited(&turns, 512);
    assert!(steepest(&heard) > 0.1);
    let (most, at) = leap(&turns, &heard);
    assert!(most <= 0.0, "a leap of {most} at {at}");
}

/// 鳴っている途中に、名指ししたチェーンが消えるか、名指しが休むと、その音は、いつもの入口で最後まで鳴り続ける。
#[test]
fn a_hit_whose_chain_goes_sounds_on_with_the_rest() {
    const TURN: usize = 3_000;
    for turn in [Turn::Remove(1), Turn::Before(true)] {
        let mut studio = kit(&[(37, 0.0, 0.2, 100)], &[None, Some(DeviceKind::Drive)]);
        studio.run(&[exit(1, Some(1))]);
        let mut engine = Engine::new(SR);
        let mut before = vec![0.0_f32; TURN * 2];
        engine.render(&studio.plan(), &mut before);
        take(&mut studio, turn);
        let mut heard = vec![0.0_f32; 4_000 * 2];
        engine.render(&studio.plan(), &mut heard);

        // はじめから、そうなっていたもの。
        let whole = render(&studio, TURN + 4_000);
        let settled = 2_000 * 2;
        let pairs = heard.iter().zip(&whole[TURN * 2..]).skip(settled);
        let apart = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        let loud = heard[settled..]
            .iter()
            .fold(0.0_f32, |most, x| most.max(x.abs()));
        assert!(loud > 0.05, "{turn:?}: {loud}");
        assert!(apart < 1e-4, "{turn:?}: {apart}");
    }
}

/// `turn` を `at` フレームめに行ったときの、`watched` の動かすチェーンの、いちばん大きな、隣のフレームとの差。
fn step_of(turn: Turn, watched: Turn, at: usize) -> f32 {
    let lanes = [
        None,
        Some(DeviceKind::Gain),
        Some(DeviceKind::Saturator),
        Some(DeviceKind::Drive),
    ];
    let notes = [(36, 0.0, 0.2, 100), (37, 0.25, 0.2, 100)];
    let mut studio = kit(&notes, &lanes);
    // ほかのチェーンの音に隠れないように、動かすチェーンだけを聞く。
    let (Turn::Exit(_, Some(heard)) | Turn::Mute(heard, _)) = watched else {
        panic!("a turn of a chain");
    };
    let others = (0..lanes.len()).filter(|lane| *lane != heard);
    studio.run(&others.map(|lane| mute(lane, true)).collect::<Vec<_>>());
    let mut engine = Engine::new(SR);
    let mut heard = vec![0.0_f32; BEAT * 2];
    let (before, after) = heard.split_at_mut(at * 2);
    engine.render(&studio.plan(), before);
    take(&mut studio, turn);
    engine.render(&studio.plan(), after);
    steepest(&heard)
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// はじめの 1 枚が名指しすると、ほかのパッドの音が、そのチェーンから消える。同じチェーンのミュートか、ふだんの音より、
    /// 大きくプチッと言わない。
    /// 名指しするのは、鳴っていないパッド: 鳴っているのは、消えていくほかのパッドだけ。
    #[test]
    fn naming_a_chain_is_never_louder_than_muting_it(
        pad in 2..PADS,
        lane in 1usize..4,
        at in 0usize..BEAT,
    ) {
        let exit = Turn::Exit(pad, Some(lane));
        let named = step_of(exit, exit, at);
        let muted = step_of(Turn::Mute(lane, true), exit, at);
        // 名指しは道の入口で、ミュートは出口で消える。歪みの手前で消えると、消え際が、歪みのぶん急になる。それでも、同じチェーンが
        // ふだん出している音より急には動かない。
        let playing = step_of(Turn::Before(false), exit, at);
        let most = muted.max(playing) * 1.05;
        prop_assert!(named <= most, "{named} against {muted} and {playing}");
    }
}

/// 名指しが効くかは、位置だけで決まる: ラックとの間のエフェクトをバイパスしても、道は変わらない。
#[test]
fn a_bypass_between_the_drums_and_the_rack_does_not_wake_the_exits() {
    let lanes = [None, Some(DeviceKind::Drive)];
    let studio = |named: bool, bypassed: bool| {
        let mut studio = kit(&[(37, 0.0, 0.2, 100)], &lanes);
        if named {
            studio.run(&[exit(1, Some(0)), exit(2, Some(1))]);
        }
        studio.run(&[insert(2, DeviceKind::Gain, None)]);
        studio.run(&[Command::DeviceSetBypass {
            track: TRACK,
            device: 2.into(),
            bypassed,
        }]);
        render(&studio, BEAT)
    };
    for bypassed in [false, true] {
        assert_eq!(studio(true, bypassed), studio(false, bypassed));
    }
    let mut awake = kit(&[(37, 0.0, 0.2, 100)], &lanes);
    awake.run(&[exit(1, Some(0)), exit(2, Some(1))]);
    assert_ne!(render(&awake, BEAT), studio(true, true));
}

/// パッドを聞く (`pad-play`) ときも、名指ししたチェーンだけを通る。
#[test]
fn a_pad_that_is_played_by_hand_takes_its_exit() {
    let lanes = [None, Some(DeviceKind::Drive), Some(DeviceKind::Gain)];
    let played = |setup: &[Command]| {
        let mut studio = kit(&[], &lanes);
        studio.run(setup);
        let track = &studio.session.project().tracks[0];
        let deed = LiveDeed::Pad {
            track: track.id,
            pad: track.pads[1].id,
            velocity: 100,
        };
        let mut out = vec![0.0_f32; BEAT];
        let events = [LiveEvent { offset: 7, deed }];
        Engine::new(SR).render_live(&studio.plan(), &events, &mut out);
        out
    };
    let named = played(&[exit(1, Some(1))]);
    let alone = played(&[mute(0, true), mute(2, true)]);
    assert!(named.iter().any(|x| *x != 0.0));
    let apart = named.iter().zip(&alone).map(|(a, b)| (a - b).abs());
    assert!(apart.fold(0.0, f32::max) < 1e-6);
}

/// 1 つの音を分けた隣どうしのスライスも、出口が違えば引き継がない: 2 枚めは、自分のチェーンだけに出る。
#[test]
fn a_slice_does_not_carry_its_neighbour_into_another_chain() {
    let slices = |second: usize| {
        let notes = [(36, 0.0, 0.2, 100), (37, 0.125, 0.2, 100)];
        let mut studio = kit(&notes, &[None, None]);
        let asset = studio.add(sound(SR, &[vec![0.5; 6_000]]));
        for (pad, param) in [(1, ParamId::SmpEnd), (2, ParamId::SmpStart)] {
            studio.run(&[
                Command::PadSetSample {
                    track: 1.into(),
                    pad: pad.into(),
                    asset: Some(asset.into()),
                },
                Command::DeviceSetParam {
                    track: TRACK,
                    device: aoto_core::ParamHome::Pad { pad: pad.into() },
                    param,
                    value: 0.5.into(),
                },
            ]);
        }
        studio.run(&[exit(0, Some(0)), exit(1, Some(second)), mute(1, true)]);
        render(&studio, 6_000)
    };
    let loudest = |heard: &[f32]| heard.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
    // 2 枚めの頭は 3,000 フレームめ。同じ道なら、2 枚めが引き継ぐので、1 枚めは消さずに終わる。別の道でも
    // 引き継ぐと、1 枚めの道の音が、そこでぶつりと切れる。だから、頭までに消えきっていること。
    let (same, apart) = (slices(0), slices(1));
    assert!(loudest(&same[3_600 * 2..]) > 0.1);
    assert!(loudest(&apart[..2_900 * 2]) > 0.1);
    let edge = 2_998 * 2..3_000 * 2;
    assert!(loudest(&same[edge.clone()]) > 0.1);
    assert!(loudest(&apart[edge]) < 0.05);
    assert_eq!(loudest(&apart[3_000 * 2..]), 0.0);
}

/// 切ったラックは、どのパッドも、名指ししていても、そのまま出す。鳴っている途中で切っても、その音は素通しで鳴り続け、途中で戻せば、自分の
/// チェーンに戻る。
#[test]
fn a_bypassed_rack_lets_every_pad_through_and_gives_the_exits_back() {
    const TURN: usize = 2_500;
    /// つなぎ終えるまで。
    const SETTLED: usize = 600;
    let notes = [(36, 0.0, 0.2, 100), (37, 0.0, 0.2, 90)];
    let lanes = [
        Some(DeviceKind::Gain),
        Some(DeviceKind::Drive),
        Some(DeviceKind::Gain),
    ];
    let mut on = kit(&notes, &lanes);
    on.run(&[exit(1, Some(1))]);
    let mut off = kit(&notes, &lanes);
    off.run(&[exit(1, Some(1)), bypass(true)]);
    let mut bare = kit(&notes, &lanes);
    bare.run(&[Command::RackRemove {
        track: TRACK,
        rack: 1.into(),
    }]);
    let apart = |a: &[f32], b: &[f32]| {
        let pairs = a.iter().zip(b).map(|(a, b)| (a - b).abs());
        pairs.fold(0.0, f32::max)
    };
    let (wet, dry) = (render(&on, TURN * 3), render(&bare, TURN * 3));
    assert!(apart(&wet, &dry) > 0.05);
    // 名指しされた音は、あとから足すので、足す順のぶんだけ丸めが違う。
    assert!(apart(&render(&off, TURN * 3), &dry) < 1e-6);

    let mut engine = Engine::new(SR);
    let mut heard = Vec::new();
    for studio in [&on, &off, &on] {
        let mut out = vec![0.0_f32; TURN * 2];
        engine.render(&studio.plan(), &mut out);
        heard.push(out);
    }
    for (at, wanted) in [&wet, &dry, &wet].into_iter().enumerate() {
        let from = if at == 0 { 0 } else { SETTLED };
        let wanted = &wanted[(at * TURN + from) * 2..(at + 1) * TURN * 2];
        let own = &heard[at][from * 2..];
        assert!(own.iter().any(|x| x.abs() > 0.05), "{at}: 鳴っていません");
        let off = apart(own, wanted);
        assert!(off < 1e-4, "{at}: {off}");
    }
}
