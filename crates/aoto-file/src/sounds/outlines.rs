//! まだ取り込んでいない音の波形の絵。
//!
//! 絵の作り方は、プロジェクトの音と同じ ([`aoto_pcm::Outliner`])。違うのは、控えがあること ([`super::kept`]): プロジェクトの音は、
//! 読み込んだものがメモリにあるあいだ絵も一緒にあるが、利用者の音は読み込まないので、控えなければ、見るたびに終わりまで読む。

use std::path::PathBuf;

use aoto_pcm::{Outliner, OUTLINE_POINTS};

use super::kept::Shelf;
use super::Token;
use crate::assets::{still_listed, Original, Task};
use crate::own::{Own, OwnError};
use crate::samples::each_block;
use crate::{AssetError, FileError, Files};

/// 絵の控え。中身は、点ごとに、最小と最大。絵の作り方を変えたら、頭の版を上げる (忘れれば `versions.rs` が落ちる)。
pub(super) const OUTLINES: Shelf = Shelf {
    name: "outlines",
    head: b"aoto-sound-outlines 1\n",
    ours: |head| head.starts_with(b"aoto-sound-outlines "),
    unit: 4,
    most: OUTLINE_POINTS,
};

/// 音 1 つの、波形の絵。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    /// チャンネル数、サンプリングレート、長さ (フレーム)。
    pub shape: (u16, u32, u64),
    /// 長さを等分した区間ごとの、最小と最大 ([`aoto_pcm::Pcm::outline`] と同じもの)。
    pub points: Vec<[i16; 2]>,
    /// 絵を控えられなかったなら、その理由。次に見るときも、音を終わりまで読む。
    pub not_kept: Option<String>,
}

/// `sound` の絵。控えがあれば、それ。なければ作って控える。
///
/// # Errors
///
/// 音を読めないとき、読んでいるあいだに変わったとき、やめると言われたとき。
pub(super) fn outline<F: Files>(
    task: &Task<'_, F>,
    sound: &Original,
    seen: &Token,
    index: &Own,
    folders: &[PathBuf],
) -> Result<Outline, OwnError> {
    let shape = sound.shape();
    if let Some(kept) = OUTLINES.find(task, index, seen) {
        let points = kept.as_chunks::<4>().0.iter();
        return Ok(Outline {
            shape,
            points: points
                .map(|[a, b, c, d]| [i16::from_le_bytes([*a, *b]), i16::from_le_bytes([*c, *d])])
                .collect(),
            not_kept: None,
        });
    }
    let (channels, _, frames) = shape;
    let mut outliner = Outliner::new(frames, channels);
    listen(task, sound, seen, |samples| {
        if let Some(outliner) = &mut outliner {
            outliner.push(samples);
        }
    })?;
    let points = outliner.and_then(Outliner::finish);
    let points = points.ok_or_else(|| FileError::from(broken(sound)))?;
    let not_kept = OUTLINES.keep(task, index, folders, seen, encode(&points))?;
    Ok(Outline {
        shape,
        points,
        not_kept,
    })
}

pub(super) fn encode(points: &[[i16; 2]]) -> Vec<u8> {
    let values = points.as_flattened().iter();
    values.flat_map(|value| value.to_le_bytes()).collect()
}

fn broken(sound: &Original) -> AssetError {
    AssetError::Broken {
        path: sound.path().to_owned(),
    }
}

/// 音を頭から 1 度だけ読んで、`each` に渡す。持つのは、ひとかたまりだけ。
///
/// # Errors
///
/// 音を読めないとき、読んでいるあいだに変わったとき、やめると言われたとき。
pub(super) fn listen<F: Files>(
    task: &Task<'_, F>,
    sound: &Original,
    seen: &Token,
    each: impl FnMut(&[f64]),
) -> Result<(), OwnError> {
    let path = sound.path();
    let progress = task.progress;
    progress.expect(sound.length());
    let part = progress.part(sound.length());
    let input = sound.reader(&task.files, &part)?;
    let read = aoto_audiofile::WavReader::forward(input).and_then(|wav| each_block(wav, each));
    if progress.is_cancelled() {
        return Err(OwnError::Cancelled);
    }
    // 途中で変わったための失敗を、音のせいにしない。
    still_listed(path, seen)?;
    match read {
        Ok(_) => Ok(()),
        Err(aoto_audiofile::Error::Io(error))
            if error.kind() != std::io::ErrorKind::UnexpectedEof =>
        {
            Err(FileError::io(path)(error).into())
        }
        Err(_) => Err(FileError::from(broken(sound)).into()),
    }
}
