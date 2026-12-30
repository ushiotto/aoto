//! 取り出されるのを待つ知らせが、いくつたまっても、開くフォルダと見る回数は増えない。

use std::ffi::OsStr;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_core::{Command, Session};
use aoto_file::removal::Permit;
use aoto_file::{Dir, Disk, Files, Replace};
use aoto_ipc::{AssetStatus, Expected, Request, View};

use crate::{App, Withheld};

#[derive(Clone, Default)]
struct Counted(Arc<AtomicUsize>);

impl Files for Counted {
    fn length_of(&self, dir: &Dir, name: &OsStr) -> std::io::Result<Option<(bool, u64)>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Disk.length_of(dir, name)
    }
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        Disk.write(file, bytes)
    }
    fn sync(&self, _: &File) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, _: &Dir) -> std::io::Result<()> {
        Ok(())
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

struct Desk {
    app: App,
    files: Counted,
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Desk {
    /// 音を 3 つ使う、保存したプロジェクト。
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-later-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let files = Counted::default();
        let recovery = dir.join("recovery");
        let app = App::with_recovery_on(Session::demo(), &recovery, files.clone(), |_| {});
        let mut own = Self { app, files, dir };
        own.save("one.aoto");
        for seed in 1..=3 {
            own.import(seed);
        }
        own.save("one.aoto");
        own.files.0.store(0, Ordering::SeqCst);
        own
    }

    fn save(&mut self, name: &str) {
        let save = Request::Save {
            path: Some(self.dir.join(name)),
            overwrite: None,
            expected: Expected::NOTHING,
        };
        self.app.execute(&save).expect("saved");
    }

    fn import(&mut self, seed: u8) {
        let path = self.dir.join(format!("{seed}.wav"));
        let mut wav = b"RIFF\x88\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x64\0\0\0".to_vec();
        wav.resize(wav.len() + 100, seed);
        std::fs::write(&path, wav).expect("a sound");
        let import = Request::AssetImport {
            path,
            into: None,
            seen: None,
            expected: Expected::NOTHING,
        };
        self.app.execute(&import).expect("imported");
    }

    /// つまみが 1 度動いた。
    fn turn(&mut self, bpm: f64) -> Withheld<View> {
        let turn = Request::dispatch(Command::TempoSet { bpm });
        self.app.execute_as_news(&turn).expect("turned")
    }

    fn looks(&self) -> usize {
        self.files.0.swap(0, Ordering::SeqCst)
    }
}

/// 違うフォルダを、いくつ開いたままにしているか。
fn open_folders(waiting: &[Withheld<View>]) -> usize {
    let mut looks: Vec<_> = waiting
        .iter()
        .filter_map(|own| Some(Arc::as_ptr(own.later()?.look.as_ref()?)))
        .collect();
    looks.sort_unstable();
    looks.dedup();
    looks.len()
}

fn missing(view: &View) -> usize {
    let states = view.assets.iter();
    states
        .filter(|own| own.state == AssetStatus::Missing)
        .count()
}

#[test]
fn many_turns_waiting_to_be_told_share_one_open_folder_and_one_look() {
    let mut desk = Desk::new("many");
    let waiting: Vec<_> = (0..200)
        .map(|turn| desk.turn(60.0 + f64::from(turn) / 2.0))
        .collect();
    assert_eq!((open_folders(&waiting), desk.looks()), (1, 0));
    for (turn, news) in (0..200).zip(waiting) {
        let view = news.as_news();
        assert!((view.project.tempo - (60.0 + f64::from(turn) / 2.0)).abs() < 1e-9);
        assert_eq!((view.assets.len(), missing(&view)), (3, 0));
    }
    assert_eq!(desk.looks(), 3, "one look at each sound, for all of them");
}

/// 見はじめたあとの知らせは、見直す。見えたものが、知らせより古いことはない。
#[test]
fn what_happens_after_the_look_is_looked_at_again() {
    let mut desk = Desk::new("again");
    let (one, two) = (desk.turn(100.0), desk.turn(101.0));
    assert_eq!(missing(&one.as_news()), 0);
    let folder = desk.dir.join("one.aoto.assets");
    let mut stored = std::fs::read_dir(&folder).expect("the folder");
    let wav = stored.find_map(|file| {
        let path = file.expect("a file").path();
        (path.extension() == Some(OsStr::new("wav"))).then_some(path)
    });
    std::fs::remove_file(wav.expect("a sound")).expect("gone");
    // `two` は、まだ取り出していない。それでも、消えたあとの `three` は、それと分け合わない。
    let three = desk.turn(102.0);
    assert_eq!(missing(&two.as_news()), 0, "seen together with the first");
    assert_eq!(missing(&three.as_news()), 1);
}

/// 音が増えたか、別のところに保存したあとの知らせは、前のものと分け合わない。
#[test]
fn news_of_other_sounds_or_of_another_place_has_a_look_of_its_own() {
    let mut desk = Desk::new("other");
    let mut waiting = vec![desk.turn(100.0)];
    desk.import(4);
    waiting.push(desk.turn(101.0));
    desk.save("two.aoto");
    waiting.push(desk.turn(102.0));
    assert_eq!(open_folders(&waiting), 3);
    let told = waiting.into_iter().map(Withheld::as_news);
    let told: Vec<_> = told
        .map(|view| (view.assets.len(), missing(&view), view.asset_folder))
        .collect();
    assert_eq!([told[0].0, told[1].0, told[2].0], [3, 4, 4]);
    assert!(told.iter().all(|own| own.1 == 0));
    assert!(told[1].2 != told[2].2, "each says where it looked");
}
