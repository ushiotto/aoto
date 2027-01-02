//! どんな音からでも、ウェーブテーブルの表を作る ([`aoto_ipc::Request::TableCut`])。
//!
//! 読んで、切って ([`aoto_pcm::Cutter`])、長さの合う新しい音声ファイルにする。鳴らし方は、長さの合うファイルを取り込んだときと同じで、確定も
//! 同じもの ([`crate::imports::Landing::Table`]): 参照と表の選択が、1 つの編集になる。どこを切ったかは、文書に残らない。

use aoto_core::AssetSource;
use aoto_engine::synth::pitch_to_hz;
use aoto_file::assets::{prepare_made, Held, Ready, Task};
use aoto_file::sounds::Token;
use aoto_file::{read_sound, LooseSound, Progress, Unloaded};
use aoto_ipc::{SoundSeen, TableCutOrder, TableCutReport, TableCycle, TableWave};
use aoto_pcm::table::WAVETABLE_SIZE;
use aoto_pcm::{resident_bytes, CutError, Cutter, Cutting, CycleLength, Pcm};

use crate::jobs::{AssetsOf, Disk, Prepared, Stopped};
use crate::placing::Made;
use crate::recording::sound_name;
use crate::samples::SAMPLE_BUDGET_BYTES;
use crate::Error;

/// 切るのを断る理由。どれも、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum TableCutError {
    #[error("a table holds 1 to 256 waves, found {found}")]
    Waves { found: usize },
    #[error("one cycle must be {} to {} frames, found {found}", Cutting::LENGTHS.start(), Cutting::LENGTHS.end())]
    Length { found: usize },
    #[error("the fade must be 0 to 1 (of one cycle), found {found}")]
    Fade { found: f64 },
    #[error("the range holds {frames} frames of the sound, and one cycle needs {needed}. Choose a longer range, or a shorter cycle")]
    Short { frames: usize, needed: usize },
    #[error("the sound is silent there, so there is nothing to cut")]
    Silent,
    #[error("the sound {name} cannot be read. See `aoto asset-verify`")]
    Unready { name: String },
    #[error("the sound is too long to be read as a whole: there is no memory for it. Cut a shorter file")]
    NoMemory,
}

impl From<CutError> for TableCutError {
    fn from(error: CutError) -> Self {
        match error {
            CutError::Waves { found } => Self::Waves { found },
            CutError::Length { found } => Self::Length { found },
            CutError::Fade { found } => Self::Fade { found },
            CutError::Short { frames, needed } => Self::Short { frames, needed },
            CutError::Silent => Self::Silent,
        }
    }
}

/// 切る音を、頼まれたときの文書のものに決めたもの。
pub(crate) enum CutFrom {
    Asset(AssetsOf, Box<AssetSource>),
    File(std::path::PathBuf, Option<Token>),
}

/// 準備に要るもの。文書には触らない。
pub(crate) struct TableCutting {
    pub(crate) from: CutFrom,
    /// できたファイルの置き場。尋ねるだけなら、ない。
    pub(crate) into: Option<AssetsOf>,
    pub(crate) order: TableCutOrder,
}

/// 切り終えたもの。尋ねただけなら、音はない。
pub(crate) struct TableReady {
    pub(crate) made: Option<AssetSource>,
    pub(crate) report: TableCutReport,
}

impl TableCutting {
    pub(crate) fn run(self, task: Task<'_, Disk>) -> Result<Made<Ready<Disk>>, Error> {
        let Self { from, into, order } = self;
        let LooseSound { name, sound, seen } = from.read(&task.files, task.progress)?;
        let (cycles, mut report) = cut(&sound, name, &order, task.progress)?;
        report.seen = seen.map(|seen| SoundSeen(seen.as_str().to_owned()));
        let done = |made, report| Prepared::TableCut(Box::new(TableReady { made, report }));
        let Some(into) = into else {
            return Ok(done(None, report).into());
        };
        let folder = into.find(&task.files)?;
        let stem = std::path::Path::new(&report.name).file_stem();
        let stem = stem.map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
        let named = sound_name(&aoto_core::tidy_name(&stem, " table"));
        let frames = (cycles.len() * WAVETABLE_SIZE) as u64;
        let (source, ready) = prepare_made(
            task,
            &folder,
            Held::default(),
            (&named, report.sample_rate, frames),
            |making| {
                for wave in &cycles {
                    let both: Vec<f32> = wave.iter().flat_map(|value| [*value, *value]).collect();
                    making.write(&both)?;
                }
                Ok::<_, Error>(())
            },
        )?;
        Ok(Made {
            what: done(Some(source), report),
            sounds: Some((into, ready)),
        })
    }
}

impl CutFrom {
    fn read(self, files: &Disk, progress: &Progress) -> Result<LooseSound, Error> {
        match self {
            Self::Asset(folder, source) => {
                if resident_bytes(source.frames, source.channels) > SAMPLE_BUDGET_BYTES {
                    return Err(TableCutError::NoMemory.into());
                }
                let folder = folder.find(files)?;
                let name = source.name.clone();
                match folder.load(files, &source, progress) {
                    Ok(sound) => Ok(LooseSound {
                        name,
                        sound,
                        seen: None,
                    }),
                    Err(Unloaded::NoMemory) => Err(TableCutError::NoMemory.into()),
                    Err(_) => Err(TableCutError::Unready { name }.into()),
                }
            }
            Self::File(path, seen) => {
                let read = read_sound(files, progress, &path, seen.as_ref(), SAMPLE_BUDGET_BYTES)?;
                Ok(read.ok_or(TableCutError::NoMemory)?)
            }
        }
    }
}

/// `order` のとおりに切る。やめると言われたら、波形の境目で止まる。
fn cut(
    sound: &Pcm,
    name: String,
    order: &TableCutOrder,
    progress: &Progress,
) -> Result<(Vec<Vec<f32>>, TableCutReport), Error> {
    let rate = sound.rate().hz();
    let place = |frame: u64| usize::try_from(frame).unwrap_or(usize::MAX);
    let end = order.end.map_or(sound.frames(), place).min(sound.frames());
    let start = order.start.map_or(0, place).min(end);
    let length = match order.cycle {
        TableCycle::Pitch => CycleLength::Pitch,
        TableCycle::Frames { frames } => CycleLength::Frames(frames as usize),
        TableCycle::Note { note } => CycleLength::Frames(period_of(note, rate)),
    };
    let cutting = Cutting {
        length,
        waves: order.waves.into(),
        fade: order.fade,
    };
    let cutter = Cutter::new(sound, start..end, cutting).map_err(TableCutError::from)?;
    let (mut cycles, mut waves) = (Vec::new(), Vec::new());
    for own in cutter {
        if progress.is_cancelled() {
            return Err(Error::Cancelled {
                why: Stopped::Asked,
            });
        }
        waves.push(TableWave {
            start: own.start as u64,
            frames: u32::try_from(own.frames).unwrap_or(u32::MAX),
            clearness: own.clearness,
            unpitched: own.is_unpitched(),
            closed: own.closed,
        });
        cycles.push(own.wave);
    }
    let report = TableCutReport {
        asset: None,
        track: None,
        seen: None,
        name,
        sample_rate: rate,
        mixed: sound.is_stereo(),
        frames: sound.frames() as u64,
        start: start as u64,
        end: end as u64,
        cycle: order.cycle,
        fade: order.fade,
        waves,
        outline: (order.dry_run && order.outline).then(|| sound.outline().to_vec()),
    };
    Ok((cycles, report))
}

/// ノート番号 `note` の 1 周期に、いちばん近いフレーム数。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "周期は正で、いちばん低いノート (8 Hz) でも 100,000 フレームに届かない"
)]
fn period_of(note: u8, rate: u32) -> usize {
    (f64::from(rate) / pitch_to_hz(f64::from(note))).round() as usize
}

#[cfg(test)]
mod tests {
    use aoto_core::SampleRate;
    use aoto_ipc::TableSource;
    use aoto_pcm::Loader;

    use super::*;

    /// 読み終えたあとにやめても、残りの波形を切らずに止まる (256 個は、192 kHz では何秒もかかる)。
    #[test]
    fn a_cancelled_cut_stops_between_two_waves() {
        let rate = SampleRate::new(48_000).expect("a rate");
        let mut loader = Loader::new(4_096, 1, rate).expect("room");
        let saw: Vec<f64> = (0..4_096).map(|at| f64::from(at % 512) / 512.0).collect();
        loader.push(&saw);
        let sound = loader.finish().expect("complete");
        let order = TableCutOrder {
            source: TableSource::Asset { asset: 1.into() },
            track: 1.into(),
            start: None,
            end: None,
            cycle: TableCycle::Frames { frames: 512 },
            waves: 4,
            fade: 0.0,
            dry_run: true,
            outline: false,
        };
        let progress = Progress::default();
        let whole = cut(&sound, String::new(), &order, &progress).expect("cut");
        assert_eq!(whole.0.len(), 4);
        assert!(progress.cancel());
        let error = cut(&sound, String::new(), &order, &progress).map(drop);
        assert!(matches!(error, Err(Error::Cancelled { .. })), "{error:?}");
    }
}
