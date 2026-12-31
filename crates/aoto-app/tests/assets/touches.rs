//! どの依頼が、アプリの錠の中で、利用者のファイルのあるディスクに触るか。答えないドライブでは、触ったところで、アプリ全体が止まる。
//!
//! 数えるのは、パスかフォルダから始まる操作 (開く・見る・作る・名前を変える・消す)。開いてあるファイルの読み書きは、数えない: その前に、
//! 必ず開いている。aoto 自身の復旧用のフォルダは、利用者のドライブにはないので、別にする。

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Error, Exported, Exporting, LibraryHome};
use aoto_core::{Command, Session, TakeEnd, TakeSummary, TakeTurn};
use aoto_file::recovery::Folder;
use aoto_file::takes::About;
use aoto_file::{Dir, Disk, Files, Replace, SoundHome, Which};
use aoto_ipc::strategies::{aim, any_request};
use aoto_ipc::{
    BounceOrder, BounceWhat, ExportFormat, ExportOrder, ExportTail, ExportWhat, ImportTarget,
    MidiExportOrder, MidiOrder, MidiWhat, PresetSeen, Request, SliceBy, SliceOrder, SlotRef, View,
};
use aoto_props::{parts::Permit, Over};
use proptest::prelude::*;

use crate::jobs::{Kind, Scene};
use crate::studio::*;

/// 触ったところを、1 つずつ知らせるディスク。
#[derive(Clone)]
struct Told(Sender<PathBuf>);

impl Told {
    fn new() -> (Self, Receiver<PathBuf>) {
        let (tell, told) = channel();
        (Self(tell), told)
    }

    fn at(&self, path: &Path) {
        // 聞く側が先に終わっていても、よい。
        let _ = self.0.send(path.to_owned());
    }
}

aoto_props::files!(Told);
impl Over for Told {
    fn open_folder(&self, which: Which<'_>) -> std::io::Result<Dir> {
        match which {
            Which::At(path) | Which::Exactly(path) => self.at(path),
            Which::From(dir, _) | Which::Inside(dir, _) => self.at(dir.path()),
        }
        Disk.open_folder(which)
    }

    fn open_file(&self, path: &Path) -> std::io::Result<File> {
        self.at(path);
        Disk.open_file(path)
    }

    fn metadata(&self, path: &Path) -> std::io::Result<Metadata> {
        self.at(path);
        Disk.metadata(path)
    }

    fn real_path(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.at(path);
        Disk.real_path(path)
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.at(dir.path());
        Disk.create(dir, name, mode)
    }

    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.at(dir.path());
        Disk.length_of(dir, name)
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.rename(dir, from, to, replace)
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        self.at(from.path());
        self.at(to.path());
        Disk.relocate(from, name, to, new)
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.unlink(dir, name, permit)
    }

    fn make(&self, dir: &Dir, name: &OsStr) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.make(dir, name)
    }

    fn unlink_folder(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        self.at(dir.path());
        Disk.unlink_folder(dir, name, permit)
    }

    fn free(&self, dir: &Dir) -> std::io::Result<u64> {
        self.at(dir.path());
        Disk.free(dir)
    }

    fn sync(&self, _: &File) -> std::io::Result<()> {
        Ok(())
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.at(dir.path());
        Ok(())
    }
}

/// 前に尋ねてから触ったところのうち、aoto の復旧用のフォルダの中でないもの。
fn touched(told: &Receiver<PathBuf>, workspace: &Workspace) -> Vec<PathBuf> {
    let own = workspace.at("recovery");
    let real = std::fs::canonicalize(&own).unwrap_or_else(|_| own.clone());
    let outside = |path: &PathBuf| !path.starts_with(&own) && !path.starts_with(&real);
    told.try_iter().filter(outside).collect()
}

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

/// プロジェクトファイルを書く。
const WRITES: &str = "書くのは、いまの文書がそのままで、ほかの aoto が書いていないと言えるところ";
/// 写し終えた音を、参照と一緒に置く。
const PLACES: &str =
    "写し終えた音を正式な名前にするのは、参照を足す文書が、頼まれたときのままと言えるところ";
/// 片付ける・戻す。
const MOVES: &str = "動かしてよい音かは、参照がもう増えないところでしか決まらない";
/// #482 の続きで、準備へ移す。
const FINDS: &str = "まだ: 音のフォルダを、始めるところで探している。準備で探せる";
/// #482 の続きで、錠の前へ移す。
const READS: &str =
    "まだ: プロジェクトファイルを、錠の中で読んでいる。先に読んで、替えるところだけを中でできる";
/// #482 の続きで、錠の前へ移す。
const AIMS: &str = "まだ: 書き出す先を、錠の中で確かめている。先に見ておける";
/// #482 の続きで、なくす。
const HOLDS: &str =
    "まだ: どの仕事の確定も、曲の音のフォルダを押さえ直す。音を足さない仕事には要らない";

/// 決まり。依頼を足すと、ここがコンパイルできなくなる: まず [`NEVER`] に入れ、触るなら理由を書く。
///
/// 始まりと確定は、別に数える。例外は、場面 ([`SETTINGS`]) で本当に触るものだけ: 触らなくなったら、ここから消すまで落ちる。
pub fn allowed(request: &Request) -> Allowed {
    let start = |why| Allowed {
        start: Some(why),
        ..NEVER
    };
    let commit = |why| Allowed {
        commit: Some(why),
        ..NEVER
    };
    let both = |start, commit| Allowed {
        start: Some(start),
        commit: Some(commit),
    };
    match request {
        Request::Save { .. } => both(WRITES, WRITES),
        Request::Open { .. } => start(READS),
        Request::Recover { .. } => both(READS, HOLDS),
        Request::AssetImport { .. }
        | Request::AssetsImport { .. }
        | Request::AssetLocate { .. }
        | Request::AssetCollect { .. }
        | Request::TakeRecover { .. }
        | Request::Bounce { .. } => both(FINDS, PLACES),
        Request::AssetRestore { .. } => both(FINDS, MOVES),
        Request::AssetPurge { .. } => commit(MOVES),
        Request::AssetVerify => both(FINDS, HOLDS),
        Request::PresetLoad { .. } => commit(PLACES),
        Request::MidiExport { .. } => both(AIMS, HOLDS),
        Request::Export { .. } => start(AIMS),
        Request::ClipHear { .. } => start(FINDS),
        Request::AssetUnused
        | Request::MidiRead { .. }
        | Request::MidiImport { .. }
        | Request::TakeList
        | Request::PresetList
        | Request::PresetSave { .. }
        | Request::PresetRename { .. }
        | Request::PresetDelete { .. }
        | Request::LibrarySet { .. }
        | Request::SoundFolderRemove { .. } => commit(HOLDS),
        Request::Show
        | Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::Touch { .. }
        | Request::New { .. }
        | Request::RecoveryDiscard { .. }
        | Request::Quit { .. }
        | Request::SampleOutline { .. }
        | Request::TableOutline { .. }
        | Request::ClipDetail { .. }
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
        | Request::PadPlay { .. }
        | Request::SoundPlay { .. }
        | Request::SoundStop
        | Request::SoundPlaySet { .. }
        | Request::SoundFolders
        | Request::SoundFolderAdd { .. }
        | Request::SoundScan { .. }
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. } => NEVER,
    }
}

/// 1 つの場面: 依頼と、それを通せる状態のアプリ。
type Setting = (&'static str, Kind, fn(&mut Scene<Told>) -> Request);

const SETTINGS: [Setting; 39] = [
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
        scene.app = scene
            .workspace
            .app_on(scene.files.clone())
            .with_worker(works);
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

fn midi_export(workspace: &Workspace) -> Request {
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

fn export(out: PathBuf) -> ExportOrder {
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
fn finish(scene: &mut Scene<Told>, request: &Request) -> View {
    let view = run(&mut scene.app, request);
    match scene.works.try_recv() {
        Ok(work) => scene.app.execute(work.run()).expect("done"),
        Err(_) => view,
    }
}

/// プリセット「Warm」を保存して、その印を見る。
fn warm(scene: &mut Scene<Told>) -> PresetSeen {
    with_sampler(scene);
    finish(scene, &preset_save());
    let listed = finish(scene, &Request::PresetList);
    let presets = listed.presets.and_then(|own| own.presets);
    let own = presets.expect("the list").pop();
    own.and_then(|own| own.seen).expect("one's own")
}

/// 1 番めのトラックとシーンに、ノートのあるクリップを置く。
fn notes(scene: &mut Scene<Told>) {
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
fn write_midi(scene: &mut Scene<Told>) {
    notes(scene);
    let request = midi_export(&scene.workspace);
    finish(scene, &request);
}

/// 1 番めのトラックを、取り込んだ音を鳴らすサンプラーにする。
fn with_sampler(scene: &mut Scene<Told>) {
    notes(scene);
    let (track, asset) = (1.into(), 1.into());
    run(
        &mut scene.app,
        &dispatch(Command::TrackSetSample { track, asset }),
    );
}

/// 取り込んだ音を、新しいトラックの 1 番めのシーンに置く。返すのは、そのトラックの番号。
fn with_clip(scene: &mut Scene<Told>) -> usize {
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
    start: Vec<PathBuf>,
    commit: Vec<PathBuf>,
}

fn see((name, kind, ask): Setting) -> Seen {
    let (files, told) = Told::new();
    let mut scene = Scene::on(kind, 5_000, files);
    let at = |name: &str| scene.workspace.at(name);
    let library = LibraryHome::chosen_in(&at("library.json"), at("library"));
    let sounds = SoundHome::at(&at("app"));
    scene.app = (scene.app)
        .with_library(Ok(library))
        .with_sounds(Ok(sounds));
    let request = ask(&mut scene);
    assert_eq!(request.name(), name);
    let (exporter, waiting) = channel();
    scene.app = scene.app.with_exporter(exporter);
    touched(&told, &scene.workspace);
    let answer = scene.app.execute_apart(&request);
    let start = touched(&told, &scene.workspace);
    let answer = apart(&told, || answer.wait());
    // 音を鳴らす側のないアプリでは、鳴らすところで断られる。フォルダを探すのは、その前。
    let is_silent = matches!(
        (&request, &answer),
        (Request::ClipHear { .. }, Err(Error::Audio(_)))
    );
    assert!(answer.is_ok() || is_silent, "{name}: {:?}", answer.err());
    let work = scene.works.try_recv().ok();
    let finished = work.map(|work| apart(&told, || work.run()));
    let export = waiting.try_recv().ok();
    let written: Option<Exported> = export.map(|export: Exporting| apart(&told, || export.run()));
    let answer = match (finished, written) {
        (Some(finished), None) => Some(scene.app.execute_apart(finished)),
        (None, Some(written)) => Some(scene.app.execute_apart(written)),
        _ => None,
    };
    let commit = touched(&told, &scene.workspace);
    if let Some(answer) = answer {
        answer.wait().expect(name);
    }
    Seen {
        request,
        start,
        commit,
    }
}

/// 錠の外で進むところ。触ってよいので、忘れる。
fn apart<T>(told: &Receiver<PathBuf>, outside: impl FnOnce() -> T) -> T {
    let done = outside();
    while told.try_recv().is_ok() {}
    done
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

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どの依頼を、どの順に実行しても、同じ。例外にできるのは、[`SETTINGS`] に場面のある依頼だけ。
    #[test]
    fn no_request_touches_the_disk_under_the_lock_without_a_reason(
        steps in prop::collection::vec((any_request(vec!["/nowhere/one.aoto".into()]), 0..4_u8), 1..12),
    ) {
        let (files, told) = Told::new();
        let mut scene = Scene::on(Kind::Import, 5_000, files);
        // 書き出しは、進めない: 書き先は、テストを動かしたフォルダ。
        let (exporter, _exports) = channel();
        scene.app = scene.app.with_exporter(exporter);
        for (request, place) in steps {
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
            touched(&told, &scene.workspace);
            let answer = scene.app.execute_apart(&request);
            let start = touched(&told, &scene.workspace);
            prop_assert!(own.start.is_some() || start.is_empty(), "start of {:?}: {:?}", request, start);
            drop(answer);
            if let Ok(work) = scene.works.try_recv() {
                let finished = apart(&told, || work.run());
                let answer = scene.app.execute_apart(finished);
                let commit = touched(&told, &scene.workspace);
                prop_assert!(own.commit.is_some() || commit.is_empty(), "commit of {:?}: {:?}", request, commit);
                drop(answer);
            }
            touched(&told, &scene.workspace);
            scene.app.flush();
            let flushed = touched(&told, &scene.workspace);
            prop_assert!(flushed.is_empty(), "while flushing: {:?}", flushed);
        }
    }
}
