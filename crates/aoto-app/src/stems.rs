//! ステムの書き出し: ミックスと、トラック (リターンとグループも) を 1 本ずつ、新しいフォルダに書く。
//!
//! 音は [`aoto_engine::Export::stems`]、フォルダは [`aoto_file::Bundle`]。どのファイルも同じ長さで、曲の同じところから始まる。

use std::path::Path;
use std::sync::Arc;

use aoto_core::{Heard, Master, Project, Runtime, Track};
use aoto_engine::{render_extent, Piece};
use aoto_file::{Bundle, ExportError, Files, Progress};
use aoto_ipc::{StemReport, StemSilence, StemsReport};
use aoto_pcm::Samples;

use crate::exports::{RenderError, Rendered, Rendering, CHANNELS};
use crate::level::{self, Measured, Take};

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
    let first = ahead(level::measured_frames(rendering, &extent));
    let before = first.saturating_add(ahead(extent.from));
    let mut folder = folder.watched_by(Arc::clone(progress), before);
    let sound = (project, runtime, samples);
    let gain = level::measure(rendering, sound, extent, progress, ahead)?;
    let heard = project.heard();
    let mut all = Vec::with_capacity(names.len());
    for (stream, part) in (0..).zip(folder.parts()) {
        // 1 本ずつ違う雑音にする: 同じだと、足したときに雑音も同じ向きに足される。無音だと分かっているファイルには、掛けない。
        let at = usize::try_from(stream)
            .ok()
            .and_then(|at: usize| at.checked_sub(1));
        let is_silent = at
            .and_then(|at| heard.get(at))
            .is_some_and(|own| !own.speaks());
        let dither = (rendering.dither && !is_silent).then_some(stream);
        all.push(Take::new(part, rendering, &extent, gain, dither)?);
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
    render_extent(project, runtime, rate, extent, export, write)?;
    let mut measured = Vec::with_capacity(all.len());
    for own in all {
        measured.push(own.finish()?.1);
    }
    folder.finish()?;
    let mut measured = measured.into_iter();
    Ok(Rendered {
        mix: measured.next().unwrap_or_else(|| Measured::nothing(rate)),
        gain_db: gain.map(level::Gain::db),
        short_lu: gain.and_then(level::Gain::short_lu),
        stems: measured.collect(),
    })
}

/// トラックの出力が閉じているなら、そのわけ。
fn silence(track: &Track, heard: &Heard) -> Option<StemSilence> {
    if heard.off {
        return Some(StemSilence::Off);
    }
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
    let files = files.map(|(((track, heard), file), own)| StemReport {
        file,
        track: track.id,
        group: track.output,
        silenced: silence(track, heard),
        peak_db: own.stats.peak_db,
        rms_db: own.stats.rms_db,
        samples_over_0db: own.stats.samples_over_0db as u64,
        lufs: own.loudness.lufs,
        loudness_range: own.loudness.range_lu,
        true_peak_db: own.loudness.true_peak_db,
        cut_off_db: own.cut_off_db.filter(|_| whole),
    });
    StemsReport {
        mix: MIX.to_owned(),
        files: files.collect(),
        mastered: {
            let Master {
                volume_db,
                devices,
                racks: _,
                lines,
                lfos,
            } = &project.master;
            // 線も LFO も、つまみが 0 dB でも音を変える。
            let mut pulls = lfos.iter().flat_map(|own| &own.targets);
            let sways = pulls.any(|own| own.depth != 0.0);
            *volume_db != 0.0 || !devices.is_empty() || !lines.is_empty() || sways
        },
    }
}

/// `out` が、フォルダの名前らしいか。`.wav` なら、ファイル 1 つのつもりで書いた名前。
pub(crate) fn is_folder_name(out: &Path) -> bool {
    let extension = out.extension();
    !extension.is_some_and(|own| own.eq_ignore_ascii_case("wav"))
}
