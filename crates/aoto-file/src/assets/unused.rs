//! 使われていないアセットを、並べる・隔離する・戻すこと。

use std::collections::BTreeSet;
use std::ffi::OsStr;

use aoto_core::{asset_file_name, Identity};

use super::held::Held;
use super::ready::belongs;
use super::writing::Writing;
use super::{
    identify_by_name, length_of, AssetCheck, AssetError, AssetFolder, Depth, LeftFile, References,
    Task, Unused, UnusedFile, IMPORT, KEPT, LOCK_FILE,
};
use crate::dir::{Dir, Look};
use crate::progress::Progress;
use crate::quarantine::Verified;
use crate::removal::Expired;
use crate::save::is_temporary_of;
use crate::{quarantine, FileError, Files};

/// アセットのフォルダに aoto が置く、音声ではないもの。
fn is_furniture(name: &OsStr) -> bool {
    [LOCK_FILE, ".import.aoto-note", KEPT, ".DS_Store"]
        .iter()
        .any(|own| name == *own)
        || is_temporary_of(name, OsStr::new(IMPORT))
        || is_temporary_of(name, OsStr::new(KEPT))
        || quarantine::is_batch_name(name)
}

/// `dir` にあって、名前が `keep` にないもの。隔離してよいもの (名前と中身が合うアセット) と、触らずに残すものに分ける。
/// 中身を読むのは、合わせて `limit` バイトを超えるまで (残りは、次のときに)。
pub(super) fn survey(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    keep: &BTreeSet<String>,
    limit: u64,
    progress: &Progress,
) -> std::io::Result<(Vec<Verified>, Vec<LeftFile>)> {
    let mut names = dir.names()?;
    names.retain(|name| {
        !is_furniture(name) && !name.to_str().is_some_and(|name| keep.contains(name))
    });
    names.sort();
    let (mut unused, mut left, mut read) = (Vec::new(), Vec::new(), 0_u64);
    for name in names {
        if read >= limit {
            break;
        }
        let part = progress.part(length_of(dir, &name));
        match identify_by_name(files, dir, &name, &part)? {
            Ok(found) => {
                read = read.saturating_add(found.entry.content.bytes());
                unused.push(found);
            }
            Err(reason) => left.push(LeftFile::new(&name, reason)),
        }
    }
    Ok((unused, left))
}

/// `dir` の、`keep` にないものを確かめるときに読む長さの合計。
fn to_survey(dir: &Dir, keep: &BTreeSet<String>) -> std::io::Result<u64> {
    let names = dir.names()?;
    let names = names
        .iter()
        .filter(|name| !name.to_str().is_some_and(|name| keep.contains(name)));
    let lengths = names.map(|name| length_of(dir, name));
    Ok(lengths.fold(0, u64::saturating_add))
}

fn names_of(contents: &BTreeSet<Identity>) -> BTreeSet<String> {
    contents.iter().map(asset_file_name).collect()
}

/// どこからも使われていないファイルを、中身まで読んで確かめた結果。フォルダがなければ、何もない。
///
/// 何が使われているかは、準備のあとで増えうる。だから、答えるとき ([`Survey::list`]) も、移すとき ([`Survey::purge`]) も、
/// そのとき使われているものを数え直して除く。
#[must_use]
pub struct Survey<F: Files> {
    files: F,
    found: Option<Surveyed<F>>,
}

struct Surveyed<F: Files> {
    dir: Dir,
    unused: Vec<Verified>,
    left: Vec<LeftFile>,
    /// 片付ける用意: 書く権利と、期限の来た隔離のうち、中身を確かめたもの。並べるだけなら `None`。
    purging: Option<(Writing<F>, Expired)>,
}

/// `folder` にあって、`keep` のほかのファイルを確かめる。`purging` なら、書く権利を取り、期限の来た隔離も確かめる。
///
/// # Errors
///
/// フォルダを読めないとき、排他を取れないとき、やめると言われたとき。
pub fn prepare_survey<F: Files + Clone>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    keep: &BTreeSet<Identity>,
    purging: bool,
) -> Result<Survey<F>, FileError> {
    let (files, progress) = (task.files.clone(), task.progress);
    let Some(dir) = folder.open(&files)? else {
        return Ok(Survey { files, found: None });
    };
    let io = || FileError::io_at_owned(folder.path());
    let writing = if purging {
        Some(Writing::on(task, folder.open_or_make(&files)?)?)
    } else {
        None
    };
    let names = names_of(keep);
    let mut total = to_survey(&dir, &names).map_err(io())?;
    if purging {
        let expiring = quarantine::overdue_bytes(&files, &dir, keep, progress).map_err(io())?;
        total = total.saturating_add(expiring);
    }
    progress.expect(total);
    let (unused, left) = survey(&files, &dir, &names, u64::MAX, progress).map_err(io())?;
    let expired = if purging {
        quarantine::check_overdue(&files, &dir, keep, progress).map_err(io())?
    } else {
        Expired::default()
    };
    Ok(Survey {
        files,
        found: Some(Surveyed {
            dir,
            unused,
            left,
            purging: writing.map(|writing| (writing, expired)),
        }),
    })
}

/// 片付けてよいかを確かめる: ほかの誰も `folder` を押さえておらず、プロジェクトの使うものがそろっているか。
/// 使うものを 1 つずつ見るので、準備の中 (アプリの錠の外) で。守りは、これではない: 確定 ([`Survey::purge`]) が、独り占めしたまま、
/// 同じことをもう 1 度確かめる。ここで断るのは、長い準備のあとで断らないため。
///
/// # Errors
///
/// [`AssetError::NotPurged`]。
pub fn may_purge(
    files: &(impl Files + ?Sized),
    folder: &AssetFolder,
    held: &mut Held,
    references: &References,
) -> Result<(), FileError> {
    if folder.exists(files)? {
        drop(held.exclusively(files, folder)?);
    }
    needs(files, folder, &references.needed)
}

impl<F: Files> Survey<F> {
    /// 確かめたファイルシステム。
    pub(crate) const fn files(&self) -> &F {
        &self.files
    }

    /// `keep` が指していないので、[`Survey::purge`] が移すか消すことになるもの。ディスクには触らない。
    #[must_use]
    pub fn leaving(&self, keep: &BTreeSet<Identity>) -> BTreeSet<Identity> {
        let Some(found) = &self.found else {
            return BTreeSet::new();
        };
        let unused = found.unused.iter().map(|found| found.entry.content);
        let expired = found.purging.iter().flat_map(|(_, own)| own.contents());
        let all = unused.chain(expired);
        all.filter(|content| !keep.contains(content)).collect()
    }

    /// `keep` に入っていないファイルの一覧。何も変えない。中身は読まない。
    ///
    /// # Errors
    ///
    /// 確かめたのが `folder` でないとき、フォルダを読めないとき。
    pub fn list(
        self,
        folder: &AssetFolder,
        keep: &BTreeSet<Identity>,
    ) -> Result<Unused, FileError> {
        let Some(found) = self.found else {
            return Ok(Unused::default());
        };
        belongs(&self.files, folder, &found.dir)?;
        let unused = found.unused.iter().map(|found| &found.entry);
        let unused = unused.filter(|entry| !keep.contains(&entry.content));
        Ok(Unused {
            files: unused.map(UnusedFile::from).collect(),
            left: found.left,
            quarantine: quarantine::listed(&found.dir)
                .map_err(FileError::io_at_owned(folder.path()))?,
            ..Unused::default()
        })
    }

    /// 使われていないファイルを隔離し、隔離の期限が来たものを消す。中身は読まない: 準備で確かめたときのままだと、
    /// 見た目で確かめたものだけ。
    ///
    /// `held` は、いまの文書がフォルダを押さえているもの。`references` は、フォルダを独り占めしたあとに 1 度呼ばれ、
    /// いま使われているものを数える。
    ///
    /// `progress` がやめられたら、次の 1 つの前で止まる。もう移したものは、書き付けと一緒に隔離に残り、答えに入る。
    ///
    /// # Errors
    ///
    /// 確かめたのが `folder` でないとき。何が使われているかを言い切れないとき ([`AssetError::NotPurged`]: ほかの aoto が
    /// 開いている、排他できない、プロジェクトの使うものがない) と、`references` が失敗したとき。書き付けを置けないとき。
    /// どの場合も、何も移していないし、消していない。
    pub fn purge<E: From<FileError>>(
        self,
        folder: &AssetFolder,
        progress: &Progress,
        held: &mut Held,
        references: impl FnOnce() -> Result<References, E>,
    ) -> Result<Unused, E> {
        let Some(found) = self.found else {
            // 片付けるものはなくても、断る理由があれば言う。
            needs(&self.files, folder, &references()?.needed)?;
            return Ok(Unused::default());
        };
        belongs(&self.files, folder, &found.dir)?;
        let _exclusive = held
            .exclusively(&self.files, folder)
            .map_err(FileError::from)?;
        let References { keep, needed } = references()?;
        needs(&self.files, folder, &needed)?;
        let Some((writing, expired)) = found.purging else {
            return Err(FileError::from(AssetError::not_purged("it was only listed")).into());
        };
        let (files, dir, mut left) = (&writing.files, writing.dir(), found.left);
        let mut unused = Vec::new();
        for verified in found.unused {
            if keep.contains(&verified.entry.content) {
                continue;
            }
            let name = OsStr::new(&verified.entry.name);
            match dir.look(name) {
                Ok(Look::File(now)) if now == verified.stamp => unused.push(verified),
                _ => left.push(LeftFile::new(name, "it changed after it was checked")),
            }
        }
        progress
            .part(0)
            .check()
            .map_err(FileError::io_at_owned(folder.path()))?;
        let mut done = Unused::default();
        if !unused.is_empty() {
            let admitted = quarantine::admit((files, progress), dir, &unused, "nothing used it")
                .map_err(FileError::io_at_owned(folder.path()))?;
            left.extend(admitted.left);
            done.moved_to = (!admitted.moved.is_empty()).then_some(admitted.folder);
            done.files = admitted.moved;
        }
        done.left = left;
        // 移したあとは、読めなくても失敗にしない (移したことを、答えから落とさない)。
        done.removed =
            quarantine::expire((files, progress), dir, &keep, &expired).unwrap_or_default();
        done.quarantine = quarantine::listed(dir).unwrap_or_default();
        Ok(done)
    }
}

/// プロジェクトの使うものが、すべてあるか。
fn needs(
    files: &(impl Files + ?Sized),
    folder: &AssetFolder,
    needed: &BTreeSet<Identity>,
) -> Result<(), FileError> {
    // 開けない (開けるファイルの数が尽きたときも) のを、「ない」と言わない。
    folder.exists(files)?;
    let states = folder.check(files, needed, Depth::Quick);
    let missing = states
        .iter()
        .filter(|state| **state != AssetCheck::Ok)
        .count();
    if missing == 0 {
        return Ok(());
    }
    Err(AssetError::not_purged(format!(
        "{missing} of the audio files that the project uses are missing or changed in {}, \
         so it may be the folder of another project. Bring them back first (`aoto --live show` says how)",
        folder.path().display()
    ))
    .into())
}

/// 隔離から戻すばかりになったアセット。確定せずに手放せば、何も動かない。
#[must_use]
pub struct Restorable<F: Files> {
    writing: Option<(Writing<F>, Vec<quarantine::Returning>)>,
    _held: Held,
}

/// 隔離にあるアセットを、もとの場所に戻す準備をする。`only` があれば、その名前の隔離のフォルダだけ。
/// `held` は、`folder` を押さえておくもの。
///
/// # Errors
///
/// フォルダを読めないとき、排他を取れないとき、`only` の名前のフォルダがないとき ([`AssetError::NoQuarantine`])、
/// やめると言われたとき。
pub fn prepare_restore<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    mut held: Held,
    only: Option<&str>,
) -> Result<Restorable<F>, FileError> {
    let missing = || AssetError::NoQuarantine {
        folder: only.unwrap_or_default().to_owned(),
    };
    if !folder.exists(&task.files)? {
        return match only {
            None => Ok(Restorable {
                writing: None,
                _held: held,
            }),
            Some(_) => Err(missing().into()),
        };
    }
    let progress = task.progress;
    let writing = Writing::begin(task, folder, &mut held)?;
    let found = quarantine::to_return(&writing.files, writing.dir(), only, progress)
        .map_err(FileError::io_at_owned(folder.path()))?
        .ok_or_else(missing)?;
    Ok(Restorable {
        writing: Some((writing, found)),
        _held: held,
    })
}

impl<F: Files> Restorable<F> {
    /// もとの場所に戻す。返すのは、戻したものと、戻せなかったもの。中身は読まない。
    ///
    /// # Errors
    ///
    /// 確かめたのが `folder` でないとき、フォルダを書き出せないとき。
    pub fn commit(
        self,
        folder: &AssetFolder,
    ) -> Result<(Vec<UnusedFile>, Vec<LeftFile>), FileError> {
        let Some((writing, found)) = self.writing else {
            return Ok(Default::default());
        };
        belongs(&writing.files, folder, writing.dir())?;
        quarantine::put_back(&writing.files, writing.dir(), found)
            .map_err(FileError::io_at_owned(folder.path()))
    }
}
