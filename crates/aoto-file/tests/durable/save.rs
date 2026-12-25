//! 保存は、どこで止まっても・何が失敗しても、ファイルを壊さない。競合は、中身で見つける。
//!
//! ファイルシステムの操作に失敗を差し込む ([`Faulty`]): 決めた番号の操作の前か後で、失敗する・止まる
//! (止まったあとは、どの操作も何もしない。プロセスが落ちたのと同じで、後始末は走らない)。
//! 電源が切れることそのものは試せない。ここで確かめるのは、落ちた時点でディスクにある名前と中身、
//! それと、fsync が置き換えの前 (ファイル) と後 (フォルダ) に、決まった順で呼ばれること。

use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use crate::faults::{session, Fault, Faulty, Folder, Op};
use aoto_core::{Command, Session};
use aoto_file::{Belief, Conflict, Disk, FileError, Files, Identity, LOCK_WAIT};

fn bytes(session: &Session) -> Vec<u8> {
    aoto_file::format::encode(session)
        .expect("encode")
        .into_bytes()
}

fn save(files: &impl Files, path: &Path, session: &Session) -> Result<Identity, FileError> {
    aoto_file::save_with(files, LOCK_WAIT, path, session, Belief::Unchecked)
}

/// 書きかけに最初に使う名前。
fn temporary() -> String {
    format!(".song.aoto.{}.tmp", std::process::id())
}

/// 置き換え (rename) が、何番めの操作か。
const RENAME: usize = 3;

#[test]
fn a_save_writes_syncs_the_file_renames_and_then_syncs_the_folder() {
    let folder = Folder::new("order");
    for round in [100.0, 110.0] {
        let files = Faulty::new(Fault::None);
        save(&files, &folder.song(), &session(round)).expect("save");
        assert_eq!(
            files.log(),
            [Op::Create, Op::Write, Op::Sync, Op::Rename, Op::SyncDir],
            "保存の手順が変わりました。ファイルの fsync は置き換えの前、フォルダの fsync は置き換えの後です \
             (crates/aoto-file/src/save.rs の replace)。順を変えると、電源が切れたときに、書き終えていない中身が \
             もとの名前に付きます"
        );
        assert_eq!(files.log().get(RENAME), Some(&Op::Rename));
    }
    assert_eq!(folder.names(), [".song.aoto.lock", "song.aoto"]);
}

#[test]
fn a_crash_at_any_step_leaves_the_whole_old_file_or_the_whole_new_file() {
    let (old, new, third) = (session(100.0), session(110.0), session(120.0));
    let steps = {
        let folder = Folder::new("count");
        let files = Faulty::new(Fault::None);
        save(&files, &folder.song(), &old).expect("save");
        files.log().len()
    };
    for at in 0..steps {
        for after in [false, true] {
            let what = format!("操作 {at} の{}で止まった", if after { "後" } else { "前" });
            let folder = Folder::new("crash");
            let song = folder.song();
            save(&Disk, &song, &old).expect("old");

            let files = Faulty::new(Fault::Crash { at, after });
            save(&files, &song, &new).expect_err(&what);

            // もとの名前にあるのは、もとの中身の全部か、新しい中身の全部。置き換えの前なら、もとのまま。
            let replaced = at > RENAME || (at == RENAME && after);
            let expected = if replaced { &new } else { &old };
            assert_eq!(
                std::fs::read(&song).expect("read"),
                bytes(expected),
                "{what}"
            );
            assert_eq!(&aoto_file::load(&song).expect("load"), expected, "{what}");

            // 残るのは、書きかけが高々 1 つ。lock ファイルに書き留めてあれば、次の書き手が片付ける。
            let left = folder.files();
            let noted = !left[".song.aoto.lock"].is_empty();
            let litter = left.contains_key(&temporary());
            assert!(left.len() <= 3, "{what}: {:?}", left.keys());
            save(&Disk, &song, &third).expect("the next writer");
            assert_eq!(aoto_file::load(&song).expect("load"), third, "{what}");
            let mut names = vec![".song.aoto.lock".to_owned(), "song.aoto".to_owned()];
            // 作った直後 (書き留める前) に止まった書きかけだけは、誰のものか分からないので、消さずに残す。
            if litter && !noted {
                assert_eq!((at, after), (0, true), "{what}");
                names.insert(0, temporary());
            }
            assert_eq!(folder.names(), names, "{what}");
            assert!(folder.files()[".song.aoto.lock"].is_empty(), "{what}");
        }
    }
}

#[test]
fn a_failure_at_any_step_is_reported_and_leaves_the_old_file_until_the_rename() {
    let (old, new) = (session(100.0), session(110.0));
    for at in 0..5 {
        for after in [false, true] {
            let what = format!("操作 {at} の{}で失敗した", if after { "後" } else { "前" });
            let folder = Folder::new("fail");
            let song = folder.song();
            let base = save(&Disk, &song, &old).expect("old");
            let clean = folder.files();

            let files = Faulty::new(Fault::Fail { at, after });
            let error = aoto_file::save_with(&files, LOCK_WAIT, &song, &new, Belief::Holds(base))
                .expect_err(&what);
            if at < RENAME || (at == RENAME && !after) {
                assert!(matches!(error, FileError::Io { .. }), "{what}: {error}");
                // もとのファイルも、フォルダも、1 バイトも変わらない (書きかけは消してある)。
                let mut expected = clean.clone();
                if (at, after) == (0, true) {
                    // 作れたのに「作れなかった」と言われたファイルは、自分のものだと分からないので、残る。
                    expected.insert(temporary(), Vec::new());
                }
                assert_eq!(folder.files(), expected, "{what}");
            } else {
                // 置き換えたあと。もとの名前は、新しい中身の全部。
                assert_eq!(std::fs::read(&song).expect("read"), bytes(&new), "{what}");
            }
            if at > RENAME {
                assert!(
                    matches!(error, FileError::NotDurable { .. }),
                    "{what}: {error}"
                );
                assert_eq!(folder.names(), [".song.aoto.lock", "song.aoto"], "{what}");
            }
            // どの失敗のあとも、同じ保存をやり直せば通る (同じ中身がもうあっても、競合ではない)。
            aoto_file::save(&song, &new, Belief::Holds(base)).expect("again");
            assert_eq!(aoto_file::load(&song).expect("load"), new, "{what}");
        }
    }
}

#[test]
fn a_full_disk_is_a_typed_error_and_leaves_the_old_file() {
    let folder = Folder::new("full");
    let song = folder.song();
    save(&Disk, &song, &session(100.0)).expect("old");
    let clean = folder.files();

    let files = Faulty::new(Fault::Full { at: 1 });
    let error = save(&files, &song, &session(110.0)).expect_err("no space");
    let FileError::Io { path, source } = &error else {
        panic!("{error}");
    };
    assert_eq!(
        (path, source.kind()),
        (&song, std::io::ErrorKind::StorageFull)
    );
    // 半分だけ書いた書きかけは消してある。もとのファイルはそのまま。
    assert_eq!(files.log(), [Op::Create, Op::Write, Op::Remove]);
    assert_eq!(folder.files(), clean);
}

/// `path` の更新時刻を `like` と同じにする。
fn same_time(path: &Path, like: std::time::SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(like)
        .expect("time");
}

#[test]
fn a_conflict_is_found_by_content_even_with_the_same_size_and_the_same_time() {
    let folder = Folder::new("conflict");
    let song = folder.song();
    let (ours, theirs, next) = (session(100.0), session(200.0), session(110.0));
    assert_eq!(
        bytes(&ours).len(),
        bytes(&theirs).len(),
        "同じ大きさの 2 つ"
    );
    let base = save(&Disk, &song, &ours).expect("ours");
    let modified = std::fs::metadata(&song)
        .expect("meta")
        .modified()
        .expect("time");

    // ほかの誰かが、同じ大きさの別の中身を書き、更新時刻も元に戻した。
    std::fs::write(&song, bytes(&theirs)).expect("theirs");
    same_time(&song, modified);
    let found = std::fs::metadata(&song).expect("meta");
    assert_eq!(
        (found.len(), found.modified().expect("time")),
        (base.bytes(), modified)
    );

    let before = folder.files();
    let error = aoto_file::save(&song, &next, Belief::Holds(base)).expect_err("changed");
    assert!(
        matches!(error, FileError::Conflict { reason: Conflict::Changed, .. }),
        "大きさと時刻が同じでも、中身が違えば競合です (Identity は中身の SHA-256 で比べる): {error}"
    );
    assert_eq!(folder.files(), before, "断った保存は、何も書かない");

    // なくなっていても、ないはずの場所にあっても、競合。
    let other = folder.dir.join("other.aoto");
    let gone = aoto_file::save(&other, &next, Belief::Holds(base)).expect_err("vanished");
    assert!(
        matches!(
            gone,
            FileError::Conflict {
                reason: Conflict::Vanished,
                ..
            }
        ),
        "{gone}"
    );
    let exists = aoto_file::save(&song, &next, Belief::Absent).expect_err("exists");
    assert!(
        matches!(
            exists,
            FileError::Conflict {
                reason: Conflict::Exists,
                ..
            }
        ),
        "{exists}"
    );
    assert!(!other.exists());
    assert_eq!(std::fs::read(&song).expect("read"), bytes(&theirs));

    // 信じていた中身のままなら通る。「それでも上書きする」は、何があっても通る。
    let theirs_id = Identity::of(&bytes(&theirs));
    aoto_file::save(&song, &next, Belief::Holds(theirs_id)).expect("unchanged");
    aoto_file::save(&song, &ours, Belief::Unchecked).expect("overwrite");
    aoto_file::save(&other, &ours, Belief::Absent).expect("a new place");
    assert_eq!(aoto_file::load(&song).expect("load"), ours);
}

#[test]
fn waiting_for_another_writer_is_bounded_and_changes_nothing() {
    let folder = Folder::new("locked");
    let song = folder.song();
    save(&Disk, &song, &session(100.0)).expect("old");
    let before = folder.files();

    // ほかの書き手が、排他を持ったまま止まっている。
    let holder = File::options()
        .write(true)
        .open(folder.dir.join(".song.aoto.lock"))
        .expect("open");
    holder.lock().expect("lock");
    let wait = Duration::from_millis(20);
    let saved = aoto_file::save_with(&Disk, wait, &song, &session(110.0), Belief::Unchecked);
    let edited = aoto_file::edit_with(&Disk, wait, &song, |session| -> Result<(), FileError> {
        session
            .dispatch(&Command::TempoSet { bpm: 120.0 })
            .expect("tempo");
        Ok(())
    });
    for error in [saved.expect_err("locked"), edited.expect_err("locked")] {
        assert!(
            matches!(&error, FileError::Locked { path, waited } if *path == song && *waited == wait),
            "{error}"
        );
    }
    assert_eq!(folder.files(), before);

    // 手放されたら、通る。
    drop(holder);
    save(&Disk, &song, &session(110.0)).expect("free");
}

#[test]
fn the_permissions_of_the_file_are_kept_and_a_read_only_file_is_not_replaced() {
    let folder = Folder::new("mode");
    let song = folder.song();
    let mode = |path: &Path| std::fs::metadata(path).expect("meta").permissions().mode() & 0o777;
    save(&Disk, &song, &session(100.0)).expect("old");
    for kept in [0o600, 0o640, 0o664] {
        std::fs::set_permissions(&song, std::fs::Permissions::from_mode(kept)).expect("chmod");
        save(&Disk, &song, &session(110.0)).expect("save");
        assert_eq!(mode(&song), kept, "{kept:o}");
    }

    // 読み取り専用にしてあるファイルは、置き換えない。
    let before = std::fs::read(&song).expect("read");
    std::fs::set_permissions(&song, std::fs::Permissions::from_mode(0o444)).expect("chmod");
    // root で動かしていると、読み取り専用のファイルにも書ける。
    if File::options().write(true).open(&song).is_err() {
        let error = save(&Disk, &song, &session(120.0)).expect_err("read-only");
        assert!(
            matches!(&error, FileError::Io { source, .. } if source.kind() == std::io::ErrorKind::PermissionDenied),
            "{error}"
        );
        assert_eq!(std::fs::read(&song).expect("read"), before);
        assert_eq!((mode(&song), folder.names().len()), (0o444, 2));
    }
}

#[test]
fn saving_through_a_symbolic_link_replaces_the_file_it_points_to() {
    let folder = Folder::new("link");
    let real = folder.dir.join("real");
    std::fs::create_dir_all(&real).expect("dir");
    let (target, link) = (real.join("song.aoto"), folder.dir.join("link.aoto"));
    std::os::unix::fs::symlink("real/song.aoto", &link).expect("symlink");

    // リンクの先がまだなくても、先に作る。リンクは、リンクのまま。
    let is_link = || {
        std::fs::symlink_metadata(&link)
            .expect("meta")
            .file_type()
            .is_symlink()
    };
    for bpm in [100.0, 110.0] {
        save(&Disk, &link, &session(bpm)).expect("save");
        assert!(
            is_link(),
            "保存がリンクを、ふつうのファイルで置き換えました"
        );
        assert_eq!(aoto_file::load(&target).expect("load"), session(bpm));
        assert_eq!(aoto_file::load(&link).expect("load"), session(bpm));
    }
    // 排他も書きかけも、リンクの先のフォルダ。リンクの隣には何も増えない。
    assert_eq!(folder.names(), ["link.aoto"]);
    let mut inside: Vec<_> = std::fs::read_dir(&real)
        .expect("list")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    inside.sort();
    assert_eq!(inside, [".song.aoto.lock", "song.aoto"]);

    // 読んで・変えて・書くのも、同じ 1 つの場所に対して。
    aoto_file::edit(&link, |session| -> Result<(), FileError> {
        session
            .dispatch(&Command::TempoSet { bpm: 120.0 })
            .expect("tempo");
        Ok(())
    })
    .expect("edit");
    assert!(is_link());
    assert_eq!(
        aoto_file::load(&target).expect("load").project().tempo,
        120.0
    );

    // 輪になったリンクは、たどり続けずに断る。
    let (a, b) = (folder.dir.join("a.aoto"), folder.dir.join("b.aoto"));
    std::os::unix::fs::symlink("b.aoto", &a).expect("symlink");
    std::os::unix::fs::symlink("a.aoto", &b).expect("symlink");
    assert!(matches!(
        save(&Disk, &a, &session(100.0)),
        Err(FileError::Io { .. })
    ));
}

#[test]
fn only_a_temporary_file_that_a_stopped_writer_noted_is_swept() {
    let folder = Folder::new("sweep");
    let song = folder.song();
    save(&Disk, &song, &session(100.0)).expect("old");

    // 書いている途中 (fsync の前) で止まった書き手。
    let files = Faulty::new(Fault::Crash {
        at: 2,
        after: false,
    });
    save(&files, &song, &session(110.0)).expect_err("crash");
    let left = folder.dir.join(temporary());
    assert!(left.exists() && !folder.files()[".song.aoto.lock"].is_empty());

    // 書き留めてある名前でも、別のファイルに替わっていたら (i ノードが違う)、触らない。
    let moved = folder.dir.join("moved-away");
    std::fs::rename(&left, &moved).expect("move");
    std::fs::write(&left, "someone else's").expect("occupy");
    save(&Disk, &song, &session(120.0)).expect("save");
    assert_eq!(std::fs::read(&left).expect("read"), b"someone else's");
    assert!(
        folder.files()[".song.aoto.lock"].is_empty(),
        "記録は片付ける"
    );
    assert!(moved.exists());
}

/// 排他のための名前 (`.song.aoto.lock`) に、この保存が作っていないものを置く。
fn occupy_the_lock_name(shape: &str, folder: &Folder, song: &Path, other: &Path) {
    let lock = folder.dir.join(".song.aoto.lock");
    let _ = std::fs::remove_file(&lock);
    match shape {
        "曲へのリンク" => std::os::unix::fs::symlink("song.aoto", &lock).expect("symlink"),
        "別の曲へのリンク" => std::os::unix::fs::symlink(other, &lock).expect("symlink"),
        "フォルダ" => std::fs::create_dir(&lock).expect("dir"),
        "パイプ" => {
            let made = std::process::Command::new("mkfifo")
                .arg(&lock)
                .status()
                .expect("mkfifo");
            assert!(made.success());
        }
        "曲へのハードリンク" => std::fs::hard_link(song, &lock).expect("hard link"),
        "中身のあるファイル" => std::fs::write(&lock, "someone's notes").expect("write"),
        _ => panic!("{shape}"),
    }
}

// 独立レビュー (#89) の再現: `.song.aoto.lock` が曲へのシンボリックリンクだと、lock ファイルへの書き留めが曲を切り詰め、
// 続く書き込みが失敗すると、曲が 0 バイトで残った。
#[test]
fn whatever_sits_at_the_lock_name_no_song_ever_changes() {
    for shape in [
        "曲へのリンク",
        "別の曲へのリンク",
        "フォルダ",
        "パイプ",
        "曲へのハードリンク",
        "中身のあるファイル",
    ] {
        let folder = Folder::new("lock-shape");
        let (song, other) = (folder.song(), folder.dir.join("other.aoto"));
        save(&Disk, &song, &session(100.0)).expect("song");
        save(&Disk, &other, &session(90.0)).expect("other");
        occupy_the_lock_name(shape, &folder, &song, &other);
        let before = (bytes(&session(100.0)), bytes(&session(90.0)));
        let now = || {
            (
                std::fs::read(&song).expect("song"),
                std::fs::read(&other).expect("other"),
            )
        };

        // 書いている途中で空きがなくなる保存。通らないなら、どの曲も 1 バイトも変わらない。
        let full = Faulty::new(Fault::Full { at: 1 });
        save(&full, &song, &session(110.0)).expect_err(shape);
        assert_eq!(now(), before, "{shape}: 失敗した保存が、曲を変えました");

        // ふつうの保存。通るなら新しい中身の全部、断るなら元のまま。ほかの曲は、どちらでも変わらない。
        let saved = save(&Disk, &song, &session(120.0));
        let expected = match &saved {
            Ok(_) => bytes(&session(120.0)),
            Err(_) => before.0.clone(),
        };
        assert_eq!(now(), (expected, before.1.clone()), "{shape}: {saved:?}");
    }
}

/// 置き換え (rename) の直前に、`switch` を呼ぶファイルシステム。
struct SwitchedBeforeRename<F: Fn()> {
    switch: F,
}

impl<F: Fn()> Files for SwitchedBeforeRename<F> {
    fn create(&self, path: &Path) -> std::io::Result<File> {
        Disk.create(path)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        Disk.write(file, bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        Disk.sync(file)
    }

    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        (self.switch)();
        Disk.rename(from, to)
    }

    fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
        Disk.sync_dir(dir)
    }

    fn remove(&self, path: &Path) -> std::io::Result<()> {
        Disk.remove(path)
    }
}

// 独立レビュー (#89) の再現: 保存先のフォルダがシンボリックリンクで、置き換えの直前に別のフォルダへ付け替えられると、
// 付け替えた先の、同じ名前の別の曲が空になり、保存は「通った」と答えた。
#[test]
fn a_folder_link_switched_in_the_middle_of_a_save_never_touches_the_other_folder() {
    let folder = Folder::new("switch");
    let (a, b, link) = (
        folder.dir.join("a"),
        folder.dir.join("b"),
        folder.dir.join("move"),
    );
    std::fs::create_dir_all(&a).expect("a");
    std::fs::create_dir_all(&b).expect("b");
    std::os::unix::fs::symlink("a", &link).expect("symlink");
    // 付け替えた先には、同じ名前の別の曲と、書きかけと同じ名前の空のファイルがある。
    let theirs = b.join("song.aoto");
    save(&Disk, &theirs, &session(90.0)).expect("theirs");
    std::fs::write(b.join(temporary()), "").expect("an empty file");
    let before = Folder { dir: b.clone() }.files_and_forget();

    let files = SwitchedBeforeRename {
        switch: || {
            std::fs::remove_file(&link).expect("unlink");
            std::os::unix::fs::symlink("b", &link).expect("symlink");
        },
    };
    let new = session(110.0);
    let saved = aoto_file::save_with(
        &files,
        LOCK_WAIT,
        &link.join("song.aoto"),
        &new,
        Belief::Absent,
    );

    let after = Folder { dir: b.clone() }.files_and_forget();
    assert_eq!(
        after, before,
        "付け替えた先のフォルダが変わりました: {saved:?}"
    );
    // 通ったと答えたなら、保存を始めたときのフォルダに、新しい中身の全部がある。
    if saved.is_ok() {
        assert_eq!(
            std::fs::read(a.join("song.aoto")).expect("read"),
            bytes(&new)
        );
    }
}
