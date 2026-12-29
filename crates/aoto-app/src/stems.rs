//! ステムの書き出し: ミックスと、トラック (リターンとグループも) を 1 本ずつ、新しいフォルダに書く。
//!
//! 音は [`aoto_engine::Export::stems`]、フォルダは [`aoto_file::Bundle`]。どのファイルも同じ長さで、曲の同じところから始まる。

use std::path::Path;
use std::sync::Arc;

use aoto_audiofile::WavWriter;
use aoto_core::{Heard, Project, Runtime, Track};
use aoto_engine::{render_extent, Levels, Piece, Stats};
use aoto_file::{Bundle, ExportError, Files, Part, Progress};
use aoto_ipc::{StemReport, StemSilence, StemsReport};
use aoto_pcm::Samples;

use crate::exports::{Ending, RenderError, Rendered, Rendering, CHANNELS};

/// ミックスのファイル。番号は、どのトラックよりも前。
const MIX: &str = "00 Master.wav";

/// ファイル名に入れるトラックの名前の、いちばん長いバイト数 (ファイル名の上限は 255 バイト)。
const NAME_BYTES: usize = 200;

/// トラックの名前から作る、ファイルの名前の一部。フォルダの区切りになる字と、見えない字は `_` にする。
fn cleaned(name: &str) -> String {
    let mut own = String::new();
    for letter in name.trim().chars() {
        let is_unfit = letter.is_control() || matches!(letter, '/' | ':' | '\\');
        let letter = if is_unfit { '_' } else { letter };
        if own.len() + letter.len_utf8() > NAME_BYTES {
            break;
        }
        own.push(letter);
    }
    own
}

/// ミックスと、トラックの並び順のファイルの名前。番号があるので、同じ名前のトラックがあっても重ならない。
fn file_names(project: &Project) -> Vec<String> {
    let tracks = project.tracks.iter().enumerate();
    let tracks = tracks.map(|(at, track)| {
        let name = format!("{:02} {}", at + 1, cleaned(&track.name));
        format!("{}.wav", name.trim_end())
    });
    std::iter::once(MIX.to_owned()).chain(tracks).collect()
}

/// 書いている途中のファイル 1 つと、その音量。
struct Own<'a, F: Files> {
    writer: WavWriter<Part<'a, F>>,
    levels: Levels,
    ending: Ending,
}

impl<F: Files> Own<'_, F> {
    fn write(&mut self, samples: &[f32]) -> Result<(), RenderError> {
        self.levels.add(samples);
        self.ending.add(samples);
        Ok(self.writer.write(samples)?)
    }
}

/// ステム 1 つの音量と、切れていれば、終わりのピーク。
pub type Measured = (Stats, Option<f64>);

/// `rendering` を、ミックスとステムに分けて書く。返すのは、ミックスの要約と、トラックの並び順の要約。
pub(crate) fn write(
    rendering: &Rendering<'_>,
    files: impl Files,
    project: &Project,
    runtime: &Runtime,
    samples: &Samples,
    progress: &Arc<Progress>,
) -> Result<Rendered, RenderError> {
    let rate = rendering.sample_rate;
    let (extent, bytes) = rendering.size(project)?;
    let names = file_names(project);
    // 1 フレーム鳴らすと、全部のファイルが 1 フレームずつ進む。
    let each = rendering.format.frame_bytes(CHANNELS);
    let each = each.saturating_mul(names.len() as u64);
    let ahead = |frames: usize| each.saturating_mul(frames as u64);
    let folder = Bundle::begin(files, rendering.out, &names, bytes)?;
    let mut folder = folder.watched_by(Arc::clone(progress), ahead(extent.from));
    let mut all = Vec::with_capacity(names.len());
    for part in folder.parts() {
        all.push(Own {
            writer: WavWriter::new(part, CHANNELS, rate, rendering.format)?,
            levels: Levels::default(),
            ending: Ending::of(extent.most(), rate),
        });
    }
    let write = |piece: Piece<'_>| {
        let (at, samples) = match piece {
            Piece::Passed(_) if progress.is_cancelled() => {
                return Err(RenderError::File(ExportError::Cancelled))
            }
            Piece::Passed(frames) => {
                progress.advance(ahead(frames));
                return Ok(());
            }
            Piece::Heard(samples) => (0, samples),
            Piece::Stem { index, samples } => (index + 1, samples),
        };
        all.get_mut(at).map_or(Ok(()), |own| own.write(samples))
    };
    let export = rendering.export(samples);
    let stats = render_extent(project, runtime, rate, extent, export, write)?;
    let mut measured = Vec::with_capacity(all.len());
    for own in all {
        own.writer.finish()?;
        measured.push((own.levels.stats(rate), own.ending.cut_off_db()));
    }
    folder.finish()?;
    let mut measured = measured.into_iter();
    let cut_off_db = measured.next().and_then(|(_, cut)| cut);
    Ok(Rendered {
        stats,
        cut_off_db,
        stems: measured.collect(),
    })
}

/// トラックの出力が閉じているなら、そのわけ。
fn silence(track: &Track, heard: &Heard) -> Option<StemSilence> {
    match (heard.output, track.strip.muted) {
        (true, _) => None,
        (false, true) => Some(StemSilence::Muted),
        (false, false) => Some(StemSilence::Solo),
    }
}

/// 書いたステムの説明。`whole` なら、切れた終わりも言う。
pub(crate) fn report(project: &Project, measured: Vec<Measured>, whole: bool) -> StemsReport {
    let heard = project.heard();
    let names = file_names(project).into_iter().skip(1);
    let tracks = project.tracks.iter().zip(&heard).zip(names);
    let files = tracks.zip(measured);
    let files = files.map(|(((track, heard), file), (stats, cut_off_db))| StemReport {
        file,
        track: track.id,
        group: track.output,
        silenced: silence(track, heard),
        peak_db: stats.peak_db,
        rms_db: stats.rms_db,
        samples_over_0db: stats.samples_over_0db as u64,
        cut_off_db: cut_off_db.filter(|_| whole),
    });
    StemsReport {
        mix: MIX.to_owned(),
        files: files.collect(),
        mastered: project.master.volume_db != 0.0 || !project.master.devices.is_empty(),
    }
}

/// `out` が、フォルダの名前らしいか。`.wav` なら、ファイル 1 つのつもりで書いた名前。
pub(crate) fn is_folder_name(out: &Path) -> bool {
    let extension = out.extension();
    !extension.is_some_and(|own| own.eq_ignore_ascii_case("wav"))
}
