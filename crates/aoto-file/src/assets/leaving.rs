//! 文書が離れたフォルダを、理由を書き付けて残すことと、要らなくなったものを引き取ること。

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::BufReader;

use aoto_core::Identity;

use super::unused::survey;
use super::{AssetFolder, LeftFile, KEPT};
use crate::dir::Found;
use crate::identity::Stamp;
use crate::progress::Progress;
use crate::recovery::write_aside;
use crate::save::temporary_name;
use crate::{moves, quarantine, removal, FileError, Files};

/// [`KEPT`] の中身。
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    why: String,
    files: BTreeSet<String>,
}

/// まだ保存していなかった文書のフォルダ `folder` に、行き先に写せなかったもの `left` を残すと書き付ける。
/// 書き付けのあるものは、[`retire`] も隔離しない。前の書き付けがあれば、そこにあるものも残す。
///
/// # Errors
///
/// 書けないとき。
pub fn keep_behind(
    files: &(impl Files + ?Sized),
    folder: &AssetFolder,
    left: &[LeftFile],
) -> Result<(), FileError> {
    let Some(dir) = folder.open(files)? else {
        return Ok(());
    };
    let io = || FileError::io_at_owned(folder.path());
    let mut names: BTreeSet<String> = left.iter().map(|left| left.name.clone()).collect();
    let mut before_it = None;
    match dir.find(OsStr::new(KEPT), None).map_err(io())? {
        Found::Missing => {}
        Found::File(file, now) => {
            // 読めない書き付けのあるフォルダは、片付けない。そのままでよい。
            let Ok(before) = serde_json::from_reader::<_, Kept>(BufReader::new(file)) else {
                return Ok(());
            };
            if names.is_subset(&before.files) {
                return Ok(());
            }
            names.extend(before.files);
            before_it = Some(Stamp::of(&now));
        }
        Found::Other(_) => return Ok(()),
    }
    let kept = Kept {
        why: "these files could not be copied to where the project was saved".to_owned(),
        files: names,
    };
    let text = serde_json::to_vec_pretty(&kept).map_err(FileError::Encode)?;
    // 隣に書いてから、置き換える: どこで落ちても、前の書き付けか、新しい書き付けがある。復旧用の記録は、書けていないことがある。
    let name = OsStr::new(KEPT);
    let (_, sealed) = write_aside(files, &dir, name, &text).map_err(io())?;
    let placed = match before_it {
        Some(seen) => moves::overwrite(files, &dir, &sealed, name, Some(seen)),
        None => moves::promote(files, &dir, &sealed, name, |attempt| {
            temporary_name(name, attempt)
        }),
    };
    if let Err(error) = placed {
        let _ = removal::own_temporary(files, &dir, &sealed);
        return Err(io()(error));
    }
    files.sync_dir(&dir).map_err(io())
}

/// [`keep_behind`] の書き付けを取り下げる。なければ、何もしない。
///
/// # Errors
///
/// 消せないとき。
pub fn forget_behind(files: &(impl Files + ?Sized), folder: &AssetFolder) -> Result<(), FileError> {
    let Some(dir) = folder.open(files)? else {
        return Ok(());
    };
    let io = || FileError::io_at_owned(folder.path());
    match dir.find(OsStr::new(KEPT), None).map_err(io())? {
        Found::File(_, now) => removal::kept_note(files, &dir, &Stamp::of(&now)).map_err(io()),
        _ => Ok(()),
    }
}

/// もう誰の作業でもない (記録のない) 文書のフォルダを片付ける: 残っているアセットを隔離し、期限の来たものを消し、
/// 何もなくなったフォルダを外す。中身を読むのは、合わせて `limit` バイトを超えるまで (残りは、次の起動で)。
/// `keep` は、期限が来ても消さないもの。`None` なら、何も消さない (何が使われているか分からない)。
///
/// # Errors
///
/// フォルダを読めないとき、書き付けを置けないとき。
pub fn retire(
    files: &(impl Files + ?Sized),
    folder: &AssetFolder,
    keep: Option<&BTreeSet<Identity>>,
    limit: u64,
) -> Result<(), FileError> {
    let io = || FileError::io_at_owned(folder.path());
    let Some(dir) = folder.open(files)? else {
        return Ok(());
    };
    let kept = match dir.find(OsStr::new(KEPT), None).map_err(io())? {
        Found::Missing => BTreeSet::new(),
        Found::File(file, _) => {
            let kept = serde_json::from_reader::<_, Kept>(BufReader::new(file));
            // 読めない書き付けは、何を残すのかが分からない。何もしない。
            let Ok(kept) = kept else { return Ok(()) };
            kept.files
        }
        Found::Other(_) => return Ok(()),
    };
    let progress = Progress::default();
    let (unused, _) = survey(files, &dir, &kept, limit, &progress).map_err(io())?;
    if !unused.is_empty() {
        let why = "the unsaved project it was imported into was saved elsewhere or thrown away";
        quarantine::admit((files, &progress), &dir, &unused, why).map_err(io())?;
    }
    if let Some(keep) = keep {
        let expired = quarantine::check_overdue(files, &dir, keep, &progress).map_err(io())?;
        quarantine::expire((files, &progress), &dir, keep, &expired).map_err(io())?;
    }
    removal::emptied_folder(&folder.parent, &folder.name, &dir).map_err(io())
}
