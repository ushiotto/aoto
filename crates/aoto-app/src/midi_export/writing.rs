//! MIDI ファイルを書く仕事。音の書き出しと同じ [`aoto_file::Export`] で、隣に書いてから置き換える。

use std::io::Write;
use std::path::{Path, PathBuf};

use aoto_core::Project;
use aoto_file::{Before, Export, ExportError, Files, Progress};
use aoto_ipc::{MidiWhat, MidiWritten, Request};
use aoto_midifile::MidiFile;

use super::{clip_file, song_file, MidiExportError};
use crate::ahead::Found;
use crate::jobs::{Commit, Plan};
use crate::{App, Begun, Error};

/// 書くもの。
pub(crate) enum Score {
    /// もう並べてあるクリップ。
    Clip(Box<(MidiFile, MidiWritten)>),
    /// 頼まれたときの曲。並べるのは、仕事の中。
    Song(Box<Project>),
}

/// 頼まれた書き出し。
pub(crate) struct MidiWriting {
    pub(crate) out: PathBuf,
    /// 文書のファイル。その上には書かない。
    pub(crate) project: Option<PathBuf>,
    /// 頼まれたときに、書き出す先にあったもの。
    pub(crate) before: Before,
    pub(crate) score: Score,
}

impl MidiWriting {
    pub(crate) fn run(
        self,
        files: impl Files,
        progress: &Progress,
    ) -> Result<MidiWritten, MidiExportError> {
        let (file, written) = match self.score {
            Score::Clip(own) => *own,
            Score::Song(project) => song_file(&project)?,
        };
        let mut content = Vec::new();
        aoto_midifile::write(&mut content, &file, true).map_err(MidiExportError::Unwritable)?;
        let most = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let export = Export::begin(files, &self.out, self.project.as_deref(), most)?;
        let mut export = export.over(self.before)?;
        let io = |source| MidiExportError::Io {
            path: self.out.clone(),
            source,
        };
        export.write_all(&content).map_err(io)?;
        // ここから先は、やめられない。
        if !progress.commit() {
            return Err(ExportError::Cancelled.into());
        }
        export.finish()?;
        Ok(written)
    }
}

impl App {
    /// MIDI ファイルを書く仕事を始める。クリップは、ここで並べる: 書けないなら、すぐに断る。
    pub(crate) fn write_midi(
        &mut self,
        request: &Request,
        out: &Path,
        what: &MidiWhat,
        found: Option<Found>,
    ) -> Result<Begun, Error> {
        let project = self.document.session().project();
        let score = match what {
            MidiWhat::Clip { track, scene } => {
                let (_, clip) = project.clip(*track, *scene)?;
                Score::Clip(Box::new(clip_file(project, clip)?))
            }
            MidiWhat::Song => Score::Song(Box::new(project.clone())),
        };
        let aim = self.aimed(out, found)?;
        aim.checked?;
        let writing = MidiWriting {
            out: out.to_owned(),
            project: self.document.path().map(Path::to_owned),
            before: aim.before,
            score,
        };
        self.begin(request, Commit::MidiExport, Plan::MidiExport(writing))
    }
}
