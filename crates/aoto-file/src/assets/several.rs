//! いくつもの音声ファイルを、1 つの確定 ([`Ready`]) にまとめて取り込む準備。

use std::collections::BTreeSet;
use std::path::PathBuf;

use aoto_core::AssetSource;

use super::{AssetError, AssetFolder, Held, Original, Ready, Task, Writing, Wrong};
use crate::{FileError, Files, Progress};

/// `files` を `folder` に取り込む準備をする。返すのは、参照に書く中身 (`files` の順)。
///
/// 1 つでも取り込めなければ、何も写さずに断り、取り込めないものを**すべて**言う ([`AssetError::Several`])。写すのは 1 つずつ:
/// 持つのはひとかたまりだけで、開いておくファイルも 1 つなので、いくつあっても、メモリも開けるファイルの数も使い切らない。
/// 同じ中身がいくつあっても、置くファイルは 1 つ。
///
/// # Errors
///
/// [`super::prepare_import`] と同じ。確かめてから写すまでに長さの変わったファイルがあるときも。
pub fn prepare_import_several<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    mut held: Held,
    files: &[PathBuf],
) -> Result<(Vec<AssetSource>, Ready<F>), FileError> {
    let progress = task.progress;
    let lengths = checked(progress, files)?;
    progress.expect(lengths.iter().fold(0, |sum, it| sum.saturating_add(*it)));
    let mut writing = Writing::begin(task, folder, &mut held)?;
    let (mut sources, mut pieces) = (Vec::new(), Vec::new());
    let mut asked = BTreeSet::new();
    for (file, length) in files.iter().zip(lengths) {
        let original = Original::open(progress, file)?;
        if original.length != length {
            return Err(original.changed());
        }
        let part = progress.part(length);
        let (sealed, content) = writing.copy_original(&original, &part)?;
        if asked.insert(content) {
            let there = writing.examine(&content, &part)?;
            pieces.push(writing.piece(content, Some(sealed), there, Wrong::Refuse)?);
        } else {
            writing.discard(&sealed);
        }
        sources.push(original.source(content)?);
    }
    let ready = Ready {
        writing: Some(writing),
        pieces,
        left: Vec::new(),
        asked,
        held,
    };
    Ok((sources, ready))
}

/// どれも取り込めるファイルなら、その長さ。
fn checked(progress: &Progress, files: &[PathBuf]) -> Result<Vec<u64>, FileError> {
    let (mut lengths, mut refused) = (Vec::new(), Vec::new());
    for file in files {
        match Original::open(progress, file) {
            Ok(original) => lengths.push(original.length),
            // やめると言われたのは、ファイルのせいではない。
            Err(error) if progress.is_cancelled() => return Err(error),
            Err(error) => refused.push(error),
        }
    }
    if refused.is_empty() {
        return Ok(lengths);
    }
    Err(AssetError::Several {
        of: files.len(),
        refused,
    }
    .into())
}
