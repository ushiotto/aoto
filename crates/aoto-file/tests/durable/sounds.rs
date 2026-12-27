//! 利用者の音のフォルダを、読むだけで調べ、見つけたものを正しく言い、途中でやめても・壊れても、前の索引を残すこと。

use std::cell::Cell;
use std::ffi::OsStr;
use std::fs::{File, Permissions};
use std::os::unix::fs::{symlink, FileExt as _, MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use aoto_file::assets::{self, Task};
use aoto_file::removal::Permit;
use aoto_file::sounds::{
    FolderState, IndexState, Page, Problem, Query, Sound, Tally, Token, MAX_DEPTH, MAX_FOLDERS,
    MAX_HEADER_BYTES, MAX_PAGE,
};
use aoto_file::{
    AssetError, AssetFolder, Dir, Disk, FileError, Files, Held, Progress, Replace, SoundError,
    SoundHome, LOCK_WAIT,
};

use crate::assets::wav;
use crate::faults::{files_in, Fault, Faulty, Folder};

/// 設定と索引を置くフォルダと、利用者の音のフォルダ。
pub struct Shelf {
    _folder: Folder,
    /// `/var` のようなリンクをたどった、本当の場所。
    dir: PathBuf,
    pub home: SoundHome,
}

impl Shelf {
    pub fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        let dir = std::fs::canonicalize(&folder.dir).expect("real");
        let home = SoundHome::at(&dir.join("app"));
        Self {
            _folder: folder,
            dir,
            home,
        }
    }

    /// 音のフォルダ `name` を作る。
    pub fn root(&self, name: &str) -> PathBuf {
        let root = self.dir.join(name);
        std::fs::create_dir_all(&root).expect("root");
        root
    }

    pub fn app(&self) -> PathBuf {
        self.dir.join("app")
    }

    pub fn index(&self) -> PathBuf {
        self.app().join("sounds.index")
    }

    pub fn add(&self, path: &Path) -> Result<PathBuf, SoundError> {
        with(&Disk, |task| self.home.add(&task, path)).map(|(path, _)| path)
    }

    pub fn remove(&self, path: &Path) -> Result<(), SoundError> {
        with(&Disk, |task| self.home.remove(&task, path)).map(drop)
    }

    pub fn scan(&self) -> u64 {
        with(&Disk, |task| self.home.scan(&task)).expect("scan").0
    }

    pub fn search(&self, query: &Query) -> Result<Page, SoundError> {
        let found = self.home.search(query, &Progress::default());
        found.map(|(page, _)| page)
    }

    pub fn all(&self) -> Vec<Sound> {
        let query = Query {
            limit: Some(MAX_PAGE),
            ..Query::default()
        };
        self.search(&query).expect("search").sounds
    }

    fn found(&self, words: &str) -> Vec<String> {
        let query = Query {
            words: words.to_owned(),
            ..Query::default()
        };
        names(&self.search(&query).expect("search"))
    }

    fn state(&self) -> IndexState {
        self.home.overview().expect("overview").index
    }

    fn tally(&self, at: usize) -> Tally {
        let overview = self.home.overview().expect("overview");
        match &overview.folders[at].state {
            FolderState::Scanned(tally) => tally.clone(),
            other => panic!("not scanned: {other:?}"),
        }
    }
}

pub fn with<F: Files, T>(files: F, run: impl FnOnce(Task<'_, F>) -> T) -> T {
    let progress = Progress::default();
    run(Task {
        files,
        wait: LOCK_WAIT,
        progress: &progress,
    })
}

pub fn put(path: &Path, content: &[u8]) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    std::fs::write(path, content).expect("write");
}

pub fn names(page: &Page) -> Vec<String> {
    let names = page.sounds.iter().map(|sound| {
        let within = sound.path.strip_prefix(&sound.folder).expect("inside");
        within.to_string_lossy().into_owned()
    });
    names.collect()
}

fn words(words: &str) -> Query {
    Query {
        words: words.to_owned(),
        ..Query::default()
    }
}

#[test]
fn folders_are_added_listed_and_removed_and_survive_a_new_start() {
    let shelf = Shelf::new("sound-folders");
    let (kicks, pads) = (shelf.root("Kicks"), shelf.root("Pads"));
    assert_eq!(shelf.home.folders().expect("none"), Vec::<PathBuf>::new());
    assert_eq!(shelf.add(&kicks.join(".")).expect("add"), kicks);
    // リンクは、足すときに 1 度だけたどる。
    let link = shelf.root("links").join("to-pads");
    symlink(&pads, &link).expect("link");
    assert_eq!(shelf.add(&link).expect("add"), pads);
    let again = SoundHome::at(&shelf.app());
    assert_eq!(
        again.folders().expect("list"),
        [kicks.clone(), pads.clone()]
    );
    // なくなったフォルダも外せる。
    std::fs::remove_dir(&kicks).expect("gone");
    shelf.remove(&kicks.join("")).expect("remove");
    assert_eq!(again.folders().expect("list"), [pads]);
}

#[test]
fn a_folder_that_cannot_be_used_is_refused_and_leaves_nothing_behind() {
    let shelf = Shelf::new("sound-refused");
    let outer = shelf.root("outer");
    let inner = shelf.root("outer/inner");
    let file = shelf.root("x").join("a.wav");
    put(&file, &wav(4, 1));
    let refused = |path: &Path| shelf.add(path).expect_err("refused");
    assert!(matches!(refused(&file), SoundError::NotAFolder { .. }));
    assert!(matches!(
        refused(&outer.join("nowhere")),
        SoundError::NotAFolder { .. }
    ));
    assert!(matches!(
        refused(Path::new("outer")),
        SoundError::NotAFolder { .. }
    ));
    let missing = shelf.remove(&outer).expect_err("not listed");
    assert!(matches!(missing, SoundError::NotListed { .. }));
    assert!(
        !shelf.app().exists(),
        "断った依頼が、設定のフォルダを作った"
    );

    shelf.add(&inner).expect("add");
    assert!(matches!(refused(&inner), SoundError::Listed { .. }));
    assert!(matches!(refused(&outer), SoundError::Nested { .. }));
    shelf.remove(&inner).expect("remove");
    shelf.add(&outer).expect("add");
    assert!(matches!(refused(&inner), SoundError::Nested { .. }));
    // 名前の頭が同じだけのフォルダは、入れ子ではない。
    shelf.add(&shelf.root("outer 2")).expect("add");
    for number in 2..MAX_FOLDERS {
        shelf.add(&shelf.root(&format!("f{number}"))).expect("add");
    }
    assert!(matches!(
        refused(&shelf.root("one more")),
        SoundError::TooMany
    ));
}

/// 読めない設定を空とみなすと、次に足したときに、書いてあったものを消してしまう。
#[test]
fn a_setting_that_cannot_be_read_is_neither_ignored_nor_replaced() {
    let shelf = Shelf::new("sound-setting");
    let kicks = shelf.root("Kicks");
    let setting = shelf.root("app").join("sounds.json");
    for text in [
        "not json",
        "{}",
        r#"{"format":"aoto-library","version":1}"#,
        r#"{"format":"aoto-sounds","version":2,"folders":[]}"#,
        r#"{"format":"aoto-sounds","version":1}"#,
        r#"{"format":"aoto-sounds","version":1,"folders":["relative"]}"#,
        r#"{"format":"aoto-sounds","version":1,"folders":[3]}"#,
    ] {
        put(&setting, text.as_bytes());
        for error in [
            shelf.add(&kicks).map(drop),
            shelf.remove(&kicks),
            shelf.home.folders().map(drop),
            shelf.home.overview().map(drop),
            shelf.search(&Query::default()).map(drop),
            with(&Disk, |task| shelf.home.scan(&task)).map(drop),
        ] {
            let error = error.expect_err(text);
            assert!(matches!(error, SoundError::Setting { .. }), "{error}");
        }
        assert_eq!(std::fs::read_to_string(&setting).expect("read"), text);
    }
}

#[test]
fn a_scan_finds_the_sounds_and_says_what_it_left_out() {
    let shelf = Shelf::new("sound-scan");
    let root = shelf.root("Samples");
    put(&root.join("Kick.wav"), &wav(48, 1));
    put(&root.join("Hats/Open/hat.WAV"), &wav(96, 2));
    put(&root.join("Hats/loop.aiff"), b"FORM");
    put(&root.join("notes.txt"), b"text");
    put(&root.join(".hidden.wav"), &wav(4, 3));
    put(&root.join(".cache/in.wav"), &wav(4, 3));
    put(&root.join(".Far away.wav.icloud"), b"bplist");
    put(&root.join("Song.logicx/Media/in.wav"), &wav(4, 3));
    put(&root.join(format!("{}.wav", "a0".repeat(32))), &wav(4, 4));
    symlink(root.join("Kick.wav"), root.join("link.wav")).expect("link");
    symlink(&root, root.join("Hats/loop")).expect("a loop");
    let pipe = root.join("pipe.wav");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo").success());
    shelf.add(&root).expect("add");
    assert_eq!(shelf.state(), IndexState::Missing);
    let folders = shelf.home.overview().expect("overview").folders;
    assert_eq!(folders[0].state, FolderState::Unscanned);
    assert_eq!(shelf.found(""), [""; 0]);

    assert_eq!(shelf.scan(), 2);
    assert_eq!(shelf.state(), IndexState::Ready(2));
    assert_eq!(shelf.found(""), ["Hats/Open/hat.WAV", "Kick.wav"]);
    assert_eq!(
        shelf.tally(0),
        Tally {
            files: 2,
            other_audio: 1,
            links: 2,
            hidden: 2,
            packages: 1,
            not_downloaded: 1,
            own: 1,
            ..Tally::default()
        }
    );
    let sounds = shelf.all();
    let hat = &sounds[0];
    assert_eq!(hat.path, root.join("Hats/Open/hat.WAV"));
    assert_eq!(hat.folder, root);
    assert_eq!(hat.shape, Ok((1, 48_000, 96)));
    assert_eq!((hat.bytes, hat.missing), (44 + 192, false));
}

/// Finder で隠したもの (名前では分からない)。
#[cfg(target_os = "macos")]
#[test]
fn a_file_hidden_in_the_finder_is_left_out() {
    let shelf = Shelf::new("sound-hidden");
    let root = shelf.root("Samples");
    put(&root.join("Kick.wav"), &wav(48, 1));
    let hidden = std::process::Command::new("chflags")
        .arg("hidden")
        .arg(root.join("Kick.wav"))
        .status();
    assert!(hidden.expect("chflags").success());
    shelf.add(&root).expect("add");
    assert_eq!(shelf.scan(), 0);
    assert_eq!(shelf.tally(0).hidden, 1);
}

#[test]
fn unusable_files_are_listed_with_the_reason_that_an_import_would_give() {
    let shelf = Shelf::new("sound-unusable");
    let root = shelf.root("Samples");
    let good = wav(48, 1);
    let edited = |at: usize, bytes: &[u8]| {
        let mut wav = good.clone();
        wav[at..at + bytes.len()].copy_from_slice(bytes);
        wav
    };
    put(&root.join("a empty.wav"), b"");
    put(&root.join("b cut.wav"), &good[..60]);
    // 4 GiB と言う data。
    put(&root.join("c huge.wav"), &edited(40, &[0xff; 4]));
    put(&root.join("d other.wav"), b"RIFX0000WAVE");
    put(&root.join("e format.wav"), &edited(20, &[0x55, 0]));
    // 3 チャンネル、1 フレーム 6 バイト。
    let three = [3, 0, 0x80, 0xbb, 0, 0, 0, 0x65, 4, 0, 6, 0];
    put(&root.join("f channels.wav"), &edited(22, &three));
    let locked = root.join("g locked.wav");
    put(&locked, &good);
    std::fs::set_permissions(&locked, Permissions::from_mode(0o000)).expect("chmod");
    // 小さいチャンクを数えきれないほど並べたファイル。
    let mut many = good[..12].to_vec();
    many.extend(b"junk\0\0\0\0".repeat(20_000));
    many.extend(&good[12..]);
    let size = u32::try_from(many.len() - 8).expect("size").to_le_bytes();
    many[4..8].copy_from_slice(&size);
    put(&root.join("h many.wav"), &many);
    shelf.add(&root).expect("add");
    shelf.scan();
    let shapes: Vec<_> = shelf.all().into_iter().map(|sound| sound.shape).collect();
    assert_eq!(
        shapes,
        [
            Err(Problem::Broken),
            Err(Problem::Broken),
            Err(Problem::Broken),
            Err(Problem::Broken),
            Err(Problem::Unsupported),
            Err(Problem::OutOfRange),
            Err(Problem::Unreadable),
            Err(Problem::GaveUp),
        ]
    );
    let tally = shelf.tally(0);
    assert_eq!((tally.files, tally.unusable, tally.gave_up), (8, 8, 1));

    // 読めるようになったら、見た目が変わらなくても (ここでは変わるが)、次に読む。ほかは開かない。
    std::fs::set_permissions(&locked, Permissions::from_mode(0o644)).expect("chmod");
    assert_eq!(shelf.scan(), 1);
    assert_eq!(shelf.found("locked"), ["g locked.wav"]);
    assert_eq!(shelf.all()[6].shape, Ok((1, 48_000, 48)));
}

/// 読むバイト数を数える。
#[derive(Default)]
struct Counting {
    reads: Cell<u64>,
}

impl Files for Counting {
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = Disk.read(file, buffer)?;
        if !is_ours(file) {
            self.reads.set(self.reads.get() + read as u64);
        }
        Ok(read)
    }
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
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        Disk.sync_dir(dir)
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

/// 音の前に 8 MiB の絵などのチャンクがあっても、飛ばして形が分かる。読むのは、少しだけ。
#[test]
fn a_large_chunk_before_the_sound_is_skipped_without_reading_it() {
    let shelf = Shelf::new("sound-header");
    let root = shelf.root("Samples");
    let plain = wav(48, 1);
    let mut large = plain[..12].to_vec();
    for name in [b"LIST", b"id3 ", b"bext"] {
        large.extend(name);
        large.extend((8_u32 << 20).to_le_bytes());
        large.resize(large.len() + (8 << 20), 7);
    }
    large.extend(&plain[12..]);
    let size = u32::try_from(large.len() - 8).expect("size").to_le_bytes();
    large[4..8].copy_from_slice(&size);
    put(&root.join("large.wav"), &large);
    shelf.add(&root).expect("add");
    let files = Counting::default();
    with(&files, |task| shelf.home.scan(&task)).expect("scan");
    assert_eq!(shelf.all()[0].shape, Ok((1, 48_000, 48)));
    assert!(files.reads.get() <= 512, "{} bytes", files.reads.get());

    // 小さいチャンクが並ぶファイルでも、上限まで。
    let mut many = plain[..12].to_vec();
    many.extend(b"junk\0\0\0\0".repeat(60_000));
    let size = u32::try_from(many.len() - 8).expect("size").to_le_bytes();
    many[4..8].copy_from_slice(&size);
    put(&root.join("large.wav"), &many);
    // 前の索引と比べるために読むぶんを、数えない。
    std::fs::remove_file(shelf.index()).expect("remove");
    let files = Counting::default();
    with(&files, |task| shelf.home.scan(&task)).expect("scan");
    assert_eq!(files.reads.get(), MAX_HEADER_BYTES);
}

#[test]
fn a_second_scan_opens_only_what_changed() {
    let shelf = Shelf::new("sound-again");
    let root = shelf.root("Samples");
    for name in ["a.wav", "b.wav", "c/d.wav", "c/e.wav"] {
        put(&root.join(name), &wav(48, 1));
    }
    shelf.add(&root).expect("add");
    assert_eq!(shelf.scan(), 4);
    let before = std::fs::metadata(shelf.index()).expect("index");
    assert_eq!(shelf.scan(), 0);
    let after = std::fs::metadata(shelf.index()).expect("index");
    assert_eq!(before.ino(), after.ino(), "同じ索引を書き直した");

    // 長さは同じで、中身と時刻だけが違う。
    let same_length = root.join("a.wav");
    put(&same_length, &wav(48, 9));
    let later = SystemTime::now() + Duration::from_secs(5);
    let file = File::options().write(true).open(&same_length);
    file.expect("open").set_modified(later).expect("time");
    put(&root.join("f.wav"), &wav(24, 1));
    std::fs::remove_file(root.join("b.wav")).expect("remove");
    std::fs::rename(root.join("c"), root.join("g")).expect("rename");
    // 名前を替えたフォルダの中のものは、別の場所なので読む。
    assert_eq!(shelf.scan(), 4);
    assert_eq!(shelf.found(""), ["a.wav", "g/d.wav", "g/e.wav", "f.wav"]);
}

#[test]
fn a_folder_that_cannot_be_read_is_counted_and_the_rest_is_scanned() {
    let shelf = Shelf::new("sound-locked");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    put(&root.join("closed/b.wav"), &wav(48, 1));
    let closed = root.join("closed");
    std::fs::set_permissions(&closed, Permissions::from_mode(0o000)).expect("chmod");
    shelf.add(&root).expect("add");
    shelf.scan();
    std::fs::set_permissions(&closed, Permissions::from_mode(0o755)).expect("chmod");
    assert_eq!(shelf.found(""), ["a.wav"]);
    let tally = shelf.tally(0);
    assert_eq!(tally.unreadable, 1);
    assert_eq!(tally.unreadable_first, ["closed"]);
}

/// 外したディスクの音は、消えたことにしない。戻せば、読み直さずに使える。
#[test]
fn the_sounds_of_a_folder_that_is_gone_stay_and_say_so() {
    let shelf = Shelf::new("sound-gone");
    let (here, away) = (shelf.root("Here"), shelf.root("Away"));
    put(&here.join("a.wav"), &wav(48, 1));
    put(&away.join("b.wav"), &wav(48, 1));
    shelf.add(&here).expect("add");
    shelf.add(&away).expect("add");
    shelf.scan();
    let aside = shelf.root("aside").join("Away");
    std::fs::rename(&away, &aside).expect("unplug");
    for _ in 0..2 {
        assert_eq!(shelf.scan(), 0);
        let missing: Vec<bool> = shelf.all().iter().map(|sound| sound.missing).collect();
        assert_eq!(missing, [false, true]);
        let folders = shelf.home.overview().expect("overview").folders;
        assert!(
            matches!(&folders[1].state, FolderState::Missing(why, tally) if !why.is_empty() && tally.files == 1)
        );
    }
    // リンクに替えられたフォルダは、たどらない。
    symlink(&aside, &away).expect("link");
    shelf.scan();
    assert!(shelf.all()[1].missing);
    std::fs::remove_file(&away).expect("unlink");
    std::fs::rename(&aside, &away).expect("plug");
    assert_eq!(shelf.scan(), 0, "戻ったフォルダを読み直した");
    assert!(!shelf.all()[1].missing);
    // 外したフォルダの音は、調べ直す前から出ない。
    shelf.remove(&away).expect("remove");
    assert_eq!(shelf.found(""), ["a.wav"]);
}

/// aoto の設定か索引 (`{` で始まる)、波形の絵の控え (`aoto-`) か。音は `RIFF`。
fn is_ours(file: &File) -> bool {
    let mut first = [0];
    file.read_at(&mut first, 0).is_ok() && matches!(first, [b'{' | b'a'])
}

/// 音のヘッダーを読む前に、何かをする。失敗したら、その読み込みの失敗。設定と索引の読み込みでは、何もしない。
pub struct Midway<A: Fn() -> std::io::Result<()>>(pub A);

impl<A: Fn() -> std::io::Result<()>> Files for Midway<A> {
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        if !is_ours(file) {
            (self.0)()?;
        }
        Disk.read(file, buffer)
    }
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
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        Disk.sync_dir(dir)
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

/// 調べている途中で外されたディスクでは、残りがすべて「ない」に見える。
#[test]
fn a_folder_that_goes_away_during_the_scan_keeps_what_was_known() {
    let shelf = Shelf::new("sound-midway");
    let root = shelf.root("Samples");
    for name in ["x/a.wav", "y/b.wav", "z/c.wav"] {
        put(&root.join(name), &wav(48, 1));
    }
    shelf.add(&root).expect("add");
    shelf.scan();
    for name in ["x/a.wav", "y/b.wav", "z/c.wav"] {
        put(&root.join(name), &wav(24, 1));
    }
    let aside = shelf.root("aside").join("Samples");
    let files = Midway(|| {
        let _ = std::fs::rename(&root, &aside);
        Ok(())
    });
    with(&files, |task| shelf.home.scan(&task)).expect("scan");
    let known: Vec<_> = shelf.all().iter().map(|sound| sound.shape).collect();
    assert_eq!(known, [Ok((1, 48_000, 48)); 3]);
    assert!(shelf.all().iter().all(|sound| sound.missing));

    // いくつか調べ終えたあとで外れても、新しく見たものと前のものが混ざらない。
    std::fs::rename(&aside, &root).expect("back");
    let progress = Progress::default();
    let files = Midway(|| {
        if progress.found() == 1 {
            let _ = std::fs::rename(&root, &aside);
        }
        Ok(())
    });
    let task = Task {
        files: &files,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    shelf.home.scan(&task).expect("scan");
    let known: Vec<_> = shelf.all().iter().map(|sound| sound.shape).collect();
    assert_eq!(known, [Ok((1, 48_000, 48)); 3]);

    // 外したディスクのあとに、同じ名前の空のフォルダが残っても、同じ。
    std::fs::rename(&aside, &root).expect("back");
    let files = Midway(|| {
        if std::fs::rename(&root, &aside).is_ok() {
            std::fs::create_dir(&root)?;
        }
        Ok(())
    });
    with(&files, |task| shelf.home.scan(&task)).expect("scan");
    let known: Vec<_> = shelf.all().iter().map(|sound| sound.shape).collect();
    assert_eq!(known, [Ok((1, 48_000, 48)); 3]);
    assert!(shelf.all().iter().all(|sound| sound.missing));
}

/// 読めなかったのは、ファイルのせいとは限らない (つながりの悪いディスク)。見た目が同じでも、次には読む。
#[test]
fn a_sound_that_could_not_be_read_is_read_again_by_the_next_scan() {
    let shelf = Shelf::new("sound-again");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    shelf.add(&root).expect("add");
    let files = Midway(|| Err(std::io::Error::other("the disk did not answer")));
    with(&files, |task| shelf.home.scan(&task)).expect("scan");
    assert_eq!(shelf.all()[0].shape, Err(Problem::Unreadable));
    shelf.scan();
    assert_eq!(shelf.all()[0].shape, Ok((1, 48_000, 48)));
}

#[test]
fn folders_that_are_too_deep_are_counted_and_not_entered() {
    let shelf = Shelf::new("sound-deep");
    let root = shelf.root("Samples");
    let deep = |folders: usize| {
        let inner = std::iter::repeat_n("d", folders);
        inner.fold(root.clone(), |at, name| at.join(name))
    };
    put(&deep(MAX_DEPTH - 1).join("in.wav"), &wav(48, 1));
    put(&deep(MAX_DEPTH).join("out.wav"), &wav(48, 1));
    shelf.add(&root).expect("add");
    shelf.scan();
    assert_eq!(shelf.all().len(), 1);
    assert!(shelf.all()[0].path.ends_with("in.wav"));
    let folders = shelf.home.overview().expect("overview").folders;
    assert!(matches!(&folders[0].state, FolderState::Scanned(tally) if tally.too_deep == 1));
}

#[test]
fn a_cancelled_scan_and_a_scan_that_fails_leave_the_index_before_it() {
    let shelf = Shelf::new("sound-cancel");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    shelf.add(&root).expect("add");
    shelf.scan();
    let before = files_in(&shelf.app());
    put(&root.join("b.wav"), &wav(48, 1));
    put(&root.join("c.wav"), &wav(48, 1));

    let progress = Progress::default();
    let files = Midway(|| {
        progress.cancel();
        Ok(())
    });
    let task = Task {
        files: &files,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let stopped = shelf.home.scan(&task).expect_err("cancelled");
    assert!(matches!(stopped, SoundError::Cancelled));
    assert_eq!(files_in(&shelf.app()), before);
    // 名前が返る順はファイルシステムしだいなので、前からある a.wav は、先に数えられていることも、いないこともある。
    assert!(progress.found() <= 2, "やめると言われたあとも、調べ続けた");

    // 索引を書く途中の、どの操作で失敗しても止まっても、前のものか、新しいもの。
    let clean = Faulty::new(Fault::None);
    with(&clean, |task| shelf.home.scan(&task)).expect("scan");
    let steps = clean.log().len();
    assert!(steps > 3);
    let after = files_in(&shelf.app())["sounds.index"].clone();
    for at in 0..steps {
        for fault in [
            Fault::Fail { at, after: false },
            Fault::Crash { at, after: false },
            Fault::Crash { at, after: true },
            Fault::Full { at },
        ] {
            put(&shelf.index(), &before["sounds.index"]);
            let _ = with(&Faulty::new(fault), |task| shelf.home.scan(&task));
            let now = std::fs::read(shelf.index()).expect("index");
            assert!(
                now == before["sounds.index"] || now == after,
                "{fault:?} が、索引を壊した"
            );
        }
    }
}

/// 読めない索引は、ないのと同じ。調べ直せば直り、ほかの何も止めない。
#[test]
fn a_damaged_index_and_one_of_another_version_mean_a_new_scan() {
    let shelf = Shelf::new("sound-damaged");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    put(&root.join("b.wav"), &wav(48, 1));
    shelf.add(&root).expect("add");
    shelf.scan();
    let whole = std::fs::read(shelf.index()).expect("index");
    let text = String::from_utf8(whole.clone()).expect("text");
    let mut damaged: Vec<Vec<u8>> = (0..whole.len())
        .map(|length| whole[..length].to_vec())
        .collect();
    for at in 0..whole.len() {
        let mut flipped = whole.clone();
        flipped[at] ^= 1;
        damaged.push(flipped);
    }
    damaged.push(b"\xff\xfe".to_vec());
    damaged.push([&whole[..], b"\n"].concat());
    for bytes in damaged {
        std::fs::write(shelf.index(), &bytes).expect("damage");
        let state = shelf.state();
        assert!(
            matches!(state, IndexState::Damaged(_) | IndexState::OtherVersion),
            "{state:?}: {}",
            String::from_utf8_lossy(&bytes)
        );
        assert_eq!(shelf.found(""), [""; 0]);
    }
    let newer = text.replacen("\"version\":1", "\"version\":2", 1);
    std::fs::write(shelf.index(), newer).expect("newer");
    assert_eq!(shelf.state(), IndexState::OtherVersion);
    assert_eq!(shelf.scan(), 2);
    assert_eq!(std::fs::read(shelf.index()).expect("index"), whole);
}

#[test]
fn words_are_found_in_names_and_folders_as_macos_compares_names() {
    let shelf = Shelf::new("sound-words");
    let root = shelf.root("Drum Kit");
    // 「が」と「é」を、合成したものと、分けたもので。
    for name in [
        "Kicks/Deep Kick 01.wav",
        "Kicks/tight.wav",
        "Snares/Deep.wav",
        "カ\u{3099}ラス.wav",
        "Caf\u{e9}/loop.wav",
        "Straße.wav",
        "ΟΔΟΣ.wav",
    ] {
        put(&root.join(name), &wav(48, 1));
    }
    shelf.add(&root).expect("add");
    shelf.scan();
    assert_eq!(
        shelf.found("deep"),
        ["Kicks/Deep Kick 01.wav", "Snares/Deep.wav"]
    );
    assert_eq!(shelf.found("KICK deep"), ["Kicks/Deep Kick 01.wav"]);
    assert_eq!(
        shelf.found("kicks"),
        ["Kicks/Deep Kick 01.wav", "Kicks/tight.wav"]
    );
    assert_eq!(
        shelf.found("drum tight"),
        ["Kicks/tight.wav"],
        "根のフォルダの名前"
    );
    assert_eq!(shelf.found("kit/KICKS/t"), ["Kicks/tight.wav"]);
    assert_eq!(shelf.found("ガラス").len(), 1);
    assert_eq!(shelf.found("カラス"), [""; 0], "濁点のない別の名前");
    assert_eq!(shelf.found("CAFE\u{301}"), ["Caf\u{e9}/loop.wav"]);
    assert_eq!(shelf.found("cafe"), [""; 0], "é は e ではない");
    for word in ["STRASSE", "STRAẞE", "straße", "Strasse"] {
        assert_eq!(shelf.found(word), ["Straße.wav"], "{word}");
    }
    assert_eq!(shelf.found("k\u{131}ck"), [""; 0], "点のない ı は別の文字");
    assert_eq!(shelf.found("οδος"), ["ΟΔΟΣ.wav"]);
    assert_eq!(shelf.found("deep\u{3000}kick"), ["Kicks/Deep Kick 01.wav"]);
    assert_eq!(
        shelf.found("aoto-durable"),
        [""; 0],
        "根より上の場所は、相手にしない"
    );
}

#[test]
fn filters_keep_the_ends_and_leave_out_what_has_no_shape() {
    let shelf = Shelf::new("sound-filters");
    let root = shelf.root("Samples");
    put(&root.join("half.wav"), &wav(24_000, 1));
    put(&root.join("quarter.wav"), &wav(12_000, 1));
    put(&root.join("broken.wav"), b"");
    shelf.add(&root).expect("add");
    shelf.scan();
    let found = |query: Query| names(&shelf.search(&query).expect("search"));
    let length = |min, max| Query {
        min_seconds: min,
        max_seconds: max,
        ..Query::default()
    };
    assert_eq!(found(length(Some(0.5), None)), ["half.wav"]);
    assert_eq!(found(length(None, Some(0.25))), ["quarter.wav"]);
    assert_eq!(found(length(Some(0.25), Some(0.5))).len(), 2);
    assert_eq!(found(length(Some(0.26), Some(0.49))), [""; 0]);
    let rate = |rate| Query {
        rate: Some(rate),
        ..Query::default()
    };
    assert_eq!(found(rate(48_000)).len(), 2);
    assert_eq!(found(rate(44_100)), [""; 0]);
    let channels = |channels| Query {
        channels: Some(channels),
        ..Query::default()
    };
    assert_eq!(found(channels(1)).len(), 2);
    assert_eq!(found(channels(2)), [""; 0]);
    assert_eq!(found(Query::default()).len(), 3);

    for bad in [
        length(Some(-1.0), None),
        length(None, Some(f64::NAN)),
        length(Some(2.0), Some(1.0)),
        words(&"x".repeat(1025)),
        words(&"x ".repeat(33)),
        Query {
            limit: Some(0),
            ..Query::default()
        },
        Query {
            limit: Some(MAX_PAGE + 1),
            ..Query::default()
        },
    ] {
        let refused = shelf.search(&bad).expect_err("bad");
        assert!(matches!(refused, SoundError::BadSearch(_)));
    }
}

fn import(folder: &AssetFolder, path: &Path, seen: Option<&Token>) -> Result<u64, FileError> {
    with(Disk, |task| {
        let held = Held::default();
        let (source, ready) = assets::prepare_import(task, folder, held, path, seen)?;
        ready.commit(folder)?;
        Ok(source.frames)
    })
}

/// 索引を信じて取り込まない。違えば、アセットのフォルダも作らない。
#[test]
fn a_listed_sound_is_imported_only_while_it_is_the_one_that_was_listed() {
    let shelf = Shelf::new("sound-import");
    let root = shelf.root("Samples");
    let path = root.join("a.wav");
    put(&path, &wav(48, 1));
    shelf.add(&root).expect("add");
    shelf.scan();
    let seen = shelf.all()[0].seen.clone();
    let folder = AssetFolder::at(&shelf.root("project").join("song.aoto.assets")).expect("folder");
    let place = folder.path();

    let changed =
        |error: &FileError| matches!(error, FileError::Asset(AssetError::SoundChanged { .. }));
    let other = import(&folder, &path, Some(&Token::from("0"))).expect_err("other");
    assert!(changed(&other), "{other}");
    // 同じ中身の、別のファイル。
    let twin = root.join("twin.wav");
    std::fs::copy(&path, &twin).expect("copy");
    let error = import(&folder, &twin, Some(&seen)).expect_err("twin");
    assert!(changed(&error), "{error}");
    let aside = root.join("aside.wav");
    std::fs::rename(&path, &aside).expect("rename");
    let gone = import(&folder, &path, Some(&seen)).expect_err("gone");
    assert!(matches!(
        gone,
        FileError::Asset(AssetError::SoundGone { .. })
    ));
    std::fs::rename(&twin, &path).expect("replace");
    let error = import(&folder, &path, Some(&seen)).expect_err("replaced");
    assert!(changed(&error), "{error}");
    assert!(!place.exists(), "断った取り込みが、フォルダを作った");

    shelf.scan();
    let seen = shelf.all().into_iter().find(|sound| sound.path == path);
    let seen = seen.expect("listed").seen;
    assert_eq!(import(&folder, &path, Some(&seen)).expect("import"), 48);
    // リンクを通った、同じファイルの別の呼び方。
    let link = shelf.root("links").join("link");
    std::os::unix::fs::symlink(&root, &link).expect("link");
    let named = import(&folder, &link.join("a.wav"), Some(&seen));
    assert_eq!(named.expect("import"), 48);
}

/// フォルダの中のものすべての、場所・見た目・中身。
fn snapshot(root: &Path) -> Vec<(PathBuf, [i64; 6], Option<Vec<u8>>)> {
    let mut all = Vec::new();
    let mut left = vec![root.to_owned()];
    while let Some(path) = left.pop() {
        let found = std::fs::symlink_metadata(&path).expect("look");
        let look = [
            found.ino().cast_signed(),
            found.mtime(),
            found.mtime_nsec(),
            found.ctime(),
            found.ctime_nsec(),
            i64::from(found.mode()),
        ];
        if found.is_dir() {
            let inner = std::fs::read_dir(&path).expect("list");
            left.extend(inner.map(|entry| entry.expect("entry").path()));
        }
        let content = found.is_file().then(|| std::fs::read(&path).expect("read"));
        all.push((path, look, content));
    }
    all.sort();
    all
}

/// 利用者のフォルダには、読めるだけの権限しかない。どこかが書くために開けば失敗し、何かを作る・変えるなら、時刻に残る。
#[test]
fn nothing_in_the_folders_of_the_user_is_ever_opened_for_writing() {
    let shelf = Shelf::new("sound-read-only");
    let root = shelf.root("Samples");
    for name in ["a.wav", "in/b.wav", "in/c.aif"] {
        put(&root.join(name), &wav(48, 1));
    }
    put(&root.join("broken.wav"), b"RIFF");
    let every = [
        root.join("a.wav"),
        root.join("broken.wav"),
        root.join("in/b.wav"),
        root.join("in/c.aif"),
        root.join("in"),
        root.clone(),
    ];
    let allow = |folder, file| {
        for path in every.iter().rev() {
            let mode = if path.is_dir() { folder } else { file };
            std::fs::set_permissions(path, Permissions::from_mode(mode)).expect("chmod");
        }
    };
    allow(0o555, 0o444);
    let probe = File::options().append(true).open(root.join("a.wav"));
    assert!(probe.is_err(), "このテストは、root では意味がない");
    let before = snapshot(&root);

    let added = shelf.add(&root).expect("add");
    shelf.scan();
    shelf.scan();
    assert_eq!(shelf.home.overview().expect("overview").folders.len(), 1);
    let sounds = shelf.all();
    assert_eq!(sounds.len(), 3);
    assert_eq!(sounds[0].shape, Ok((1, 48_000, 48)));
    let (path, seen) = (&sounds[0].path, &sounds[0].seen);
    for _ in 0..2 {
        let drawn = with(&Disk, |task| shelf.home.outline(&task, path, seen));
        assert_eq!(drawn.expect("outline").0.not_kept, None);
    }
    let folder = AssetFolder::at(&shelf.root("project").join("song.aoto.assets")).expect("folder");
    import(&folder, &sounds[0].path, Some(&sounds[0].seen)).expect("import");
    shelf.remove(&added).expect("remove");
    let after = snapshot(&root);
    allow(0o755, 0o644);
    assert_eq!(after, before);
}

#[test]
fn the_places_come_from_the_environment() {
    let from = |forced: Option<&str>, home: Option<&str>| {
        SoundHome::from_env(forced.map(Into::into), home.map(Into::into))
    };
    let shown = format!("{:?}", from(None, Some("/Users/someone")).expect("home"));
    assert!(shown.contains("/Users/someone/Library/Application Support/dev.aoto.app/sounds.json"));
    assert!(shown.contains("/Users/someone/Library/Caches/dev.aoto.app/sounds.index"));
    let shown = format!("{:?}", from(Some("/x"), Some("/y")).expect("forced"));
    assert!(shown.contains("/x/sounds.json") && shown.contains("/x/sounds.index"));
    assert!(from(None, None)
        .expect_err("nowhere")
        .contains("AOTO_SOUNDS"));
    from(Some("x"), None).expect_err("relative");
}
