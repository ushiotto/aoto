//! 録音したテイク: どこで止まっても・何が失敗しても・電源が切れても、届いたと言ったところまでが、ビットまで同じに残る。

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::MetadataExt as _;
use std::path::PathBuf;

use aoto_core::{GapReason, TakeEnd, TakeGap, TakeSummary, TakeTurn};
use aoto_file::assets::{prepare_take, AssetFolder, Held, Task};
use aoto_file::recovery;
use aoto_file::removal::Permit;
use aoto_file::takes::{About, TakeError, TakeState, Takes, Writing, TAKE_VERSION};
use aoto_file::{Dir, Disk, Files, Progress, Replace, LOCK_WAIT};

use crate::faults::{Fault, Faulty, Folder, Op};

pub(crate) const NAME: &str = "0123456789abcdef.1";

pub(crate) fn about() -> About {
    About {
        version: TAKE_VERSION,
        document: "0123456789abcdef.0".to_owned(),
        path: Some(PathBuf::from("song.aoto")),
        track: 3,
        track_name: "Voice".to_owned(),
        scene: 5,
        scene_name: "A".to_owned(),
        sample_rate: 48_000,
        channels: 2,
        started_ms: 1_000,
    }
}

pub(crate) const SUMMARY: TakeSummary = TakeSummary {
    end: TakeEnd::Asked,
    turns: 1,
    clip: None,
    timed: true,
    slip_frames: Some(0),
    drifted: false,
    silent: false,
};

/// テイクの `frame` 番めのフレーム。
fn frame(frame: u64) -> [f32; 2] {
    [frame as f32 + 0.25, -(frame as f32) - 0.5]
}

pub(crate) fn sound(frames: std::ops::Range<u64>) -> Vec<f32> {
    frames.flat_map(frame).collect()
}

/// 欠けたところ (100 フレームめから 50 フレーム)。
pub(crate) const GAP: TakeGap = TakeGap {
    at: 100,
    frames: 50,
    why: GapReason::Overrun,
};

/// 書かれるはずのもの。
fn expected(frames: u64) -> Vec<f32> {
    let silent = GAP.at..GAP.at + GAP.frames;
    (0..frames)
        .flat_map(|at| {
            if silent.contains(&at) {
                [0.0; 2]
            } else {
                frame(at)
            }
        })
        .collect()
}

fn assets_of(folder: &Folder) -> AssetFolder {
    AssetFolder::of_project(&folder.song()).expect("folder")
}

pub(crate) struct Place {
    folder: Folder,
    pub(crate) recovery: recovery::Folder,
}

impl Place {
    pub(crate) fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        let recovery =
            recovery::Folder::open(&Disk, &folder.dir.join("recovery")).expect("recovery");
        Self { folder, recovery }
    }

    pub(crate) fn takes(&self) -> Takes {
        self.recovery.takes(&Disk).expect("takes")
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.folder.dir.join("recovery/takes").join(NAME)
    }

    /// テイクを WAV として取り込んで、その中身 (サンプル) を読む。
    fn imported(&self) -> Result<Vec<f32>, String> {
        let takes = self.takes();
        let take = takes.read(NAME).map_err(|e| e.to_string())?;
        let sound = takes.sound(&take).map_err(|e| e.to_string())?;
        let assets = assets_of(&self.folder);
        let progress = Progress::default();
        let task = Task {
            files: Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let (source, ready) = prepare_take(task, &assets, Held::default(), sound, "Voice.wav")
            .map_err(|e| e.to_string())?;
        ready.commit(&assets).map_err(|e| e.to_string())?;
        assert_eq!((source.channels, source.sample_rate), (2, 48_000));
        assert_eq!(
            (source.frames, source.name.as_str()),
            (take.frames, "Voice.wav")
        );
        let file = File::open(
            assets
                .path()
                .join(aoto_core::asset_file_name(&source.content)),
        );
        let mut wav = aoto_audiofile::WavReader::new(file.expect("asset")).expect("wav");
        let mut samples = vec![0.0; usize::try_from(wav.frames()).expect("small") * 2];
        let read = wav.read(&mut samples).expect("read");
        assert_eq!(read, samples.len());
        #[expect(clippy::cast_possible_truncation, reason = "f32 をそのまま広げた値")]
        Ok(samples.into_iter().map(|x| x as f32).collect())
    }
}

/// 録音 1 本ぶん。どこかで失敗したら、書くスレッドと同じように、終わりだけを書こうとしてやめる。
/// 返すのは、届いたと言われたフレーム数と、最後まで通ったか。
pub(crate) fn record(files: &impl Files, takes: &Takes) -> (u64, bool) {
    let (durable, wrote, finished) = attempt(files, takes);
    (durable, wrote && finished)
}

/// [`record`] の、書けたかと、終わりを書き留められたかを、分けて返すもの。
pub(crate) fn attempt(files: &impl Files, takes: &Takes) -> (u64, bool, bool) {
    let Ok(mut writing) = takes.begin(files, NAME, &about()) else {
        return (0, false, false);
    };
    let wrote = write(&mut writing);
    let durable = writing.durable();
    let summary = TakeSummary {
        end: if wrote.is_ok() {
            TakeEnd::Asked
        } else {
            TakeEnd::WriteFailed
        },
        ..SUMMARY
    };
    let turn = TakeTurn {
        number: 1,
        start: 0,
        frames: durable,
        beats: 1.0,
        complete: false,
    };
    let gaps: &[TakeGap] = if durable > GAP.at { &[GAP] } else { &[] };
    let finished = writing.finish(&summary, &[turn], gaps);
    (durable, wrote.is_ok(), finished.is_ok())
}

pub(crate) fn write(writing: &mut Writing<&impl Files>) -> Result<(), TakeError> {
    writing.samples(&sound(0..60))?;
    writing.checkpoint()?;
    writing.samples(&sound(60..100))?;
    writing.gap(&GAP)?;
    writing.checkpoint()?;
    writing.samples(&sound(150..155))?;
    writing.samples(&sound(155..260))?;
    writing.checkpoint()
}

#[test]
fn a_finished_take_is_read_back_and_imported_bit_for_bit() {
    let place = Place::new("take");
    let takes = place.takes();
    assert_eq!(takes.list().expect("list").takes, []);
    assert_eq!(record(&Disk, &takes), (260, true));
    let listing = takes.list().expect("list");
    let [take] = &listing.takes[..] else {
        panic!("{listing:?}");
    };
    assert_eq!((take.state, take.frames), (TakeState::Finished, 260));
    assert_eq!((&take.about, &take.gaps[..]), (&about(), &[GAP][..]));
    let finished = take.finished.as_ref().expect("finished");
    assert_eq!((finished.summary, finished.turns.len()), (SUMMARY, 1));
    let on_disk: u64 = std::fs::read_dir(place.path())
        .expect("dir")
        .map(|entry| entry.expect("entry").metadata().expect("size").len())
        .sum();
    assert_eq!((take.bytes, listing.bytes()), (on_disk, on_disk));
    assert_eq!(place.imported().expect("imported"), expected(260));

    takes
        .published(&Disk, NAME, "0123456789abcdef.0", 9)
        .expect("mark");
    let take = takes.read(NAME).expect("read");
    assert_eq!((take.state, take.frames), (TakeState::Published, 260));
    // 取り込んだあとも残っていて、もう 1 度取り込める。
    assert_eq!(place.imported().expect("imported"), expected(260));
    takes.discard(&Disk, NAME).expect("discard");
    assert!(!place.path().exists());
    let gone = takes.discard(&Disk, NAME).expect_err("gone");
    assert!(matches!(gone, TakeError::NoSuchTake { .. }));
}

#[test]
fn whatever_stops_the_writer_what_was_durable_is_a_usable_take() {
    let clean = Place::new("take-clean");
    let counting = Faulty::new(Fault::None);
    assert_eq!(record(&counting, &clean.takes()), (260, true));
    let log = counting.log();
    // 始まりは、記録、テイクのフォルダ、置き場のフォルダの順に届いてから、戻る。
    let begun = [
        Op::Create,
        Op::Create,
        Op::Write,
        Op::Sync,
        Op::SyncDir,
        Op::SyncDir,
    ];
    assert_eq!(log[..6], begun);
    // 音を届かせてから記録に書き、記録を届かせる。
    let ends: Vec<&[Op]> = log.split(|op| *op == Op::Write).collect();
    assert!(
        ends.iter()
            .filter(|ops| ops.starts_with(&[Op::Sync]))
            .count()
            >= 7,
        "{log:?}"
    );
    let faults = (0..log.len()).flat_map(|at| {
        [
            Fault::Crash { at, after: false },
            Fault::Crash { at, after: true },
            Fault::Fail { at, after: false },
            Fault::Fail { at, after: true },
            Fault::Full { at },
        ]
    });
    let mut kept = 0;
    for fault in faults {
        let place = Place::new("take-fault");
        let (durable, _, finished) = attempt(&Faulty::new(fault), &place.takes());
        // 前の起動が止まったところから。
        let takes = place.takes();
        let listing = takes.list().expect("list");
        let Some(take) = listing.takes.first() else {
            assert_eq!(durable, 0, "{fault:?}");
            // 何のテイクか分からないものも、隠さず、頼まれれば捨てられる。
            for left in &listing.unreadable {
                takes.discard(&Disk, &left.name).expect("discard");
            }
            assert_eq!(takes.list().expect("list").bytes(), 0, "{fault:?}");
            continue;
        };
        kept += 1;
        assert!(
            take.frames >= durable,
            "{fault:?}: {} < {durable}",
            take.frames
        );
        // 終わりを書き留めたと言ったなら、前の行が書きかけで切れていても、読める。
        assert!(!finished || take.state == TakeState::Finished, "{fault:?}");
        let gaps: &[TakeGap] = if take.frames > GAP.at { &[GAP] } else { &[] };
        assert_eq!(take.gaps, gaps, "{fault:?}");
        if take.frames > 0 {
            let imported = place.imported().expect("imported");
            assert_eq!(imported, expected(take.frames), "{fault:?}");
        }
        takes
            .published(&Disk, NAME, "0123456789abcdef.0", 9)
            .expect("mark");
        assert_eq!(takes.read(NAME).expect("read").state, TakeState::Published);
        takes.discard(&Disk, NAME).expect("discard");
        assert!(!place.path().exists(), "{fault:?}");
    }
    assert!(kept > 50, "{kept}");
}

/// 電源が切れるディスク: 届かせていない書き込みは、なくなりうる。
#[derive(Default)]
struct Volatile {
    /// i ノードごとの、最後に届かせたときの長さ。
    synced: RefCell<BTreeMap<u64, u64>>,
    /// 中の名前を届かせたフォルダ。
    named: RefCell<BTreeSet<PathBuf>>,
    /// あと何回の操作で止まるか。
    left: Cell<usize>,
}

impl Volatile {
    fn step(&self) -> std::io::Result<()> {
        let left = self.left.get();
        if left == 0 {
            return Err(std::io::Error::other("the power is gone"));
        }
        self.left.set(left - 1);
        Ok(())
    }
}

impl Files for Volatile {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        self.step()?;
        Disk.create(dir, name, mode)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        self.step()?;
        Disk.write(file, bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.step()?;
        let found = file.metadata()?;
        self.synced.borrow_mut().insert(found.ino(), found.len());
        Ok(())
    }

    fn rename(&self, _: &Dir, _: &OsStr, _: &OsStr, _: Replace) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.step()?;
        self.named.borrow_mut().insert(dir.path().to_owned());
        Ok(())
    }

    fn relocate(&self, _: &Dir, _: &OsStr, _: &Dir, _: &OsStr) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn unlink(&self, _: &Dir, _: &OsStr, _: Permit) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[test]
fn a_power_loss_never_leaves_a_log_that_promises_more_than_the_audio() {
    for steps in 0..40 {
        // 音のほうだけ・両方とも、届かせていないぶんが、全部か半分 (行の途中まで) 失われる。
        for (lost, kept) in [
            (&["audio.pcm"][..], 0),
            (&["audio.pcm", "take.log"], 0),
            (&["take.log"], 2),
            (&["audio.pcm", "take.log"], 2),
        ] {
            let place = Place::new("take-power");
            let disk = Volatile::default();
            disk.left.set(steps);
            let (durable, _) = record(&disk, &place.takes());
            for name in lost {
                let path = place.path().join(name);
                let Ok(file) = File::options().write(true).open(&path) else {
                    continue;
                };
                let ino = file.metadata().expect("metadata").ino();
                let whole = file.metadata().expect("metadata").len();
                let length = disk.synced.borrow().get(&ino).copied().unwrap_or(0);
                let more = (whole - length).checked_div(kept).unwrap_or(0);
                file.set_len(length + more).expect("cut");
            }
            // 届かせていないフォルダの中の名前も、なくなる。
            let named = disk.named.borrow();
            if !named.contains(&place.path()) {
                for name in ["audio.pcm", "take.log"] {
                    let _ = std::fs::remove_file(place.path().join(name));
                }
            }
            if !named.contains(place.path().parent().expect("parent")) {
                let _ = std::fs::remove_dir_all(place.path());
            }
            let Ok(take) = place.takes().read(NAME) else {
                assert_eq!(durable, 0);
                continue;
            };
            assert!(take.frames >= durable, "{steps}");
            assert!(
                take.gaps.iter().all(|gap| gap.why == GapReason::Overrun),
                "{steps}"
            );
            if take.frames > 0 {
                assert_eq!(place.imported().expect("imported"), expected(take.frames));
            }
        }
    }
}

#[test]
fn a_damaged_log_loses_only_its_damaged_lines() {
    let place = Place::new("take-damaged");
    record(&Disk, &place.takes());
    let path = place.path().join("take.log");
    let whole = std::fs::read(&path).expect("log");
    let state_of = |text: &[u8]| {
        std::fs::write(&path, text).expect("write");
        place
            .takes()
            .read(NAME)
            .map(|take| (take.state, take.frames))
    };
    let text = String::from_utf8(whole.clone()).expect("text");
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let find = |what: &str| {
        lines
            .iter()
            .position(|line| line.contains(what))
            .expect(what)
    };
    let without = |at: usize| {
        let mut lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        lines[at] = lines[at].replace(':', ";");
        lines.concat()
    };
    assert_eq!(state_of(&whole).expect("read"), (TakeState::Finished, 260));
    // JSON としては読めても、書いたときと違う行は使わない。
    let forged = text.replace("{\"frames\":260}", "{\"frames\":999}");
    assert_ne!(forged, text);
    let forged = forged.lines().filter(|line| !line.contains("finished"));
    let forged = forged.collect::<Vec<_>>().join("\n");
    assert_eq!(
        state_of(forged.as_bytes()).expect("read"),
        (TakeState::Writing, 150)
    );
    let durable = without(find("\"durable\""));
    assert_eq!(
        state_of(durable.as_bytes()).expect("read"),
        (TakeState::Finished, 260)
    );
    let finished = without(find("\"finished\""));
    assert_eq!(
        state_of(finished.as_bytes()).expect("read"),
        (TakeState::Writing, 260)
    );
    let about = without(find("\"about\""));
    let error = state_of(about.as_bytes()).expect_err("unreadable");
    assert!(error.to_string().contains("Nothing was changed"), "{error}");
    let listing = place.takes().list().expect("list");
    assert_eq!((listing.takes.len(), listing.unreadable.len()), (0, 1));
    assert!(listing.bytes() > 260 * 8);
    // 音のファイルが縮められていたら、あるところまで。
    std::fs::write(&path, &whole).expect("write");
    let audio = File::options()
        .write(true)
        .open(place.path().join("audio.pcm"));
    audio.expect("audio").set_len(200 * 8 + 3).expect("cut");
    let take = place.takes().read(NAME).expect("read");
    let cut = TakeGap {
        at: 200,
        frames: 60,
        why: GapReason::Cut,
    };
    assert_eq!((take.frames, &take.gaps[..]), (200, &[GAP, cut][..]));
}

#[test]
fn discarding_stops_anywhere_and_can_be_repeated() {
    for at in 0..8 {
        for after in [false, true] {
            let place = Place::new("take-discard");
            record(&Disk, &place.takes());
            let faulty = Faulty::new(Fault::Crash { at, after });
            let done = place.takes().discard(&faulty, NAME).is_ok();
            assert!(done == (faulty.log().len() <= at), "{at}");
            match place.takes().read(NAME) {
                // 何も消していないか、捨てる途中だと分かる。
                Ok(take) => assert!(
                    (take.state == TakeState::Finished && take.frames == 260)
                        || take.state == TakeState::Abandoned,
                    "{at} {after}: {take:?}"
                ),
                Err(TakeError::NoSuchTake { .. }) => continue,
                Err(_) => {}
            }
            place.takes().discard(&Disk, NAME).expect("again");
            assert!(!place.path().exists());
        }
    }
}

#[test]
fn discarding_touches_only_the_files_of_a_take() {
    let place = Place::new("take-foreign");
    let takes = place.takes();
    record(&Disk, &takes);
    let other = place.folder.dir.join("other");
    std::fs::write(&other, "mine").expect("write");
    let note = place.path().join("notes.txt");
    std::fs::write(&note, "mine").expect("write");
    takes
        .discard(&Disk, NAME)
        .expect_err("the folder holds something else");
    assert!(note.exists());
    std::fs::remove_file(&note).expect("remove");
    // 音の名前が、よそのファイルへのリンク。
    std::fs::hard_link(&other, place.path().join("audio.pcm")).expect("link");
    takes.discard(&Disk, NAME).expect_err("a hard link");
    assert_eq!(std::fs::read_to_string(&other).expect("read"), "mine");
    for name in ["..", ".", "", "../other", "a/b", ".lock", "x"] {
        let error = takes.discard(&Disk, name).expect_err(name);
        assert!(matches!(error, TakeError::NoSuchTake { .. }), "{name}");
        takes.begin(&Disk, name, &about()).expect_err(name);
    }
}

#[test]
fn a_take_longer_than_an_asset_is_refused_before_anything_is_copied() {
    let place = Place::new("take-long");
    record(&Disk, &place.takes());
    let mut take = place.takes().read(NAME).expect("read");
    take.frames = aoto_core::MAX_ASSET_BYTES / 8;
    let sound = place.takes().sound(&take).expect("sound");
    let assets = assets_of(&place.folder);
    let progress = Progress::default();
    let task = Task {
        files: Disk,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let error = prepare_take(task, &assets, Held::default(), sound, "x.wav");
    let error = error.map(drop).expect_err("too long");
    assert!(error.to_string().contains("more than the limit"), "{error}");
    assert!(!assets.path().exists());
}
