//! どの依頼が、アプリの錠の中で、利用者のファイルのあるディスクに触るか。答えないドライブでは、触ったところで、アプリ全体が止まる。
//!
//! 数え方は [`aoto_props::Locked`]。aoto 自身の復旧用のフォルダは、利用者のドライブにはないので、別にする。依頼ではないもの (録り終えた
//! テイクが、ひとりでに入るところ) は、`tests/recording.rs`。

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::channel;

use aoto_app::{Ahead, App, Error, Exported, Exporting, LibraryHome, Order, Withheld, Work};
use aoto_core::{Command, Session, TakeEnd, TakeSummary, TakeTurn};
use aoto_file::recovery::Folder;
use aoto_file::takes::About;
use aoto_file::watched::Touch;
use aoto_file::{AssetFolder, Disk, SoundHome};
use aoto_ipc::strategies::{aim, any_request};
use aoto_ipc::{
    AssetState, AssetStatus, BounceOrder, BounceWhat, ExportFormat, ExportOrder, ExportTail,
    ExportWhat, FailureKind, ImportTarget, JobId, MidiExportOrder, MidiOrder, MidiWhat, PresetSeen,
    Request, SliceBy, SliceOrder, SlotRef, TableCutOrder, View,
};
use aoto_props::Locked;
use proptest::prelude::*;

use crate::jobs::{Kind, Scene};
use crate::studio::*;

/// 錠の中で触ってよい理由。`None` なら、触らない。
#[derive(Clone, Copy)]
pub struct Allowed {
    /// 依頼を受けるところ ([`App::execute_apart`] が返るまで)。仕事にならない依頼は、その全部。
    pub start: Option<&'static str>,
    /// 仕事の確定。
    commit: Option<&'static str>,
}

const NEVER: Allowed = Allowed {
    start: None,
    commit: None,
};

/// 写し終えた音を、参照と一緒に置く。
const PLACES: &str =
    "写し終えた音を正式な名前にするのは、参照を足す文書が、頼まれたときのままと言えるところ";
/// 片付ける・戻す・どれを片付けられるかを答える。
const MOVES: &str = "使われていない音かは、参照がもう増えないところでしか決まらない";

/// 決まり。依頼を足すと、ここがコンパイルできなくなる: まず [`NEVER`] に入れ、触るなら理由を書く。
///
/// 始まりと確定は、別に数える。例外は、場面 ([`SETTINGS`]) で本当に触るものだけ: 触らなくなったら、ここから消すまで落ちる。
pub fn allowed(request: &Request) -> Allowed {
    let commit = |why| Allowed {
        commit: Some(why),
        ..NEVER
    };
    match request {
        Request::Recover { .. }
        | Request::AssetImport { .. }
        | Request::AssetsImport { .. }
        | Request::AssetLocate { .. }
        | Request::AssetCollect { .. }
        | Request::TakeRecover { .. }
        | Request::Bounce { .. }
        | Request::PresetLoad { .. } => commit(PLACES),
        // 尋ねるだけなら、何も置かない。
        Request::TableCut { order, .. } if !order.dry_run => commit(PLACES),
        Request::AssetPurge { .. } | Request::AssetRestore { .. } | Request::AssetUnused => {
            commit(MOVES)
        }
        // 書くのは、アプリ本体では、いつも別のスレッド。
        Request::Save { .. }
        | Request::MidiExport { .. }
        | Request::Export { .. }
        | Request::Show
        | Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::Touch { .. }
        | Request::New { .. }
        | Request::Open { .. }
        | Request::RecoveryDiscard { .. }
        | Request::Quit { .. }
        | Request::SampleOutline { .. }
        | Request::TableOutline { .. }
        | Request::ClipDetail { .. }
        | Request::ClipTempo { .. }
        | Request::LineDetail { .. }
        | Request::JobStatus { .. }
        | Request::JobCancel { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::Meters
        | Request::MeterReset
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. }
        | Request::MidiStatus
        | Request::MidiSet { .. }
        | Request::MidiSend { .. }
        | Request::MidiLearn { .. }
        | Request::MonitorListen { .. }
        | Request::RecordStart { .. }
        | Request::RecordStop { .. }
        | Request::SongRecordStart { .. }
        | Request::SongRecordStop { .. }
        | Request::SongRecordCancel { .. }
        | Request::TakeStatus { .. }
        | Request::TakeDiscard { .. }
        | Request::ClipSlice { .. }
        | Request::TableCut { .. }
        | Request::ClipHear { .. }
        | Request::AssetVerify
        | Request::MidiRead { .. }
        | Request::MidiImport { .. }
        | Request::TakeList
        | Request::PresetList
        | Request::PresetSave { .. }
        | Request::PresetRename { .. }
        | Request::PresetDelete { .. }
        | Request::LibrarySet { .. }
        | Request::Keys
        | Request::KeysSet { .. }
        | Request::KeysReset { .. }
        | Request::SoundFolderRemove { .. }
        | Request::PadPlay { .. }
        | Request::SoundPlay { .. }
        | Request::SoundStop
        | Request::SoundPlaySet { .. }
        | Request::SoundFolders
        | Request::SoundFolderAdd { .. }
        | Request::SoundScan { .. }
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. }
        | Request::SoundTempo { .. } => NEVER,
    }
}

/// 1 つの場面: 依頼と、それを通せる状態のアプリ。
pub type Setting = (&'static str, Kind, fn(&mut Scene<Disk>) -> Request);

pub const SETTINGS: [Setting; 42] = [
    ("Show", Kind::Import, |_| Request::Show),
    ("Dispatch", Kind::Import, |_| tempo()),
    ("Batch", Kind::Import, |_| Request::Batch {
        commands: vec![Command::TempoSet { bpm: 91.0 }],
        expected: ANY,
        gesture: None,
    }),
    ("New", Kind::Import, |_| Request::New { expected: ANY }),
    ("Open", Kind::Import, |scene| {
        open(scene.workspace.at("songs/other.aoto"))
    }),
    ("Save", Kind::Import, |scene| {
        run(&mut scene.app, &tempo());
        save(None)
    }),
    ("Save", Kind::SaveAs, |scene| scene.asked()),
    ("Recover", Kind::Recover, |scene| scene.asked()),
    ("Recover", Kind::Import, |scene| {
        // 保存した曲の、保存していない編集を残して落ちる。取り戻すときに、ファイルが前のままかを見る。
        run(&mut scene.app, &tempo());
        scene.app.flush();
        drop(std::mem::replace(
            &mut scene.app,
            App::new(Session::default(), |_| {}),
        ));
        let (works, received) = channel();
        scene.app = scene.workspace.app_on(scene.files).with_worker(works);
        scene.works = received;
        recover_first(&scene.app)
    }),
    ("Recover", Kind::Recover, |scene| {
        run(
            &mut scene.app,
            &open(scene.workspace.at("songs/other.aoto")),
        );
        scene.asked()
    }),
    ("RecoveryDiscard", Kind::Recover, |scene| {
        Request::RecoveryDiscard {
            journal: scene.app.view().recovery[0].journal,
            expected: ANY,
        }
    }),
    ("Quit", Kind::Import, |_| Request::Quit {
        discard: true,
        expected: ANY,
    }),
    ("AssetImport", Kind::Import, |scene| scene.asked()),
    ("AssetImport", Kind::Slice, |scene| scene.asked()),
    ("AssetsImport", Kind::Several, |scene| scene.asked()),
    ("MidiExport", Kind::Import, |scene| {
        notes(scene);
        midi_export(&scene.workspace)
    }),
    ("MidiRead", Kind::Import, |scene| {
        write_midi(scene);
        Request::MidiRead {
            path: scene.workspace.at("song.mid"),
        }
    }),
    ("MidiImport", Kind::Import, |scene| {
        write_midi(scene);
        for command in [
            Command::TrackAdd { name: "M".into() },
            Command::SceneAdd { name: "S".into() },
        ] {
            run(&mut scene.app, &dispatch(command));
        }
        let project = scene.project();
        let order = MidiOrder {
            path: scene.workspace.at("song.mid"),
            from: 1,
            channel: None,
            track: project.tracks.len().into(),
            scene: project.scenes.len().into(),
            tempos_at: None,
        };
        Request::MidiImport {
            order,
            expected: ANY,
        }
    }),
    ("AssetLocate", Kind::Locate, |scene| scene.asked()),
    ("AssetLocate", Kind::Swap, |scene| scene.asked()),
    ("AssetVerify", Kind::Verify, |scene| scene.asked()),
    ("AssetUnused", Kind::Unused, |scene| scene.asked()),
    ("AssetPurge", Kind::Purge, |scene| scene.asked()),
    ("AssetRestore", Kind::Restore, |scene| scene.asked()),
    ("AssetCollect", Kind::Collect, |scene| scene.asked()),
    ("TakeList", Kind::Import, |_| Request::TakeList),
    ("TakeRecover", Kind::Import, |scene| {
        leave_a_take(&scene.workspace);
        run(
            &mut scene.app,
            &dispatch(Command::AudioTrackAdd { name: "V".into() }),
        );
        run(
            &mut scene.app,
            &dispatch(Command::SceneAdd { name: "S".into() }),
        );
        let project = scene.project();
        let slot = SlotRef {
            track: project.tracks.len().into(),
            scene: project.scenes.len().into(),
        };
        Request::TakeRecover {
            take: TAKE.to_owned(),
            slot,
            lap: None,
            expected: ANY,
        }
    }),
    ("TakeDiscard", Kind::Import, |scene| {
        leave_a_take(&scene.workspace);
        Request::TakeDiscard {
            take: TAKE.to_owned(),
            expected: ANY,
        }
    }),
    ("PresetList", Kind::Import, |_| Request::PresetList),
    ("PresetSave", Kind::Import, |scene| {
        with_sampler(scene);
        preset_save()
    }),
    ("PresetRename", Kind::Import, |scene| {
        Request::PresetRename {
            from: "Warm".to_owned(),
            seen: warm(scene),
            to: "Cold".to_owned(),
            expected: ANY,
        }
    }),
    ("PresetDelete", Kind::Import, |scene| {
        Request::PresetDelete {
            name: "Warm".to_owned(),
            seen: warm(scene),
            expected: ANY,
        }
    }),
    ("LibrarySet", Kind::Import, |scene| {
        let folder = scene.workspace.at("another-library");
        std::fs::create_dir(&folder).expect("dir");
        Request::LibrarySet {
            folder: Some(folder),
            expected: ANY,
        }
    }),
    ("SoundFolderRemove", Kind::Import, |scene| {
        let path = scene.workspace.at("samples");
        std::fs::create_dir(&path).expect("dir");
        // 覚えるのは、リンクをたどったパス。
        let path = path.canonicalize().expect("the real path");
        let add = Request::SoundFolderAdd {
            path: path.clone(),
            expected: ANY,
        };
        finish(scene, &add);
        Request::SoundFolderRemove {
            path,
            expected: ANY,
        }
    }),
    ("PresetLoad", Kind::Import, |scene| {
        with_sampler(scene);
        finish(scene, &preset_save());
        Request::PresetLoad {
            name: "Warm".to_owned(),
            track: 1.into(),
            position: None,
            replaces: None,
            replaces_rack: None,
            chain: None,
            expected: ANY,
        }
    }),
    ("Export", Kind::Import, |scene| {
        with_clip(scene);
        Request::Export {
            order: export(scene.workspace.at("mix.wav")),
        }
    }),
    ("Bounce", Kind::Import, |scene| {
        let track = with_clip(scene);
        let order = BounceOrder {
            track: track.into(),
            what: BounceWhat::Clip {
                scene: 1.into(),
                turns: 1,
                settled: false,
            },
            replace: false,
            sample_rate: None,
        };
        Request::Bounce {
            order,
            expected: ANY,
        }
    }),
    ("TableCut", Kind::Cut, |scene| scene.asked()),
    ("TableCut", Kind::CutOwn, |scene| scene.asked()),
    ("TableCut", Kind::Cut, |scene| {
        let Request::TableCut { order, expected } = scene.asked() else {
            panic!("the kind asks for a cut");
        };
        Request::TableCut {
            order: TableCutOrder {
                dry_run: true,
                ..order
            },
            expected,
        }
    }),
    ("ClipSlice", Kind::Import, |scene| {
        let track = with_clip(scene);
        Request::ClipSlice {
            order: SliceOrder {
                track: track.into(),
                scene: 1.into(),
                by: SliceBy::At { frames: vec![100] },
                dry_run: true,
            },
            expected: ANY,
        }
    }),
    ("ClipHear", Kind::Import, |scene| Request::ClipHear {
        track: with_clip(scene).into(),
        scene: 1.into(),
        start: 0,
        end: 100,
        over: false,
        expected: ANY,
    }),
];

fn tempo() -> Request {
    dispatch(Command::TempoSet { bpm: 90.0 })
}

pub fn midi_export(workspace: &Workspace) -> Request {
    Request::MidiExport {
        order: MidiExportOrder {
            out: workspace.at("song.mid"),
            what: MidiWhat::Clip {
                track: 1.into(),
                scene: 1.into(),
            },
        },
    }
}

fn preset_save() -> Request {
    Request::PresetSave {
        name: "Warm".to_owned(),
        track: 1.into(),
        device: None,
        rack: None,
        overwrite: None,
        expected: ANY,
    }
}

pub fn export(out: PathBuf) -> ExportOrder {
    ExportOrder {
        out,
        what: ExportWhat::Launched {
            scene: Some(1.into()),
            clips: Vec::new(),
            bars: 0.25,
        },
        tail: ExportTail::NONE,
        click: false,
        seed: None,
        sample_rate: 8_000,
        format: ExportFormat::F32,
        stems: false,
        normalize: None,
        lufs: None,
        true_peak: None,
        dither: false,
    }
}

/// 依頼を、仕事になるなら最後まで進める。
fn finish(scene: &mut Scene<Disk>, request: &Request) -> View {
    let view = run(&mut scene.app, request);
    match scene.works.try_recv() {
        Ok(work) => scene.app.execute(work.run()).expect("done"),
        Err(_) => view,
    }
}

/// プリセット「Warm」を保存して、その印を見る。
fn warm(scene: &mut Scene<Disk>) -> PresetSeen {
    with_sampler(scene);
    finish(scene, &preset_save());
    let listed = finish(scene, &Request::PresetList);
    let presets = listed.presets.and_then(|own| own.presets);
    let own = presets.expect("the list").pop();
    own.and_then(|own| own.seen).expect("one's own")
}

/// 1 番めのトラックとシーンに、ノートのあるクリップを置く。
fn notes(scene: &mut Scene<Disk>) {
    for command in [
        Command::TrackAdd { name: "N".into() },
        Command::SceneAdd { name: "S".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "C".into(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        },
    ] {
        run(&mut scene.app, &dispatch(command));
    }
}

/// `song.mid` を書く。
fn write_midi(scene: &mut Scene<Disk>) {
    notes(scene);
    let request = midi_export(&scene.workspace);
    finish(scene, &request);
}

/// 1 番めのトラックを、取り込んだ音を鳴らすサンプラーにする。
fn with_sampler(scene: &mut Scene<Disk>) {
    notes(scene);
    let (track, asset) = (1.into(), 1.into());
    run(
        &mut scene.app,
        &dispatch(Command::TrackSetSample { track, asset }),
    );
}

/// 取り込んだ音を、新しいトラックの 1 番めのシーンに置く。返すのは、そのトラックの番号。
fn with_clip(scene: &mut Scene<Disk>) -> usize {
    let project = scene.project();
    if project.scenes.is_empty() {
        run(
            &mut scene.app,
            &dispatch(Command::SceneAdd { name: "S".into() }),
        );
    }
    let into = ImportTarget::NewAudioTrack { scene: 1.into() };
    let path = scene.workspace.at("snare.wav");
    finish(scene, &import_into(path, into));
    scene.project().tracks.len()
}

const TAKE: &str = "1.1";

/// 前の起動が録り終えて、まだクリップにしていないテイクを残す。
fn leave_a_take(workspace: &Workspace) {
    let elsewhere = workspace.at("other-recovery");
    let folder = Folder::open(&Disk, &elsewhere).expect("a folder");
    let takes = folder.takes(&Disk).expect("takes");
    let about = About {
        version: 1,
        document: "1".to_owned(),
        path: None,
        track: 1,
        track_name: "V".to_owned(),
        scene: 1,
        scene_name: "S".to_owned(),
        sample_rate: 48_000,
        channels: 1,
        started_ms: 0,
    };
    let mut writing = takes.begin(Disk, TAKE, &about).expect("begun");
    writing.samples(&vec![0.25; 4_800]).expect("written");
    writing.checkpoint().expect("on the disk");
    let turn = TakeTurn {
        number: 1,
        start: 0,
        frames: 4_800,
        beats: 0.2,
        complete: true,
    };
    let summary = TakeSummary {
        end: TakeEnd::Asked,
        turns: 1,
        clip: Some(turn),
        timed: true,
        slip_frames: None,
        drifted: false,
        silent: false,
    };
    writing.finish(&summary, &[turn], &[]).expect("finished");
    let kept = workspace.at("recovery/takes");
    std::fs::create_dir_all(&kept).expect("takes");
    std::fs::rename(elsewhere.join("takes").join(TAKE), kept.join(TAKE)).expect("left");
}

/// 依頼の始まりと、仕事の確定で、それぞれ触ったところ。どちらも通る。
struct Seen {
    request: Request,
    start: Vec<Touch>,
    commit: Vec<Touch>,
    /// 済んだあとの様子。
    after: Box<View>,
}

/// 場面のとおりにしたアプリと、錠の中を包むものと、依頼。
pub fn set((name, kind, ask): Setting) -> (Scene<Disk>, Locked, Request) {
    let mut scene = Scene::on(kind, 5_000, Disk);
    let locked = Locked::sparing(&scene.workspace.at("recovery"));
    let at = |name: &str| scene.workspace.at(name);
    let library = LibraryHome::chosen_in(&at("library.json"), at("library"));
    let sounds = SoundHome::at(&at("app"));
    scene.app = (scene.app)
        .with_library(Ok(library))
        .with_sounds(Ok(sounds));
    let request = ask(&mut scene);
    assert_eq!(request.name(), name);
    (scene, locked, request)
}

/// アプリ本体と同じに、読むものを錠の外で読んでから、依頼を実行する。返すのは、答えと、錠の中で触ったところ。
pub fn ask(
    app: &mut App,
    locked: &Locked,
    request: &Request,
) -> (Withheld<Result<View, Error>>, Vec<Touch>) {
    let (ahead, mut touched) = locked.run(|| app.ahead(request));
    let fetched = ahead.map(Ahead::read);
    let (answer, more) = locked.run(|| app.execute_apart(Order::with(request, fetched)));
    touched.extend(more);
    (answer, touched)
}

fn see(setting: Setting) -> Seen {
    let name = setting.0;
    let (mut scene, locked, request) = set(setting);
    let (exporter, waiting) = channel();
    let (given, stores) = channel();
    scene.app = scene.app.with_exporter(exporter).with_storer(given);
    let (answer, start) = ask(&mut scene.app, &locked, &request);
    let answer = answer.wait();
    // 音を鳴らす側のないアプリでは、鳴らすところで断られる。フォルダを探すのは、その前。
    let is_silent = matches!(
        (&request, &answer),
        (Request::ClipHear { .. }, Err(Error::Audio(_)))
    );
    assert!(answer.is_ok() || is_silent, "{name}: {:?}", answer.err());
    let work = scene.works.try_recv().ok();
    let finished = work.map(Work::run);
    let export = waiting.try_recv().ok();
    let written: Option<Exported> = export.map(Exporting::run);
    let (answer, mut commit) = locked.run(|| match (finished, written) {
        (Some(finished), None) => Some(scene.app.execute_apart(finished)),
        (None, Some(written)) => Some(scene.app.execute_apart(written)),
        _ => None,
    });
    if let Some(answer) = answer {
        answer.wait().expect(name);
    }
    // 保存は、写し終えてから始まることもある。
    if let Ok(store) = stores.try_recv() {
        let written = store.run();
        let (answer, confirm) = locked.run(|| scene.app.execute_apart(written));
        commit.extend(confirm);
        answer.wait().expect(name);
    }
    Seen {
        request,
        start,
        commit,
        after: Box::new(scene.app.view()),
    }
}

/// どの場面でも、理由のないところでは触らない。理由のあるところでは、どれかの場面で本当に触る: 触らなくなった例外は、残せない。
#[test]
fn what_touches_the_disk_under_the_lock_is_exactly_what_has_a_reason() {
    let (mut told, mut done) = (BTreeSet::new(), BTreeSet::new());
    for setting in SETTINGS {
        let Seen {
            request,
            start,
            commit,
            ..
        } = see(setting);
        let (name, own) = (request.name(), allowed(&request));
        for (part, why, seen) in [("start", own.start, start), ("commit", own.commit, commit)] {
            assert!(
                why.is_some() || seen.is_empty(),
                "{name} の {part} が、アプリの錠の中で、利用者のディスクに触っています: {seen:?}\n\
                 答えないドライブでは、そこでアプリ全体が止まります。始まりなら錠の前か準備 (`Work::run`) へ、確定なら準備へ \
                 移してください。移せないなら、`allowed` に理由を書いてください。"
            );
            told.extend(why.map(|_| (name, part)));
            if !seen.is_empty() {
                done.insert((name, part));
            }
        }
    }
    let idle: Vec<_> = told.difference(&done).collect();
    assert!(
        idle.is_empty(),
        "もう触らない例外が `allowed` に残っています: {idle:?}"
    );
}

/// 曲のそばに残った、中身のある書きかけ。
pub fn drafts(workspace: &Workspace) -> Vec<PathBuf> {
    let mut folders = vec![workspace.at("songs")];
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("list") {
            let entry = entry.expect("entry");
            let about = entry.metadata().expect("look");
            let is_draft = entry.file_name().to_string_lossy().contains(".aoto-tmp-");
            if about.is_dir() {
                folders.push(entry.path());
            } else if is_draft && about.len() > 0 {
                found.push(entry.path());
            }
        }
    }
    found
}

/// 仕事を、準備のあと、どうやって確定させないか。
const STOPS: [fn(JobId) -> Request; 3] = [
    |job| Request::JobCancel { job: Some(job) },
    |_| Request::New { expected: ANY },
    |_| Request::Quit {
        discard: true,
        expected: ANY,
    },
];

/// 準備が済んでからやめた仕事は、書きかけを残さず、消すのは錠を放してから。確定では触ってよい依頼も、ここに例外はない。
#[test]
fn a_stopped_job_lets_go_of_what_it_prepared_after_the_lock() {
    let mut let_go = BTreeSet::new();
    for setting in SETTINGS {
        for stop in STOPS {
            let (mut scene, locked, request) = set(setting);
            let (answer, _) = ask(&mut scene.app, &locked, &request);
            let started = answer.wait().ok().and_then(|view| view.started);
            let Some((job, work)) = started.zip(scene.works.try_recv().ok()) else {
                // 仕事にしない依頼。
                break;
            };
            let finished = work.run();
            let asked = stop(job);
            // 確定のあいだはやめられない、と断る仕事がある。文書が替われば、それでも確定しない。
            if scene.app.execute(&asked).is_err() && matches!(asked, Request::JobCancel { .. }) {
                continue;
            }
            let (answer, seen) = locked.run(|| scene.app.execute_apart(finished));
            assert_eq!(seen, [], "{} ({:?})", setting.0, stop(job));
            let ((), after) = locked.run(|| drop(answer.wait()));
            if after.iter().any(|touch| touch.what == "remove") {
                let_go.insert(setting.0);
            }
            let left = drafts(&scene.workspace);
            assert!(left.is_empty(), "{} left {left:?}", setting.0);
        }
    }
    for name in [
        "AssetImport",
        "AssetsImport",
        "AssetLocate",
        "AssetCollect",
        "Bounce",
        "TableCut",
        "TakeRecover",
    ] {
        assert!(
            let_go.contains(name),
            "{name} は、消すところまで来ていません"
        );
    }
}

/// 別の場所への保存を断っても、そのために開いたフォルダを閉じるのは、錠を放してから。
#[test]
fn a_refused_save_closes_the_folders_it_opened_after_the_lock() {
    let mut scene = Scene::on(Kind::Import, 5_000, Disk);
    let locked = Locked::sparing(&scene.workspace.at("recovery"));
    let request = save(Some(scene.workspace.at("nowhere/two.aoto")));
    let (answer, seen) = ask(&mut scene.app, &locked, &request);
    assert_eq!(seen, []);
    let (refused, after) = locked.run(|| answer.wait().is_err());
    assert!(refused);
    assert!(after.iter().any(|touch| touch.what == "close"), "{after:?}");
}

/// 音を写す保存も、始まりでも、写し終えたところでも、確かめるところでも触らない。書いたことも確かめる: 何もしなければ、触らないのは当たり前。
#[test]
fn a_save_that_copies_sounds_elsewhere_never_touches_the_disk_under_the_lock() {
    let mut song = None;
    for setting in SETTINGS.iter().filter(|(name, ..)| *name == "Save") {
        let seen = see(*setting);
        assert_eq!(seen.start, []);
        assert_eq!(seen.commit, []);
        if let Request::Save { path: Some(_), .. } = seen.request {
            song = Some(seen.after);
        }
    }
    let song = song.expect("saved elsewhere");
    assert_eq!(song.assets.len(), 2);
    assert!(!song.dirty);
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どの依頼を、どの順に実行しても、同じ。例外にできるのは、[`SETTINGS`] に場面のある依頼だけ。
    #[test]
    fn no_request_touches_the_disk_under_the_lock_without_a_reason(
        steps in prop::collection::vec((any_request(vec!["/nowhere/one.aoto".into()]), 0..4_u8, any::<bool>()), 1..12),
    ) {
        let mut scene = Scene::on(Kind::Import, 5_000, Disk);
        let locked = Locked::sparing(&scene.workspace.at("recovery"));
        // 書き出しは、進めない: 書き先は、テストを動かしたフォルダ。
        let (exporter, _exports) = channel();
        let (given, stores) = channel();
        scene.app = scene.app.with_exporter(exporter).with_storer(given);
        for (request, place, stop) in steps {
            match place {
                0 => drop(scene.app.execute(&Request::New { expected: ANY })),
                1 => drop(scene.app.execute(&open(scene.workspace.at("songs/one.aoto")))),
                _ => {}
            }
            let request = aim(&request, scene.app.document().id());
            let own = allowed(&request);
            prop_assert!(
                (own.start.is_none() && own.commit.is_none())
                    || SETTINGS.iter().any(|(name, ..)| *name == request.name()),
                "{} には、場面がありません", request.name()
            );
            let (answer, start) = ask(&mut scene.app, &locked, &request);
            prop_assert!(own.start.is_some() || start.is_empty(), "start of {:?}: {:?}", request, start);
            drop(answer);
            if let Ok(work) = scene.works.try_recv() {
                let job = Some(work.job());
                let finished = work.run();
                let stopped = stop && scene.app.execute(&Request::JobCancel { job }).is_ok();
                let (answer, commit) = locked.run(|| scene.app.execute_apart(finished));
                prop_assert!(
                    (own.commit.is_some() && !stopped) || commit.is_empty(),
                    "commit of {:?} (stopped: {}): {:?}", request, stopped, commit
                );
                drop(answer);
            }
            while let Ok(store) = stores.try_recv() {
                let written = store.run();
                let (answer, confirm) = locked.run(|| scene.app.execute_apart(written));
                prop_assert!(confirm.is_empty(), "confirm of {:?}: {:?}", request, confirm);
                drop(answer);
            }
            let ((), flushed) = locked.run(|| scene.app.flush());
            prop_assert!(flushed.is_empty(), "while flushing: {:?}", flushed);
        }
    }
}

/// 始めるところで断っていたものが、仕事の中で断られるようになっても、言葉は前と同じで、文書は何も変わらない。画面も CLI も、仕事の終わりを
/// 依頼の答えとして見せる ([`Request::JobStatus`])。
#[test]
fn a_song_whose_folder_is_gone_is_refused_by_the_job_in_the_same_words() {
    let mut refused = BTreeSet::new();
    for setting in SETTINGS {
        let kinds = [
            "AssetImport",
            "AssetsImport",
            "AssetLocate",
            "AssetCollect",
            "AssetRestore",
            "AssetVerify",
            "TakeRecover",
            "Bounce",
            "TableCut",
        ];
        if !kinds.contains(&setting.0) {
            continue;
        }
        let (mut scene, _locked, request) = set(setting);
        // 外の音を切るところを尋ねるだけなら、曲のフォルダは要らない。
        if matches!(&request, Request::TableCut { order, .. } if order.dry_run) {
            continue;
        }
        let named = format!("{request:?}");
        let song = scene.workspace.at("songs/one.aoto");
        std::fs::rename(scene.workspace.at("songs"), scene.workspace.at("away")).expect("gone");
        // 前は、始めるところで、これを答えていた。
        let before = AssetFolder::of_project(&Disk, &song).expect_err("gone");
        let project = scene.project();
        let id = run(&mut scene.app, &request).started.expect("a job");
        let work = scene.works.try_recv().expect("the work");
        let done = scene.app.execute(work.run());
        assert_eq!(scene.project(), project, "{named}");
        if matches!(request, Request::AssetVerify) {
            let view = done.expect("verified");
            let checked = report(&view).verified.as_ref().expect("what it read");
            let unreadable = |own: &AssetState| own.state == AssetStatus::Unreadable;
            assert!(checked.len() == 2 && checked.iter().all(unreadable));
        } else {
            let status = Request::JobStatus { job: id };
            for error in [done.err(), scene.app.execute(&status).err()] {
                let error = error.expect(&named);
                let refusal = aoto_app::refusal(&error);
                assert_eq!(refusal.message, before.to_string(), "{named}");
                assert_eq!(refusal.kind, FailureKind::Rejected, "{named}");
            }
        }
        refused.insert(setting.0);
    }
    assert_eq!(refused.len(), 9);
}
