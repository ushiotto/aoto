//! 音声ファイルの中身を読んで、鳴らせる形 ([`Pcm`]) にする。
//!
//! 鳴らすのは、参照が言うとおりのものだけ: 中身の指紋と、ヘッダーの形式と長さを、すべて確かめる。[`crate::Depth::Quick`] が見るのは
//! 長さだけなので、それでは足りない。どれかが違えば、音は返さない (別の音や、混ざった音を鳴らすより、鳴らさずに言う)。
//!
//! 読むのは頭から 1 度だけで、音にするバイト列そのものの指紋を取る ([`Fingerprinting`]。アセットの検査と同じもの)。
//! 確かめたものと鳴らすものが別になるすきまがないので、読んでいる途中で書き換えられても、時刻や長さから見抜く必要がない。
//!
//! メモリに置けない長い音は、同じ読み取りで確かめながら、塊ごとのしるしだけを取っておき ([`AssetFolder::survey`])、あとで塊を 1 つずつ
//! 読み直す ([`AssetFolder::piece`])。しるしと違えば、渡さない: 確かめたあとで替わったファイルの音も、鳴ることはない。

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufReader, Read};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use aoto_audiofile::WavReader;
use aoto_core::{asset_file_name, AssetSource, SampleRate};
use aoto_pcm::{
    resident_bytes, Beat, BeatFinder, Loader, NoBeat, Pcm, Piece, Seal, Survey, Surveyor,
    PIECE_FRAMES,
};
use sha2::{Digest, Sha256};

use crate::assets::{AssetError, AssetFolder, Original};
use crate::dir::{is_exhausted, Dir, Found};
use crate::identity::Fingerprinting;
use crate::progress::{Metered, Progress};
use crate::sounds::Token;
use crate::{FileError, Files};

/// ディスクから 1 度に読むバイト数。
const BUFFER: usize = 64 * 1024;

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
        let make = |rate| Loader::new(source.frames, source.channels, rate);
        let sound = self.hear_whole(files, source, progress, (make, Loader::push))?;
        sound.finish().ok_or(Unloaded::Damaged)
    }

    /// アセット `source` を終わりまで 1 度だけ聞いて、確かめる。音は持たずに、少しずつ読んで鳴らすときに要る記録を返す
    /// ([`AssetFolder::piece`])。断るときの理由は [`AssetFolder::load`] と同じ。長くかかる。
    ///
    /// # Errors
    ///
    /// 参照が言うとおりの音を、最後まで読めなかったとき。
    pub fn survey(
        &self,
        files: &(impl Files + ?Sized),
        source: &AssetSource,
        progress: &Progress,
    ) -> Result<Survey, Unloaded> {
        let make = |rate| Surveyor::new(source.frames, source.channels, rate);
        let push = |surveyor: &mut Surveyor, samples: &[f64]| surveyor.push(samples, seal);
        let heard = self.hear_whole(files, source, progress, (make, push))?;
        heard.finish(seal).ok_or(Unloaded::Damaged)
    }

    /// `survey` を作った音 `source` の、塊 `index` を読む。返すのは、そのとき確かめた中身と 1 ビットも違わないものだけ。
    ///
    /// 呼ぶたびに開いて、閉じる: 鳴らしているあいだも、ファイルを付け替えることも、ドライブを外すこともできる。
    ///
    /// # Errors
    ///
    /// 読めないとき、確かめたあとで中身が変わっていたとき ([`Unloaded::Damaged`])。
    pub fn piece(
        &self,
        files: &(impl Files + ?Sized),
        source: &AssetSource,
        (survey, index): (&Survey, usize),
        progress: &Progress,
    ) -> Result<Piece, Unloaded> {
        self.read(files, source, progress, |file| {
            let mut wav = WavReader::new(BufReader::with_capacity(BUFFER, file)).map_err(failed)?;
            shape(&wav, source)?;
            let there = index < survey.pieces();
            there.then_some(()).ok_or(Unloaded::Damaged)?;
            let mut loader = survey.piece(index).ok_or(Unloaded::NoMemory)?;
            let wanted = loader.frames();
            wav.skip(wanted.start).map_err(failed)?;
            let samples = (wanted.end - wanted.start) * u64::from(source.channels);
            let samples = usize::try_from(samples).map_err(|_| Unloaded::NoMemory)?;
            let mut block = vec![0.0; samples];
            let read = wav.read(&mut block).map_err(failed)?;
            loader.push(block.get(..read).unwrap_or_default());
            let piece = loader.finish().ok_or(Unloaded::Damaged)?;
            let same = survey.knows(&piece, seal(&piece));
            same.then_some(piece).ok_or(Unloaded::Damaged)
        })
    }

    /// `survey` を作った音 `source` の、フレーム `part` を聞いて、テンポと 1 拍めを推定する。1 拍めは、`part` の頭から数える。答えは、
    /// まるごと置いた音のもの ([`Pcm::beat`]) と同じで、持つのは塊 1 つと、[`BeatFinder`] だけ。長くかかる。
    ///
    /// 進み具合は、聞くフレームのうち聞き終えたぶん (ファイルの大きさに直して)。
    ///
    /// # Errors
    ///
    /// 塊を 1 つでも読めないとき ([`AssetFolder::piece`])、やめると言われたとき。
    pub fn beat(
        &self,
        files: &(impl Files + ?Sized),
        source: &AssetSource,
        (survey, part): (&Survey, &Range<usize>),
        progress: &Arc<Progress>,
    ) -> Result<Result<Beat, NoBeat>, Unloaded> {
        let finder = BeatFinder::new(source.channels, survey.rate());
        let mut finder = finder.ok_or(Unloaded::Damaged)?;
        let end = part.end.min(survey.frames());
        let bytes = |frames: usize| {
            let whole = u128::from(source.frames).max(1);
            let share = u128::from(source.content.bytes()) * frames as u128 / whole;
            u64::try_from(share).unwrap_or(u64::MAX)
        };
        progress.expect(bytes(end.saturating_sub(part.start)));
        let mut at = part.start;
        while at < end {
            let index = at / PIECE_FRAMES;
            let head = index * PIECE_FRAMES;
            let to = end.min(head + PIECE_FRAMES);
            let own = Progress::within(progress);
            let piece = self.piece(files, source, (survey, index), &own)?;
            finder.push_piece(&piece, &(at - head..to - head));
            progress.advance(bytes(to - part.start) - bytes(at - part.start));
            at = to;
        }
        Ok(finder.finish())
    }

    /// アセット `source` を頭から 1 度だけ読み、`make` で作ったものに `push` で渡す。返すのは、読んだバイト列の指紋が、参照の
    /// ものだったときだけ。
    fn hear_whole<T>(
        &self,
        files: &(impl Files + ?Sized),
        source: &AssetSource,
        progress: &Progress,
        (make, push): (
            impl FnOnce(SampleRate) -> Option<T>,
            impl FnMut(&mut T, &[f64]),
        ),
    ) -> Result<T, Unloaded> {
        progress.expect(source.content.bytes());
        self.read(files, source, progress, |file| {
            decode(file, source, make, push)
        })
    }

    /// アセット `source` のファイルを開いて、`read` に読ませる。
    fn read<F: Files + ?Sized, T>(
        &self,
        files: &F,
        source: &AssetSource,
        progress: &Progress,
        read: impl FnOnce(Metered<'_, F>) -> Result<T, Unloaded>,
    ) -> Result<T, Unloaded> {
        let part = progress.part(source.content.bytes());
        let done = match self.open(files) {
            Ok(Some(dir)) => {
                open(&dir, source).and_then(|file| read(Metered::new(files, file, &part)))
            }
            Ok(None) => Err(Unloaded::Missing),
            Err(_) => Err(Unloaded::Unreadable),
        };
        // やめたための失敗を、ファイルのせいにしない。
        if progress.is_cancelled() {
            return Err(Unloaded::Cancelled);
        }
        done
    }
}

/// `dir` の中の、アセット `source` のファイル。長さは確かめてある。
fn open(dir: &Dir, source: &AssetSource) -> Result<File, Unloaded> {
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
    Ok(file)
}

/// ファイルのせいではない失敗 (開けるファイルの数が尽きた) も、いまは「読めない」。どちらも、あとで読み直せる。
fn unreadable(error: &std::io::Error) -> Unloaded {
    if !is_exhausted(error) && error.kind() == std::io::ErrorKind::NotFound {
        Unloaded::Missing
    } else {
        Unloaded::Unreadable
    }
}

/// WAV として読めなかった理由。
fn failed(error: aoto_audiofile::Error) -> Unloaded {
    match error {
        aoto_audiofile::Error::Io(error) if error.kind() != std::io::ErrorKind::UnexpectedEof => {
            Unloaded::Unreadable
        }
        _ => Unloaded::Damaged,
    }
}

/// 開いたばかりの `wav` の形式と長さが、参照の言うとおりか。
fn shape<R: Read>(wav: &WavReader<R>, source: &AssetSource) -> Result<SampleRate, Unloaded> {
    let declared = (wav.channels(), wav.sample_rate(), wav.frames());
    if declared != (source.channels, source.sample_rate, source.frames) {
        return Err(Unloaded::Damaged);
    }
    SampleRate::new(source.sample_rate).map_err(|_| Unloaded::Damaged)
}

/// `file` を頭から 1 度だけ読んで、`make` で作ったものに渡す。返すのは、読んだバイト列の指紋が、参照のものだったときだけ。
fn decode<T>(
    file: impl Read,
    source: &AssetSource,
    make: impl FnOnce(SampleRate) -> Option<T>,
    mut push: impl FnMut(&mut T, &[f64]),
) -> Result<T, Unloaded> {
    let bytes = Fingerprinting::new(file, source.content.bytes());
    let wav = WavReader::forward(BufReader::with_capacity(BUFFER, bytes)).map_err(failed)?;
    let rate = shape(&wav, source)?;
    let mut sound = make(rate).ok_or(Unloaded::NoMemory)?;
    let input = each_block(wav, |samples| push(&mut sound, samples)).map_err(failed)?;
    let bytes = input.into_inner();
    if bytes.finish().map_err(|error| unreadable(&error))? != Some(source.content) {
        return Err(Unloaded::Damaged);
    }
    Ok(sound)
}

/// 塊の、鳴らす値の指紋。左の列、右の列の順。
fn seal(piece: &Piece) -> Seal {
    let (left, right) = piece.padded();
    let mut hashing = Sha256::new();
    let mut bytes = [0_u8; 4 * 1024];
    for column in [Some(left), right].into_iter().flatten() {
        for samples in column.chunks(bytes.len() / 4) {
            for (to, sample) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
                *to = sample.to_le_bytes();
            }
            hashing.update(bytes.get(..samples.len() * 4).unwrap_or_default());
        }
    }
    Seal(hashing.finalize().into())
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
