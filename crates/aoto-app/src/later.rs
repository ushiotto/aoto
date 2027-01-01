//! アプリの錠を放してからする、答えの仕上げ: 使っている音声ファイルを見ること、波形の一部を描くこと、テンポを聞くこと。
//!
//! どれも、かかる時間が、音の数や長さや、ディスクの速さで決まる。錠を持ったまますると、そのあいだ、ほかの依頼がすべて待つ。
//! だから、錠の中では「何を見るか」だけを決めて ([`Later`])、見るのは [`crate::Withheld`] を取り出すとき。見えたものは、いつも
//! 答えを取り出すときのもの: 依頼を実行したときより、古いことはない。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use aoto_core::{AssetId, AssetSource, Bpm, FrameSpan, Identity, Project};
use aoto_file::assets::{Kept, Seen};
use aoto_file::AssetCheck;
use aoto_ipc::{
    AssetDepth, AssetState, AssetStatus, ClipTempo, DocumentId, Looked, SampleOutline,
    TableOutline, TempoMatch,
};
use aoto_pcm::{Sample, Samples, Streamed, Table};

use crate::app::asset_state;
use crate::jobs::Disk;
use crate::keeping::{Parting, Shared};
use crate::tempos::{self, Hand};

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
            Some(Picture::Tempo(listening)) => {
                looked.clip_tempo = Some(Box::new(listening.listen()));
            }
            None => {}
        }
        looked
    }
}

/// 音声ファイルを、どこで見るか。見るのは 1 度だけ: 取り出すのを待っている知らせは、同じものを分け合う ([`crate::App::news`])。
pub(crate) struct Look {
    /// 答えを作ったときの文書。
    document: DocumentId,
    files: Disk,
    /// 答えを作ったときの文書のフォルダ。置く場所がなければ `None`。
    place: Option<Shared>,
    /// プロジェクトファイル。
    project_file: Option<PathBuf>,
    /// 見はじめたか。
    begun: AtomicBool,
    /// アプリが、何回見たか。見はじめるときに、番号を取る ([`Looked::look`])。
    looks: Arc<AtomicU64>,
    /// この答えを作るまでに、何回見はじめていたか。
    after: u64,
    seen: OnceLock<Looked>,
}

impl Look {
    pub(crate) fn new(
        document: DocumentId,
        files: Disk,
        place: Option<Shared>,
        project_file: Option<PathBuf>,
        looks: Arc<AtomicU64>,
    ) -> Self {
        Self {
            document,
            files,
            place,
            project_file,
            begun: AtomicBool::new(false),
            after: looks.load(Ordering::SeqCst),
            looks,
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
            let look = self.looks.fetch_add(1, Ordering::SeqCst).saturating_add(1);
            Looked {
                look: Some(look),
                ..self.look(project)
            }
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
            look: None,
            asset_help: seen.and_then(|seen| self.help(seen, project, &states)),
            asset_folder: folder.map(|path| path.to_string_lossy().into_owned()),
            assets: states,
            sample_outline: None,
            table_outline: None,
            clip_tempo: None,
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

/// 答えから切り離した、まだ見ていない音声ファイルと、閉じていない前のフォルダ ([`crate::Withheld::apart`])。
///
/// **手放すのも、止まってよいスレッドで。** 答えないドライブでは、見ることだけでなく、フォルダを閉じることも返らない。
#[must_use = "run するか、止まってよいスレッドで手放す"]
pub struct Looking {
    pub(crate) look: Option<(Arc<Look>, Arc<Project>)>,
    pub(crate) parting: Vec<Parting>,
}

/// [`Looking`] が、どこの何を見るか。持っていても、フォルダを開いたままにしない。
#[derive(Debug, Clone)]
pub struct Sight {
    /// どの文書のものか。
    pub document: DocumentId,
    /// この答えを作るまでに、何回見はじめていたか ([`aoto_ipc::OnDisk::Looking`])。
    pub after: u64,
    place: Option<Weak<Kept>>,
    project: Arc<Project>,
}

impl Sight {
    /// 同じフォルダを見るか。
    #[must_use]
    pub fn is_same_place(&self, other: &Self) -> bool {
        match (&self.place, &other.place) {
            (Some(own), Some(other)) => own.ptr_eq(other),
            (None, None) => true,
            _ => false,
        }
    }

    /// 使っている音声ファイルがないか。見るのは、フォルダを押さえるためだけ。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.project.assets.is_empty()
    }

    /// 見えたものを、そのまま `other` の答えにも使えるか: 同じフォルダの、同じ音声ファイル。
    #[must_use]
    pub fn serves(&self, other: &Self) -> bool {
        self.is_same_place(other) && self.project.assets == other.project.assets
    }
}

impl Looking {
    /// 見るもの。閉じるだけなら `None`。
    #[must_use]
    pub fn sight(&self) -> Option<Sight> {
        let (look, project) = self.look.as_ref()?;
        Some(Sight {
            document: look.document,
            after: look.after,
            place: look.place.as_ref().map(Shared::to_kept),
            project: Arc::clone(project),
        })
    }

    /// 何もすることがないか。
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.look.is_none() && self.parting.is_empty()
    }

    /// 見る。終わったら `seen` に渡し、そのあとで、前のフォルダを閉じる。
    pub fn run(self, seen: impl FnOnce(Looked)) {
        let Self { look, parting } = self;
        if let Some((look, project)) = look {
            seen(look.at(&project));
        }
        drop(parting);
    }
}

/// 描くもの。描けることは、もう確かめてある。
#[derive(Clone)]
pub(crate) enum Picture {
    Sound(Drawing),
    /// 表の、並んだ波形のすべて。
    Table((AssetId, Identity), Table),
    /// 絵ではないが、同じように、読み込んだ音から作る。
    Tempo(Listening),
}

/// 絵のもとになる音。
#[derive(Clone)]
pub(crate) enum Drawn {
    Whole(Sample),
    /// 少しずつ読む音の記録。拡大すると粗い (1,024 フレームごとの最小と最大から描く)。
    Pieces(Streamed),
}

impl Drawn {
    pub(crate) fn of(samples: &Samples, source: &AssetSource) -> Option<Self> {
        let whole = samples.get(source).cloned().map(Self::Whole);
        whole.or_else(|| samples.streamed(source).cloned().map(Self::Pieces))
    }

    pub(crate) fn frames(&self) -> usize {
        match self {
            Self::Whole(sound) => sound.frames(),
            Self::Pieces(record) => record.frames(),
        }
    }
}

/// 描く波形。
#[derive(Clone)]
pub(crate) struct Drawing {
    pub(crate) named: (AssetId, Identity),
    pub(crate) sound: Drawn,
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
        let part = at(span.start)..at(span.end);
        let (points, onsets) = match (&sound, points) {
            (Drawn::Whole(sound), Some(n)) => (sound.outline_of(&part, n.into()), sound.onsets()),
            (Drawn::Whole(sound), None) => (sound.outline().to_vec(), sound.onsets()),
            (Drawn::Pieces(own), Some(n)) => (own.outline_of(&part, n.into()), own.onsets()),
            (Drawn::Pieces(own), None) => (own.outline().to_vec(), own.onsets()),
        };
        SampleOutline::new(named, span, points, onsets)
    }
}

/// テンポを聞く範囲。音があることは、もう確かめてある。
#[derive(Clone)]
pub(crate) struct Listening {
    pub(crate) named: (AssetId, Identity),
    pub(crate) named_bpm: Option<Bpm>,
    pub(crate) sound: Sample,
    /// 音の中にある。
    pub(crate) span: FrameSpan,
    pub(crate) hand: Hand,
}

impl Listening {
    fn listen(self) -> ClipTempo {
        let Self {
            named: (asset, content),
            named_bpm,
            sound,
            span,
            hand,
        } = self;
        let frames = sound.frames();
        let at = |frame: u64| usize::try_from(frame).unwrap_or(frames);
        let mut beat = sound.beat(&(at(span.start)..at(span.end)));
        if let Ok(beat) = &mut beat {
            // 範囲の頭からではなく、ファイルの頭から。
            beat.first = beat.first.map(|first| first.saturating_add(span.start));
        }
        let estimate = tempos::estimate(beat);
        let beside_name = TempoMatch::beside(named_bpm, &estimate);
        let rate = sound.rate().hz();
        ClipTempo {
            asset,
            content,
            span,
            sample_rate: rate,
            named_bpm,
            estimate,
            beside_name,
            offers: hand.offers((named_bpm, beside_name), &estimate, (span, rate)),
        }
    }
}

#[cfg(test)]
mod tests;
