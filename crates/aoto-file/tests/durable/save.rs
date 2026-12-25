//! 保存は、どこで止まっても・何が失敗しても、ファイルを壊さない。競合は、中身で見つける。
//!
//! ファイルシステムの操作に失敗を差し込む ([`Faulty`]): 決めた番号の操作の前か後で、失敗する・止まる
//! (止まったあとは、どの操作も何もしない。プロセスが落ちたのと同じで、後始末は走らない)。
//! 電源が切れることそのものは試せない。ここで確かめるのは、落ちた時点でディスクにある名前と中身、
//! それと、fsync が置き換えの前 (ファイル) と後 (フォルダ) に、決まった順で呼ばれること。

use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use crate::faults::{files_in, session, Fault, Faulty, Folder, Op};
use aoto_core::{Command, Session};
use aoto_file::removal::Permit;
use aoto_file::{
    Belief, Conflict, Dir, Disk, FileError, Files, Identify, Identity, Replace, LOCK_WAIT,
};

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
    format!(".song.aoto.aoto-tmp-{}-0", std::process::id())
}

/// 書きかけを作ったことの書き留めの名前。
const NOTE: &str = ".song.aoto.aoto-note";

/// もうあるファイルを置き換える保存の手順。書き留めは、書きかけを作った直後と、入れ替える直前に書く。
const REPLACING: [Op; 9] = [
    Op::Create,
    Op::Create,
    Op::Write,
    Op::Write,
    Op::Sync,
    Op::Write,
    Op::Rename,
    Op::Remove,
    Op::SyncDir,
];

/// 書き留めの 1 行めを書くのが、何番めの操作か。
const NOTED: usize = 2;

/// 中身を書くのが、何番めの操作か。
const WRITE: usize = 3;

/// 入れ替え (rename) が、何番めの操作か。
const RENAME: usize = 6;

#[test]
fn a_save_writes_syncs_the_file_renames_and_then_syncs_the_folder() {
    let folder = Folder::new("order");
    let creating = [&REPLACING[..5], &[Op::Rename, Op::SyncDir]].concat();
    for (round, expected) in [(100.0, creating), (110.0, REPLACING.to_vec())] {
        let files = Faulty::new(Fault::None);
        save(&files, &folder.song(), &session(round)).expect("save");
        assert_eq!(
            files.log(),
            expected,
            "保存の手順が変わりました。ファイルの fsync は置き換えの前、フォルダの fsync は置き換えの後です \
             (crates/aoto-file/src/save.rs の replace)。順を変えると、電源が切れたときに、書き終えていない中身が \
             もとの名前に付きます"
        );
    }
    assert_eq!(folder.names(), [".song.aoto.lock", "song.aoto"]);
}

#[test]
fn a_crash_at_any_step_leaves_the_whole_old_file_or_the_whole_new_file() {
    let (old, new, third) = (session(100.0), session(110.0), session(120.0));
    for at in 0..REPLACING.len() {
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

            // 残るのは、書きかけが高々 1 つと、その書き留め。書き留めてあれば、次の書き手が片付ける。
            // lock ファイルには、何も書かれない。
            let left = folder.files();
            let noted = left.contains_key(NOTE);
            let litter = left.contains_key(&temporary());
            assert!(left.len() <= 4, "{what}: {:?}", left.keys());
            assert!(left[".song.aoto.lock"].is_empty(), "{what}");
            // 書き留めだけが残るのは、もとの版を消したあとに止まったとき。
            assert!(
                !noted || litter || replaced,
                "{what}: 書き留めだけが残りました"
            );
            save(&Disk, &song, &third).expect("the next writer");
            assert_eq!(aoto_file::load(&song).expect("load"), third, "{what}");
            let mut names = vec![".song.aoto.lock".to_owned(), "song.aoto".to_owned()];
            // 作った直後 (書き留める前) に止まった、まだ空の書きかけだけは、誰のものか分からないので、消さずに残す。
            if litter && at <= NOTED && (at, after) != (NOTED, true) {
                assert_eq!(left[&temporary()], b"", "{what}");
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
    let mut landed = 0;
    for at in 0..REPLACING.len() {
        for after in [false, true] {
            let what = format!("操作 {at} の{}で失敗した", if after { "後" } else { "前" });
            let folder = Folder::new("fail");
            let song = folder.song();
            let base = save(&Disk, &song, &old).expect("old");
            let clean = folder.files();

            let files = Faulty::new(Fault::Fail { at, after });
            let saved = aoto_file::save_with(&files, LOCK_WAIT, &song, &new, Belief::Holds(base));
            let Some(error) = saved.err() else {
                // 置き換えが済んでいたのに「失敗した」と言われた。もとの名前が指すものを見て、済んでいると分かる。
                // もとの版を消せなかったのも、保存の失敗ではない。
                assert!((at, after) == (RENAME, true) || at == RENAME + 1, "{what}");
                assert_eq!(std::fs::read(&song).expect("read"), bytes(&new), "{what}");
                landed += 1;
                // 残っていても、次の保存が片付ける。
                aoto_file::save(&song, &old, Belief::Holds(Identity::of(&bytes(&new))))
                    .expect("the next save");
                assert_eq!(folder.names(), [".song.aoto.lock", "song.aoto"], "{what}");
                continue;
            };
            if at < RENAME || (at == RENAME && !after) {
                assert!(matches!(error, FileError::Io { .. }), "{what}: {error}");
                // もとのファイルも、フォルダも、1 バイトも変わらない (書きかけは消してある)。
                let mut expected = clean.clone();
                if (at, after) == (0, true) {
                    // 作れたのに「作れなかった」と言われたファイルは、自分のものだと分からないので、残る。
                    expected.insert(temporary(), Vec::new());
                }
                if (at, after) == (1, true) {
                    // 書き留めも同じ。空の書き留めは、次の書き手が消す。
                    expected.insert(NOTE.to_owned(), Vec::new());
                }
                assert_eq!(folder.files(), expected, "{what}");
            } else {
                // 置き換えたあと。もとの名前は、新しい中身の全部。
                assert_eq!(std::fs::read(&song).expect("read"), bytes(&new), "{what}");
            }
            if at > RENAME {
                // 置き換えたあとの失敗は、種類で分かる。書いた中身の指紋も付いている (次の保存が、自分の書き込みと競合しない)。
                assert!(
                    matches!(&error, FileError::NotDurable { written, .. } if *written == Identity::of(&bytes(&new))),
                    "{what}: {error}"
                );
                assert_eq!(folder.names(), [".song.aoto.lock", "song.aoto"], "{what}");
            }
            // どの失敗のあとも、同じ保存をやり直せば通る (同じ中身がもうあっても、競合ではない)。
            aoto_file::save(&song, &new, Belief::Holds(base)).expect("again");
            assert_eq!(aoto_file::load(&song).expect("load"), new, "{what}");
        }
    }
    assert_eq!(
        landed, 3,
        "済んでいた置き換えを、失敗として答えています (何も変えていない、とは言えない)"
    );
}

#[test]
fn a_full_disk_is_a_typed_error_and_leaves_the_old_file() {
    // 書き込みは 3 つ: 書き留め、中身、入れ替える前の書き留め。どれも、半分だけ書いて止まる。
    let writes = (0..REPLACING.len()).filter(|at| REPLACING[*at] == Op::Write);
    for at in writes {
        let folder = Folder::new("full");
        let song = folder.song();
        save(&Disk, &song, &session(100.0)).expect("old");
        let clean = folder.files();

        let files = Faulty::new(Fault::Full { at });
        let error = save(&files, &song, &session(110.0)).expect_err("no space");
        let FileError::Io { path, source } = &error else {
            panic!("{at}: {error}");
        };
        assert_eq!(
            (path, source.kind()),
            (&song, std::io::ErrorKind::StorageFull),
            "{at}"
        );
        // 半分だけ書いた書きかけは消してある。もとのファイルはそのまま。
        assert_eq!(files.log(), [&REPLACING[..=at], &[Op::Remove]].concat());
        assert_eq!(folder.files(), clean, "{at}");
    }
}

// 書き留めの行を書いている途中で落ちると、半分の行が残る。それを「aoto の書き留めではない」と断ると、
// 利用者が隠しファイルを消すまで、2 度と保存できない。
#[test]
fn a_note_torn_by_a_crash_does_not_block_the_next_save() {
    let folder = Folder::new("torn");
    let song = folder.song();
    save(&Disk, &song, &session(100.0)).expect("old");
    stopped_writer(&folder);
    let whole = std::fs::read(folder.dir.join(NOTE)).expect("note");
    std::fs::remove_file(folder.dir.join(temporary())).expect("temporary");
    for length in 0..whole.len() {
        std::fs::write(folder.dir.join(NOTE), &whole[..length]).expect("torn");
        save(&Disk, &song, &session(110.0))
            .unwrap_or_else(|error| panic!("{length} バイトで切れた書き留め: {error}"));
        assert!(!folder.files().contains_key(NOTE), "{length}");
    }
    // 途中で切れたのではない、別のものは、これまでどおり断る。
    std::fs::write(folder.dir.join(NOTE), "my notes").expect("notes");
    let error = save(&Disk, &song, &session(120.0)).expect_err("not a note");
    assert!(matches!(error, FileError::Foreign { .. }), "{error}");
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

/// 書いている途中 (書き出しの前) で止まった書き手。返すのは、残った書きかけ。
fn stopped_writer(folder: &Folder) -> std::path::PathBuf {
    let files = Faulty::new(Fault::Crash {
        at: WRITE,
        after: true,
    });
    save(&files, &folder.song(), &session(110.0)).expect_err("crash");
    let left = folder.dir.join(temporary());
    assert!(left.exists() && folder.files().contains_key(NOTE));
    left
}

// 独立レビュー (#89): 片付けの呼び出しを消す変異が、ほかのテストでたまたま落ちるだけだった。
// 止まった書き手の書きかけは**消える**。生きている書き手 (排他を持っている) の書きかけは**消えない**。
#[test]
fn the_temporary_file_of_a_stopped_writer_is_removed_and_the_one_of_a_live_writer_is_not() {
    let folder = Folder::new("sweep-dead");
    let song = folder.song();
    save(&Disk, &song, &session(100.0)).expect("old");
    let left = stopped_writer(&folder);

    // 次の書き手が、片付ける: 書きかけも、書き留めも残らない。
    save(&Disk, &song, &session(120.0)).expect("save");
    assert!(
        !left.exists(),
        "止まった書き手の書きかけが残りました (crates/aoto-file/src/save.rs の replace は、書く前に WriteLock::sweep を呼ぶ)"
    );
    assert_eq!(folder.names(), [".song.aoto.lock", "song.aoto"]);

    // 生きている書き手: 排他を持ったまま、書きかけと書き留めを置いている。
    let left = stopped_writer(&folder);
    let holder = File::open(folder.dir.join(".song.aoto.lock")).expect("open");
    holder.lock().expect("lock");
    let before = folder.files();
    let wait = Duration::from_millis(20);
    let error = aoto_file::save_with(&Disk, wait, &song, &session(130.0), Belief::Unchecked)
        .expect_err("locked");
    assert!(matches!(error, FileError::Locked { .. }), "{error}");
    assert!(left.exists(), "生きている書き手の書きかけを消しました");
    assert_eq!(folder.files(), before);
}

#[test]
fn only_a_temporary_file_that_a_stopped_writer_noted_is_swept() {
    let folder = Folder::new("sweep");
    let song = folder.song();
    save(&Disk, &song, &session(100.0)).expect("old");
    let left = stopped_writer(&folder);

    // 書き留めてある名前でも、別のファイルに替わっていたら (i ノードが違う)、触らない。
    let moved = folder.dir.join("moved-away");
    std::fs::rename(&left, &moved).expect("move");
    std::fs::write(&left, "someone else's").expect("occupy");
    save(&Disk, &song, &session(120.0)).expect("save");
    assert_eq!(std::fs::read(&left).expect("read"), b"someone else's");
    assert!(!folder.files().contains_key(NOTE), "書き留めは片付ける");
    assert!(moved.exists());

    // 書き留めのない書きかけ (名前の形が同じだけ) には、触らない。
    let stray = folder.dir.join(".song.aoto.aoto-tmp-1-0");
    std::fs::write(&stray, "").expect("stray");
    save(&Disk, &song, &session(130.0)).expect("save");
    assert!(stray.exists());

    // 書き留めの名前に、aoto の書き留めではないものがあったら、消さずに断る (曲も変わらない)。
    let before = std::fs::read(&song).expect("read");
    for content in [
        "not a note",
        r#"{"format":"other","temporary":"x","device":1,"inode":1}"#,
    ] {
        std::fs::write(folder.dir.join(NOTE), content).expect("write");
        let error = save(&Disk, &song, &session(140.0)).expect_err("foreign");
        assert!(
            matches!(&error, FileError::Foreign { path, .. } if path.ends_with(NOTE)),
            "{error}"
        );
        assert_eq!(
            std::fs::read(folder.dir.join(NOTE)).expect("read"),
            content.as_bytes()
        );
        assert_eq!(std::fs::read(&song).expect("read"), before);
    }
}

// 別の保存先の書きかけと、名前が重ならない: 名前のうしろは「pid-番号」と決まっていて、右から読めば保存先が 1 つに決まる。
#[test]
fn temporary_names_of_different_targets_never_collide() {
    let name = |target: &str, attempt| {
        aoto_file::save::temporary_name(OsStr::new(target), attempt)
            .to_string_lossy()
            .into_owned()
    };
    let pid = std::process::id();
    assert_eq!(name("song.aoto", 0), format!(".song.aoto.aoto-tmp-{pid}-0"));
    // 前の形 (`.<名前>.<pid>.tmp`、`.<名前>.<pid>.<番号>.tmp`) では、`song.aoto` と `song.aoto.<pid>` の書きかけが同じ名前になりえた。
    let targets = [
        "song.aoto",
        &format!("song.aoto.{pid}"),
        "song.aoto.aoto-tmp-1-2",
        "song",
    ];
    let mut seen = std::collections::BTreeMap::new();
    for target in targets {
        for attempt in [0, 1, 12] {
            let temporary = name(target, attempt);
            let (rest, numbers) = temporary.rsplit_once(".aoto-tmp-").expect("the mark");
            assert_eq!(rest, format!(".{target}"), "右から読めば、保存先が決まる");
            assert_eq!(numbers, format!("{pid}-{attempt}"));
            assert_eq!(seen.insert(temporary.clone(), target), None, "{temporary}");
        }
    }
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

        // 書いている途中で空きがなくなる保存も、ふつうの保存も、読んで・変えて・書く編集も、種類つきで断られる。
        // どの曲も 1 バイトも変わらず、その名前にあったものにも触らない。
        let full = Faulty::new(Fault::Full { at: 1 });
        let edited = aoto_file::edit(&song, |session| -> Result<(), FileError> {
            session
                .dispatch(&Command::TempoSet { bpm: 130.0 })
                .expect("tempo");
            Ok(())
        });
        for refused in [
            save(&full, &song, &session(110.0)).map(drop),
            save(&Disk, &song, &session(120.0)).map(drop),
            edited,
        ] {
            let error = refused.expect_err(shape);
            assert!(
                matches!(&error, FileError::Foreign { path, .. } if path.ends_with(".song.aoto.lock")),
                "{shape}: {error}"
            );
            assert_eq!(now(), before, "{shape}: 断った保存が、曲を変えました");
        }
        assert!(full.log().is_empty(), "{shape}: 断る前に、何かを作りました");
        if shape == "中身のあるファイル" {
            let lock = folder.dir.join(".song.aoto.lock");
            assert_eq!(std::fs::read(lock).expect("read"), b"someone's notes");
        }
    }
}

/// 置き換え (rename) の直前に、`switch` を呼ぶファイルシステム。
struct SwitchedBeforeRename<F: Fn()> {
    switch: F,
}

impl<F: Fn()> Files for SwitchedBeforeRename<F> {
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
        (self.switch)();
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
    let before = files_in(&b);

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

    assert_eq!(
        files_in(&b),
        before,
        "付け替えた先のフォルダが変わりました: {saved:?}"
    );
    // 保存は、始めたときに開いたフォルダに対して最後まで進む: そこに、新しい中身の全部がある。
    saved.expect("save");
    assert_eq!(
        files_in(&a),
        [
            (".song.aoto.lock".to_owned(), Vec::new()),
            ("song.aoto".to_owned(), bytes(&new)),
        ]
        .into()
    );
}

// 独立レビュー (#89): 空いていると確かめた場所に、置き換えの直前にほかの誰かがファイルを作ると、黙って上書きしていた。
// ファイルがなかった場所には「なければ」置く。
#[test]
fn a_file_that_appears_just_before_the_rename_is_not_replaced() {
    let folder = Folder::new("appears");
    let song = folder.song();
    let theirs = bytes(&session(90.0));
    let files = SwitchedBeforeRename {
        switch: || std::fs::write(&song, &theirs).expect("another writer"),
    };
    let error = aoto_file::save_with(&files, LOCK_WAIT, &song, &session(110.0), Belief::Absent)
        .expect_err("it is there now");
    assert!(
        matches!(
            &error,
            FileError::Conflict { reason: Conflict::Exists, found, .. } if *found == Some(Identity::of(&theirs))
        ),
        "{error}"
    );
    assert_eq!(
        folder.files(),
        [
            (".song.aoto.lock".to_owned(), Vec::new()),
            ("song.aoto".to_owned(), theirs.clone()),
        ]
        .into()
    );
    // 断りには、そこにあった版の指紋が付く。それを確かめたうえでなら、置き換えられる。
    let message = error.to_string();
    assert!(
        message.contains(&Identity::of(&theirs).token()),
        "{message}"
    );
    aoto_file::save(&song, &session(110.0), Belief::Holds(Identity::of(&theirs)))
        .expect("on purpose");
}
