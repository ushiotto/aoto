//! ラックのチェーンを、同じラックの中に複製する (`rack-chain-duplicate`)。

#![cfg(test)]

use std::cell::Cell;

use aoto_core::strategies::{rack_turn, RackSeed, RackTurn};
use aoto_core::{
    Command, CommandError, Device, DeviceId, DeviceKind, EnvelopePoint, EnvelopeTarget, Host,
    HostRef, LfoRate, LfoShape, LineTarget, MapControl, MapSource, MapTarget, ParamId, ParamValue,
    PointShape, Project, Rack, RackChain, RackChainId, RackChainRef, RackId, RackRef, Session,
    StayedTargets, TrackRef, MAX_CHAINS_PER_RACK, MAX_DEVICES_PER_TRACK, MAX_EFFECTS_PER_TRACK,
    MAX_HISTORY_DEVICES, MAX_MACRO_TARGETS,
};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

const TRACK: HostRef = Host::Track(TrackRef::Position(1));

fn insert(track: HostRef, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    }
}

fn duplicate(track: HostRef, rack: impl Into<RackRef>, chain: impl Into<RackChainRef>) -> Command {
    let (rack, chain) = (rack.into(), chain.into());
    Command::RackChainDuplicate { track, rack, chain }
}

/// 音源のうしろに `effects` を並べたトラックが 1 つ。
fn track_of(effects: &[DeviceKind]) -> Session {
    let mut session = Session::default();
    let name = "A".to_owned();
    session
        .dispatch(&Command::TrackAdd { name })
        .expect("a track");
    while session.project().tracks[0].devices.len() > 1 {
        let device = 2.into();
        let track = TRACK;
        let gone = Command::DeviceRemove { track, device };
        session.dispatch(&gone).expect("remove");
    }
    for (kind, position) in effects.iter().zip(2..) {
        let command = insert(TRACK, position, *kind);
        session.dispatch(&command).expect("insert");
    }
    session
}

/// `first` 番めから `last` 番めまでをラックにする。
fn grouped(session: &mut Session, first: usize, last: usize) {
    let (first, last) = (first.into(), last.into());
    let track = TRACK;
    let command = Command::RackGroup { track, first, last };
    session.dispatch(&command).expect("a rack");
}

/// 保存する形から、通った依頼を数えるだけの `revision` を除いたもの。履歴は入る。
fn saved(session: &Session) -> String {
    let mut whole = serde_json::to_value(session).expect("json");
    let own = whole.as_object_mut().expect("an object");
    own.remove("revision").expect("a revision");
    whole.to_string()
}

/// はじめのプロジェクト: デバイスの数、ラックのチェーン (デバイスの数、音量、ミュート)、マクロの先の数、持ち主 (1 ならマスター)。
#[derive(Debug, Clone)]
struct Start {
    effects: usize,
    first: usize,
    chains: Vec<(usize, (f32, bool))>,
    macros: Vec<usize>,
    host: usize,
    /// エンベロープ・LFO・MIDI の割り当てで動かすデバイス、値を変えるデバイス、バイパスするデバイス。
    driven: Vec<(u8, usize)>,
}

fn start() -> impl Strategy<Value = Start> {
    let level = prop::sample::select(vec![0.0_f32, -0.0, 6.0, -70.0, -3.3]);
    let chain = (0_usize..4, (level, any::<bool>()));
    // バイパス (5) は、多めに: 入る余地のあるチェーンの中のデバイスに当たったものだけが、数に入る。
    let how = prop_oneof![7 => 0_u8..7, 3 => Just(5)];
    (
        4_usize..=15,
        0_usize..4,
        prop::collection::vec(chain, 1..=4),
        prop::collection::vec(0_usize..=8, 0..4),
        prop_oneof![4 => Just(0_usize), 1 => Just(1)],
        prop::collection::vec((how, 2_usize..17), 0..24),
    )
        .prop_map(|(effects, first, chains, macros, host, driven)| Start {
            effects,
            first,
            chains,
            macros,
            host,
            driven,
        })
}

impl Start {
    fn open(&self) -> Session {
        let kinds = [DeviceKind::Gain, DeviceKind::Eq, DeviceKind::Filter];
        let kinds: Vec<DeviceKind> = kinds.into_iter().cycle().take(self.effects).collect();
        let mut session = track_of(&kinds);
        if self.host == 1 {
            for (kind, at) in kinds.iter().zip(1..) {
                let command = insert(Host::Master, at, *kind);
                session.dispatch(&command).expect("insert");
            }
        }
        let (counts, levels): (Vec<usize>, Vec<(f32, bool)>) = self.chains.iter().copied().unzip();
        let seed = RackSeed::of(self.host, self.first, &counts);
        // 入らない形のラックは、置かれない。
        let _ = seed.mixed(&levels).turned(&self.macros).place(&mut session);
        self.drive(&mut session);
        session
    }

    /// 通らないもの (ゲインではないデバイス) は、何もしない。
    fn drive(&self, session: &mut Session) {
        let (track, scene) = (1.into(), 1.into());
        let name = "S".to_owned();
        session
            .dispatch(&Command::SceneAdd { name })
            .expect("a scene");
        let name = "a".to_owned();
        let clip = Command::ClipSet { track, scene, name };
        session.dispatch(&clip).expect("a clip");
        let (shape, rate) = (LfoShape::Sine, LfoRate::Hz(1.0));
        let lfo = Command::LfoAdd {
            track: Host::Track(track),
            shape,
            rate,
        };
        session.dispatch(&lfo).expect("an LFO");
        for (how, device) in &self.driven {
            let (device, param) = ((*device).into(), ParamId::GainDb);
            let target = EnvelopeTarget::DeviceParam { device, param };
            let command = match how {
                // クリップのものと、曲に沿うもの (トラックとマスター)。
                0 | 3 | 6 => Command::EnvelopeSet {
                    track: if *how == 6 {
                        Host::Master
                    } else {
                        Host::Track(track)
                    },
                    scene: if *how == 0 { "1" } else { "song" }
                        .parse()
                        .expect("a home"),
                    target,
                    points: vec![EnvelopePoint {
                        beat: 0.0,
                        value: ParamValue::Number(-3.0),
                        shape: PointShape::LINEAR,
                    }],
                },
                1 => Command::LfoSetDepth {
                    track: Host::Track(track),
                    lfo: 1.into(),
                    target: target.straight().expect("not a macro"),
                    depth: 0.5,
                },
                4 => Command::DeviceSetParam {
                    track: Host::Track(track),
                    device: device.into(),
                    param,
                    value: ParamValue::Number(-4.5),
                },
                5 => Command::DeviceSetBypass {
                    track: Host::Track(track),
                    device,
                    bypassed: true,
                },
                _ => Command::MappingAdd {
                    source: MapSource {
                        input: None,
                        channel: 1,
                        control: MapControl::Cc(
                            u8::try_from(session.project().mappings.len()).expect("few"),
                        ),
                    },
                    target: MapTarget::DeviceParam {
                        track: Host::Track(track),
                        device,
                        param,
                    },
                },
            };
            let _ = session.dispatch(&command);
        }
    }
}

/// 持ち主ごとの、デバイスとラック。
fn hosts(project: &Project) -> Vec<(HostRef, &[Device], &[Rack])> {
    let tracks = (1_usize..).zip(&project.tracks);
    let tracks = tracks.map(|(track, own)| (track.into(), &own.devices[..], &own.racks[..]));
    let master = (
        Host::Master,
        &project.master.devices[..],
        &project.master.racks[..],
    );
    tracks.chain([master]).collect()
}

fn effects(devices: &[Device]) -> usize {
    let fixed = |own: &&Device| own.kind() != DeviceKind::Instrument;
    devices.iter().filter(fixed).count()
}

fn within(chain: &RackChain, target: LineTarget) -> bool {
    matches!(target, LineTarget::DeviceParam { device, .. } if chain.devices.contains(&device))
}

/// 手で数えた、もとのチェーンに残るもの。
fn staying(project: &Project, chain: &RackChain) -> [usize; 3] {
    let clips = project.tracks.iter().flat_map(aoto_core::Track::every_clip);
    let song = project.tracks.iter().flat_map(|own| own.lines.iter());
    let song = song.chain(&project.master.lines);
    let envelopes = clips.flat_map(|clip| clip.envelopes.iter()).chain(song);
    let lfos = project.tracks.iter().flat_map(|own| own.lfos.iter());
    let lfos = lfos.chain(&project.master.lfos);
    let targets = lfos.flat_map(|lfo| lfo.targets.iter());
    let mapped = project.mappings.iter().filter(
        |own| matches!(own.target, MapTarget::DeviceParam { device, .. } if chain.devices.contains(&device)),
    );
    [
        envelopes.filter(|own| within(chain, own.target)).count(),
        targets
            .filter(|own| within(chain, own.target.into()))
            .count(),
        mapped.count(),
    ]
}

/// 複製ごとの、言われたこと。
fn counts(own: &StayedTargets) -> (RackId, RackChainId, [usize; 3]) {
    let counts = [own.envelopes, own.lfo_targets, own.mappings];
    (own.rack, own.chain, counts)
}

/// 入る余地があるか: チェーンの数、デバイスの数、どのマクロの先の数。
fn fits(devices: &[Device], rack: &Rack, chain: &RackChain) -> bool {
    let doubled = |own: &aoto_core::Macro| {
        let more = own.targets.iter();
        own.targets.len()
            + more
                .filter(|own| chain.devices.contains(&own.device))
                .count()
    };
    rack.chains.len() < MAX_CHAINS_PER_RACK
        && effects(devices) + chain.devices.len() <= MAX_EFFECTS_PER_TRACK
        && rack
            .macros
            .iter()
            .all(|own| doubled(own) <= MAX_MACRO_TARGETS)
}

/// `now` のラックの `at + 1` 番めのチェーンが、`at` 番めの写しか。
fn assert_twin(before: &Session, now: &Session, (host, rack, at): (usize, usize, usize)) {
    let (was, is) = (hosts(before.project()), hosts(now.project()));
    let ((_, _, was), (_, devices, is)) = (was[host], is[host]);
    let (original, copy) = (&is[rack].chains[at], &is[rack].chains[at + 1]);
    assert_eq!(original, &was[rack].chains[at]);
    assert_eq!(copy.name, original.name);
    assert_eq!(copy.gain_db.to_bits(), original.gain_db.to_bits());
    assert!(copy.muted);
    let device = |id: DeviceId| *devices.iter().find(|own| own.id == id).expect("a device");
    assert_eq!(copy.devices.len(), original.devices.len());
    for (from, to) in original.devices.iter().zip(&copy.devices) {
        let (from, to) = (device(*from), device(*to));
        assert_eq!(Device { id: from.id, ..to }, from);
    }
    // どのマクロも、もとと同じ範囲で、複製の同じ場所のデバイスを回す。
    for own in &is[rack].macros {
        for (from, to) in original.devices.iter().zip(&copy.devices) {
            let of = |id: DeviceId| {
                let targets = own.targets.iter().filter(move |own| own.device == id);
                let ends = targets.map(|own| (own.param, own.from.to_bits(), own.to.to_bits()));
                ends.collect::<Vec<_>>()
            };
            assert_eq!(of(*from), of(*to), "{own:?}");
        }
    }
}

/// どんなプロジェクトの、どのチェーンでも: 入る余地があれば通り、複製は ID とミュートのほか、もとと同じ。複製を消せば、もとのプロジェクトに戻る
/// (ほかには何も変わっていない)。Undo と Redo は同じ ID に戻り、断られたら何も変わらない。
#[test]
fn a_copy_is_the_same_chain_and_removing_it_leaves_no_trace() {
    // 通った、断られた、マスター、マクロの先のあるチェーン、空のチェーン、もとに残るものがある、チェーンの数・デバイスの数・マクロで断られた、
    // バイパスしたデバイスのあるチェーン。
    let met = Cell::new([0_usize; 10]);
    let mut runner = TestRunner::new(aoto_cases::usual(400));
    let turns = prop::collection::vec(rack_turn(), 0..6);
    let done = runner.run(
        &(start(), turns),
        |(start, turns): (Start, Vec<RackTurn>)| {
            let mut session = start.open();
            for turn in &turns {
                let _ = turn.take(&mut session);
            }
            let project = session.project().clone();
            let mut now_met = met.get();
            for (index, (host, devices, racks)) in hosts(&project).into_iter().enumerate() {
                for (rack, own) in racks.iter().enumerate() {
                    for (at, chain) in own.chains.iter().enumerate() {
                        let mut now = session.clone();
                        let went = now.dispatch(&duplicate(host, rack + 1, at + 1));
                        prop_assert_eq!(went.is_ok(), fits(devices, own, chain), "{:?}", went);
                        now_met[usize::from(went.is_err())] += 1;
                        if went.is_err() {
                            prop_assert_eq!(saved(&now), saved(&session));
                            let full = own.chains.len() == MAX_CHAINS_PER_RACK;
                            let long =
                                effects(devices) + chain.devices.len() > MAX_EFFECTS_PER_TRACK;
                            now_met[6] += usize::from(full);
                            now_met[7] += usize::from(!full && long);
                            now_met[8] += usize::from(!full && !long);
                            continue;
                        }
                        assert_twin(&session, &now, (index, rack, at));
                        now.validate_history().expect("history");
                        let stayed = staying(&project, chain);
                        let copy = hosts(now.project())[index].2[rack].chains[at + 1].id;
                        let told: Vec<_> =
                            now.aftermath().stayed_targets.iter().map(counts).collect();
                        let some = stayed != [0; 3];
                        prop_assert_eq!(
                            told,
                            some.then_some((own.id, copy, stayed))
                                .into_iter()
                                .collect::<Vec<_>>()
                        );
                        now_met[2] += usize::from(host == Host::Master);
                        let turned = |id: &DeviceId| {
                            let mut targets = own.macros.iter().flat_map(|own| &own.targets);
                            targets.any(|own| own.device == *id)
                        };
                        now_met[3] += usize::from(chain.devices.iter().any(turned));
                        now_met[4] += usize::from(chain.devices.is_empty());
                        now_met[5] += usize::from(some);
                        let mut inside =
                            devices.iter().filter(|own| chain.devices.contains(&own.id));
                        now_met[9] += usize::from(inside.any(|own| own.bypassed));

                        let mut removed = now.clone();
                        let gone = Command::RackChainRemove {
                            track: host,
                            rack: (rack + 1).into(),
                            chain: (at + 2).into(),
                        };
                        removed.dispatch(&gone).expect("remove the copy");
                        prop_assert_eq!(removed.project(), &project);
                        prop_assert_eq!(&removed.aftermath().stayed_targets, &[]);

                        let after = saved(&now);
                        now.dispatch(&Command::Undo).expect("undo");
                        prop_assert_eq!(now.project(), &project);
                        prop_assert_eq!(&now.aftermath().stayed_targets, &[]);
                        now.dispatch(&Command::Redo).expect("redo");
                        prop_assert_eq!(saved(&now), after);
                    }
                }
            }
            met.set(now_met);
            Ok(())
        },
    );
    done.unwrap_or_else(|error| panic!("{error}"));
    let names = [
        "went",
        "refused",
        "master",
        "macros",
        "empty",
        "stayed",
        "full rack",
        "full chain",
        "full macro",
        "bypassed",
    ];
    aoto_cases::met(
        names
            .into_iter()
            .zip(met.get())
            .map(|(name, met)| (name, met, 6)),
    );
}

/// マスターの曲の時間の線も、もとのデバイスに残る。そう言う。
#[test]
fn the_lines_of_the_master_stay_with_the_original() {
    let mut session = Session::default();
    let track = Host::Master;
    let line = |target: &str| Command::EnvelopeSet {
        track,
        scene: "song".parse().expect("a home"),
        target: target.parse().expect("a target"),
        points: vec!["0:-3".parse().expect("a point")],
    };
    for command in [
        insert(track, 1, DeviceKind::Gain),
        insert(track, 2, DeviceKind::Gain),
        line("device_param/1/gain_db"),
        line("device_param/2/gain_db"),
        line("track_mix/volume_db"),
        Command::RackGroup {
            track,
            first: 1.into(),
            last: 1.into(),
        },
        duplicate(track, 1, 1),
    ] {
        session.dispatch(&command).expect("a command");
    }
    let told = &session.aftermath().stayed_targets;
    assert_eq!(told.len(), 1);
    assert_eq!(
        (told[0].track, counts(&told[0]).2),
        (Host::Master, [1, 0, 0])
    );
    assert_eq!(session.project().master.lines.len(), 3);
}

/// 断るときは、どの上限か (マクロなら、どれか) を言う。
#[test]
fn a_refusal_names_the_limit() {
    let told = |session: &mut Session| {
        let before = saved(session);
        let error = session.dispatch(&duplicate(TRACK, 1, 1));
        assert_eq!(saved(session), before);
        let error = error.expect_err("refused");
        // 言葉が合っていても、履歴の食い違いとして言えば、壊れたプロジェクトに見える。
        assert!(!matches!(error, CommandError::BrokenHistory(_)), "{error}");
        error.to_string()
    };
    // チェーンが 4 本。
    let mut full = track_of(&[DeviceKind::Gain]);
    grouped(&mut full, 2, 2);
    for _ in 1..MAX_CHAINS_PER_RACK {
        full.dispatch(&duplicate(TRACK, 1, 1)).expect("a copy");
    }
    assert!(told(&mut full).contains("at most 4"));

    // デバイスが入りきらない。1 つ少なければ入る。
    let half = MAX_EFFECTS_PER_TRACK / 2 + 1;
    let mut long = track_of(&vec![DeviceKind::Gain; half]);
    grouped(&mut long, 2, half + 1);
    let limit = format!("({MAX_DEVICES_PER_TRACK} devices");
    assert!(told(&mut long).contains(&limit));
    let device = 2.into();
    let one = Command::DeviceRemove {
        track: TRACK,
        device,
    };
    long.dispatch(&one).expect("remove");
    long.dispatch(&duplicate(TRACK, 1, 1)).expect("fits");

    // マクロの先が入りきらない。
    let mut turned = track_of(&[DeviceKind::Eq, DeviceKind::Gain]);
    RackSeed::of(0, 0, &[1])
        .turned(&[MAX_MACRO_TARGETS / 2 + 1])
        .place(&mut turned)
        .expect("a rack");
    let id = turned.project().tracks[0].racks[0].macros[0].id;
    let refusal = told(&mut turned);
    assert!(refusal.contains(&format!("macro {id} ")), "{refusal}");
    assert!(refusal.contains("at most 8"), "{refusal}");
}

/// 過去の音を覚えるデバイスの数の上限 (プロジェクト全体) も、複製のぶんまで見る。
#[test]
fn a_copy_does_not_bring_too_many_reverbs() {
    let mut session = track_of(&[DeviceKind::Reverb, DeviceKind::Delay, DeviceKind::Gain]);
    grouped(&mut session, 2, 4);
    let held = |session: &Session| {
        let hosts = hosts(session.project()).into_iter();
        let devices = hosts.flat_map(|(_, devices, _)| devices.to_vec());
        devices.filter(|own| own.kind().keeps_history()).count()
    };
    let mut track = 0_usize;
    while held(&session) < MAX_HISTORY_DEVICES - 1 {
        // はじめのトラックは、いっぱいにしない。
        let more = insert(track.into(), 2, DeviceKind::Reverb);
        if track > 0 && session.dispatch(&more).is_ok() {
            continue;
        }
        let name = track.to_string();
        session
            .dispatch(&Command::TrackAdd { name })
            .expect("a track");
        track = session.project().tracks.len();
    }
    // 1 つは入る。2 つは入らない。
    let before = saved(&session);
    let chain = session.project().tracks[0].racks[0].id;
    let command = duplicate(TRACK, chain, 1);
    let refused = session.dispatch(&command).expect_err("two more");
    assert!(refused.to_string().contains("at most 96"), "{refused}");
    assert_eq!(saved(&session), before);
    let last = insert(Host::Master, 1, DeviceKind::Reverb);
    session.clone().dispatch(&last).expect("one more");
}
