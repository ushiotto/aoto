//! 見失ったアセットを見つけたファイルで埋める準備と、保存や復旧で、使うものを別のフォルダへ持っていく準備。

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::path::Path;

use aoto_core::{asset_file_name, AssetSource, Identity};

use super::copying::copied;
use super::held::Held;
use super::original::Original;
use super::ready::Ready;
use super::writing::{Input, There, Writing, Wrong};
use super::{total_bytes, AssetCheck, AssetError, AssetFolder, Depth, LeftFile, Task};
use crate::dir::{is_exhausted, Dir, Found, Look};
use crate::{quarantine, FileError, Files};

/// [`prepare_locate`] の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// 探していた中身だった。参照は変わらない。
    Found,
    /// 違う中身だったが、それに替えると言われていた。確定したら、参照を、これに替える。
    Replacement(AssetSource),
}

/// なくなった (書き換えられた) アセット `wanted` を、`path` のファイルから戻す準備をする。
///
/// 中身が同じファイルだけを受け付ける。違う中身は、`replace` のときだけ、新しいアセットとして取り込む。
/// 中身の名前に違うファイルがあれば、確定のときに、消さずによける。フォルダがあれば、触らずに断る。
///
/// # Errors
///
/// [`super::prepare_import`] と同じ。中身が違うのに `replace` でないとき ([`AssetError::Different`])。
pub fn prepare_locate<F: Files>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    path: &Path,
    wanted: &Identity,
    replace: bool,
) -> Result<(Located, Ready<F>), FileError> {
    let original = Original::open(task.progress, path)?;
    let accept = |found: &Identity| {
        if found == wanted || replace {
            return Ok(Wrong::SetAside);
        }
        Err(AssetError::Different {
            path: path.to_owned(),
            expected: *wanted,
            found: *found,
        }
        .into())
    };
    let (content, ready) = copied(task, folder, held, &original, accept)?;
    let located = if content == *wanted {
        Located::Found
    } else {
        Located::Replacement(original.source(content)?)
    };
    Ok((located, ready))
}

/// もとのフォルダの中の、アセットがありうる場所: フォルダそのもの (`None`) と、その隔離 (名前)。
type Spot = Option<OsString>;

/// `source` の `spots` のうち、`content` の名前と長さのファイルがあるところ。1 つもなければ、内側の `Err` に理由。
/// 開かずに見る (中身が合っているかは、写しながら確かめる)。だから、いくつ候補があっても、開けるファイルの数を使わない。
fn candidates<'a>(
    source: &Dir,
    spots: &'a [Spot],
    content: &Identity,
) -> std::io::Result<Result<Vec<&'a Spot>, String>> {
    let name = asset_file_name(content);
    let mut reason = "it is not there".to_owned();
    let mut found = Vec::new();
    for spot in spots {
        let within = Path::new(spot.as_deref().unwrap_or(OsStr::new("."))).join(&name);
        match source.look(within.as_os_str()) {
            Ok(Look::File(it)) if it.bytes() == content.bytes() => found.push(spot),
            Ok(Look::File(_)) => "its content was changed".clone_into(&mut reason),
            Ok(Look::Missing) => {}
            Ok(Look::Other) => "there is something else in its place".clone_into(&mut reason),
            Err(error) if is_exhausted(&error) => return Err(error),
            Err(error) => reason = format!("it cannot be read: {error}"),
        }
    }
    Ok(if found.is_empty() {
        Err(reason)
    } else {
        Ok(found)
    })
}

/// `source` の `spot` にある `content` のファイルを、読むために開く。もうなければ `None`。
fn open_at(source: &Dir, spot: &Spot, content: &Identity) -> std::io::Result<Option<File>> {
    let name = OsString::from(asset_file_name(content));
    let found = match spot {
        None => source.find(&name, None),
        Some(batch) => source
            .enter_exactly(batch)
            .and_then(|batch| batch.find(&name, None)),
    };
    match found {
        Ok(Found::File(file, _)) => Ok(Some(file)),
        Err(error) if is_exhausted(&error) => Err(error),
        _ => Ok(None),
    }
}

/// `contents` を `from` (か、その隔離) から `to` に写す準備をする。保存先が変わるとき、プロジェクトファイルを書く前に呼ぶ。
/// `held` は、`to` を押さえておくもの。
///
/// 確定が返すのは、**写せなかったもの**。返さなかったものは、どれも、名前どおりの中身で `to` にある
/// (写しながら指紋を取ったか、もとからあったものを読んで確かめた)。行き先にもとからあったものも、もとのフォルダにあるか
/// どうかによらず、確定で見た目を確かめ直す: 変わっていれば、プロジェクトファイルは書かれない。
/// ない・書き換えられているものは写さないが、保存は止めない。
/// 中身の名前に**違う中身**があれば、置き換えずに断る
/// (プロジェクトファイルを置き換えてよいと言われていても、それはアセットへの同意ではない)。
///
/// # Errors
///
/// 書けないとき、行き先の名前に違う中身があるとき ([`FileError::Foreign`])、開けるファイルの数が尽きたとき、
/// やめると言われたとき。写し終えていたものも、行き先に残らない。
pub fn prepare_bring<F: Files>(
    task: Task<'_, F>,
    from: &AssetFolder,
    to: &AssetFolder,
    mut held: Held,
    contents: &BTreeSet<Identity>,
) -> Result<Ready<F>, FileError> {
    let behind = |content: &Identity, reason: String| {
        LeftFile::new(OsStr::new(&asset_file_name(content)), reason)
    };
    let nothing = |left: Vec<LeftFile>, held: Held| Ready {
        writing: None,
        pieces: Vec::new(),
        left,
        asked: contents.clone(),
        held,
    };
    if contents.is_empty() {
        return Ok(nothing(Vec::new(), held));
    }
    let source = from.open(&task.files)?;
    if source
        .as_ref()
        .is_some_and(|source| to.is_at(&task.files, source))
    {
        let states = to.check(&task.files, contents, Depth::Quick);
        let missing = contents.iter().zip(states);
        let missing = missing.filter(|(_, state)| *state != AssetCheck::Ok);
        let left = missing.map(|(content, _)| behind(content, "it is not there".to_owned()));
        return Ok(nothing(left.collect(), held));
    }
    let io = || FileError::io_at_owned(from.path());
    let progress = task.progress;
    progress.expect(total_bytes(contents));
    let mut spots: Vec<Spot> = vec![None];
    if let Some(source) = &source {
        let batches = quarantine::batch_names(source).map_err(io())?;
        spots.extend(batches.into_iter().map(Some));
    }
    let mut found = Vec::new();
    for content in contents {
        found.push(match &source {
            Some(source) => candidates(source, &spots, content).map_err(io())?,
            None => Err(format!("{} is not there", from.path().display())),
        });
    }
    if !to.exists(&task.files)? && found.iter().all(Result::is_err) {
        let left = contents.iter().zip(found);
        let left = left.filter_map(|(content, found)| Some(behind(content, found.err()?)));
        return Ok(nothing(left.collect(), held));
    }
    let (mut left, mut pieces) = (Vec::new(), Vec::new());
    let mut writing = Writing::begin(task, to, &mut held)?;
    for (content, found) in contents.iter().zip(found) {
        let part = progress.part(content.bytes());
        let there = writing.examine(content, &part);
        let (there, found) = match (there, found) {
            (Err(FileError::Io { path, source }), Err(reason)) if !is_exhausted(&source) => {
                // もとにもなく、行き先のものも読めない。やめると言われたのでなければ、ないのと同じ。
                part.check().map_err(FileError::io_at_owned(path))?;
                left.push(behind(content, reason));
                continue;
            }
            // もとになくても、行き先にあれば足りている。
            (Ok(there @ There::Same(_)), Err(_)) => (there, Vec::new()),
            (Ok(_), Err(reason)) => {
                left.push(behind(content, reason));
                continue;
            }
            (there, found) => (there?, found.unwrap_or_default()),
        };
        let mut sealed = None;
        if !matches!(there, There::Same(_)) {
            for spot in found {
                let Some(source) = &source else { break };
                let Some(file) = open_at(source, spot, content).map_err(io())? else {
                    continue;
                };
                let input = Input {
                    head: &[],
                    limit: u64::MAX,
                    file,
                    length: content.bytes(),
                    part: &part,
                };
                match writing.copy(input)? {
                    Some((copied, it)) if it == *content => {
                        sealed = Some(copied);
                        break;
                    }
                    Some((copied, _)) => writing.discard(&copied),
                    None => {}
                }
            }
        }
        // 違う中身があるなら、写せたかどうかによらず断る。
        let piece = writing.piece(*content, sealed, there, Wrong::Refuse)?;
        if piece.sealed.is_none() && piece.there == There::Nothing {
            left.push(behind(content, "its content was changed".to_owned()));
        } else {
            pieces.push(piece);
        }
    }
    Ok(Ready {
        writing: Some(writing),
        pieces,
        left,
        asked: contents.clone(),
        held,
    })
}
