//! ライブラリ (プリセットと、その音) の書き込みが、どこで止まっても・何が失敗しても、前のプリセットか新しいプリセットの
//! どちらかがまるごと残り、頼まれていないファイルを変えも消しもしないこと。

use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Barrier;

use aoto_core::{
    AssetSource, DeviceKind, DeviceSettings, Instrument, PadPlan, ParamId, ParamValue,
};
use aoto_file::assets::{self, Task};
use aoto_file::library::{
    Deleted, Library, LibraryError, LibraryHome, PresetName, Seen, Sighting, SoundUse,
};
use aoto_file::presets::{decode, encode, Preset, PresetDevice, PresetError, PresetPad};
use aoto_file::removal::Permit;
use aoto_file::{
    AssetError, AssetFolder, Dir, Disk, FileError, Files, Held, Progress, Replace, Verdict,
    LOCK_WAIT,
};

use crate::assets::wav;
use crate::faults::{files_in, Fault, Faulty, Folder, Op};

struct Shelf {
    folder: Folder,
    library: Library,
}

fn task<F>(files: F, progress: &Progress) -> Task<'_, F> {
    Task {
        files,
        wait: LOCK_WAIT,
        progress,
    }
}

fn gain(db: f32) -> Preset {
    let mut settings = DeviceSettings::default_of(DeviceKind::Gain);
    settings
        .set(ParamId::GainDb, ParamValue::Number(db))
        .expect("gain");
    device(settings, None)
}

fn device(settings: DeviceSettings, sound: Option<AssetSource>) -> Preset {
    Preset::Device(Box::new(PresetDevice {
        bypassed: false,
        settings,
        sound,
        key_left_out: false,
        pads: Vec::new(),
    }))
}

fn name(name: &str) -> PresetName {
    PresetName::new(name).expect("a name")
}

impl Shelf {
    fn new(title: &str) -> Self {
        let folder = Folder::new(title);
        let library = Library::at(&folder.dir.join("library"));
        Self { folder, library }
    }

    fn presets(&self) -> PathBuf {
        self.library.path().join("presets")
    }

    fn sounds(&self) -> PathBuf {
        self.library.path().join("sounds")
    }

    fn save_with(
        &self,
        files: &impl Files,
        title: &str,
        preset: &Preset,
        overwrite: Option<&Seen>,
    ) -> Result<(), LibraryError> {
        let progress = Progress::default();
        let from = self.assets();
        let name = PresetName::new(title)?;
        let task = task(files, &progress);
        self.library
            .save(task, &name, preset, overwrite, Some(&from))
    }

    fn save(&self, title: &str, preset: &Preset) -> Result<(), LibraryError> {
        self.save_with(&Disk, title, preset, None)
    }

    /// いま並ぶ `title` のしるし。並ばないものには、どれのものでもないしるし。
    fn seen(&self, title: &str) -> Seen {
        let listing = self.library.list(&Progress::default());
        let mut own = listing.unwrap_or_default().entries.into_iter();
        let entry = own.find(|entry| entry.name == title);
        entry
            .and_then(|entry| entry.seen)
            .unwrap_or_else(|| Seen::from("0"))
    }

    /// いま並ぶものを見て、すぐに置き換える。
    fn replace_with(
        &self,
        files: &impl Files,
        title: &str,
        preset: &Preset,
    ) -> Result<(), LibraryError> {
        self.save_with(files, title, preset, Some(&self.seen(title)))
    }

    /// いま並ぶものを見て、すぐに名前を変える。
    fn rename_with(&self, files: &impl Files, from: &str, to: &str) -> Result<(), LibraryError> {
        self.rename_seen(files, from, &self.seen(from), to)
    }

    fn rename_seen(
        &self,
        files: &impl Files,
        from: &str,
        seen: &Seen,
        to: &str,
    ) -> Result<(), LibraryError> {
        let progress = Progress::default();
        let (from, to) = (PresetName::new(from)?, PresetName::new(to)?);
        self.library
            .retitle(task(files, &progress), &from, seen, &to)
    }

    /// いま並ぶものを見て、すぐに消す。
    fn delete_with(&self, files: &impl Files, title: &str) -> Result<Deleted, LibraryError> {
        self.delete_seen(files, title, &self.seen(title))
    }

    fn delete_seen(
        &self,
        files: &impl Files,
        title: &str,
        seen: &Seen,
    ) -> Result<Deleted, LibraryError> {
        let progress = Progress::default();
        let name = PresetName::new(title)?;
        self.library.delete(task(files, &progress), &name, seen)
    }

    fn names(&self) -> Vec<String> {
        let listing = self.library.list(&Progress::default()).expect("list");
        let own = listing.entries.into_iter();
        own.map(|entry| entry.name)
            .filter(|name| !name.starts_with("factory:"))
            .collect()
    }

    /// プロジェクトのアセットのフォルダ。
    fn assets(&self) -> AssetFolder {
        AssetFolder::of_project(&self.folder.song()).expect("folder")
    }

    /// プロジェクトに取り込んだ音。
    fn sound(&self, seed: u8) -> AssetSource {
        let path = self.folder.dir.join("in.wav");
        std::fs::write(&path, wav(500, seed)).expect("wav");
        let (progress, folder) = (Progress::default(), self.assets());
        let task = task(Disk, &progress);
        let (source, ready) =
            assets::prepare_import(task, &folder, Held::default(), &path, None).expect("import");
        ready.commit(&folder).expect("commit");
        source
    }

    /// プロジェクトに音を取り込み、それを鳴らすサンプラーのプリセットを作る。
    fn sampler(&self, seed: u8) -> Preset {
        let settings = DeviceSettings::default_of(DeviceKind::Instrument);
        // ファイルを通したもの: 音の名前は、もとの名前ではなくなる。
        decode(&encode(&device(settings, Some(self.sound(seed))))).expect("a preset")
    }

    /// 音が 2 つのパッド 3 枚と、音のない 1 枚のキット。はじめの音は `first`、もう 1 つは `second`。
    fn kit(&self, first: u8, second: u8) -> Preset {
        let mut settings = DeviceSettings::default_of(DeviceKind::Instrument);
        let drums = ParamValue::Instrument(Instrument::Drums);
        settings.set(ParamId::Instrument, drums).expect("drums");
        let sounds = [Some(first), Some(second), Some(first), None];
        let pads = (36..).zip(sounds).map(|(note, seed)| PresetPad {
            plan: PadPlan::new(format!("pad {note}"), note, (1, 127)),
            sound: seed.map(|seed| self.sound(seed)),
            chain: None,
        });
        let kit = PresetDevice {
            bypassed: false,
            settings,
            sound: None,
            key_left_out: false,
            pads: pads.collect(),
        };
        decode(&encode(&Preset::Device(Box::new(kit)))).expect("a preset")
    }

    fn put(&self, file: &str, bytes: &[u8]) {
        std::fs::create_dir_all(self.presets()).expect("dir");
        std::fs::write(self.presets().join(file), bytes).expect("put");
    }
}

/// 書きかけと排他のファイルを除いた中身。
fn visible(dir: &Path) -> Vec<(String, Vec<u8>)> {
    if !dir.exists() {
        return Vec::new();
    }
    let files = files_in(dir).into_iter();
    files.filter(|(name, _)| !name.starts_with('.')).collect()
}

#[test]
fn a_preset_is_saved_listed_read_renamed_and_deleted() {
    let shelf = Shelf::new("round");
    assert_eq!(shelf.names(), [""; 0]);
    assert!(!shelf.library.path().exists(), "listing makes nothing");
    shelf.save("Warm 低音", &gain(3.0)).expect("save");
    shelf.save("cold", &gain(-3.0)).expect("save");
    assert_eq!(shelf.names(), ["cold", "Warm 低音"]);
    assert_eq!(shelf.library.read("cold").expect("read"), gain(-3.0));
    shelf.rename_with(&Disk, "cold", "Cold").expect("case only");
    assert_eq!(shelf.names(), ["Cold", "Warm 低音"]);
    shelf.rename_with(&Disk, "Cold", "ice").expect("rename");
    assert_eq!(shelf.library.read("ice").expect("read"), gain(-3.0));
    let deleted = shelf.delete_with(&Disk, "ice").expect("delete");
    assert_eq!(deleted, Deleted::default());
    assert_eq!(shelf.names(), ["Warm 低音"]);
    assert!(shelf.library.read("factory:Deep Kick").is_ok());
}

#[test]
fn an_existing_name_is_only_replaced_when_asked_and_spelled_exactly() {
    let shelf = Shelf::new("taken");
    shelf.save("Kick", &gain(1.0)).expect("save");
    let seen = shelf.seen("Kick");
    for (title, overwrite) in [("Kick", None), ("kick", None), ("kick", Some(&seen))] {
        let error = shelf.save_with(&Disk, title, &gain(2.0), overwrite);
        assert!(matches!(error, Err(LibraryError::Taken { .. })), "{title}");
    }
    // 合成済みの「が」と、分けて書いた「が」。
    shelf.save("\u{304c}", &gain(1.0)).expect("save");
    let same = shelf.save("\u{304b}\u{3099}", &gain(2.0));
    if cfg!(target_os = "macos") {
        assert!(matches!(same, Err(LibraryError::Taken { .. })));
    }
    assert_eq!(shelf.library.read("Kick").expect("read"), gain(1.0));
    assert!(matches!(
        shelf.library.read("kick"),
        Err(LibraryError::NoSuchPreset { .. })
    ));
    assert!(matches!(
        shelf.delete_with(&Disk, "kick"),
        Err(LibraryError::NoSuchPreset { .. })
    ));
    let taken = shelf.rename_with(&Disk, "\u{304c}", "KICK");
    assert!(matches!(taken, Err(LibraryError::Taken { .. })));
    assert!(matches!(
        shelf.rename_with(&Disk, "Kick", "Kick"),
        Err(LibraryError::SameName { .. })
    ));
    shelf
        .save_with(&Disk, "Kick", &gain(2.0), Some(&seen))
        .expect("replace");
    assert_eq!(shelf.library.read("Kick").expect("read"), gain(2.0));
}

/// 並べたあとで `shelf` の `Warm` を替えるもの。どれも、名前は同じまま。
type Meddling = fn(&Shelf);

/// 同じ名前でも、見たものでなければ、消さず・置き換えず・名前を変えない。音の要約が同じもの、中身まで同じものでも。
#[test]
fn a_preset_that_is_not_the_one_that_was_listed_is_left_alone() {
    let edited: Meddling = |shelf| {
        let path = shelf.presets().join("Warm.aotopreset");
        std::fs::write(path, encode(&gain(2.0))).expect("write");
    };
    let made_again: Meddling = |shelf| {
        let path = shelf.presets().join("Warm.aotopreset");
        let spare = shelf.presets().join("spare");
        std::fs::copy(&path, &spare).expect("copy");
        std::fs::rename(spare, path).expect("rename");
    };
    let gone: Meddling = |shelf| {
        std::fs::remove_file(shelf.presets().join("Warm.aotopreset")).expect("remove");
    };
    let elsewhere: Meddling = |shelf| {
        let folder = shelf.library.path();
        let (old, new) = (folder.with_extension("old"), folder.with_extension("new"));
        std::fs::create_dir_all(&new).expect("dir");
        std::fs::rename(folder, old).expect("move");
        std::fs::rename(new, folder).expect("move");
        shelf.save("Warm", &gain(1.0)).expect("save");
    };
    // 選び直したライブラリに、もとのファイルそのものが移してある: 違うのは、フォルダだけ。
    let carried: Meddling = |shelf| {
        let folder = shelf.library.path();
        let old = folder.with_extension("old");
        std::fs::rename(folder, &old).expect("move");
        std::fs::create_dir_all(folder).expect("dir");
        shelf.save("Warm", &gain(1.0)).expect("save");
        let warm = Path::new("presets/Warm.aotopreset");
        std::fs::rename(old.join(warm), folder.join(warm)).expect("move");
    };
    for meddle in [edited, made_again, gone, elsewhere, carried] {
        let shelf = Shelf::new("meddled");
        shelf.save("Warm", &gain(1.0)).expect("save");
        let seen = shelf.seen("Warm");
        meddle(&shelf);
        let there = visible(&shelf.presets());
        let outcomes = [
            shelf.delete_seen(&Disk, "Warm", &seen).map(drop),
            shelf.rename_seen(&Disk, "Warm", &seen, "Cold"),
            shelf.save_with(&Disk, "Warm", &gain(9.0), Some(&seen)),
        ];
        for outcome in outcomes {
            let refused = matches!(
                outcome,
                Err(LibraryError::NotAsSeen { .. } | LibraryError::NoSuchPreset { .. })
            );
            assert!(refused, "{outcome:?}");
        }
        assert_eq!(visible(&shelf.presets()), there);
    }
}

/// まだないライブラリで置き換えると頼まれても、断るだけで、フォルダを作らない。
#[test]
fn replacing_in_a_library_that_is_not_there_makes_nothing() {
    let shelf = Shelf::new("not-there");
    let seen = Seen::from("0");
    let refused = shelf.save_with(&Disk, "Warm", &gain(1.0), Some(&seen));
    assert!(matches!(refused, Err(LibraryError::NotAsSeen { .. })));
    assert!(!shelf.library.path().exists());
}

/// 見たものの続きなら通る。しるしは、読むだけでは変わらず、名前を変えても同じもの。
#[test]
fn a_token_outlives_a_rename_and_belongs_to_one_file() {
    let shelf = Shelf::new("token");
    shelf.save("Warm", &gain(1.0)).expect("save");
    shelf.save("Twin", &gain(1.0)).expect("save");
    let seen = shelf.seen("Warm");
    assert_eq!(shelf.seen("Warm"), seen);
    assert_ne!(shelf.seen("Twin"), seen, "the same content, another file");
    let wrong = shelf.delete_seen(&Disk, "Twin", &seen);
    assert!(matches!(wrong, Err(LibraryError::NotAsSeen { .. })));
    shelf
        .rename_seen(&Disk, "Warm", &seen, "Cold")
        .expect("rename");
    assert_eq!(shelf.seen("Cold"), seen);
    shelf
        .save_with(&Disk, "Cold", &gain(2.0), Some(&seen))
        .expect("replace");
    assert_ne!(shelf.seen("Cold"), seen);
    let late = shelf.delete_seen(&Disk, "Cold", &seen);
    assert!(matches!(late, Err(LibraryError::NotAsSeen { .. })));
}

/// 名前を付け替える直前に、`file` をほかのプログラムが置く。
struct Intruding {
    file: PathBuf,
}

impl Files for Intruding {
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
        std::fs::write(&self.file, "theirs")?;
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

/// 置き換えると頼んでいない保存も、名前の変更も、確かめたあとで現れたファイルを置き換えない。
#[test]
fn a_file_that_appears_after_the_check_is_never_replaced() {
    let shelf = Shelf::new("appears");
    shelf.save("Mine", &gain(1.0)).expect("save");
    let theirs = shelf.presets().join("New.aotopreset");
    let files = Intruding {
        file: theirs.clone(),
    };
    shelf
        .save_with(&files, "New", &gain(2.0), None)
        .expect_err("it is theirs");
    assert_eq!(std::fs::read(&theirs).expect("read"), b"theirs");
    std::fs::remove_file(&theirs).expect("remove");
    // 音を写しているあいだに現れる (はじめの付け替えは、音)。
    shelf
        .save_with(&files, "New", &shelf.sampler(1), None)
        .expect_err("it is theirs");
    assert_eq!(std::fs::read(&theirs).expect("read"), b"theirs");
    std::fs::remove_file(&theirs).expect("remove");
    shelf
        .rename_with(&files, "Mine", "New")
        .expect_err("it is theirs");
    assert_eq!(std::fs::read(&theirs).expect("read"), b"theirs");
    assert_eq!(shelf.library.read("Mine").expect("read"), gain(1.0));
}

#[test]
fn a_name_that_leaves_the_folder_or_hides_is_refused() {
    let long = "x".repeat(151);
    let bad = [
        "",
        "..",
        ".hidden",
        "../up",
        "a/b",
        "a\\b",
        "a:b",
        "a\nb",
        "a\0b",
        " a",
        "a ",
        "a\u{202e}b",
        "a\u{200b}",
        &long,
    ];
    for title in bad {
        let error = PresetName::new(title).expect_err(title);
        assert!(matches!(error, LibraryError::BadName { .. }), "{title:?}");
    }
    let factory = PresetName::new("factory:Deep Kick");
    assert!(matches!(factory, Err(LibraryError::Factory { .. })));
    let shelf = Shelf::new("names");
    assert!(matches!(
        shelf.library.read("../../song"),
        Err(LibraryError::BadName { .. })
    ));
    shelf
        .save(&"x".repeat(150), &gain(0.0))
        .expect("the longest");
}

/// 新しい aoto のもの・壊れたもの・大きすぎるもの・ファイルでないものは、そういうものとして並び、頼まれても変わらない。
#[test]
fn unreadable_files_are_listed_as_such_and_never_touched() {
    let shelf = Shelf::new("unreadable");
    shelf.put(
        "new.aotopreset",
        br#"{"format":"aoto-preset","version":99}"#,
    );
    shelf.put("cut.aotopreset", &encode(&gain(1.0)).as_bytes()[..40]);
    // 頭は、まるごと読めるプリセット。上限まで読んで切っても、読めてしまう。
    let mut huge = encode(&gain(1.0)).into_bytes();
    huge.resize(300 * 1024, b' ');
    shelf.put("huge.aotopreset", &huge);
    shelf.put("bytes.aotopreset", &[0xff, 0xfe, 0]);
    shelf.put("notes.txt", b"mine");
    shelf.put("._cut.aotopreset", b"left by the Finder on another disk");
    std::fs::create_dir(shelf.presets().join("dir.aotopreset")).expect("dir");
    let outside = shelf.folder.dir.join("outside");
    std::fs::write(&outside, encode(&gain(1.0))).expect("outside");
    std::os::unix::fs::symlink(&outside, shelf.presets().join("link.aotopreset")).expect("link");
    let before = visible(&shelf.presets());

    let listing = shelf.library.list(&Progress::default()).expect("list");
    let own = listing.entries.iter();
    let own: Vec<_> = own
        .filter(|entry| !entry.name.starts_with("factory:"))
        .collect();
    let names: Vec<_> = own.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["bytes", "cut", "dir", "huge", "link", "new"]);
    for entry in own {
        let newer = matches!(entry.preset, Err(PresetError::Newer(_)));
        assert!(entry.preset.is_err() && newer == (entry.name == "new"));
        let title = &entry.name;
        let refused = [
            shelf.delete_with(&Disk, title).map(drop),
            shelf.rename_with(&Disk, title, "other"),
            shelf.replace_with(&Disk, title, &gain(1.0)),
            shelf.library.read(title).map(drop),
        ];
        for refused in refused {
            assert!(
                matches!(refused, Err(LibraryError::Unusable { .. })),
                "{title}: {refused:?}"
            );
        }
    }
    assert_eq!(visible(&shelf.presets()), before);
    assert!(outside.exists());
}

#[test]
fn the_sound_goes_with_the_preset_and_comes_back_to_a_project() {
    let shelf = Shelf::new("sound");
    let preset = shelf.sampler(1);
    shelf.save("one", &preset).expect("save");
    shelf.save("two", &preset).expect("save");
    assert_eq!(
        visible(&shelf.sounds()).len(),
        1,
        "the same sound is kept once"
    );
    // プロジェクトがなくなっても、音はライブラリにある。
    std::fs::remove_dir_all(shelf.folder.dir.join("song.aoto.assets")).expect("remove");
    let sound = preset.sound().expect("sound");
    let progress = Progress::default();
    let to = AssetFolder::of_project(&shelf.folder.dir.join("other.aoto")).expect("folder");
    let (source, ready) = shelf
        .library
        .lend(task(Disk, &progress), &[sound], &to)
        .expect("lend");
    ready.commit(&to).expect("commit");
    assert_eq!(source.iter().collect::<Vec<_>>(), [sound]);
    let copied = visible(&shelf.folder.dir.join("other.aoto.assets"));
    assert_eq!(copied, visible(&shelf.sounds()));

    // 使うプリセットが残っているあいだは、使われていない音とは言わない。どちらでも、消しはしない。
    let first = shelf.delete_with(&Disk, "one").expect("delete");
    assert_eq!(first.left_sounds, []);
    let last = shelf.delete_with(&Disk, "two").expect("delete");
    let [left] = &last.left_sounds[..] else {
        panic!("the sound stays");
    };
    assert_eq!(visible(&shelf.sounds())[0].0, left.file);
    assert_eq!(left.bytes, sound.content.bytes());
    assert_eq!(left.state, SoundUse::Unused);
}

#[test]
fn a_missing_or_changed_sound_is_a_refusal_and_not_a_silent_preset() {
    let shelf = Shelf::new("lost");
    let preset = shelf.sampler(1);
    let assets = shelf.folder.dir.join("song.aoto.assets");
    shelf.save("one", &preset).expect("save");
    let no_sound = |error: LibraryError| {
        assert!(
            matches!(
                &error,
                LibraryError::File(FileError::Asset(AssetError::NoSound { .. }))
            ),
            "{error}"
        );
    };
    let sound = preset.sound().expect("sound");
    let file = shelf
        .sounds()
        .join(aoto_core::asset_file_name(&sound.content));
    let whole = std::fs::read(&file).expect("read");
    let mut changed = whole.clone();
    *changed.last_mut().expect("byte") ^= 1;
    std::fs::write(&file, &changed).expect("change");
    let progress = Progress::default();
    let lend = || {
        shelf
            .library
            .lend(task(Disk, &progress), &[sound], &shelf.assets())
    };
    no_sound(lend().map(drop).expect_err("changed"));
    // 保存し直すと、書き換えられた音は消さずによけて、正しい音に戻る。
    shelf
        .replace_with(&Disk, "one", &preset)
        .expect("save again");
    assert_eq!(std::fs::read(&file).expect("read"), whole);
    std::fs::remove_file(&file).expect("remove");
    no_sound(lend().map(drop).expect_err("missing"));
    let listing = shelf.library.list(&Progress::default()).expect("list");
    let entry = listing.entries.iter().find(|entry| entry.name == "one");
    assert_eq!(entry.expect("listed").sounds, [Sighting::Missing]);
    // プロジェクト側にもなければ、保存も断る。前のプリセットはそのまま。
    std::fs::remove_dir_all(&assets).expect("remove");
    no_sound(shelf.save("three", &preset).expect_err("no sound to keep"));
    assert_eq!(shelf.names(), ["one"]);
}

/// 保存のどの操作で止まっても・失敗しても、前の中身か新しい中身。続けてもう 1 度頼めば通る。
#[test]
fn a_save_that_stops_anywhere_leaves_the_old_or_the_new_preset() {
    save_stops_anywhere(|shelf| shelf.sampler(1), |shelf| shelf.sampler(2), 2);
}

/// キットも同じ。音は 2 つとも、キットより先に置かれている。
#[test]
fn a_kit_that_stops_anywhere_never_lacks_a_sound() {
    save_stops_anywhere(|shelf| shelf.kit(1, 2), |shelf| shelf.kit(3, 4), 3);
}

/// `writes` は、置き換えに要る rename の数。
fn save_stops_anywhere(
    old: impl Fn(&Shelf) -> Preset,
    new: impl Fn(&Shelf) -> Preset,
    writes: usize,
) {
    let trial = |title: &str| {
        let shelf = Shelf::new(title);
        let old = old(&shelf);
        shelf.save("p", &old).expect("save");
        let new = new(&shelf);
        (shelf, old, new)
    };
    let wanted = writes;
    let (shelf, _, new) = trial("count");
    let files = Faulty::new(Fault::None);
    shelf.replace_with(&files, "p", &new).expect("save");
    let steps = files.log();
    let writes = steps.iter().filter(|op| **op == Op::Rename).count();
    assert!(writes >= wanted, "the sounds and a preset: {steps:?}");
    for at in 0..steps.len() {
        let faults = [
            Fault::Fail { at, after: false },
            Fault::Fail { at, after: true },
            Fault::Crash { at, after: false },
            Fault::Crash { at, after: true },
            Fault::Full { at },
        ];
        for fault in faults {
            let (shelf, old, new) = trial("crash");
            let outcome = shelf.replace_with(&Faulty::new(fault), "p", &new);
            let now = shelf.library.read("p").expect("whole");
            match &outcome {
                Ok(()) => assert_eq!(now, new, "{fault:?}"),
                Err(error) if error.is_done() => assert_eq!(now, new, "{fault:?}: {error}"),
                Err(_) => assert!(now == old || now == new, "{fault:?}"),
            }
            if now == new && matches!(fault, Fault::Fail { .. } | Fault::Full { .. }) {
                let said = outcome.as_ref().err().is_none_or(LibraryError::is_done);
                assert!(said, "{fault:?} changed the preset and said {outcome:?}");
            }
            // どちらでも、読めるプリセットの音は、名前どおりの中身である。
            let progress = Progress::default();
            let lent = shelf
                .library
                .lend(task(Disk, &progress), &now.sounds(), &shelf.assets());
            assert!(lent.is_ok(), "{fault:?}");
            shelf
                .replace_with(&Disk, "p", &new)
                .unwrap_or_else(|error| panic!("{fault:?}: {error}"));
            assert_eq!(shelf.library.read("p").expect("read"), new);
        }
    }
}

#[test]
fn a_rename_or_delete_that_stops_anywhere_keeps_the_preset_or_is_done() {
    for renaming in [true, false] {
        let act = |shelf: &Shelf, files: &Faulty| {
            if renaming {
                shelf.rename_with(files, "p", "q")
            } else {
                shelf.delete_with(files, "p").map(drop)
            }
        };
        let done: &[&str] = if renaming { &["q"] } else { &[] };
        let counted = Shelf::new("count");
        counted.save("p", &gain(1.0)).expect("save");
        let files = Faulty::new(Fault::None);
        act(&counted, &files).expect("act");
        for at in 0..files.log().len() {
            for after in [false, true] {
                for fault in [Fault::Fail { at, after }, Fault::Crash { at, after }] {
                    let shelf = Shelf::new("stop");
                    shelf.save("p", &gain(1.0)).expect("save");
                    let outcome = act(&shelf, &Faulty::new(fault));
                    let names = shelf.names();
                    let is_done = outcome.as_ref().err().is_none_or(LibraryError::is_done);
                    if is_done {
                        assert_eq!(names, done, "{fault:?}: {outcome:?}");
                    } else if !(after && matches!(fault, Fault::Crash { .. })) {
                        assert_eq!(names, ["p"], "{fault:?}: {outcome:?}");
                    }
                    for title in names {
                        assert_eq!(shelf.library.read(&title).expect("read"), gain(1.0));
                    }
                }
            }
        }
    }
}

/// 同じ名前を同時に保存すると、1 つだけが通り、ほかは「もうある」と断られる。ファイルは、通ったものの中身。
#[test]
fn of_two_writers_of_one_name_exactly_one_wins() {
    for round in 0..20 {
        let shelf = Shelf::new("race");
        let gate = Barrier::new(2);
        let results = std::thread::scope(|scope| {
            let run = |title: &'static str, db: f32| {
                let (shelf, gate) = (&shelf, &gate);
                scope.spawn(move || {
                    gate.wait();
                    shelf.save(title, &gain(db)).map(|()| (title, db))
                })
            };
            let second = if round % 2 == 0 { "same" } else { "SAME" };
            [run("same", 1.0), run(second, 2.0)].map(|thread| thread.join().expect("join"))
        });
        let won: Vec<_> = results.iter().flatten().collect();
        let [(title, db)] = won[..] else {
            panic!("exactly one wins: {results:?}");
        };
        let lost = results.iter().find_map(|result| result.as_ref().err());
        assert!(matches!(lost, Some(LibraryError::Taken { .. })), "{lost:?}");
        assert_eq!(shelf.library.read(title).expect("read"), gain(*db));
        assert_eq!(shelf.names().len(), 1);
    }
}

#[test]
fn a_cancelled_task_writes_nothing() {
    let shelf = Shelf::new("cancel");
    shelf.save("p", &gain(1.0)).expect("save");
    let seen = shelf.seen("p");
    let progress = Progress::default();
    progress.cancel();
    let library = &shelf.library;
    let cancelled = [
        library.save(task(Disk, &progress), &name("q"), &gain(2.0), None, None),
        library.retitle(task(Disk, &progress), &name("p"), &seen, &name("q")),
        library
            .delete(task(Disk, &progress), &name("p"), &seen)
            .map(drop),
        library.list(&progress).map(drop),
    ];
    for outcome in cancelled {
        assert!(
            matches!(outcome, Err(LibraryError::Cancelled)),
            "{outcome:?}"
        );
    }
    assert_eq!(shelf.names(), ["p"]);
}

#[test]
fn the_folder_is_chosen_by_the_setting_and_an_unreadable_setting_stops_everything() {
    let folder = Folder::new("home");
    let setting = folder.dir.join("app/library.json");
    let default = folder.dir.join("aoto");
    let home = LibraryHome::chosen_in(&setting, default.clone());
    assert_eq!(home.library().expect("default").path(), default);
    assert!(!default.exists());
    let progress = Progress::default();
    let files = task(Disk, &progress);
    let other = folder.dir.join("elsewhere");
    let chosen = home.choose(&files, Some(&other)).expect("choose");
    assert_eq!(chosen.path(), other);
    assert_eq!(home.library().expect("read").path(), other);
    let bad = [
        PathBuf::from("relative"),
        folder.dir.join("no/such/parent"),
        setting.clone(),
        PathBuf::from("/"),
    ];
    for path in bad {
        let outcome = home.choose(&files, Some(&path));
        assert!(outcome.is_err(), "{}: {outcome:?}", path.display());
    }
    home.choose(&files, None).expect("back to the default");
    assert_eq!(home.library().expect("read").path(), default);
    for text in [
        "",
        "{}",
        r#"{"format":"aoto-library","version":2}"#,
        r#"{"format":"aoto-library","version":1,"folder":"relative"}"#,
        r#"{"format":"aoto-library","version":1,"folder":3}"#,
    ] {
        std::fs::write(&setting, text).expect("write");
        assert!(
            matches!(home.library(), Err(LibraryError::Setting { .. })),
            "{text}"
        );
        assert!(home.choose(&files, None).is_err(), "{text}");
        assert_eq!(std::fs::read_to_string(&setting).expect("read"), text);
    }
    let forced = LibraryHome::at(default.clone());
    assert!(matches!(
        forced.choose(&files, None),
        Err(LibraryError::Forced)
    ));
}

#[test]
fn the_environment_decides_where_the_library_is() {
    let home = |forced: Option<&str>, home: Option<&str>| {
        LibraryHome::from_env(forced.map(Into::into), home.map(Into::into))
    };
    assert_eq!(
        home(Some("/lib"), Some("/home")),
        Ok(LibraryHome::at("/lib".into()))
    );
    assert_eq!(
        home(None, Some("/home")),
        Ok(LibraryHome::chosen_in(
            Path::new("/home/Library/Application Support/dev.aoto.app/library.json"),
            "/home/Music/aoto".into(),
        ))
    );
    for wrong in [
        home(Some("lib"), Some("/home")),
        home(None, Some("me")),
        home(None, None),
    ] {
        assert!(wrong.is_err());
    }
}

/// 設定がないと言えるのは、本当にないときだけ。読めない・たどれないなら断る: 既定のライブラリの、同じ名前のものを消さない。
#[test]
fn a_setting_that_cannot_be_followed_or_is_too_long_never_means_the_default_library() {
    let folder = Folder::new("setting");
    let setting = folder.dir.join("app/library.json");
    let default = Library::at(&folder.dir.join("aoto"));
    let progress = Progress::default();
    let save = default.save(task(Disk, &progress), &name("X"), &gain(1.0), None, None);
    save.expect("save");
    let home = LibraryHome::chosen_in(&setting, default.path().to_owned());
    let refused = |why: &str| {
        let outcome = home.library().map(drop);
        assert!(
            matches!(outcome, Err(LibraryError::Setting { .. })),
            "{why}: {outcome:?}"
        );
        let chosen = home.choose(&task(Disk, &progress), None).map(drop);
        assert!(chosen.is_err(), "{why}: {chosen:?}");
    };
    assert_eq!(home.library().expect("no setting").path(), default.path());
    let gone = folder.dir.join("ejected/library.json");
    std::fs::create_dir(folder.dir.join("app")).expect("dir");
    std::os::unix::fs::symlink(&gone, &setting).expect("link");
    refused("the file is a broken link");
    std::fs::remove_file(&setting).expect("remove");
    // 上限までは、既定に戻す設定として読める。
    let mut long = br#"{"format":"aoto-library","version":1}"#.to_vec();
    long.resize(256 * 1024, b' ');
    std::fs::write(&setting, &long).expect("write");
    home.library().expect("exactly the limit");
    long.push(b'x');
    std::fs::write(&setting, &long).expect("write");
    refused("one byte over the limit");
    std::fs::remove_dir_all(folder.dir.join("app")).expect("remove");
    let gone = folder.dir.join("ejected");
    std::os::unix::fs::symlink(gone, folder.dir.join("app")).expect("link");
    refused("the folder of the setting is a broken link");
    assert!(default.read("X").is_ok());
}

/// 設定への道は、音のフォルダの設定と同じ決まり: 土台より下のリンクは、届く先があっても、たどらない。前に通っていたものを黙って
/// 使わなくなるのではなく、どの操作も理由と直し方を言って断り、リンクの先はそのまま残す。
#[test]
fn a_setting_behind_a_working_link_is_refused_with_the_reason_and_left_alone() {
    let folder = Folder::new("setting-link");
    let app = folder.dir.join("app");
    let setting = app.join("library.json");
    let kept = folder.dir.join("dotfiles");
    std::fs::create_dir(&kept).expect("dir");
    std::fs::create_dir(&app).expect("dir");
    let real = kept.join("library.json");
    let text = br#"{"format":"aoto-library","version":1,"folder":"/elsewhere"}"#;
    std::fs::write(&real, text).expect("write");
    let home = LibraryHome::chosen_in(&setting, folder.dir.join("aoto"));
    let progress = Progress::default();
    let refused = |what: &str, link: &Path| {
        let chosen = home.choose(&task(Disk, &progress), None).map(drop);
        for outcome in [home.library().map(drop), chosen] {
            let Err(LibraryError::Setting { problem, .. }) = &outcome else {
                panic!("{what}: {outcome:?}");
            };
            // 直すものは、設定ファイルではなく、リンク。
            assert!(problem.contains("replace the link"), "{what}: {problem}");
            let told = outcome.expect_err(what).to_string();
            assert!(
                told.contains(link.to_str().expect("text")),
                "{what}: {told}"
            );
            assert!(!told.contains("remove"), "{what}: {told}");
        }
        assert_eq!(std::fs::read(&real).expect("read"), text, "{what}");
        assert_eq!(files_in(&kept).len(), 1, "{what}: 排他のファイルも作らない");
    };
    std::os::unix::fs::symlink(&real, &setting).expect("link");
    refused("the file is a link", &setting);
    std::fs::remove_dir_all(&app).expect("remove");
    std::os::unix::fs::symlink(&kept, &app).expect("link");
    refused("the folder is a link", &app);
    // 書いてあるとおりに直せば、前のフォルダに戻る。
    std::fs::remove_file(&app).expect("unlink");
    std::fs::rename(&kept, &app).expect("move");
    let library = home.library().expect("mended");
    assert_eq!(library.path(), Path::new("/elsewhere"));
}

/// ライブラリのフォルダそのものがリンクに替わったら、たどらない。リンクの先は、読みも変えもしない。
#[test]
fn a_library_folder_that_became_a_link_is_refused_by_every_operation() {
    let shelf = Shelf::new("swapped");
    let sampler = shelf.sampler(1);
    shelf.save("X", &sampler).expect("save");
    let outside = shelf.folder.dir.join("outside");
    std::fs::rename(shelf.library.path(), &outside).expect("move");
    std::os::unix::fs::symlink(&outside, shelf.library.path()).expect("link");
    let before = (
        visible(&outside.join("presets")),
        visible(&outside.join("sounds")),
    );
    let progress = Progress::default();
    let sound = sampler.sound().expect("sound");
    let lent = shelf
        .library
        .lend(task(Disk, &progress), &[sound], &shelf.assets());
    let refused = [
        ("save", shelf.save("Y", &gain(1.0))),
        ("replace", shelf.replace_with(&Disk, "X", &gain(1.0))),
        ("rename", shelf.rename_with(&Disk, "X", "Y")),
        ("delete", shelf.delete_with(&Disk, "X").map(drop)),
        ("read", shelf.library.read("X").map(drop)),
        ("list", shelf.library.list(&progress).map(drop)),
        ("lend", lent.map(drop)),
    ];
    for (what, outcome) in refused {
        assert!(outcome.is_err(), "{what}");
    }
    let after = (
        visible(&outside.join("presets")),
        visible(&outside.join("sounds")),
    );
    assert_eq!(before, after);
    // 選ぶときにも断る。うしろの `/` でも、たどらない。
    let home = LibraryHome::chosen_in(&shelf.folder.dir.join("library.json"), outside);
    for path in [
        shelf.library.path().to_owned(),
        shelf.library.path().join(""),
    ] {
        let chosen = home.choose(&task(Disk, &progress), Some(&path));
        assert!(
            matches!(chosen, Err(LibraryError::NotAFolder { .. })),
            "{chosen:?}"
        );
    }
}

/// 読めないプリセットが、その音を使っているかもしれない。使われていないとは言わない。
#[test]
fn a_sound_is_only_called_unused_when_every_preset_could_be_read() {
    let shelf = Shelf::new("doubt");
    let sampler = shelf.sampler(1);
    shelf.save("one", &sampler).expect("save");
    shelf.save("two", &sampler).expect("save");
    let two = shelf.presets().join("two.aotopreset");
    let newer = std::fs::read_to_string(&two).expect("read");
    let version = |own: u64| format!("\"version\":{own}");
    let now = aoto_file::presets::CURRENT_VERSION;
    // 音源 1 つのプリセットは、版 2 で書く。
    let newer = newer.replace(&version(2), &version(now + 1));
    assert!(newer.contains(&version(now + 1)));
    std::fs::write(&two, newer).expect("write");
    let deleted = shelf.delete_with(&Disk, "one").expect("delete");
    let [left] = &deleted.left_sounds[..] else {
        panic!("the sound stays");
    };
    assert_eq!(left.state, SoundUse::Unknown);
}

/// ファイルを人に渡しても、もとの音のファイルの場所や名前は伝わらない。
#[test]
fn a_preset_file_never_says_where_its_sound_came_from() {
    let shelf = Shelf::new("private");
    let Preset::Device(own) = shelf.sampler(1) else {
        panic!("a device");
    };
    let mut sound = own.sound.clone().expect("sound");
    sound.name = "/Users/alice/tone.wav".to_owned();
    shelf
        .save("shared", &device(own.settings, Some(sound)))
        .expect("save");
    let text = std::fs::read_to_string(shelf.presets().join("shared.aotopreset")).expect("read");
    assert!(!text.contains("alice") && !text.contains('/'), "{text}");
}

#[test]
fn a_delete_that_was_not_flushed_says_that_it_was_done() {
    let shelf = Shelf::new("flush");
    shelf.save("p", &gain(1.0)).expect("save");
    let count = Faulty::new(Fault::None);
    shelf.delete_with(&count, "p").expect("delete");
    let at = count.log().iter().rposition(|op| *op == Op::SyncDir);
    let at = at.expect("the folder is flushed");
    shelf.save("p", &gain(1.0)).expect("save");
    let fault = Faulty::new(Fault::Fail { at, after: false });
    let outcome = shelf.delete_with(&fault, "p");
    assert!(
        matches!(outcome, Err(LibraryError::NotFlushed { .. })),
        "{outcome:?}"
    );
    assert_eq!(shelf.names(), [""; 0]);
}

/// 参照を足すまでは、置いた音は仮のもの。手放せば取り下げ、もとからあったものには触らない。
#[test]
fn a_placed_sound_stays_only_when_it_is_kept_and_a_shared_one_always_stays() {
    let shelf = Shelf::new("placed");
    let left = placed_or_taken_back(&shelf, &shelf.sampler(1), 1);
    // 残るのは、取り下げそのものが失敗したときだけ。
    assert_eq!(left, 1);
}

/// キットの音は、1 つの排他の中で、まとめて置く: どこで失敗しても、一部だけが残ることはない。
#[test]
fn the_sounds_of_a_kit_are_all_placed_or_none() {
    let shelf = Shelf::new("placed-kit");
    let left = placed_or_taken_back(&shelf, &shelf.kit(1, 2), 2);
    assert_eq!(left, 2);
}

/// `preset` の音 `all` 個を、置いて手放す・残す・どこかで失敗する。返すのは、手放しても残った場合の数。
fn placed_or_taken_back(shelf: &Shelf, preset: &Preset, all: usize) -> usize {
    shelf.save("one", preset).expect("save");
    let sounds = preset.sounds();
    let progress = Progress::default();
    let to = |name: &str| AssetFolder::of_project(&shelf.folder.dir.join(name)).expect("folder");
    let place = |fault: Fault, name: &str| {
        let task = task(Faulty::new(fault), &progress);
        let (_, ready) = shelf.library.lend(task, &sounds, &to(name))?;
        ready.place(&to(name)).map_err(LibraryError::from)
    };
    let there = |name: &str| visible(&shelf.folder.dir.join(format!("{name}.assets"))).len();
    drop(place(Fault::None, "a").expect("place"));
    assert_eq!(there("a"), 0);
    let _ = place(Fault::None, "a").expect("place").keep();
    assert_eq!(there("a"), all);
    drop(place(Fault::None, "a").expect("place again"));
    assert_eq!(there("a"), all, "the file was there before");

    let (mut failed, mut left) = (0, Vec::new());
    for at in 0..60 {
        for after in [false, true] {
            let name = format!("c{at}{after}");
            match place(Fault::Fail { at, after }, &name) {
                Ok(placed) => {
                    drop(placed);
                    left.extend((there(&name) > 0).then_some((at, after)));
                }
                Err(error) => {
                    assert!(!error.is_done(), "{error}");
                    assert_eq!(there(&name), 0, "{at} {after}");
                    failed = at;
                }
            }
        }
    }
    assert!((5..59).contains(&failed), "every step was tried: {failed}");
    let undoing = left.iter().all(|(at, after)| *at > failed && !after);
    assert!(undoing, "{left:?}");
    left.len()
}

/// 音の 1 つが壊れていたら、どれも写さず、壊れているものだけを覚える。消したあとに残る音は、ほかに使うもののないものだけ。
#[test]
fn a_kit_shares_its_sounds_and_tells_which_one_is_bad() {
    let shelf = Shelf::new("kit-shares");
    let kit = shelf.kit(1, 2);
    shelf.save("kit", &kit).expect("save");
    shelf.save("sampler", &shelf.sampler(1)).expect("save");
    assert_eq!(visible(&shelf.sounds()).len(), 2);
    let sounds = kit.sounds();
    assert_eq!(sounds.len(), 2);
    let name = aoto_core::asset_file_name(&sounds[1].content);
    let whole = std::fs::read(shelf.sounds().join(&name)).expect("read");
    let mut bad = whole.clone();
    *bad.last_mut().expect("a byte") ^= 1;
    std::fs::write(shelf.sounds().join(&name), bad).expect("write");
    let progress = Progress::default();
    let to = AssetFolder::of_project(&shelf.folder.dir.join("to.aoto")).expect("folder");
    let lent = shelf.library.lend(task(Disk, &progress), &sounds, &to);
    let error = lent.map(drop).expect_err("a changed sound");
    assert!(error.to_string().contains(&sounds[1].name), "{error}");
    assert_eq!(visible(&shelf.folder.dir.join("to.aoto.assets")), []);
    let listed = shelf.library.list(&Progress::default()).expect("list");
    let entry = listed.entries.iter().find(|own| own.name == "kit");
    let (right, wrong) = (Verdict::RightContent, Verdict::WrongContent);
    assert_eq!(
        entry.expect("listed").sounds,
        [Sighting::Read(right), Sighting::Read(wrong)]
    );
    std::fs::write(shelf.sounds().join(&name), whole).expect("write");

    let gone = shelf.delete_with(&Disk, "kit").expect("delete");
    let unused: Vec<_> = gone.left_sounds.iter().map(|own| &own.file).collect();
    assert_eq!(unused, [&name], "the sampler uses the other one");
    assert_eq!(visible(&shelf.sounds()).len(), 2, "nothing is deleted");
}
