//! aoto 自身のファイル (設定・索引・波形の絵の控え) の置き場所 ([`Own`]) と、そこを書き換える権利 ([`Claim`])。
//!
//! 「利用者のフォルダには書かない」は、ここでも守る。置き場所がリンクで利用者の音を指していても、見るフォルダの中に
//! 入っていても、書かない:
//!
//! - 利用者が選んだ土台 (`HOME`、`AOTO_SOUNDS` の親) より下では、フォルダもファイルも、リンクをたどらずに開く。
//! - 開いたフォルダが、見るフォルダの中なら断る。比べるのは、パスの文字ではなく、どのフォルダか ([`Dir::lineage`])。
//! - もう何かあれば、aoto の書いたものと読めるときだけ置き換える。違うものは、そのまま残して断る。
//!
//! 見るフォルダを持たないライブラリの設定も、同じ決まりで置く。
//!
//! どれも、排他のファイルを作る前に確かめる。置き換えるのは、排他してから確かめたその中身だけ。

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::assets::Task;
use crate::dir::{ours_alone, Dir, Found};
use crate::identity::{Hashing, Stamp};
use crate::save::{lock, replace_when, Belief, Place, Seen, Target, WriteLock};
use crate::setting::{is_absent, MAX_SETTING_BYTES};
use crate::sounds::folded;
use crate::{moves, removal, FileError, Files};

/// 頭を、少なくともどこまで持っておくか。設定は、全部が入る。
const HEAD_BYTES: u64 = MAX_SETTING_BYTES;

/// 置き場所を使えない理由。どれも、何も変えていない。
#[derive(Debug)]
pub(crate) enum OwnError {
    /// aoto のものでないものがある。
    NotOurs {
        path: PathBuf,
        problem: String,
    },
    /// 見るフォルダの中にある。
    OwnPlace {
        path: PathBuf,
        folder: PathBuf,
    },
    /// 確定する前に、やめると言われた。
    Cancelled,
    File(FileError),
}

impl From<FileError> for OwnError {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}

/// aoto のファイルの置き場所。
#[derive(Clone)]
pub(crate) struct Own {
    /// 利用者が選んだ土台。ここまでは、リンクをたどる。
    base: PathBuf,
    /// 土台からのフォルダ。
    below: PathBuf,
    name: OsString,
    /// `name` にあるものの頭が、aoto の書いたものか。
    ours: fn(&[u8]) -> bool,
    /// 読む長さの上限。これより長いものは、aoto のものなら、消して作り直す。
    limit: u64,
}

impl std::fmt::Debug for Own {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.path().fmt(f)
    }
}

/// 同じ場所なら、同じもの。
impl PartialEq for Own {
    fn eq(&self, other: &Self) -> bool {
        self.path() == other.path()
    }
}

impl Eq for Own {}

/// 見るフォルダを、どこまで見て確かめるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Check<'a> {
    /// すべて。答えないボリュームでは待つので、それ専用の仕事 (調べる・足す) だけが使う。
    Every,
    /// 置き場所の途中にある名前と同じ名前のものだけ。ほかは、置き場所を含みようがないので、触らない。
    Likely,
    /// 先に見ておいたもの ([`ids_of`]。フォルダと同じ並び)。フォルダには触らないので、排他を持ったままでも待たない。
    Known(&'a [Option<Id>]),
}

/// どのフォルダか (デバイスと i ノード)。
pub(crate) type Id = (u64, u64);

/// `folders` が、いま、どのフォルダか。開けない・ないものは `None`: いまある置き場所を含んでいない。
pub(crate) fn ids_of(folders: &[PathBuf]) -> Vec<Option<Id>> {
    folders.iter().map(|folder| id_of(folder)).collect()
}

/// `folder` が、いま、どのフォルダか。
pub(crate) fn id_of(folder: &Path) -> Option<Id> {
    Dir::open_whole(folder).and_then(|folder| folder.id()).ok()
}

impl Own {
    pub(crate) fn new(
        base: &Path,
        below: &Path,
        name: &str,
        ours: fn(&[u8]) -> bool,
        limit: u64,
    ) -> Self {
        Self {
            base: base.to_owned(),
            below: below.to_owned(),
            name: name.into(),
            ours,
            limit,
        }
    }

    /// 同じフォルダの、別のファイル。
    pub(crate) fn beside(&self, name: &str, ours: fn(&[u8]) -> bool, limit: u64) -> Self {
        Self::new(&self.base, &self.below, name, ours, limit)
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.base.join(&self.below).join(&self.name)
    }

    /// 置き場所の、あるところまでを開いたものと、まだないフォルダの名前。
    fn descend(&self) -> std::io::Result<(Dir, Vec<&OsStr>)> {
        let mut dir = Dir::open_whole(&std::fs::canonicalize(&self.base)?)?;
        let mut names = self.below.iter();
        while let Some(name) = names.next() {
            dir = match dir.enter_exactly(name) {
                Ok(dir) => dir,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Ok((dir, std::iter::once(name).chain(names).collect()));
                }
                Err(error) => {
                    let shown = dir.shown(name);
                    let problem = if shown.is_symlink() {
                        format!(
                            "{} is a link, and aoto follows no link there; replace the link with the folder that it leads to",
                            shown.display()
                        )
                    } else {
                        format!("{} cannot be opened as a folder ({error})", shown.display())
                    };
                    return Err(std::io::Error::other(problem));
                }
            };
        }
        Ok((dir, Vec::new()))
    }

    /// 読むために開く。なければ `None`。使えないなら、その理由。
    pub(crate) fn find(&self) -> Result<Option<(File, Stamp)>, String> {
        let dir = match self.descend() {
            Ok((dir, missing)) if missing.is_empty() => dir,
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == ErrorKind::NotFound && is_absent(&self.base) => {
                return Ok(None);
            }
            Err(error) => return Err(error.to_string()),
        };
        match dir.find(&self.name, None) {
            Ok(Found::Missing) => Ok(None),
            Ok(Found::File(file, found)) => Ok(Some((file, Stamp::of(&found)))),
            Ok(Found::Other(_)) if self.path().is_symlink() => Err(
                "it is a link, and aoto follows no link there; replace the link with the file that it leads to"
                    .to_owned(),
            ),
            Ok(Found::Other(what)) => Err(format!("it is {what}, not a file; move it away")),
            Err(error) => Err(error.to_string()),
        }
    }

    /// 置き場所が、`folders` のどれかの中なら断る。
    pub(crate) fn keep_out(&self, folders: &[PathBuf], check: Check<'_>) -> Result<(), OwnError> {
        let (dir, _) = self.descend().map_err(FileError::io(&self.path()))?;
        self.is_outside(&dir, folders, check)
    }

    fn is_outside(&self, dir: &Dir, folders: &[PathBuf], check: Check<'_>) -> Result<(), OwnError> {
        let lineage = dir.lineage().map_err(FileError::io(dir.path()))?;
        let names = dir
            .path()
            .iter()
            .map(|name| folded(&name.to_string_lossy()));
        let names: HashSet<String> = names.collect();
        let likely = |folder: &Path| {
            let name = folder.file_name().map(OsStr::to_string_lossy);
            name.is_none_or(|name| names.contains(&folded(&name)))
        };
        for (at, folder) in folders.iter().enumerate() {
            let id = match check {
                Check::Known(ids) => ids.get(at).copied().flatten(),
                Check::Likely if !likely(folder) => None,
                Check::Every | Check::Likely => id_of(folder),
            };
            if id.is_some_and(|id| lineage.contains(&id)) {
                return Err(OwnError::OwnPlace {
                    path: self.path(),
                    folder: folder.clone(),
                });
            }
        }
        Ok(())
    }

    /// 書き換える権利を取る。置き場所のフォルダがなければ作る (1 つだけ)。
    ///
    /// # Errors
    ///
    /// 置き場所が `folders` の中のとき ([`OwnError::OwnPlace`])、aoto のものでないものがあるとき ([`OwnError::NotOurs`])。
    /// どちらも、何も作っていない。排他を取れないとき、読めないとき。
    pub(crate) fn claim<F: Files>(
        &self,
        task: &Task<'_, F>,
        folders: &[PathBuf],
        check: Check<'_>,
    ) -> Result<Claim<'_>, OwnError> {
        let path = self.path();
        let (mut dir, missing) = self.descend().map_err(FileError::io(&path))?;
        self.is_outside(&dir, folders, check)?;
        match *missing.as_slice() {
            [] => {
                self.look(task, &dir, false)?;
            }
            [name] => {
                match dir.make(name) {
                    Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                        return Err(FileError::io(&path)(error).into());
                    }
                    _ => {}
                }
                task.files.sync_dir(&dir).map_err(FileError::io(&path))?;
                dir = dir.enter_exactly(name).map_err(FileError::io(&path))?;
            }
            _ => return Err(FileError::io(&path)(ErrorKind::NotFound.into()).into()),
        }
        let place = Place::inside(dir, &self.name);
        let lock = task.patiently(|wait| lock(&place, wait))?;
        let there = self.look(task, place.dir(), true)?;
        Ok(Claim {
            own: self,
            place,
            lock,
            there,
        })
    }

    /// aoto のものと読めないものが置き場所にあれば、隣の見える名前によける。消さない。返すのは、よけた場所。
    ///
    /// # Errors
    ///
    /// 途中のフォルダを開けないとき、排他を取れないとき、名前を変えられないとき。
    pub(crate) fn make_room<F: Files>(
        &self,
        task: &Task<'_, F>,
    ) -> Result<Option<PathBuf>, OwnError> {
        let path = self.path();
        let (dir, missing) = self.descend().map_err(FileError::io(&path))?;
        if !missing.is_empty() {
            return Ok(None);
        }
        let place = Place::inside(dir, &self.name);
        let _lock = task.patiently(|wait| lock(&place, wait))?;
        // 待つあいだに、ほかの aoto が直していれば、よけるものはない。
        if self.look(task, place.dir(), true).is_ok() {
            return Ok(None);
        }
        let aside = |attempt: u32| {
            let mut name = self.name.clone();
            name.push(".unreadable");
            if attempt > 0 {
                name.push(format!("-{}", attempt + 1));
            }
            name
        };
        let name = moves::set_aside(&task.files, place.dir(), &self.name, aside);
        let name = name.map_err(FileError::io(&path))?;
        task.files
            .sync_dir(place.dir())
            .map_err(FileError::io(&path))?;
        Ok(Some(path.with_file_name(name)))
    }

    /// `dir` のこの名前にあるもの。aoto のものでなければ断る。`whole` なら、中身の指紋まで。
    fn look<F: Files>(
        &self,
        task: &Task<'_, F>,
        dir: &Dir,
        whole: bool,
    ) -> Result<There, OwnError> {
        let path = self.path();
        let foreign = |problem: &str| OwnError::NotOurs {
            path: path.clone(),
            problem: problem.to_owned(),
        };
        let (mut file, found) = match dir.find(&self.name, None).map_err(FileError::io(&path))? {
            Found::Missing => return Ok(There::Nothing),
            Found::File(file, found) => (file, found),
            Found::Other(what) => return Err(foreign(what)),
        };
        ours_alone(&found).map_err(foreign)?;
        let too_long = found.len() > self.limit;
        let head = head(task, &mut file, &found, whole && !too_long);
        let (head, identity) = head.map_err(FileError::io(&path))?;
        if !(self.ours)(&head) {
            return Err(foreign("a file that aoto did not write"));
        }
        let stamp = Stamp::of(&found);
        Ok(match identity {
            Some(identity) => There::Whole(Seen { identity, stamp }),
            None => There::Only(stamp),
        })
    }
}

/// 頭と、`whole` なら、全体の指紋。
fn head<F: Files>(
    task: &Task<'_, F>,
    file: &mut File,
    found: &Metadata,
    whole: bool,
) -> std::io::Result<(Vec<u8>, Option<aoto_core::Identity>)> {
    let mut head = Vec::new();
    let mut hashing = Hashing::default();
    let mut buffer = vec![0; 64 * 1024];
    while whole || (head.len() as u64) < HEAD_BYTES {
        let read = task.files.read(file, &mut buffer)?;
        let Some(read) = buffer.get(..read).filter(|read| !read.is_empty()) else {
            break;
        };
        hashing.update(read);
        if hashing.bytes() > found.len() {
            return Err(std::io::Error::other("it changed while it was being read"));
        }
        if (head.len() as u64) < HEAD_BYTES {
            head.extend_from_slice(read);
        }
    }
    Ok((head, whole.then(|| hashing.finish())))
}

/// 置き場所にあった、aoto のもの。
#[derive(Debug, Clone, Copy)]
enum There {
    Nothing,
    /// 中身まで読んだ。
    Whole(Seen),
    /// 頭だけを見た (長すぎるときは、これだけ)。
    Only(Stamp),
}

/// 置き場所を書き換える権利。持っているあいだ、ほかの aoto (別のプロセスも) は、そこを書き換えない。
pub(crate) struct Claim<'a> {
    own: &'a Own,
    place: Place,
    lock: WriteLock,
    there: There,
}

impl Claim<'_> {
    /// 置き場所が、`folders` のどれかの中なら断る。
    pub(crate) fn keep_out(&self, folders: &[PathBuf], check: Check<'_>) -> Result<(), OwnError> {
        self.own.is_outside(self.place.dir(), folders, check)
    }

    /// いまある aoto のファイル。
    pub(crate) fn stamp(&self) -> Option<Stamp> {
        match self.there {
            There::Nothing => None,
            There::Whole(seen) => Some(seen.stamp),
            There::Only(stamp) => Some(stamp),
        }
    }

    /// 中身を `bytes` に置き換える。名前を付け替える直前が、確定の瞬間: それまでにやめると言われていれば、何も変えずに
    /// [`OwnError::Cancelled`]。過ぎたら、もうやめられない。
    ///
    /// 長すぎるファイルとは、中身を比べて入れ替えることができない。それを消すのも確定のうちなので、消す前に確定する。
    pub(crate) fn replace<F: Files>(
        self,
        task: &Task<'_, F>,
        bytes: &[u8],
    ) -> Result<(), OwnError> {
        let commit = || {
            let going = task.progress.commit();
            going.then_some(()).ok_or(OwnError::Cancelled)
        };
        let (belief, seen) = match self.there {
            There::Nothing => (Belief::Absent, None),
            There::Whole(seen) => (Belief::Holds(seen.identity), Some(seen)),
            There::Only(stamp) => {
                commit()?;
                let (dir, name) = (self.place.dir(), self.place.name());
                let removed = removal::cache(&task.files, dir, name, &stamp);
                removed.map_err(FileError::io(self.place.path()))?;
                (Belief::Absent, None)
            }
        };
        let target = Target { belief, seen };
        let (lock, place) = (&self.lock, &self.place);
        replace_when(&task.files, lock, place, bytes, target, commit)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Disk, Progress, LOCK_WAIT};

    /// 先に見ておいたもので確かめるときは、フォルダを開かない: 開けば答えの違う 2 つの場所で、見ておいたほうの答えになる。
    #[test]
    fn what_was_looked_at_before_is_not_looked_at_again() {
        let dir = aoto_cases::Folder::new("own").real();
        std::fs::create_dir_all(dir.join("app")).expect("dir");
        let own = Own::new(&dir, Path::new("app"), "sounds.index", |_| true, 1);
        let progress = Progress::default();
        let task = Task {
            files: &Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let refused = |folder: &Path, check: Check<'_>| {
            let claimed = own.claim(&task, &[folder.to_owned()], check);
            matches!(claimed, Err(OwnError::OwnPlace { .. }))
        };
        let gone = dir.join("gone");
        let ids = ids_of(&[dir.to_path_buf(), gone.clone()]);
        assert!(ids[0].is_some() && ids[1].is_none());
        let answers = [
            refused(&gone, Check::Every),
            refused(&gone, Check::Known(&ids[..1])),
            refused(&dir, Check::Every),
            refused(&dir, Check::Known(&ids[1..])),
        ];
        assert_eq!(answers, [false, true, true, false]);
    }
}
