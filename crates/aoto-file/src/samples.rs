//! 音声ファイルの中身を読んで、鳴らせる形 ([`Pcm`]) にする。
//!
//! 鳴らすのは、参照が言うとおりのものだけ: 開いたファイル 1 つについて、中身の指紋、ヘッダーの形式と長さ、
//! 読んでいるあいだ変わらなかったことを、すべて確かめる。[`crate::Depth::Quick`] が見るのは長さだけなので、それでは足りない。
//! どれかが違えば、音は返さない (別の音や、混ざった音を鳴らすより、鳴らさずに言う)。

use std::ffi::OsString;
use std::fs::File;
use std::io::BufReader;

use aoto_audiofile::WavReader;
use aoto_core::{asset_file_name, AssetSource, SampleRate};
use aoto_pcm::{Loader, Pcm};

use crate::assets::AssetFolder;
use crate::dir::{is_exhausted, Dir, Found};
use crate::identity::{exactly, Stamp};
use crate::progress::{Metered, Part, Progress};
use crate::Files;

/// 音を読み込めなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unloaded {
    /// ファイルがない。
    #[error("the audio file is missing")]
    Missing,
    /// その名前にあるものが、参照の言う音ではない (書き換えられた、WAV として読めない、長さや形式が違う)。
    #[error("the audio file is not what the project refers to")]
    Damaged,
    /// 読めない (権限がない、装置の失敗、読んでいるあいだに変わった)。
    #[error("the audio file cannot be read")]
    Unreadable,
    /// 音を置くメモリを確保できない。
    #[error("there is not enough memory for the audio file")]
    NoMemory,
    /// やめると言われた。
    #[error("loading was cancelled")]
    Cancelled,
}

impl AssetFolder {
    /// アセット `source` の音を読み込む。長くかかる (中身を 2 度読む: 指紋と、音)。
    ///
    /// # Errors
    ///
    /// 参照が言うとおりの音を、最後まで読めなかったとき。
    pub fn load(
        &self,
        files: &(impl Files + ?Sized),
        source: &AssetSource,
        progress: &Progress,
    ) -> Result<Pcm, Unloaded> {
        let bytes = source.content.bytes();
        progress.expect(bytes.saturating_mul(2));
        let part = progress.part(bytes.saturating_mul(2));
        let loaded = match self.open() {
            Ok(Some(dir)) => load(files, &dir, source, &part),
            Ok(None) => Err(Unloaded::Missing),
            Err(_) => Err(Unloaded::Unreadable),
        };
        // やめたための失敗を、ファイルのせいにしない。
        if progress.is_cancelled() {
            return Err(Unloaded::Cancelled);
        }
        loaded
    }
}

fn load(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    source: &AssetSource,
    part: &Part<'_>,
) -> Result<Pcm, Unloaded> {
    let name = OsString::from(asset_file_name(&source.content));
    let (mut file, found) = match dir.find(&name, None) {
        Ok(Found::File(file, found)) => (file, found),
        Ok(Found::Missing) => return Err(Unloaded::Missing),
        Ok(Found::Other(_)) => return Err(Unloaded::Damaged),
        Err(error) => return Err(unreadable(&error)),
    };
    let before = Stamp::of(&found);
    let content = before.bytes() == source.content.bytes()
        && exactly(
            Metered::new(files, duplicate(&file)?, part),
            source.content.bytes(),
        )
        .map_err(|error| unreadable(&error))?
            == Some(source.content);
    if !content {
        return Err(Unloaded::Damaged);
    }
    std::io::Seek::rewind(&mut file).map_err(|error| unreadable(&error))?;
    let pcm = decode(files, duplicate(&file)?, source, part)?;
    // 指紋を取ってから読み終わるまでに書き換えられていれば、読んだ音は、その指紋のものではない。
    let after = file.metadata().map_err(|error| unreadable(&error))?;
    if before.is_untouched_since(&Stamp::of(&after)) {
        Ok(pcm)
    } else {
        Err(Unloaded::Unreadable)
    }
}

fn duplicate(file: &File) -> Result<File, Unloaded> {
    file.try_clone().map_err(|error| unreadable(&error))
}

/// ファイルのせいではない失敗 (開けるファイルの数が尽きた) も、いまは「読めない」。どちらも、あとで読み直せる。
fn unreadable(error: &std::io::Error) -> Unloaded {
    if !is_exhausted(error) && error.kind() == std::io::ErrorKind::NotFound {
        Unloaded::Missing
    } else {
        Unloaded::Unreadable
    }
}

fn decode(
    files: &(impl Files + ?Sized),
    file: File,
    source: &AssetSource,
    part: &Part<'_>,
) -> Result<Pcm, Unloaded> {
    let failed = |error| match error {
        aoto_audiofile::Error::Io(error) if error.kind() != std::io::ErrorKind::UnexpectedEof => {
            Unloaded::Unreadable
        }
        _ => Unloaded::Damaged,
    };
    let input = BufReader::with_capacity(64 * 1024, Metered::new(files, file, part));
    let mut wav = WavReader::new(input).map_err(failed)?;
    let declared = (wav.channels(), wav.sample_rate(), wav.frames());
    if declared != (source.channels, source.sample_rate, source.frames) {
        return Err(Unloaded::Damaged);
    }
    let rate = SampleRate::new(source.sample_rate).map_err(|_| Unloaded::Damaged)?;
    let mut loader = Loader::new(source.frames, source.channels, rate).ok_or(Unloaded::NoMemory)?;
    // チャンネル交互で読むので、偶数にする。
    let mut block = vec![0.0; 8_192];
    loop {
        let read = wav.read(&mut block).map_err(failed)?;
        match block.get(..read) {
            Some(samples) if read > 0 => loader.push(samples),
            _ => return loader.finish().ok_or(Unloaded::Damaged),
        }
    }
}
