//! 途中で「落ちる」ディスク。
//!
//! ファイルは本物のフォルダに書くが、装置に届くのを待つところ (fsync) は、届いたと覚えるだけ。決めた操作の途中で、そのとき
//! あったものを写しておく: プロセスだけが落ちたときに残るもの (書いたものすべて) と、電源が切れたときに残るもの (届いたものだけ)。
//! 写しても、操作は最後まで続くので、1 度動かすだけで、どの操作の途中で落ちた写しも取れる。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::ops::Range;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};

use aoto_file::{Dir, Disk, Files};
use aoto_props::{Op, Over};

/// フォルダの名前とファイルの名前ごとの、中身。
pub type Contents = BTreeMap<(OsString, OsString), Vec<u8>>;

/// 落ちた瞬間。
#[derive(Debug, Clone)]
pub struct Crash {
    /// 何回めの操作の途中か ([`Mortal::arm`] から数える)。
    pub at: usize,
    /// そのときまでに答えていた、いちばん新しい状態。
    pub answered: usize,
    pub process: Contents,
    pub power: Contents,
}

#[derive(Debug, Default)]
struct Inside {
    folders: Vec<PathBuf>,
    operations: usize,
    armed: usize,
    dies_at: Range<usize>,
    fails_at: Option<usize>,
    answered: usize,
    crashes: Vec<Crash>,
    reached: Reached,
}

/// 装置に届いたもの: 中身と、名前。
///
/// ファイルは、作った順の番号で見分ける。i ノードの番号では見分けられない: Linux は、消えたファイルの番号を、すぐに次のファイルに
/// 使うので、まだ届いていない名前の指す、前のファイルの中身が、次のファイルのものに見える。
#[derive(Debug, Default)]
struct Reached {
    /// いま、その i ノードにあるファイルの番号。
    files: HashMap<u64, usize>,
    /// 番号ごとの中身。消えたファイルのものも残す: 名前が消えたことが届くまでは、電源が切れれば戻ってくる。
    bytes: Vec<Option<Vec<u8>>>,
    names: HashMap<OsString, BTreeMap<OsString, usize>>,
}

impl Reached {
    /// ファイルが、`inode` に作られた。同じ番号の、前のファイルとは別のもの。
    fn created(&mut self, inode: u64) -> usize {
        let file = self.bytes.len();
        self.bytes.push(None);
        self.files.insert(inode, file);
        file
    }

    /// いまあるのは、`inodes` のファイルだけ。ほかは消えた: その番号は、次に見るときには、別のファイルのもの。
    fn only(&mut self, inodes: &HashSet<u64>) {
        self.files.retain(|inode, _| inodes.contains(inode));
    }

    fn file(&mut self, inode: u64) -> usize {
        let known = self.files.get(&inode).copied();
        known.unwrap_or_else(|| self.created(inode))
    }

    /// `inode` にあるファイルの中身が届いた。
    fn contents(&mut self, inode: u64, bytes: Vec<u8>) {
        let file = self.file(inode);
        self.bytes[file] = Some(bytes);
    }

    /// `folder` の、いまの名前が届いた。
    fn names(&mut self, folder: OsString, names: BTreeMap<OsString, u64>) {
        let names = names.into_iter();
        let names = names.map(|(name, inode)| (name, self.file(inode)));
        let names = names.collect();
        self.names.insert(folder, names);
    }

    /// 電源が切れたときに残るもの。
    fn left(&self) -> Contents {
        let folders = self.names.iter();
        let files = folders.flat_map(|(folder, names)| {
            names.iter().map(move |(name, file)| {
                let bytes = self.bytes[*file].clone().unwrap_or_default();
                ((folder.clone(), name.clone()), bytes)
            })
        });
        files.collect()
    }
}

/// フォルダ `dir` の、ふつうのファイルの名前と i ノード。
fn listed(dir: &Path) -> BTreeMap<OsString, u64> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let files = entries.filter_map(|entry| {
        let found = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
        Some((entry.file_name(), found.ino()))
    });
    files.collect()
}

fn name_of(dir: &Path) -> OsString {
    dir.file_name().expect("a folder").to_owned()
}

impl Inside {
    /// 消えたファイルを、番号から外す。番号は、すぐに次のファイルのものになりうるので、消えたすぐあとに。
    fn forget_the_gone(&mut self) {
        let inodes = self
            .folders
            .iter()
            .flat_map(|dir| listed(dir).into_values());
        let inodes = inodes.collect();
        self.reached.only(&inodes);
    }

    /// 操作を 1 つ始める。返すのは、この途中で落ちるかと、失敗するか。
    fn operation(&mut self) -> (bool, bool) {
        self.forget_the_gone();
        self.operations += 1;
        let now = self.operations;
        (self.dies_at.contains(&now), self.fails_at == Some(now))
    }

    fn die(&mut self) {
        let crash = self.crash();
        self.crashes.push(crash);
    }

    fn crash(&self) -> Crash {
        let mut process = Contents::new();
        for dir in &self.folders {
            let folder = name_of(dir);
            for name in listed(dir).into_keys() {
                let bytes = std::fs::read(dir.join(&name)).expect("read");
                process.insert((folder.clone(), name), bytes);
            }
        }
        Crash {
            at: self.operations - self.armed,
            answered: self.answered,
            process,
            power: self.reached.left(),
        }
    }
}

/// テスト 1 つぶんのフォルダ。捨てると消える。
pub struct Folder(pub aoto_cases::Folder);

impl Folder {
    pub fn new() -> Self {
        let dir = aoto_cases::Folder::new("apart");
        Self(dir)
    }
}

#[expect(clippy::disallowed_types, reason = "テストの道具。App は持たない")]
type Shared = Arc<std::sync::Mutex<Inside>>;

#[derive(Clone, Default)]
pub struct Mortal(Shared);

impl Mortal {
    /// `folders` にあるものは、もう装置に届いている。
    pub fn new(folders: Vec<PathBuf>) -> Self {
        let mut inside = Inside::default();
        for dir in &folders {
            let names = listed(dir);
            for (name, inode) in &names {
                let bytes = std::fs::read(dir.join(name)).expect("read");
                inside.reached.contents(*inode, bytes);
            }
            inside.reached.names(name_of(dir), names);
        }
        inside.folders = folders;
        Self(Arc::new(inside.into()))
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// これから `dies` 回めのどれかの操作の途中で落ち、`fails` 回めの操作が失敗する。
    pub fn arm(&self, dies: Range<usize>, fails: Option<usize>) {
        let mut inside = self.inside();
        let from = inside.operations;
        inside.armed = from;
        inside.dies_at = from + dies.start..from + dies.end;
        inside.fails_at = fails.map(|own| from + own);
    }

    /// もう落ちず、失敗もしない。返すのは、`arm` のあとの操作の数と、落ちたところすべて。
    pub fn disarm(&self) -> (usize, Vec<Crash>) {
        let mut inside = self.inside();
        (inside.dies_at, inside.fails_at) = (0..0, None);
        let crashes = std::mem::take(&mut inside.crashes);
        (inside.operations - inside.armed, crashes)
    }

    /// 状態 `answered` までを答えた。
    pub fn answered(&self, answered: usize) {
        let mut inside = self.inside();
        inside.answered = inside.answered.max(answered);
    }

    /// いま落ちたとしたら。
    pub fn dies_now(&self) -> Crash {
        self.inside().crash()
    }
}

aoto_props::files!(Mortal);
impl Over for Mortal {
    fn around<T>(&self, _: Op, act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let mut inside = self.inside();
        let (dies, fails) = inside.operation();
        if dies {
            inside.die();
        }
        if fails {
            return Err(std::io::Error::other("the disk failed"));
        }
        let done = act();
        inside.forget_the_gone();
        done
    }

    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        let file = self.around(Op::Create, || Disk.create(dir, name, mode))?;
        self.inside().reached.created(file.metadata()?.ino());
        Ok(file)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        let mut inside = self.inside();
        let (dies, fails) = inside.operation();
        let (first, rest) = bytes.split_at(bytes.len() / 2);
        Disk.write(file, first)?;
        if dies {
            inside.die();
        }
        if fails {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        Disk.write(file, rest)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        self.around(Op::Sync, || Ok(()))?;
        let inode = file.metadata()?.ino();
        let mut inside = self.inside();
        let places = inside.folders.iter().flat_map(|dir| {
            let names = listed(dir).into_iter();
            names.map(|(name, inode)| (dir.join(name), inode))
        });
        let found = places.into_iter().find(|(_, own)| *own == inode);
        if let Some((path, _)) = found {
            let bytes = std::fs::read(path)?;
            inside.reached.contents(inode, bytes);
        }
        Ok(())
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        self.around(Op::SyncDir, || Ok(()))?;
        let names = listed(dir.path());
        self.inside().reached.names(name_of(dir.path()), names);
        Ok(())
    }
}

/// 置き換えられた曲の i ノードが、すぐに次の記録のものになっても、届いていない名前の下には、前の曲の中身が残る。
#[test]
fn a_file_that_gets_the_inode_of_one_that_is_gone_is_another_file() {
    let names = |own: &[(&str, u64)]| own.iter().map(|(name, at)| (name.into(), *at)).collect();
    let mut reached = Reached::default();
    reached.contents(7, b"the old song".to_vec());
    reached.names("songs".into(), names(&[("song.aoto", 7)]));
    // 新しい曲が、8 番から song.aoto に入れ替わる。その名前は、まだ届いていない。
    reached.created(8);
    reached.contents(8, b"the new song".to_vec());
    // 空いた 7 番に、記録ができる。
    reached.created(7);
    reached.contents(7, b"a journal".to_vec());
    reached.names("recovery".into(), names(&[("1.journal", 7)]));
    let left = |reached: &Reached| {
        let left = reached.left().into_iter();
        let left = left.map(|((_, name), bytes)| (name, String::from_utf8(bytes).unwrap()));
        left.collect::<Vec<_>>()
    };
    let journal = ("1.journal".into(), "a journal".to_owned());
    assert_eq!(
        left(&reached),
        [
            journal.clone(),
            ("song.aoto".into(), "the old song".to_owned())
        ]
    );
    reached.names("songs".into(), names(&[("song.aoto", 8)]));
    assert_eq!(
        left(&reached),
        [journal, ("song.aoto".into(), "the new song".to_owned())]
    );
}

/// 消えたファイルの番号が、作ったと知らされないファイル (保存の `.lock`) のものになっても、前の中身は、そのファイルのものにならない。
#[test]
fn a_file_nobody_announced_does_not_get_the_content_of_one_that_is_gone() {
    let names = |own: &[(&str, u64)]| own.iter().map(|(name, at)| (name.into(), *at)).collect();
    let mut reached = Reached::default();
    reached.created(7);
    reached.contents(7, b"a journal".to_vec());
    // 書けなかった記録が消えて、空いた 7 番に、保存の lock ができる。
    reached.only(&[].into());
    reached.names("songs".into(), names(&[(".song.aoto.lock", 7)]));
    let left: Vec<Vec<u8>> = reached.left().into_values().collect();
    assert_eq!(left, [b""]);
}
