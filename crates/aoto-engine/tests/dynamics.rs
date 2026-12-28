//! コンプレッサーの鍵が、エンジンの中でどう振る舞うか (`docs/architecture.md`「コンプレッサーとリミッター」): 測るところ、
//! 時間のそろい方、鍵のトラックを止める・消す・つなぎ替えるとき。
//! 音そのもの (曲線、アタックとリリース、天井) は `src/chain/dynamics.rs` のテストが見る。

#![cfg(test)]

use aoto_core::{
    ChainPart, Command, DeviceKind, Generation, Host, HostRef, LaunchQuantize, MidiMessage,
    MixParam, ParamId, ParamValue, SampleRate, Session, SongPosition, MAX_EFFECTS_PER_TRACK,
};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::meters::Board;
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::route::key_waits;
use aoto_engine::Engine;
use proptest::prelude::*;

const RATE: u32 = 48_000;
/// 5 ms。
const SWITCH: usize = 240;

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn name() -> String {
    "x".to_owned()
}

fn set(
    track: impl Into<HostRef>,
    device: usize,
    param: ParamId,
    value: impl Into<ParamValue>,
) -> Command {
    Command::DeviceSetParam {
        track: track.into(),
        device: device.into(),
        param,
        value: value.into(),
    }
}

fn insert(track: impl Into<HostRef>, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

fn remove(track: impl Into<HostRef>, device: usize) -> Command {
    Command::DeviceRemove {
        track: track.into(),
        device: device.into(),
    }
}

fn key(track: impl Into<HostRef>, device: usize, source: impl Into<Option<usize>>) -> Command {
    Command::DeviceSetKey {
        track: track.into(),
        device: device.into(),
        source: source.into().map(Into::into),
    }
}

fn mute(track: usize) -> Command {
    Command::TrackSetMute {
        track: track.into(),
        muted: true,
    }
}

fn stop(track: usize) -> Command {
    Command::TrackStopNow {
        track: track.into(),
    }
}

/// 遅れるだけの、音を変えないデバイス。
fn late(track: usize, position: usize) -> [Command; 2] {
    [
        insert(track, position, DeviceKind::Saturator),
        set(track, position, ParamId::SatMix, 0.0),
    ]
}

/// 音源だけのトラック 3 本 (1 と 2 は同じ音、3 は途切れ途切れ)。1 のうしろに、よく下げるコンプレッサー。起動してある。
fn trio() -> Session {
    let mut commands = vec![
        Command::SceneAdd { name: name() },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        Command::TempoSet { bpm: 120.0 },
    ];
    for track in 1..=3usize {
        let (track_ref, scene) = (track.into(), 1.into());
        commands.push(Command::TrackAdd { name: name() });
        commands.extend((0..4).map(|_| remove(track, 2)));
        commands.push(Command::ClipSet {
            track: track_ref,
            scene: 1.into(),
            name: name(),
        });
        let notes = if track == 3 {
            vec![(0.0, 0.05), (0.5, 0.05), (1.0, 0.05), (2.5, 0.1)]
        } else {
            vec![(0.0, 1.3), (1.5, 2.0)]
        };
        commands.extend(notes.into_iter().map(|(start, length)| Command::NoteAdd {
            track: track_ref,
            scene,
            pitch: 45,
            start,
            length,
            velocity: 100,
        }));
    }
    commands.extend([
        insert(1, 2, DeviceKind::Compressor),
        set(1, 2, ParamId::CompThresholdDb, -40.0),
        set(1, 2, ParamId::CompRatio, 20.0),
        set(1, 2, ParamId::CompAttackMs, 1.0),
        set(1, 2, ParamId::CompReleaseMs, 60.0),
        mute(2),
        mute(3),
        Command::SceneLaunch { scene: 1.into() },
    ]);
    edited(&Session::default(), &commands)
}

/// アプリと同じに、1 つの [`Planner`] で続けて作った計画を鳴らすもの。
struct Player {
    engine: Engine,
    planner: Planner,
}

impl Player {
    fn new() -> Self {
        Self {
            engine: Engine::new(RATE),
            planner: Planner::new(RATE),
        }
    }

    fn play(&mut self, session: &Session, frames: usize) -> Vec<f32> {
        self.play_cut(session, frames, frames.max(1))
    }

    fn play_cut(&mut self, session: &Session, frames: usize, cut: usize) -> Vec<f32> {
        let plan = self.plan(session);
        let mut out = vec![0.0; frames * 2];
        for block in out.chunks_mut(cut * 2) {
            self.engine.render(&plan, block);
        }
        out
    }

    fn plan(&mut self, session: &Session) -> RenderPlan {
        self.planner
            .plan(Generation::FIRST, session.project(), session.runtime())
            .expect("room")
    }

    /// トラック 1 の 2 番めのデバイスが、直近に下げた量。
    fn reduction(&self, session: &Session) -> f32 {
        let board = Board::default();
        self.engine.publish_meters(&board);
        let device = session.project().tracks[0].devices[1].id;
        board.read().expect("published").reduction_db(device)
    }
}

fn once(session: &Session, frames: usize) -> Vec<f32> {
    Player::new().play(session, frames)
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|x| x.to_bits()).collect()
}

fn latency(session: &Session) -> usize {
    Player::new().plan(session).latency_frames() as usize
}

/// 音楽上の頭からの音 (遅れを落とす)。
fn aligned(session: &Session, frames: usize) -> Vec<u32> {
    let late = latency(session);
    bits(&once(session, frames + late)[late * 2..])
}

/// 鍵を測るのは、鍵のトラックのストリップの前: ミュートしても、ほかをソロにしても、音量やパンを動かしても、同じだけ下がる。
#[test]
fn the_key_is_heard_whatever_its_strip_does() {
    let keyed = edited(&trio(), &[key(1, 2, 3)]);
    let reference = aligned(&keyed, 60_000);
    assert_ne!(reference, aligned(&trio(), 60_000), "鍵が効いていません");
    let mix = |param, value| Command::TrackSetMix {
        track: 3.into(),
        param,
        value,
    };
    for change in [
        mix(MixParam::VolumeDb, -60.0),
        mix(MixParam::Pan, 1.0),
        Command::TrackSetSolo {
            track: 1.into(),
            soloed: true,
        },
    ] {
        let heard = aligned(&edited(&keyed, std::slice::from_ref(&change)), 60_000);
        assert!(heard == reference, "{change:?}");
    }
}

/// 自分とまったく同じ音を鍵にすると、自分の入力を鍵にするのと 1 ビットも違わない: 鍵の側・下げる側のどこに遅れのあるデバイスが
/// いくつあっても、グループを通っても、下げる音と同じ拍の鍵が、同じフレームで会う。
#[test]
fn the_key_meets_the_sound_it_ducks_on_the_same_frame_whatever_is_late() {
    let own = aligned(&trio(), 40_000);
    let mut waited = 0;
    for (before, after, on_key) in [
        (0, 0, 0),
        (0, 0, 1),
        (0, 0, 5),
        (2, 0, 0),
        (2, 1, 1),
        (1, 0, 4),
    ] {
        let mut commands = vec![key(1, 2, 2)];
        // 足したぶんだけ、コンプレッサーがうしろへずれる。
        commands.extend((0..after).flat_map(|_| late(1, 3)));
        commands.extend((0..before).flat_map(|_| late(1, 2)));
        commands.extend((0..on_key).flat_map(|_| late(2, 2)));
        let session = edited(&trio(), &commands);
        let expected = 38 * (after + usize::max(before, on_key)) + 72;
        assert_eq!(latency(&session), expected);
        waited += on_key.saturating_sub(before);
        assert!(
            aligned(&session, 40_000) == own,
            "{before} {after} {on_key}"
        );
    }
    assert!(waited > 0);
    // 鍵がグループ (中のトラックは 1 本) でも、そのまた外のグループでも。
    let group = |track: usize, group: usize| Command::TrackSetOutput {
        track: track.into(),
        group: Some(group.into()),
    };
    let mut commands = vec![
        Command::GroupAdd { name: name() },
        Command::GroupAdd { name: name() },
        Command::TrackSetMute {
            track: 2.into(),
            muted: false,
        },
        mute(5),
        group(2, 4),
        group(4, 5),
        key(1, 2, 5),
    ];
    commands.extend(late(4, 1));
    let session = edited(&trio(), &commands);
    assert_eq!(latency(&session), 38 + 72);
    assert!(aligned(&session, 40_000) == own, "グループ");
}

/// 鍵の鍵も、遅れを足しながらそろう。
#[test]
fn a_chain_of_keys_adds_up_and_stays_aligned() {
    let mut commands = vec![
        key(1, 2, 2),
        insert(2, 2, DeviceKind::Compressor),
        key(2, 2, 3),
    ];
    commands.extend(late(3, 2));
    let session = edited(&trio(), &commands);
    // 3 は 38、2 はそれを待って 38 + 72、1 はそれを待って 110 + 72。
    assert_eq!(latency(&session), 182);
}

/// 鍵のトラックを止めると、下げる量はリリースで戻り、音は鍵のないときと同じになる。鍵がはじめから鳴っていなければ、下げない。
#[test]
fn a_silent_or_stopped_key_lets_the_sound_go() {
    let keyed = edited(&trio(), &[key(1, 2, 2)]);
    let open = edited(&trio(), &[set(1, 2, ParamId::CompRatio, 1.0)]);
    let mut player = Player::new();
    let mut heard = player.play(&keyed, 20_000);
    assert!(player.reduction(&keyed) > 20.0);
    let stopped = edited(&keyed, &[stop(2)]);
    heard.extend(player.play(&stopped, 60_000));
    assert_eq!(player.reduction(&stopped), 0.0);
    let reference = once(&open, 80_000);
    // 60 ms のリリースで 0 になりきったあと。
    let end = 70_000 * 2;
    assert!(
        heard[end..] == reference[end..],
        "リリースのあとも下げています"
    );
    assert!(
        heard[21_000 * 2..22_000 * 2] != reference[21_000 * 2..22_000 * 2],
        "止めた瞬間に戻っています"
    );

    let never = edited(&keyed, &[stop(2)]);
    assert!(
        aligned(&never, 30_000) == aligned(&open, 30_000),
        "鳴っていない鍵で下げています"
    );
}

/// 鍵のトラックを消すと、自分の入力を鍵にするコンプレッサーになり、Undo で鍵が戻る。どちらも、次に鳴らす音は、はじめから
/// そうだったものと同じ。
#[test]
fn removing_the_key_falls_back_to_the_own_input_and_undo_restores_it() {
    let keyed = edited(&trio(), &[key(1, 2, 3)]);
    let removed = edited(&keyed, &[Command::TrackRemove { track: 3.into() }]);
    assert!(
        aligned(&removed, 40_000) == aligned(&trio(), 40_000),
        "自分の入力に戻っていません"
    );
    let back = edited(&removed, &[Command::Undo]);
    // 消えて戻ったトラックは、起動し直すまで鳴らない: 鍵は無音。
    let quiet = aligned(&back, 40_000);
    let open = edited(&trio(), &[set(1, 2, ParamId::CompRatio, 1.0)]);
    assert!(
        quiet == aligned(&open, 40_000),
        "戻っただけの鍵が鳴っています"
    );
    let relaunched = edited(&back, &[Command::SceneLaunch { scene: 1.into() }]);
    assert!(
        aligned(&relaunched, 40_000) == aligned(&keyed, 40_000),
        "鍵が戻っていません"
    );
}

/// 鳴らしながら鍵を付け・替え・外し・消しても、音は飛ばない。
#[test]
fn changing_the_key_while_it_sounds_never_clicks() {
    let smooth = |session: &Session| {
        let mut session = session.clone();
        for command in [
            insert(1, 2, DeviceKind::Filter),
            set(1, 2, ParamId::Filter, aoto_core::Filter::Lowpass),
            set(1, 2, ParamId::CutoffHz, 200.0),
        ] {
            session.dispatch(&command).expect("a lowpass");
        }
        session
    };
    let step = |heard: &[f32]| {
        let pairs = heard
            .windows(4)
            .map(|w| (w[2] - w[0]).abs().max((w[3] - w[1]).abs()));
        pairs.fold(0.0f32, f32::max)
    };
    // 鍵がコンプレッサーの 3 番め (フィルターのうしろ)。
    let base = smooth(&trio());
    let calm = step(&once(
        &edited(&base, &[set(1, 3, ParamId::CompRatio, 1.0)]),
        20_000,
    ));
    let states = [
        base.clone(),
        edited(&base, &[key(1, 3, 2)]),
        edited(&base, &[key(1, 3, 3)]),
        edited(&base, &[]),
        edited(&base, &[key(1, 3, 2)]),
        edited(
            &base,
            &[key(1, 3, 2), Command::TrackRemove { track: 2.into() }],
        ),
    ];
    let mut player = Player::new();
    let mut heard = Vec::new();
    for state in &states {
        heard.extend(player.play(state, 3_001));
    }
    assert!(step(&heard) <= calm * 1.6, "{} {calm}", step(&heard));
}

/// 鍵のほうが遅く着くようになって、待つ長さが変わっても、つなぎ終えたら、はじめからその並びだったのと同じ拍で鳴る。
#[test]
fn a_key_that_becomes_late_while_sounding_is_waited_for() {
    // 音量は下げず、時間だけを見る。
    let base = edited(&trio(), &[key(1, 2, 2), set(1, 2, ParamId::CompRatio, 1.0)]);
    let slow = edited(&base, &late(2, 2));
    let mut player = Player::new();
    let mut heard = player.play(&base, 10_000);
    heard.extend(player.play(&slow, 10_000));
    heard.extend(player.play(&base, 10_000));
    let (fast, late) = (once(&base, 30_000), once(&slow, 30_000));
    let settled = 38 + SWITCH;
    let middle = (10_000 + settled) * 2..20_000 * 2;
    assert!(heard[middle.clone()] == late[middle], "待つ長さが違います");
    let end = (20_000 + settled) * 2;
    assert!(heard[end..] == fast[end..], "まだ待っています");
}

/// 挿したばかりで、まだつなぎ始めていない (遅れた音が出てくるのを待っている) コンプレッサーの、鍵がもっと遅くなったら、新しい
/// 遅れのぶんだけ待つ: 挿す前の、通っていない音を読まないので、音は飛ばない。はじめから遅い鍵で挿したのと、同じ音になる。
#[test]
fn a_device_still_waiting_to_join_waits_for_its_new_delay() {
    let slower = |session: &Session| edited(session, &vec![late(2, 2); 3].concat());
    let base = edited(
        &trio(),
        &[
            remove(1, 2),
            insert(1, 2, DeviceKind::Filter),
            set(1, 2, ParamId::Filter, aoto_core::Filter::Lowpass),
            set(1, 2, ParamId::CutoffHz, 200.0),
        ],
    );
    let joining = [
        insert(1, 3, DeviceKind::Compressor),
        set(1, 3, ParamId::CompRatio, 1.0),
        key(1, 3, 2),
    ];
    let once_late = edited(&slower(&base), &joining);
    let twice_late = slower(&once_late);
    let step = |heard: &[f32]| {
        let pairs = heard.iter().zip(heard.iter().skip(2));
        pairs.fold(0.0f32, |step, (a, b)| step.max((a - b).abs()))
    };
    let calm = step(&once(&base, 20_000));
    for at in [6_000, 6_111, 6_257, 6_390, 6_500, 6_640] {
        for (first, then) in [(&once_late, &twice_late), (&twice_late, &once_late)] {
            for waited in [1, 100] {
                let mut player = Player::new();
                player.play(&base, at);
                let mut heard = player.play(first, waited);
                heard.extend(player.play(then, 1_000));
                let largest = step(&heard);
                assert!(largest <= calm * 1.6, "{at} {waited}: {largest} ({calm})");
                let mut player = Player::new();
                player.play(&base, at);
                let direct = player.play(then, waited + 1_000);
                assert!(bits(&heard) == bits(&direct), "{at} {waited}");
            }
        }
    }
}

/// 頭出しとループは、下げる量に触らない。止めたトラックの余韻が終わると、次に鳴らすときは、下げていないところから始まる。
#[test]
fn a_seek_keeps_the_envelope_and_a_finished_tail_drops_it() {
    let base = edited(&trio(), &[set(1, 2, ParamId::CompReleaseMs, 2_500.0)]);
    let mut player = Player::new();
    player.play(&base, 20_000);
    let deep = player.reduction(&base);
    assert!(deep > 20.0);
    let sought = edited(
        &base,
        &[Command::TransportSeek {
            position: SongPosition::Beats(0.5),
        }],
    );
    player.play(&sought, 480);
    assert!(player.reduction(&sought) > deep - 1.0);
    let stopped = edited(&sought, &[stop(1)]);
    player.play(&stopped, 48_000);
    assert_eq!(player.reduction(&stopped), 0.0);
}

/// いちばん長く待つ並び: 遅れを詰めたトラックを、鍵で数珠つなぎにする。どのトラックも同じ長さだけ遅れて、音は有限で、まだそろっている。
#[test]
fn a_long_line_of_keyed_strips_is_still_aligned() {
    let strips = 12usize;
    let mut commands = Vec::new();
    for strip in 1..=strips {
        commands.push(Command::GroupAdd { name: name() });
        commands.extend(
            (1..=MAX_EFFECTS_PER_TRACK).map(|at| insert(3 + strip, at, DeviceKind::Compressor)),
        );
        if strip > 1 {
            commands.push(key(3 + strip, 1, 2 + strip));
        }
    }
    commands.push(key(1, 2, 3 + strips));
    commands.push(set(1, 2, ParamId::CompRatio, 1.0));
    let session = edited(&trio(), &commands);
    let expected = 72 * (strips * MAX_EFFECTS_PER_TRACK + 1);
    assert_eq!(latency(&session), expected);
    let open = edited(&trio(), &[set(1, 2, ParamId::CompRatio, 1.0)]);
    assert!(
        aligned(&session, 5_000) == aligned(&open, 5_000),
        "そろっていません"
    );
}

fn motion() -> impl Strategy<Value = Command> {
    let track = || 1usize..=4;
    // トラック 4 本か、マスター。
    let host = || prop_oneof![4 => track().prop_map(HostRef::from), 1 => Just(Host::Master)];
    let device = || 1usize..4;
    let source = prop::option::weighted(0.85, track());
    let kinds = prop::sample::select(
        &[
            DeviceKind::Compressor,
            DeviceKind::Compressor,
            DeviceKind::Limiter,
            DeviceKind::Saturator,
            DeviceKind::Delay,
        ][..],
    );
    let params = [
        (ParamId::CompThresholdDb, -60.0f32, 0.0f32),
        (ParamId::CompLookaheadMs, 0.0, 1.5),
        (ParamId::CompReleaseMs, 1.0, 200.0),
        (ParamId::CompMix, 0.0, 1.0),
        (ParamId::LimInputDb, 0.0, 36.0),
        (ParamId::LimReleaseMs, 1.0, 100.0),
    ];
    let tuned = (
        host(),
        device(),
        prop::sample::select(params.to_vec()),
        0.0f32..1.0,
    );
    prop_oneof![
        5 => (host(), device(), source).prop_map(|(track, device, source)| key(track, device, source)),
        3 => (host(), 1usize..4, kinds).prop_map(|(track, at, kind)| insert(track, at, kind)),
        2 => (host(), 2usize..4).prop_map(|(track, device)| remove(track, device)),
        2 => (host(), device(), 1usize..4).prop_map(|(track, device, position)| Command::DeviceMove {
            track,
            device: device.into(),
            position, chain: None }),
        2 => (host(), device(), any::<bool>()).prop_map(|(track, device, bypassed)| {
            Command::DeviceSetBypass { track, device: device.into(), bypassed }
        }),
        4 => tuned.prop_map(|(track, device, (param, low, high), share)| {
            set(track, device, param, low + share * (high - low))
        }),
        1 => track().prop_map(stop),
        1 => Just(Command::SceneLaunch { scene: 1.into() }),
        1 => track().prop_map(|track| Command::TrackRemove { track: track.into() }),
        2 => Just(Command::Undo),
        1 => Just(Command::Redo),
        1 => (track(), prop::option::of(4usize..5)).prop_map(|(track, group)| Command::TrackSetOutput {
            track: track.into(),
            group: group.map(Into::into),
        }),
    ]
}

/// 編集と、そのあと鳴らすフレーム数。ときどき、挿したコンプレッサーが遅れた音を待っている (先読みの 72 フレーム) うちに、鍵をつなぐ:
/// 遅いトラックを鍵にすると、つなぎ始める前に、待つ長さが変わる。
fn moves() -> impl Strategy<Value = Vec<(Command, usize)>> {
    let host = prop_oneof![
        4 => (1usize..=4, 2usize..4).prop_map(|(track, at)| (HostRef::from(track), at)),
        1 => Just((Host::Master, 1usize)),
    ];
    let joining = (host, 1usize..=4, 1usize..72, 1usize..1_500);
    prop_oneof![
        4 => (motion(), 1usize..1_500).prop_map(|step| vec![step]),
        1 => joining.prop_map(|((track, at), source, waited, frames)| vec![
            (insert(track, at, DeviceKind::Compressor), waited),
            (key(track, at, source), frames),
        ]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// 鍵をどうつなぎ替えながら鳴らしても、ブロックをどう切っても、中身が同じ計画がいつもう 1 度届いても、音は 1 ビットも違わない。
    #[test]
    fn keyed_chains_sound_the_same_however_the_blocks_are_cut(
        steps in prop::collection::vec(moves(), 1..24),
        cuts in prop::collection::vec(1usize..700, 1..6),
    ) {
        let mut session = edited(&trio(), &[
            Command::GroupAdd { name: name() },
            key(1, 2, 3),
        ]);
        let (mut whole, mut cut) = (Player::new(), Player::new());
        let mut sizes = cuts.iter().copied().cycle();
        for (command, frames) in steps.iter().flatten() {
            let _ = session.dispatch(command);
            let expected = whole.play(&session, *frames);
            let mut heard = Vec::new();
            while heard.len() < frames * 2 {
                let size = sizes.next().expect("cycles").min(frames - heard.len() / 2);
                heard.extend(cut.play(&session, size));
            }
            prop_assert!(expected.iter().all(|x| x.is_finite()));
            prop_assert!(bits(&expected) == bits(&heard), "{:?} のあと", command);
            prop_assert_eq!(whole.reduction_of_all(), cut.reduction_of_all());
        }
    }
}

impl Player {
    fn reduction_of_all(&self) -> Option<aoto_engine::meters::Reading> {
        let board = Board::default();
        self.engine.publish_meters(&board);
        board.read().ok()
    }
}

/// 弾いた音も鍵になる: ミュートしたトラックを弾くと、弾いたフレームから下がり、離せば戻る。ブロックの切り方によらない。
#[test]
fn a_track_played_by_hand_ducks_the_others() {
    let session = edited(
        &trio(),
        &[
            key(1, 2, 2),
            stop(2),
            Command::TrackSetArm {
                track: 2.into(),
                armed: true,
            },
        ],
    );
    let deed = |message| LiveDeed::Message {
        source: LiveSource(1),
        message,
    };
    let (down, up) = (6_000, 14_000);
    let played = [
        (
            down,
            deed(MidiMessage::NoteOn {
                channel: 0,
                key: 45,
                velocity: 100,
            }),
        ),
        (
            up,
            deed(MidiMessage::NoteOff {
                channel: 0,
                key: 45,
            }),
        ),
    ];
    let perform = |cut: usize| {
        let mut engine = Engine::new(RATE);
        let plan = Player::new().plan(&session);
        let mut out = vec![0.0; 64_000 * 2];
        for (index, block) in out.chunks_mut(cut * 2).enumerate() {
            let start = index * cut;
            let events: Vec<LiveEvent> = played
                .iter()
                .filter(|(at, _)| (start..start + block.len() / 2).contains(at))
                .map(|(at, deed)| LiveEvent {
                    offset: at - start,
                    deed: *deed,
                })
                .collect();
            engine.render_live(&plan, &events, block);
        }
        out
    };
    let heard = perform(64_000);
    assert!(bits(&heard) == bits(&perform(333)), "ブロックの切り方");
    let still = once(&session, 64_000);
    let ducked = heard.iter().zip(&still).position(|(a, b)| a != b);
    let first = ducked.expect("下がっていません") / 2;
    // 弾いた音も、下がる音も、同じだけ (先読みの 1.5 ms) 遅れて出る。
    assert!((down..down + 200).contains(&first), "{first}");
    let peak = |sound: &[f32]| {
        let part = &sound[10_000 * 2..12_000 * 2];
        part.iter().fold(0.0f32, |top, x| top.max(x.abs()))
    };
    assert!(peak(&heard) < peak(&still) * 0.2);
    // 60 ms のリリースで、下げる量がちょうど 0 になったあと (40 dB が 1e-4 dB を切るまで、13 倍)。
    assert!(heard[60_000 * 2..] == still[60_000 * 2..], "戻っていません");
}

/// 頭に戻したエンジンは、何も鳴らしていなかったのと同じ音を出す: どの種類のデバイスでも、鍵のあるものでも、鳴り始めるまで
/// 休んでいても、先読みと鍵の線に、前の音は残っていない。
#[test]
fn after_a_reset_every_device_sounds_as_if_nothing_had_been_played() {
    let silent_start = |track: usize| {
        [
            Command::NoteRemove {
                track: track.into(),
                scene: 1.into(),
                note: 1.into(),
            },
            Command::NoteAdd {
                track: track.into(),
                scene: 1.into(),
                pitch: 45,
                start: 0.1,
                length: 0.5,
                velocity: 100,
            },
        ]
    };
    let mut commands: Vec<Command> = (1..=3).flat_map(silent_start).collect();
    let effects = DeviceKind::ALL.into_iter();
    for kind in effects.filter(|kind| kind.part() == ChainPart::Audio) {
        let session = edited(&trio(), &commands);
        let session = edited(&session, &[insert(1, 2, kind)]);
        sounds_new_after_a_reset(&session, &format!("{kind:?}"));
    }
    // 鍵のほうが早い (鍵の線で待つ) のと、鍵のほうが遅い (自分の線で待つ) の。
    commands.extend([
        insert(1, 2, DeviceKind::Compressor),
        set(1, 2, ParamId::CompThresholdDb, -50.0),
        key(1, 2, 2),
    ]);
    for late in [1usize, 2] {
        let session = edited(&trio(), &commands);
        let session = edited(&session, &[insert(late, 2, DeviceKind::Saturator)]);
        sounds_new_after_a_reset(&session, &format!("late {late}"));
    }
}

fn sounds_new_after_a_reset(session: &Session, name: &str) {
    let plan = Player::new().plan(session);
    let mut engine = Engine::new(RATE);
    let mut hear = || {
        let mut out = vec![0.0; 10_000 * 2];
        engine.render(&plan, &mut out);
        engine.reset();
        out
    };
    let first = hear();
    assert!(first.iter().any(|x| *x != 0.0), "{name}");
    assert!(
        bits(&hear()) == bits(&first),
        "{name}: 前の音が残っています"
    );
}

/// 画面と `show` に出す、鍵を待つフレーム数: 鍵のほうが遅いぶんだけで、デバイスの遅れは数えない。早い鍵なら 0。
#[test]
fn the_wait_for_the_key_is_told_apart_from_the_latency_of_the_device() {
    let waits = |commands: &[Command]| -> Vec<u32> {
        let session = edited(&trio(), commands);
        let waits = key_waits(session.project(), SampleRate::clamped(RATE));
        waits.into_iter().map(|(_, wait)| wait).collect()
    };
    let compressor = insert(1, 2, DeviceKind::Compressor);
    let late = |track| insert(track, 2, DeviceKind::Saturator);
    assert_eq!(waits(std::slice::from_ref(&compressor)), Vec::<u32>::new());
    assert_eq!(waits(&[compressor.clone(), key(1, 2, 2)]), [0]);
    assert_eq!(waits(&[compressor.clone(), key(1, 2, 2), late(2)]), [38]);
    assert_eq!(waits(&[compressor, late(1), key(1, 3, 2)]), [0]);
}

/// 違う鍵を聞くコンプレッサーがいくつあっても、同じ中身の計画に取り替えただけで、聞く相手が入れ替わることはない。
#[test]
fn every_device_keeps_its_own_key_across_a_plan_swap() {
    let commands = [
        key(1, 2, 2),
        insert(1, 3, DeviceKind::Compressor),
        set(1, 3, ParamId::CompThresholdDb, -50.0),
        key(1, 3, 3),
    ];
    let session = edited(&trio(), &commands);
    let mut player = Player::new();
    let mut heard = Vec::new();
    for _ in 0..10 {
        heard.extend(player.play(&session, 3_000));
    }
    assert!(
        bits(&heard) == bits(&once(&session, 30_000)),
        "聞く相手が入れ替わりました"
    );
}

/// 鍵を待って遅れの延びたデバイスを抜くと、溜めた線のうしろのほうを読みながら消える。それは、鳴っているあいだに通した音で、挿す前の音
/// ではない: 待機の検査 (`DeviceSlot::waits_enough`) は、ふだん通した音も数える。
#[test]
fn removing_a_device_that_waited_for_a_late_key_is_no_fault() {
    let mut commands: Vec<Command> = Vec::new();
    commands.extend((0..6).map(|_| insert(2, 2, DeviceKind::Limiter)));
    let late = edited(&trio(), &commands);
    let held = edited(&late, &[insert(1, 2, DeviceKind::Compressor)]);
    let keyed = edited(&held, &[key(1, 2, 2)]);
    let gone = edited(
        &keyed,
        &[Command::DeviceRemove {
            track: 1.into(),
            device: 2.into(),
        }],
    );
    let mut player = Player::new();
    for session in [&late, &held, &keyed, &gone] {
        player.play(session, 2_000);
    }
}

/// マスターのデバイスの状態は、計画が替わっても続く: 1 つの計画で続けて鳴らしても、1 フレームごとに中身の同じ計画へ替えても、
/// 途中で鍵をつないでも、音は 1 ビットも違わない。トラックのデバイスも同じ (ノートのデバイスのあるなしによらない)。
#[test]
fn the_devices_of_the_master_go_on_when_the_plan_changes() {
    let kinds = [
        DeviceKind::Compressor,
        DeviceKind::Limiter,
        DeviceKind::Delay,
        DeviceKind::Filter,
    ];
    for (kind, notes) in kinds
        .into_iter()
        .flat_map(|kind| [(kind, false), (kind, true)])
    {
        for (host, at) in [(Host::Master, 1), (HostRef::from(2usize), 2)] {
            for waited in [1usize, 71, 72, 73, 200] {
                let mut session = trio();
                if notes {
                    session = edited(&session, &[insert(1, 1, DeviceKind::Arpeggiator)]);
                }
                let (mut whole, mut cut) = (Player::new(), Player::new());
                let mut steps = vec![(insert(host, at, kind), waited)];
                if kind == DeviceKind::Compressor {
                    steps.push((key(host, at, 1), 276));
                }
                for (command, frames) in steps {
                    session = edited(&session, &[command]);
                    let expected = whole.play(&session, frames);
                    let heard: Vec<f32> = (0..frames).flat_map(|_| cut.play(&session, 1)).collect();
                    assert!(
                        bits(&expected) == bits(&heard),
                        "{kind:?} {host:?} {waited} (ノートのデバイス: {notes})"
                    );
                }
            }
        }
    }
}
