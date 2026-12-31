//! ほかのフォルダのアセットを、中身を確かめながら写す準備。

use std::collections::BTreeSet;
use std::ffi::OsString;

use aoto_core::{asset_file_name, AssetSource, Identity};

use super::held::Held;
use super::original::Original;
use super::ready::Ready;
use super::writing::{Writing, Wrong};
use super::{total_bytes, AssetError, AssetFolder, Task};
use crate::dir::Found;
use crate::identity::Stamp;
use crate::progress::Progress;
use crate::temporary::Sealed;
use crate::{FileError, Files};

/// 音のファイルを読んで分かったこと。読んだところより先のことは、言わない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// ヘッダーが使えないので、そこでやめた。その先は読んでいない。
    BadHeader,
    /// 終わりまで読んだ。言われた中身ではなかった。
    WrongContent,
    /// 終わりまで読んだ。言われた中身だった。
    RightContent,
}

/// 読んだファイルの見た目と、分かったこと。作るのは、読んだところ ([`copy_all_and_judge`]) だけ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Judged {
    stamp: Stamp,
    verdict: Verdict,
}

impl Judged {
    /// いまの見た目が `now` のファイルについて、言えること。読んだときのままでなければ、ない。
    pub(crate) fn of(&self, now: &Stamp) -> Option<Verdict> {
        (self.stamp == *now).then_some(self.verdict)
    }
}

/// アセット `wanted` を `from` から `to` に写す準備をする (プロジェクトとライブラリの間)。返すのは、参照に書く中身。
/// 中身の指紋が合わなければ写さない: プリセットが、違う音を鳴らすことはない。
/// 行き先の名前に違うファイルがあれば、確定のときに、消さずによける。
///
/// # Errors
///
/// [`super::prepare_import`] と同じ。音がない・書き換えられているとき ([`AssetError::NoSound`])。
pub fn prepare_copy<F: Files>(
    task: Task<'_, F>,
    from: &AssetFolder,
    to: &AssetFolder,
    held: Held,
    wanted: &AssetSource,
) -> Result<(AssetSource, Ready<F>), FileError> {
    let (mut sources, ready) =
        copy_all_and_judge(task, from, to, held, &[wanted], &mut Vec::new())?;
    let source = sources.pop();
    let source = source.ok_or_else(|| lost(wanted, from, "it was not read"))?;
    Ok((source, ready))
}

/// [`prepare_copy`] を、いくつもの音に。1 つの排他の中で写し、確定もまとめて 1 度: 名前は、どれも付くか、どれも付かない。
/// もとのファイルは 1 つずつ開く。返す中身は、`wanted` の順 (同じ中身は、2 度書かない)。
///
/// 読んで分かったことは、断るときも、`judged` に入れる。
pub(crate) fn copy_all_and_judge<F: Files>(
    task: Task<'_, F>,
    from: &AssetFolder,
    to: &AssetFolder,
    mut held: Held,
    wanted: &[&AssetSource],
    judged: &mut Vec<(Identity, Judged)>,
) -> Result<(Vec<AssetSource>, Ready<F>), FileError> {
    let progress = task.progress;
    let asked: BTreeSet<Identity> = wanted.iter().map(|own| own.content).collect();
    progress.expect(total_bytes(&asked));
    let (mut task, mut writing) = (Some(task), None);
    let (mut sources, mut pieces) = (Vec::new(), Vec::new());
    for wanted in wanted {
        let lost = |reason: &str| lost(wanted, from, reason);
        let files = match (&writing, &task) {
            (Some(Writing { files, .. }), _) | (None, Some(Task { files, .. })) => files,
            (None, None) => return Err(lost("it was not read").into()),
        };
        let (original, stamp) = open_wanted(files, progress, from, wanted, judged)?;
        // 1 つめを確かめるまで、フォルダも作らない。
        let writing = match (&mut writing, task.take()) {
            (Some(writing), _) => writing,
            (none, Some(task)) => none.insert(Writing::begin(task, to, &mut held)?),
            (None, None) => return Err(lost("it was not read").into()),
        };
        let part = progress.part(original.length);
        let (sealed, content) = writing.copy_original(&original, &part)?;
        let right = content == wanted.content;
        let verdict = if right {
            Verdict::RightContent
        } else {
            Verdict::WrongContent
        };
        judged.push((wanted.content, Judged { stamp, verdict }));
        if !right {
            return Err(lost("its content was changed").into());
        }
        let there = writing.examine(&content, &part)?;
        pieces.push(writing.piece(content, Some(sealed), there, Wrong::SetAside)?);
        sources.push(AssetSource {
            name: wanted.name.clone(),
            ..original.source(content)?
        });
    }
    let ready = Ready {
        writing,
        pieces,
        left: Vec::new(),
        asked,
        held,
    };
    Ok((sources, ready))
}

/// `wanted` を `from` から渡せない理由。
fn lost(wanted: &AssetSource, from: &AssetFolder, reason: &str) -> AssetError {
    AssetError::NoSound {
        name: wanted.name.clone(),
        path: from.path(),
        reason: reason.to_owned(),
    }
}

/// `from` にある `wanted` のファイル。ヘッダーまで読む。
fn open_wanted(
    files: &(impl Files + ?Sized),
    progress: &Progress,
    from: &AssetFolder,
    wanted: &AssetSource,
    judged: &mut Vec<(Identity, Judged)>,
) -> Result<(Original, Stamp), FileError> {
    let name = OsString::from(asset_file_name(&wanted.content));
    let shown = from.path().join(&name);
    let found = match from.open(files)? {
        Some(dir) => dir.find(&name, None).map_err(FileError::io(&shown))?,
        None => Found::Missing,
    };
    let (file, found) = match found {
        Found::File(file, found) => (file, found),
        Found::Missing => return Err(lost(wanted, from, "it is not there").into()),
        Found::Other(what) => return Err(lost(wanted, from, &format!("it is {what}")).into()),
    };
    let stamp = Stamp::of(&found);
    let original = Original::of_file(progress, file, found, &shown).inspect_err(|error| {
        if let FileError::Asset(
            AssetError::Broken { .. }
            | AssetError::Unsupported { .. }
            | AssetError::OutOfRange { .. },
        ) = error
        {
            let verdict = Verdict::BadHeader;
            judged.push((wanted.content, Judged { stamp, verdict }));
        }
    })?;
    Ok((original, stamp))
}

/// `original` を `folder` に写し、名前を付けるばかりにする。`accept` は、写した中身を受け付けるかを決める。
pub(super) fn copied<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    original: &Original,
    accept: impl FnOnce(&Identity) -> Result<Wrong, FileError>,
) -> Result<(Identity, Ready<F>), FileError> {
    let accept = |_: &_, _: &_, content: &_| accept(content);
    copied_and_read(task, folder, held, original, 0, accept)
}

/// [`copied`] と同じ。`accept` は、写した書きかけを `more` バイト読んでよい。
pub(super) fn copied_and_read<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    mut held: Held,
    original: &Original,
    more: u64,
    accept: impl FnOnce(&Writing<F>, &Sealed, &Identity) -> Result<Wrong, FileError>,
) -> Result<(Identity, Ready<F>), FileError> {
    let progress = task.progress;
    progress.expect(original.length.saturating_add(more));
    let mut writing = Writing::begin(task, folder, &mut held)?;
    let part = progress.part(original.length);
    let (sealed, content) = writing.copy_original(original, &part)?;
    let wrong = accept(&writing, &sealed, &content)?;
    let there = writing.examine(&content, &part)?;
    let piece = writing.piece(content, Some(sealed), there, wrong)?;
    let ready = Ready {
        writing: Some(writing),
        pieces: vec![piece],
        left: Vec::new(),
        asked: BTreeSet::from([content]),
        held,
    };
    Ok((content, ready))
}
