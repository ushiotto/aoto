//! 新しいフォルダへの書き出し ([`Bundle`]) が、どこで失敗しても・止まっても、全部か、何も残さないかのどちらかであること。

use std::collections::BTreeMap;
use std::io::{Seek as _, SeekFrom, Write as _};
use std::path::Path;
use std::sync::Arc;

use aoto_file::{Bundle, Disk, ExportError, FileError, Files, Progress};

use super::faults::{files_in, Fault, Faulty, Folder};

fn names() -> Vec<String> {
    ["00 Master.wav", "01 Kick.wav", "02 Bass.wav"]
        .map(str::to_owned)
        .to_vec()
}

/// 3 つのファイルを、少しずつ、交互に書き、頭に戻って直す。
fn write(files: impl Files, folder: &Folder) -> Result<(), ExportError> {
    let path = folder.dir.join("stems");
    let io = |error| ExportError::from(FileError::io_at(&path)(error));
    let mut own = Bundle::begin(files, &path, &names(), 12)?;
    let mut parts = own.parts();
    for body in [&b"????"[..], b"some", b"more"] {
        for part in &mut parts {
            part.write_all(body).map_err(io)?;
        }
    }
    for part in &mut parts {
        part.seek(SeekFrom::Start(0)).map_err(io)?;
        part.write_all(b"head").map_err(io)?;
    }
    drop(parts);
    own.finish()
}

fn whole() -> BTreeMap<String, Vec<u8>> {
    names()
        .into_iter()
        .map(|name| (name, b"headsomemore".to_vec()))
        .collect()
}

/// フォルダの中の、隠れたものも含むすべての名前。
fn entries(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).expect("list").flatten();
    let mut names: Vec<_> = entries
        .map(|own| own.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `stems` に全部そろっているなら真、何もないなら偽。ほかのものが残っていれば落ちる。
fn is_placed(folder: &Folder) -> bool {
    match entries(&folder.dir).as_slice() {
        [] => false,
        [own] if own == "stems" => {
            assert_eq!(files_in(&folder.dir.join("stems")), whole());
            true
        }
        left => panic!("残っています: {left:?}"),
    }
}

#[test]
fn all_files_appear_together_in_a_new_folder() {
    let folder = Folder::new("bundle-new");
    write(Disk, &folder).expect("new");
    assert!(is_placed(&folder));
    // もうあるところには、書かない。
    assert!(matches!(
        write(Disk, &folder),
        Err(ExportError::Exists { .. })
    ));
    assert!(is_placed(&folder));
}

/// 空のフォルダにも、ファイルにも、行き先のないリンクにも、書かない。
#[test]
fn whatever_is_there_is_left_alone() {
    let folder = Folder::new("bundle-there");
    let path = folder.dir.join("stems");
    // 何分も鳴らしたあとではなく、書き始める前に断る。
    let begin = || Bundle::begin(Disk, &path, &names(), 12).map(drop);
    std::fs::create_dir(&path).expect("a folder");
    assert!(matches!(begin(), Err(ExportError::Exists { .. })));
    std::fs::remove_dir(&path).expect("still empty");
    std::fs::write(&path, b"a file").expect("a file");
    assert!(matches!(begin(), Err(ExportError::Exists { .. })));
    assert_eq!(
        folder.files().remove("stems").as_deref(),
        Some(&b"a file"[..])
    );
    assert_eq!(entries(&folder.dir), ["stems"]);
}

/// すべての操作の、前とあとで失敗させる・止める・いっぱいにする。失敗なら跡がなく、止まったあとも、次の書き出しが跡を片付ける。
#[test]
fn a_failure_at_any_step_leaves_all_or_nothing() {
    let run = |fault| {
        let folder = Folder::new("bundle-fault");
        let files = Faulty::new(fault);
        let result = write(&files, &folder);
        (folder, result, files.log())
    };
    let (_, fine, log) = run(Fault::None);
    fine.expect("no fault");
    let mut unnoted = 0;
    for (at, op) in log.iter().enumerate() {
        for fault in [
            Fault::Fail { at, after: false },
            Fault::Fail { at, after: true },
            Fault::Full { at },
        ] {
            let (folder, result, _) = run(fault);
            // 作ったのに「作れなかった」と言う (操作のあとの失敗) と、自分のものだと分からない。
            let left = entries(&folder.dir);
            let is_lie = matches!(fault, Fault::Fail { after: true, .. })
                && matches!(op, super::faults::Op::Make | super::faults::Op::Create);
            if is_lie {
                assert!(!left.contains(&"stems".to_owned()), "{fault:?} {left:?}");
            } else {
                let placed = is_placed(&folder);
                let is_there = matches!(result, Ok(()) | Err(ExportError::NotDurable { .. }));
                assert_eq!(placed, is_there, "{fault:?} {result:?}");
            }
        }
        for after in [false, true] {
            let (folder, _, _) = run(Fault::Crash { at, after });
            let path = folder.dir.join("stems");
            if path.exists() {
                assert_eq!(files_in(&path), whole(), "{at} {after}");
                std::fs::remove_dir_all(&path).expect("make room");
            }
            write(Disk, &folder).expect("the next export");
            let mut left = entries(&folder.dir);
            left.retain(|name| name != "stems");
            // フォルダを作ってから書き留めるまでに止まったときだけ、空のフォルダが残る。
            assert!(left.len() <= 1, "{at} {after}: {left:?}");
            for name in left {
                assert!(
                    files_in(&folder.dir.join(&name)).is_empty(),
                    "{at} {after}: {name}"
                );
                unnoted += 1;
            }
        }
    }
    assert!(unnoted <= 3, "{unnoted}");
}

/// 書いているあいだに、誰かが隠しフォルダに置いたものは、消さない。止まったあとの片付けでも。
#[test]
fn a_file_of_someone_else_in_the_folder_is_kept() {
    for crash in [false, true] {
        let folder = Folder::new("bundle-foreign");
        let path = folder.dir.join("stems");
        let own = Bundle::begin(Disk, &path, &names(), 0).expect("begin");
        let hidden = entries(&folder.dir);
        let hidden = hidden
            .iter()
            .find(|name| name.contains("aoto-tmp"))
            .expect("a draft");
        std::fs::write(folder.dir.join(hidden).join("theirs.txt"), b"keep").expect("write");
        if crash {
            // 排他だけを手放し、片付けずに終わる (止まったのと同じ)。
            let note = entries(&folder.dir)
                .into_iter()
                .find(|name| name.contains("note"));
            let note = folder.dir.join(note.expect("a note"));
            let text = std::fs::read(&note).expect("read");
            let spare = folder.dir.join("spare");
            std::fs::rename(folder.dir.join(hidden), &spare).expect("out of the way");
            drop(own);
            std::fs::rename(&spare, folder.dir.join(hidden)).expect("back");
            std::fs::write(&note, text).expect("the note again");
            write(Disk, &folder).expect("the next export");
        } else {
            drop(own);
        }
        let kept: Vec<_> = entries(&folder.dir)
            .into_iter()
            .filter(|name| name != "stems")
            .collect();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert!(!kept[0].starts_with('.'), "見える名前: {kept:?}");
        let files = files_in(&folder.dir.join(&kept[0]));
        assert_eq!(files.into_keys().collect::<Vec<_>>(), ["theirs.txt"]);
    }
}

/// やめたら、何も残らない。進み具合は、全部のファイルを合わせたもの。
#[test]
fn a_cancel_leaves_nothing_and_progress_counts_every_file() {
    let folder = Folder::new("bundle-cancel");
    let path = folder.dir.join("stems");
    for stop in 0..2 {
        let progress = Arc::new(Progress::default());
        let own = Bundle::begin(Disk, &path, &names(), 10).expect("begin");
        let mut own = own.watched_by(Arc::clone(&progress), 5);
        let mut parts = own.parts();
        for part in &mut parts {
            part.write_all(&[7; 10]).expect("write");
        }
        assert_eq!(progress.bytes(), (30, Some(35)));
        assert!(progress.cancel());
        if stop == 0 {
            assert!(parts[1].write_all(&[7]).is_err());
        }
        drop(parts);
        assert!(matches!(own.finish(), Err(ExportError::Cancelled)));
        assert!(!is_placed(&folder));
    }
}

/// 書いているあいだに誰かが同じ名前を作ったら、置かずに断る。同時に書き出す 2 つめも断る。
#[test]
fn a_folder_made_meanwhile_is_not_replaced() {
    let folder = Folder::new("bundle-meanwhile");
    let path = folder.dir.join("stems");
    let own = Bundle::begin(Disk, &path, &names(), 0).expect("begin");
    let second = Bundle::begin(Disk, &path, &names(), 0).map(drop);
    assert!(matches!(second, Err(ExportError::Busy { .. })));
    std::fs::create_dir(&path).expect("theirs");
    assert!(matches!(own.finish(), Err(ExportError::Exists { .. })));
    assert_eq!(entries(&folder.dir), ["stems"]);
    assert_eq!(entries(&path), [""; 0]);
}
