//! ファイルを消す、ただ 1 つの場所。
//!
//! aoto は、要らないと確かめられない音声を消さない。だから、ディスクから名前を外す操作 ([`crate::Files::unlink`]) は、
//! 許し ([`Permit`]) がないと呼べず、許しを作れるのはこのモジュールだけ。ここにある関数は、消してよいものを
//! 自分で確かめてから消す。確かめられなければ、消さずに断る。
//!
//! 音声のファイルを消すのは、2 つの場合だけ:
//!
//! - このプロセスが作って、まだ中身の名前を付けていない書きかけ ([`own_temporary`])。
//! - 隔離してから [`TERM`] たち、中身が隔離したときのままで、どこからも指されていないもの ([`expired`])。
//!
//! ほかのコードが `std::fs::remove_file` などで直に消していないことは、`aoto-harness/tests/layering.rs` が見る。

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{Error, ErrorKind};
use std::path::Path;
use std::time::Duration;

use aoto_core::Identity;

use crate::assets::{IMPORT, LOCK_FILE};
use crate::dir::{ours_alone, Dir, Found};
use crate::identity::{exactly, Stamp};
use crate::progress::{Metered, Part};
use crate::quarantine::{Batch, Entry, MANIFEST};
use crate::save::temporary_parts;
use crate::Files;

/// 隔離したファイルを、消してよくなるまでの時間 (30 日)。
pub const TERM: Duration = Duration::from_hours(30 * 24);

/// ファイルを消してよいという許し。作れるのは、このモジュールだけ。
#[derive(Debug, Clone, Copy)]
pub struct Permit(());

const PERMIT: Permit = Permit(());

fn refused(what: &str) -> Error {
    Error::new(ErrorKind::PermissionDenied, what.to_owned())
}

/// このプロセスが作った書きかけを消す。
pub(crate) fn own_temporary(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
) -> std::io::Result<()> {
    match temporary_parts(name) {
        Some((_, process)) if process == std::process::id() => files.unlink(dir, name, PERMIT),
        _ => Err(refused("not a temporary file of this process")),
    }
}

/// 止まった書き手が残した、プロジェクトファイルか記録の書きかけを消す。誰のものかは、呼び手が確かめてある。
/// 音声の書きかけは消さない (隔離する。[`crate::quarantine`])。
pub(crate) fn stale_temporary(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
) -> std::io::Result<()> {
    match temporary_parts(name) {
        Some((target, _)) if target != IMPORT => files.unlink(dir, name, PERMIT),
        _ => Err(refused("not a temporary file of a document")),
    }
}

/// 書きかけの書き留め (`.<ファイル名>.aoto-note`) を消す。
pub(crate) fn note(dir: &Dir, name: &OsStr) -> std::io::Result<()> {
    if name.as_encoded_bytes().ends_with(b".aoto-note") {
        dir.unlink(name, PERMIT)
    } else {
        Err(refused("not a note"))
    }
}

/// 復旧用の記録を消す。
pub(crate) fn journal(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
) -> std::io::Result<()> {
    if Path::new(name).extension() == Some(OsStr::new("journal")) {
        files.unlink(dir, name, PERMIT)
    } else {
        Err(refused("not a recovery journal"))
    }
}

/// 隔離したファイルのうち、中身まで読んで、隔離したときのままだと確かめたもの。作れるのは [`Expired::check`] だけ。
pub(crate) struct Expired {
    content: Identity,
    stamp: Stamp,
}

impl Expired {
    /// `batch` の `entry` を、中身まで読んで確かめる。隔離したときと違えば `None`。
    pub(crate) fn check(
        files: &(impl Files + ?Sized),
        batch: &Batch,
        entry: &Entry,
        part: &Part<'_>,
    ) -> std::io::Result<Option<Self>> {
        let Found::File(file, found) = batch.dir.find(OsStr::new(&entry.name), None)? else {
            return Ok(None);
        };
        let input = Metered::new(files, file, part);
        let same = found.len() == entry.content.bytes()
            && ours_alone(&found).is_ok()
            && exactly(input, entry.content.bytes())? == Some(entry.content);
        Ok(same.then(|| Self {
            content: entry.content,
            stamp: Stamp::of(&found),
        }))
    }
}

/// 隔離したファイルを、消してよければ消す。消したら `true`。
/// 期限が来ていない・指しているものがある・中身を確かめていない (`checked` にない)・確かめたときから変わったものは、残す。
pub(crate) fn expired(
    files: &(impl Files + ?Sized),
    batch: &Batch,
    entry: &Entry,
    keep: &BTreeSet<Identity>,
    checked: &[Expired],
) -> std::io::Result<bool> {
    if !batch.is_past_its_term(files.now()) || keep.contains(&entry.content) {
        return Ok(false);
    }
    let name = OsStr::new(&entry.name);
    let Found::File(_, found) = batch.dir.find(name, None)? else {
        return Ok(false);
    };
    let now = Stamp::of(&found);
    let same = checked
        .iter()
        .any(|checked| checked.content == entry.content && checked.stamp == now);
    if !same || ours_alone(&found).is_err() {
        return Ok(false);
    }
    files.unlink(&batch.dir, name, PERMIT)?;
    Ok(true)
}

/// 隔離のフォルダを、書き付けのほかに何も残っていなければ片付ける。
pub(crate) fn emptied_batch(folder: &Dir, batch: &Batch) -> std::io::Result<()> {
    if batch.dir.names()?.iter().all(|name| name == MANIFEST) {
        match batch.dir.unlink(OsStr::new(MANIFEST), PERMIT) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        folder.unlink_folder(&batch.name, PERMIT)?;
    }
    Ok(())
}

/// `parent` の中のアセットのフォルダ `name` (`dir`) を、排他のための空のファイルのほかに何も残っていなければ片付ける。
pub(crate) fn emptied_folder(parent: &Dir, name: &OsStr, dir: &Dir) -> std::io::Result<()> {
    if dir.names()?.iter().all(|name| name == LOCK_FILE) {
        if dir.length_of(OsStr::new(LOCK_FILE))? == Some((true, 0)) {
            dir.unlink(OsStr::new(LOCK_FILE), PERMIT)?;
        }
        parent.unlink_folder(name, PERMIT)?;
    }
    Ok(())
}
