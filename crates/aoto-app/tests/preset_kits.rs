//! ドラムのキットのプリセット。保存して当てれば、パッドも音も同じに戻り、Undo 1 回で ID まで戻る。どこでやめても、何も残らない。

#![cfg(test)]

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Error, LibraryHome, Work, Worker};
use aoto_core::strategies::param_value;
use aoto_core::{
    Command, HostRef, Identity, Instrument, Pad, PadPlan, ParamHome, ParamId, ParamValue, Project,
    Session,
};
use aoto_ipc::{Expected, PresetDone, PresetEntry, PresetState, Request, View};
use proptest::prelude::*;

const ANY: Expected = Expected::NOTHING;

struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-kits-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        Self { dir }
    }

    /// 同じライブラリの、別の文書。
    fn app(&self, document: &str) -> App {
        let home = LibraryHome::chosen_in(&self.dir.join("library.json"), self.dir.join("library"));
        App::with_recovery(Session::demo(), &self.dir.join(document), |_| {}).with_library(Ok(home))
    }

    /// `seed` ごとに中身の違う、短い音声ファイル。
    fn wav(&self, seed: u8) -> PathBuf {
        let mut out = b"RIFF\x88\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x64\0\0\0".to_vec();
        out.resize(out.len() + 100, seed);
        let path = self.dir.join(format!("tone {seed}.wav"));
        std::fs::write(&path, out).expect("wav");
        path
    }

    /// `document` の音声ファイルの数。書きかけも数える。
    fn wavs(&self, document: &str) -> usize {
        let mut todo = vec![self.dir.join(document)];
        let mut found = 0;
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    todo.push(path);
                } else if path.extension() == Some(OsStr::new("wav")) || name.contains("aoto-tmp") {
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

fn queued(app: App) -> (App, Receiver<Work>) {
    let (sender, works) = channel();
    (app.with_worker(Queue(sender)), works)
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
    Request::PresetLoad {
        name: name.to_owned(),
        track: track.into(),
        position: None,
        replaces: None,
        expected: ANY,
        chain: None,
        replaces_rack: None,
    }
}

fn run(app: &mut App, request: &Request) -> View {
    app.execute(request)
        .unwrap_or_else(|error| panic!("{request:?}: {error}"))
}

fn edit(app: &mut App, command: Command) {
    run(app, &Request::dispatch(command));
}

fn project(app: &App) -> Project {
    app.document().session().project().clone()
}

fn import(work: &Workspace, app: &mut App, seed: u8) {
    let import = Request::AssetImport {
        path: work.wav(seed),
        into: None,
        seen: None,
        expected: ANY,
    };
    run(app, &import);
}

/// パッド 1 枚: 強さの範囲を分けるところ (分けないなら 127)、音 (0 はなし)、替える値。
type Seed = (u8, usize, Vec<(ParamId, ParamValue)>);

fn seed() -> impl Strategy<Value = Seed> {
    let params: Vec<_> = Pad::params().collect();
    let value = proptest::sample::select(params)
        .prop_flat_map(|param| param_value(param).prop_map(move |value| (param, value)));
    let split = prop_oneof![Just(127_u8), 1..127_u8];
    (split, 0..=3_usize, proptest::collection::vec(value, 0..5))
}

/// トラック 1 に、`seeds` のパッドを並べる。範囲の外の値は断られるので、置いたものを数えて返す。
fn build(work: &Workspace, app: &mut App, seeds: &[Seed]) -> usize {
    for seed in 1..=3 {
        import(work, app, seed);
    }
    let mut turned = 0;
    let mut number = 0;
    for (note, (high, own, values)) in (36..).zip(seeds) {
        let ranges = [(1, *high), (high + 1, 127)];
        for (low, high) in ranges.into_iter().filter(|(low, _)| *low <= 127) {
            number += 1;
            edit(
                app,
                Command::PadAdd {
                    track: 1.into(),
                    note,
                    asset: (*own > 0).then(|| (*own).into()),
                    low: Some(low),
                    high: Some(high),
                    name: Some(format!("パッド {number}")),
                },
            );
            for (param, value) in values {
                let set = Command::DeviceSetParam {
                    track: 1.into(),
                    device: ParamHome::Pad { pad: number.into() },
                    param: *param,
                    value: *value,
                };
                turned += usize::from(app.execute(&Request::dispatch(set)).is_ok());
            }
        }
    }
    turned
}

/// パッドの表。ID と、アセットの番号は、文書ごとのもの: 音は中身で見る。
fn table(project: &Project, track: usize) -> Vec<(PadPlan, Option<Identity>)> {
    let content = |pad: &Pad| {
        let mut assets = project.assets.iter();
        let own = assets.find(|own| Some(own.id) == pad.sample)?;
        Some(own.source.content)
    };
    let pads = project.tracks[track - 1].pads.iter();
    pads.map(|pad| (PadPlan::of(pad), content(pad))).collect()
}

fn listed(app: &mut App, name: &str) -> PresetEntry {
    let report = run(app, &Request::PresetList).presets.expect("a report");
    let mut presets = report.presets.expect("a list").into_iter();
    presets.find(|own| own.name == name).expect("listed")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn a_kit_is_the_same_in_another_project(
        seeds in proptest::collection::vec(seed(), 1..6),
        whole: bool,
        drums_there: bool,
    ) {
        let work = Workspace::new("same");
        let mut from = work.app("from");
        build(&work, &mut from, &seeds);
        let saved = project(&from);
        run(&mut from, &save("kit", 1, (!whole).then_some(1)));
        prop_assert_eq!(&project(&from), &saved);

        let mut to = work.app("to");
        import(&work, &mut to, 2);
        if drums_there {
            let pad = |note| Command::PadAdd {
                track: 2.into(), note, asset: Some(1.into()), low: None, high: None, name: None,
            };
            edit(&mut to, pad(40));
            edit(&mut to, pad(37));
        }
        let before = project(&to);
        run(&mut to, &load("kit", 2));
        let after = project(&to);
        prop_assert_eq!(table(&after, 2), table(&saved, 1));
        let instrument = |project: &Project, track: usize| {
            let mut devices = project.tracks[track - 1].devices.iter();
            devices.find_map(|own| own.settings.get(ParamId::Instrument))
        };
        prop_assert_eq!(instrument(&after, 2), Some(Instrument::Drums.into()));
        // 同じ中身の参照は 1 つ、ファイルも 1 つ。使わない音は来ない。
        let mut contents: Vec<_> = after.assets.iter().map(|own| own.source.content).collect();
        contents.sort_unstable();
        contents.dedup();
        prop_assert_eq!(contents.len(), after.assets.len());
        prop_assert_eq!(work.wavs("to"), after.assets.len());
        edit(&mut to, Command::Undo);
        prop_assert_eq!(&project(&to), &before);
        edit(&mut to, Command::Redo);
        prop_assert_eq!(&project(&to), &after);
        // もう同じなら、Undo の段を増やさない (チェーンは、エフェクトを挿し直す)。
        if !whole {
            let depth = to.document().session().undo_depth();
            run(&mut to, &load("kit", 2));
            prop_assert_eq!(to.document().session().undo_depth(), depth);
            prop_assert_eq!(&project(&to), &after);
        }
    }
}

/// 上の性質テストが、試したいものに届いていること。
#[test]
fn the_seeds_meet_split_pads_shared_sounds_and_turned_values() {
    use proptest::strategy::ValueTree as _;
    use proptest::test_runner::TestRunner;

    let mut runner = TestRunner::deterministic();
    let (mut split, mut shared, mut silent, mut turned) = (0, 0, 0, 0);
    let work = Workspace::new("seeds");
    for case in 0..48 {
        let seeds = proptest::collection::vec(seed(), 1..6);
        let seeds = seeds.new_tree(&mut runner).expect("a tree").current();
        split += usize::from(seeds.iter().any(|own| own.0 < 127));
        silent += usize::from(seeds.iter().any(|own| own.1 == 0));
        let twice = |sound| seeds.iter().filter(|own| own.1 == sound).count() > 1;
        shared += usize::from((1..=3).any(twice));
        turned += build(&work, &mut work.app(&format!("s{case}")), &seeds);
    }
    println!("split {split}, silent {silent}, shared {shared}, turned {turned}");
    assert!(split > 20 && silent > 10 && shared > 10 && turned > 100);
}

/// 保存するときに音がなければ、どのパッドの音かを言い、何も置かない。
#[test]
fn a_kit_whose_sound_is_gone_is_not_saved_and_the_pads_are_named() {
    let work = Workspace::new("gone");
    let mut app = work.app("from");
    let seeds = [
        (127, 2, Vec::new()),
        (127, 1, Vec::new()),
        (127, 1, Vec::new()),
    ];
    build(&work, &mut app, &seeds);
    let gone = project(&app).tracks[0].pads[1].sample;
    let assets = project(&app).assets;
    let gone = assets.iter().find(|own| Some(own.id) == gone);
    let gone = aoto_core::asset_file_name(&gone.expect("a sound").source.content);
    let folder = PathBuf::from(app.view().asset_folder.expect("a folder"));
    std::fs::remove_file(folder.join(gone)).expect("remove");
    let error = app.execute(&save("kit", 1, Some(1))).expect_err("refused");
    let name = project(&app).tracks[0].pads[1].name.clone();
    let said = error.to_string();
    let pads = format!("pad 2 ({name:?}) and 1 more: the sound ");
    assert!(said.starts_with(&pads), "{said}");
    let report = run(&mut app, &Request::PresetList).presets;
    let presets = report.expect("a report").presets.expect("a list");
    assert!(presets.iter().all(|own| own.name != "kit"));
}

/// 音の 1 つがなければ、断って何も変えない。一覧は、いくつ足りないかを言う。
#[test]
fn a_kit_that_lacks_a_sound_is_refused_whole() {
    let work = Workspace::new("lacks");
    let mut app = work.app("from");
    let seeds = [
        (127, 1, Vec::new()),
        (127, 2, Vec::new()),
        (127, 1, Vec::new()),
    ];
    build(&work, &mut app, &seeds);
    run(&mut app, &save("kit", 1, Some(1)));
    let entry = listed(&mut app, "kit");
    assert_eq!((entry.state, entry.pads), (PresetState::Ready, 3));
    let gone = project(&app).assets[1].source.content;
    let sounds = work.dir.join("library/sounds");
    std::fs::remove_file(sounds.join(aoto_core::asset_file_name(&gone))).expect("remove");
    let entry = listed(&mut app, "kit");
    assert_eq!(entry.state, PresetState::SoundMissing);
    let problem = entry.problem.expect("a problem");
    assert!(problem.contains("1 of its 2 sounds"), "{problem}");

    let mut to = work.app("to");
    let before = to.document().clone();
    let error = to.execute(&load("kit", 2)).expect_err("refused");
    assert!(
        matches!(error, Error::Library(_) | Error::File(_)),
        "{error}"
    );
    assert_eq!(to.document(), &before);
    assert_eq!(work.wavs("to"), 0);
}

/// 読み終えるまでのどこでやめても、確定の前に編集があっても、音も参照も残らない。
#[test]
fn a_kit_that_does_not_land_leaves_nothing() {
    let work = Workspace::new("cancelled");
    let mut from = work.app("from");
    let seeds = [
        (127, 1, Vec::new()),
        (64, 2, Vec::new()),
        (127, 3, Vec::new()),
    ];
    build(&work, &mut from, &seeds);
    run(&mut from, &save("kit", 1, Some(1)));
    for early in [true, false] {
        let name = format!("to {early}");
        let (mut to, works) = queued(work.app(&name));
        run(&mut to, &load("kit", 2));
        let job = works.recv().expect("work");
        let before = project(&to);
        let cancel = |to: &mut App| run(to, &Request::JobCancel { job: None });
        let finished = if early {
            cancel(&mut to);
            job.run()
        } else {
            let finished = job.run();
            assert_eq!(work.wavs(&name), 3, "placed, not yet used");
            cancel(&mut to);
            finished
        };
        assert!(to.execute(finished).is_err());
        assert_eq!(project(&to), before);
        assert_eq!(work.wavs(&name), 0, "early: {early}");
    }
}

/// 隠れているパッドは、音源と一緒には入らない: 当てた先に、見えないものを持ち込まない。
#[test]
fn hidden_pads_stay_out_of_a_preset() {
    let work = Workspace::new("hidden");
    let mut app = work.app("from");
    build(&work, &mut app, &[(127, 1, Vec::new())]);
    edit(
        &mut app,
        Command::tune(1, ParamId::Instrument, Instrument::Saw),
    );
    let view = run(&mut app, &save("saw", 1, Some(1)));
    let done = view.presets.expect("a report").done;
    assert!(matches!(done, Some(PresetDone::Saved { .. })), "{done:?}");
    assert_eq!(listed(&mut app, "saw").pads, 0);
    assert!(!work.dir.join("library/sounds").exists());
}

/// 名指しするチェーンの番号。ラックは、音源のすぐうしろの 1 つ。
fn exits(project: &Project, track: usize) -> Vec<Option<usize>> {
    let own = &project.tracks[track - 1];
    let rack = aoto_core::rack_behind_the_source(&own.devices, &own.racks);
    let chains: Vec<_> = rack.into_iter().flat_map(|rack| &rack.chains).collect();
    let number = |id| chains.iter().position(|own| own.id == id).map(|at| at + 1);
    let pads = own.pads.iter();
    pads.map(|pad| pad.chain.and_then(number)).collect()
}

/// チェーン全体のプリセットは、パッドの名指しするチェーンも運ぶ。音源だけなら運ばず、いくつ入れなかったかを言う。
#[test]
fn a_whole_chain_carries_the_exits_and_the_drums_alone_say_what_they_left() {
    let work = Workspace::new("exits");
    let mut from = work.app("from");
    let seeds = [
        (127, 1, Vec::new()),
        (127, 2, Vec::new()),
        (127, 3, Vec::new()),
    ];
    build(&work, &mut from, &seeds);
    let track = HostRef::Track(1.into());
    let devices = &project(&from).tracks[0].devices;
    let source = devices
        .iter()
        .position(|own| own.kind() == aoto_core::DeviceKind::Instrument);
    let first = source.expect("a source") + 2;
    let group = |first: usize| Command::RackGroup {
        track,
        first: first.into(),
        last: first.into(),
    };
    edit(&mut from, group(first));
    for _ in 0..2 {
        let (rack, name) = (1.into(), None);
        edit(&mut from, Command::RackChainAdd { track, rack, name });
    }
    for (pad, chain) in [(1, 3), (3, 1)] {
        let chain = Some(chain.into());
        let (track, pad) = (1.into(), pad.into());
        edit(&mut from, Command::PadSetChain { track, pad, chain });
    }
    let wanted = vec![Some(3), None, Some(1)];
    assert_eq!(exits(&project(&from), 1), wanted);
    let saved = |view: View| match view.presets.expect("a report").done {
        Some(PresetDone::Saved {
            pad_chains_left_out,
            ..
        }) => pad_chains_left_out,
        other => panic!("{other:?}"),
    };
    assert_eq!(saved(run(&mut from, &save("whole", 1, None))), 0);
    assert_eq!(
        saved(run(&mut from, &save("alone", 1, source.map(|at| at + 1)))),
        2
    );

    let mut to = work.app("to");
    let before = project(&to);
    run(&mut to, &load("whole", 2));
    let loaded = project(&to);
    assert_eq!(exits(&loaded, 2), wanted);
    assert_eq!(table(&loaded, 2), table(&project(&from), 1));
    edit(&mut to, Command::Undo);
    assert_eq!(project(&to), before);
    // 同じチェーンに、もう 1 度当てても同じ。
    run(&mut from, &load("whole", 1));
    assert_eq!(exits(&project(&from), 1), wanted);

    run(&mut to, &load("alone", 2));
    assert_eq!(exits(&project(&to), 2), [None, None, None]);

    // 休んでいる名指しは、番号で書けないので入らない。
    let front = Command::DeviceInsert {
        track,
        position: first,
        kind: aoto_core::DeviceKind::Gain,
        chain: None,
    };
    edit(&mut from, front);
    assert_eq!(saved(run(&mut from, &save("resting", 1, None))), 2);
}
