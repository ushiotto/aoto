//! リターン・グループ・センドと、遅れをそろえる仕組み (`docs/architecture.md`「音の行き先」)。
//!
//! どの道を通っても同じ量・同じフレームで着くことは、エンジンとは別の書き方で確かめる: トラック 1 本ずつの音を、
//! マスターまでの道をすべて数え上げた和 ([`paths`]) で重ねたものと、エンジンの出力を比べる。

#![cfg(test)]

use aoto_core::strategies::routing;
use aoto_core::{
    Command, DelaySync, DeviceKind, Filter, Generation, Host, HostRef, LaunchQuantize, MixParam,
    ParamId, ParamValue, Project, Session, SongPosition, Track, TrackId, TrackRole,
    MAX_EFFECTS_PER_TRACK, MAX_GROUP_DEPTH, MAX_RETURNS, MAX_TRACKS,
};
use aoto_engine::chain::TailBound;
use aoto_engine::meters::{Board, Follower};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::route::max_compensation_frames;
use aoto_engine::{analyze, render_blocks, render_offline, Engine, Export};
use proptest::prelude::*;

const RATE: u32 = 48_000;
const LATE: usize = 38;
/// 5 ms。
const SWITCH: usize = 240;

fn name() -> String {
    "x".to_owned()
}

fn edited(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn output(track: usize, group: impl Into<Option<usize>>) -> Command {
    Command::TrackSetOutput {
        track: track.into(),
        group: group.into().map(Into::into),
    }
}

fn send(track: usize, to: usize, level_db: f32) -> Command {
    Command::SendSet {
        track: track.into(),
        to: to.into(),
        level_db,
    }
}

fn pre(track: usize, to: usize, pre: bool) -> Command {
    Command::SendSetPre {
        track: track.into(),
        to: to.into(),
        pre,
    }
}

fn mix(track: usize, param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param,
        value,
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

fn remove(track: impl Into<HostRef>, device: usize) -> Command {
    Command::DeviceRemove {
        track: track.into(),
        device: device.into(),
    }
}

/// 遅れるだけの、音を変えないデバイス (歪ませた音を混ぜないサチュレーター)。
fn delay(track: usize, position: usize) -> [Command; 2] {
    [
        insert(track, position, DeviceKind::Saturator),
        set(track, position, ParamId::SatMix, 0.0),
    ]
}

/// 鳴り続けるローパスのノコギリ波を鳴らすトラック `voices` 本 (低い音なので、隣のフレームとの差は小さい)。起動してある。
fn band(voices: usize) -> Session {
    let mut commands = vec![
        Command::SceneAdd { name: name() },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
    ];
    for voice in 1..=voices {
        commands.push(Command::TrackAdd { name: name() });
        commands.push(Command::ClipSet {
            track: voice.into(),
            scene: 1.into(),
            name: name(),
        });
        commands.push(Command::NoteAdd {
            track: voice.into(),
            scene: 1.into(),
            pitch: 33 + 5 * u8::try_from(voice).expect("few voices"),
            start: 0.0,
            length: 3.0,
            velocity: 60,
        });
        commands.push(set(voice, 4, ParamId::Filter, Filter::Lowpass));
        commands.push(set(voice, 4, ParamId::CutoffHz, 400.0));
        commands.push(set(voice, 5, ParamId::GainDb, -9.0));
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    edited(&Session::default(), &commands)
}

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    )
}

fn play(engine: &mut Engine, session: &Session, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    engine.render(&plan(session), &mut out);
    out
}

fn once(session: &Session, frames: usize) -> Vec<f32> {
    play(&mut Engine::new(RATE), session, frames)
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|x| x.to_bits()).collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

fn gain(db: f32) -> f64 {
    10f64.powf(f64::from(db) / 20.0)
}

/// 隣のフレームとの、いちばん大きな差。
fn step(samples: &[f32]) -> f32 {
    let pairs = samples.iter().zip(samples.iter().skip(2));
    pairs.fold(0.0, |step, (a, b)| step.max((a - b).abs()))
}

fn assert_close(heard: &[f32], expected: &[f32], within: f32, what: &str) {
    assert_eq!(heard.len(), expected.len());
    for (index, (heard, expected)) in heard.iter().zip(expected).enumerate() {
        assert!(
            (heard - expected).abs() < within,
            "{what}: フレーム {}: {heard} (期待は {expected})",
            index / 2
        );
    }
}

fn shifted(samples: &[f32], frames: usize) -> Vec<f32> {
    let mut late = vec![0.0; frames * 2];
    late.extend_from_slice(&samples[..samples.len() - frames * 2]);
    late
}

/// `track` からマスターまでの道をすべて数え上げる: 左右の量 `gains` と、遅れ `late` を、1 本ずつ `found` に足す。
fn paths(
    project: &Project,
    track: &Track,
    gains: [f64; 2],
    late: usize,
    found: &mut Vec<([f64; 2], usize)>,
) {
    let heard = project.heard();
    let at = project.tracks.iter().position(|t| t.id == track.id);
    let heard = &heard[at.expect("a track of the project")];
    let devices = track.devices.iter();
    let own = devices.filter(|d| d.kind() == DeviceKind::Saturator);
    let late = late + own.count() * LATE;
    let pan = f64::from(track.strip.pan);
    let volume = gain(track.strip.volume_db);
    let fader = [volume * (1.0 - pan).min(1.0), volume * (1.0 + pan).min(1.0)];
    let times = |by: [f64; 2]| [gains[0] * by[0], gains[1] * by[1]];
    let next = |id: TrackId| {
        let mut tracks = project.tracks.iter();
        tracks.find(|t| t.id == id).expect("a target exists")
    };
    for (send, open) in track.sends.iter().zip(&heard.sends) {
        let level = gain(send.level_db) * f64::from(u8::from(*open));
        let by = if send.pre { [1.0; 2] } else { fader };
        let by = by.map(|side| side * level);
        paths(project, next(send.to), times(by), late, found);
    }
    let by = fader.map(|side| side * f64::from(u8::from(heard.output)));
    match track.output {
        Some(group) => paths(project, next(group), times(by), late, found),
        None => found.push((times(by), late)),
    }
}

/// エンジンが出すはずの音: 声 1 本ずつの音 `alone` に、道の和をかけて重ね、いちばん遅い道のぶんだけ遅らせる。
fn expected(project: &Project, alone: &[Vec<f32>]) -> (Vec<f32>, usize) {
    let mut slowest = 0;
    let mut sum = vec![0.0f64; alone[0].len()];
    for track in &project.tracks {
        let mut found = Vec::new();
        paths(project, track, [1.0; 2], 0, &mut found);
        slowest = found
            .iter()
            .map(|(_, late)| *late)
            .fold(slowest, usize::max);
        let voices = project.tracks.iter().filter(|t| t.role == TrackRole::Track);
        let voice = voices.zip(alone).find(|(voice, _)| voice.id == track.id);
        let Some((_, alone)) = voice else {
            continue;
        };
        for side in 0..2 {
            let gain: f64 = found.iter().map(|(gains, _)| gains[side]).sum();
            let pairs = sum.iter_mut().zip(alone).skip(side).step_by(2);
            pairs.for_each(|(sum, x)| *sum += gain * f64::from(*x));
        }
    }
    #[expect(clippy::cast_possible_truncation, reason = "出力と同じ桁にする")]
    let sum: Vec<f32> = sum.into_iter().map(|x| x as f32).collect();
    (shifted(&sum, slowest), slowest)
}

/// 声 1 本ずつの音 (行き先も、遅れも、ストリップの値もない)。
fn alone(voices: usize, frames: usize) -> Vec<Vec<f32>> {
    let full = band(voices);
    let voice = |own: usize| {
        let others = (1..=voices).filter(|other| *other != own);
        let mute = others.map(|other| Command::TrackSetMute {
            track: other.into(),
            muted: true,
        });
        once(&edited(&full, &mute.collect::<Vec<_>>()), frames)
    };
    (1..=voices).map(voice).collect()
}

const VOICES: usize = 3;
/// 声 3 本、グループ 4 つ、リターン 4 つ。
const STRIPS: usize = VOICES + 8;

/// 行き先のないリターンとグループを足した、つなぐ前のもの。
fn desk() -> Session {
    let buses = [
        Command::GroupAdd { name: name() },
        Command::ReturnAdd { name: name() },
    ];
    edited(&band(VOICES), &vec![buses; 4].concat())
}

/// つなぐ・遅らせる・動かす編集 (断られるものも混ざる)。音を変えるデバイスは使わない。
fn wiring() -> impl Strategy<Value = Vec<Command>> {
    let strip = || 1..=STRIPS;
    let group = (0usize..4).prop_map(|n| VOICES + 1 + 2 * n);
    let to = || (0usize..4).prop_map(|n| VOICES + 2 + 2 * n);
    let level = || -24.0f32..=6.0;
    prop_oneof![
        3 => (strip(), prop::option::weighted(0.9, group)).prop_map(|(t, g)| vec![output(t, g)]),
        5 => (strip(), to(), level()).prop_map(|(t, to, db)| vec![send(t, to, db)]),
        2 => (strip(), to(), any::<bool>()).prop_map(|(t, to, on)| vec![pre(t, to, on)]),
        4 => (strip(), any::<bool>()).prop_map(|(t, first)| {
            let position = if t <= VOICES { 2 } else { 1 };
            // うしろにもう 1 つ重ねることもある。
            let mut commands = delay(t, position).to_vec();
            if first {
                commands.extend(delay(t, position));
            }
            commands
        }),
        2 => (strip(), level()).prop_map(|(t, db)| vec![mix(t, MixParam::VolumeDb, db)]),
        1 => (strip(), -1.0f32..=1.0).prop_map(|(t, pan)| vec![mix(t, MixParam::Pan, pan)]),
        1 => (strip(), any::<bool>()).prop_map(|(t, muted)| vec![Command::TrackSetMute {
            track: t.into(), muted,
        }]),
        1 => (strip(), any::<bool>()).prop_map(|(t, soloed)| vec![Command::TrackSetSolo {
            track: t.into(), soloed,
        }]),
    ]
}

/// 通るものだけを当てる。
fn wired(session: &Session, edits: &[Vec<Command>]) -> Session {
    let mut session = session.clone();
    for commands in edits {
        let _ = session.transact(commands, None, None);
    }
    session
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// どんなつなぎ方でも、1 つの音は、どの道を通っても同じフレームに、道の量の和で着く。
    #[test]
    fn every_path_of_a_source_arrives_on_the_same_frame_at_its_level(
        edits in prop::collection::vec(wiring(), 0..24)
    ) {
        const FRAMES: usize = 3_000;
        let session = wired(&desk(), &edits);
        let (expected, late) = expected(session.project(), &alone(VOICES, FRAMES));
        prop_assert_eq!(plan(&session).latency_frames() as usize, late);
        let within = 1e-6 * peak(&expected).max(1.0) + 1e-5;
        assert_close(&once(&session, FRAMES), &expected, within, "graph");
    }

    /// つなぎ替えながら鳴らしても、つなぎ終われば、はじめからそうだったのと同じ音になる。
    #[test]
    fn rewiring_while_sounding_ends_where_the_new_wiring_would_have_been(
        first in prop::collection::vec(wiring(), 0..12),
        then in prop::collection::vec(wiring(), 1..6),
        back in 0usize..3,
    ) {
        const BEFORE: usize = 2_000;
        const AFTER: usize = 5_000;
        let before = wired(&desk(), &first);
        let mut after = wired(&before, &then);
        for _ in 0..back {
            let _ = after.dispatch(&Command::Undo);
        }
        let mut engine = Engine::new(RATE);
        play(&mut engine, &before, BEFORE);
        let heard = play(&mut engine, &after, AFTER);
        let (expected, late) = expected(after.project(), &alone(VOICES, BEFORE + AFTER));
        // 待つのは、変わった遅れのぶん。そのあと 5 ms でつなぐ。
        let settled = late + 2 * SWITCH + 200;
        prop_assume!(settled < AFTER);
        let within = 2e-6 * peak(&expected).max(1.0) + 2e-5;
        assert_close(
            &heard[settled * 2..], &expected[(BEFORE + settled) * 2..], within, "rewired",
        );
    }
}

/// 余韻を持つデバイスを、声とバスとマスターのどれかに挿す。
fn colouring() -> impl Strategy<Value = Vec<Command>> {
    let hosts = (1..=STRIPS).map(HostRef::from).chain([Host::Master]);
    colouring_of(hosts.collect())
}

fn colouring_of(hosts: Vec<HostRef>) -> impl Strategy<Value = Vec<Command>> {
    (prop::sample::select(hosts), 0usize..8).prop_map(|(track, kind)| {
        let voice = (1..=VOICES).any(|voice| track == voice.into());
        let at = if voice { 2 } else { 1 };
        match kind {
            0 => vec![
                insert(track, at, DeviceKind::Filter),
                set(track, at, ParamId::Filter, Filter::Bandpass),
                set(track, at, ParamId::Resonance, 0.97),
            ],
            1 => vec![
                insert(track, at, DeviceKind::Crush),
                set(track, at, ParamId::CrushRateHz, 5_000.0),
            ],
            2 => vec![remove(track, at)],
            3 => vec![Command::DeviceMove {
                track,
                device: at.into(),
                position: at + 1,
                chain: None,
            }],
            // 止めたあと、また鳴る: 間隔は 10 ms。
            4 => vec![
                insert(track, at, DeviceKind::Delay),
                set(track, at, ParamId::DelaySync, DelaySync::Free),
                set(track, at, ParamId::DelayTimeMs, 10.0),
            ],
            5 => vec![
                insert(track, at, DeviceKind::Reverb),
                set(track, at, ParamId::ReverbSize, 0.2),
                set(track, at, ParamId::ReverbMix, 1.0),
            ],
            _ => vec![insert(track, at, DeviceKind::Saturator)],
        }
    })
}

fn moving() -> impl Strategy<Value = Vec<Command>> {
    let beats = SongPosition::Beats;
    prop_oneof![
        6 => wiring(),
        3 => colouring(),
        3 => routing().prop_map(|command| vec![command]),
        1 => Just(vec![Command::Undo]),
        1 => Just(vec![Command::Redo]),
        2 => Just(vec![Command::TransportStop]),
        3 => Just(vec![Command::TransportStart]),
        1 => (0.0f64..4.0).prop_map(move |at| vec![Command::TransportSeek { position: beats(at) }]),
        1 => (1..=VOICES).prop_map(|t| vec![Command::TrackStopNow { track: t.into() }]),
        1 => any::<bool>().prop_map(|enabled| vec![Command::MetronomeSetEnabled { enabled }]),
        2 => Just(vec![Command::SceneLaunch { scene: 1.into() }]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// 音も、メーターも、ブロックの切り方によらない: つなぎ替え、止め、鳴らし直しのどこで切っても。
    /// ブロックごとに中身が同じ計画へ取り替えても、変わらない。
    #[test]
    fn a_moving_graph_sounds_the_same_however_the_blocks_are_cut(
        steps in prop::collection::vec((moving(), 1usize..2_500), 1..14),
        cuts in prop::collection::vec(1usize..700, 1..12),
    ) {
        let (mut whole, mut cut) = (Engine::new(RATE), Engine::new(RATE));
        // 片方は、アプリと同じに、続けて作った計画: 長い履歴の置き場は、デバイスに 1 つ。
        let mut planner = Planner::new(RATE);
        let mut session = desk();
        let mut sizes = cuts.iter().cycle();
        for (commands, frames) in &steps {
            for command in commands {
                let _ = session.dispatch(command);
            }
            let expected = play(&mut whole, &session, *frames);
            let mut heard = Vec::new();
            while heard.len() < frames * 2 {
                let size = sizes.next().expect("cycle").min(&(frames - heard.len() / 2)).to_owned();
                let same = planner.plan(Generation::FIRST, session.project(), session.runtime()).expect("room");
                let mut block = vec![0.0; size * 2];
                cut.render(&same, &mut block);
                heard.extend(block);
            }
            prop_assert!(bits(&heard) == bits(&expected), "{:?}", commands);
            prop_assert_eq!(levels(&cut), levels(&whole));
        }
    }
}

/// 上の性質の、めったに引かれない例 (#288): 抜いたフィルターが消えきったあとのマスターで、2 つの余韻が
/// 打ち消し合って、和が 32-bit float の非正規化数になる。
#[test]
fn tails_that_cancel_on_the_master_after_its_device_left_do_not_depend_on_the_blocks() {
    let master = HostRef::Master;
    let position = SongPosition::Beats(2.590_560_385_855_71);
    let steps = [
        (vec![Command::TransportSeek { position }], 1_546),
        (vec![output(1, None)], 927),
        (vec![Command::ReturnAdd { name: name() }], 1_324),
        (
            vec![
                insert(master, 1, DeviceKind::Filter),
                set(master, 1, ParamId::Filter, Filter::Bandpass),
                set(master, 1, ParamId::Resonance, 0.97),
            ],
            2_361,
        ),
        (vec![output(1, None)], 2_189),
        (vec![Command::MetronomeSetEnabled { enabled: false }], 1_024),
        (vec![send(2, 5, 0.0)], 1_249),
        (vec![remove(master, 1)], 1_024),
    ];
    for size in [1, 64, 512] {
        let (mut whole, mut cut) = (Engine::new(RATE), Engine::new(RATE));
        let mut session = desk();
        for (commands, frames) in &steps {
            session = edited(&session, commands);
            let expected = play(&mut whole, &session, *frames);
            let same = plan(&session);
            let mut heard = vec![0.0; frames * 2];
            for block in heard.chunks_mut(size * 2) {
                cut.render(&same, block);
            }
            assert!(bits(&heard) == bits(&expected), "{size}: {commands:?}");
        }
    }
}

/// シーン 2 が、何も鳴らないクリップだけの [`desk`] を、`edits` でつないだもの。
fn loud(edits: &[Vec<Command>]) -> Session {
    let mut commands = vec![Command::SceneAdd { name: name() }];
    commands.extend((1..=VOICES).map(|voice| Command::ClipSet {
        track: voice.into(),
        scene: 2.into(),
        name: name(),
    }));
    wired(&edited(&desk(), &commands), edits)
}

/// すべての声を、すぐに止める。
fn stopped(session: &Session) -> Session {
    let stop = (1..=VOICES).map(|voice| Command::TrackStopNow {
        track: voice.into(),
    });
    edited(session, &stop.collect::<Vec<_>>())
}

/// 声を止めてから、全員が黙るまでのフレーム数の上界。音は送り元から順に 1 段ずつ終わり、1 段が足すのは、余韻を消しきるまで
/// (`bound`) と、遅れをそろえる線を出しきるまで。線を持つトラックは、出しきるまで、どの道の先にも「まだ鳴っている」と伝える
/// (`Route::extent` と `Edge::reach`) ので、線の長さも段ごとに足す。マスターは線を持たない。
fn silent_after(session: &Session, bound: TailBound) -> usize {
    let tails = (STRIPS + 1) * (bound.limit + bound.fade) as usize;
    SWITCH + tails + STRIPS * plan(session).latency_frames() as usize
}

/// `first` を鳴らして止め、黙ってから `rest` フレーム休み、`then` を加えてシーン 1 を鳴らした音。
fn heard_again(first: &Session, bound: TailBound, rest: usize, then: &[Vec<Command>]) -> Vec<f32> {
    let stopped = stopped(first);
    let mut engine = Engine::new(RATE).with_tail(bound);
    play(&mut engine, first, 3_000);
    play(&mut engine, &stopped, silent_after(first, bound));
    let after = play(&mut engine, &stopped, rest);
    assert_eq!(peak(&after), 0.0);
    let again = [Command::SceneLaunch { scene: 1.into() }];
    play(&mut engine, &edited(&wired(&stopped, then), &again), 2_500)
}

/// `loud` と同じつなぎ方で、1 度も音を出していないもの。
fn never_sounded(loud: &Session) -> Session {
    edited(loud, &[Command::SceneLaunch { scene: 2.into() }])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// 鳴り終わった音は、そのあとのどのサンプルにも影響しない: リターンやグループの余韻も、遅れをそろえる線に残った音も。
    /// 全員が黙ってから鳴らし直すと、1 度も音を出していないエンジンと 1 ビットも違わない (`tests/tails.rs` の、トラック 1 本での
    /// 決まりと同じ)。
    #[test]
    fn a_graph_that_has_fallen_silent_sounds_like_one_that_never_sounded(
        edits in prop::collection::vec(prop_oneof![2 => wiring(), 1 => colouring()], 0..20),
        limit in 0u32..600,
        fade in 0u32..300,
        rest in 0usize..200,
        then in prop::option::of(wiring()),
    ) {
        let (loud, bound) = (loud(&edits), TailBound { limit, fade });
        let heard = |first: &Session| bits(&heard_again(first, bound, rest, then.as_slice()));
        prop_assert!(heard(&loud) == heard(&never_sounded(&loud)));
    }
}

/// 上の決まりの、でたらめな入力が見つけた例 (#336)。5 は、9 のサチュレーターに合わせてマスターへの道を遅らせ、その線を
/// 出しきるまで、遅れのない 9 への道にも、まだ鳴っていると伝える。だから 9 は、声が止まって線 1 本ぶん遅れて、終わり始める。
#[test]
fn a_return_fed_by_a_delayed_one_ends_a_line_later_and_leaves_nothing() {
    let loud = loud(&[
        vec![insert(9, 1, DeviceKind::Saturator)],
        vec![send(1, 5, 0.0)],
        vec![send(5, 9, 0.0)],
    ]);
    let bound = TailBound { limit: 0, fade: 0 };
    let mut engine = Engine::new(RATE).with_tail(bound);
    play(&mut engine, &loud, 3_000);
    let end = silent_after(&loud, bound);
    let after = play(&mut engine, &stopped(&loud), 2 * end);
    let sounds = |frame: &[f32]| frame.iter().any(|x| *x != 0.0);
    let last = after.chunks(2).rposition(sounds).expect("the fade") + 1;
    assert!((SWITCH + LATE + 1..=end).contains(&last), "{last} {end}");
    let heard = |first: &Session| bits(&heard_again(first, bound, 0, &[]));
    assert!(
        heard(&loud) == heard(&never_sounded(&loud)),
        "鳴り終わった音が、次の音を変えました"
    );
}

/// 閉じきった道は、計画がもう 1 つ届いて片付いたかどうかによらず、もうないもの (つなぎ戻すと、新しい道として開く)。
#[test]
fn a_path_that_has_closed_is_gone_whether_or_not_another_plan_arrived() {
    let late = edited(&desk(), &delay(2, 2));
    let grouped = edited(&late, &[output(1, 4)]);
    let back = edited(&grouped, &[Command::Undo]);
    let sound = |after_closing: &[usize]| {
        let mut engine = Engine::new(RATE);
        play(&mut engine, &late, 730);
        for frames in after_closing {
            play(&mut engine, &grouped, *frames);
        }
        bits(&play(&mut engine, &back, 600))
    };
    let whole = sound(&[404]);
    assert!(
        sound(&[SWITCH, 164]) == whole,
        "計画の届き方で音が変わりました"
    );
}

/// 送るのをやめたリターンの余韻は、道が閉じきったフレームから数える。計画がもう 1 つ届いたかどうかによらない。
#[test]
fn a_return_no_longer_fed_rings_out_from_the_frame_the_send_has_closed() {
    let fed = ringing();
    let cut = edited(
        &fed,
        &[Command::SendRemove {
            track: 1.into(),
            to: 2.into(),
        }],
    );
    let sound = |blocks: &[usize]| {
        let mut engine = Engine::new(RATE);
        play(&mut engine, &fed, 5_000);
        let mut out = Vec::new();
        for frames in blocks {
            out.extend(play(&mut engine, &cut, *frames));
        }
        bits(&out)
    };
    let whole = sound(&[RATE as usize * 3, 1]);
    for first in [100, SWITCH, SWITCH + 1, 1_000] {
        let cut = sound(&[first, RATE as usize * 3 - first, 1]);
        assert!(cut == whole, "{first}");
    }
}

/// トラックごとのメーター (計画の並び順ではなく、トラックの ID で引く)。
fn levels(engine: &Engine) -> Vec<(u64, [f32; 2], u64)> {
    let board = Board::default();
    engine.publish_meters(&board);
    let mut follower = Follower::default();
    let reading = follower
        .read(&board, Generation::FIRST)
        .expect("one writer");
    let Some(reading) = reading else {
        return Vec::new();
    };
    let ids = 1..200u64;
    let level = |id: u64| {
        let track: TrackId = serde_json::from_value(id.into()).expect("id");
        let level = reading.track(track);
        (id, level.peak, level.over)
    };
    ids.map(level).collect()
}

/// 送った量: あとから送るセンドは、音量とパンに従い、前から送るセンドは従わない。ミュートでは、前から送るものだけが残る。
#[test]
fn a_send_carries_its_level_after_or_before_the_strip() {
    const FRAMES: usize = 2_000;
    let source = once(&band(1), FRAMES);
    let wet = |commands: &[Command]| {
        // リターンだけを聞く (ソロ)。
        let mut all = vec![Command::ReturnAdd { name: name() }, send(1, 2, -6.0)];
        all.extend_from_slice(commands);
        all.push(Command::TrackSetSolo {
            track: 2.into(),
            soloed: true,
        });
        once(&edited(&band(1), &all), FRAMES)
    };
    let strip = [
        mix(1, MixParam::VolumeDb, -12.0),
        mix(1, MixParam::Pan, 0.5),
    ];
    let muted = Command::TrackSetMute {
        track: 1.into(),
        muted: true,
    };
    let scaled = |left: f64, right: f64| -> Vec<f32> {
        let sides = [left, right].into_iter().cycle();
        #[expect(clippy::cast_possible_truncation, reason = "出力と同じ桁にする")]
        let scale = |(x, side): (&f32, f64)| (f64::from(*x) * side) as f32;
        source.iter().zip(sides).map(scale).collect()
    };
    let (level, both) = (gain(-6.0), gain(-18.0));
    let with = |more: &[Command]| wet(&[&strip[..], more].concat());
    assert_close(&wet(&[]), &scaled(level, level), 1e-6, "post, neutral");
    assert_close(&with(&[]), &scaled(both * 0.5, both), 1e-6, "post");
    let before = pre(1, 2, true);
    let full = scaled(level, level);
    assert_close(&with(std::slice::from_ref(&before)), &full, 1e-6, "pre");
    assert_close(&with(&[before, muted.clone()]), &full, 1e-6, "pre, muted");
    assert_eq!(peak(&with(&[muted])), 0.0, "post, muted");
    // エネルギーで見ても、量のとおり。
    let energy = |x: &[f32]| x.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
    let ratio = energy(&wet(&[])) / energy(&source);
    assert!((ratio - level * level).abs() < 1e-6, "{ratio}");
}

/// いちばん長い道をいちばん遅いデバイスで埋めると、遅れは上限ちょうど。遅れのないトラックも、そこにそろう。
#[test]
fn the_longest_path_reaches_the_stated_bound_and_still_lines_up() {
    let mut commands = Vec::new();
    // 声 1 → グループ 8 段 → リターン 12 段。声 2 は、まっすぐマスターへ。
    let first = 3;
    for _ in 0..MAX_GROUP_DEPTH {
        commands.push(Command::GroupAdd { name: name() });
    }
    for _ in 0..MAX_RETURNS {
        commands.push(Command::ReturnAdd { name: name() });
    }
    commands.push(output(1, first));
    let last = first + MAX_GROUP_DEPTH + MAX_RETURNS;
    for strip in first..last - 1 {
        commands.push(if strip + 1 < first + MAX_GROUP_DEPTH {
            output(strip, strip + 1)
        } else {
            send(strip, strip + 1, 0.0)
        });
    }
    // 途中で漏れる音を消し、最後のリターンだけを聞く。
    commands.extend((0..4).map(|_| remove(1, 2)));
    for strip in std::iter::once(1).chain(first..last) {
        let at = if strip == 1 { 2 } else { 1 };
        for _ in 0..MAX_EFFECTS_PER_TRACK {
            commands.extend(delay(strip, at));
        }
    }
    let session = edited(&band(2), &commands);
    let bound = 21 * 15 * 38;
    assert!(bound <= max_compensation_frames(aoto_core::SampleRate::clamped(RATE)) as usize);
    assert_eq!(plan(&session).latency_frames() as usize, bound);
    let frames = bound + 1_500;
    let heard = once(&session, frames);
    assert_eq!(peak(&heard[..bound * 2]), 0.0);
    // 声 1 はデバイスを抜いてあるので、同じものを単独で鳴らして比べる。
    let bare = edited(&band(2), &(0..4).map(|_| remove(1, 2)).collect::<Vec<_>>());
    let mute = |track: usize| Command::TrackSetMute {
        track: track.into(),
        muted: true,
    };
    let voices = [
        once(&edited(&bare, &[mute(2)]), frames),
        once(&edited(&bare, &[mute(1)]), frames),
    ];
    let (expected, _) = expected(session.project(), &voices);
    assert_close(&heard, &expected, 1e-4, "longest");
}

/// 遅れのあるデバイスを、鳴らしている最中に挿す・抜く・Undo する: 音が飛ばない。ほかのトラックも、一緒に動く。
#[test]
fn inserting_and_removing_a_late_device_while_sounding_does_not_step() {
    let dry = edited(&band(2), &[output(1, None)]);
    let steady = step(&once(&dry, 20_000)[4_000..]);
    for (what, track, position) in [("track", 1, 2), ("end of the chain", 1, 6), ("bus", 3, 1)] {
        let dry = edited(&dry, &[Command::GroupAdd { name: name() }, output(1, 3)]);
        let late = edited(&dry, &delay(track, position));
        let mut engine = Engine::new(RATE);
        play(&mut engine, &dry, 6_000);
        let mut heard = Vec::new();
        for (session, frames) in [
            (&late, 2_000),
            (&dry, 2_000),
            // つなぎ終わる前に、行ったり来たりする。
            (&late, 100),
            (&dry, 60),
            (&late, 30),
            (&dry, 90),
            (&late, 2_000),
        ] {
            heard.extend(play(&mut engine, session, frames));
        }
        let largest = step(&heard);
        assert!(
            largest < steady * 1.5,
            "{what}: 差が {largest} (ふだんは {steady})"
        );
        // 最後は、はじめから挿してあったのと同じ。
        let whole = once(&late, 6_000 + heard.len() / 2);
        assert_close(
            &heard[heard.len() - 1_000..],
            &whole[whole.len() - 1_000..],
            1e-5,
            what,
        );
    }
}

/// 鳴っている途中で `before` を `after` にしても、何も変えなかったときとの違いは、少しずつ (1 フレームに、いちばん大きな音の
/// 5% まで) しか広がらない。波のどこで変えても。
fn assert_gradual(before: &Session, after: &Session, what: &str) {
    for at in [6_000, 6_111, 6_257, 6_390, 6_500, 6_640] {
        let run = |then: &Session| {
            let mut engine = Engine::new(RATE);
            play(&mut engine, before, at);
            play(&mut engine, then, 1_000)
        };
        let (kept, moved) = (run(before), run(after));
        let mut apart = vec![0.0; 2];
        apart.extend(moved.iter().zip(&kept).map(|(a, b)| a - b));
        let largest = step(&apart);
        let limit = 0.05 * peak(&kept).max(peak(&moved));
        assert!(largest < limit, "{what} ({at}): {largest} (上限 {limit})");
    }
}

/// どのつなぎ替えも、少しずつ効く。
#[test]
fn every_edit_of_the_routing_takes_effect_gradually() {
    let base = edited(
        &band(2),
        &[
            Command::GroupAdd { name: name() },
            Command::GroupAdd { name: name() },
            Command::ReturnAdd { name: name() },
            output(2, 3),
            send(2, 5, 0.0),
        ],
    );
    let muted = Command::TrackSetMute {
        track: 3.into(),
        muted: true,
    };
    let soloed = Command::TrackSetSolo {
        track: 1.into(),
        soloed: true,
    };
    let removed = Command::SendRemove {
        track: 2.into(),
        to: 5.into(),
    };
    let quiet = edited(&base, &[mix(2, MixParam::VolumeDb, -30.0)]);
    for (what, from, commands) in [
        ("output", &base, vec![output(1, 3)]),
        ("output to the master", &base, vec![output(2, None)]),
        ("new send", &base, vec![send(1, 5, 0.0)]),
        ("send level", &base, vec![send(2, 5, -70.0)]),
        ("send removed", &base, vec![removed]),
        ("pre", &quiet, vec![pre(2, 5, true)]),
        ("mute", &base, vec![muted]),
        ("solo", &base, vec![soloed]),
        ("late track", &base, delay(1, 6).to_vec()),
        ("late group", &base, delay(3, 1).to_vec()),
        ("late return", &base, delay(5, 1).to_vec()),
    ] {
        let after = edited(from, &commands);
        assert_gradual(from, &after, what);
        assert_gradual(&after, from, &format!("{what}, undone"));
    }
}

/// 音源だけのトラック 1 本と、鳴らないトラック 1 本。ノートは短く、クリップはそのあとも続く。
fn plucked() -> Session {
    let mut commands = vec![Command::TrackAdd { name: name() }];
    commands.extend((0..4).map(|_| remove(1, 2)));
    let clip = (1.into(), 1.into());
    commands.extend([
        Command::NotesClear {
            track: clip.0,
            scene: clip.1,
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 57,
            start: 0.0,
            length: 0.1,
            velocity: 100,
        },
    ]);
    edited(&band(1), &commands)
}

/// 隣のトラックに合わせて遅らせている音は、チェーンが鳴り終わっても、最後の 1 フレームまで出る: ノートが終わっても、止めても。
#[test]
fn a_track_waiting_for_a_late_neighbour_is_heard_to_its_last_frame() {
    let plain = plucked();
    let late = edited(&plain, &delay(2, 2));
    let stop = |session: &Session| edited(session, &[Command::TransportStop]);
    for sounding in [900, 6_000] {
        let run = |session: &Session| {
            let mut engine = Engine::new(RATE);
            // 遅れより短いブロックで: 音が線の中だけにあるブロックがある。
            let mut heard = Vec::new();
            for block in 0..(sounding + 2_000) / 20 {
                let stopped = block * 20 >= sounding;
                let now = if stopped {
                    stop(session)
                } else {
                    session.clone()
                };
                heard.extend(play(&mut engine, &now, 20));
            }
            heard
        };
        let expected = shifted(&run(&plain), LATE);
        assert!(bits(&run(&late)) == bits(&expected), "{sounding}");
    }
}

/// 頭に戻したエンジン ([`Engine::reset`]) の線には、前の音が残っていない (同じ計画のまま、同じ置き場を使い続けても)。
#[test]
fn a_reset_engine_has_nothing_left_in_its_lines() {
    let late = plan(&edited(&band(2), &delay(2, 2)));
    let mut engine = Engine::new(RATE);
    let mut hear = |frames: usize| {
        let mut out = vec![0.0; frames * 2];
        engine.render(&late, &mut out);
        engine.reset();
        out
    };
    let first = hear(5_000);
    let again = hear(5_000);
    assert!(bits(&again) == bits(&first), "前の音が残っています");
}

/// 抜ききった遅れるデバイスは、置き場がまだ残っていても、もうない: 同じ計画のまま境界で止まったあとの余韻の長さも、
/// はじめから挿していなかったのと同じ。
#[test]
fn a_removed_late_device_no_longer_counts_in_the_tail() {
    let plain = edited(
        &band(1),
        &[
            insert(1, 6, DeviceKind::Filter),
            set(1, 6, ParamId::Filter, Filter::Lowpass),
            set(1, 6, ParamId::CutoffHz, 110.0),
            set(1, 6, ParamId::Resonance, 1.0),
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::Quarter,
            },
        ],
    );
    let with = edited(
        &plain,
        &[
            insert(1, 7, DeviceKind::Saturator),
            set(1, 7, ParamId::SatDriveDb, 36.0),
            set(1, 7, ParamId::SatMix, 1.0),
        ],
    );
    let run = |first: &Session| {
        let mut engine = Engine::new(RATE);
        play(&mut engine, first, 20_000);
        let stopping = [Command::TrackStop { track: 1.into() }];
        play(&mut engine, &edited(&plain, &stopping), RATE as usize * 4)
    };
    let end = |heard: &[f32]| heard.iter().rposition(|x| *x != 0.0).expect("a tail") / 2;
    let expected = end(&run(&plain));
    assert!(expected > 10_000, "{expected}");
    assert_eq!(end(&run(&with)), expected);
}

/// 遅れたトラックの隣で、送り先・出力の先・センドを替えても、音が飛ばない。
#[test]
fn rerouting_while_sounding_does_not_step() {
    let base = edited(
        &band(2),
        &[
            Command::GroupAdd { name: name() },
            Command::GroupAdd { name: name() },
            Command::ReturnAdd { name: name() },
        ],
    );
    let base = edited(&base, &delay(3, 1));
    let steady = step(&once(&base, 20_000)[4_000..]);
    let edits: [&[Command]; 8] = [
        &[output(1, 3)],
        &[output(1, 4)],
        &[output(3, 4), output(1, 3)],
        &[send(2, 5, 0.0)],
        &[pre(2, 5, true)],
        &[send(2, 5, -20.0)],
        &[Command::SendRemove {
            track: 2.into(),
            to: 5.into(),
        }],
        &[output(1, None)],
    ];
    let mut engine = Engine::new(RATE);
    play(&mut engine, &base, 6_000);
    let mut session = base;
    for commands in edits {
        session = edited(&session, commands);
        let largest = step(&play(&mut engine, &session, 1_500));
        // センドの分だけ音が大きくなる (2 本めが 2 倍)。
        assert!(
            largest < steady * 2.5,
            "{commands:?}: 差が {largest} (ふだんは {steady})"
        );
    }
}

/// よく響くリターン。声 1 から送る。
fn ringing() -> Session {
    edited(
        &band(1),
        &[
            Command::ReturnAdd { name: name() },
            send(1, 2, 0.0),
            insert(2, 1, DeviceKind::Filter),
            set(2, 1, ParamId::Filter, Filter::Lowpass),
            set(2, 1, ParamId::CutoffHz, 110.0),
            set(2, 1, ParamId::Resonance, 1.0),
        ],
    )
}

/// リターンは、送っていたトラックが鳴り終わったあとも、余韻が消えるまで鳴る。そのあとは、仕事をしない。
#[test]
fn a_return_rings_out_after_its_sources_stop_and_then_costs_nothing() {
    for late in [false, true] {
        let mut playing = ringing();
        if late {
            // 遅れのないほうの道には、線に音が残る。
            playing = edited(&playing, &delay(2, 2));
        }
        let stopped = edited(&playing, &[Command::TransportStop]);
        let mut engine = Engine::new(RATE);
        play(&mut engine, &playing, 12_000);
        let heard = play(&mut engine, &stopped, RATE as usize * 4);
        let last = heard.iter().rposition(|x| *x != 0.0).expect("a tail") / 2;
        assert!(last > 12_000, "余韻が {last} フレームで切れました");
        assert!(last < RATE as usize * 3, "余韻が {last} フレームも続きます");
        assert!(heard[last * 2].abs() < 1e-6, "聞こえるうちに切れました");
        play(&mut engine, &stopped, 512);
        let work = engine.work();
        assert_eq!((work.mixed_frames, work.sent_frames), (0, 0));
    }
}

/// 無音のクリップが鳴り続けていても、落ち着いたリターンとグループは通さない。
#[test]
fn a_bus_fed_with_silence_costs_nothing_once_it_is_at_rest() {
    let session = edited(
        &ringing(),
        &[
            Command::GroupAdd { name: name() },
            output(1, 3),
            Command::NotesClear {
                track: 1.into(),
                scene: 1.into(),
            },
        ],
    );
    let session = edited(&session, &delay(3, 1));
    let mut engine = Engine::new(RATE);
    let heard = play(&mut engine, &session, 4_096);
    assert_eq!(peak(&heard), 0.0);
    let work = engine.work();
    assert_eq!((work.mixed_frames, work.sent_frames), (0, 0));
}

/// リターンやグループを消すと、その場で音がなくなり、Undo で戻しても、前の余韻は出てこない。
/// 消したことがエンジンに届かず (コールバックのあいだに消して戻した)、戻したあとの計画だけが届いても、同じ。
#[test]
fn a_deleted_return_or_group_leaves_nothing_even_after_undo() {
    let quiet = |session: &Session| {
        let stop = [Command::TransportStop];
        edited(session, &stop)
    };
    let group = edited(
        &band(1),
        &[
            Command::GroupAdd { name: name() },
            output(1, 2),
            insert(2, 1, DeviceKind::Filter),
            set(2, 1, ParamId::Filter, Filter::Lowpass),
            set(2, 1, ParamId::CutoffHz, 110.0),
            set(2, 1, ParamId::Resonance, 1.0),
        ],
    );
    for (what, playing) in [("return", ringing()), ("group", group)] {
        for seen in [true, false] {
            let mut session = edited(&playing, &delay(2, 1));
            let mut engine = Engine::new(RATE);
            // 2 度: 前に消したときの記録が残っていても、また効く。
            for round in 1..=2 {
                session = edited(&session, &[Command::SceneLaunch { scene: 1.into() }]);
                play(&mut engine, &session, 12_000);
                let stopped = quiet(&session);
                assert!(peak(&play(&mut engine, &stopped, 2_000)[2_000..]) > 0.01);
                let gone = edited(&stopped, &[Command::TrackRemove { track: 2.into() }]);
                if seen {
                    assert_eq!(peak(&play(&mut engine, &gone, 500)), 0.0, "{what}");
                }
                session = edited(&gone, &[Command::Undo]);
                let heard = play(&mut engine, &session, 4_000);
                assert_eq!(peak(&heard), 0.0, "{what}: undo {round} (seen: {seen})");
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// 消した帯は、どの役割でも (トラック、グループ、リターン)、何も残さない: 発音も、デバイスの状態も、遅れの線も、メーターも。
    /// 消したことがエンジンに届かず、すべて戻したあとの計画だけが届いても、出る音はちょうど 0 で、鳴らし直した音は、1 度も
    /// 鳴らしていないエンジンと 1 ビットも違わない。
    #[test]
    fn deleted_strips_of_every_role_leave_nothing_even_if_the_engine_never_saw_them_go(
        edits in prop::collection::vec(prop_oneof![2 => wiring(), 1 => colouring_of((1..=STRIPS).map(HostRef::from).collect())], 0..20),
        heard in 1usize..4_000,
        stopped in prop::option::of(1usize..400),
        seen in any::<bool>(),
    ) {
        let mut session = wired(&desk(), &edits);
        let mut engine = Engine::new(RATE);
        play(&mut engine, &session, heard);
        if let Some(tail) = stopped {
            session = edited(&session, &[Command::TransportStop]);
            play(&mut engine, &session, tail);
        }
        let mut removed = 0;
        while !session.project().tracks.is_empty() {
            session = edited(&session, &[Command::TrackRemove { track: 1.into() }]);
            removed += 1;
        }
        if seen {
            play(&mut engine, &session, 0);
        }
        session = edited(&session, &vec![Command::Undo; removed]);
        prop_assert_eq!(peak(&play(&mut engine, &session, 700)), 0.0);
        for (id, level, over) in levels(&engine) {
            prop_assert_eq!((level, over), ([0.0; 2], 0), "メーター {}", id);
        }
        let again = edited(&session, &[
            Command::TransportStop,
            Command::TransportSeek { position: SongPosition::Beats(0.0) },
            Command::SceneLaunch { scene: 1.into() },
        ]);
        let heard = play(&mut engine, &again, 1_500);
        prop_assert!(bits(&heard) == bits(&play(&mut Engine::new(RATE), &again, 1_500)));
    }
}

/// 線からどこまで読んでよいかは、鳴らしてきた道だけで決まる: 中身が同じ計画がもう 1 度届いても、そのあとに足した
/// センドが開くフレームは変わらない (要らなくなった線が、まだ残っているかどうかを見ない)。
#[test]
fn a_new_path_opens_on_the_same_frame_whether_or_not_an_equal_plan_arrived_before() {
    let plain = edited(&band(2), &[Command::ReturnAdd { name: name() }]);
    let late = edited(&plain, &delay(2, 2));
    let sent = edited(&late, &[send(1, 3, 0.0), send(2, 3, 0.0)]);
    let sound = |between: &[usize]| {
        let mut engine = Engine::new(RATE);
        play(&mut engine, &late, 4_000);
        for frames in between {
            play(&mut engine, &plain, *frames);
        }
        play(&mut engine, &sent, 2_000)
    };
    let whole = sound(&[800]);
    for again in [1, 100, 300, 400, 799] {
        let apart = sound(&[again, 800 - again]);
        assert!(bits(&apart) == bits(&whole), "{again}");
    }
}

/// 足したばかりで、まだ開いていない (線に音が溜まるのを待っている) センドの、遅れを変えても、外して付け直しても、溜まっていない
/// ところを読んで開くことはない: 音は飛ばず、開くフレームは、同じ計画がもう 1 度届いていたかどうかによらない。
#[test]
fn a_path_still_waiting_to_open_waits_for_its_new_delay() {
    let plain = edited(&band(2), &[Command::ReturnAdd { name: name() }]);
    let slower = |session: &Session| edited(session, &vec![delay(2, 2); 3].concat());
    let once_slower = slower(&plain);
    let sends = [send(1, 3, 0.0), pre(1, 3, true), send(2, 3, 0.0)];
    let sent = edited(&once_slower, &sends);
    let unsent = Command::SendRemove {
        track: 1.into(),
        to: 3.into(),
    };
    let unsent = edited(&sent, &[unsent]);
    let steady = step(&once(&sent, 20_000)[4_000..]);
    let deeper = slower(&sent);
    for (what, edits) in [
        ("deeper", vec![(&sent, 1), (&deeper, 1_000)]),
        ("shallower", vec![(&deeper, 1), (&sent, 1_000)]),
        ("again", vec![(&sent, 1), (&unsent, 1), (&sent, 1_000)]),
    ] {
        let sound = |before: &[(&Session, usize)]| {
            let mut engine = Engine::new(RATE);
            for (session, frames) in before {
                play(&mut engine, session, *frames);
            }
            let heard = edits
                .iter()
                .map(|(next, frames)| play(&mut engine, next, *frames));
            heard.collect::<Vec<_>>().concat()
        };
        let largest = step(&sound(&[(&plain, 6_000)]));
        assert!(
            largest < steady * 1.5,
            "{what}: 差が {largest} (ふだんは {steady})"
        );
        // 遅れがあったあとの線は、同じ計画がもう 1 度届くまで残る。残っていても、溜まっているとは数えない。
        let whole = sound(&[(&once_slower, 4_000), (&plain, 800)]);
        let apart = sound(&[(&once_slower, 4_000), (&plain, 400), (&plain, 400)]);
        assert!(bits(&apart) == bits(&whole), "{what}");
        // 足したセンドだけを聞くと (トラックはミュートしても、前から送る)、はじめから最後の計画だったのと同じ。
        let alone = |edits: &[(&Session, usize)]| {
            let mut engine = Engine::new(RATE);
            let mutes = [1, 2].map(|track| Command::TrackSetMute {
                track: track.into(),
                muted: true,
            });
            let edits = [&[(&plain, 6_000)], edits].concat();
            let heard = edits
                .iter()
                .map(|(session, frames)| play(&mut engine, &edited(session, &mutes), *frames));
            heard.collect::<Vec<_>>().concat()
        };
        let frames = edits.iter().map(|(_, frames)| frames).sum();
        let last = edits.last().expect("an edit").0;
        let (heard, direct) = (alone(&edits), alone(&[(last, frames)]));
        assert!(peak(&heard[12_000..]) > 0.01);
        assert!(bits(&heard) == bits(&direct), "{what}");
    }
}

/// 遅れの出し入れとセンドだけを、少ない相手のあいだで行き来する。
fn shuttling() -> impl Strategy<Value = Vec<Command>> {
    prop_oneof![
        3 => (1..=VOICES, 1usize..=3).prop_map(|(t, n)| vec![delay(t, 2).to_vec(); n].concat()),
        4 => (1..=VOICES).prop_map(|t| vec![remove(t, 2)]),
        4 => (1..=VOICES, 0usize..2).prop_map(|(t, n)| vec![send(t, VOICES + 2 + 2 * n, 0.0)]),
        3 => (1..=VOICES, 0usize..2).prop_map(|(t, n)| vec![Command::SendRemove {
            track: t.into(), to: (VOICES + 2 + 2 * n).into(),
        }]),
        2 => (1..=VOICES, 0usize..2).prop_map(|(t, n)| vec![output(t, (n == 0).then_some(VOICES + 1))]),
        2 => Just(vec![Command::Undo]),
        1 => Just(vec![Command::TransportStop]),
        2 => Just(vec![Command::TransportStart]),
        1 => any::<bool>().prop_map(|enabled| vec![Command::MetronomeSetEnabled { enabled }]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// 遅れが伸び縮みし続けるあいだに道を足しても、ブロックの切り方と、同じ計画の再送によらない。短い余韻でも。
    #[test]
    fn delays_that_come_and_go_sound_the_same_however_the_blocks_are_cut(
        steps in prop::collection::vec(
            (prop::collection::vec(shuttling(), 1..5), 1usize..900), 2..16,
        ),
        cuts in prop::collection::vec(1usize..500, 1..8),
        limit in 0u32..600,
    ) {
        let bound = TailBound { limit, fade: 100 };
        let mut whole = Engine::new(RATE).with_tail(bound);
        let mut cut = Engine::new(RATE).with_tail(bound);
        let mut session = edited(&desk(), &[
            insert(VOICES + 2, 1, DeviceKind::Filter),
            set(VOICES + 2, 1, ParamId::Filter, Filter::Lowpass),
            set(VOICES + 2, 1, ParamId::Resonance, 1.0),
        ]);
        let mut sizes = cuts.iter().cycle();
        for (commands, frames) in &steps {
            for command in commands.iter().flatten() {
                let _ = session.dispatch(command);
            }
            let expected = play(&mut whole, &session, *frames);
            let mut heard = Vec::new();
            while heard.len() < frames * 2 {
                let size = sizes.next().expect("cycle").min(&(frames - heard.len() / 2)).to_owned();
                heard.extend(play(&mut cut, &session, size));
            }
            prop_assert!(bits(&heard) == bits(&expected), "{:?}", commands);
            prop_assert_eq!(levels(&cut), levels(&whole));
        }
    }
}

/// 止めるのと同時に、そろえる長さも短くなると、線に残った音は、短い長さへつなぎ終えたフレームで尽きる。送り先の余韻は、
/// ブロックをどう切っても、そのフレームから始まる。
#[test]
fn a_stop_meeting_a_shorter_compensation_ends_the_input_on_one_exact_frame() {
    let dry = (0..4).map(|_| remove(1, 2)).collect::<Vec<_>>();
    let mut commands = vec![Command::TrackAdd { name: name() }];
    commands.extend((0..4).map(|_| remove(3, 2)));
    commands.extend((0..10).map(|_| insert(3, 2, DeviceKind::Saturator)));
    let playing = edited(&edited(&ringing(), &dry), &commands);
    assert_eq!(plan(&playing).latency_frames(), 380);
    let stopped = edited(
        &playing,
        &[
            Command::TransportStop,
            Command::TrackRemove { track: 3.into() },
        ],
    );
    let bounds = [
        None,
        Some(TailBound {
            limit: 500,
            fade: 240,
        }),
    ];
    for (bound, frames) in bounds.into_iter().zip([60_000, 4_000]) {
        let sound = |first: usize| {
            let mut engine = Engine::new(RATE);
            if let Some(bound) = bound {
                engine = engine.with_tail(bound);
            }
            play(&mut engine, &playing, 12_000);
            let mut out = play(&mut engine, &stopped, first);
            out.extend(play(&mut engine, &stopped, frames - first));
            out
        };
        let whole = sound(1_024);
        assert!(peak(&whole[1_000..]) > 0.01);
        for first in [1, 239, 240, 241, 380, 500] {
            assert!(bits(&sound(first)) == bits(&whole), "{bound:?}: {first}");
        }
    }
}

/// そろえる長さが伸びて線を取り替えても、待っているあいだは、前の長さのまま 1 フレームも欠けずに続く。
#[test]
fn a_line_that_grows_keeps_every_frame_it_is_still_reading() {
    let once_late = edited(&band(2), &delay(2, 2));
    let twice_late = edited(&once_late, &delay(2, 2));
    let muted = Command::TrackSetMute {
        track: 2.into(),
        muted: true,
    };
    let mute = |session: &Session| edited(session, std::slice::from_ref(&muted));
    let (first, then) = (mute(&once_late), mute(&twice_late));
    let run = |next: &Session| {
        let mut engine = Engine::new(RATE);
        play(&mut engine, &first, 6_000);
        play(&mut engine, next, LATE)
    };
    let kept = run(&first);
    assert!(peak(&kept) > 0.001);
    assert_eq!(bits(&run(&then)), bits(&kept));
}

/// 前から送るセンドも、リターンで合流するほかの道と同じだけ遅れる。
#[test]
fn a_pre_fader_send_waits_for_the_other_paths_into_the_return() {
    let source = once(&band(1), 2_000);
    let session = edited(
        &band(1),
        &[
            &[
                Command::TrackAdd { name: name() },
                Command::ReturnAdd { name: name() },
                send(1, 3, 0.0),
                pre(1, 3, true),
                send(2, 3, 0.0),
                Command::TrackSetMute {
                    track: 1.into(),
                    muted: true,
                },
            ][..],
            &delay(2, 2),
        ]
        .concat(),
    );
    let heard = once(&session, 2_000);
    assert_eq!(peak(&heard[..LATE * 2]), 0.0);
    assert_close(&heard, &shifted(&source, LATE), 1e-6, "pre");
}

/// 遅れのないプロジェクトは、線を持たず、メンバーを集めるだけのグループは音を変えない。
#[test]
fn a_neutral_group_does_not_change_the_sound() {
    let plain = band(2);
    let grouped = edited(
        &plain,
        &[
            Command::GroupAdd { name: name() },
            output(1, 3),
            output(2, 3),
        ],
    );
    assert_eq!(plan(&grouped).latency_frames(), 0);
    assert_close(
        &once(&grouped, 9_000),
        &once(&plain, 9_000),
        1e-6,
        "grouped",
    );
}

/// メーターは、リターンにもグループにもあり、ストリップのあとで測る。0 dB を超えた数も、ストリップごと。
#[test]
fn a_bus_has_its_own_meter_after_its_strip() {
    let session = edited(
        &band(1),
        &[
            Command::GroupAdd { name: name() },
            output(1, 2),
            insert(2, 1, DeviceKind::Gain),
            set(2, 1, ParamId::GainDb, 24.0),
            insert(2, 1, DeviceKind::Gain),
            set(2, 1, ParamId::GainDb, 24.0),
            mix(2, MixParam::VolumeDb, -6.0),
        ],
    );
    let mut engine = Engine::new(RATE);
    let loud = play(&mut engine, &session, 4_000);
    let of = |engine: &Engine, track: usize| {
        let id = session.project().tracks[track - 1].id.get();
        let mut all = levels(engine).into_iter();
        all.find(|(own, ..)| *own == id).expect("a meter")
    };
    let (_, bus, over) = of(&engine, 2);
    assert_eq!(bus[0], peak(&loud));
    assert_eq!(over, loud.iter().filter(|x| x.abs() > 1.0).count() as u64);
    assert!(over > 0);
    let (_, voice, none) = of(&engine, 1);
    assert!(voice[0] < bus[0] / 100.0 && none == 0);
}

/// メトロノームは、曲の音と同じだけ遅れ、鳴っている途中で遅れが変わっても、飛ばない。
#[test]
fn the_click_moves_with_the_song_without_a_step() {
    let click = [
        Command::MetronomeSetEnabled { enabled: true },
        Command::ClipClear {
            track: 1.into(),
            scene: 1.into(),
        },
        Command::TransportStart,
    ];
    let plain = edited(&band(1), &click);
    let late = edited(&plain, &[delay(1, 2), delay(1, 2)].concat());
    let reference = once(&plain, 30_000);
    assert!(peak(&reference) > 0.01);
    assert_close(
        &once(&late, 30_000),
        &shifted(&reference, 2 * LATE),
        1e-6,
        "click",
    );
    // 2 つめの拍 (24,000) が鳴っている途中で替える。
    let steady = step(&reference);
    for at in [24_010, 24_400, 25_000] {
        let mut engine = Engine::new(RATE);
        play(&mut engine, &plain, at);
        let mut heard = play(&mut engine, &late, 150);
        heard.extend(play(&mut engine, &plain, 1_500));
        assert!(step(&heard) < steady * 1.6, "{at}: {}", step(&heard));
    }
}

/// 拍の音が鳴り終わるころに遅れが変わっても、次の拍は、ブロックをどう切っても、同じ計画がもう 1 度届いても、同じ音。
/// つなぎ替えが無音の中で進んでいても、メトロノームをいったん切っても。
#[test]
fn the_click_after_a_latency_change_does_not_depend_on_blocks_or_resends() {
    let click = edited(
        &band(1),
        &[
            Command::MetronomeSetEnabled { enabled: true },
            Command::ClipClear {
                track: 1.into(),
                scene: 1.into(),
            },
            // 拍は 1,946 フレームごと。拍の音は 1,440 フレームなので、線を通るあいだに次の拍が来る。
            Command::TempoSet { bpm: 740.0 },
            Command::TimeSignatureSet {
                numerator: 4,
                denominator: 8,
            },
            Command::TransportStart,
        ],
    );
    let late = edited(&click, &vec![delay(1, 2); 10].concat());
    let off = edited(&late, &[Command::MetronomeSetEnabled { enabled: false }]);
    for at in (1_000..1_600).step_by(20) {
        for pause in [None, Some(20), Some(400)] {
            let sound = |sizes: &[usize]| {
                let mut engine = Engine::new(RATE);
                let mut out = play(&mut engine, &click, at);
                let mut hear = |session: &Session, frames: usize| {
                    let mut left = frames;
                    for size in sizes.iter().cycle() {
                        let size = left.min(*size);
                        out.extend(play(&mut engine, session, size));
                        left -= size;
                        if left == 0 {
                            break;
                        }
                    }
                };
                hear(&late, 300);
                if let Some(frames) = pause {
                    hear(&off, frames);
                }
                hear(&late, 5_000);
                out
            };
            let whole = sound(&[usize::MAX]);
            assert!(peak(&whole[at * 2..]) > 0.01);
            for sizes in [&[64][..], &[7, 300]] {
                assert!(
                    bits(&sound(sizes)) == bits(&whole),
                    "{at} {pause:?} {sizes:?}"
                );
            }
        }
    }
}

/// 書き出しは、遅れをそろえたぶんの無音を頭に入れず、その長さだけ終わりを切ることもない: 遅れのないものを書き出したのと、
/// 同じフレームに同じ音があり、長さも、音量の要約も、頼んだ長さちょうどのもの。メトロノームも同じ。
#[test]
fn an_export_starts_on_the_first_beat_and_holds_exactly_the_length_asked_for() {
    const FRAMES: usize = 24_000;
    let plain = edited(&band(2), &[Command::MetronomeSetEnabled { enabled: true }]);
    let late = edited(&plain, &vec![delay(1, 2); 10].concat());
    assert_eq!(plan(&late).latency_frames(), 380);
    let export = |session: &Session, click: bool| {
        let mut out = Vec::new();
        let stats = render_blocks(
            session.project(),
            session.runtime(),
            RATE,
            FRAMES,
            Export {
                click,
                ..Export::PLAIN
            },
            |block| {
                out.extend_from_slice(block);
                Ok::<_, std::convert::Infallible>(())
            },
        )
        .expect("export");
        assert_eq!(stats.frames, FRAMES);
        assert_eq!(stats, analyze(&out, RATE));
        out
    };
    for click in [false, true] {
        let (expected, heard) = (export(&plain, click), export(&late, click));
        assert!(peak(&expected[..200]) > 0.0 && peak(&expected[FRAMES * 2 - 200..]) > 0.0);
        assert_close(&heard, &expected, 1e-6, "export");
        if !click {
            let whole = render_offline(late.project(), late.runtime(), RATE, FRAMES);
            assert_eq!(bits(&whole), bits(&heard));
        }
    }
}

/// 別のレートの計画が挟まったら (音は出ない)、前の拍の音は、遅らせている線の中にも残らない。
#[test]
fn a_click_waiting_in_its_line_is_gone_after_a_plan_for_another_rate() {
    let session = edited(
        &band(1),
        &[
            &[
                Command::MetronomeSetEnabled { enabled: true },
                Command::ClipClear {
                    track: 1.into(),
                    scene: 1.into(),
                },
                Command::TransportStart,
            ][..],
            &vec![delay(1, 2); 10].concat(),
        ]
        .concat(),
    );
    let mut engine = Engine::new(RATE);
    assert!(peak(&play(&mut engine, &session, 1_500)) > 0.01);
    let other = RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        44_100,
    );
    let mut out = vec![0.0; 10_000];
    engine.render(&other, &mut out);
    assert_eq!(peak(&out), 0.0);
    assert_eq!(peak(&play(&mut engine, &session, 5_000)), 0.0);
}

/// チェーンの中でデバイスを動かしても、音は飛ばない: 前の並びの音と新しい並びの音を、5 ms かけてつなぐ。動かしている途中で
/// また動かしても、戻しても。つなぎ終われば、はじめからその並びだったのと同じ音。
#[test]
fn moving_a_device_while_sounding_does_not_step() {
    let shift = |track: usize, device: usize, position: usize| Command::DeviceMove {
        track: track.into(),
        device: device.into(),
        position,
        chain: None,
    };
    // 声: 音源・歪み・クラッシャー・フィルター・音量 (-9 dB)・遅れるだけのもの。グループ: 遅れ・+12 dB。
    let base = edited(
        &band(1),
        &[
            &delay(1, 6)[..],
            &[Command::GroupAdd { name: name() }, output(1, 2)],
            &delay(2, 1),
            &[
                insert(2, 2, DeviceKind::Gain),
                set(2, 2, ParamId::GainDb, 12.0),
            ],
        ]
        .concat(),
    );
    let shifts: [(&str, Vec<Command>); 4] = [
        ("late before the gain", vec![shift(1, 6, 5)]),
        ("filter behind the late one", vec![shift(1, 4, 6)]),
        ("group", vec![shift(2, 1, 2)]),
        ("two at once", vec![shift(1, 6, 2), shift(1, 5, 3)]),
    ];
    // 長い履歴を持つデバイスは、動かす前の並びと同じ置き場を使い続ける。フィルターより前に動かして戻すことはしない: そのあいだに
    // 覚えた鋸波の角が、フィルターを通らずに繰り返される (そういう音で、飛びではない)。
    let echoing = edited(
        &base,
        &[
            insert(1, 5, DeviceKind::Delay),
            set(1, 5, ParamId::DelaySync, DelaySync::Free),
            set(1, 5, ParamId::DelayTimeMs, 2.0),
            set(1, 5, ParamId::DelayFeedback, 0.3),
            insert(1, 6, DeviceKind::Reverb),
            set(1, 6, ParamId::ReverbDecayS, 0.1),
        ],
    );
    let echoes: [(&str, Vec<Command>); 3] = [
        ("delay over the gain", vec![shift(1, 5, 7)]),
        ("reverb over the late one", vec![shift(1, 6, 8)]),
        ("delay over the reverb", vec![shift(1, 5, 6)]),
    ];
    let shifts = shifts
        .into_iter()
        .map(|(what, commands)| (&base, what, commands));
    let echoes = echoes
        .into_iter()
        .map(|(what, commands)| (&echoing, what, commands));
    for (base, what, commands) in shifts.chain(echoes) {
        // やまびこと響きは、動かす前の音が消えきるまで違う。
        let end = if base == &echoing { 20_000 } else { 2_000 };
        let moved = edited(base, &commands);
        let steady = [base, &moved].map(|session| step(&once(session, 20_000)[4_000..]));
        let steady = steady[0].max(steady[1]);
        for blocks in [
            vec![(&moved, end)],
            vec![(&moved, 100), (base, 60), (&moved, end)],
        ] {
            for at in [6_000, 6_111, 6_257, 6_390, 6_500, 6_640] {
                let mut engine = Engine::new(RATE);
                let mut heard = play(&mut engine, base, at);
                for (session, frames) in &blocks {
                    heard.extend(play(&mut engine, session, *frames));
                }
                let largest = step(&heard[(at - 10) * 2..]);
                assert!(
                    largest < steady * 1.5,
                    "{what} ({at}): 差が {largest} (ふだんは {steady})"
                );
                let whole = once(&moved, heard.len() / 2);
                let end = heard.len() - 1_000;
                assert_close(&heard[end..], &whole[end..], 1e-5, what);
            }
        }
    }
}

/// 並べ替えのつなぎは、鳴っているあいだのもの: つなぐ途中で消したものにも、無音の中で並べ替えたものにも、前の並びは残らない。
#[test]
fn an_order_left_behind_is_not_heard_later() {
    let to_the_end = Command::DeviceMove {
        track: 1.into(),
        device: 2.into(),
        position: 5,
        chain: None,
    };
    let moved = |session: &Session| edited(session, std::slice::from_ref(&to_the_end));

    // どこにあるかで音が変わるように、よく歪ませる。
    let driven = edited(&band(1), &[set(1, 2, ParamId::DriveDb, 24.0)]);

    // つなぐ途中で、次のコールバックまでに、消して、戻して、鳴らし直す。
    let playing = driven.clone();
    let shifted = moved(&playing);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &playing, 6_000);
    play(&mut engine, &shifted, 100);
    let again = edited(
        &shifted,
        &[
            Command::TrackRemove { track: 1.into() },
            Command::Undo,
            Command::TransportStop,
            Command::TransportSeek {
                position: SongPosition::Beats(0.0),
            },
            Command::SceneLaunch { scene: 1.into() },
        ],
    );
    let heard = play(&mut engine, &again, 2_000);
    assert_eq!(
        bits(&heard),
        bits(&play(&mut Engine::new(RATE), &again, 2_000))
    );

    // ノートの始まる前に並べ替える。
    let track = 1.into();
    let waiting = edited(
        &driven,
        &[
            Command::NotesClear {
                track,
                scene: 1.into(),
            },
            Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: 45,
                start: 1.0,
                length: 1.0,
                velocity: 110,
            },
        ],
    );
    let shifted = moved(&waiting);
    let mut engine = Engine::new(RATE);
    let mut heard = play(&mut engine, &waiting, 3_000);
    for _ in 0..270 {
        // ノートの手前だけが短く残る切り方 (無音のブロックは、チェーンを通さない)。
        heard.extend(play(&mut engine, &shifted, 100));
    }
    assert!(peak(&heard) > 0.01);
    assert_eq!(bits(&heard), bits(&once(&shifted, 30_000)));
}

/// 上限いっぱいのトラック数で、どれも同じグループとリターンに集まる。
#[test]
fn a_full_house_of_strips_meets_in_one_group_and_one_return() {
    let mut commands = vec![
        Command::GroupAdd { name: name() },
        Command::ReturnAdd { name: name() },
    ];
    let voices = 4;
    let extra = MAX_TRACKS - voices - 2;
    commands.extend((0..extra).map(|_| Command::TrackAdd { name: name() }));
    for strip in (1..=MAX_TRACKS).filter(|strip| ![voices + 1, voices + 2].contains(strip)) {
        commands.push(output(strip, voices + 1));
        commands.push(send(strip, voices + 2, -6.0));
    }
    let session = edited(&band(voices), &commands);
    let (expected, _) = expected(session.project(), &alone(voices, 2_000));
    assert_close(&once(&session, 2_000), &expected, 1e-5, "full");
}
