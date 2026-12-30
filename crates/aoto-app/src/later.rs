//! アプリの錠を放してからする、答えの仕上げ: 使っている音声ファイルを見ることと、波形の一部を描くこと。
//!
//! どちらも、かかる時間が、音の数や長さや、ディスクの速さで決まる。錠を持ったまますると、そのあいだ、ほかの依頼がすべて待つ。
//! だから、錠の中では「何を見るか」だけを決めて ([`Later`])、見るのは [`crate::Withheld`] を取り出すとき。見えたものは、いつも
//! 答えを取り出すときのもの: 依頼を実行したときより、古いことはない。

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use aoto_core::{AssetId, FrameSpan, Identity, Project};
use aoto_file::{AssetCheck, Looking};
use aoto_ipc::{AssetDepth, AssetState, AssetStatus, Looked, SampleOutline};
use aoto_pcm::Sample;

use crate::app::asset_state;
use crate::jobs::Disk;

/// 答えの、まだしていない仕上げ。
#[derive(Clone)]
pub(crate) struct Later {
    pub(crate) look: Option<Look>,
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

/// 音声ファイルを、どこで見るか。
#[derive(Clone)]
pub(crate) struct Look {
    pub(crate) files: Disk,
    /// 答えを作ったときのフォルダ。使えなければ、どのファイルの状態でもあるもの。
    pub(crate) folder: Result<(PathBuf, Arc<Looking>), AssetCheck>,
    /// プロジェクトファイルの名前。
    pub(crate) project: Option<OsString>,
}

impl Look {
    fn at(&self, project: &Project) -> Looked {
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
        if let Some(project) = &self.project {
            help.push(format!("That folder goes with the project file by its name: if {} was renamed or copied without its folder, \
                 rename (or copy) the old `<old name>.assets` folder to that name, or copy what is missing \
                 from it with `asset-collect <FOLDER>`.",
                project.display()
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
