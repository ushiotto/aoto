//! 音声ファイルの取り込み・持っていく・戻す・片付けるが、どこで止まっても・何が失敗しても、書きかけを正式な名前に残さず、
//! 誰かのものかもしれないファイルを上書きも削除もしないこと。

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use aoto_core::{asset_file_name, AssetSource, Command, Session, MAX_ASSET_BYTES};
use aoto_file::assets::{self, Located, Task};
use aoto_file::{
    AssetCheck, AssetError, AssetFolder, Belief, Depth, Disk, FileError, Files, Held, Identify,
    Identity, LeftFile, Progress, References, LOCK_WAIT,
};
use aoto_props::{Op, Over};
use proptest::prelude::*;

use crate::faults::{files_in, Fault, Faulty, Folder};

/// 16 bit モノラルの WAV。`seed` が違えば中身も違う。
pub fn wav(frames: u16, seed: u8) -> Vec<u8> {
    let bytes = 0..u32::from(frames) * 2;
    let data: Vec<u8> = bytes
        .map(|i| seed.wrapping_add(i.to_le_bytes()[0]))
        .collect();
    aoto_cases::wav(aoto_cases::Shape::MONO, &data)
}

/// 準備と確定を、続けて行う (スレッドを持たない呼び手と同じ)。
fn task<F>(files: F, progress: &Progress) -> Task<'_, F> {
    Task {
        files,
        wait: LOCK_WAIT,
        progress,
    }
}

fn import(files: &impl Files, folder: &AssetFolder, path: &Path) -> Result<AssetSource, FileError> {
    let progress = Progress::default();
    let (source, ready) =
        assets::prepare_import(task(files, &progress), folder, Held::default(), path, None)?;
    ready.commit(folder)?;
    Ok(source)
}

fn locate(
    files: &impl Files,
    folder: &AssetFolder,
    path: &Path,
    wanted: &Identity,
    replace: bool,
) -> Result<Located, FileError> {
    let (progress, held) = (Progress::default(), Held::default());
    let task = task(files, &progress);
    let (located, ready) = assets::prepare_locate(task, folder, held, path, wanted, replace)?;
    ready.commit(folder)?;
    Ok(located)
}

fn save_bringing(
    files: &impl Files,
    path: &Path,
    session: &Session,
    belief: Belief,
    from: &AssetFolder,
    left: &mut Vec<LeftFile>,
) -> Result<Identity, FileError> {
    aoto_file::check_present(files, path)?;
    let own = aoto_file::contents(path, session)?;
    let writing = own.identity();
    let progress = Progress::default();
    let target = aoto_file::prepare_target(&task(files, &progress), path, belief, writing)?;
    let to = AssetFolder::of_project(&Disk, path)?;
    let contents = session.asset_contents();
    let task = task(files, &progress);
    let ready = assets::prepare_bring(task, from, &to, Held::default(), &contents)?;
    let own = (session, &own);
    aoto_file::save_bringing(files, LOCK_WAIT, path, own, target, ready, left)
}

/// `folder` に、プロジェクト `song.aoto` のアセットのフォルダと、取り込むファイルを用意する。
struct Studio {
    folder: Folder,
}

impl Studio {
    fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        std::fs::create_dir(folder.dir.join("in")).expect("dir");
        Self { folder }
    }

    fn source(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.folder.dir.join("in").join(name);
        std::fs::write(&path, bytes).expect("source");
        path
    }

    fn assets(&self) -> AssetFolder {
        AssetFolder::of_project(&Disk, &self.folder.song()).expect("folder")
    }

    fn dir(&self) -> PathBuf {
        self.folder.dir.join("song.aoto.assets")
    }

    fn import(&self, files: &impl Files, path: &Path) -> Result<AssetSource, FileError> {
        import(files, &self.assets(), path)
    }

    /// 中身の名前のファイルは、どれも名前どおりの中身。返すのは、その数。
    fn whole_files(&self) -> usize {
        whole_files(&self.dir())
    }
}

fn whole_files(dir: &Path) -> usize {
    if !dir.exists() {
        return 0;
    }
    let files = files_in(dir);
    let named = files.iter().filter(|(name, _)| !name.starts_with('.'));
    named
        .map(|(name, bytes)| {
            assert_eq!(
                *name,
                asset_file_name(&Identity::of(bytes)),
                "書きかけが正式な名前にあります"
            );
        })
        .count()
}

fn temporaries(dir: &Path) -> usize {
    let names = files_in(dir).into_keys();
    names.filter(|name| name.contains("aoto-tmp")).count()
}

fn with_assets(sources: &[AssetSource]) -> Session {
    let mut session = Session::demo();
    for source in sources {
        let source = Box::new(source.clone());
        session
            .dispatch(&Command::AssetAdd { source })
            .expect("add");
    }
    session
}

fn asset_error(error: FileError) -> AssetError {
    match error {
        FileError::Asset(error) => error,
        other => panic!("{other}"),
    }
}

#[test]
fn an_import_copies_once_syncs_before_the_name_and_reads_the_format_once() {
    let studio = Studio::new("import");
    let bytes = wav(50, 1);
    let kick = studio.source("kick.wav", &bytes);
    let files = Faulty::new(Fault::None);
    let source = studio.import(&files, &kick).expect("import");
    assert_eq!(
        files.log(),
        [
            Op::SyncDir,
            Op::Create,
            Op::Create,
            Op::Write,
            Op::Write,
            Op::Sync,
            Op::Rename,
            Op::SyncDir
        ],
        "fsync は、中身の名前を付ける前 (ファイル) と後 (フォルダ) です (crates/aoto-file/src/assets.rs)"
    );
    assert_eq!(source.content, Identity::of(&bytes));
    assert_eq!(
        (
            source.name.as_str(),
            source.channels,
            source.sample_rate,
            source.frames
        ),
        ("kick.wav", 1, 48_000, 50)
    );
    let name = asset_file_name(&source.content);
    assert_eq!(files_in(&studio.dir())[&name], bytes);

    // 同じ中身は、別の名前のファイルからでも、同じ 1 つを使う (置き換えない)。
    let files = Faulty::new(Fault::None);
    let again = studio.source("copy.wav", &bytes);
    let again = studio.import(&files, &again).expect("again");
    assert_eq!(
        (again.content, again.name.as_str()),
        (source.content, "copy.wav")
    );
    assert!(!files.log().contains(&Op::Rename), "{:?}", files.log());
    assert_eq!(
        files_in(&studio.dir()).into_keys().collect::<Vec<_>>(),
        [".import.lock".to_owned(), name]
    );
    assert_eq!(std::fs::read(&kick).expect("the original"), bytes);
}

/// どの操作の前後で止まっても・失敗しても・空きがなくなっても。
fn every_fault(steps: usize) -> impl Iterator<Item = Fault> {
    (0..steps).flat_map(|at| {
        [
            Fault::Crash { at, after: false },
            Fault::Crash { at, after: true },
            Fault::Fail { at, after: false },
            Fault::Fail { at, after: true },
            Fault::Full { at },
        ]
    })
}

#[test]
fn an_import_that_stops_anywhere_leaves_no_partial_file_under_a_final_name() {
    for fault in every_fault(8) {
        let studio = Studio::new("import-fault");
        let kick = studio.source("kick.wav", &wav(50, 1));
        let files = Faulty::new(fault);
        let imported = studio.import(&files, &kick);
        let full = matches!(fault, Fault::Full { .. });
        // 「空きがない」が起きるのは、書き込み (3 番の書き留めと、4 番の中身) だけ。
        if full && !matches!(fault, Fault::Full { at: 3 | 4 }) {
            imported.expect("no write at that step");
            continue;
        }
        if fault == (Fault::Fail { at: 6, after: true }) {
            // 名前は付いていたのに「失敗した」と言われた。中身の名前にあるものを見て、済んでいると分かる。
            imported.expect("it landed");
            assert_eq!((studio.whole_files(), temporaries(&studio.dir())), (1, 0));
            continue;
        }
        let error = imported.expect_err("the fault");
        if let (true, FileError::Io { source, .. }) = (full, &error) {
            assert_eq!(source.kind(), std::io::ErrorKind::StorageFull);
        }
        studio.whole_files();
        // 次の取り込みは通り、書き留めてあった書きかけは片付く。残るのは、誰のものか言えない、作った直後に止まったものだけ。
        let source = studio.import(&Disk, &kick).expect("the next import");
        let states = studio.assets().check(&Disk, [&source.content], Depth::Full);
        assert_eq!(states, [AssetCheck::Ok], "{fault:?}");
        let unnoted = matches!(
            fault,
            Fault::Crash { at: 1, after: true }
                | Fault::Crash { at: 2, .. }
                | Fault::Crash {
                    at: 3,
                    after: false
                }
                | Fault::Fail { at: 1, after: true }
        );
        assert_eq!(
            temporaries(&studio.dir()),
            usize::from(unnoted),
            "{fault:?}"
        );
        assert_eq!(studio.whole_files(), 1, "{fault:?}");
    }
}

#[test]
fn a_save_elsewhere_brings_the_assets_before_the_project_file_changes() {
    let old = Session::demo();
    let mut steps = 0;
    for fault in std::iter::once(Fault::None).chain(every_fault(23)) {
        let studio = Studio::new("bring");
        let sources: Vec<AssetSource> = [(50, 1), (60, 2)]
            .map(|(frames, seed)| {
                let path = studio.source("a.wav", &wav(frames, seed));
                studio.import(&Disk, &path).expect("import")
            })
            .into();
        let session = with_assets(&sources);
        std::fs::create_dir(studio.folder.dir.join("out")).expect("dir");
        let target = studio.folder.dir.join("out/copy.aoto");
        aoto_file::save(&target, &old, Belief::Unchecked).expect("old");

        let files = Faulty::new(fault);
        let from = studio.assets();
        let save = |files: &Faulty| {
            save_bringing(
                files,
                &target,
                &session,
                Belief::Unchecked,
                &from,
                &mut Vec::new(),
            )
        };
        let saved = save(&files);
        if fault == Fault::None {
            saved.as_ref().expect("save");
            steps = files.log().len();
            // 終わりの 9 つ (書きかけを作る 〜 フォルダの書き出し) が、プロジェクトファイルの置き換え。
            let ops = files.log();
            assert_eq!(
                ops[steps - 9..steps - 7],
                [Op::Create; 2],
                "プロジェクトファイルを書くのは、最後です"
            );
            assert!(!ops[steps - 7..].contains(&Op::Create));
            // フォルダの書き出しは、ファイルがいくつあっても、名前を付け終えてから 1 度。
            assert_eq!(steps, 22);
        }
        // もとのプロジェクトのままか、すべてのアセットがそろった新しいプロジェクト。間はない。
        let now = aoto_file::load(&target).unwrap_or_else(|error| panic!("{fault:?}: {error}"));
        let to = AssetFolder::of_project(&Disk, &target).expect("folder");
        if now == session {
            let contents = sources.iter().map(|source| &source.content);
            assert_eq!(
                to.check(&Disk, contents, Depth::Full),
                [AssetCheck::Ok; 2],
                "{fault:?}"
            );
        } else {
            assert_eq!(now, old, "{fault:?}");
            assert!(saved.is_err(), "{fault:?}");
        }
        whole_files(&to.path());
        // もとのフォルダは変わらず、もう 1 度保存すれば通る。
        assert_eq!(studio.whole_files(), 2, "{fault:?}");
        save(&Faulty::new(Fault::None)).unwrap_or_else(|error| panic!("{fault:?}: {error}"));
        assert_eq!(
            aoto_file::load(&target).expect("load"),
            session,
            "{fault:?}"
        );
        assert_eq!(whole_files(&to.path()), 2, "{fault:?}");
    }
    assert!(steps > 0);
}

#[test]
fn a_save_elsewhere_never_replaces_a_different_file_and_leaves_missing_ones_behind() {
    let studio = Studio::new("collision");
    let kick = studio.source("kick.wav", &wav(50, 1));
    let kick = studio.import(&Disk, &kick).expect("import");
    let gone = AssetSource {
        content: Identity::from_digest(kick.content.bytes(), [7; 32]),
        ..kick.clone()
    };
    let session = with_assets(&[gone.clone(), kick.clone()]);
    let target = studio.folder.dir.join("copy.aoto");
    let theirs = studio
        .folder
        .dir
        .join("copy.aoto.assets")
        .join(asset_file_name(&kick.content));
    std::fs::create_dir(theirs.parent().expect("parent")).expect("dir");
    std::fs::write(&theirs, "someone's").expect("theirs");
    let left = std::cell::RefCell::new(Vec::new());
    let save = |belief| {
        save_bringing(
            &Disk,
            &target,
            &session,
            belief,
            &studio.assets(),
            &mut left.borrow_mut(),
        )
    };
    // プロジェクトファイルを置き換えてよいと言われていても、アセットは置き換えない。
    aoto_file::save(&target, &Session::demo(), Belief::Unchecked).expect("old");
    let old = std::fs::read(&target).expect("old");
    let error = save(Belief::Unchecked).expect_err("a different file");
    assert!(matches!(error, FileError::Foreign { .. }), "{error}");
    assert_eq!(std::fs::read(&theirs).expect("theirs"), b"someone's");
    assert_eq!(std::fs::read(&target).expect("project"), old);
    // 競合している保存は、アセットも持っていかない。
    std::fs::remove_file(&theirs).expect("remove");
    save(Belief::Absent).expect_err("a conflict");
    assert!(!theirs.exists());
    // ないものは持っていけないが、保存は止めない。
    save(Belief::Unchecked).expect("save");
    let states = AssetFolder::of_project(&Disk, &target)
        .expect("folder")
        .check(&Disk, [&gone.content, &kick.content], Depth::Full);
    assert_eq!(states, [AssetCheck::Missing, AssetCheck::Ok]);
}

/// 期待する断りか。
type Expected = fn(&AssetError) -> bool;

#[test]
fn a_file_that_is_not_a_complete_supported_wav_is_refused_before_anything_is_made() {
    let studio = Studio::new("refused");
    let good = wav(50, 1);
    let edited = |at: usize, bytes: &[u8]| {
        let mut file = good.clone();
        file[at..at + bytes.len()].copy_from_slice(bytes);
        file
    };
    let mut double = edited(16, &16_u32.to_le_bytes());
    double.splice(
        20..36,
        [3, 0, 1, 0, 0x80, 0xbb, 0, 0, 0, 0xdc, 5, 0, 8, 0, 64, 0],
    );
    double.truncate(44 + 96);
    double[4..8].copy_from_slice(&(36_u32 + 96).to_le_bytes());
    double[40..44].copy_from_slice(&96_u32.to_le_bytes());
    let mut eight = edited(32, &[1, 0, 8, 0]);
    eight[28..32].copy_from_slice(&48_000_u32.to_le_bytes());
    let mut three = edited(22, &[3, 0]);
    three[28..34].copy_from_slice(&[0, 0x65, 4, 0, 6, 0]);
    three.truncate(44 + 96);
    three[4..8].copy_from_slice(&(36_u32 + 96).to_le_bytes());
    three[40..44].copy_from_slice(&96_u32.to_le_bytes());
    let cases: [(&str, Vec<u8>, Expected); 8] = [
        ("empty", Vec::new(), |e| {
            matches!(e, AssetError::Broken { .. })
        }),
        ("text", b"not audio at all".to_vec(), |e| {
            matches!(e, AssetError::Broken { .. })
        }),
        ("truncated", good[..good.len() - 1].to_vec(), |e| {
            matches!(e, AssetError::Broken { .. })
        }),
        ("lying data", edited(40, &u32::MAX.to_le_bytes()), |e| {
            matches!(e, AssetError::Broken { .. })
        }),
        ("lying riff", edited(4, &u32::MAX.to_le_bytes()), |e| {
            matches!(e, AssetError::Broken { .. })
        }),
        ("64 bit float", double, |e| {
            matches!(e, AssetError::Unsupported { .. })
        }),
        ("8 bit", eight, |e| {
            matches!(e, AssetError::Unsupported { .. })
        }),
        ("three channels", three, |e| {
            matches!(e, AssetError::OutOfRange { .. })
        }),
    ];
    for (name, bytes, expected) in cases {
        let path = studio.source("x.wav", &bytes);
        let error = asset_error(studio.import(&Disk, &path).expect_err(name));
        assert!(expected(&error), "{name}: {error:?}");
    }
    // 大きすぎるファイル (中身のない穴) と、ファイルでないもの。どちらも、読まずに断る。
    let huge = studio.source("huge.wav", b"");
    let file = File::options().write(true).open(&huge).expect("open");
    file.set_len(MAX_ASSET_BYTES + 1).expect("sparse");
    let error = asset_error(studio.import(&Disk, &huge).expect_err("huge"));
    assert!(matches!(error, AssetError::TooLarge { .. }), "{error}");
    let error = studio
        .import(&Disk, &studio.folder.dir)
        .expect_err("a folder");
    assert!(matches!(asset_error(error), AssetError::NotAFile { .. }));
    let error = studio
        .import(&Disk, Path::new("/no/such.wav"))
        .expect_err("missing");
    assert!(matches!(error, FileError::Io { .. }), "{error}");
    assert!(
        !studio.dir().exists(),
        "断った取り込みが、フォルダを作りました"
    );
}

/// 写しているあいだに (最初の書き込みのところで)、もとのファイルを書き換える。
struct Meddling<F: Fn()>(F);

aoto_props::files!([F: Fn()] Meddling<F>);
impl<F: Fn()> Over for Meddling<F> {
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        (self.0)();
        Disk.write(file, bytes)
    }
}

#[test]
fn a_source_that_changes_while_it_is_copied_is_refused() {
    let studio = Studio::new("changing");
    let kick = studio.source("kick.wav", &wav(50, 1));
    let append = || {
        let mut file = File::options().append(true).open(&kick).expect("open");
        file.write_all(b"more").expect("append");
    };
    let rewrite = || {
        let mut file = File::options().write(true).open(&kick).expect("open");
        file.seek(SeekFrom::Start(60)).expect("seek");
        file.write_all(b"other").expect("write");
    };
    let meddlers: [&dyn Fn(); 2] = [&append, &rewrite];
    for meddle in meddlers {
        std::fs::write(&kick, wav(50, 1)).expect("reset");
        let error = studio
            .import(&Meddling(meddle), &kick)
            .expect_err("changed");
        assert!(matches!(
            asset_error(error),
            AssetError::SourceChanged { .. }
        ));
        assert_eq!((studio.whole_files(), temporaries(&studio.dir())), (0, 0));
    }
}

#[test]
fn links_never_lead_an_asset_out_of_its_folder() {
    let studio = Studio::new("links");
    let bytes = wav(50, 1);
    let kick = studio.source("kick.wav", &bytes);
    let elsewhere = studio.folder.dir.join("elsewhere");
    std::fs::create_dir(&elsewhere).expect("dir");
    symlink(&elsewhere, studio.dir()).expect("link");
    // フォルダがリンク。
    let error = studio.import(&Disk, &kick).expect_err("a linked folder");
    assert!(matches!(error, FileError::Foreign { .. }), "{error}");
    let content = Identity::of(&bytes);
    let states = studio.assets().check(&Disk, [&content], Depth::Quick);
    assert_eq!(states, [AssetCheck::Unreadable]);
    purge(&studio, BTreeSet::new()).expect_err("purge");
    assert_eq!(files_in(&elsewhere).len(), 0);
    // 中身の名前がリンク。指す先の中身が合っていても、アセットではない。
    std::fs::remove_file(studio.dir()).expect("unlink");
    std::fs::create_dir(studio.dir()).expect("dir");
    let name = studio.dir().join(asset_file_name(&content));
    symlink(&kick, &name).expect("link");
    for depth in [Depth::Quick, Depth::Full] {
        assert_eq!(
            studio.assets().check(&Disk, [&content], depth),
            [AssetCheck::Changed]
        );
    }
    let error = studio.import(&Disk, &kick).expect_err("a linked name");
    assert!(matches!(error, FileError::Foreign { .. }), "{error}");
    let done = purge(&studio, BTreeSet::new()).expect("purge");
    assert_eq!((done.files.len(), done.left.len()), (0, 1), "{done:?}");
    assert!(name.is_symlink());
    assert_eq!(std::fs::read(&kick).expect("the original"), bytes);
}

#[test]
fn a_missing_asset_comes_back_only_from_the_same_content_or_an_explicit_replacement() {
    let studio = Studio::new("locate");
    let (bytes, other) = (wav(50, 1), wav(50, 2));
    let kick = studio.source("kick.wav", &bytes);
    let hat = studio.source("hat.wav", &other);
    let content = studio.import(&Disk, &kick).expect("import").content;
    let name = studio.dir().join(asset_file_name(&content));
    let state = |depth| studio.assets().check(&Disk, [&content], depth)[0];
    let locate = |files: &Faulty, path: &Path, replace| {
        locate(files, &studio.assets(), path, &content, replace)
    };
    let disk = Faulty::new(Fault::None);

    // 長さを変えずに書き換えられたことは、中身を読まないと分からない。長さが違えば、読まなくても分かる。
    std::fs::write(&name, &other).expect("change");
    assert_eq!(
        (state(Depth::Quick), state(Depth::Full)),
        (AssetCheck::Ok, AssetCheck::Changed)
    );
    std::fs::write(&name, "someone's").expect("change");
    assert_eq!(state(Depth::Quick), AssetCheck::Changed);

    let error = asset_error(locate(&disk, &hat, false).expect_err("another content"));
    assert!(matches!(error, AssetError::Different { .. }), "{error}");
    assert_eq!(std::fs::read(&name).expect("untouched"), b"someone's");
    assert_eq!(temporaries(&studio.dir()), 0);

    // どこで止まっても、よけたファイルは消えない。
    for fault in every_fault(6) {
        let _ = locate(&Faulty::new(fault), &kick, false);
        let kept = files_in(&studio.dir())
            .into_values()
            .any(|bytes| bytes == b"someone's");
        assert!(kept, "{fault:?}: 誰かのファイルを消しました");
    }
    assert_eq!(locate(&disk, &kick, false).expect("locate"), Located::Found);
    assert_eq!(state(Depth::Full), AssetCheck::Ok);

    std::fs::remove_file(&name).expect("lose");
    assert_eq!(state(Depth::Quick), AssetCheck::Missing);
    let replaced = locate(&disk, &hat, true).expect("replace");
    let Located::Replacement(source) = replaced else {
        panic!("{replaced:?}");
    };
    assert_eq!(
        (source.content, source.name.as_str()),
        (Identity::of(&other), "hat.wav")
    );
    assert_eq!(state(Depth::Quick), AssetCheck::Missing);
}

#[test]
fn a_purge_moves_only_whole_assets_that_nothing_reaches() {
    let studio = Studio::new("purge");
    let song = studio.folder.song();
    let import = |seed| {
        let path = studio.source("a.wav", &wav(50, seed));
        studio.import(&Disk, &path).expect("import")
    };
    let (used, undone, kept, unused) = (import(1), import(2), import(3), import(4));
    let mut session = with_assets(&[used.clone(), undone.clone()]);
    session.dispatch(&Command::Undo).expect("undo");
    aoto_file::save(&song, &session, Belief::Unchecked).expect("save");
    // 誰かが置いたもの、よけたもの。
    for name in [
        "notes.txt",
        "kick.wav",
        &format!("{}.aside-0", asset_file_name(&used.content)),
    ] {
        std::fs::write(studio.dir().join(name), "someone's").expect("theirs");
    }
    let before = files_in(&studio.dir());
    let keep = || References {
        keep: BTreeSet::from([kept.content]),
        needed: BTreeSet::new(),
    };
    let clear = || {
        let mut held = Held::default();
        let progress = Progress::default();
        let none = BTreeSet::new();
        let survey = assets::prepare_survey(task(&Disk, &progress), &studio.assets(), &none, true)?;
        aoto_file::purge_assets(survey, (LOCK_WAIT, &progress), &song, &mut held, || {
            Ok::<_, FileError>(keep())
        })
    };
    let used = aoto_file::references_of(&Disk, &song, keep())
        .expect("references")
        .keep;
    let progress = Progress::default();
    let listed = assets::prepare_survey(task(&Disk, &progress), &studio.assets(), &used, false)
        .and_then(|survey| survey.list(&studio.assets(), &used))
        .expect("list");
    assert_eq!(
        progress.bytes(),
        (144, Some(144)),
        "使っていないものだけを読みます"
    );
    let names: Vec<&str> = listed.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, [asset_file_name(&unused.content)]);
    assert_eq!(listed.left.len(), 3, "{listed:?}");
    assert_eq!(files_in(&studio.dir()), before);

    // プロジェクトファイルが読めなければ、何が使われているか分からない。なくても同じ。何も変えない。
    let saved = std::fs::read(&song).expect("read");
    std::fs::write(&song, "garbage").expect("break");
    clear().expect_err("unreadable");
    std::fs::remove_file(&song).expect("remove");
    clear().expect_err("gone");
    assert_eq!(files_in(&studio.dir()), before);
    std::fs::write(&song, saved).expect("restore");

    let done = clear().expect("purge");
    assert_eq!((&done.files, &done.left), (&listed.files, &listed.left));
    let mut left = before;
    let moved = left.remove(&asset_file_name(&unused.content));
    assert_eq!(files_in(&studio.dir()), left);
    let batch = studio.dir().join(done.moved_to.expect("a quarantine"));
    assert_eq!(files_in(&batch).get(names[0]), moved.as_ref());
}

/// `keep` のほかの、使われていないものを片付ける。
fn purge(studio: &Studio, keep: BTreeSet<Identity>) -> Result<aoto_file::Unused, FileError> {
    let (folder, mut held) = (studio.assets(), Held::default());
    let (needed, progress) = (BTreeSet::new(), Progress::default());
    assets::prepare_survey(task(&Disk, &progress), &folder, &keep, true)?.purge(
        &folder,
        &progress,
        &mut held,
        || {
            Ok(References {
                keep: keep.clone(),
                needed,
            })
        },
    )
}

#[test]
fn importers_at_the_same_time_each_get_their_whole_file() {
    // 最初の 1 人が lock ファイルを作る瞬間に重なるよう、新しいフォルダで何度か。
    for _ in 0..12 {
        import_together(&Studio::new("together"));
    }
}

fn import_together(studio: &Studio) {
    let paths: Vec<PathBuf> = (0..8)
        .map(|n| studio.source(&format!("{n}.wav"), &wav(2000, n / 2)))
        .collect();
    std::thread::scope(|scope| {
        for path in &paths {
            scope.spawn(|| studio.import(&Disk, path).expect("import"));
        }
    });
    assert_eq!((studio.whole_files(), temporaries(&studio.dir())), (4, 0));
}

/// 読んだ量を数える入力。
struct Counting(Cursor<Vec<u8>>, u64);

impl Read for Counting {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.0.read(buffer)?;
        self.1 += read as u64;
        Ok(read)
    }
}

impl Seek for Counting {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// ヘッダーに何が書いてあっても、panic せず、ヘッダーだけを読んで答える (書いてある長さのぶんを読んだり、確保したりしない)。
    /// 受け付けたら、書いてある形式は中身の長さと合っている。
    #[test]
    fn a_hostile_header_is_refused_or_told_truthfully(
        edits in prop::collection::vec((0usize..48, any::<u8>()), 0..6),
        cut in prop::option::of(0usize..144),
        junk in prop::collection::vec(any::<u8>(), 0..8),
    ) {
        let mut bytes = wav(50, 1);
        for (at, byte) in edits {
            bytes[at] = byte;
        }
        bytes.truncate(cut.unwrap_or(bytes.len()));
        bytes.extend(junk);
        let mut counting = Counting(Cursor::new(bytes.clone()), 0);
        let _ = aoto_audiofile::WavReader::new(&mut counting);
        prop_assert!(counting.1 <= 256, "ヘッダーのために {} バイト読みました", counting.1);

        let studio = Studio::new("hostile");
        let path = studio.source("x.wav", &bytes);
        if let Ok(source) = studio.import(&Disk, &path) {
            prop_assert_eq!(source.content, Identity::of(&bytes));
            prop_assert!(source.frames * u64::from(source.channels) * 2 <= bytes.len() as u64);
            prop_assert_eq!(studio.whole_files(), 1);
        } else {
            prop_assert_eq!(studio.whole_files(), 0);
        }
    }
}

/// 残すという書き付けに書き足すどこで止まっても、失敗しても、前に残すと言った音は、片付けられない。書き足せたと言ったなら、足した音も。
#[test]
fn a_note_that_keeps_files_holds_the_old_ones_wherever_its_rewriting_stops() {
    let mut steps = 0;
    for fault in std::iter::once(Fault::None).chain(every_fault(12)) {
        let studio = Studio::new("kept");
        let left: Vec<LeftFile> = [1, 2]
            .map(|seed| {
                let path = studio.source("a.wav", &wav(50, seed));
                let source = studio.import(&Disk, &path).expect("import");
                LeftFile {
                    name: asset_file_name(&source.content),
                    reason: "not read".to_owned(),
                }
            })
            .into();
        let folder = studio.assets();
        assets::keep_behind(&Disk, &folder, &left[..1]).expect("the first note");
        let files = Faulty::new(fault);
        let noted = assets::keep_behind(&files, &folder, &left);
        if fault == Fault::None {
            steps = files.log().len();
        }
        assets::retire(&Disk, &folder, None, u64::MAX).expect("the next start");
        let stays = |own: &LeftFile| studio.dir().join(&own.name).exists();
        assert!(stays(&left[0]), "{fault:?}");
        assert!(noted.is_err() || stays(&left[1]), "{fault:?}");
    }
    assert!((4..=12).contains(&steps), "{steps}");
}
