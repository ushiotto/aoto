//! 作った音 (書き出したトラックなど) を、アセットにする準備。

use std::collections::BTreeSet;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use aoto_audiofile::{Format, WavWriter};
use aoto_core::{AssetSource, MAX_ASSET_BYTES};

use super::held::Held;
use super::original::source;
use super::ready::Ready;
use super::writing::{changed, Writing, Wrong};
use super::{AssetError, AssetFolder, Task};
use crate::progress::Part;
use crate::save::WriteLock;
use crate::temporary::{Draft, Own};
use crate::{FileError, Files};

/// 作る音のチャンネルの数。
const MADE_CHANNELS: u16 = 2;

/// 書きかけに書く口。手放すと、書きかけは消える ([`Writing`])。
struct Pen<F: Files>(Writing<F>);

impl<F: Files> Writing<F> {
    /// 書きかけを 1 つ作って、書き手ごと、書く口にする。
    fn into_pen(mut self) -> Result<Pen<F>, FileError> {
        let number = self.made;
        self.made = number.saturating_add(1);
        let (files, place, lock) = (&self.files, &self.place, &self.lock);
        let io = FileError::io_at_owned(place.dir().path().to_owned());
        let created = Draft::create(files, place.dir(), place.name(), 0o666, number);
        let draft = self.draft.insert(created.map_err(io)?);
        let noted = WriteLock::note(lock, files, place, &mut self.notes, draft);
        noted.map_err(FileError::io(place.dir().path()))?;
        Ok(Pen(self))
    }
}

impl<F: Files> Pen<F> {
    fn draft(&self) -> std::io::Result<&Draft> {
        let draft = self.0.draft.as_ref();
        draft.ok_or_else(|| std::io::Error::other("the file is already closed"))
    }
}

impl<F: Files> Write for Pen<F> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.draft()?;
        if let Some(draft) = &mut self.0.draft {
            draft.write(&self.0.files, bytes)?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<F: Files> Seek for Pen<F> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.draft()?.file().seek(to)
    }
}

/// 作っている途中の音 ([`prepare_made`])。
///
/// フォルダを開く (なければ作る) のは、はじめて 0 でない音が来たとき。それまでの無音は、数えておいて、そこで書く。
/// だから、終わりまで無音だったと分かって断るときには、フォルダも、排他のファイルも、できていない。
/// (できたものを消して戻すのでは、足りない: 排他のファイルを消すと、それを待っている別の aoto が、消えたものを排他する。)
pub struct Making<'a, F: Files> {
    // 手放す順: 書きかけと排他、押さえ。
    writer: Option<WavWriter<Pen<F>>>,
    held: Held,
    /// まだ開いていなければ、開くのに要るもの。
    task: Option<Task<'a, F>>,
    folder: &'a AssetFolder,
    rate: u32,
    /// まだ書いていない、先頭の無音 (チャンネルごとに数えた値の数)。
    silent: usize,
    shown: PathBuf,
    part: Part<'a>,
}

impl<F: Files> Making<'_, F> {
    /// 続きの音 (ステレオ interleaved) を書く。先頭の無音の `-0.0` は、`0.0` になる。
    ///
    /// # Errors
    ///
    /// フォルダを開けないとき、排他を取れないとき、書けないとき、やめると言われたとき。
    pub fn write(&mut self, samples: &[f32]) -> Result<(), FileError> {
        self.pass()?;
        if self.writer.is_none() && samples.iter().all(|x| *x == 0.0) {
            self.silent = self.silent.saturating_add(samples.len());
        } else {
            self.open()?;
            self.put(samples)?;
        }
        self.part.advance(size_of_val(samples) as u64);
        Ok(())
    }

    /// まだ何も書かないところで、やめると言われたかを見る。
    ///
    /// # Errors
    ///
    /// やめると言われたとき。
    pub fn pass(&self) -> Result<(), FileError> {
        self.part.check().map_err(FileError::io(&self.shown))
    }

    /// まだなら、フォルダを開いて、書きかけを作り、先頭の無音を書く。
    fn open(&mut self) -> Result<(), FileError> {
        let Some(task) = self.task.take() else {
            return Ok(());
        };
        let pen = Writing::begin(task, self.folder, &mut self.held)?.into_pen()?;
        let draft = pen.draft().map_err(FileError::io(&self.shown))?;
        self.shown = pen.0.dir().shown(draft.name());
        let writer = WavWriter::new(pen, MADE_CHANNELS, self.rate, Format::F32);
        self.writer = Some(writer.map_err(|error| unwritten(&self.shown, error))?);
        let zeros = [0.0; 1024];
        while self.silent > 0 {
            self.pass()?;
            let now = zeros.split_at(self.silent.min(zeros.len())).0;
            self.put(now)?;
            self.silent -= now.len();
        }
        Ok(())
    }

    fn put(&mut self, samples: &[f32]) -> Result<(), FileError> {
        let failed = || std::io::Error::other("the file could not be made");
        let written = match &mut self.writer {
            Some(writer) => writer.write(samples),
            None => Err(aoto_audiofile::Error::Io(failed())),
        };
        written.map_err(|error| unwritten(&self.shown, error))
    }

    /// 書き終えて、ヘッダーに長さを書く。
    fn finish(mut self) -> Result<(Writing<F>, Held), FileError> {
        self.open()?;
        let failed = || changed(self.shown.clone());
        let pen = self.writer.take().ok_or_else(failed)?.finish();
        let pen = pen.map_err(|error| unwritten(&self.shown, error))?;
        Ok((pen.0, self.held))
    }
}

fn unwritten(shown: &Path, error: aoto_audiofile::Error) -> FileError {
    let error = match error {
        aoto_audiofile::Error::Io(error) => error,
        other => std::io::Error::other(other),
    };
    FileError::io(shown)(error)
}

/// `fill` の作る音 (ステレオ、32-bit float、多くても `most` フレーム) を、`folder` のアセットにする準備をする。`name` は、参照に書く名前。
/// 進み具合の合計は、書くのと読み直すのとで、音の大きさの 2 つぶん。
///
/// # Errors
///
/// アセットの上限を超える長さのとき ([`AssetError::TooLarge`]。`fill` は呼ばない)、`fill` が失敗したとき、書けないとき、排他を取れないとき、
/// やめると言われたとき。どの場合も、書きかけも、中身の名前のファイルも、増えていない。0 でない音を書く前に失敗したのなら、
/// フォルダもできていない ([`Making`])。
pub fn prepare_made<F: Files, E: From<FileError>>(
    task: Task<'_, F>,
    folder: &AssetFolder,
    held: Held,
    (name, rate, most): (&str, u32, u64),
    fill: impl FnOnce(&mut Making<'_, F>) -> Result<(), E>,
) -> Result<(AssetSource, Ready<F>), E> {
    let bytes = most.saturating_mul(u64::from(MADE_CHANNELS) * 4);
    let whole = Format::F32.file_bytes(MADE_CHANNELS, most);
    if !whole.is_ok_and(|whole| whole <= MAX_ASSET_BYTES) {
        let path = PathBuf::from(name);
        return Err(FileError::from(AssetError::TooLarge { path, bytes }).into());
    }
    let progress = task.progress;
    // もとの音を先に読んだのなら、そのぶんは済んでいる。
    let done = progress.bytes().0;
    progress.expect(done.saturating_add(bytes.saturating_mul(2)));
    let mut making = Making {
        writer: None,
        held,
        task: Some(task),
        folder,
        rate,
        silent: 0,
        shown: folder.path(),
        part: progress.part(bytes),
    };
    fill(&mut making)?;
    let (mut writing, held) = making.finish()?;
    let (sealed, content, facts) = writing.close(&progress.part(bytes))?;
    let source = source(Path::new(name), facts, content)?;
    let there = writing.examine(&content, &progress.part(0))?;
    let piece = writing.piece(content, Some(sealed), there, Wrong::Refuse)?;
    let ready = Ready {
        writing: Some(writing),
        pieces: vec![piece],
        left: Vec::new(),
        asked: BTreeSet::from([content]),
        held,
    };
    Ok((source, ready))
}
