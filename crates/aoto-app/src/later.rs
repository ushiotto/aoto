//! アプリの錠を放してからする、答えの仕上げ: 使っている音声ファイルを見ることと、波形の一部を描くこと。
//!
//! どちらも、かかる時間が、音の数や長さや、ディスクの速さで決まる。錠を持ったまますると、そのあいだ、ほかの依頼がすべて待つ。
//! だから、錠の中では「何を見るか」だけを決めて ([`Later`])、見るのは [`crate::Withheld`] を取り出すとき。見えたものは、いつも
//! 答えを取り出すときのもの: 依頼を実行したときより、古いことはない。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use aoto_core::{AssetId, FrameSpan, Identity, Project};
use aoto_file::{assets::Seen, AssetCheck};
use aoto_ipc::{AssetDepth, AssetState, AssetStatus, Looked, SampleOutline, TableOutline};
use aoto_pcm::{Sample, Table};

use crate::app::asset_state;
use crate::jobs::Disk;
use crate::keeping::Shared;

/// 答えの、まだしていない仕上げ。
#[derive(Clone)]
pub(crate) struct Later {
    pub(crate) look: Option<Arc<Look>>,
    pub(crate) picture: Option<Picture>,
}

impl Later {
    /// する。`project` は、答えに載っているプロジェクト。
    pub(crate) fn done(self, project: &Project) -> Looked {
        let look = self.look.map(|look| look.at(project));
        let mut looked = look.unwrap_or_default();
        match self.picture {
            Some(Picture::Sound(drawing)) => looked.sample_outline = Some(Box::new(drawing.draw())),
            Some(Picture::Table((asset, content), table)) => {
                let waves = table.texts();
                looked.table_outline = Some(Box::new(TableOutline {
                    asset,
                    content,
                    waves,
                }));
            }
            None => {}
        }
        looked
    }
}

/// 音声ファイルを、どこで見るか。見るのは 1 度だけ: 取り出すのを待っている知らせは、同じものを分け合う ([`crate::App::news`])。
pub(crate) struct Look {
    files: Disk,
    /// 答えを作ったときの文書のフォルダ。置く場所がなければ `None`。
    place: Option<Shared>,
    /// プロジェクトファイル。
    project_file: Option<PathBuf>,
    /// 見はじめたか。
    begun: AtomicBool,
    seen: OnceLock<Looked>,
}

impl Look {
    pub(crate) fn new(files: Disk, place: Option<Shared>, project_file: Option<PathBuf>) -> Self {
        Self {
            files,
            place,
            project_file,
            begun: AtomicBool::new(false),
            seen: OnceLock::new(),
        }
    }

    /// いまの文書のフォルダ `now` の知らせにも使えるか。もう見はじめていたら、使えない: 見えたものが、知らせより古いかもしれない。
    pub(crate) fn serves(&self, now: Option<&Shared>) -> bool {
        let same = self.place.as_ref().zip(now);
        !self.begun.load(Ordering::SeqCst) && same.is_some_and(|(own, now)| own.is(now))
    }

    fn at(&self, project: &Project) -> Looked {
        let seen = self.seen.get_or_init(|| {
            self.begun.store(true, Ordering::SeqCst);
            self.look(project)
        });
        seen.clone()
    }

    fn look(&self, project: &Project) -> Looked {
        // 使っている音がなくても、押さえるために開き直す。
        let seen = self.place.as_ref().map(|place| place.look(&*self.files));
        let assets = &project.assets;
        if assets.is_empty() {
            return Looked::default();
        }
        let contents = assets.iter().map(|asset| &asset.source.content);
        let checks = match &seen {
            Some(seen) => seen.inside().check(&*self.files, contents),
            None => vec![AssetCheck::Missing; assets.len()],
        };
        let states = assets.iter().zip(checks);
        let states: Vec<AssetState> = states
            .map(|(asset, check)| asset_state(asset, check, AssetDepth::Length))
            .collect();
        let seen = seen.as_deref();
        let folder = seen.and_then(Seen::path);
        Looked {
            asset_help: seen.and_then(|seen| self.help(seen, project, &states)),
            asset_folder: folder.map(|path| path.to_string_lossy().into_owned()),
            assets: states,
            sample_outline: None,
            table_outline: None,
        }
    }

    /// 足りない音声ファイルがあるときの、探したフォルダと、戻し方。
    fn help(&self, seen: &Seen, project: &Project, states: &[AssetState]) -> Option<String> {
        let missing = |state: &&AssetState| state.state == AssetStatus::Missing;
        let count = states.iter().filter(missing).count();
        let path = seen.path().filter(|_| count > 0)?;
        let mut help = vec![format!(
            "{count} audio file(s) are not in {}.",
            path.display()
        )];
        if let Some(project) = self.project_file.as_deref().and_then(Path::file_name) {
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
            .filter(|(asset, _)| seen.inside().is_quarantined(&asset.source.content))
            .count();
        if quarantined > 0 {
            help.push(format!("{quarantined} of them are in the quarantine there: `aoto --live asset-restore` puts them back."
            ));
        }
        Some(help.join(" "))
    }
}

/// 描くもの。描けることは、もう確かめてある。
#[derive(Clone)]
pub(crate) enum Picture {
    Sound(Drawing),
    /// 表の、並んだ波形のすべて。
    Table((AssetId, Identity), Table),
}

/// 描く波形。
#[derive(Clone)]
pub(crate) struct Drawing {
    pub(crate) named: (AssetId, Identity),
    pub(crate) sound: Sample,
    pub(crate) span: FrameSpan,
    /// 点の数。`None` なら、全体の、作ってある絵。
    pub(crate) points: Option<u16>,
}

impl Drawing {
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
