//! 取り込みの準備: 音声ファイル 1 つ、いくつもまとめて、録ったもの。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aoto_core::{AssetSource, Identity};

use super::copying::{copied, copied_and_read};
use super::held::Held;
use super::original::Original;
use super::ready::Ready;
use super::writing::{Writing, Wrong};
use super::{AssetError, AssetFolder, Task};
use crate::progress::Progress;
use crate::sounds::Token;
use crate::takes::Sound;
use crate::temporary::Sealed;
use crate::{FileError, Files};

/// `path` の WAV を `folder` に取り込む準備をする (モジュールの先頭の手順の 4 まで)。返すのは、参照に書く中身。
/// `held` は、`folder` を押さえておくもの (写し始める前から、確定するか手放すまで)。`seen` があれば、索引で見つけた音の
/// しるし: いまもそのファイルのときだけ、取り込む ([`AssetError::SoundGone`]、[`AssetError::SoundChanged`])。
///
/// # Errors
///
/// 取り込めないファイルのとき ([`AssetError`])、読めない・書けないとき、排他を取れないとき、やめると言われたとき。
/// どの場合も、書きかけも、中身の名前のファイルも、増えていない。
pub fn prepare_import<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    path: &Path,
    seen: Option<&Token>,
) -> Result<(AssetSource, Ready<F>), FileError> {
    let original = match seen {
        Some(seen) => Original::listed(task.progress, path, seen)?,
        None => Original::open(task.progress, path)?,
    };
    let (content, ready) = copied(task, folder, held, &original, |_| Ok(Wrong::Refuse))?;
    Ok((original.source(content)?, ready))
}

/// [`prepare_import`] に加えて、音の中の打音の頭 ([`aoto_pcm::HitFinder`]) も見つける。頭を探すのは、もとのファイルではなく、いま写したもの:
/// 見つけた頭は、いつも、参照に書く中身のもの。持つのは、ひとかたまりと頭だけで、ファイルの長さによらない。
///
/// # Errors
///
/// [`prepare_import`] と同じ。音のデータが途中で切れているときも。
pub fn prepare_import_with_hits<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    path: &Path,
    seen: Option<&Token>,
) -> Result<(AssetSource, Vec<u32>, Ready<F>), FileError> {
    let original = match seen {
        Some(seen) => Original::listed(task.progress, path, seen)?,
        None => Original::open(task.progress, path)?,
    };
    let progress = task.progress;
    let mut hits = Vec::new();
    let look = |writing: &Writing<F>, sealed: &Sealed, _: &Identity| {
        let part = progress.part(original.length);
        hits = writing.hits(sealed, &original, &part)?;
        Ok(Wrong::Refuse)
    };
    let (content, ready) = copied_and_read(task, folder, held, &original, original.length, look)?;
    Ok((original.source(content)?, hits, ready))
}

/// 録音したテイクの音 `sound` を、WAV として `folder` に取り込む準備をする。`name` は、参照に書く名前。
/// テイクのファイルには触らない (ヘッダーは、写す先にだけ書く)。
///
/// # Errors
///
/// [`prepare_import`] と同じ。
pub fn prepare_take<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    sound: Sound,
    name: &str,
) -> Result<(AssetSource, Ready<F>), FileError> {
    let original = Original::of_take(sound, PathBuf::from(name))?;
    let (content, ready) = copied(task, folder, held, &original, |_| Ok(Wrong::Refuse))?;
    Ok((original.source(content)?, ready))
}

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
