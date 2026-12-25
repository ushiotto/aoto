//! 開けるファイルの数が少なくても (`ulimit -n`)、片付け・戻す・写す・掃除が、ものの数によらず終わること。
//! 足りなくなったら失敗と言い、「音声ファイルがない」とは言わないこと。
//!
//! 上限はプロセスのものなので、ほかのテストと分けて、1 つのテストで順に確かめる。

#![cfg(test)]

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aoto_core::asset_file_name;
use aoto_file::assets::{self, Task};
use aoto_file::removal::Permit;
use aoto_file::{
    AssetCheck, AssetFolder, Dir, Disk, FileError, Files, Held, Identify, Identity, Progress,
    References, Replace, Unused, LOCK_WAIT,
};
use rustix::process::{getrlimit, setrlimit, Resource, Rlimit};

/// 開けるファイルの数。数百のものを扱うには、とても足りない。
const LIMIT: u64 = 48;

/// ものの数。
const MANY: u32 = 300;

/// 隔離のフォルダの数。
const BATCHES: u32 = 100;

/// 時計を進められて、読んだ回数を数え、`dead` なら、名前の付け替えも消すのも失敗するファイルシステム。
#[derive(Clone, Default)]
struct Later {
    days: u64,
    dead: bool,
    reads: Arc<AtomicUsize>,
    /// この回数を読んだら、`progress` をやめさせる。
    cancel_at: Option<(usize, Arc<Progress>)>,
}

impl Files for Later {
    fn now(&self) -> SystemTime {
        SystemTime::now() + Duration::from_secs(self.days * 86_400)
    }
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        let reads = self.reads.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some((at, progress)) = &self.cancel_at {
            if reads == *at {
                progress.cancel();
            }
        }
        Disk.read(file, buffer)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        Disk.write(file, bytes)
    }
    fn sync(&self, _: &File) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        if self.dead {
            return Err(std::io::Error::other("the process is gone"));
        }
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, _: &Dir) -> std::io::Result<()> {
        Ok(())
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        if self.dead {
            return Err(std::io::Error::other("the process is gone"));
        }
        Disk.unlink(dir, name, permit)
    }
}

/// 作業フォルダ。
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 番号ごとに違う中身 (音声としては読まない)。
fn bytes(number: u32) -> Vec<u8> {
    format!("content {number:08}").into_bytes()
}

/// `numbers` の中身を、中身の名前で置く。
fn put(folder: &Path, numbers: std::ops::Range<u32>) -> BTreeSet<Identity> {
    std::fs::create_dir_all(folder).expect("dir");
    let mut contents = BTreeSet::new();
    for number in numbers {
        let content = Identity::of(&bytes(number));
        std::fs::write(folder.join(asset_file_name(&content)), bytes(number)).expect("write");
        contents.insert(content);
    }
    contents
}

fn task<F>(files: F, progress: &Progress) -> Task<'_, F> {
    Task {
        files,
        wait: LOCK_WAIT,
        progress,
    }
}

fn purge(files: &Later, folder: &Path, progress: &Progress) -> Result<Unused, FileError> {
    let folder = AssetFolder::at(folder)?;
    let none = BTreeSet::new();
    let survey = assets::prepare_survey(task(files.clone(), progress), &folder, &none, true)?;
    survey.purge(&folder, &mut Held::default(), || {
        Ok::<_, FileError>(References::default())
    })
}

/// `dir` の中の音声ファイルの数。
fn wavs(dir: &Path) -> usize {
    let names = std::fs::read_dir(dir).expect("list").flatten();
    names
        .filter(|entry| entry.path().extension() == Some(OsStr::new("wav")))
        .count()
}

#[test]
fn few_descriptors_are_enough_for_any_number_of_files_and_running_out_is_an_error() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let limit = getrlimit(Resource::Nofile);
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: Some(LIMIT),
            maximum: limit.maximum,
        },
    )
    .expect("a low limit");
    let root = std::env::temp_dir().join(format!(
        "aoto-descriptors-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let scratch = Scratch(root);
    let now = Later::default();
    let progress = Progress::default;

    // 隔離のフォルダ BATCHES 個に 1 つずつ、もう 1 つに MANY 個。
    let folder = scratch.0.join("a.assets");
    for number in 0..BATCHES {
        put(&folder, number..number + 1);
        purge(&now, &folder, &progress()).expect("purge");
    }
    put(&folder, BATCHES..BATCHES + MANY);
    purge(&now, &folder, &progress()).expect("purge");
    assert_eq!(wavs(&folder), 0);

    // 戻す。
    let assets_folder = AssetFolder::at(&folder).expect("folder");
    let restored = assets::prepare_restore(
        task(now.clone(), &progress()),
        &assets_folder,
        Held::default(),
        None,
    )
    .and_then(|found| found.commit(&assets_folder))
    .expect("restore");
    let all = (BATCHES + MANY) as usize;
    assert_eq!((restored.0.len(), restored.1.len()), (all, 0));

    // もう 1 度隔離して、隔離の中にしかないものを写す。
    for number in 0..BATCHES {
        let content = asset_file_name(&Identity::of(&bytes(number)));
        let aside = scratch.0.join("aside");
        std::fs::create_dir_all(&aside).expect("dir");
        std::fs::rename(folder.join(&content), aside.join(&content)).expect("rename");
    }
    purge(&now, &folder, &progress()).expect("purge");
    for number in 0..BATCHES {
        put(&folder, number..number + 1);
        purge(&now, &folder, &progress()).expect("purge");
    }
    let contents: BTreeSet<Identity> = (0..BATCHES + MANY)
        .map(|number| Identity::of(&bytes(number)))
        .collect();
    let to = AssetFolder::at(&scratch.0.join("b.assets")).expect("folder");
    let bring = |files: Later| {
        let progress = progress();
        assets::prepare_bring(
            task(files, &progress),
            &assets_folder,
            &to,
            Held::default(),
            &contents,
        )
    };

    // 書き終えたところで落ちた写しが、書きかけを何百も残す。次の書き手が、すべて片付ける。
    let dead = Later {
        dead: true,
        ..Later::default()
    };
    drop(bring(dead).expect("prepare"));
    let left = std::fs::read_dir(to.path()).expect("list").count();
    assert!(left > all, "{left}");
    let brought = bring(now.clone()).and_then(|ready| ready.commit(&to));
    assert_eq!(brought.expect("bring"), []);
    assert_eq!(wavs(&to.path()), all);
    let names = std::fs::read_dir(to.path()).expect("list").flatten();
    let loose = names.filter(|entry| entry.file_name().to_string_lossy().contains("aoto-tmp"));
    assert_eq!(loose.count(), 0, "書きかけが残りました");

    // 足りなくなったら、失敗と言う。「ない」とも「写せないので置いていく」とも言わない。
    let mut hoard = Vec::new();
    while let Ok(file) = File::open(scratch.0.join("a.assets")) {
        hoard.push(file);
    }
    for spare in 0..12 {
        let verified = to.verify(&Disk, &contents, &progress());
        if let Ok(states) = &verified {
            let ok = states.values().all(|state| *state == AssetCheck::Ok);
            assert!(ok, "{spare}: {states:?}");
        }
        let elsewhere = AssetFolder::at(&scratch.0.join(format!("c{spare}.assets")));
        if let Ok(elsewhere) = elsewhere {
            let progress = progress();
            let ready = assets::prepare_bring(
                task(now.clone(), &progress),
                &assets_folder,
                &elsewhere,
                Held::default(),
                &contents,
            );
            if let Ok(ready) = ready {
                let left = ready.commit(&elsewhere);
                assert!(left.as_ref().is_ok_and(Vec::is_empty), "{spare}: {left:?}");
            }
        }
        hoard.pop();
    }
    drop(hoard);

    // 期限の来た隔離を消す。途中でやめれば、そこで止まり、何も消えない。
    let cancelled = Arc::new(progress());
    let later = Later {
        days: 40,
        cancel_at: Some((20, Arc::clone(&cancelled))),
        ..Later::default()
    };
    purge(&later, &folder, &cancelled).expect_err("cancelled");
    let reads = later.reads.load(Ordering::SeqCst);
    assert!(reads <= 21, "やめたあとも、{reads} 回まで読みました");
    let later = Later {
        days: 40,
        ..Later::default()
    };
    let done = purge(&later, &folder, &progress()).expect("purge");
    assert_eq!(done.removed.len(), all);
    assert_eq!(done.quarantine, []);
}
