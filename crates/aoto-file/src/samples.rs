//! 音声ファイルの中身を読んで、鳴らせる形 ([`Pcm`]) にする。
//!
//! 鳴らすのは、参照が言うとおりのものだけ: 中身の指紋と、ヘッダーの形式と長さを、すべて確かめる。[`crate::Depth::Quick`] が見るのは
//! 長さだけなので、それでは足りない。どれかが違えば、音は返さない (別の音や、混ざった音を鳴らすより、鳴らさずに言う)。
//!
//! 読むのは頭から 1 度だけで、音にするバイト列そのものの指紋を取る ([`Fingerprinting`]。アセットの検査と同じもの)。
//! 確かめたものと鳴らすものが別になるすきまがないので、読んでいる途中で書き換えられても、時刻や長さから見抜く必要がない。

use std::ffi::OsString;
use std::io::{BufReader, Read};
use std::path::Path;

use aoto_audiofile::WavReader;
use aoto_core::{asset_file_name, AssetSource, SampleRate};
use aoto_pcm::{resident_bytes, Loader, Pcm};

use crate::assets::{AssetError, AssetFolder, Original};
use crate::dir::{is_exhausted, Dir, Found};
use crate::identity::Fingerprinting;
use crate::progress::{Metered, Part, Progress};
use crate::sounds::Token;
use crate::{FileError, Files};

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
    /// アセット `source` の音を読み込む。長くかかる (中身を、終わりまで読む)。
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
        progress.expect(bytes);
        let part = progress.part(bytes);
        let loaded = match self.open(files) {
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
    let (file, found) = match dir.find(&name, None) {
        Ok(Found::File(file, found)) => (file, found),
        Ok(Found::Missing) => return Err(Unloaded::Missing),
        Ok(Found::Other(_)) => return Err(Unloaded::Damaged),
        Err(error) => return Err(unreadable(&error)),
    };
    if found.len() != source.content.bytes() {
        return Err(Unloaded::Damaged);
    }
    decode(Metered::new(files, file, part), source)
}

/// ファイルのせいではない失敗 (開けるファイルの数が尽きた) も、いまは「読めない」。どちらも、あとで読み直せる。
fn unreadable(error: &std::io::Error) -> Unloaded {
    if !is_exhausted(error) && error.kind() == std::io::ErrorKind::NotFound {
        Unloaded::Missing
    } else {
        Unloaded::Unreadable
    }
}

/// `file` を頭から 1 度だけ読んで、音にする。渡すのは、読んだバイト列の指紋が、参照のものだったときだけ。
fn decode(file: impl Read, source: &AssetSource) -> Result<Pcm, Unloaded> {
    let failed = |error| match error {
        aoto_audiofile::Error::Io(error) if error.kind() != std::io::ErrorKind::UnexpectedEof => {
            Unloaded::Unreadable
        }
        _ => Unloaded::Damaged,
    };
    let bytes = Fingerprinting::new(file, source.content.bytes());
    let input = BufReader::with_capacity(64 * 1024, bytes);
    let wav = WavReader::forward(input).map_err(failed)?;
    let declared = (wav.channels(), wav.sample_rate(), wav.frames());
    if declared != (source.channels, source.sample_rate, source.frames) {
        return Err(Unloaded::Damaged);
    }
    let rate = SampleRate::new(source.sample_rate).map_err(|_| Unloaded::Damaged)?;
    let mut loader = Loader::new(source.frames, source.channels, rate).ok_or(Unloaded::NoMemory)?;
    let input = each_block(wav, |samples| loader.push(samples)).map_err(failed)?;
    let bytes = input.into_inner();
    if bytes.finish().map_err(|error| unreadable(&error))? != Some(source.content) {
        return Err(Unloaded::Damaged);
    }
    loader.finish().ok_or(Unloaded::Damaged)
}

/// プロジェクトの外の、読んだ音。
pub struct LooseSound {
    pub name: String,
    pub sound: Pcm,
    /// 読んだファイルのしるし。次に `seen` として渡すと、同じ中身のときだけ読む。
    pub seen: Option<Token>,
}

/// プロジェクトの外の WAV `path` を、名前と一緒に読む。長くかかる。`seen` があれば、索引で見つけた音のしるし。`most` バイトのメモリに
/// 入らないか、確保できなければ、`None`。
///
/// # Errors
///
/// 取り込めないファイルのとき、読めないとき、読んでいるあいだに変わったとき、やめると言われたとき。
pub fn read_sound(
    files: &(impl Files + ?Sized),
    progress: &Progress,
    path: &Path,
    seen: Option<&Token>,
    most: u64,
) -> Result<Option<LooseSound>, FileError> {
    let original = match seen {
        Some(seen) => Original::listed(progress, path, seen)?,
        None => Original::open(progress, path)?,
    };
    let (channels, rate, frames) = original.shape();
    let broken = || AssetError::Broken {
        path: path.to_owned(),
    };
    let rate = SampleRate::new(rate).map_err(|_| broken())?;
    let room = resident_bytes(frames, channels) <= most;
    let Some(mut loader) = room.then(|| Loader::new(frames, channels, rate)).flatten() else {
        return Ok(None);
    };
    progress.expect(original.length());
    let part = progress.part(original.length());
    let input = original.reader(files, &part)?;
    let read = WavReader::forward(input).and_then(|wav| each_block(wav, |own| loader.push(own)));
    // 途中で変わったための失敗を、音のせいにしない。
    if !original.is_untouched().map_err(FileError::io(path))? {
        return Err(AssetError::SourceChanged {
            path: path.to_owned(),
        }
        .into());
    }
    if let Err(error) = read {
        return Err(match error {
            aoto_audiofile::Error::Io(error)
                if error.kind() != std::io::ErrorKind::UnexpectedEof =>
            {
                FileError::io(path)(error)
            }
            _ => broken().into(),
        });
    }
    let name = path.file_name().unwrap_or(path.as_os_str());
    let sound = loader.finish().ok_or_else(broken)?;
    Ok(Some(LooseSound {
        name: name.to_string_lossy().into_owned(),
        sound,
        seen: original.token(),
    }))
}

/// `wav` を終わりまで読み、チャンネル交互のサンプルを、ひとかたまりずつ `each` に渡す。返すのは、読み終えた入力。
pub(crate) fn each_block<R: Read>(
    mut wav: WavReader<R>,
    mut each: impl FnMut(&[f64]),
) -> Result<R, aoto_audiofile::Error> {
    // ステレオの 1 フレームを分けないように、偶数にする。
    let mut block = vec![0.0; 8_192];
    loop {
        let read = wav.read(&mut block)?;
        match block.get(..read) {
            Some(samples) if read > 0 => each(samples),
            _ => return wav.finish(),
        }
    }
}
