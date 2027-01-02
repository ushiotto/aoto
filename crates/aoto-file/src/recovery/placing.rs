//! 記録の頭を、壊れない手順で置く: 書きかけに書く → 装置に届かせる → 名前を付ける → フォルダを書き出す。

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use super::{line, Journal, JournalError, Ready, PRIVATE_FILE};
use crate::dir::Dir;
use crate::save::temporary_name;
use crate::temporary::{Draft, Sealed};
use crate::{moves, removal, Files};

#[cfg(doc)]
use crate::recovery::Folder;

/// 文書のまるごとを書き終えて、まだ名前を付けていない記録 ([`Journal::draft`])。
#[derive(Debug)]
#[must_use = "place か discard を呼ぶまで、書きかけが残る"]
pub struct Unplaced {
    pub(super) path: PathBuf,
    pub(super) dir: Dir,
    pub(super) name: OsString,
    pub(super) draft: Draft,
    pub(super) sealed: Sealed,
}

impl Unplaced {
    /// 書いているあいだに通った編集 `kept` を足し、装置に届かせてから、記録の名前を付ける (前の記録があれば、置き換える)。
    ///
    /// # Errors
    ///
    /// [`Journal::create`] と同じ。
    pub fn place(
        self,
        files: &(impl Files + ?Sized),
        kept: &[Ready],
    ) -> Result<Journal, JournalError> {
        let Self {
            path,
            dir,
            name,
            mut draft,
            mut sealed,
        } = self;
        let lines: String = (0u64..)
            .zip(kept)
            .map(|(index, Ready(json))| line(index, json))
            .collect();
        if !lines.is_empty() {
            let written = draft.write(files, lines.as_bytes());
            sealed = match written.and_then(|()| draft.seal(files)) {
                Ok(sealed) => sealed,
                Err(error) => {
                    let _ = removal::own_temporary(files, &dir, &draft);
                    return Err(JournalError::io(&path)(error));
                }
            };
        }
        install(files, &dir, &name, &sealed).map_err(JournalError::io(&path))?;
        // 置き換えたあとも、開いたままのファイルは同じもの。書く位置は、いま書いた中身の終わり。
        Ok(Journal {
            path,
            file: draft.into_file(),
            entries: kept.len() as u64,
            log_bytes: lines.len() as u64,
            unsynced: false,
        })
    }

    /// 名前を付けずに、消す。消せなければ、次の起動が片付ける ([`Folder::open`])。
    pub fn discard(self, files: &(impl Files + ?Sized)) {
        let _ = removal::own_temporary(files, &self.dir, &self.draft);
    }
}

/// `content` を、`dir` の `name` の書きかけとして書き、装置に届かせる。失敗したら、書きかけは残さない。
pub(crate) fn write_aside(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    content: &[u8],
) -> std::io::Result<(Draft, Sealed)> {
    let mut draft = Draft::create(files, dir, name, PRIVATE_FILE, 0)?;
    let written = draft.write(files, content).and_then(|()| draft.seal(files));
    match written {
        Ok(sealed) => Ok((draft, sealed)),
        Err(error) => {
            let _ = removal::own_temporary(files, dir, &draft);
            Err(error)
        }
    }
}

/// 書き終えたもの `sealed` を、`dir` の `name` に置く。
///
/// 失敗したら、`name` に何もなかったなら、何もないまま (置いたあとで失敗したら、置いたものを消す)。
fn install(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    sealed: &Sealed,
) -> std::io::Result<()> {
    // まず「なければ」置く: 置けたなら、前の記録はなかった。前の記録があれば、置き換える
    // (このフォルダに記録を書くのは、フォルダを排他しているこのアプリだけ)。
    let aside = |attempt| temporary_name(name, attempt);
    let mut fresh = true;
    let mut placed = moves::promote(files, dir, sealed, name, aside);
    if matches!(&placed, Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists) {
        fresh = false;
        placed = moves::overwrite(files, dir, sealed, name, None);
    }
    if let Err(error) = placed {
        let _ = removal::own_temporary(files, dir, sealed);
        return Err(error);
    }
    if let Err(error) = files.sync_dir(dir) {
        if fresh {
            let _ = removal::journal(files, dir, name);
        }
        return Err(error);
    }
    Ok(())
}
