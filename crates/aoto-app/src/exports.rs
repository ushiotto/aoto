//! 音の書き出し: 何を・どれだけ・どの形で ([`Rendering`]) を確かめ、鳴らし、WAV に書く ([`Rendering::write`])。
//!
//! 鳴らすのは [`aoto_engine::render_blocks`]、書き込みは [`aoto_file::Export`]。ここは、長さと大きさを決めて、両方をつなぐ。
//! 使うメモリは、長さによらない: 音は 2,048 フレームずつ作って、そのつど書く。
//!
//! 長さの上限は、1 つの WAV に入る大きさ (4 GiB) だけ。書いてみて分かるのではなく、始める前に断る。

use std::path::Path;

use aoto_audiofile::{Format, WavWriter};
use aoto_core::{Project, Runtime};
use aoto_engine::{render_blocks, song_frames, Export, Play, Stats};
use aoto_file::{ExportError, Files};
use aoto_pcm::Samples;

/// 書き出せるサンプルレート。
pub const EXPORT_RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

/// ステレオ。
const CHANNELS: u16 = 2;

/// 終わりのこの長さ (秒) に [`QUIET`] を超える音があれば、音の途中で切れたとみなす。
const ENDING_SECONDS: f64 = 0.01;
/// -60 dBFS。
const QUIET: f32 = 0.001;

/// 書き出しを始めなかったか、途中でやめた理由。書き出し先は、変わっていない ([`ExportError::NotDurable`] のほかは)。
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("render length must be above 0 seconds")]
    Length,
    #[error("the tail must be 0 seconds or more")]
    Tail,
    #[error(
        "the song is empty: no track has a placement. \
         Put a clip into the song with `aoto arrange-add <TRACK> <SCENE> <START>`"
    )]
    EmptySong,
    #[error(
        "this would be {seconds:.1} seconds long, and one WAV file (4 GiB) holds at most {most:.1} seconds \
         at this sample rate and format. Render less, or choose --format i24 or i16, or a lower --sample-rate"
    )]
    TooLong { seconds: f64, most: f64 },
    #[error("sample rate must be between {} and {}", EXPORT_RATES.start(), EXPORT_RATES.end())]
    SampleRate,
    #[error(transparent)]
    File(#[from] ExportError),
    #[error(transparent)]
    Wav(#[from] aoto_audiofile::Error),
}

/// 何を、どれだけ書き出すか。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Span {
    /// 起動したクリップを、この長さ (プロジェクトの拍子の小節)。
    Launched { bars: f64 },
    /// 曲を、最後の配置の終わりまでと、そのあと `tail` 秒。
    Song { tail: f64 },
}

/// 書き出しの注文。
#[derive(Debug, Clone, Copy)]
pub struct Rendering<'a> {
    pub out: &'a Path,
    pub span: Span,
    /// メトロノームを入れるか。
    pub click: bool,
    pub sample_rate: u32,
    pub format: Format,
}

/// 書き出した音の要約。
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub stats: Stats,
    /// 音の途中で切れたとき: 終わりの 10 ミリ秒のピーク (dBFS)。
    pub cut_off_db: Option<f64>,
}

/// `seconds` (0 以上) のフレーム数。数え切れない長さは、いちばん大きい数。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上で、大きすぎる値は usize の端に寄る。その長さは、このあと必ず断られる"
)]
fn frame_count(seconds: f64, sample_rate: u32) -> usize {
    (seconds * f64::from(sample_rate)).round() as usize
}

impl Span {
    /// 書き出すフレーム数。曲の終わりが半端なら、それを含むフレームまで。
    fn frames(self, project: &Project, sample_rate: u32) -> Result<usize, RenderError> {
        match self {
            Self::Launched { bars } => {
                let bar = project.transport.time_signature.bar().to_f64();
                let seconds = bars * bar * 60.0 / project.tempo;
                if !seconds.is_finite() || seconds <= 0.0 {
                    return Err(RenderError::Length);
                }
                Ok(frame_count(seconds, sample_rate))
            }
            Self::Song { tail } => {
                if !tail.is_finite() || tail < 0.0 {
                    return Err(RenderError::Tail);
                }
                let song = song_frames(project, sample_rate).ok_or(RenderError::EmptySong)?;
                let song = usize::try_from(song).unwrap_or(usize::MAX);
                Ok(song.saturating_add(frame_count(tail, sample_rate)))
            }
        }
    }

    const fn play(self) -> Play {
        match self {
            Self::Launched { .. } => Play::Launched,
            Self::Song { .. } => Play::Song,
        }
    }
}

/// 書き出しの終わり ([`ENDING_SECONDS`]) のピーク。
struct Ending {
    /// 終わりが始まるまでの、残りのサンプル数。
    before: usize,
    peak: f32,
}

impl Ending {
    fn of(frames: usize, sample_rate: u32) -> Self {
        let own = frame_count(ENDING_SECONDS, sample_rate);
        Self {
            before: frames.saturating_sub(own).saturating_mul(2),
            peak: 0.0,
        }
    }

    fn add(&mut self, samples: &[f32]) {
        let own = samples.iter().skip(self.before);
        self.peak = own.fold(self.peak, |peak, sample| peak.max(sample.abs()));
        self.before = self.before.saturating_sub(samples.len());
    }

    /// 音の途中で切れたときの、終わりのピーク (dBFS)。
    fn cut_off_db(&self) -> Option<f64> {
        (self.peak > QUIET).then(|| 20.0 * f64::from(self.peak).log10())
    }
}

impl Rendering<'_> {
    /// 書き出すフレーム数と、ファイルの大きさ (バイト)。
    fn size(&self, project: &Project) -> Result<(usize, u64), RenderError> {
        if !EXPORT_RATES.contains(&self.sample_rate) {
            return Err(RenderError::SampleRate);
        }
        let frames = self.span.frames(project, self.sample_rate)?;
        #[expect(clippy::cast_precision_loss, reason = "エラーの文に書く秒数")]
        let seconds = |frames: u64| frames as f64 / f64::from(self.sample_rate);
        let bytes = self.format.file_bytes(CHANNELS, frames as u64);
        let bytes = bytes.map_err(|_| RenderError::TooLong {
            seconds: seconds(frames as u64),
            most: seconds(self.format.most_frames(CHANNELS)),
        })?;
        Ok((frames, bytes))
    }

    /// `project` を鳴らして、書き出す。`source` は、`project` を読んだファイル (あれば)。そこには書き出さない。
    ///
    /// # Errors
    ///
    /// 長さ・レートが範囲の外のとき、書けないとき。書きかけは残らない。
    pub fn write(
        &self,
        files: impl Files,
        (project, source): (&Project, Option<&Path>),
        runtime: &Runtime,
        samples: &Samples,
    ) -> Result<Rendered, RenderError> {
        let (frames, bytes) = self.size(project)?;
        let file = aoto_file::Export::begin(files, self.out, source, bytes)?;
        let mut writer = WavWriter::new(file, CHANNELS, self.sample_rate, self.format)?;
        let mut ending = Ending::of(frames, self.sample_rate);
        let export = Export {
            click: self.click,
            samples,
            play: self.span.play(),
        };
        let stats = render_blocks(
            project,
            runtime,
            self.sample_rate,
            frames,
            export,
            |samples| {
                ending.add(samples);
                writer.write(samples)
            },
        )?;
        writer.finish()?.finish()?;
        Ok(Rendered {
            stats,
            cut_off_db: ending.cut_off_db(),
        })
    }
}
