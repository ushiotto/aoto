//! ラック (並列の道) のあるプロジェクトを、まるごと鳴らす。
//!
//! プロジェクトには、まだラックがない (#40)。だから、いつかプロジェクトが渡すのと同じ表 ([`RackInput`]) を、ここで作って計画に渡す。
//! 正しい音は、ラックのない計画から作る: 何も加工しない道に分けて足したものは、もとの音を、いちばん遅い道のぶん遅らせたもの。
//! 値を動かす線と LFO も音と一緒に遅れるので、動いている値があっても、ずらせば重なる。

use aoto_core::{
    Command, Device, DeviceKind, Generation, Host, HostRef, LaunchQuantize, LfoRate, LfoShape,
    ParamId, Session,
};
use aoto_pcm::Samples;
use assert_no_alloc::assert_no_alloc;

use crate::chain::{effects_of, LaneInput, LayoutPlan, Layouts, RackInput};
use crate::exchange::{exchange, Capacity};
use crate::plan::{Planner, RenderPlan};
use crate::Engine;

const SR: u32 = 48_000;
/// リミッターとサチュレーターの遅れ。
const LIMITER: usize = 72;
const SATURATOR: usize = 38;
const FRAMES: usize = 12_000;
/// 音量を半分にする dB。
const HALF: f32 = -6.020_6;

/// トラックは、a (グループに入り、リターンにも送る)、b (マスターへ)、リターン、グループの順。
const A: Host<usize> = Host::Track(0);
const B: Host<usize> = Host::Track(1);
const RETURN: Host<usize> = Host::Track(2);
const GROUP: Host<usize> = Host::Track(3);
const HOSTS: [Host<usize>; 5] = [A, B, RETURN, GROUP, Host::Master];

/// 並列の道 1 本: デバイスの数、dB、ミュート。
type LaneShape = (usize, f32, bool);
/// ラック 1 つ: 持ち主、はじめのエフェクトの位置 (0 始まり)、道。
type RackShape<'a> = (Host<usize>, usize, &'a [LaneShape]);
/// 鍵の試しのチェーン: 持ち主、並ぶリミッターの数、そのうしろのコンプレッサーの鍵。
type KeyShape = (Host<usize>, usize, Option<Host<usize>>);

fn run(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

fn number(host: Host<usize>) -> HostRef {
    match host {
        Host::Track(at) => (at + 1).into(),
        Host::Master => Host::Master,
    }
}

fn devices(session: &Session, host: Host<usize>) -> &[Device] {
    match host {
        Host::Track(at) => &session.project().tracks[at].devices,
        Host::Master => &session.project().master.devices,
    }
}

/// `host` の `at` 番め (0 始まり) のエフェクトの、チェーンでの番号 (1 始まり)。
fn position(host: Host<usize>, at: usize) -> usize {
    // a と b には音源がある。
    at + if host == A || host == B { 2 } else { 1 }
}

fn insert(host: Host<usize>, at: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: number(host),
        position: position(host, at),
        kind,
    }
}

fn set(host: Host<usize>, at: usize, param: ParamId, value: f32) -> Command {
    Command::DeviceSetParam {
        track: number(host),
        device: position(host, at).into(),
        param,
        value: value.into(),
    }
}

fn key(host: Host<usize>, at: usize, source: Host<usize>) -> Command {
    let source = source.track().expect("a track");
    Command::DeviceSetKey {
        track: number(host),
        device: position(host, at).into(),
        source: Some((source + 1).into()),
    }
}

/// 遅れるだけのデバイス。
fn idle(host: Host<usize>, at: usize, kind: DeviceKind) -> [Command; 2] {
    let bypass = Command::DeviceSetBypass {
        track: number(host),
        device: position(host, at).into(),
        bypassed: true,
    };
    [insert(host, at, kind), bypass]
}

/// どのチェーンにもゲインが 1 つ。a のゲイン・音量・センドは、線と LFO が動かす。
fn stage() -> Session {
    let name = || "x".to_owned();
    let mut steps = vec![
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        Command::SceneAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::ReturnAdd { name: name() },
        Command::GroupAdd { name: name() },
        Command::TrackSetOutput {
            track: 1.into(),
            group: Some(4.into()),
        },
        Command::SendSet {
            track: 1.into(),
            to: 3.into(),
            level_db: -6.0,
        },
    ];
    for (track, pitch) in [(1usize, 45), (2, 52)] {
        let own = track.into();
        steps.extend((0..4).map(|_| Command::DeviceRemove {
            track: track.into(),
            device: 2.into(),
        }));
        steps.push(Command::ClipSet {
            track: own,
            scene: 1.into(),
            name: name(),
        });
        for start in [0.0, 0.1, 0.23, 0.37] {
            steps.push(Command::NoteAdd {
                track: own,
                scene: 1.into(),
                pitch,
                start,
                length: 0.08,
                velocity: 90,
            });
        }
    }
    steps.extend(HOSTS.map(|host| insert(host, 0, DeviceKind::Gain)));
    let session = run(&Session::default(), &steps);
    let gain = devices(&session, A)[1].id;
    let gain = format!("device_param/{gain}/gain_db");
    let send = "send_level/3".to_owned();
    let mut steps = Vec::new();
    for (target, points) in [
        (gain.as_str(), "0:-6:hold 0.05:0 0.2:-20 0.31:-3:hold"),
        ("track_mix/volume_db", "0:0 0.15:-12 0.3:0"),
        (send.as_str(), "0:-3:hold 0.12:-18:hold 0.3:0"),
    ] {
        steps.push(Command::EnvelopeSet {
            track: 1.into(),
            scene: 1.into(),
            target: target.parse().expect("a target"),
            points: points
                .split_whitespace()
                .map(|point| point.parse().expect("a point"))
                .collect(),
        });
    }
    steps.extend([
        Command::LfoAdd {
            track: 1.into(),
            shape: LfoShape::Sine,
            rate: LfoRate::Hz(19.0),
        },
        Command::LfoSetDepth {
            track: 1.into(),
            lfo: 1.into(),
            target: gain.parse().expect("a target"),
            depth: 0.1,
        },
        Command::SceneLaunch { scene: 1.into() },
    ]);
    run(&session, &steps)
}

fn table(session: &Session, racks: &[RackShape<'_>], host: Host<usize>) -> LayoutPlan {
    let effects: Vec<_> = effects_of(devices(session, host)).collect();
    let own = racks.iter().filter(|(own, ..)| *own == host);
    let own: Vec<RackInput> = own
        .map(|(_, at, lanes)| {
            let mut left = effects[*at..].iter();
            let lanes = lanes.iter().map(|(count, gain_db, muted)| LaneInput {
                devices: left.by_ref().take(*count).map(|own| own.id).collect(),
                gain_db: *gain_db,
                muted: *muted,
            });
            RackInput {
                lanes: lanes.collect(),
            }
        })
        .collect();
    LayoutPlan::of(devices(session, host), &own)
}

fn layouts(session: &Session, racks: &[RackShape<'_>]) -> Layouts {
    let tracks = 0..session.project().tracks.len();
    Layouts {
        tracks: tracks
            .map(|at| table(session, racks, Host::Track(at)))
            .collect(),
        master: table(session, racks, Host::Master),
    }
}

fn plan(session: &Session, racks: &[RackShape<'_>]) -> RenderPlan {
    let layouts = layouts(session, racks);
    RenderPlan::laid_out(session.project(), session.runtime(), &layouts, SR)
}

/// `plan` は、まだ鳴らしていないもの: 置き場は 1 度しか受け取れない。写しは置き場を作り直すので、ここでは写さない。
fn sound(plan: &RenderPlan, frames: usize) -> Vec<f32> {
    let mut engine = Engine::new(SR);
    let mut sound = vec![0.0; 2 * frames];
    for block in sound.chunks_mut(2 * 160) {
        engine.render(plan, block);
    }
    assert!(sound.iter().any(|x| x.abs() > 0.01), "鳴っていません");
    sound
}

fn bits(sound: &[f32]) -> Vec<u32> {
    sound.iter().map(|x| x.to_bits()).collect()
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
    let pairs = a.iter().zip(b);
    pairs.fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

/// `devices` の、鍵のないエフェクトを、でたらめに分けたラック。空の道も、ミュートした道も、ラックの外のデバイスもある。
pub(crate) fn scattered(devices: &[Device], mut seed: u64) -> Vec<RackInput> {
    let mut dice = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        seed >> 33
    };
    let lane = |own: Vec<_>, gain: u64| LaneInput {
        devices: own,
        gain_db: -(gain as f32),
        muted: gain == 0,
    };
    let mut racks: Vec<RackInput> = Vec::new();
    let mut open = false;
    for device in effects_of(devices) {
        let (thrown, gain) = (dice() % 8, dice() % 6);
        if device.settings.key().is_some() || thrown == 0 {
            open = false;
            continue;
        }
        if !open || thrown == 1 {
            racks.push(RackInput { lanes: Vec::new() });
        }
        let begins = !open || thrown <= 4;
        open = true;
        let lanes = &mut racks.last_mut().expect("a rack").lanes;
        if thrown == 2 {
            lanes.push(lane(Vec::new(), gain));
        }
        if begins {
            lanes.push(lane(Vec::new(), gain));
        }
        lanes.last_mut().expect("a lane").devices.push(device.id);
    }
    racks
}

/// 道が 1 本で 0 dB のラックは、ラックがないのと、着く時刻も音も 1 ビットも違わない。
#[test]
fn a_rack_of_one_lane_at_unity_is_no_rack_wherever_it_is() {
    let mut steps = Vec::new();
    for host in HOSTS {
        steps.extend([
            insert(host, 1, DeviceKind::Saturator),
            set(host, 1, ParamId::SatDriveDb, 9.0),
            insert(host, 2, DeviceKind::Eq),
            set(host, 2, ParamId::EqBell1Db, 6.0),
            insert(host, 3, DeviceKind::Limiter),
            set(host, 3, ParamId::LimCeilingDb, -9.0),
        ]);
    }
    let session = run(&stage(), &steps);
    let serial = plan(&session, &[]);
    let wanted = bits(&sound(&serial, FRAMES));
    let lane: &[LaneShape] = &[(3, 0.0, false)];
    let each = HOSTS.map(|host| vec![(host, 1, lane)]);
    let all = HOSTS.map(|host| (host, 0, lane)).to_vec();
    for racks in each.into_iter().chain([all]) {
        let racked = plan(&session, &racks);
        assert_ne!(racked, serial, "ラックが、計画にありません");
        assert_eq!(racked.latency_frames(), serial.latency_frames());
        let edges = |plan: &RenderPlan| -> Vec<_> {
            plan.tracks().iter().map(|own| own.edges.clone()).collect()
        };
        assert_eq!(edges(&racked), edges(&serial), "{racks:?}");
        assert!(bits(&sound(&racked, FRAMES)) == wanted, "{racks:?}");
    }
}

/// 遅れるだけの道に分けて、半分ずつ足せば、もとの音。どの持ち主にラックがあっても、ほかのトラックは同じフレームまで待ち、
/// 値を動かす線と LFO も一緒に遅れる。
#[test]
fn everything_waits_for_the_slowest_lane_to_the_sample() {
    let stage = stage();
    let wanted = sound(&plan(&stage, &[]), FRAMES);
    let lanes: &[LaneShape] = &[(1, HALF, false), (0, 0.0, true), (2, HALF, false)];
    // どの持ち主にも、ゲインのうしろに [サチュレーター | ミュート | リミッター 2 つ]。
    let slow = |host| {
        let inserts = [
            idle(host, 1, DeviceKind::Saturator),
            idle(host, 2, DeviceKind::Limiter),
            idle(host, 3, DeviceKind::Limiter),
        ];
        inserts.concat()
    };
    let shown = |hosts: &[Host<usize>], late: usize| {
        let steps: Vec<_> = hosts.iter().flat_map(|host| slow(*host)).collect();
        let session = run(&stage, &steps);
        let racks: Vec<_> = hosts.iter().map(|host| (*host, 1, lanes)).collect();
        let racked = plan(&session, &racks);
        assert_eq!(racked.latency_frames() as usize, late, "{hosts:?}");
        let heard = sound(&racked, FRAMES + late);
        let off = apart(&heard[2 * late..], &wanted);
        assert!(off < 1e-5, "{off} with racks on {hosts:?}");
    };
    for host in HOSTS {
        shown(&[host], 2 * LIMITER);
    }
    // a からグループ、マスター。
    shown(&HOSTS, 6 * LIMITER);
}

/// ラックの遅れは、ミュートした道も数えた、いちばん遅い道のもの。戻しても、曲の時刻は動かない。
#[test]
fn a_muted_lane_still_sets_the_time() {
    let steps = [
        idle(A, 1, DeviceKind::Limiter),
        idle(A, 2, DeviceKind::Saturator),
    ];
    let session = run(&stage(), &steps.concat());
    let muted = |muted| {
        let lanes: &[LaneShape] = &[(1, 0.0, muted), (1, 0.0, false)];
        plan(&session, &[(A, 1, lanes)])
    };
    let (closed, open) = (muted(true), muted(false));
    assert_eq!(closed.latency_frames() as usize, LIMITER);
    assert_eq!(open.latency_frames(), closed.latency_frames());
    for (closed, open) in closed.tracks().iter().zip(open.tracks()) {
        assert_eq!(closed.edges, open.edges);
        assert_eq!(closed.arrived, open.arrived);
    }
    // 時計を読むところも、道を足した長さまでは要らない。
    let racked = open
        .tracks()
        .iter()
        .find(|own| own.layout != LayoutPlan::SERIAL);
    let racked = racked.expect("a rack");
    assert_eq!(racked.latest() as usize, LIMITER);
    let serial = plan(&session, &[]);
    assert_eq!(serial.latency_frames() as usize, LIMITER + SATURATOR);
}

/// ラックのうしろのコンプレッサーは、鍵の音を、ラックを出た自分の音と同じフレームで聞く。鍵のほうが早くても、遅くても、
/// 鍵のトラックが別の鍵を待っていても。正しい音は、ミュートした速い道を抜いて、1 列にしたもの。
#[test]
fn a_keyed_compressor_behind_a_rack_meets_its_key() {
    let compressor = |host, at, source| {
        [
            insert(host, at, DeviceKind::Compressor),
            set(host, at, ParamId::CompThresholdDb, -45.0),
            set(host, at, ParamId::CompRatio, 15.0),
            set(host, at, ParamId::CompAttackMs, 0.1),
            key(host, at, source),
        ]
    };
    // 持ち主ごとの [リミッター `slow` 個] か、[リミッター `slow` 個 | ミュートしたサチュレーター] と、そのうしろの鍵。
    let build = |chain: &[KeyShape], parallel: bool| {
        let mut steps = Vec::new();
        for (host, slow, source) in chain {
            steps.extend((0..*slow).flat_map(|_| idle(*host, 0, DeviceKind::Limiter)));
            if parallel {
                steps.extend(idle(*host, *slow, DeviceKind::Saturator));
            }
            let after = slow + usize::from(parallel);
            steps.extend(source.iter().flat_map(|own| compressor(*host, after, *own)));
        }
        run(&stage(), &steps)
    };
    let cases: [&[KeyShape]; 6] = [
        // 鍵が早い、同じ、遅い。
        &[(A, 2, Some(B))],
        &[(B, 2, None), (A, 2, Some(B))],
        &[(B, 5, None), (A, 1, Some(B))],
        // 鍵の鍵の鍵: a ← グループではないトラック b ← リターン。どれもラックのうしろ。
        &[(RETURN, 4, None), (B, 1, Some(RETURN)), (GROUP, 1, Some(B))],
        &[(RETURN, 1, None), (B, 3, Some(RETURN)), (GROUP, 2, Some(B))],
        &[(B, 3, None), (Host::Master, 1, Some(B))],
    ];
    for chain in cases {
        let (serial, parallel) = (build(chain, false), build(chain, true));
        let wanted = plan(&serial, &[]);
        let lanes: Vec<[LaneShape; 2]> = chain
            .iter()
            .map(|(_, slow, _)| [(*slow, 0.0, false), (1, 0.0, true)])
            .collect();
        let racks: Vec<_> = chain
            .iter()
            .zip(&lanes)
            .map(|((host, ..), lanes)| (*host, 0, lanes.as_slice()))
            .collect();
        let racked = plan(&parallel, &racks);
        assert_eq!(
            racked.latency_frames(),
            wanted.latency_frames(),
            "{chain:?}"
        );
        let wanted = sound(&wanted, FRAMES);
        assert_eq!(apart(&sound(&racked, FRAMES), &wanted), 0.0, "{chain:?}");
        // 鍵は、効いている。
        let deaf: Vec<_> = chain
            .iter()
            .map(|(host, slow, _)| (*host, *slow, None))
            .collect();
        let deaf = sound(&plan(&build(&deaf, false), &[]), FRAMES);
        assert!(apart(&deaf, &wanted) > 0.01, "{chain:?}");
    }
}

/// 並列のところも計画の中身: 違えば等しくなく、写しは同じ音で鳴る。
#[test]
fn the_shape_of_every_chain_is_part_of_the_plan() {
    let session = stage();
    let serial = plan(&session, &[]);
    let plain = sound(&serial, FRAMES);
    for host in HOSTS {
        let lanes: &[LaneShape] = &[(1, 0.0, false), (0, HALF, false)];
        let racked = plan(&session, &[(host, 0, lanes)]);
        assert_eq!(racked, plan(&session, &[(host, 0, lanes)]));
        assert_ne!(racked, serial, "{host:?}");
        let copy = racked.clone();
        assert_eq!(copy, racked);
        let heard = sound(&racked, FRAMES);
        assert!(bits(&sound(&copy, FRAMES)) == bits(&heard), "{host:?}");
        assert!(apart(&heard, &plain) > 0.01, "{host:?}");
    }
}

/// 鳴らしながら、トラック・グループ・リターン・マスターの形を、つなぎ終える前にも変え続ける。計画は受け渡しの口を通り、届かずに
/// 捨てられるものもある。音声スレッドは確保も解放もせず、音は、届いた計画だけを初めから作って渡したのと同じ。
#[test]
fn a_storm_of_shapes_costs_no_allocation_and_only_the_plans_that_arrive_are_heard() {
    let mut steps = Vec::new();
    for host in HOSTS {
        steps.extend([
            insert(host, 1, DeviceKind::Saturator),
            insert(host, 2, DeviceKind::Reverb),
            insert(host, 3, DeviceKind::Limiter),
            insert(host, 4, DeviceKind::Compressor),
        ]);
        if host != B {
            steps.push(key(host, 4, B));
        }
    }
    let session = run(&stage(), &steps);
    let removed = Command::DeviceRemove {
        track: number(Host::Master),
        device: position(Host::Master, 1).into(),
    };
    let sessions = [session.clone(), run(&session, &[removed])];
    let shapes: [&[LaneShape]; 4] = [
        &[(1, 0.0, false), (2, -3.0, false)],
        &[(1, 0.0, false), (2, -9.0, true)],
        &[(0, 0.0, false), (3, -3.0, false)],
        &[(2, 0.0, false), (0, 0.0, true), (1, 3.0, false)],
    ];
    let mut planner = Planner::new(SR);
    let (mut sender, mut receiver) = exchange::<RenderPlan>(Capacity::MIN);
    let (mut engine, mut twin) = (Engine::new(SR), Engine::new(SR));
    // 送った計画を、同じ中身で作り直すためのもの。
    let mut sent = Vec::new();
    let (mut heard, mut dropped) = (0, 0);
    for block in 0..240usize {
        // 1 ブロックに 0 から 3 回。
        for nth in 0..(block / 7) % 4 {
            let turn = block + nth;
            let racks: Vec<_> = HOSTS
                .iter()
                .enumerate()
                .filter(|(at, _)| (turn + at) % 5 != 0)
                .map(|(at, host)| (*host, 0, shapes[(turn + at) % shapes.len()]))
                .collect();
            let session = &sessions[turn / 11 % 2];
            let layouts = layouts(session, &racks);
            let (project, runtime) = (session.project(), session.runtime());
            let samples = (runtime, &Samples::NONE);
            let made = planner.plan_laid_out(Generation::FIRST, project, samples, &layouts);
            let Ok(made) = made else {
                sender.reclaim();
                continue;
            };
            sent.push((turn, layouts));
            sender.send(made);
        }
        let mut out = [0.0f32; 2 * 128];
        let played = assert_no_alloc(|| {
            let latest = receiver.latest();
            latest.map(|plan| engine.render(plan, &mut out)).is_some()
        });
        if !played {
            continue;
        }
        let last = usize::try_from(sender.acknowledged().expect("a plan")).expect("few");
        let (turn, layouts) = &sent[last - 1];
        let session = &sessions[turn / 11 % 2];
        let (project, runtime) = (session.project(), session.runtime());
        let same = RenderPlan::laid_out(project, runtime, layouts, SR);
        let mut wanted = [0.0f32; 2 * 128];
        twin.render(&same, &mut wanted);
        assert!(bits(&out) == bits(&wanted), "block {block}");
        heard += usize::from(out.iter().any(|x| *x != 0.0));
        dropped += usize::from(sender.is_waiting());
    }
    assert!(heard > 150, "{heard}");
    assert!(dropped > 0, "どの計画も届きました");
}
