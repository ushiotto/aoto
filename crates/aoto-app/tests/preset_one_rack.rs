//! ラック 1 つのプリセット。どこに入れても 1 つのラックとして入り、ほかのデバイスとラックには触れない。ラックと入れ替えれば、同じ場所に入る。

#![cfg(test)]

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Error, LibraryHome, Misfit, Work, Worker};
use aoto_core::strategies::RackSeed;
use aoto_core::{
    ChainPart, Command, DeviceId, DeviceKind, EnvelopeTargetRef, HostRef, LfoRate, LfoShape,
    MixParam, ParamId, Project, RackPlan, Session, Track, MAX_EFFECTS_PER_TRACK,
    MAX_LFOS_PER_TRACK, MAX_RACKS_PER_HOST,
};
use aoto_ipc::{Expected, FailureKind, PresetDone, PresetKind, Request, View};

struct Workspace(PathBuf);

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-one-rack-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }

    fn app(&self, session: Session) -> App {
        let home = LibraryHome::chosen_in(&self.0.join("library.json"), self.0.join("library"));
        App::with_recovery(session, &self.0.join("recovery"), |_| {}).with_library(Ok(home))
    }

    /// 仕事を、手で進めるアプリ。
    fn working(&self, session: Session) -> (App, Receiver<Work>) {
        let (sender, works) = channel();
        (self.app(session).with_worker(Queue(sender)), works)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Queue(Sender<Work>);

impl Worker for Queue {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

/// `rack` (1 始まり) だけを保存する依頼。
fn save(name: &str, track: impl Into<HostRef>, rack: usize) -> Request {
    Request::PresetSave {
        name: name.to_owned(),
        track: track.into(),
        device: None,
        rack: Some(rack.into()),
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

/// どこに入れるか。
#[derive(Clone, Copy, Default)]
struct To {
    position: Option<usize>,
    replaces: Option<usize>,
    rack: Option<usize>,
    chain: Option<(usize, usize)>,
}

fn load(name: &str, track: impl Into<HostRef>, to: To) -> Request {
    Request::PresetLoad {
        name: name.to_owned(),
        track: track.into(),
        position: to.position,
        replaces: to.replaces.map(Into::into),
        replaces_rack: to.rack.map(Into::into),
        chain: to.chain.map(|(rack, chain)| aoto_core::ChainPlace::Within {
            rack: rack.into(),
            chain: chain.into(),
        }),
        expected: Expected::NOTHING,
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn project(app: &App) -> Project {
    app.document().session().project().clone()
}

/// トラック 1 に、`kinds` のエフェクトだけを並べる。
fn session(kinds: &[DeviceKind]) -> Session {
    let mut session = Session::demo();
    let track = HostRef::from(1);
    let own = session.project().tracks[0].devices.clone();
    for device in own
        .iter()
        .filter(|own| own.kind() != DeviceKind::Instrument)
    {
        let device = device.id.into();
        let gone = Command::DeviceRemove { track, device };
        session.dispatch(&gone).expect("remove");
    }
    for (at, kind) in kinds.iter().enumerate() {
        let insert = Command::DeviceInsert {
            track,
            position: at + 2,
            kind: *kind,
            chain: None,
        };
        session.dispatch(&insert).expect("insert");
    }
    session
}

fn rack(session: &mut Session, first: usize, lanes: &[usize]) {
    let mix = [(-3.5, false), (0.0, true), (6.0, false), (-70.0, true)];
    let seed = RackSeed::of(0, first, lanes).mixed(&mix).named("並列");
    seed.place(session).expect("rack");
}

fn sway(session: &mut Session, targets: &[EnvelopeTargetRef]) {
    let track = 1.into();
    let (shape, rate) = (LfoShape::Triangle, LfoRate::Hz(3.0));
    let add = Command::LfoAdd { track, shape, rate };
    session.dispatch(&add).expect("an LFO");
    let lfo = session.project().tracks[0].lfos.len().into();
    for target in targets {
        let pull = Command::LfoSetDepth {
            track,
            lfo,
            target: *target,
            depth: 0.25,
        };
        session.dispatch(&pull).expect("a target");
    }
}

fn param(device: usize, param: ParamId) -> EnvelopeTargetRef {
    EnvelopeTargetRef::DeviceParam {
        device: device.into(),
        param,
    }
}

const PAN: EnvelopeTargetRef = EnvelopeTargetRef::TrackMix {
    param: MixParam::Pan,
};

/// 保存するラック: 空のチェーン、2 つ、1 つと、マクロ。前と後ろに、ほかのデバイスがある。中を動かす LFO が 1 つ (外にも先がある) と、外だけの LFO。
fn source() -> Session {
    let kinds = [
        DeviceKind::Eq,
        DeviceKind::Drive,
        DeviceKind::Filter,
        DeviceKind::Crush,
        DeviceKind::Reverb,
    ];
    let mut session = session(&kinds);
    let filter = Command::DeviceSetParam {
        track: 1.into(),
        device: 4.into(),
        param: ParamId::CutoffHz,
        value: 432.1.into(),
    };
    session.dispatch(&filter).expect("a value");
    let bypass = Command::DeviceSetBypass {
        track: 1.into(),
        device: 5.into(),
        bypassed: true,
    };
    session.dispatch(&bypass).expect("bypass");
    // マクロは 2 つ: 先が 3 つのものと、先のないもの。1 つめの先は、手で回してずらしてある。
    let mix = [(-3.5, false), (0.0, true), (6.0, false)];
    let seed = RackSeed::of(0, 1, &[0, 2, 1]).mixed(&mix);
    let seed = seed.turned(&[3, 0]).named("並列");
    seed.place(&mut session).expect("rack");
    assert_eq!(
        session.project().tracks[0].racks[0].macros[0].targets.len(),
        3
    );
    sway(&mut session, &[param(4, ParamId::CutoffHz), PAN]);
    sway(&mut session, &[PAN]);
    session
}

/// `track` のラック `index` (0 始まり) の姿: 中のデバイスの設定と、番号で書いた表。
fn look(track: &Track, index: usize) -> impl PartialEq + std::fmt::Debug {
    let rack = &track.racks[index];
    let inside = |id: &DeviceId| track.devices.iter().find(|own| own.id == *id).copied();
    let devices: Vec<_> = rack.devices().filter_map(|id| inside(&id)).collect();
    let plan = RackPlan::of(&devices, std::slice::from_ref(rack));
    let own: Vec<_> = devices
        .iter()
        .map(|own| (own.bypassed, own.settings))
        .collect();
    (own, plan)
}

fn ids(track: &Track) -> Vec<DeviceId> {
    track.devices.iter().map(|own| own.id).collect()
}

fn done(view: &View) -> PresetDone {
    let report = view.presets.clone().expect("a report");
    report.done.expect("what it did")
}

fn misfit(app: &mut App, request: &Request) -> Misfit {
    let before = app.document().clone();
    let error = app.execute(request).expect_err("refused");
    assert_eq!(app.document(), &before, "{request:?}");
    match error {
        Error::PresetMisfit { why, .. } => why,
        other => panic!("{request:?}: {other}"),
    }
}

/// どの位置でも、受け付けるのは `device-insert` と同じところ。入れたものは同じ姿の 1 つのラックになり、ほかのものは ID まで変わらない。
/// 1 段で、Undo と Redo は ID まで戻す。
#[test]
fn a_rack_goes_anywhere_a_device_could_and_touches_nothing_else() {
    let work = Workspace::new("anywhere");
    let mut first = work.app(source());
    let saved = run(&mut first, &save("one", 1, 1));
    let PresetDone::Saved {
        lfo_targets_left_out,
        ..
    } = done(&saved)
    else {
        panic!("saved")
    };
    // 先の値と位置がずれたマクロも、そのまま戻る (下の `look`)。
    let kept = &project(&first).tracks[0].racks[0].macros;
    assert_eq!((kept[0].value, kept[0].name.as_str()), (0.25, "並列"));
    // 数えるのは、入れた LFO の、外の先だけ。
    assert_eq!(lfo_targets_left_out, 1);
    let wanted = look(&project(&first).tracks[0], 0);
    let mut own = session(&[DeviceKind::Gain; 7]);
    rack(&mut own, 1, &[2]);
    rack(&mut own, 3, &[1, 1]);
    sway(&mut own, &[param(3, ParamId::GainDb)]);
    let (mut fit, mut refused) = (0, 0);
    let places = (0..=10).chain([usize::MAX]).map(Some).chain([None]);
    for position in places {
        let mut app = work.app(own.clone());
        let before = project(&app);
        let request = load(
            "one",
            1,
            To {
                position,
                ..To::default()
            },
        );
        let insert = Command::DeviceInsert {
            track: 1.into(),
            position: position.unwrap_or(before.tracks[0].devices.len() + 1),
            kind: DeviceKind::Gain,
            chain: None,
        };
        let allowed = own.clone().dispatch(&insert);
        if let Err(why) = allowed {
            assert_eq!(misfit(&mut app, &request), Misfit::Refused(why));
            refused += 1;
            continue;
        }
        fit += 1;
        run(&mut app, &request);
        let after = project(&app);
        let (old, new) = (&before.tracks[0], &after.tracks[0]);
        let at = position.unwrap_or(old.devices.len() + 1) - 1;
        assert_eq!(new.devices.len(), old.devices.len() + 3);
        let mut rest = new.devices.clone();
        rest.drain(at..at + 3);
        assert_eq!(rest, old.devices, "{position:?}");
        let index = new.racks.iter().position(|own| !old.racks.contains(own));
        let index = index.expect("a new rack");
        assert_eq!(look(new, index), wanted, "{position:?}");
        assert!(new.racks[index]
            .devices()
            .eq(ids(new)[at..at + 3].iter().copied()));
        let mut rest = new.racks.clone();
        rest.remove(index);
        assert_eq!(rest, old.racks);
        // LFO は、うしろに 1 つ足され、同じデバイスの同じつまみだけを動かす。
        assert_eq!(new.lfos[..1], old.lfos[..]);
        let [added] = &new.lfos[1..] else {
            panic!("one LFO")
        };
        let device = new.devices[at + 1].id;
        let param = ParamId::CutoffHz;
        let target = aoto_core::Automated::DeviceParam { device, param };
        assert_eq!(
            added
                .targets
                .iter()
                .map(|own| (own.target, own.depth))
                .collect::<Vec<_>>(),
            [(target, 0.25)]
        );
        run(&mut app, &Request::dispatch(Command::Undo));
        assert_eq!(project(&app), before);
        run(&mut app, &Request::dispatch(Command::Redo));
        assert_eq!(project(&app), after);
    }
    assert_eq!((fit, refused), (7, 6));
}

/// ラックと入れ替えると、同じ場所に入る。隣のデバイスとラックは、ID まで変わらない。抜いたラックだけを動かしていた LFO は消え、ほかにも
/// 先のある LFO は残る。
#[test]
fn a_rack_takes_the_place_of_a_rack() {
    let work = Workspace::new("instead");
    let mut first = work.app(source());
    run(&mut first, &save("one", 1, 1));
    let wanted = look(&project(&first).tracks[0], 0);
    let mut own = session(&[DeviceKind::Gain; 8]);
    for (at, lanes) in [(0, &[1][..]), (1, &[2, 0]), (3, &[0, 1]), (6, &[2])] {
        rack(&mut own, at, lanes);
    }
    // ラック 2 だけを動かすものと、ラック 2 と音量を動かすもの。
    sway(&mut own, &[param(3, ParamId::GainDb)]);
    sway(&mut own, &[param(4, ParamId::GainDb), PAN]);
    for replaced in 1..=4 {
        let mut app = work.app(own.clone());
        let before = project(&app);
        let old = &before.tracks[0];
        let to = To {
            rack: Some(replaced),
            ..To::default()
        };
        let view = run(&mut app, &load("one", 1, to));
        let after = project(&app);
        let new = &after.tracks[0];
        let gone: Vec<DeviceId> = old.racks[replaced - 1].devices().collect();
        let at = ids(old)
            .iter()
            .position(|id| gone.contains(id))
            .expect("it");
        assert_eq!(new.devices[..at], old.devices[..at]);
        assert_eq!(new.devices[at + 3..], old.devices[at + gone.len()..]);
        assert_eq!(new.racks.len(), 4);
        assert_eq!(look(new, replaced - 1), wanted);
        for other in (1..=4).filter(|own| *own != replaced) {
            assert_eq!(new.racks[other - 1], old.racks[other - 1]);
        }
        let PresetDone::Loaded {
            lfo_targets_removed,
            ..
        } = done(&view)
        else {
            panic!("loaded")
        };
        let (kept, removed) = if replaced == 2 { (1, 2) } else { (2, 0) };
        assert_eq!((new.lfos.len(), lfo_targets_removed), (kept + 1, removed));
        run(&mut app, &Request::dispatch(Command::Undo));
        assert_eq!(project(&app), before);
        run(&mut app, &Request::dispatch(Command::Redo));
        assert_eq!(project(&app), after);
    }
}

/// 入らないところは、わけを言って断り、何も変えない。
#[test]
fn what_does_not_fit_is_refused_and_changes_nothing() {
    let work = Workspace::new("refused");
    let mut app = work.app(source());
    run(&mut app, &save("swaying", 1, 1));
    let to = To::default();
    let inside = To {
        chain: Some((1, 1)),
        ..to
    };
    assert_eq!(
        misfit(&mut app, &load("swaying", 1, inside)),
        Misfit::WholeRack
    );
    let device = To {
        replaces: Some(2),
        ..to
    };
    let why = misfit(&mut app, &load("swaying", 1, device));
    assert_eq!(why, Misfit::WholeRack);
    assert!(why.to_string().contains("--replaces-rack"), "{why}");
    for two in [
        To {
            rack: Some(1),
            position: Some(2),
            ..to
        },
        To {
            rack: Some(1),
            replaces: Some(2),
            ..to
        },
        To {
            rack: Some(1),
            chain: Some((1, 1)),
            ..to
        },
    ] {
        assert_eq!(
            misfit(&mut app, &load("swaying", 1, two)),
            Misfit::TwoPlaces
        );
    }
    let instead = To {
        rack: Some(1),
        ..to
    };
    // デバイスのプリセットも、チェーンのプリセットも。
    for name in ["factory:Wide Room", "factory:Acid Saw"] {
        let why = misfit(&mut app, &load(name, 1, instead));
        assert_eq!(why, Misfit::NotARack, "{name}");
        assert!(why.to_string().contains("rack-remove"), "{why}");
    }
    let why = misfit(&mut app, &load("swaying", HostRef::Master, to));
    assert_eq!(why, Misfit::NoLfoHere);

    // LFO のないラックは、マスターにも入る。位置 0 は、ない。
    let mut still = work.app({
        let mut own = session(&[DeviceKind::Drive]);
        rack(&mut own, 0, &[1]);
        own
    });
    run(&mut still, &save("still", 1, 1));
    let nowhere = To {
        position: Some(0),
        ..to
    };
    let why = misfit(&mut still, &load("still", HostRef::Master, nowhere));
    assert!(matches!(why, Misfit::Refused(_)), "{why}");
    run(&mut still, &load("still", HostRef::Master, to));
    assert_eq!(project(&still).master.racks.len(), 1);

    let before = app.document().clone();
    for missing in [
        save("none", 1, 2),
        save("none", 1, 0),
        load(
            "swaying",
            1,
            To {
                rack: Some(2),
                ..to
            },
        ),
    ] {
        let error = app.execute(&missing).expect_err("no such rack");
        assert!(error.to_string().contains("rack"), "{error}");
    }
    let mut both = save("both", 1, 1);
    let Request::PresetSave { device, .. } = &mut both else {
        panic!("a save")
    };
    *device = Some(2.into());
    assert!(matches!(app.execute(&both), Err(Error::OnePart)));
    assert_eq!(app.document(), &before);

    // 上限: ラック、デバイス、LFO。入れ替えれば、そのぶん空く。
    let mut racks = session(&[DeviceKind::Gain; MAX_RACKS_PER_HOST]);
    for at in 0..MAX_RACKS_PER_HOST {
        rack(&mut racks, at, &[1]);
    }
    let mut devices = session(&[DeviceKind::Gain; MAX_EFFECTS_PER_TRACK]);
    rack(&mut devices, 0, &[3]);
    let mut lfos = session(&[DeviceKind::Gain; 3]);
    rack(&mut lfos, 0, &[3]);
    for _ in 0..MAX_LFOS_PER_TRACK {
        sway(&mut lfos, &[param(2, ParamId::GainDb)]);
    }
    for (name, own) in [("racks", racks), ("devices", devices), ("lfos", lfos)] {
        let mut app = work.app(own);
        let why = misfit(&mut app, &load("swaying", 1, to));
        assert!(matches!(why, Misfit::Refused(_)), "{name}: {why}");
        run(&mut app, &load("swaying", 1, instead));
    }
}

/// 読んでいるあいだに、入れ替えるラックが変わったら、当てない。ほかのラックやデバイスの値が変わっただけなら、当てる。
#[test]
fn a_load_does_not_overwrite_a_rack_that_changed_while_it_was_read() {
    let work = Workspace::new("mix");
    let mut own = session(&[DeviceKind::Gain; 4]);
    for (first, lanes) in [(0, &[1][..]), (2, &[1, 1])] {
        let seed = RackSeed::of(0, first, lanes).turned(&[0]);
        seed.place(&mut own).expect("rack");
    }
    let mut first = work.app(source());
    run(&mut first, &save("one", 1, 1));
    let track = HostRef::from(1);
    let mix = |rack: usize| Command::RackChainSetGain {
        track,
        rack: rack.into(),
        chain: 1.into(),
        gain_db: -12.0,
    };
    let spun = |rack: usize| Command::MacroSet {
        track,
        r#macro: aoto_core::MacroRef::Within {
            rack: rack.into(),
            r#macro: 1.into(),
        },
        value: 0.75,
    };
    let turn = |device: usize| Command::DeviceSetParam {
        track,
        device: device.into(),
        param: ParamId::GainDb,
        value: 1.5.into(),
    };
    let named = |rack: usize| Command::MacroAdd {
        track,
        rack: rack.into(),
        name: None,
    };
    // 入れ替えるのはラック 2 (デバイス 4 と 5)。
    for (change, touches) in [
        (mix(2), true),
        (named(2), true),
        (spun(2), true),
        (turn(4), true),
        (turn(5), true),
        (mix(1), false),
        (named(1), false),
        (spun(1), false),
        (turn(2), false),
        (turn(3), false),
    ] {
        for rack in [Some(2), None] {
            let (mut app, works) = work.working(own.clone());
            run(
                &mut app,
                &load(
                    "one",
                    1,
                    To {
                        rack,
                        ..To::default()
                    },
                ),
            );
            let finished = works.recv().expect("work").run();
            run(&mut app, &Request::dispatch(change.clone()));
            let before = project(&app);
            let outcome = app.execute(finished);
            assert_eq!(outcome.is_err(), touches && rack.is_some(), "{change:?}");
            if let Err(error) = outcome {
                assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
                assert_eq!(project(&app), before);
            }
        }
    }
}

/// 一覧は、何のプリセットかと、ラックと入れ替えられるかを、読み込みの断りと同じ文で言う。
#[test]
fn the_list_says_what_could_take_the_place_of_a_rack() {
    let work = Workspace::new("list");
    let mut app = work.app(source());
    run(&mut app, &save("one", 1, 1));
    let whole = Request::PresetSave {
        name: "whole".to_owned(),
        track: 1.into(),
        device: None,
        rack: None,
        overwrite: None,
        expected: Expected::NOTHING,
    };
    run(&mut app, &whole);
    let listed = run(&mut app, &Request::PresetList).presets;
    let entries = listed.and_then(|own| own.presets).expect("a list");
    let own = entries.iter().find(|own| own.name == "one").expect("it");
    assert_eq!(
        (own.kind, own.racks, own.devices.len()),
        (Some(PresetKind::Rack), 1, 3)
    );
    let (mut fit, mut refused) = (0, 0);
    for entry in &entries {
        let rack = Some(1);
        let request = load(
            &entry.name,
            1,
            To {
                rack,
                ..To::default()
            },
        );
        let host = aoto_ipc::PresetHost::Track;
        let mut told = entry.misfits.iter();
        let told = told.find(|own| own.hosts.contains(&host) || own.rack);
        if let Some(told) = told {
            assert_eq!(misfit(&mut app, &request).to_string(), told.reason);
            refused += 1;
        } else {
            run(&mut app, &request);
            assert_eq!(entry.kind, Some(PresetKind::Rack));
            fit += 1;
        }
    }
    assert!(fit == 1 && refused > 5, "{fit} {refused}");
}

/// 画面の「末尾に足す」は、行き先を `none` と書く。何が入るかを、画面は一覧から読む (`src/logic/presetRows.ts` の `misfitIn` と同じ決まり):
/// ラックと、ノートかエフェクトのデバイスの 1 つ。音源とチェーンごとのものは、断られて、何も消さない。
#[test]
fn what_goes_to_the_end_of_a_chain_can_be_read_from_the_list() {
    let work = Workspace::new("end");
    let mut app = work.app(source());
    run(&mut app, &save("one", 1, 1));
    let chord = Command::DeviceInsert {
        track: 1.into(),
        position: 1,
        kind: DeviceKind::Chord,
        chain: None,
    };
    run(&mut app, &Request::dispatch(chord));
    let notes = Request::PresetSave {
        name: "notes".to_owned(),
        track: 1.into(),
        device: Some(1.into()),
        rack: None,
        overwrite: None,
        expected: Expected::NOTHING,
    };
    run(&mut app, &notes);
    let listed = run(&mut app, &Request::PresetList).presets;
    let entries = listed.and_then(|own| own.presets).expect("a list");
    let (mut fit, mut refused) = (0, 0);
    for entry in &entries {
        for (host, at) in [
            (aoto_ipc::PresetHost::Track, HostRef::from(1)),
            (aoto_ipc::PresetHost::Master, HostRef::Master),
        ] {
            let within = |part| {
                let mut all = entry.misfits.iter();
                all.find(|own| own.parts.contains(&part))
            };
            let told = entry
                .misfits
                .iter()
                .find(|own| own.hosts.contains(&host))
                .or_else(|| {
                    within(ChainPart::Notes)
                        .filter(|_| entry.kind != Some(PresetKind::Rack))
                        .and_then(|_| within(ChainPart::Audio))
                });
            let mut request = load(&entry.name, at, To::default());
            if let Request::PresetLoad { chain, .. } = &mut request {
                *chain = Some(aoto_core::ChainPlace::OUTSIDE);
            }
            let before = app.document().clone();
            let had = ids(&project(&app).tracks[0]);
            let goes = app.execute(&request);
            assert_eq!(
                goes.is_ok(),
                told.is_none(),
                "{} {host:?}: {goes:?}",
                entry.name
            );
            if goes.is_ok() {
                let now = ids(&project(&app).tracks[0]);
                assert!(had.iter().all(|id| now.contains(id)), "{}", entry.name);
                run(&mut app, &Request::dispatch(Command::Undo));
                fit += 1;
            } else {
                assert_eq!(app.document(), &before);
                refused += 1;
            }
        }
    }
    assert!(fit > 5 && refused > 5, "{fit} {refused}");
}
