//! ラックのあるチェーンのプリセット。当てると、相手のラックも含めて入れ替わり、同じ表ができ、Undo 1 回で ID まで戻る。

#![cfg(test)]

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Error, LibraryHome, Misfit, Work, Worker};
use aoto_core::strategies::RackSeed;
use aoto_core::{
    ChainPlace, Command, CommandError, Device, DeviceKind, DeviceSettings, HostRef, Project, Rack,
    RackError, RackPlan, Session,
};
use aoto_ipc::{Expected, FailureKind, Request, View};

struct Workspace(PathBuf);

impl Workspace {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("aoto-preset-racks-{name}-{}", std::process::id()));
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

fn save(name: &str, track: impl Into<HostRef>) -> Request {
    Request::PresetSave {
        name: name.to_owned(),
        track: track.into(),
        device: None,
        rack: None,
        overwrite: None,
        expected: Expected::NOTHING,
    }
}

fn load(name: &str, track: impl Into<HostRef>) -> Request {
    Request::PresetLoad {
        name: name.to_owned(),
        track: track.into(),
        position: None,
        replaces: None,
        chain: None,
        expected: Expected::NOTHING,
        replaces_rack: None,
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn project(app: &App) -> Project {
    app.document().session().project().clone()
}

/// `track` (0 始まり) に、`effects` 個のエフェクトだけを並べる。
fn session(track: usize, effects: usize) -> Session {
    let mut session = Session::demo();
    let host = HostRef::from(track + 1);
    let own = session.project().tracks[track].devices.clone();
    for device in own
        .iter()
        .filter(|own| own.kind() != DeviceKind::Instrument)
    {
        let device = device.id.into();
        let gone = Command::DeviceRemove {
            track: host,
            device,
        };
        session.dispatch(&gone).expect("remove");
    }
    let kinds = [DeviceKind::Gain, DeviceKind::Drive, DeviceKind::Filter];
    for (at, kind) in kinds.into_iter().cycle().take(effects).enumerate() {
        let insert = Command::DeviceInsert {
            track: host,
            position: at + 2,
            kind,
            chain: None,
        };
        session.dispatch(&insert).expect("insert");
    }
    session
}

/// ID を除いた、並びと表。
type Look = (Vec<(bool, DeviceSettings)>, Vec<RackPlan>);

fn look(devices: &[Device], racks: &[Rack]) -> Look {
    let own = devices.iter().map(|own| (own.bypassed, own.settings));
    (own.collect(), RackPlan::of(devices, racks))
}

/// 上限まで詰めた表。1 本めが空のラックと、1 本めにすべて入ったラックがある。
fn full() -> Session {
    let mut session = session(1, 15);
    for (first, lanes) in [
        (0, [0, 2, 1, 1]),
        (4, [1, 1, 1, 1]),
        (8, [4, 0, 0, 0]),
        (12, [1, 1, 1, 0]),
    ] {
        let mix = [(-3.7, false), (0.0, true), (6.0, false), (-70.0, true)];
        let seed = RackSeed::of(1, first, &lanes).mixed(&mix).named("並列");
        seed.place(&mut session).expect("rack");
    }
    session
}

/// 相手に何があっても、同じ並びと同じ表になる。1 段で、Undo と Redo は ID まで戻す。一覧は、ラックの数を言う。
#[test]
fn a_chain_with_racks_replaces_everything_but_the_instrument_in_one_step() {
    let work = Workspace::new("whole");
    let mut app = work.app(full());
    run(&mut app, &save("full", 2));
    let own = &project(&app).tracks[1];
    let saved = look(&own.devices, &own.racks);
    assert_eq!((saved.0.len(), saved.1.len()), (16, 4));
    let listed = run(&mut app, &Request::PresetList)
        .presets
        .expect("a report");
    let listed = listed.presets.expect("a list");
    let racks = |name: &str| {
        listed
            .iter()
            .find(|own| own.name == name)
            .map(|own| own.racks)
    };
    assert_eq!(
        (racks("full"), racks("factory:Acid Saw")),
        (Some(4), Some(0))
    );

    let mut onto = session(0, 15);
    for (first, lanes) in [(0, &[2, 3][..]), (5, &[1]), (6, &[1, 1, 1, 1])] {
        RackSeed::of(0, first, lanes)
            .place(&mut onto)
            .expect("rack");
    }
    let mut app = work.app(onto);
    let before = project(&app);
    let depth = app.document().session().undo_depth();
    run(&mut app, &load("full", 1));
    let after = project(&app);
    let now = &after.tracks[0];
    assert_eq!(look(&now.devices, &now.racks), saved);
    assert_eq!(now.devices[0].id, before.tracks[0].devices[0].id);
    let old = |own: &Rack| before.tracks[0].racks.iter().any(|old| old.id == own.id);
    assert!(!now.racks.iter().any(old));
    assert_eq!(app.document().session().undo_depth(), depth + 1);
    run(&mut app, &Request::dispatch(Command::Undo));
    assert_eq!(project(&app), before);
    run(&mut app, &Request::dispatch(Command::Redo));
    assert_eq!(project(&app), after);
    // ラックのないものを当てれば、ラックもなくなる。
    run(&mut app, &load("factory:Acid Saw", 1));
    assert_eq!(project(&app).tracks[0].racks, []);
}

/// チェーンのプリセットは、ラックのチェーンには入らない。そのわけは、チェーンのことも言う。
#[test]
fn a_chain_preset_does_not_go_into_a_chain_of_a_rack() {
    let work = Workspace::new("inside");
    let mut app = work.app(full());
    run(&mut app, &save("full", 2));
    let before = app.document().clone();
    let mut request = load("full", 2);
    let Request::PresetLoad { chain, .. } = &mut request else {
        panic!("a load")
    };
    *chain = Some(ChainPlace::Within {
        rack: 1.into(),
        chain: 2.into(),
    });
    let error = app.execute(&request).expect_err("refused");
    assert_eq!(app.document(), &before);
    let Error::PresetMisfit { why, .. } = error else {
        panic!("{error}")
    };
    assert_eq!(why, Misfit::WholeChain);
    assert!(why.to_string().ends_with("no chain of a rack"));
}

/// 読んでいるあいだに、消されるラックの名前・音量・ミュートが変わったら、当てない。デバイスのプリセットは、それらを消さないので当てる。
#[test]
fn a_load_does_not_overwrite_the_mix_of_a_rack_that_changed_while_it_was_read() {
    let work = Workspace::new("mix");
    let (track, rack, chain) = (HostRef::from(2), 1.into(), 2.into());
    let changes = [
        Command::RackChainSetGain {
            track,
            rack,
            chain,
            gain_db: -6.0,
        },
        Command::RackChainSetMute {
            track,
            rack,
            chain,
            muted: false,
        },
        Command::RackChainRename {
            track,
            rack,
            chain,
            name: "x".to_owned(),
        },
        Command::MacroAdd {
            track,
            rack,
            name: None,
        },
    ];
    let mut device = load("factory:Wide Room", 2);
    let Request::PresetLoad { replaces, .. } = &mut device else {
        panic!("a load")
    };
    *replaces = Some(2.into());
    for (request, lands) in [(load("factory:Acid Saw", 2), false), (device, true)] {
        for change in &changes {
            let (mut app, works) = work.working(full());
            run(&mut app, &request);
            let finished = works.recv().expect("work").run();
            run(&mut app, &Request::dispatch(change.clone()));
            let before = project(&app);
            let outcome = app.execute(finished);
            assert_eq!(outcome.is_ok(), lands, "{change:?}");
            if let Err(error) = outcome {
                assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
                assert_eq!(project(&app), before);
            }
        }
    }
}

/// マクロのあるラックは、チェーンのプリセットにならない: 黙ってマクロを落とさず、わけと、代わりにできることを言う。デバイス 1 つの保存と、
/// マクロのあるチェーンを置き換えるのは、できる。Undo は、マクロも ID まで戻す。
#[test]
fn macros_are_never_dropped_silently_when_a_chain_is_saved() {
    let work = Workspace::new("macros");
    let mut own = session(1, 4);
    // マクロは 2 つめのラックにだけある。
    for seed in [
        RackSeed::of(1, 0, &[1]),
        RackSeed::of(1, 1, &[2]).turned(&[2, 0]),
    ] {
        seed.place(&mut own).expect("rack");
    }
    let mut app = work.app(own);
    let before = app.document().clone();
    let rack = project(&app).tracks[1].racks[1].id;
    let error = app.execute(&save("turned", 2)).expect_err("refused");
    let why = RackError::MacrosInChainPreset { rack };
    assert!(
        matches!(&error, Error::Command(CommandError::Rack(own)) if *own == why),
        "{error}"
    );
    assert!(error.to_string().contains("save the devices"), "{error}");
    assert_eq!(app.document(), &before);

    let mut one = save("one", 2);
    let Request::PresetSave { device, .. } = &mut one else {
        panic!("a save")
    };
    *device = Some(3.into());
    run(&mut app, &one);
    let listed = run(&mut app, &Request::PresetList).presets.expect("report");
    let listed = listed.presets.expect("a list");
    assert!(listed.iter().any(|own| own.name == "one"));
    assert!(!listed.iter().any(|own| own.name == "turned"));

    let before = project(&app);
    run(&mut app, &load("factory:Acid Saw", 2));
    assert_eq!(project(&app).tracks[1].racks, []);
    run(&mut app, &Request::dispatch(Command::Undo));
    assert_eq!(project(&app), before);

    // `macro-add` で足しただけの、先のないマクロも同じ。消せば、保存できる。
    let mut own = session(1, 4);
    RackSeed::of(1, 0, &[1]).place(&mut own).expect("rack");
    let mut app = work.app(own);
    let rack = project(&app).tracks[1].racks[0].id;
    let add = Command::MacroAdd {
        track: 2.into(),
        rack: 1.into(),
        name: None,
    };
    run(&mut app, &Request::dispatch(add));
    let error = app.execute(&save("added", 2)).expect_err("refused");
    let why = RackError::MacrosInChainPreset { rack };
    assert!(
        matches!(&error, Error::Command(CommandError::Rack(own)) if *own == why),
        "{error}"
    );
    run(&mut app, &Request::dispatch(Command::Undo));
    run(&mut app, &save("added", 2));
}
