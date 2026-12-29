//! 音の書き出し ([`Export`]) が、どこで失敗しても・止まっても、前のファイルを壊さず、何も残さないこと。

use std::cell::Cell;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::Path;
use std::sync::Arc;

use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Export, ExportError, Files, Progress, Replace};
use proptest::prelude::*;

use super::faults::{Fault, Faulty, Folder};

const OLD: &[u8] = b"the audio that was here before";

/// 書き出しと同じ書き方をする: 頭を書き、続きを書き、頭に戻って直す。
fn write(files: impl Files, folder: &Folder, body: &[u8], step: usize) -> Result<(), ExportError> {
    let path = folder.dir.join("out.wav");
    let io = |error| ExportError::from(aoto_file::FileError::io_at(&path)(error));
    let mut own = Export::begin(files, &path, None, body.len() as u64 + 4)?;
    own.write_all(b"????").map_err(io)?;
    for part in body.chunks(step) {
        own.write_all(part).map_err(io)?;
    }
    own.seek(SeekFrom::Start(0)).map_err(io)?;
    own.write_all(b"head").map_err(io)?;
    own.finish()
}

fn whole(body: &[u8]) -> Vec<u8> {
    [b"head", body].concat()
}

/// `folder` にあるのが `out.wav` だけ (か、何もない) なら、その中身。
fn only_output(folder: &Folder) -> Option<Vec<u8>> {
    let mut files = folder.files();
    let out = files.remove("out.wav");
    assert!(files.is_empty(), "残っています: {:?}", files.keys());
    out
}

#[test]
fn an_export_leaves_only_its_file_and_keeps_the_permissions() {
    let folder = Folder::new("export-new");
    write(Disk, &folder, b"sound", 2).expect("new");
    assert_eq!(only_output(&folder), Some(whole(b"sound")));

    let path = folder.dir.join("out.wav");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).expect("mode");
    write(Disk, &folder, b"another", 3).expect("replace");
    assert_eq!(only_output(&folder), Some(whole(b"another")));
    assert_eq!(
        std::fs::metadata(&path).expect("there").mode() & 0o777,
        0o640
    );

    // リンクは残り、その先が替わる。
    let link = folder.dir.join("link.wav");
    std::os::unix::fs::symlink(&path, &link).expect("link");
    let mut own = Export::begin(Disk, &link, None, 0).expect("begin");
    own.write_all(b"through").expect("write");
    own.finish().expect("finish");
    assert!(link.is_symlink());
    assert_eq!(std::fs::read(&path).expect("read"), b"through");
}

/// すべての操作の、前とあとで失敗させる。いっぱいになるディスクも。
#[test]
fn a_failure_at_any_step_leaves_no_trace_and_the_old_file() {
    for is_there in [false, true] {
        let run = |fault| {
            let folder = Folder::new("export-fault");
            if is_there {
                std::fs::write(folder.dir.join("out.wav"), OLD).expect("old");
            }
            let files = Faulty::new(fault);
            let result = write(&files, &folder, b"0123456789", 3);
            (folder, result, files.log().len())
        };
        let (_, fine, steps) = run(Fault::None);
        fine.expect("no fault");
        for at in 0..steps {
            let faults = [
                Fault::Fail { at, after: false },
                Fault::Fail { at, after: true },
                Fault::Full { at },
                Fault::Crash { at, after: false },
                Fault::Crash { at, after: true },
            ];
            for fault in faults {
                let (folder, result, _) = run(fault);
                let new = whole(b"0123456789");
                if matches!(fault, Fault::Crash { .. }) {
                    // 落ちた。もとの名前にあるのは、前のものか、新しいものの全部。
                    let now = folder.files().remove("out.wav");
                    let old = is_there.then(|| OLD.to_vec());
                    assert!(now == old || now.as_ref() == Some(&new), "{fault:?}");
                    // 次の書き出しが、書き留めのある残りを片付ける。
                    write(Disk, &folder, b"next", 2).expect("next");
                    let mut left = folder.files();
                    assert_eq!(left.remove("out.wav"), Some(whole(b"next")));
                    // 作った直後、書き留める前に落ちた書きかけは、誰のものか言えないので残る。中身はない。
                    assert!(left.values().all(Vec::is_empty), "{fault:?} {left:?}");
                    continue;
                }
                let now = folder.files().remove("out.wav");
                match result {
                    Ok(()) => assert_eq!(now, Some(new), "{fault:?}"),
                    Err(ExportError::NotDurable { .. }) => {
                        assert_eq!(now, Some(new), "{fault:?}");
                    }
                    Err(_) => assert_eq!(now, is_there.then(|| OLD.to_vec()), "{fault:?}"),
                }
                // 作れたのに「作れない」と言われたものと、消せないと言われたものだけは、残りうる。
                let left: Vec<_> = folder.names();
                let is_lie = matches!(fault, Fault::Fail { .. });
                assert!(
                    is_lie || left.iter().all(|name| name == "out.wav"),
                    "{fault:?} {left:?}"
                );
            }
        }
    }
}

/// 決めたバイト数でいっぱいになるディスク。
struct Small {
    left: Cell<usize>,
    free: u64,
}

impl Files for Small {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        let fits = bytes.len().min(self.left.get());
        self.left.set(self.left.get() - fits);
        Disk.write(file, &bytes[..fits])?;
        if fits < bytes.len() {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        Ok(())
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
    fn free(&self, _: &Dir) -> std::io::Result<u64> {
        Ok(self.free)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// ディスクがどのバイトでいっぱいになっても、途中のどこで手放しても、前のファイルだけが、そのまま残る。
    #[test]
    fn a_disk_full_at_any_byte_and_an_export_dropped_anywhere_change_nothing(
        room in 0usize..900,
        step in 1usize..90,
        is_there in any::<bool>(),
    ) {
        let folder = Folder::new("export-full");
        let old = is_there.then(|| OLD.to_vec());
        if let Some(old) = &old {
            std::fs::write(folder.dir.join("out.wav"), old).expect("old");
        }
        let body = vec![7; 1_000];
        let small = Small { left: Cell::new(room), free: u64::MAX };
        prop_assert!(write(small, &folder, &body, step).is_err());
        prop_assert_eq!(&only_output(&folder), &old);

        let mut own = Export::begin(Disk, &folder.dir.join("out.wav"), None, 0).expect("begin");
        own.write_all(&body[..room]).expect("write");
        drop(own);
        prop_assert_eq!(&only_output(&folder), &old);
    }
}

#[test]
fn too_little_space_is_refused_with_both_numbers_before_anything_is_made() {
    let folder = Folder::new("export-room");
    let small = |free| Small {
        left: Cell::new(usize::MAX),
        free,
    };
    let error = write(small(13), &folder, b"0123456789", 3).expect_err("14 bytes");
    assert!(matches!(
        error,
        ExportError::NoRoom {
            needed: 14,
            free: 13,
            ..
        }
    ));
    assert_eq!(only_output(&folder), None);
    write(small(14), &folder, b"0123456789", 3).expect("fits");
}

/// 書いているあいだに、ほかの誰かが同じ場所を書いた・消した・作った。
#[test]
fn a_file_changed_meanwhile_is_left_alone() {
    let folder = Folder::new("export-changed");
    let path = folder.dir.join("out.wav");
    let begin = || Export::begin(Disk, &path, None, 0).expect("begin");

    let own = begin();
    std::fs::write(&path, b"made meanwhile").expect("write");
    assert!(matches!(own.finish(), Err(ExportError::Changed { .. })));
    assert_eq!(
        only_output(&folder).as_deref(),
        Some(&b"made meanwhile"[..])
    );

    let own = begin();
    std::fs::write(&path, b"written meanwhile").expect("write");
    assert!(matches!(own.finish(), Err(ExportError::Changed { .. })));
    assert_eq!(
        only_output(&folder).as_deref(),
        Some(&b"written meanwhile"[..])
    );

    // 権限を変えただけ (状態の変更時刻だけが動く) なら、置き換える。
    let own = begin();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("mode");
    own.finish().expect("only the mode changed");

    let own = begin();
    std::fs::remove_file(&path).expect("remove");
    assert!(matches!(own.finish(), Err(ExportError::Changed { .. })));
    assert_eq!(only_output(&folder), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// どこでやめても、書き終わったあとでやめても、前のファイルだけが残る。置いたあとは、やめられない。
    /// 進み具合は、合計を超えず、終わりには合計になる。
    #[test]
    fn a_cancel_at_any_write_leaves_the_old_file(stop in 0usize..12, is_there in any::<bool>()) {
        let folder = Folder::new("export-cancel");
        let path = folder.dir.join("out.wav");
        let old = is_there.then(|| OLD.to_vec());
        if let Some(old) = &old {
            std::fs::write(&path, old).expect("old");
        }
        let progress = Arc::new(Progress::default());
        let export = Export::begin(Disk, &path, None, 80).expect("begin");
        let mut export = export.watched_by(Arc::clone(&progress), 80, 0);
        for at in 0..8 {
            prop_assert_eq!(progress.bytes(), (at * 10, Some(80)));
            if at == stop as u64 {
                prop_assert!(progress.cancel());
                prop_assert!(export.write_all(&[7; 10]).is_err());
                break;
            }
            export.write_all(&[7; 10]).expect("write");
        }
        if stop >= 8 {
            export.seek(SeekFrom::Start(0)).expect("seek");
            export.write_all(&[7; 10]).expect("the head again");
            prop_assert_eq!(progress.bytes(), (80, Some(80)));
        }
        if stop == 8 {
            prop_assert!(progress.cancel());
        }
        let done = export.finish();
        if stop <= 8 {
            prop_assert!(matches!(done, Err(ExportError::Cancelled)));
            prop_assert_eq!(only_output(&folder), old);
        } else {
            prop_assert!(done.is_ok());
            prop_assert!(!progress.cancel(), "置いたあとで、やめたと言った");
            prop_assert_eq!(only_output(&folder), Some(vec![7; 80]));
        }
    }
}

#[test]
fn two_exports_to_one_place_do_not_mix() {
    let folder = Folder::new("export-two");
    let path = folder.dir.join("out.wav");
    let mut first = Export::begin(Disk, &path, None, 0).expect("first");
    first.write_all(b"first").expect("write");
    let second = Export::begin(Disk, &path, None, 0).map(drop);
    assert!(matches!(second, Err(ExportError::Busy { .. })));
    first.finish().expect("the first is untouched");
    assert_eq!(only_output(&folder).as_deref(), Some(&b"first"[..]));
    drop(Export::begin(Disk, &path, None, 0).expect("free again"));

    // 同時に何度始めても、書くのは 1 つずつで、残りものはない。
    std::thread::scope(|scope| {
        for own in 0..4u8 {
            let path = &path;
            scope.spawn(move || {
                for _ in 0..400 {
                    match Export::begin(Disk, path, None, 0) {
                        Ok(mut export) => {
                            export.write_all(&[own; 64]).expect("write");
                            export.finish().expect("nobody else writes it");
                        }
                        Err(ExportError::Busy { .. }) => std::thread::yield_now(),
                        Err(error) => panic!("{error}"),
                    }
                }
            });
        }
    });
    let out = only_output(&folder).expect("written");
    assert_eq!(out.len(), 64);
    assert!(out.iter().all(|byte| *byte == out[0]), "混ざっています");
}

/// 書き留めを作る直前か直後に、ほかの書き手が、始めてから書き終えるまでを済ませるディスク。
struct Overtaken<'a> {
    path: &'a Path,
    is_after: bool,
    is_done: Cell<bool>,
}

impl Files for Overtaken<'_> {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        let other = || {
            let mut other = Export::begin(Disk, self.path, None, 0).expect("the other begins");
            other.write_all(b"the other").expect("write");
            other.finish().expect("the other finishes");
        };
        if self.is_done.replace(true) {
            return Disk.create(dir, name, mode);
        }
        if !self.is_after {
            other();
        }
        let own = Disk.create(dir, name, mode);
        if self.is_after {
            other();
        }
        own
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

/// 排他を取るまでに書き終えた書き手は、「書いているあいだに変えた誰か」ではない。
#[test]
fn an_export_that_ends_before_the_lock_is_taken_is_just_the_old_file() {
    for is_after in [false, true] {
        for is_there in [false, true] {
            let folder = Folder::new("export-overtaken");
            let path = folder.dir.join("out.wav");
            if is_there {
                std::fs::write(&path, OLD).expect("old");
            }
            let files = Overtaken {
                path: &path,
                is_after,
                is_done: Cell::new(false),
            };
            write(&files, &folder, b"mine", 2).expect("the other was done before");
            assert!(files.is_done.get());
            assert_eq!(only_output(&folder), Some(whole(b"mine")));
        }
    }
}

#[test]
fn places_that_are_not_for_audio_are_refused() {
    let folder = Folder::new("export-places");
    let song = folder.song();
    std::fs::write(&song, OLD).expect("song");
    let linked = folder.dir.join("linked.wav");
    std::fs::hard_link(&song, &linked).expect("link");
    let refused = |path: &Path| {
        Export::begin(Disk, path, Some(&song), 0)
            .map(drop)
            .expect_err("refused")
    };
    for path in [&song, &linked] {
        assert!(matches!(refused(path), ExportError::OverProject { .. }));
    }
    let assets = folder.dir.join("song.aoto.assets");
    std::fs::create_dir(&assets).expect("assets");
    refused(&assets.join("out.wav"));
    refused(&assets);
    refused(&folder.dir.join("nowhere").join("out.wav"));
    refused(&folder.dir);

    let locked = folder.dir.join("read-only.wav");
    std::fs::write(&locked, OLD).expect("write");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o444)).expect("mode");
    refused(&locked);

    // 書き留めの名前にある、aoto のものではないファイルには触らない。
    let note = folder.dir.join(".out.wav.export.aoto-note");
    std::fs::write(&note, b"mine").expect("write");
    refused(&folder.dir.join("out.wav"));
    assert_eq!(std::fs::read(&note).expect("read"), b"mine");
    assert_eq!(std::fs::read(&song).expect("read"), OLD);
    assert_eq!(folder.names().len(), 4);
}
