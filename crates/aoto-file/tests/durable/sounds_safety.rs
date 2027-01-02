//! 音のフォルダの外に出ないこと、中に書かないこと、結果が本当になる瞬間が 1 つであること。
//! 置き場所と音のフォルダを、リンクや別のフォルダに替えながら確かめる。

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::{symlink, MetadataExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use aoto_file::assets::Task;
use aoto_file::sounds::{FolderState, IndexState, Query, MAX_INDEX_BYTES, MAX_PAGE};
use aoto_file::{Disk, FileError, Files, Progress, SoundError, SoundHome, LOCK_WAIT};
use aoto_props::{Op, Over};

use crate::assets::wav;
use crate::sounds::{names, put, with, Midway, Shelf};

/// 1 つのものの、変わってはいけないこと: 種類と権限、長さ、更新時刻と状態の変更時刻、中身 (リンクなら、その先)。
/// 読まれた時刻 (atime) は、読めば変わるので、約束しない。
pub type Still = (u32, u64, (i64, i64), (i64, i64), Vec<u8>);

/// `dir` の中のすべて。
pub fn everything(dir: &Path) -> BTreeMap<PathBuf, Still> {
    let mut found = BTreeMap::new();
    let mut left = vec![dir.to_owned()];
    while let Some(path) = left.pop() {
        let seen = std::fs::symlink_metadata(&path).expect("look");
        let content = if seen.is_dir() {
            let inner = std::fs::read_dir(&path).expect("list");
            left.extend(inner.map(|entry| entry.expect("entry").path()));
            Vec::new()
        } else if seen.is_symlink() {
            let to = std::fs::read_link(&path).expect("link");
            to.into_os_string().into_encoded_bytes()
        } else {
            std::fs::read(&path).expect("read")
        };
        let times = (
            (seen.mtime(), seen.mtime_nsec()),
            (seen.ctime(), seen.ctime_nsec()),
        );
        found.insert(path, (seen.mode(), seen.len(), times.0, times.1, content));
    }
    found
}

fn all(shelf: &Shelf) -> Vec<String> {
    let query = Query {
        limit: Some(MAX_PAGE),
        ..Query::default()
    };
    names(&shelf.search(&query).expect("search"))
}

/// 読む・変える操作の前に、何かをするディスク。渡るのは、変える操作。読むときは `None`。
pub struct Before<A: Fn(Option<Op>)>(pub A);

aoto_props::files!([A: Fn(Option<Op>)] Before<A>);
impl<A: Fn(Option<Op>)> Over for Before<A> {
    fn around<T>(&self, op: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        (self.0)(Some(op));
        act()
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        (self.0)(None);
        Disk.read(file, buffer)
    }
}

/// 音のヘッダーを初めて読むときに、1 度だけ `act` をするディスク。
pub fn midway(act: impl Fn()) -> impl Files {
    let fired = Cell::new(false);
    Midway(move || {
        if !fired.replace(true) {
            act();
        }
        Ok(())
    })
}

fn scan_through(home: &SoundHome, files: &impl Files) -> Result<u64, SoundError> {
    with(files, |task| home.scan(&task)).map(|(read, _)| read)
}

/// 索引か設定の名前に aoto のものでないものがあれば、理由を言って、そのまま残す。隣に排他のファイルも作らない。
#[test]
fn nothing_that_is_not_ours_is_replaced_whatever_the_place_points_at() {
    let shelf = Shelf::new("sound-aliased");
    let root = shelf.root("Samples");
    let keep = root.join("keep.wav");
    put(&keep, &wav(48, 1));
    shelf.add(&root).expect("add");
    let before = everything(&root);
    let refused = |what: &str| {
        let error = with(&Disk, |task| shelf.home.scan(&task)).expect_err(what);
        assert!(
            matches!(
                error,
                SoundError::NotOurs { .. } | SoundError::OwnPlace { .. }
            ),
            "{what}: {error}"
        );
        assert_eq!(
            everything(&root),
            before,
            "{what} で、利用者のフォルダが変わった"
        );
    };
    symlink(&keep, shelf.index()).expect("link");
    refused("利用者の音を指すリンク");
    symlink(root.join("new.index"), shelf.app().join("sounds.index2")).expect("link");
    std::fs::rename(shelf.app().join("sounds.index2"), shelf.index()).expect("place");
    refused("利用者のフォルダの、まだない名前を指すリンク");
    std::fs::remove_file(shelf.index()).expect("unlink");
    std::fs::write(shelf.index(), wav(48, 2)).expect("write");
    refused("aoto のものでないファイル");
    assert_eq!(std::fs::read(shelf.index()).expect("read"), wav(48, 2));
    std::fs::remove_file(shelf.index()).expect("remove");
    std::fs::create_dir(shelf.index()).expect("folder");
    refused("フォルダ");
    std::fs::remove_dir(shelf.index()).expect("remove");
    let locks = |dir: &Path| {
        let names = std::fs::read_dir(dir).expect("list");
        let names = names.map(|entry| entry.expect("entry").file_name());
        names.filter(|name| name == ".sounds.index.lock").count()
    };
    assert_eq!(locks(&shelf.app()), 0, "断ったのに、排他のファイルを作った");
    assert_eq!(shelf.scan(), 1);

    // 名前が 2 つあるファイルは、もう 1 つの名前の持ち主のもの。
    let other = shelf.root("elsewhere").join("copy.index");
    std::fs::hard_link(shelf.index(), &other).expect("hard link");
    put(&root.join("more.wav"), &wav(48, 1));
    let error = with(&Disk, |task| shelf.home.scan(&task)).expect_err("a hard link");
    assert!(matches!(error, SoundError::NotOurs { .. }), "{error}");
    std::fs::remove_file(&other).expect("remove");
    shelf.scan();

    // 設定も。
    let setting = shelf.app().join("sounds.json");
    let aside = shelf.root("elsewhere").join("sounds.json");
    std::fs::rename(&setting, &aside).expect("aside");
    symlink(&aside, &setting).expect("link");
    let second = shelf.root("Second");
    let before = std::fs::read(&aside).expect("read");
    let error = shelf.add(&second).expect_err("a link");
    assert!(matches!(error, SoundError::Setting { .. }), "{error}");
    assert_eq!(std::fs::read(&aside).expect("read"), before);
}

/// 設定と索引の置き場所を含むフォルダは足せず、含むことになったら書かない。比べるのは、どのフォルダかで、パスの文字ではない。
#[test]
fn the_app_never_writes_in_a_sound_folder_that_holds_its_own_place() {
    let shelf = Shelf::new("sound-overlap");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    let inside = |home: &SoundHome, path: &Path| {
        let error = with(&Disk, |task| home.add(&task, path)).expect_err("inside");
        assert!(matches!(error, SoundError::OwnPlace { .. }), "{error}");
    };
    // 置き場所はまだない: 作る前に断る。
    let before = everything(&root);
    inside(&SoundHome::at(&root.join("aoto")), &root);
    assert_eq!(everything(&root), before);
    // リンクを通っても、同じ。
    let alias = shelf.app().with_file_name("Alias");
    symlink(&root, &alias).expect("link");
    inside(&SoundHome::at(&alias.join("aoto")), &root);
    assert_eq!(everything(&root), before);
    // 置き場所のフォルダそのものがリンクなら、先が見るフォルダでなくても、使わない。
    let elsewhere = shelf.root("Elsewhere");
    let to_elsewhere = shelf.app().with_file_name("Link");
    symlink(&elsewhere, &to_elsewhere).expect("link");
    let linked = SoundHome::at(&to_elsewhere);
    with(&Disk, |task| linked.add(&task, &root)).expect_err("a link");
    assert_eq!(everything(&elsewhere).len(), 1, "リンクの先に書いた");
    // 索引の置き場所だけを含むフォルダも。
    let user = shelf.root("Home");
    let caches = shelf.root("Home/Library/Caches");
    std::fs::create_dir_all(user.join("Library/Application Support")).expect("dir");
    let home = SoundHome::from_env(None, Some(user.into())).expect("home");
    inside(&home, &caches);

    // 足したあとで、置き場所が中へ移った。
    shelf.add(&root).expect("add");
    shelf.scan();
    std::fs::rename(shelf.app(), root.join("app")).expect("move");
    let before = everything(&root);
    let moved = SoundHome::at(&root.join("app"));
    let error = scan_through(&moved, &Disk).expect_err("inside");
    assert!(matches!(error, SoundError::OwnPlace { .. }), "{error}");
    let second = shelf.root("Second");
    inside(&moved, &second);
    assert_eq!(everything(&root), before);
    // 直せる: そのフォルダを外すのは、外したあとの設定で決める。
    with(&Disk, |task| moved.remove(&task, &root)).expect("remove");
    with(&Disk, |task| moved.add(&task, &second)).expect("add");
}

/// 登録したフォルダの、上のフォルダがリンクに替わったら、別のところを読まない。
#[test]
fn a_link_anywhere_above_a_sound_folder_is_not_followed() {
    let shelf = Shelf::new("sound-above");
    let root = shelf.root("Music/Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    let elsewhere = shelf.root("Elsewhere/Samples");
    put(&elsewhere.join("secret.wav"), &wav(48, 1));
    shelf.add(&root).expect("add");
    shelf.scan();
    let music = root.parent().expect("above");
    let aside = music.with_file_name("Aside");
    std::fs::rename(music, &aside).expect("move");
    symlink(elsewhere.parent().expect("above"), music).expect("link");
    assert_eq!(shelf.scan(), 0, "よそのファイルを開いた");
    assert_eq!(all(&shelf), ["a.wav"]);
    let folders = shelf.home.overview().expect("overview").folders;
    assert!(matches!(folders[0].state, FolderState::Missing(..)));
}

/// 開いたあとでフォルダの外へ動かされたフォルダの中身は、索引に入らない。
#[test]
fn a_folder_that_is_moved_out_during_a_scan_is_left_at_once() {
    let shelf = Shelf::new("sound-moved");
    let root = shelf.root("Samples");
    put(&root.join("in/one.wav"), &wav(48, 1));
    put(&root.join("in/other.wav"), &wav(48, 1));
    put(&root.join("in/sub/two.wav"), &wav(48, 1));
    let outside = shelf.root("Outside");
    shelf.add(&root).expect("add");
    let files = midway(|| {
        std::fs::rename(root.join("in"), outside.join("in")).expect("move");
        put(&outside.join("in/later.wav"), &wav(48, 1));
        put(&outside.join("in/sub/later.wav"), &wav(48, 1));
    });
    let read = scan_through(&shelf.home, &files).expect("scan");
    assert_eq!(read, 1, "動いたあとも、よそのファイルを開いた");
    assert_eq!(all(&shelf), [""; 0]);
    let folders = shelf.home.overview().expect("overview").folders;
    let FolderState::Scanned(tally) = &folders[0].state else {
        panic!("not scanned");
    };
    assert_eq!(
        (tally.files, &tally.unreadable_first[..]),
        (0, &["in".to_owned()][..])
    );
}

/// 根のフォルダごと別のものに替わったら、続きは読まない: 中のフォルダが一緒に動いていても、もとのパスに戻っていても、そこはもう、
/// 足したフォルダの中ではない。
#[test]
fn a_folder_whose_root_was_swapped_is_not_read() {
    for back in [false, true] {
        let shelf = Shelf::new("sound-root-swapped");
        let root = shelf.root("Samples");
        for name in ["1", "2", "3", "4", "5"] {
            put(
                &root.join("in").join(name).with_extension("wav"),
                &wav(48, 1),
            );
        }
        shelf.add(&root).expect("add");
        let aside = root.with_extension("aside");
        let files = midway(|| {
            std::fs::rename(&root, &aside).expect("move");
            std::fs::create_dir(&root).expect("another root");
            if back {
                std::fs::rename(aside.join("in"), root.join("in")).expect("back");
            }
        });
        let read = scan_through(&shelf.home, &files).expect("scan");
        assert_eq!(read, 1, "{back}: 替わったあとも、ヘッダーを読んだ");
        assert_eq!(all(&shelf), [""; 0], "{back}");
    }
}

/// 調べているあいだに、フォルダの名前の大文字と小文字だけが替わったとき (#202)。
///
/// 分けないボリュームでは、同じ場所: 動いたことにせず、音を 1 つずつ並べ、そのまま使える。並べる書き方は、見たときのもので、次に調べると、
/// いまのものになる。分けるボリュームでは、動いたことになり、何も並べない。
#[test]
fn a_folder_spelled_in_another_case_during_a_scan_moves_only_where_the_volume_says_so() {
    let shelf = Shelf::new("sound-case");
    let root = shelf.root("Samples");
    for name in ["in/one.wav", "in/sub/two.wav", "three.wav"] {
        put(&root.join(name), &wav(48, 1));
    }
    shelf.add(&root).expect("add");
    let now = root.with_file_name("SAMPLES");
    let files = midway(|| {
        std::fs::rename(&root, &now).expect("rename");
        std::fs::rename(now.join("in"), now.join("IN")).expect("rename");
    });
    for again in [false, true] {
        let scanned = scan_through(&shelf.home, &files);
        scanned.unwrap_or_else(|error| panic!("{again}: {error}"));
        let folders = shelf.home.overview().expect("overview").folders;
        let sounds = shelf.all();
        if !root.exists() {
            let is_missing = matches!(&folders[0].state, FolderState::Missing(..));
            assert!(is_missing && sounds.is_empty(), "{again}: {folders:?}");
            continue;
        }
        assert!(
            matches!(&folders[0].state, FolderState::Scanned(tally) if tally.unreadable == 0),
            "{again}: {folders:?}"
        );
        assert_eq!(sounds.len(), 3, "{again}: {sounds:?}");
        for sound in &sounds {
            let drawn = with(&Disk, |task| {
                shelf.home.outline(&task, &sound.path, &sound.seen)
            });
            drawn.unwrap_or_else(|error| panic!("{again}: {error}"));
        }
        let is_now = |own: &aoto_file::sounds::Sound| own.path.ends_with("IN/one.wav");
        assert!(!again || sounds.iter().any(is_now), "{sounds:?}");
    }
}

/// 最後の音を読んでいるあいだに動かされたら、次に開くものがなくても気づく。
#[test]
fn a_folder_that_is_moved_out_while_its_last_sound_is_read_is_left_out() {
    let shelf = Shelf::new("sound-moved-last");
    let root = shelf.root("Samples");
    put(&root.join("in/only.wav"), &wav(48, 1));
    let outside = shelf.root("Outside");
    shelf.add(&root).expect("add");
    let files = midway(|| {
        std::fs::rename(root.join("in"), outside.join("in")).expect("move");
    });
    assert_eq!(scan_through(&shelf.home, &files).expect("scan"), 1);
    assert_eq!(all(&shelf), [""; 0]);
}

/// 調べているあいだに、もう 1 つの aoto がフォルダか索引を変えたら、古いほうの結果は使わない。
#[test]
fn an_older_scan_never_replaces_what_another_aoto_did_meanwhile() {
    let shelf = Shelf::new("sound-race");
    let (a, b) = (shelf.root("A"), shelf.root("B"));
    put(&a.join("a.wav"), &wav(48, 1));
    put(&b.join("b.wav"), &wav(48, 1));
    let other = SoundHome::at(&shelf.app());
    let overtaken = |act: &dyn Fn()| {
        let error = scan_through(&shelf.home, &midway(act)).expect_err("overtaken");
        assert!(matches!(error, SoundError::Overtaken), "{error}");
    };
    shelf.add(&a).expect("add");
    // フォルダを替えて、調べた。
    overtaken(&|| {
        with(&Disk, |task| other.remove(&task, &a)).expect("remove");
        with(&Disk, |task| other.add(&task, &b)).expect("add");
        scan_through(&other, &Disk).expect("scan");
    });
    assert_eq!(all(&shelf), ["b.wav"]);
    // フォルダを替えただけ。
    with(&Disk, |task| other.add(&task, &a)).expect("add");
    overtaken(&|| {
        with(&Disk, |task| other.remove(&task, &b)).expect("remove");
    });
    // 同じフォルダを、もっと新しく調べた。
    overtaken(&|| {
        put(&a.join("new.wav"), &wav(48, 1));
        scan_through(&other, &Disk).expect("scan");
    });
    assert_eq!(all(&shelf), ["a.wav", "new.wav"]);
    // 1 バイトも違わない索引を書き直しただけなら、続けてよい。
    put(&a.join("last.wav"), &wav(48, 1));
    let same = || {
        let bytes = std::fs::read(shelf.index()).expect("read");
        std::fs::write(shelf.index(), bytes).expect("write");
    };
    scan_through(&shelf.home, &midway(same)).expect("scan");
    assert_eq!(all(&shelf), ["a.wav", "last.wav", "new.wav"]);
}

/// 「やめる」は、結果が本当になる直前まで通り、過ぎたら断られる。どの操作の前で言っても、答えと結果が食い違わない。
#[test]
fn a_cancel_is_either_accepted_and_changes_nothing_or_refused() {
    let shelf = Shelf::new("sound-late");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    // 始まる前に言われた。
    let progress = Progress::default();
    assert!(progress.cancel());
    let task = Task {
        files: &Disk,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let error = shelf.home.add(&task, &root).expect_err("cancelled");
    assert!(matches!(error, SoundError::Cancelled), "{error}");
    assert_eq!(
        shelf.home.folders().expect("folders"),
        [""; 0].map(PathBuf::from)
    );
    assert!(!shelf.app().exists(), "断ったのに、置き場所を作った");

    let second = shelf.root("Second");
    shelf.add(&root).expect("add");
    let state = || {
        let folders = shelf.home.folders().expect("folders");
        let names = std::fs::read_dir(shelf.app()).expect("list");
        let names = names.map(|entry| entry.expect("entry").file_name());
        let lock = |name: &OsStr| Path::new(name).extension() == Some(OsStr::new("lock"));
        // 書きかけが残っていないことも見る。
        let mut names: Vec<_> = names.filter(|name| !lock(name)).collect();
        names.sort();
        (folders, std::fs::read(shelf.index()).ok(), names)
    };
    // 足すのと、調べるのを、それぞれの `at` 番目の操作の直前で「やめる」と言いながら。
    for adding in [true, false] {
        let (mut accepted, mut refused) = (0, 0);
        for at in 0.. {
            let before = state();
            let progress = Progress::default();
            let (count, answer) = (Cell::new(0), RefCell::new(None));
            let files = Before(|_| {
                if count.replace(count.get() + 1) == at {
                    *answer.borrow_mut() = Some(progress.cancel());
                }
            });
            let task = Task {
                files: &files,
                wait: LOCK_WAIT,
                progress: &progress,
            };
            let done = if adding {
                shelf.home.add(&task, &second).map(drop)
            } else {
                put(&root.join("a.wav"), &wav(48 + at, 1));
                shelf.home.scan(&task).map(drop)
            };
            match answer.take() {
                Some(true) => {
                    let error = done.expect_err("cancelled");
                    assert!(matches!(error, SoundError::Cancelled), "{at}: {error}");
                    assert_eq!(state(), before, "{at}");
                    accepted += 1;
                }
                late => {
                    done.unwrap_or_else(|error| panic!("{at}: {error}"));
                    assert_ne!(state(), before, "{at}");
                    if adding {
                        shelf.remove(&second).expect("remove");
                    }
                    if late.is_none() {
                        break;
                    }
                    refused += 1;
                }
            }
        }
        assert!(accepted > 3 && refused > 0, "{accepted} / {refused}");
    }
}

/// 上限より長くなった索引も、aoto のものと分かれば、調べ直して直せる。
#[test]
fn an_index_that_is_too_long_is_made_again() {
    let shelf = Shelf::new("sound-long");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    shelf.add(&root).expect("add");
    shelf.scan();
    let whole = std::fs::read(shelf.index()).expect("read");
    for length in [MAX_INDEX_BYTES + 1, 256 * 1024 * 1024 + 1] {
        let index = File::options().write(true).open(shelf.index());
        index.expect("open").set_len(length).expect("sparse");
        let state = shelf.home.overview().expect("overview").index;
        assert!(matches!(state, IndexState::Damaged(_)), "{state:?}");
        let reads = Cell::new(0);
        let files = Before(|what| reads.set(reads.get() + u32::from(what.is_none())));
        assert_eq!(scan_through(&shelf.home, &files).expect("scan"), 1);
        assert!(
            reads.get() < 1000,
            "捨てる索引を、終わりまで読んだ: {reads:?}"
        );
        assert_eq!(std::fs::read(shelf.index()).expect("read"), whole);
    }
}

/// 手で書き換えた設定の、`..` などの入った場所は、読まずに断る。
#[test]
fn a_setting_with_a_path_that_aoto_does_not_write_is_refused() {
    let shelf = Shelf::new("sound-dots");
    let root = shelf.root("Samples");
    shelf.add(&root).expect("add");
    let setting = shelf.app().join("sounds.json");
    let text = std::fs::read_to_string(&setting).expect("read");
    let shown = root.to_str().expect("text");
    for odd in [
        format!("{shown}/../Samples"),
        format!("{shown}/."),
        format!("{shown}/"),
        format!("/{shown}"),
        "Samples".to_owned(),
    ] {
        let edited = text.replace(shown, &odd);
        std::fs::write(&setting, &edited).expect("write");
        let error = shelf.home.folders().expect_err(&odd);
        assert!(
            matches!(error, SoundError::Setting { .. }),
            "{odd}: {error}"
        );
        assert!(shelf.remove(&root).is_err());
        assert_eq!(std::fs::read_to_string(&setting).expect("read"), edited);
    }
}

/// 失敗したテストが、もう 1 つのスレッドを待ち続けない。
struct Stop<'a>(&'a AtomicBool);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// 調べているあいだ、ほかのスレッドが、フォルダを動かし、リンクに替え、戻し続ける。外の印は 1 度も現れず、利用者のものは変わらない。
#[test]
fn a_marker_outside_never_appears_while_folders_are_moved_and_linked() {
    let shelf = Shelf::new("sound-storm");
    let root = shelf.root("Top/Samples");
    for folder in 0..4 {
        for file in 0..6 {
            put(&root.join(format!("d{folder}/sub/{file}.wav")), &wav(48, 1));
            put(&root.join(format!("d{folder}/{file}.wav")), &wav(48, 1));
        }
    }
    let outside = shelf.root("Outside");
    for place in ["d", "d/sub", "Top/Samples", "Top/Samples/d0/sub"] {
        put(&outside.join(place).join("marker.wav"), &wav(48, 1));
    }
    shelf.add(&root).expect("add");
    let contents = |dir: &Path| {
        let found = everything(dir).into_iter();
        let found = found.map(|(path, (mode, _, _, _, content))| (path, (mode, content)));
        found.collect::<BTreeMap<_, _>>()
    };
    let before = contents(&root);
    let (scans, stop) = (AtomicU64::new(0), AtomicBool::new(false));
    let rename = |from: &Path, to: &Path| std::fs::rename(from, to).expect("rename");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut dice = 0x2545_f491_4f6c_dd1d_u64;
            while !stop.load(Ordering::SeqCst) {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                let folder = root.join(format!("d{}", (dice >> 8) % 4));
                let parked = outside.join("parked");
                match dice % 4 {
                    // リンクに替えて、戻す。
                    0 => {
                        rename(&folder, &parked);
                        symlink(outside.join("d"), &folder).expect("link");
                        std::thread::sleep(Duration::from_micros(dice >> 53));
                        std::fs::remove_file(&folder).expect("unlink");
                        rename(&parked, &folder);
                    }
                    // 外へ動かして、そこに印を置く。いまの調べが終わるまで、戻さない。
                    1 => {
                        rename(&folder, &parked);
                        let marker = parked.join("sub/marker.wav");
                        std::fs::write(&marker, wav(48, 1)).expect("marker");
                        let now = scans.load(Ordering::SeqCst);
                        while scans.load(Ordering::SeqCst) < now + 1 && !stop.load(Ordering::SeqCst)
                        {
                            std::thread::yield_now();
                        }
                        std::fs::remove_file(&marker).expect("remove");
                        rename(&parked, &folder);
                    }
                    // 根の上のフォルダごと、リンクに替える。
                    2 => {
                        let top = root.parent().expect("above");
                        rename(top, &parked);
                        symlink(outside.join("Top"), top).expect("link");
                        std::thread::sleep(Duration::from_micros(dice >> 53));
                        std::fs::remove_file(top).expect("unlink");
                        rename(&parked, top);
                    }
                    // 中のフォルダどうしを入れ替える。
                    _ => {
                        let inner = folder.join("sub");
                        rename(&inner, &parked);
                        std::thread::yield_now();
                        rename(&parked, &inner);
                    }
                }
            }
        });
        let _stop = Stop(&stop);
        let started = Instant::now();
        let mut found = 0;
        while started.elapsed() < Duration::from_secs(4) {
            // 前の索引を使わず、毎回、全部を開く。
            let _ = std::fs::remove_file(shelf.index());
            shelf.scan();
            let sounds = all(&shelf);
            let marked = sounds.iter().find(|name| name.contains("marker"));
            assert_eq!(marked, None);
            found += sounds.len();
            scans.fetch_add(1, Ordering::SeqCst);
        }
        let scans = scans.load(Ordering::SeqCst);
        assert!(scans > 5 && found > 0, "{scans} scans found {found}");
    });
    assert_eq!(contents(&root), before);
    shelf.scan();
    assert_eq!(all(&shelf).len(), 48);
}

/// 調べても、探しても、利用者のフォルダの中身・名前・権限・更新時刻・状態の変更時刻は、変わらない。
#[test]
fn scanning_and_searching_leave_every_promised_part_of_the_folder_as_it_was() {
    let shelf = Shelf::new("sound-still");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    put(&root.join("in/b.wave"), &wav(48, 1));
    put(&root.join("in/broken.wav"), b"x");
    symlink(root.join("a.wav"), root.join("link.wav")).expect("link");
    let before = everything(&root);
    shelf.add(&root).expect("add");
    assert_eq!(shelf.scan(), 3);
    shelf.scan();
    assert_eq!(all(&shelf), ["a.wav", "in/b.wave", "in/broken.wav"]);
    shelf.remove(&root).expect("remove");
    assert_eq!(everything(&root), before);
}

/// 答えが使うのは、確定した瞬間の設定と索引: あとから読み直して失敗しない。
#[test]
fn the_answer_of_a_change_is_the_state_of_that_moment() {
    let shelf = Shelf::new("sound-answer");
    let root = shelf.root("Samples");
    put(&root.join("a.wav"), &wav(48, 1));
    let setting = shelf.app().join("sounds.json");
    // 名前を付け替えたすぐあとで、設定が読めなくなる。
    let files = Before(|what| {
        if what == Some(Op::SyncDir) && setting.exists() {
            std::fs::write(&setting, "{").expect("spoil");
        }
    });
    let (_, overview) = with(&files, |task| shelf.home.add(&task, &root)).expect("add");
    assert_eq!(overview.folders[0].path, root);
    assert!(matches!(
        shelf.home.folders(),
        Err(SoundError::Setting { .. })
    ));
    let error = scan_through(&shelf.home, &Disk).expect_err("unreadable");
    assert!(!matches!(
        error,
        SoundError::File(FileError::NotDurable { .. })
    ));
}

/// 設定を排他しているあいだは、見るフォルダに触らない: 答えないフォルダがあると、ほかの aoto が、外すこともできなくなる。
#[test]
fn a_folder_is_not_looked_at_while_the_setting_is_held() {
    let shelf = Shelf::new("sound-held");
    let (first, second) = (shelf.root("First"), shelf.root("Second"));
    shelf.add(&first).expect("add");
    let held = || {
        let lock = File::open(shelf.app().join(".sounds.json.lock")).expect("lock");
        matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock))
    };
    // 排他したすぐあとに、足そうとしているフォルダがなくなる。見直せば、断ることになる。
    let gone = Cell::new(false);
    let files = Before(|_| {
        if !gone.get() && held() {
            std::fs::remove_dir(&second).expect("remove");
            gone.set(true);
        }
    });
    with(&files, |task| shelf.home.add(&task, &second)).expect("add");
    assert!(gone.get());
    assert_eq!(shelf.home.folders().expect("folders"), [first, second]);
}
