//! 書き出す音の大きさ: 正規化のゲインと、ファイルに入れた音の要約。
//!
//! 正規化は、同じ注文を 2 度鳴らす。1 度めは測るだけで何も書かず、2 度めに、決まったゲインを掛けて書く。同じ注文はいつも同じ音になるので、
//! 2 度めのピークは、測ったものと 1 ビットも違わない。

use std::io::{Seek, Write};

use aoto_audiofile::WavWriter;
use aoto_core::{Project, Runtime};
use aoto_engine::loudness::{Loudness, LoudnessMeter};
use aoto_engine::{render_extent, Export, Extent, Levels, Piece, Stats};
use aoto_file::{ExportError, Progress};
use aoto_pcm::Samples;

use crate::exports::{Ending, RenderError, Rendering, CHANNELS};

/// 正規化で選べるピーク (dBFS)。
pub const NORMALIZE_PEAKS: std::ops::RangeInclusive<f64> = -60.0..=0.0;

/// すべてのサンプルに掛ける倍率。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Gain(f64);

impl Gain {
    /// ピークが `peak` の音を、`target` (dBFS) にする。音がなければ (か、有限の倍率では届かなければ)、変えない。
    fn reaching(target: f64, peak: f32) -> Self {
        let ratio = 10.0_f64.powf(target / 20.0) / f64::from(peak);
        let is_real = ratio.is_finite() && ratio > 0.0;
        Self(if is_real { ratio } else { 1.0 })
    }

    pub(crate) fn db(self) -> f64 {
        20.0 * self.0.log10()
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "書き出す音は 32 ビット。丸めは、いちばん近い値へ"
    )]
    fn on(self, sample: f32) -> f32 {
        (f64::from(sample) * self.0) as f32
    }
}

/// 測るのにかかる仕事 (フレーム)。
pub(crate) const fn measured_frames(rendering: &Rendering<'_>, extent: &Extent) -> usize {
    match rendering.normalize {
        Some(_) => extent.from.saturating_add(extent.most()),
        None => 0,
    }
}

/// 正規化を頼まれていれば、ミックスを 1 度鳴らして、ゲインを決める。`ahead` は、フレーム数を、進み具合のバイト数に直すもの。
pub(crate) fn measure(
    rendering: &Rendering<'_>,
    (project, runtime, samples): (&Project, &Runtime, &Samples),
    extent: Extent,
    progress: &Progress,
    ahead: impl Fn(usize) -> u64,
) -> Result<Option<Gain>, RenderError> {
    let Some(target) = rendering.normalize else {
        return Ok(None);
    };
    let mut peak = 0.0_f32;
    let mut left = measured_frames(rendering, &extent);
    let hear = |piece: Piece<'_>| {
        if progress.is_cancelled() {
            return Err(RenderError::File(ExportError::Cancelled));
        }
        let frames = match piece {
            Piece::Passed(frames) => frames,
            Piece::Heard(samples) => {
                peak = samples.iter().fold(peak, |peak, own| peak.max(own.abs()));
                samples.len() / usize::from(CHANNELS)
            }
            Piece::Stem { .. } => 0,
        };
        left = left.saturating_sub(frames);
        progress.advance(ahead(frames));
        Ok(())
    };
    let export = Export {
        stems: false,
        ..rendering.export(samples)
    };
    render_extent(
        project,
        runtime,
        rendering.sample_rate,
        extent,
        export,
        hear,
    )?;
    // 上限より早く鳴り終わったぶん。
    progress.advance(ahead(left));
    Ok(Some(Gain::reaching(target, peak)))
}

/// ファイル 1 つに入れた音の大きさ。どれも、ゲインを掛けたあと、量子化の前の、余韻と頭の無音も入れた全部のもの。
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    pub stats: Stats,
    pub loudness: Loudness,
    /// 音の途中で切れたとき: 終わりの 10 ミリ秒のピーク (dBFS)。
    pub cut_off_db: Option<f64>,
}

impl Measured {
    /// 何も入れていないファイルのもの。
    pub(crate) fn nothing(sample_rate: u32) -> Self {
        Self {
            stats: Levels::default().stats(sample_rate),
            loudness: Loudness::default(),
            cut_off_db: None,
        }
    }
}

/// 書いている途中のファイル 1 つと、入れた音の音量。
pub(crate) struct Take<W: Write> {
    writer: WavWriter<W>,
    sample_rate: u32,
    levels: Levels,
    loudness: LoudnessMeter,
    ending: Ending,
    gain: Option<Gain>,
    /// ゲインを掛けた音の置き場。使い回す。
    gained: Vec<f32>,
}

impl<W: Write + Seek> Take<W> {
    /// `dither` は、ディザーの雑音の番号 (掛けないなら `None`)。
    pub(crate) fn new(
        out: W,
        rendering: &Rendering<'_>,
        extent: &Extent,
        gain: Option<Gain>,
        dither: Option<u32>,
    ) -> Result<Self, RenderError> {
        let sample_rate = rendering.sample_rate;
        let writer = WavWriter::new(out, CHANNELS, sample_rate, rendering.format)?;
        Ok(Self {
            writer: match dither {
                Some(stream) => writer.with_dither_stream(stream),
                None => writer,
            },
            sample_rate,
            levels: Levels::default(),
            loudness: LoudnessMeter::new(sample_rate),
            ending: Ending::of(extent.most(), sample_rate),
            gain,
            gained: Vec::new(),
        })
    }

    pub(crate) fn write(&mut self, samples: &[f32]) -> Result<(), RenderError> {
        let samples = match self.gain {
            Some(gain) => {
                self.gained.clear();
                self.gained.extend(samples.iter().map(|own| gain.on(*own)));
                self.gained.as_slice()
            }
            None => samples,
        };
        self.levels.add(samples);
        self.loudness.add(samples);
        self.ending.add(samples);
        Ok(self.writer.write(samples)?)
    }

    pub(crate) fn finish(self) -> Result<(W, Measured), RenderError> {
        let out = self.writer.finish()?;
        let measured = Measured {
            stats: self.levels.stats(self.sample_rate),
            loudness: self.loudness.finish(),
            cut_off_db: self.ending.cut_off_db(),
        };
        Ok((out, measured))
    }
}
