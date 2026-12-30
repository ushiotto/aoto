//! アプリの錠を放してからする、答えの仕上げ: 使っている音声ファイルを見ることと、波形の一部を描くこと。
//!
//! どちらも、かかる時間が、音の数や長さや、ディスクの速さで決まる。錠を持ったまますると、そのあいだ、ほかの依頼がすべて待つ。
//! だから、錠の中では「何を見るか」だけを決めて ([`Later`])、見るのは [`crate::Withheld`] を取り出すとき。見えたものは、いつも
//! 答えを取り出すときのもの: 依頼を実行したときより、古いことはない。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use aoto_core::{AssetId, FrameSpan, Identity, Project};
use aoto_file::{AssetCheck, Looking};
use aoto_ipc::{AssetDepth, AssetState, AssetStatus, DocumentId, Looked, SampleOutline};
use aoto_pcm::Sample;

use crate::app::asset_state;
use crate::document::Document;
use crate::jobs::Disk;

/// 答えの、まだしていない仕上げ。
#[derive(Clone)]
pub(crate) struct Later {
    pub(crate) look: Option<Arc<Look>>,
    pub(crate) picture: Option<Picture>,
}

impl Later {
    /// する。`project` は、答えに載っているプロジェクト。
    pub(crate) fn done(self, project: &Project) -> Looked {
        let outline = self.picture.map(|picture| Box::new(picture.draw()));
        let look = self.look.map(|look| look.at(project));
        Looked {
            sample_outline: outline,
            ..look.unwrap_or_default()
        }
    }
}

/// 音声ファイルを、どこで見るか。見るのは 1 度だけ: 取り出すのを待っている知らせは、同じものを分け合う ([`crate::App::news`])。
pub(crate) struct Look {
    files: Disk,
    /// 答えを作ったときのフォルダ。使えなければ、どのファイルの状態でもあるもの。
    folder: Result<(PathBuf, Looking), AssetCheck>,
    /// どの文書の、どのプロジェクトファイルか。
    of: (DocumentId, Option<PathBuf>),
    /// 見はじめたか。
    begun: AtomicBool,
    seen: OnceLock<Looked>,
}

impl Look {
    pub(crate) fn new(
        files: Disk,
        folder: Result<(PathBuf, Looking), AssetCheck>,
        of: (DocumentId, Option<PathBuf>),
    ) -> Self {
        Self {
            files,
            folder,
            of,
            begun: AtomicBool::new(false),
            seen: OnceLock::new(),
        }
    }

    /// いまの文書 `document` の知らせにも使えるか。もう見はじめていたら、使えない: 見えたものが、知らせより古いかもしれない。
    /// フォルダがなかったときも、使わない: そのあとで戻っているかもしれない (何も開いていないので、いくつあってもよい)。
    pub(crate) fn serves(&self, document: &Document) -> bool {
        !self.begun.load(Ordering::SeqCst)
            && self
                .folder
                .as_ref()
                .is_ok_and(|(_, inside)| inside.is_open())
            && self.of.0 == document.id()
            && self.of.1.as_deref() == document.path()
    }

    fn at(&self, project: &Project) -> Looked {
        let seen = self.seen.get_or_init(|| {
            self.begun.store(true, Ordering::SeqCst);
            self.look(project)
        });
        seen.clone()
    }

    fn look(&self, project: &Project) -> Looked {
        let assets = &project.assets;
        if assets.is_empty() {
            return Looked::default();
        }
        let contents = assets.iter().map(|asset| &asset.source.content);
        let checks = match &self.folder {
            Ok((_, inside)) => inside.check(&*self.files, contents),
            Err(check) => vec![*check; assets.len()],
        };
        let states = assets.iter().zip(checks);
        let states: Vec<AssetState> = states
            .map(|(asset, check)| asset_state(asset, check, AssetDepth::Length))
            .collect();
        let folder = self.folder.as_ref().ok();
        Looked {
            asset_help: self.help(project, &states),
            asset_folder: folder.map(|(path, _)| path.to_string_lossy().into_owned()),
            assets: states,
            sample_outline: None,
        }
    }

    /// 足りない音声ファイルがあるときの、探したフォルダと、戻し方。
    fn help(&self, project: &Project, states: &[AssetState]) -> Option<String> {
        let missing = |state: &&AssetState| state.state == AssetStatus::Missing;
        let count = states.iter().filter(missing).count();
        let (path, inside) = self.folder.as_ref().ok().filter(|_| count > 0)?;
        let mut help = vec![format!(
            "{count} audio file(s) are not in {}.",
            path.display()
        )];
        if let Some(project) = self.of.1.as_deref().and_then(Path::file_name) {
            help.push(format!("That folder goes with the project file by its name: if {} was renamed or copied without its folder, \
                 rename (or copy) the old `<old name>.assets` folder to that name, or copy what is missing \
                 from it with `asset-collect <FOLDER>`.",
                Path::new(project).display()
            ));
        }
        help.push("To bring back one file, use `asset-locate <ASSET> <FILE>`.".to_owned());
        let gone = project.assets.iter().zip(states);
        let gone = gone.filter(|(_, state)| missing(state));
        let quarantined = gone
            .filter(|(asset, _)| inside.is_quarantined(&asset.source.content))
            .count();
        if quarantined > 0 {
            help.push(format!("{quarantined} of them are in the quarantine there: `aoto --live asset-restore` puts them back."
            ));
        }
        Some(help.join(" "))
    }
}

/// 描く波形。描けることは、もう確かめてある。
#[derive(Clone)]
pub(crate) struct Picture {
    pub(crate) named: (AssetId, Identity),
    pub(crate) sound: Sample,
    pub(crate) span: FrameSpan,
    /// 点の数。`None` なら、全体の、作ってある絵。
    pub(crate) points: Option<u16>,
}

impl Picture {
    fn draw(self) -> SampleOutline {
        let Self {
            named,
            sound,
            span,
            points,
        } = self;
        let frames = sound.frames();
        let at = |frame: u64| usize::try_from(frame).unwrap_or(frames);
        let points = match points {
            Some(points) => sound.outline_of(&(at(span.start)..at(span.end)), points.into()),
            None => sound.outline().to_vec(),
        };
        SampleOutline::new(named, span, points, sound.onsets())
    }
}

#[cfg(test)]
mod tests;
