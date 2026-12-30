//! 写すもとの音声ファイル: 開いて、ヘッダーと大きさを確かめ、写しているあいだに変わらなかったかを見る。

use std::fs::{File, Metadata};
use std::io::{BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use aoto_audiofile::{Encoding, WavReader};
use aoto_core::{AssetSource, Identity, MAX_ASSET_BYTES, MAX_ASSET_NAME_BYTES};

use super::AssetError;
use crate::dir::{Dir, Found};
use crate::identity::Stamp;
use crate::progress::{Metered, Part, Progress};
use crate::sounds::Token;
use crate::takes::Sound;
use crate::{FileError, Files};

/// WAV のヘッダーから読んだこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) channels: u16,
    pub(crate) sample_rate: u32,
    pub(crate) frames: u64,
}

/// 長さ `length` の `input` が、取り込めるファイルか。断る理由は、取り込み ([`super::prepare_import`]) と同じ。
pub(crate) fn examine(
    input: impl Read + Seek,
    path: &Path,
    length: u64,
) -> Result<Facts, FileError> {
    if length > MAX_ASSET_BYTES {
        return Err(AssetError::TooLarge {
            path: path.to_owned(),
            bytes: length,
        }
        .into());
    }
    let facts = inspect(input, path)?;
    source(path, facts, Identity::from_digest(length, [0; 32]))?;
    Ok(facts)
}

/// `path` のファイルの、参照に書く中身。範囲の外なら断る。
pub(super) fn source(
    path: &Path,
    facts: Facts,
    content: Identity,
) -> Result<AssetSource, FileError> {
    let source = AssetSource {
        name: display_name(path),
        content,
        channels: facts.channels,
        sample_rate: facts.sample_rate,
        frames: facts.frames,
    };
    let out_of_range = |error: aoto_core::CommandError| AssetError::OutOfRange {
        path: path.to_owned(),
        problem: error.to_string(),
    };
    source.check().map_err(out_of_range)?;
    Ok(source)
}

/// ヘッダーを読む。読む量は、ファイルの大きさによらず上限つき ([`WavReader::new`])。
pub(super) fn inspect(file: impl Read + Seek, path: &Path) -> Result<Facts, FileError> {
    let broken = || AssetError::Broken {
        path: path.to_owned(),
    };
    // ヘッダーのチャンクを飛び越えるたびに読み直すので、先読みは小さくする。
    let wav = WavReader::new(BufReader::with_capacity(64, file)).map_err(|error| match error {
        aoto_audiofile::Error::Io(error) if error.kind() != std::io::ErrorKind::UnexpectedEof => {
            FileError::io(path)(error)
        }
        aoto_audiofile::Error::Unsupported => AssetError::Unsupported {
            path: path.to_owned(),
        }
        .into(),
        _ => broken().into(),
    })?;
    if !matches!(
        wav.encoding(),
        Encoding::Int(16 | 24 | 32) | Encoding::Float(32)
    ) {
        return Err(AssetError::Unsupported {
            path: path.to_owned(),
        }
        .into());
    }
    Ok(Facts {
        channels: wav.channels(),
        sample_rate: wav.sample_rate(),
        frames: wav.frames(),
    })
}

/// ヘッダーを読むあいだも、読み終えたことを伝え、やめると言われたら止まる `file`。
struct Header<'a> {
    progress: &'a Progress,
    file: &'a File,
}

impl Read for Header<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.progress.is_cancelled() {
            return Err(std::io::Error::other("cancelled"));
        }
        let mut file = self.file;
        let read = file.read(buffer);
        self.progress.answer();
        read
    }
}

impl Seek for Header<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let mut file = self.file;
        file.seek(to)
    }
}

/// 取り込むファイル。開いて、ヘッダーと大きさを確かめてある。
pub(crate) struct Original {
    pub(super) file: File,
    pub(super) path: PathBuf,
    found: Metadata,
    pub(super) facts: Facts,
    /// ファイルの前に付けるヘッダーと、ファイルから写す長さ ([`super::writing::Input`])。ふつうの取り込みでは、空と、全部。
    pub(super) head: Vec<u8>,
    pub(super) limit: u64,
    /// 写したものの長さ。
    pub(super) length: u64,
}

impl Original {
    pub(crate) fn open(progress: &Progress, path: &Path) -> Result<Self, FileError> {
        let file = crate::dir::open_to_read(path).map_err(FileError::io(path))?;
        let found = file.metadata().map_err(FileError::io(path))?;
        Self::of_file(progress, file, found, path)
    }

    /// 索引で見つけた音。写す・読むのは、開いて、しるしと比べたファイルそのもの。
    pub(crate) fn listed(
        progress: &Progress,
        path: &Path,
        seen: &Token,
    ) -> Result<Self, FileError> {
        let (file, found) = open_listed(path, seen)?;
        Self::of_file(progress, file, found, path)
    }

    /// 開いてある `file` と、そのとき見た `found`。写し終えたあとで、この `found` のままかを確かめる
    /// ([`Original::is_untouched`]) ので、ここで見直さない。`path` は、断るときに言う場所。
    pub(super) fn of_file(
        progress: &Progress,
        file: File,
        found: Metadata,
        path: &Path,
    ) -> Result<Self, FileError> {
        if !found.is_file() {
            return Err(AssetError::NotAFile {
                path: path.to_owned(),
            }
            .into());
        }
        if found.len() > MAX_ASSET_BYTES {
            return Err(AssetError::TooLarge {
                path: path.to_owned(),
                bytes: found.len(),
            }
            .into());
        }
        let facts = inspect(
            Header {
                progress,
                file: &file,
            },
            path,
        )?;
        let length = found.len();
        let original = Self {
            file,
            path: path.to_owned(),
            found,
            facts,
            head: Vec::new(),
            limit: u64::MAX,
            length,
        };
        original.check_range()?;
        Ok(original)
    }

    /// テイクの音 `sound` の、頭から `sound.frames` フレーム。`shown` は、参照に書く名前と、断るときに言う場所。
    pub(super) fn of_take(sound: Sound, shown: PathBuf) -> Result<Self, FileError> {
        let Sound {
            file,
            channels,
            rate,
            frames,
        } = sound;
        let io = || FileError::io(&shown);
        let found = file.metadata().map_err(io())?;
        let limit = frames.saturating_mul(u64::from(channels) * 4);
        let too_large = |bytes| AssetError::TooLarge {
            path: shown.clone(),
            bytes,
        };
        let head = u32::try_from(limit)
            .ok()
            .and_then(|bytes| {
                aoto_audiofile::header(channels, rate, aoto_audiofile::Format::F32, bytes).ok()
            })
            .ok_or_else(|| too_large(limit))?;
        let length = limit.saturating_add(head.len() as u64);
        if length > MAX_ASSET_BYTES {
            return Err(too_large(length).into());
        }
        let original = Self {
            file,
            found,
            facts: Facts {
                channels,
                sample_rate: rate,
                frames,
            },
            path: shown,
            head,
            limit,
            length,
        };
        original.check_range()?;
        Ok(original)
    }

    /// 指紋はまだないので、長さだけを入れて、範囲を確かめる。
    fn check_range(&self) -> Result<(), FileError> {
        self.source(Identity::from_digest(self.length, [0; 32]))
            .map(drop)
    }

    pub(super) fn source(&self, content: Identity) -> Result<AssetSource, FileError> {
        source(&self.path, self.facts, content)
    }

    pub(super) fn changed(&self) -> FileError {
        AssetError::SourceChanged {
            path: self.path.clone(),
        }
        .into()
    }

    /// 頼まれた場所。
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    /// チャンネル数、サンプリングレート、長さ (フレーム)。
    pub(crate) fn shape(&self) -> (u16, u32, u64) {
        let facts = &self.facts;
        (facts.channels, facts.sample_rate, facts.frames)
    }

    /// 頭から読む読み手。読んだぶんだけ `part` を進める。
    pub(crate) fn reader<'a, F: Files + ?Sized>(
        &self,
        files: &'a F,
        part: &'a Part<'a>,
    ) -> Result<impl Read + Seek + 'a, FileError> {
        let io = || FileError::io(&self.path);
        let mut file = self.file.try_clone().map_err(io())?;
        file.rewind().map_err(io())?;
        let metered = Metered::new(files, file, part);
        Ok(BufReader::with_capacity(64 * 1024, metered))
    }

    /// 開いてから、書き換えられていないか (大きさ・更新時刻・状態の変更時刻)。
    pub(crate) fn is_untouched(&self) -> std::io::Result<bool> {
        Ok(Stamp::of(&self.file.metadata()?) == Stamp::of(&self.found))
    }
}

/// 索引で見つけた音 `path` を開く。しるし `seen` のファイルでなければ、その理由で断る。
fn open_listed(path: &Path, seen: &Token) -> Result<(File, Metadata), FileError> {
    let gone = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => AssetError::SoundGone {
            path: path.to_owned(),
        }
        .into(),
        _ => FileError::io(path)(error),
    };
    // 索引にあるのは、リンクをたどり終えた場所。同じファイルを、リンクを通って指していてもよい。
    let real = std::fs::canonicalize(path).map_err(gone)?;
    let changed = || AssetError::SoundChanged {
        path: path.to_owned(),
    };
    let (Some(folder), Some(name)) = (real.parent(), real.file_name()) else {
        return Err(changed().into());
    };
    // たどり終えたあとで途中がリンクに替わっていたら、開かない。
    let folder = Dir::open_whole(folder).map_err(gone)?;
    let away = || AssetError::SoundNotDownloaded {
        path: path.to_owned(),
    };
    if folder.is_dataless(name).map_err(FileError::io(path))? {
        return Err(away().into());
    }
    let (file, found) = match folder.find(name, None).map_err(gone)? {
        Found::File(file, found) => (file, found),
        Found::Missing => return Err(gone(ErrorKind::NotFound.into())),
        Found::Other(_) => return Err(changed().into()),
    };
    if crate::dir::flags(&found) & crate::dir::DATALESS != 0 {
        return Err(away().into());
    }
    if Token::of(&real, &Stamp::of(&found)) != *seen {
        return Err(changed().into());
    }
    Ok((file, found))
}

/// `path` が、いまも、しるし `seen` のファイルか。読み始めるときと同じように場所からたどり直すので、開いたファイルがよそへ動いたことも分かる。
///
/// # Errors
///
/// なくなった・替わった・手元にないなら、その理由。
pub(crate) fn still_listed(path: &Path, seen: &Token) -> Result<(), FileError> {
    open_listed(path, seen).map(drop)
}

/// 表示する名前: もとのファイルの名前。長すぎれば、文字の境目で切る。
fn display_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let mut name = name.to_string_lossy().into_owned();
    while name.len() > MAX_ASSET_NAME_BYTES {
        name.pop();
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 取り込みが最後に見比べるのは、しるしと比べたときの見た目。比べたすぐあとに書き換えられても、気づく。
    #[test]
    fn what_was_compared_is_what_the_copy_is_checked_against() {
        let dir = std::env::temp_dir().join(format!("aoto-seen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("a.wav");
        let wav = |frames: u8| {
            let mut wav = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0".to_vec();
            wav[4] += frames * 2;
            wav[40] = frames * 2;
            wav.resize(wav.len() + usize::from(frames) * 2, 7);
            wav
        };
        std::fs::write(&path, wav(48)).expect("write");
        let file = File::open(&path).expect("open");
        let compared = file.metadata().expect("look");
        std::fs::write(&path, wav(96)).expect("rewrite");
        let untouched = Original::of_file(&Progress::default(), file, compared, &path)
            .is_ok_and(|it| it.is_untouched().expect("look"));
        std::fs::remove_dir_all(&dir).expect("remove");
        assert!(!untouched, "書き換えられたあとの見た目を、もとにした");
    }
}
