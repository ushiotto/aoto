//! プリセットの依頼。当てるのは Undo 1 回で ID まで戻る 1 つの編集で、当てられなければ何も変わらない。
//! ライブラリの依頼は、プロジェクトを変えない。長いところは、依頼の外で進む。

#![cfg(test)]

use std::ffi::OsStr;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Error, LibraryHome, Misfit, ProjectFile, Stopped, Work, Worker};
use aoto_core::strategies::RackSeed;
use aoto_core::{
    AssetSource, Automated, Automation, ChainError, ChainPart, Command, CommandError, Device,
    DeviceKind, DeviceRef, DeviceSettings, EnvelopePoint, EnvelopeTargetRef, HostRef, LfoError,
    LfoRate, LfoShape, LineHome, MapTargetRef, MixParam, ParamId, ParamValue, PointShape, Project,
    RackError, Range, Session, MAX_ASSETS, MAX_LFOS_PER_TRACK,
};
use aoto_file::library::LibraryError;
use aoto_file::removal::Permit;
use aoto_file::{AssetError, Dir, Disk, FileError, Files, Replace};
use aoto_ipc::{
    Expected, FailureKind, JobKind, PresetDone, PresetEntry, PresetHost, PresetKind, PresetSeen,
    PresetState, Request, View,
};

const ANY: Expected = Expected::NOTHING;

struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("aoto-presets-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        Self { dir }
    }

    fn home(&self) -> LibraryHome {
        LibraryHome::chosen_in(&self.dir.join("library.json"), self.dir.join("library"))
    }

    fn app(&self) -> App {
        App::with_recovery(Session::demo(), &self.dir.join("recovery"), |_| {})
            .with_library(Ok(self.home()))
    }

    /// 仕事を、手で進めるアプリ。
    fn working(&self) -> (App, Receiver<Work>) {
        let (sender, works) = channel();
        (self.app().with_worker(Queue(sender)), works)
    }

    /// 取り込める音声ファイル。
    fn wav(&self) -> PathBuf {
        let mut out = b"RIFF\x88\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x64\0\0\0".to_vec();
        out.resize(out.len() + 100, 7);
        let path = self.dir.join("tone.wav");
        std::fs::write(&path, out).expect("wav");
        path
    }

    /// `dir` より下にある音声ファイルの数。
    fn wavs(&self, dir: &str) -> usize {
        let mut todo = vec![self.dir.join(dir)];
        let mut found = 0;
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                } else if path.extension() == Some(OsStr::new("wav")) {
                    found += 1;
                }
            }
        }
        found
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Queue(Sender<Work>);

impl Worker for Queue {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

fn save(name: &str, track: impl Into<HostRef>, device: Option<usize>) -> Request {
    Request::PresetSave {
        name: name.to_owned(),
        track: track.into(),
        device: device.map(Into::into),
        rack: None,
        overwrite: None,
        expected: ANY,
    }
}

fn load(name: &str, track: impl Into<HostRef>) -> Request {
    load_at(name, track, None, None)
}

fn load_at(
    name: &str,
    track: impl Into<HostRef>,
    position: Option<usize>,
    replaces: Option<usize>,
) -> Request {
    Request::PresetLoad {
        name: name.to_owned(),
        track: track.into(),
        position,
        replaces: replaces.map(Into::into),
        expected: ANY,
        chain: None,
        replaces_rack: None,
    }
}

fn delete(name: &str, seen: PresetSeen) -> Request {
    Request::PresetDelete {
        name: name.to_owned(),
        seen,
        expected: ANY,
    }
}

/// いま並ぶ `name` のしるし。
fn seen(app: &mut App, name: &str) -> PresetSeen {
    let listed = run(app, &Request::PresetList).presets;
    let mut presets = listed
        .and_then(|it| it.presets)
        .expect("a list")
        .into_iter();
    let entry = presets.find(|it| it.name == name).expect("listed");
    entry.seen.expect("one's own")
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn edit(app: &mut App, command: Command) {
    run(app, &Request::dispatch(command));
}

fn insert(app: &mut App, track: usize, position: usize, kind: DeviceKind) {
    let track = track.into();
    edit(
        app,
        Command::DeviceInsert {
            track,
            position,
            kind,
            chain: None,
        },
    );
}

fn project(app: &App) -> Project {
    app.document().session().project().clone()
}

fn kinds(devices: &[Device]) -> Vec<DeviceKind> {
    devices.iter().map(Device::kind).collect()
}

/// 何も変えずに断られること。返すのは、当てられない理由。
fn misfit(app: &mut App, request: &Request) -> Misfit {
    let before = app.document().clone();
    let error = app.execute(request).expect_err("refused");
    assert_eq!(app.document(), &before);
    match error {
        Error::PresetMisfit { why, .. } => why,
        other => panic!("{request:?}: {other}"),
    }
}

fn done(view: &View) -> PresetDone {
    let report = view.presets.as_ref().expect("a report");
    report.done.clone().expect("something was done")
}

#[test]
fn the_library_requests_leave_the_project_alone() {
    let work = Workspace::new("library");
    let mut app = work.app();
    let before = app.document().clone();
    let sequence = run(&mut app, &Request::Show).sequence;
    let saved = run(&mut app, &save("One", 1, None));
    assert_eq!(saved.sequence, sequence + 1);
    run(&mut app, &save("Two", 2, Some(1)));
    let rename = Request::PresetRename {
        from: "Two".to_owned(),
        seen: seen(&mut app, "Two"),
        to: "Three".to_owned(),
        expected: ANY,
    };
    run(&mut app, &rename);
    let listed = run(&mut app, &Request::PresetList);
    let report = listed.presets.expect("a report");
    let own = report.presets.expect("a list");
    let own: Vec<_> = own
        .iter()
        .filter(|it| !it.name.starts_with("factory:"))
        .collect();
    assert_eq!(
        own.iter()
            .map(|it| (it.name.as_str(), it.kind, it.state))
            .collect::<Vec<_>>(),
        [
            ("One", Some(PresetKind::Chain), PresetState::Ready),
            ("Three", Some(PresetKind::Device), PresetState::Ready)
        ]
    );
    assert_eq!(own[0].devices, kinds(&project(&app).tracks[0].devices));
    let three = seen(&mut app, "Three");
    let gone = run(&mut app, &delete("Three", three));
    let name = "Three".to_owned();
    assert_eq!(
        done(&gone),
        PresetDone::Deleted {
            name,
            left_sound: None
        }
    );
    assert_eq!(app.document(), &before);
    // あとの答えには、もう載らない。
    assert_eq!(run(&mut app, &Request::Show).presets, None);
}

/// ライブラリ A で見たプリセットへの依頼が、替わった先の B の、同じ名前・同じ設定のものには届かない。A に戻せば、届く。
#[test]
fn what_was_seen_in_one_library_never_reaches_the_same_name_in_another() {
    let work = Workspace::new("two-libraries");
    let mut app = work.app();
    run(&mut app, &save("Warm", 1, None));
    let in_a = seen(&mut app, "Warm");
    let choose = |folder: Option<&str>| Request::LibrarySet {
        folder: folder.map(|folder| work.dir.join(folder)),
        expected: ANY,
    };
    run(&mut app, &choose(Some("other")));
    run(&mut app, &save("Warm", 1, None));
    let in_b = seen(&mut app, "Warm");
    assert_ne!(in_a, in_b);
    let replace = |overwrite: PresetSeen| Request::PresetSave {
        name: "Warm".to_owned(),
        track: 2.into(),
        device: None,
        rack: None,
        overwrite: Some(overwrite),
        expected: ANY,
    };
    let rename = Request::PresetRename {
        from: "Warm".to_owned(),
        seen: in_a.clone(),
        to: "Cold".to_owned(),
        expected: ANY,
    };
    for request in [delete("Warm", in_a.clone()), rename, replace(in_a.clone())] {
        let error = app.execute(&request).expect_err("not what was seen");
        let refusal = aoto_app::refusal(&error);
        assert_eq!(refusal.kind, FailureKind::Rejected, "{error}");
        assert!(refusal.message.contains("not the one"), "{error}");
        assert_eq!(seen(&mut app, "Warm"), in_b);
    }
    run(&mut app, &choose(None));
    run(&mut app, &replace(in_a.clone()));
    app.execute(&delete("Warm", in_a)).expect_err("replaced");
    let now = seen(&mut app, "Warm");
    run(&mut app, &delete("Warm", now));
    run(&mut app, &choose(Some("other")));
    assert_eq!(seen(&mut app, "Warm"), in_b);
}

#[test]
fn loading_a_chain_is_one_edit_that_undo_and_redo_restore_to_the_ids() {
    let work = Workspace::new("undo");
    let mut app = work.app();
    insert(&mut app, 2, 1, DeviceKind::Arpeggiator);
    let last = project(&app).tracks[1].devices.len();
    edit(
        &mut app,
        Command::DeviceSetBypass {
            track: 2.into(),
            device: last.into(),
            bypassed: true,
        },
    );
    run(&mut app, &save("bass", 2, None));
    let saved = project(&app).tracks[1].devices.clone();
    // 当てる先: 音源と、エフェクト 1 つに、割り当てがある。
    let instrument = project(&app).tracks[0].devices[0];
    for (cc, device, param) in [
        ("1/cc/1", 1_usize, ParamId::SmpGainDb),
        (
            "1/cc/2",
            2,
            project(&app).tracks[0].devices[1].kind().params()[0],
        ),
    ] {
        let target = MapTargetRef::DeviceParam {
            track: 1.into(),
            device: device.into(),
            param,
        };
        let source = cc.parse().expect("source");
        edit(&mut app, Command::MappingAdd { source, target });
    }
    let before = project(&app);
    let depth = app.document().session().undo_depth();
    let view = run(&mut app, &load("bass", 1));
    let after = project(&app);
    assert_eq!(app.document().session().undo_depth(), depth + 1);
    let now = &after.tracks[0].devices;
    let plain = |devices: &[Device]| -> Vec<_> {
        devices
            .iter()
            .map(|own| (own.bypassed, own.settings))
            .collect()
    };
    assert_eq!(plain(now), plain(&saved));
    for own in now
        .iter()
        .filter(|own| own.kind() != DeviceKind::Instrument)
    {
        assert!(before
            .chains()
            .all(|(_, chain)| chain.iter().all(|old| old.id != own.id)));
    }
    assert!(
        now.iter().any(|own| own.id == instrument.id),
        "the instrument stays"
    );
    assert_eq!(after.mappings.len(), 1, "a mapping goes with its device");
    // 消えたほうだけを、答えが言う。音源のものは残る。
    let told = &view.aftermath.dropped_mappings;
    let told: Vec<_> = told.iter().map(|own| (&own.source, own.target)).collect();
    let gone = &before.mappings[1];
    assert_eq!(told, [(&gone.source, gone.target)]);
    edit(&mut app, Command::Undo);
    assert_eq!(project(&app), before);
    edit(&mut app, Command::Redo);
    assert_eq!(project(&app), after);
}

#[test]
fn a_load_says_how_many_envelopes_went_with_the_devices_and_undo_restores_them() {
    let work = Workspace::new("envelopes");
    let mut app = work.app();
    run(&mut app, &save("chain", 1, None));
    run(&mut app, &save("effect", 1, Some(2)));
    let removed = |view: &View| match done(view) {
        PresetDone::Loaded {
            envelopes_removed, ..
        } => envelopes_removed,
        other => panic!("{other:?}"),
    };
    for scene in [1_usize, 2] {
        if project(&app).tracks[0].clips[scene - 1].is_none() {
            edit(
                &mut app,
                Command::ClipSet {
                    track: 1.into(),
                    scene: scene.into(),
                    name: "clip".into(),
                },
            );
        }
    }
    for home in [LineHome::Clip(1.into()), 2.into(), LineHome::Song] {
        // パンのもの (残る) と、エフェクト 2 つのもの (抜ければ消える)。
        let pan = (
            EnvelopeTargetRef::TrackMix {
                param: MixParam::Pan,
            },
            ParamValue::Number(0.0),
        );
        let devices = project(&app).tracks[0].devices.clone();
        let effects = (1..).zip(&devices).skip(1).take(2).map(|(device, own)| {
            let moves = |param: &&ParamId| param.descriptor().automation != Automation::Never;
            let param = *own.kind().params().iter().find(moves).expect("a parameter");
            let device = DeviceRef::Position(device);
            let value = own.settings.get(param).expect("value");
            (EnvelopeTargetRef::DeviceParam { device, param }, value)
        });
        for (target, value) in std::iter::once(pan).chain(effects) {
            let (beat, shape) = (0.0, PointShape::Hold);
            edit(
                &mut app,
                Command::EnvelopeSet {
                    track: 1.into(),
                    scene: home,
                    target,
                    points: vec![EnvelopePoint { beat, value, shape }],
                },
            );
        }
    }
    let before = project(&app);
    let count = |app: &App| -> Vec<usize> {
        let clips = &project(app).tracks[0].clips[..2];
        let clips = clips.iter().flatten();
        let song = project(app).tracks[0].lines.len();
        clips
            .map(|clip| clip.envelopes.len())
            .chain([song])
            .collect()
    };
    assert_eq!(count(&app), [3, 3, 3]);
    for (request, gone, left) in [
        (load("chain", 1), 6, [1, 1, 1]),
        (load_at("effect", 1, None, Some(2)), 3, [2, 2, 2]),
        (load("effect", 1), 0, [3, 3, 3]),
    ] {
        let view = run(&mut app, &request);
        assert_eq!(removed(&view), gone, "{request:?}");
        assert_eq!(count(&app), left, "{request:?}");
        let after = project(&app);
        edit(&mut app, Command::Undo);
        assert_eq!(project(&app), before, "the devices and their envelopes");
        edit(&mut app, Command::Redo);
        assert_eq!(project(&app), after);
        edit(&mut app, Command::Undo);
    }
}

#[test]
fn a_device_goes_to_the_end_of_its_part_to_a_position_or_in_place_of_another() {
    let work = Workspace::new("place");
    let mut app = work.app();
    insert(&mut app, 2, 1, DeviceKind::Scale);
    run(&mut app, &save("scale", 2, Some(1)));
    run(&mut app, &save("sound", 2, Some(2)));
    let chain = |app: &App| kinds(&project(app).tracks[0].devices);
    let mut wanted = chain(&app);
    run(&mut app, &load("factory:Wide Room", 1));
    wanted.push(DeviceKind::Reverb);
    assert_eq!(chain(&app), wanted);
    run(&mut app, &load("scale", 1));
    wanted.insert(0, DeviceKind::Scale);
    assert_eq!(chain(&app), wanted);
    run(&mut app, &load_at("factory:Dub Delay", 1, Some(3), None));
    wanted.insert(2, DeviceKind::Delay);
    assert_eq!(chain(&app), wanted);
    run(&mut app, &load_at("factory:Wide Room", 1, None, Some(3)));
    wanted[2] = DeviceKind::Reverb;
    assert_eq!(chain(&app), wanted);
    // 音源は、入れ替えずに設定する。もう同じ設定なら、Undo の段は増えない。
    let id = project(&app).tracks[0].devices[1].id;
    run(&mut app, &load_at("sound", 1, None, Some(2)));
    let project_now = project(&app);
    assert_eq!(project_now.tracks[0].devices[1].id, id);
    assert_eq!(
        project_now.tracks[0].instrument(),
        project_now.tracks[1].instrument()
    );
    let revision = app.document().session().revision();
    run(&mut app, &load("sound", 1));
    assert_eq!(app.document().session().revision(), revision);
}

#[test]
fn a_preset_that_does_not_fit_is_refused_and_changes_nothing() {
    let work = Workspace::new("misfit");
    let mut app = work.app();
    let master = HostRef::Master;
    run(&mut app, &save("master", master, None));
    insert(&mut app, 2, 1, DeviceKind::Chord);
    run(&mut app, &save("chord", 2, Some(1)));
    run(&mut app, &save("sound", 2, Some(2)));
    let app = &mut app;
    assert_eq!(
        misfit(app, &load("factory:Deep Kick", master)),
        Misfit::NoInstrumentHere
    );
    assert_eq!(
        misfit(app, &load("sound", master)),
        Misfit::NoInstrumentHere
    );
    assert_eq!(misfit(app, &load("master", 1)), Misfit::NeedsInstrument);
    for (position, replaces) in [(Some(1), None), (None, Some(2))] {
        let request = load_at("factory:Deep Kick", 1, position, replaces);
        assert_eq!(misfit(app, &request), Misfit::WholeChain);
        let request = load_at("sound", 1, position, replaces);
        assert_eq!(misfit(app, &request), Misfit::InstrumentIsFixed);
    }
    let both = load_at("factory:Wide Room", 1, Some(2), Some(2));
    assert_eq!(misfit(app, &both), Misfit::TwoPlaces);
    let no_notes = Misfit::Refused(ChainError::NoPlaceForNotes.into());
    assert_eq!(misfit(app, &load("chord", master)), no_notes);
    // ノートのデバイスは音源の前、エフェクトは後ろ。互いの場所には入らない。
    let effect_for_notes = load_at("factory:Wide Room", 2, None, Some(1));
    assert_eq!(misfit(app, &effect_for_notes), Misfit::OtherPart);
    for replaces in [2, 3] {
        let request = load_at("chord", 2, None, Some(replaces));
        assert_eq!(misfit(app, &request), Misfit::OtherPart);
    }
    let early = load_at("factory:Wide Room", 1, Some(1), None);
    assert!(matches!(
        misfit(app, &early),
        Misfit::Refused(CommandError::Chain(ChainError::NoSuchPosition { .. }))
    ));
    while app.execute(&load("factory:Master Ceiling", 1)).is_ok() {}
    let full = Misfit::Refused(ChainError::Full.into());
    assert_eq!(misfit(app, &load("factory:Master Ceiling", 1)), full);
    // 満杯でも、入れ替えとチェーンごとの置き換えはできる。
    run(app, &load_at("factory:Wide Room", 1, None, Some(3)));
    run(app, &load("factory:Hard Kick", 1));
    let before = app.document().clone();
    for request in [load("factory:Wide Room", 99), save("x", 1, Some(99))] {
        assert!(matches!(app.execute(&request), Err(Error::Command(_))));
    }
    assert!(matches!(
        app.execute(&load("nothing", 1)),
        Err(Error::Library(LibraryError::NoSuchPreset { .. }))
    ));
    assert_eq!(app.document(), &before);
}

/// ラックの中の 1 つの保存と、ラックの外への挿入と置き換えは、ラックを変えない。中へは、チェーンを言わなければ入らない。
#[test]
fn a_device_preset_outside_a_rack_leaves_the_rack_alone() {
    let work = Workspace::new("racks");
    let mut app = with_racks(&work);
    let app = &mut app;
    let held = project(app).tracks[0].racks.clone();
    let into = misfit(app, &load_at("factory:Wide Room", 1, Some(3), None));
    assert!(matches!(
        into,
        Misfit::Refused(CommandError::Rack(RackError::Inside { .. }))
    ));
    run(app, &save("inside", 1, Some(2)));
    run(app, &load("inside", 1));
    run(app, &load_at("factory:Wide Room", 1, None, Some(4)));
    assert_eq!(project(app).tracks[0].racks, held);
}

/// トラック 1 の 2 と 3 番めが、1 つのラックの 2 本のチェーン。マスターのただ 1 つのデバイスも、ラックの中。
fn with_racks(work: &Workspace) -> App {
    let mut session = Session::demo();
    let insert = Command::DeviceInsert {
        track: HostRef::Master,
        position: 1,
        kind: DeviceKind::Gain,
        chain: None,
    };
    session.dispatch(&insert).expect("insert");
    let tracks = session.project().tracks.len();
    for seed in [RackSeed::of(0, 0, &[1, 1]), RackSeed::of(tracks, 0, &[1])] {
        seed.place(&mut session).expect("rack");
    }
    App::with_recovery(session, &work.dir.join("recovery"), |_| {}).with_library(Ok(work.home()))
}

/// ラックごと、チェーンごとの、中のデバイスの番号 (1 始まり)。ID が同じことも見る。
fn members(racks: &[aoto_core::Rack], devices: &[aoto_core::Device]) -> Vec<Vec<usize>> {
    let place = |id| devices.iter().position(|own| own.id == id).expect("there") + 1;
    let chains = racks.iter().flat_map(|rack| &rack.chains);
    chains
        .map(|own| own.devices.iter().map(|id| place(*id)).collect())
        .collect()
}

fn load_into(name: &str, track: impl Into<HostRef>, position: Option<usize>, at: &str) -> Request {
    let mut request = load_at(name, track, position, None);
    let Request::PresetLoad { chain, .. } = &mut request else {
        panic!("a load")
    };
    *chain = Some(at.parse().expect("a chain"));
    request
}

/// ラックの中のデバイスも置き換えられる: 同じチェーンの同じ場所に入り、ラックは残り、Undo 1 回で戻る。ラックにただ 1 つのものでも。
#[test]
fn a_device_in_a_rack_gives_its_place_to_a_preset() {
    let work = Workspace::new("racks-replace");
    let mut app = with_racks(&work);
    let app = &mut app;
    let before = project(app);
    for (host, device) in [
        (HostRef::from(1), 2),
        (HostRef::from(1), 3),
        (HostRef::Master, 1),
    ] {
        run(app, &load_at("factory:Wide Room", host, None, Some(device)));
        let now = project(app);
        let (was, own) = match host {
            HostRef::Master => (
                (&before.master.devices, &before.master.racks),
                (&now.master.devices, &now.master.racks),
            ),
            HostRef::Track(_) => (
                (&before.tracks[0].devices, &before.tracks[0].racks),
                (&now.tracks[0].devices, &now.tracks[0].racks),
            ),
        };
        assert_eq!(
            members(own.1, own.0),
            members(was.1, was.0),
            "{host:?} {device}"
        );
        assert_eq!(own.1[0].id, was.1[0].id);
        assert_eq!(own.0.len(), was.0.len());
        assert_eq!(own.0[device - 1].kind(), DeviceKind::Reverb);
        assert_ne!(own.0[device - 1].id, was.0[device - 1].id);
        edit(app, Command::Undo);
        assert_eq!(project(app), before);
    }
}

#[test]
fn a_device_preset_goes_straight_into_a_chain() {
    let work = Workspace::new("racks-into");
    let mut app = with_racks(&work);
    let app = &mut app;
    let lanes = |app: &App| {
        let track = &project(app).tracks[0];
        members(&track.racks, &track.devices)
    };
    // 位置を省けば、そのチェーンの末尾。
    run(app, &load_into("factory:Wide Room", 1, None, "1.1"));
    assert_eq!(lanes(app), [vec![2, 3], vec![4]]);
    run(app, &load_into("factory:Wide Room", 1, Some(4), "1.2"));
    assert_eq!(lanes(app), [vec![2, 3], vec![4, 5]]);
    run(app, &load_into("factory:Wide Room", 1, Some(2), "none"));
    assert_eq!(lanes(app), [vec![3, 4], vec![5, 6]]);
    let beyond = misfit(app, &load_into("factory:Wide Room", 1, Some(2), "1.2"));
    assert!(
        beyond.to_string().contains("use a position from 5 to 7"),
        "{beyond}"
    );
    let mut both = load_into("factory:Wide Room", 1, None, "1.1");
    if let Request::PresetLoad { replaces, .. } = &mut both {
        *replaces = Some(3.into());
    }
    assert_eq!(misfit(app, &both), Misfit::TwoPlaces);
    run(app, &save("whole", 2, None));
    assert_eq!(
        misfit(app, &load_into("whole", 2, None, "none")),
        Misfit::WholeChain
    );
    // 音源は挿すものではないので、行き先も選べない。
    run(app, &save("sound", 2, Some(1)));
    assert_eq!(
        misfit(app, &load_into("sound", 2, None, "none")),
        Misfit::InstrumentIsFixed
    );
    let before = app.document().clone();
    let gone = app.execute(&load_into("factory:Wide Room", 1, None, "1.3"));
    assert!(matches!(
        gone,
        Err(Error::Command(CommandError::NoSuchRackChain { .. }))
    ));
    assert_eq!(app.document(), &before);
}

/// 並べた答えが言う、`host` に当てられない理由。`replaces` は、置き換えるデバイスの部分。
fn listed_misfit(
    entry: &PresetEntry,
    host: PresetHost,
    replaces: Option<ChainPart>,
) -> Option<&str> {
    let on = entry.misfits.iter().find(|it| it.hosts.contains(&host));
    let instead = |part| entry.misfits.iter().find(|it| it.parts.contains(&part));
    let found = on.or_else(|| replaces.and_then(instead));
    found.map(|it| it.reason.as_str())
}

#[test]
fn the_list_says_where_a_preset_does_not_fit_with_the_words_of_the_load() {
    let work = Workspace::new("fits");
    let mut app = work.app();
    // トラックの役割を 1 つずつと、マスター。どれにもエフェクトがあり、音源のあるトラックにはノートのデバイスもある。
    let tracks = project(&app).tracks.len();
    let name = || "x".to_owned();
    edit(&mut app, Command::AudioTrackAdd { name: name() });
    edit(&mut app, Command::ReturnAdd { name: name() });
    edit(&mut app, Command::GroupAdd { name: name() });
    insert(&mut app, 1, 1, DeviceKind::Chord);
    let hosts = [
        (PresetHost::Track, HostRef::from(1)),
        (PresetHost::Audio, (tracks + 1).into()),
        (PresetHost::Return, (tracks + 2).into()),
        (PresetHost::Group, (tracks + 3).into()),
        (PresetHost::Master, HostRef::Master),
    ];
    for (_, track) in &hosts[1..] {
        let (track, kind) = (*track, DeviceKind::Gain);
        let position = 1;
        edit(
            &mut app,
            Command::DeviceInsert {
                track,
                position,
                kind,
                chain: None,
            },
        );
    }
    run(&mut app, &save("playing chain", 1, None));
    run(&mut app, &save("plain chain", HostRef::Master, None));
    run(&mut app, &save("notes", 1, Some(1)));
    run(&mut app, &save("instrument", 1, Some(2)));
    run(&mut app, &save("effect", 1, Some(3)));
    let listed = run(&mut app, &Request::PresetList).presets;
    let entries = listed.and_then(|it| it.presets).expect("a list");
    let (mut fit, mut refused) = (0, 0);
    for entry in &entries {
        for (host, at) in hosts {
            let devices = match host {
                PresetHost::Track => project(&app).tracks[0].devices.clone(),
                _ => vec![project(&app).tracks[0].devices[2]],
            };
            let parts = (1..).zip(&devices).map(|(n, own)| (n, own.kind().part()));
            let places = std::iter::once(None).chain(parts.map(Some));
            for place in places.collect::<Vec<_>>() {
                let request = load_at(&entry.name, at, None, place.map(|(n, _)| n));
                let told = listed_misfit(entry, host, place.map(|(_, part)| part));
                let before = app.document().clone();
                match app.execute(&request) {
                    Ok(_) => {
                        assert_eq!(told, None, "{request:?}");
                        fit += 1;
                        if app.document() != &before {
                            edit(&mut app, Command::Undo);
                        }
                    }
                    Err(Error::PresetMisfit { why, .. }) => {
                        assert_eq!(told, Some(why.to_string().as_str()), "{request:?}");
                        refused += 1;
                    }
                    Err(other) => panic!("{request:?}: {other}"),
                }
            }
        }
    }
    assert!(fit > 20 && refused > 20, "{fit} {refused}");
}

/// 画面は、ラックのチェーンに足す欄で、エフェクトと入れ替えられないものを、当てられないものとして出す。断られるものと、過不足なく同じ。
#[test]
fn what_goes_into_a_chain_of_a_rack_is_what_could_take_the_place_of_an_effect() {
    let work = Workspace::new("fits-into");
    let mut app = with_racks(&work);
    insert(&mut app, 1, 1, DeviceKind::Chord);
    run(&mut app, &save("notes", 1, Some(1)));
    run(&mut app, &save("instrument", 1, Some(2)));
    run(&mut app, &save("effect", 1, Some(3)));
    run(&mut app, &save("playing chain", 2, None));
    edit(&mut app, Command::ReturnAdd { name: "x".into() });
    let bus = project(&app).tracks.len();
    run(&mut app, &save("plain chain", bus, None));
    let listed = run(&mut app, &Request::PresetList).presets;
    let entries = listed.and_then(|it| it.presets).expect("a list");
    let (mut fit, mut refused) = (0, 0);
    for entry in &entries {
        for (host, at) in [
            (PresetHost::Track, HostRef::from(1)),
            (PresetHost::Master, HostRef::Master),
        ] {
            let told = listed_misfit(entry, host, Some(ChainPart::Audio));
            let before = app.document().clone();
            let goes = app
                .execute(&load_into(&entry.name, at, None, "1.1"))
                .is_ok();
            assert_eq!(goes, told.is_none(), "{} {host:?}", entry.name);
            if goes {
                fit += 1;
                edit(&mut app, Command::Undo);
            } else {
                assert_eq!(app.document(), &before);
                refused += 1;
            }
        }
    }
    assert!(fit > 5 && refused > 5, "{fit} {refused}");
}

#[test]
fn a_preset_that_cannot_be_read_says_no_place_and_one_without_its_sound_still_does() {
    let work = Workspace::new("fits-state");
    let mut app = work.app();
    sampled(&work, &mut app);
    std::fs::remove_dir_all(work.dir.join("library/sounds")).expect("sounds");
    std::fs::write(work.dir.join("library/presets/broken.aotopreset"), "x").expect("write");
    let listed = run(&mut app, &Request::PresetList).presets;
    let entries = listed.and_then(|it| it.presets).expect("a list");
    let named = |name: &str| entries.iter().find(|it| it.name == name).expect("listed");
    assert_eq!(named("broken").misfits, []);
    let tone = named("sampled");
    assert_eq!(tone.state, PresetState::SoundMissing);
    assert_eq!(listed_misfit(tone, PresetHost::Track, None), None);
    assert!(listed_misfit(tone, PresetHost::Master, None).is_some());
}

/// #186: 一覧が言うのは、確かめたことだけ。長さしか見ていないうちはそう言い、当てて分かったことは、ファイルが変わるまで覚えておく。
#[test]
fn the_list_says_how_far_a_sound_was_checked_and_forgets_it_when_the_file_changes() {
    let work = Workspace::new("checked");
    let mut app = work.app();
    sampled(&work, &mut app);
    let told = |app: &mut App| {
        let listed = run(app, &Request::PresetList).presets;
        let entries = listed.and_then(|it| it.presets).expect("a list");
        let entry = entries.iter().find(|it| it.name == "sampled");
        let entry = serde_json::to_value(entry.expect("listed")).expect("json");
        let text = |key: &str| entry[key].as_str().unwrap_or("-").to_owned();
        (text("state"), text("sound_checked"))
    };
    let is = |state: &str, checked: &str| (state.to_owned(), checked.to_owned());
    // フォルダには、排他のファイルもある。
    let mut sounds = std::fs::read_dir(work.dir.join("library/sounds"))
        .expect("sounds")
        .map(|entry| entry.expect("entry").path());
    let file = sounds
        .find(|path| path.extension().is_some_and(|own| own == "wav"))
        .expect("a sound");
    let whole = std::fs::read(&file).expect("read");
    let put = |bytes: &[u8]| {
        // 名前を付け替えて置く: 時刻の細かさによらず、別のファイルになる。
        let beside = file.with_extension("new");
        std::fs::write(&beside, bytes).expect("write");
        std::fs::rename(beside, &file).expect("place");
    };
    assert_eq!(told(&mut app), is("ready", "length"));
    run(&mut app, &load("sampled", 1));
    assert_eq!(told(&mut app), is("ready", "content"));
    // 長さが同じで、中身が違う。
    let mut wrong = whole.clone();
    *wrong.last_mut().expect("a byte") ^= 1;
    put(&wrong);
    assert_eq!(
        told(&mut app),
        is("ready", "length"),
        "前の結果を使い続けた"
    );
    for _ in 0..2 {
        let before = app.document().clone();
        app.execute(&load("sampled", 1)).expect_err("damaged");
        assert_eq!(app.document(), &before);
        assert_eq!(told(&mut app), is("sound_damaged", "content"));
    }
    // 直せば、また分からないところから。
    put(&whole);
    assert_eq!(told(&mut app), is("ready", "length"));
    run(&mut app, &load("sampled", 1));
    // 長さが違うことは、読まなくても分かる。
    put(&whole[..whole.len() - 2]);
    assert_eq!(told(&mut app), is("sound_damaged", "length"));
    // ヘッダーが壊れていれば、そこで読むのをやめる。終わりまで読んだとは言わない。
    let mut headless = whole.clone();
    headless[0] ^= 1;
    put(&headless);
    assert_eq!(told(&mut app), is("ready", "length"));
    app.execute(&load("sampled", 1)).expect_err("no header");
    assert_eq!(told(&mut app), is("sound_damaged", "header"));
    std::fs::remove_file(&file).expect("remove");
    assert_eq!(told(&mut app), is("sound_missing", "-"));
    // ファイルでないものは、長さも中身も見ていない。
    std::fs::create_dir(&file).expect("a folder");
    assert_eq!(told(&mut app), is("sound_unreadable", "-"));
}

#[test]
fn a_key_to_another_track_is_left_out_and_said_so() {
    let work = Workspace::new("key");
    let mut app = work.app();
    let position = project(&app).tracks[1].devices.len() + 1;
    insert(&mut app, 2, position, DeviceKind::Compressor);
    edit(
        &mut app,
        Command::DeviceSetKey {
            track: 2.into(),
            device: position.into(),
            source: Some(1.into()),
        },
    );
    let saved = run(&mut app, &save("duck", 2, Some(position)));
    assert!(matches!(
        done(&saved),
        PresetDone::Saved {
            key_left_out: true,
            ..
        }
    ));
    let loaded = run(&mut app, &load("duck", 3));
    assert!(matches!(
        done(&loaded),
        PresetDone::Loaded {
            key_left_out: true,
            ..
        }
    ));
    let added = project(&app).tracks[2]
        .devices
        .last()
        .copied()
        .expect("added");
    assert_eq!(
        (added.kind(), added.settings.key()),
        (DeviceKind::Compressor, None)
    );
}

/// 音を取り込み、トラック 2 のサンプラーに持たせて、`sampled` として保存する。
fn sampled(work: &Workspace, app: &mut App) {
    let import = Request::AssetImport {
        path: work.wav(),
        into: None,
        seen: None,
        expected: ANY,
    };
    run(app, &import);
    let (track, asset) = (2.into(), 1.into());
    edit(app, Command::TrackSetSample { track, asset });
    run(app, &save("sampled", 2, None));
}

#[test]
fn a_sound_becomes_one_asset_and_a_refusal_adds_no_file() {
    let work = Workspace::new("sound");
    let mut app = work.app();
    sampled(&work, &mut app);
    // 同じ音がもうあれば、それを使う。
    run(&mut app, &load("sampled", 1));
    let now = project(&app);
    assert_eq!(now.assets.len(), 1);
    assert_eq!(
        now.tracks[0].devices[0].settings.sample(),
        Some(now.assets[0].id)
    );

    run(&mut app, &Request::New { expected: ANY });
    let track = "Bus".to_owned();
    edit(&mut app, Command::ReturnAdd { name: track });
    let files = work.wavs("recovery");
    assert_eq!(
        misfit(&mut app, &load("sampled", 1)),
        Misfit::NoInstrumentHere
    );
    assert_eq!(work.wavs("recovery"), files, "no sound is left behind");
    edit(
        &mut app,
        Command::TrackAdd {
            name: "Voice".to_owned(),
        },
    );
    let before = project(&app);
    let voice = before
        .tracks
        .iter()
        .find(|own| own.name == "Voice")
        .expect("added")
        .id;
    let view = run(&mut app, &load("sampled", voice));
    assert_eq!(view.assets.len(), 1);
    assert_eq!(view.assets[0].state, aoto_ipc::AssetStatus::Ok);
    edit(&mut app, Command::Undo);
    assert_eq!(project(&app), before);
    edit(&mut app, Command::Redo);
    // サンプラーでない音源のプリセットを当てると、サンプルも外れる。
    run(&mut app, &load("factory:Acid Saw", voice));
    let now = project(&app);
    let own = now
        .tracks
        .iter()
        .find(|own| own.id == voice)
        .expect("there");
    // `Track::sounds` は、サンプラーのときだけ数えるので、設定そのものを見る。
    assert_eq!(own.devices[0].settings.sample(), None);

    // 音がなくなったプリセットは、黙って無音にならず、断られる。
    std::fs::remove_dir_all(work.dir.join("library/sounds")).expect("remove");
    let before = app.document().clone();
    let error = app.execute(&load("sampled", voice)).expect_err("no sound");
    assert!(
        matches!(
            error,
            Error::File(FileError::Asset(AssetError::NoSound { .. }))
        ),
        "{error}"
    );
    assert_eq!(app.document(), &before);
}

#[test]
fn nothing_is_read_or_written_before_the_work_runs() {
    let work = Workspace::new("jobs");
    let (mut app, works) = work.working();
    let started = run(&mut app, &save("One", 1, None));
    assert_eq!(started.job.expect("a job").kind, JobKind::Library);
    assert!(!work.dir.join("library").exists());
    assert!(matches!(
        app.execute(&Request::PresetList),
        Err(Error::JobRunning { .. })
    ));
    let finished = works.recv().expect("work").run();
    let id = finished.job();
    app.execute(finished).expect("finish");
    let asked = run(&mut app, &Request::JobStatus { job: id });
    assert!(matches!(done(&asked), PresetDone::Saved { .. }));

    let before = project(&app);
    let started = run(&mut app, &load("One", 2));
    assert_eq!(started.job.expect("a job").kind, JobKind::Preset);
    assert_eq!(project(&app), before);
    // ほかのトラックの編集は、じゃまをしない。
    edit(&mut app, Command::TempoSet { bpm: 99.0 });
    insert(&mut app, 1, 2, DeviceKind::Gain);
    app.execute(works.recv().expect("work").run())
        .expect("finish");
    let after = project(&app);
    assert_eq!(
        kinds(&after.tracks[1].devices),
        kinds(&before.tracks[0].devices)
    );
}

/// 当てる先が変わったら、仕事のほうをやめる。別の文書にも、別のチェーンにも、当たることはない。
#[test]
fn a_load_never_lands_on_another_document_or_a_changed_chain() {
    let work = Workspace::new("overtaken");
    let overtaking: [(Request, Stopped); 4] = [
        (Request::New { expected: ANY }, Stopped::Replaced),
        (
            Request::dispatch(Command::TrackRemove { track: 1.into() }),
            Stopped::ChainChanged,
        ),
        (
            Request::dispatch(Command::DeviceRemove {
                track: 1.into(),
                device: 2.into(),
            }),
            Stopped::ChainChanged,
        ),
        (Request::JobCancel { job: None }, Stopped::Asked),
    ];
    for (request, wanted) in overtaking {
        let (mut app, works) = work.working();
        run(&mut app, &load("factory:Hard Kick", 1));
        // 仕事の前にも、途中にも、終わってからでも、同じ。
        let finished = works.recv().expect("work").run();
        run(&mut app, &request);
        let before = app.document().clone();
        let error = app.execute(finished).expect_err("stopped");
        let Error::Job(cause) = &error else {
            panic!("{error}");
        };
        assert!(
            matches!(&**cause, Error::Cancelled { why } if *why == wanted),
            "{request:?}: {error}"
        );
        assert_eq!(app.document(), &before);
    }
}

/// 何も置き換えない読み込みも、位置は頼まれたときの並びのもの。並びが変わったら、違うところに挿さず、やめる。
#[test]
fn a_load_at_a_position_stops_when_the_devices_moved() {
    let work = Workspace::new("moved");
    let (mut app, works) = work.working();
    run(&mut app, &load_at("factory:Wide Room", 1, Some(3), None));
    let finished = works.recv().expect("work").run();
    insert(&mut app, 1, 2, DeviceKind::Gain);
    let before = project(&app);
    let error = app.execute(finished).expect_err("stopped");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
    assert_eq!(project(&app), before);
}

/// デバイスの並びが同じでも、ラックが変わったら、挿す先は違う。音量やミュートは、挿す先に関わらない。
#[test]
fn a_load_stops_when_the_racks_changed_but_not_for_a_gain() {
    let work = Workspace::new("regrouped");
    let track = HostRef::from(1);
    let group = Command::RackGroup {
        track,
        first: 2.into(),
        last: 3.into(),
    };
    let ungroup = Command::RackUngroup {
        track,
        rack: 1.into(),
    };
    let gain = Command::RackChainSetGain {
        track,
        rack: 1.into(),
        chain: 1.into(),
        gain_db: -6.0,
    };
    for (grouped, meanwhile, lands) in [
        (false, &group, false),
        (true, &ungroup, false),
        (true, &gain, true),
    ] {
        let (mut app, works) = work.working();
        if grouped {
            edit(&mut app, group.clone());
        }
        run(&mut app, &load_at("factory:Wide Room", 1, Some(4), None));
        let finished = works.recv().expect("work").run();
        edit(&mut app, meanwhile.clone());
        let before = app.document().clone();
        let done = app.execute(finished);
        assert_eq!(done.is_ok(), lands, "{meanwhile:?}");
        if !lands {
            assert_eq!(
                aoto_app::refusal(&done.expect_err("stopped")).kind,
                FailureKind::Cancelled
            );
            assert_eq!(app.document(), &before);
        }
    }
}

/// デバイスが上限まであるとき、入れ替えはできる。ラックにただ 1 つのものだけは、1 つ空けるまで断る。
#[test]
fn a_full_chain_refuses_only_the_lone_device_of_a_rack() {
    let work = Workspace::new("racks-full");
    let mut app = with_racks(&work);
    let app = &mut app;
    // マスターには音源がないので、上限は 1 つ少ない。
    while project(app).master.devices.len() < aoto_core::MAX_DEVICES_PER_TRACK - 1 {
        let position = project(app).master.devices.len() + 1;
        edit(
            app,
            Command::DeviceInsert {
                track: HostRef::Master,
                position,
                kind: DeviceKind::Gain,
                chain: None,
            },
        );
    }
    let onto = |device| load_at("factory:Wide Room", HostRef::Master, None, Some(device));
    run(app, &onto(2));
    let full = Misfit::Refused(ChainError::Full.into());
    assert_eq!(misfit(app, &onto(1)), full);
    edit(
        app,
        Command::DeviceRemove {
            track: HostRef::Master,
            device: 2.into(),
        },
    );
    run(app, &onto(1));
}

/// ライブラリの仕事は、文書が替わっても続く。やめるのが間に合わなかったら、済んだと答える。
#[test]
fn a_library_job_outlives_the_document_and_tells_what_it_did() {
    let work = Workspace::new("outlives");
    let (mut app, works) = work.working();
    run(&mut app, &save("One", 1, None));
    run(&mut app, &Request::New { expected: ANY });
    app.execute(works.recv().expect("work").run())
        .expect("saved");
    run(&mut app, &save("Two", HostRef::Master, None));
    let finished = works.recv().expect("work").run();
    run(&mut app, &Request::JobCancel { job: None });
    let view = app.execute(finished).expect("it was already done");
    assert!(matches!(done(&view), PresetDone::Saved { .. }));
    run(&mut app, &save("Three", HostRef::Master, None));
    run(&mut app, &Request::JobCancel { job: None });
    let error = app.execute(works.recv().expect("work").run());
    let error = error.expect_err("cancelled before it began");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Cancelled);
    assert!(!work.dir.join("library/presets/Three.aotopreset").exists());
}

#[test]
fn a_stale_or_quitting_app_and_an_app_without_a_library_refuse() {
    let work = Workspace::new("refuse");
    let mut app = work.app();
    let stale = Expected::revision(99_u64.into());
    let request = |expected| Request::PresetSave {
        name: "One".to_owned(),
        track: 1.into(),
        device: None,
        rack: None,
        overwrite: None,
        expected,
    };
    assert!(app.execute(&request(stale)).expect_err("stale").is_stale());
    run(
        &mut app,
        &Request::Quit {
            discard: true,
            expected: ANY,
        },
    );
    assert!(matches!(app.execute(&request(ANY)), Err(Error::Quitting)));
    assert!(!work.dir.join("library").exists());
    let mut without = App::new(Session::demo(), |_| {});
    for request in [
        request(ANY),
        Request::PresetList,
        load("factory:Wide Room", 1),
        delete("One", PresetSeen("0".to_owned())),
    ] {
        assert!(matches!(
            without.execute(&request),
            Err(Error::NoLibrary(_))
        ));
    }
}

#[test]
fn on_a_file_only_loading_writes_the_project() {
    let work = Workspace::new("file");
    let path = work.dir.join("song.aoto");
    aoto_file::save(&path, &Session::demo(), aoto_file::Belief::Absent).expect("save");
    let file = ProjectFile::at(&path).with_library(Ok(work.home()));
    let before = std::fs::read(&path).expect("read");
    file.answer(&save("One", 2, None)).expect("save");
    let listed = file.answer(&Request::PresetList).expect("list");
    assert!(
        listed
            .presets
            .expect("a report")
            .presets
            .expect("a list")
            .len()
            > 1
    );
    assert_eq!(std::fs::read(&path).expect("read"), before);
    let view = file.answer(&load("One", 1)).expect("load");
    let on_disk = aoto_file::load(&path).expect("load");
    assert_eq!(on_disk.project(), &*view.project);
    assert_ne!(std::fs::read(&path).expect("read"), before);
    assert!(matches!(
        ProjectFile::at(&path).answer(&load("One", 1)),
        Err(Error::NoLibrary(_))
    ));
}

#[test]
fn choosing_the_folder_moves_nothing_and_later_requests_use_it() {
    let work = Workspace::new("folder");
    let mut app = work.app();
    run(&mut app, &save("One", 1, None));
    let other = work.dir.join("other");
    let choose = |folder| Request::LibrarySet {
        folder,
        expected: ANY,
    };
    let view = run(&mut app, &choose(Some(other.clone())));
    let report = view.presets.expect("a report");
    assert_eq!(report.done, Some(PresetDone::FolderSet));
    assert_eq!(report.folder, other.to_string_lossy());
    assert!(app.execute(&load("One", 2)).is_err());
    run(&mut app, &save("Two", 1, None));
    assert!(other.join("presets/Two.aotopreset").exists());
    run(&mut app, &choose(None));
    run(&mut app, &load("One", 2));
}

/// フォルダの変更を、ディスクに届けられないファイルシステム。
#[derive(Clone)]
struct Unflushed;

impl Files for Unflushed {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        Disk.write(file, bytes)
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        Disk.sync(file)
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, _dir: &Dir) -> std::io::Result<()> {
        Err(std::io::Error::other("no flush"))
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

/// 済んだが届いたと確かめられなかったことは、「断られた」とは別の種類で伝わる (送り直すと 2 度めになる)。
#[test]
fn a_change_that_could_not_be_flushed_is_reported_as_done() {
    let work = Workspace::new("flush");
    run(&mut work.app(), &save("One", 1, None));
    let recovery = work.dir.join("other-recovery");
    let mut app = App::with_recovery_on(Session::demo(), &recovery, Unflushed, |_| {})
        .with_library(Ok(work.home()));
    let one = seen(&mut app, "One");
    let sequence = run(&mut app, &Request::Show).sequence;
    let error = app.execute(&delete("One", one)).expect_err("not flushed");
    assert_eq!(
        aoto_app::refusal(&error).kind,
        FailureKind::NotDurable,
        "{error}"
    );
    assert!(!work.dir.join("library/presets/One.aotopreset").exists());
    assert_eq!(run(&mut app, &Request::Show).sequence, sequence + 1);
}

/// 音のファイルに名前を付けたすぐあとの、フォルダの書き出しだけが失敗するファイルシステム。
#[derive(Clone, Default)]
struct FailsAfterPlacing {
    placed: std::sync::Arc<AtomicUsize>,
    /// 失敗する前に、置いたファイルを、別のプログラムが別のものに替える。
    swapped: bool,
}

impl Files for FailsAfterPlacing {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        Disk.write(file, bytes)
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        Disk.sync(file)
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        Disk.rename(dir, from, to, replace)?;
        if std::path::Path::new(to).extension() == Some(OsStr::new("wav")) {
            self.placed.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        // 1 度めに置いたあとだけ。
        let (first, order) = (&self.placed, Ordering::Relaxed);
        if first.compare_exchange(1, 2, order, order).is_ok() {
            if self.swapped {
                let names = dir.names()?;
                let wav = names
                    .iter()
                    .find(|name| name.as_encoded_bytes().ends_with(b".wav"));
                let wav = dir.path().join(wav.expect("placed"));
                std::fs::remove_file(&wav)?;
                std::fs::write(&wav, b"mine")?;
            }
            return Err(std::io::Error::other("no flush"));
        }
        Disk.sync_dir(dir)
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

/// 読み込みが通らなければ、置いた音も残らない。頼み直せば、参照もファイルも 1 つずつ。
#[test]
fn a_load_that_fails_after_placing_its_sound_takes_the_sound_back() {
    let work = Workspace::new("placed");
    sampled(&work, &mut work.app());
    let recovery = work.dir.join("fresh");
    let files = FailsAfterPlacing::default();
    let mut app = App::with_recovery_on(Session::demo(), &recovery, files, |_| {})
        .with_library(Ok(work.home()));
    let before = app.document().clone();
    app.execute(&load("sampled", 1)).expect_err("not flushed");
    assert_eq!(app.document(), &before);
    assert_eq!(work.wavs("fresh"), 0, "no sound that nothing uses");
    run(&mut app, &load("sampled", 1));
    assert_eq!((project(&app).assets.len(), work.wavs("fresh")), (1, 1));
}

/// 音の準備が済んでから、保存先が変わる・終える・やめる・断られる。どれでも、参照もファイルも増えない。
#[test]
fn a_load_that_is_overtaken_after_its_sound_is_ready_leaves_nothing() {
    let work = Workspace::new("late");
    sampled(&work, &mut work.app());
    let save_as = Request::Save {
        path: Some(work.dir.join("elsewhere.aoto")),
        overwrite: None,
        expected: ANY,
    };
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    let overtaking = [
        (save_as, Stopped::Moved),
        (quit, Stopped::Quitting),
        (Request::JobCancel { job: None }, Stopped::Asked),
        (Request::New { expected: ANY }, Stopped::Replaced),
    ];
    for (index, (request, wanted)) in overtaking.into_iter().enumerate() {
        let recovery = format!("late-{index}");
        let (sender, works) = channel();
        let mut app = App::with_recovery(Session::demo(), &work.dir.join(&recovery), |_| {})
            .with_library(Ok(work.home()))
            .with_worker(Queue(sender));
        run(&mut app, &load("sampled", 1));
        let finished = works.recv().expect("work").run();
        run(&mut app, &request);
        let before = project(&app);
        let error = app.execute(finished).expect_err("stopped");
        let Error::Job(cause) = &error else {
            panic!("{error}");
        };
        assert!(
            matches!(&**cause, Error::Cancelled { why } if *why == wanted),
            "{request:?}: {error}"
        );
        assert_eq!(project(&app), before);
        assert_eq!(work.wavs(&recovery), 0, "{request:?}");
        assert_eq!(work.wavs("elsewhere.aoto.assets"), 0, "{request:?}");
    }
}

/// 仕事のあいだに、置き換わるはずの設定を変えたら、当てない: その編集を、黙って捨てることになる。
#[test]
fn a_load_does_not_overwrite_a_setting_that_changed_while_it_was_read() {
    let work = Workspace::new("settings");
    run(&mut work.app(), &save("sound", 2, Some(1)));
    let set = |device: usize, param, value: f32| {
        Request::dispatch(Command::DeviceSetParam {
            track: 1.into(),
            device: device.into(),
            param,
            value: ParamValue::Number(value),
        })
    };
    let instrument = set(1, ParamId::SmpGainDb, -3.0);
    let gain = set(5, ParamId::GainDb, -3.0);
    let bypass = Request::dispatch(Command::DeviceSetBypass {
        track: 1.into(),
        device: 5.into(),
        bypassed: true,
    });
    for (load, change, lands) in [
        (load("factory:Hard Kick", 1), &instrument, false),
        (load("factory:Hard Kick", 1), &gain, false),
        (load("factory:Hard Kick", 1), &bypass, false),
        (load("sound", 1), &instrument, false),
        (load_at("factory:Wide Room", 1, None, Some(5)), &gain, false),
        // 置き換えないものの変更は、じゃまをしない。
        (load("sound", 1), &gain, true),
        (load("factory:Wide Room", 1), &gain, true),
    ] {
        let (mut app, works) = work.working();
        run(&mut app, &load);
        let finished = works.recv().expect("work").run();
        run(&mut app, change);
        let before = project(&app);
        let outcome = app.execute(finished);
        assert_eq!(outcome.is_ok(), lands, "{load:?} {change:?}");
        if !lands {
            assert_eq!(project(&app), before);
        }
    }
}

/// トラック 1 に LFO を足し、`targets` を動かす。
fn sway(app: &mut App, lfo: usize, targets: &[(&str, f32)]) {
    let (track, lfo) = (1.into(), lfo.into());
    let (shape, rate) = (LfoShape::Triangle, LfoRate::Beats(2.0));
    edit(app, Command::LfoAdd { track, shape, rate });
    for (target, depth) in targets {
        let (target, depth) = (target.parse().expect("target"), *depth);
        let own = Command::LfoSetDepth {
            track,
            lfo,
            target,
            depth,
        };
        edit(app, own);
    }
}

/// トラック `track` の LFO ごとの、形・ずれ・種と、動かすもの (デバイスの番号とパラメータ、ほかのものは名前) と量。
fn swayed(app: &App, track: usize) -> Vec<String> {
    let project = project(app);
    let track = &project.tracks[track - 1];
    let words = track.lfos.iter().map(|lfo| {
        let targets = lfo.targets.iter().map(|own| {
            let name = match own.target {
                Automated::DeviceParam { device, param } => {
                    let place = track.devices.iter().position(|own| own.id == device);
                    format!("{}/{param}", place.expect("a device of the chain") + 1)
                }
                other => other.to_string(),
            };
            format!("{name}={}", own.depth)
        });
        let targets: Vec<_> = targets.collect();
        format!(
            "{} {} {} {}",
            lfo.shape,
            lfo.phase,
            lfo.seed,
            targets.join(" ")
        )
    });
    words.collect()
}

/// チェーンのプリセットは、中を動かす LFO を持っていく。外を動かすものは入らず、その数を言う。当てると、写しは自分のデバイスを
/// 動かし、入れ替えたデバイスだけを動かしていた LFO は消える。どれも Undo 1 回で戻る。
#[test]
fn a_chain_takes_the_lfos_that_move_it_and_says_what_it_left() {
    let work = Workspace::new("lfos");
    let mut app = work.app();
    sway(
        &mut app,
        1,
        &[
            ("device_param/4/cutoff_hz", 0.25),
            ("device_param/2/drive_db", -0.5),
            ("track_mix/pan", 0.5),
        ],
    );
    sway(&mut app, 2, &[("track_mix/volume_db", 0.1)]);
    let (track, lfo) = (1.into(), 1.into());
    edit(
        &mut app,
        Command::LfoSetPhase {
            track,
            lfo,
            phase: 0.75,
        },
    );
    edit(
        &mut app,
        Command::LfoSetSeed {
            track,
            lfo,
            seed: 99,
        },
    );
    let left_out = |view: &View| match done(view) {
        PresetDone::Saved {
            lfo_targets_left_out,
            ..
        } => lfo_targets_left_out,
        other => panic!("{other:?}"),
    };
    assert_eq!(left_out(&run(&mut app, &save("chain", 1, None))), 2);
    assert_eq!(left_out(&run(&mut app, &save("filter", 1, Some(4)))), 1);
    assert_eq!(left_out(&run(&mut app, &save("gain", 1, Some(5)))), 0);
    let removed = |view: &View| match done(view) {
        PresetDone::Loaded {
            lfo_targets_removed,
            ..
        } => lfo_targets_removed,
        other => panic!("{other:?}"),
    };

    // 同じトラックに当てる: 半分だけ中を指していた LFO は、外の先を持って残る。
    let before = project(&app);
    let depth = app.document().session().undo_depth();
    assert_eq!(removed(&run(&mut app, &load("chain", 1))), 2);
    assert_eq!(app.document().session().undo_depth(), depth + 1);
    let copy = "triangle 0.75 99 2/drive_db=-0.5 4/cutoff_hz=0.25";
    let now = swayed(&app, 1);
    assert_eq!(now.len(), 3);
    assert!(now[0].ends_with("pan=0.5"), "{now:?}");
    assert_eq!(now[2], copy);
    // もう 1 度: 前の写しは、デバイスごと消える。溜まらない。
    let once = project(&app);
    assert_eq!(removed(&run(&mut app, &load("chain", 1))), 2);
    assert_eq!(swayed(&app, 1), now);
    edit(&mut app, Command::Undo);
    assert_eq!(project(&app), once);
    edit(&mut app, Command::Undo);
    assert_eq!(project(&app), before);

    // 別のトラックに当てた写しは、そこのデバイスを動かす。もとのトラックは変わらない。
    assert_eq!(removed(&run(&mut app, &load("chain", 2))), 0);
    assert_eq!(swayed(&app, 2), [copy]);
    assert_eq!(project(&app).tracks[0], before.tracks[0]);
}

/// マスターには LFO の置き場がなく、トラックの数の上限も超えない。どちらも、何も変えずに断る。
#[test]
fn a_chain_with_an_lfo_is_refused_where_there_is_no_place_for_it() {
    let work = Workspace::new("lfo-misfits");
    let mut app = work.app();
    edit(&mut app, Command::ReturnAdd { name: "r".into() });
    let place = project(&app).tracks.len();
    insert(&mut app, place, 1, DeviceKind::Filter);
    let track = place.into();
    let add = Command::LfoAdd {
        track,
        shape: LfoShape::Sine,
        rate: LfoRate::Hz(1.0),
    };
    edit(&mut app, add.clone());
    edit(
        &mut app,
        Command::LfoSetDepth {
            track,
            lfo: 1.into(),
            target: "device_param/1/cutoff_hz".parse().expect("target"),
            depth: 0.5,
        },
    );
    run(&mut app, &save("space", place, None));
    assert_eq!(
        misfit(&mut app, &load("space", HostRef::Master)),
        Misfit::NoLfoHere
    );
    let listed = run(&mut app, &Request::PresetList).presets.expect("report");
    let listed = listed.presets.expect("list");
    let entry = listed
        .iter()
        .find(|own| own.name == "space")
        .expect("listed");
    let mut hosts = entry.misfits.iter();
    assert!(hosts.any(
        |own| own.hosts == [PresetHost::Master] && own.reason == Misfit::NoLfoHere.to_string()
    ));
    edit(
        &mut app,
        Command::ReturnAdd {
            name: "full".into(),
        },
    );
    let full = place + 1;
    for _ in 0..MAX_LFOS_PER_TRACK {
        let mut add = add.clone();
        if let Command::LfoAdd { track, .. } = &mut add {
            *track = full.into();
        }
        edit(&mut app, add);
    }
    let why = misfit(&mut app, &load("space", full));
    assert!(
        matches!(
            why,
            Misfit::Refused(CommandError::Lfo(LfoError::TooMany { .. }))
        ),
        "{why}"
    );
}

/// 頼んだあとに、抜くデバイスの揺れを変えていたら、当てない。ほかの揺れの変更は、じゃまをしない。
#[test]
fn a_load_does_not_overwrite_a_modulation_that_changed_while_it_was_read() {
    let work = Workspace::new("lfo-race");
    let depth = |target: &str, depth| Command::LfoSetDepth {
        track: 1.into(),
        lfo: 1.into(),
        target: target.parse().expect("target"),
        depth,
    };
    let wide = |replaces| load_at("factory:Wide Room", 1, None, replaces);
    for (load, change, lands) in [
        (
            load("factory:Hard Kick", 1),
            depth("device_param/4/cutoff_hz", 0.1),
            false,
        ),
        (
            load("factory:Hard Kick", 1),
            depth("track_mix/pan", 0.1),
            true,
        ),
        (wide(Some(4)), depth("device_param/4/cutoff_hz", 0.1), false),
        (wide(Some(4)), depth("device_param/5/gain_db", 0.1), true),
        (wide(None), depth("device_param/4/cutoff_hz", 0.1), true),
    ] {
        let (mut app, works) = work.working();
        sway(&mut app, 1, &[]);
        run(&mut app, &load);
        let finished = works.recv().expect("work").run();
        edit(&mut app, change.clone());
        let outcome = app.execute(finished);
        assert_eq!(outcome.is_ok(), lands, "{load:?} {change:?}");
    }
}

/// 取り下げるのは、自分が置いたものだけ。そのあいだに替わっていたら、触らない。
#[test]
fn taking_a_sound_back_never_touches_a_file_that_someone_else_put_there() {
    let work = Workspace::new("foreign");
    sampled(&work, &mut work.app());
    let files = FailsAfterPlacing {
        swapped: true,
        ..FailsAfterPlacing::default()
    };
    let mut app = App::with_recovery_on(Session::demo(), &work.dir.join("fresh"), files, |_| {})
        .with_library(Ok(work.home()));
    app.execute(&load("sampled", 1)).expect_err("not flushed");
    assert_eq!(project(&app).assets.len(), 0);
    assert_eq!(work.wavs("fresh"), 1, "the foreign file stays");
}

/// 音源の値がどれも既定と違うトラックに、値を 1 つしか書いていない古いプリセットを当てる。書いていない値は、いまの値ではなく既定になる。
#[test]
fn an_old_preset_sets_every_parameter_that_it_does_not_mention_to_its_default() {
    let work = Workspace::new("old");
    let mut app = work.app();
    let kind = DeviceKind::Instrument;
    for param in kind.params() {
        let own = param.descriptor();
        let value = match own.range {
            Range::Number { min, max, .. } if own.default == ParamValue::Number(max) => {
                ParamValue::Number(min)
            }
            Range::Number { max, .. } => ParamValue::Number(max),
            Range::Choice { choices } => {
                let mut others = choices.iter().filter(|choice| **choice != own.default);
                *others.next().expect("another choice")
            }
        };
        let (track, device, param) = (1.into(), 1.into(), *param);
        edit(
            &mut app,
            Command::DeviceSetParam {
                track,
                device,
                param,
                value,
            },
        );
    }
    let target = MapTargetRef::DeviceParam {
        track: 1.into(),
        device: 1.into(),
        param: ParamId::SmpGainDb,
    };
    let source = "1/cc/1".parse().expect("source");
    edit(&mut app, Command::MappingAdd { source, target });
    let before = project(&app);
    let was = before.tracks[0].devices[0];
    let fresh = DeviceSettings::default_of(kind);
    let mut params = kind.params().iter();
    assert!(params.all(|param| was.settings.get(*param) != fresh.get(*param)));

    let presets = work.dir.join("library/presets");
    std::fs::create_dir_all(&presets).expect("dir");
    let old = r#"{"format":"aoto-preset","version":1,"payload":{"kind":"device","devices":
        [{"kind":"instrument","bypassed":false,"params":{"smp_gain_db":-6.0}}]}}"#;
    std::fs::write(presets.join("old.aotopreset"), old).expect("write");
    let view = run(&mut app, &load("old", 1));
    assert_eq!(view.aftermath, aoto_core::Aftermath::default());
    let after = project(&app);
    let now = after.tracks[0].devices[0];
    for param in kind.params() {
        let wanted = match param {
            ParamId::SmpGainDb => Some(ParamValue::Number(-6.0)),
            _ => fresh.get(*param),
        };
        assert_eq!(now.settings.get(*param), wanted, "{param}");
    }
    assert_eq!((now.id, &after.mappings), (was.id, &before.mappings));
    edit(&mut app, Command::Undo);
    assert_eq!(project(&app), before);
    edit(&mut app, Command::Redo);
    assert_eq!(project(&app), after);
}

fn pad(track: usize, note: u8) -> Command {
    Command::PadAdd {
        track: track.into(),
        note,
        asset: None,
        low: None,
        high: None,
        name: None,
    }
}

/// パッドはトラックのもので、プリセットには入らない: ドラムを選んでいるあいだは、音源ごとは保存しない。隠れているだけなら、保存できる。
#[test]
fn the_drums_are_not_saved_but_hidden_pads_do_not_stand_in_the_way() {
    let work = Workspace::new("drums-saved");
    let mut app = work.app();
    edit(&mut app, pad(1, 36));
    for request in [save("kit", 1, None), save("kit", 1, Some(1))] {
        let before = app.document().clone();
        let error = app.execute(&request).expect_err("refused");
        assert!(matches!(error, Error::PadsStayHere), "{error}");
        assert_eq!(app.document(), &before);
        assert!(!work.dir.join("library").exists());
    }
    run(&mut app, &save("an effect", 1, Some(2)));
    let saw = aoto_core::Instrument::Saw;
    edit(&mut app, Command::tune(1, ParamId::Instrument, saw));
    run(&mut app, &save("kit", 1, None));
    run(&mut app, &save("source", 1, Some(1)));
}

/// 音源を持つプリセットは、パッドも消す。見えていなかったものなら、そう言う。Undo 1 回で、ID まで戻る。
#[test]
fn a_preset_of_an_instrument_takes_the_pads_away_in_the_same_step() {
    let work = Workspace::new("drums-loaded");
    let mut app = work.app();
    run(&mut app, &save("chain", 2, None));
    run(&mut app, &save("sound", 2, Some(1)));
    edit(&mut app, pad(1, 36));
    edit(&mut app, pad(1, 38));
    let shown = project(&app);
    let saw = aoto_core::Instrument::Saw;
    for hidden in [false, true] {
        if hidden {
            edit(&mut app, Command::tune(1, ParamId::Instrument, saw));
        }
        let before = project(&app);
        for name in ["chain", "sound"] {
            let view = run(&mut app, &load(name, 1));
            let after = project(&app);
            assert_eq!(after.tracks[0].pads, []);
            assert_eq!(
                after.tracks[0].devices[0].id,
                before.tracks[0].devices[0].id
            );
            let told: Vec<_> = view
                .aftermath
                .dropped_pads
                .iter()
                .map(|own| own.pads)
                .collect();
            assert_eq!(told, if hidden { vec![2] } else { vec![] }, "{name}");
            edit(&mut app, Command::Undo);
            assert_eq!(project(&app), before);
        }
        // エフェクトだけなら、触らない。
        run(&mut app, &load("factory:Wide Room", 1));
        assert_eq!(project(&app).tracks[0].pads, shown.tracks[0].pads);
        edit(&mut app, Command::Undo);
    }
}

/// 読んでいるあいだにパッドが変わったら、消すものが頼まれたときと違う: 当てない。
#[test]
fn a_load_does_not_overwrite_a_pad_that_changed_while_it_was_read() {
    let work = Workspace::new("drums-changed");
    run(&mut work.app(), &save("sound", 2, Some(1)));
    for (name, lands) in [("sound", false), ("factory:Wide Room", true)] {
        let (mut app, works) = work.working();
        edit(&mut app, pad(1, 36));
        run(&mut app, &load(name, 1));
        let finished = works.recv().expect("work").run();
        edit(&mut app, pad(1, 38));
        let before = project(&app);
        assert_eq!(app.execute(finished).is_ok(), lands, "{name}");
        assert_eq!(project(&app).tracks[0].pads, before.tracks[0].pads);
    }
}

/// 音声ファイルの参照が上限まであれば断り、置いた音も残さない。
#[test]
fn a_project_full_of_assets_refuses_a_new_sound_and_keeps_no_file() {
    let work = Workspace::new("full");
    sampled(&work, &mut work.app());
    let mut app = App::with_recovery(Session::demo(), &work.dir.join("fresh"), |_| {})
        .with_library(Ok(work.home()));
    for index in 0..MAX_ASSETS {
        let source = AssetSource {
            name: "a.wav".to_owned(),
            content: format!("sha256:{index:064x}:1000")
                .parse()
                .expect("content"),
            channels: 1,
            sample_rate: 48_000,
            frames: 100,
        };
        let source = Box::new(source);
        edit(&mut app, Command::AssetAdd { source });
    }
    let why = misfit(&mut app, &load("sampled", 1));
    assert!(matches!(why, Misfit::Refused(_)), "{why}");
    assert_eq!(work.wavs("fresh"), 0);
}
