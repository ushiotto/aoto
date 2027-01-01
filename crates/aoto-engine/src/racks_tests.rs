//! ラック (並列の道) のあるプロジェクトを、まるごと鳴らす。
//!
//! ラックは、[`RackSeed`] がプロジェクトに置く (形を数で決められるので)。そのあとは、アプリと同じ道を通る。
//! 正しい音は、ラックのない計画から作る: 何も加工しない道に分けて足したものは、もとの音を、いちばん遅い道のぶん遅らせたもの。
//! 値を動かす線と LFO も音と一緒に遅れるので、動いている値があっても、ずらせば重なる。

use aoto_core::strategies::RackSeed;
use aoto_core::{
    Command, Device, DeviceKind, Generation, Host, HostRef, LaunchQuantize, LfoRate, LfoShape,
    ParamId, Session,
};

use crate::chain::{effects_of, LaneInput, LayoutPlan, RackInput};
use crate::plan::RenderPlan;
use crate::Engine;

mod bypass;
mod no_alloc;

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
        chain: None,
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

/// `session` のプロジェクトに、`racks` を置いたもの。
fn racked(session: &Session, racks: &[RackShape<'_>]) -> Session {
    let mut session = session.clone();
    for (host, first, lanes) in racks {
        let host = HOSTS.iter().position(|own| own == host).expect("a host");
        let counts: Vec<usize> = lanes.iter().map(|(count, ..)| *count).collect();
        let levels: Vec<_> = lanes
            .iter()
            .map(|(_, gain, muted)| (*gain, *muted))
            .collect();
        let seed = RackSeed::of(host, *first, &counts).mixed(&levels);
        seed.place(&mut session).expect("a rack");
    }
    session
}

fn plan(session: &Session, racks: &[RackShape<'_>]) -> RenderPlan {
    let session = racked(session, racks);
    let (project, runtime) = (session.project(), session.runtime());
    RenderPlan::new(Generation::FIRST, project, runtime, SR)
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
        chain: None,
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

/// ラックにする、チェーンを足す、ほどくコマンドは、音を変えない。別々に鳴らしても、鳴っている途中で 1 つずつ取り替えても、1 ビットも。
#[test]
fn making_and_undoing_a_rack_by_commands_is_not_heard() {
    for host in HOSTS {
        let effects = [
            insert(host, 1, DeviceKind::Reverb),
            insert(host, 2, DeviceKind::Limiter),
            set(host, 2, ParamId::LimCeilingDb, -9.0),
        ];
        let flat = run(&stage(), &effects);
        let (track, rack) = (number(host), 1.into());
        let steps = [
            Command::RackGroup {
                track,
                first: position(host, 0).into(),
                last: position(host, 2).into(),
            },
            Command::RackChainAdd {
                track,
                rack,
                name: None,
            },
            Command::RackChainRemove {
                track,
                rack,
                chain: 2.into(),
            },
            Command::RackUngroup { track, rack },
        ];
        let mut states = vec![flat];
        for step in steps {
            states.push(run(states.last().expect("a state"), &[step]));
        }
        let plans = || states.iter().map(|own| plan(own, &[])).collect::<Vec<_>>();
        let wanted = bits(&sound(&plans()[0], FRAMES));
        for (step, own) in plans().iter().enumerate() {
            assert!(bits(&sound(own, FRAMES)) == wanted, "{host:?}: {step}");
        }
        let turns = plans();
        assert!(turns.windows(2).all(|own| own[0] != own[1]), "{host:?}");
        let mut engine = Engine::new(SR);
        let mut heard = vec![0.0; 2 * FRAMES];
        for (block, out) in heard.chunks_mut(2 * 160).enumerate() {
            engine.render(&turns[(block / 12).min(4)], out);
        }
        assert!(bits(&heard) == wanted, "{host:?}: 途中で取り替えると違う");
    }
}

/// チェーンの複製は、ミュートを外すまで聞こえない: 鳴っている途中でも、止めたあとの余韻の途中でも、1 ビットも変わらない。
#[test]
fn duplicating_a_chain_is_not_heard_while_it_is_muted() {
    for host in HOSTS {
        let effects = [
            insert(host, 1, DeviceKind::Saturator),
            insert(host, 2, DeviceKind::Reverb),
            set(host, 2, ParamId::ReverbMix, 0.5),
            whole(host, 1, 2),
        ];
        let before = run(&stage(), &effects);
        let stop = |own: &Session| run(own, &[Command::TransportStop]);
        let twice = |own: &Session| run(own, &[twin(host)]);
        // 前は、鳴っている途中で。あとは、余韻の途中で。
        let cases = [
            [before.clone(), twice(&before), stop(&twice(&before))],
            [before.clone(), stop(&before), twice(&stop(&before))],
        ];
        let heard = |states: &[Session; 3]| {
            let plans = states.each_ref().map(|own| plan(own, &[]));
            let mut engine = Engine::new(SR);
            let mut sound = vec![0.0; 2 * 160 * 120];
            for (block, out) in sound.chunks_mut(2 * 160).enumerate() {
                engine.render(&plans[block / 40], out);
            }
            bits(&sound)
        };
        let untouched = [
            [before.clone(), before.clone(), stop(&before)],
            [before.clone(), stop(&before), stop(&before)],
        ];
        for (at, (case, plain)) in cases.iter().zip(&untouched).enumerate() {
            let wanted = heard(plain);
            let tail = &wanted[2 * 160 * 85..2 * 160 * 95];
            assert!(
                tail.iter().any(|x| f32::from_bits(*x).abs() > 1e-5),
                "{host:?}: 余韻がない"
            );
            assert!(heard(case) == wanted, "{host:?}: {at}");
        }
    }
}

/// ミュートを外した複製は、もとと同じ音を足す: ちょうど 2 倍 (+6.02 dB)。でたらめや、勝手に回り続けるものがなければ。
#[test]
fn an_unmuted_copy_doubles_the_sound_exactly() {
    let host = Host::Master;
    let effects = [
        insert(host, 1, DeviceKind::Saturator),
        set(host, 1, ParamId::SatDriveDb, 9.0),
        insert(host, 2, DeviceKind::Reverb),
        whole(host, 1, 2),
    ];
    let one = run(&stage(), &effects);
    let muted = Command::RackChainSetMute {
        track: number(host),
        rack: 1.into(),
        chain: 2.into(),
        muted: false,
    };
    let two = run(&one, &[twin(host), muted]);
    let (one, two) = [&one, &two]
        .map(|own| sound(&plan(own, &[]), FRAMES))
        .into();
    let doubled: Vec<f32> = one.iter().map(|x| 2.0 * x).collect();
    assert!(bits(&two) == bits(&doubled), "{}", apart(&two, &doubled));
}

/// `host` のエフェクトの、`first` から `last` まで (0 始まり) をラックにする。
fn whole(host: Host<usize>, first: usize, last: usize) -> Command {
    Command::RackGroup {
        track: number(host),
        first: position(host, first).into(),
        last: position(host, last).into(),
    }
}

/// `host` のラック 1 のチェーン 1 を複製する。
fn twin(host: Host<usize>) -> Command {
    Command::RackChainDuplicate {
        track: number(host),
        rack: 1.into(),
        chain: 1.into(),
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

/// 曲を止めたあとの、道の中のリバーブの余韻は、1 列のときの余韻を、いちばん遅い道のぶん遅らせたもの。途中で切れず、最後は休む。
#[test]
fn the_tail_of_a_lane_rings_out_after_a_stop() {
    // 始めの 1/10 秒だけ鳴らして、止める。
    const PLAYED: usize = 30;
    const BLOCKS: usize = 600;
    for host in HOSTS {
        let reverb = [
            insert(host, 1, DeviceKind::Reverb),
            set(host, 1, ParamId::ReverbMix, 1.0),
            set(host, 1, ParamId::ReverbDecayS, 0.3),
        ];
        let serial = run(&stage(), &reverb);
        let waiting = run(&serial, &idle(host, 2, DeviceKind::Limiter));
        let lanes: &[LaneShape] = &[(1, 0.0, false), (1, 0.0, true)];
        let heard = |playing: &Session| {
            let stopped = run(playing, &[Command::TransportStop]);
            let plans = [playing, &stopped].map(|own| plan(own, &[]));
            let mut engine = Engine::new(SR);
            let mut sound = vec![0.0; 2 * 160 * BLOCKS];
            for (block, out) in sound.chunks_mut(2 * 160).enumerate() {
                engine.render(&plans[usize::from(block >= PLAYED)], out);
            }
            sound
        };
        let (wanted, racked) = (
            heard(&serial),
            heard(&racked(&waiting, &[(host, 1, lanes)])),
        );
        let off = apart(&racked[2 * LIMITER..], &wanted);
        assert!(off < 1e-5, "{host:?}: {off}");
        let tail = &racked[2 * 160 * (PLAYED + 10)..];
        assert!(tail.iter().any(|x| x.abs() > 1e-3), "{host:?}: 余韻がない");
        let end = &racked[racked.len() - 2 * 160..];
        assert!(end.iter().all(|x| *x == 0.0), "{host:?}: 休まない");
    }
}
