//! サンプラーが鳴らす音の読み込み。依頼ではない: いまの文書が要るものを見て、`App` が自分で始める。
//!
//! ```text
//! 依頼が通る ─▶ 要るもの (サンプラーのトラックの順) のうち、まだないものを 1 つ選ぶ ─▶ Load (長い。App の外)
//!     ▲                                                                              │
//!     └──────────── App::execute(Loaded): 置き場に入れ、鳴らす側へ渡す (短い) ◀───────┘
//! ```
//!
//! - 要るものは、そのつど文書から決める ([`fitting`])。始めた・終わったを別に覚えて合わせるものがないので、Undo でも、
//!   文書が替わっても、保存でフォルダが移っても、次の依頼のあとに、いまの文書に要るものへ向かう。
//! - 音は中身の指紋で引く ([`aoto_pcm::Shelf`])。違う音が、前の音の名前で鳴ることはない。レートは変えずに置くので、
//!   出力のレートが変わっても、開き直しても、読み直さない。
//! - 読めない音があっても、文書は開き、ほかの音は鳴る。そのトラックは無音で、理由が [`aoto_ipc::View::samples`] に出る。
//! - 音声ファイルの仕事 ([`crate::jobs`]) とは別の列: 取り込みを待たせず、取り込みに断られもしない。
//!
//! # 大きさの上限
//!
//! いま要る音は、合わせて [`SAMPLE_BUDGET_BYTES`] まで。トラックの順に入るだけ入れ、入らないものは読まずに `over_budget` と言う
//! (大きさは台帳の値から、読む前に分かる)。いま使っていない音は、同じ上限の余りにだけ残す。取り替えのあいだは、
//! 前の音をまだ誰かが鳴らしていることがあるので、置き場そのものの上限は、その 2 倍。

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aoto_core::{AssetSource, Identity, Project};
use aoto_file::{AssetCheck, AssetFolder, Depth, Disk, Progress, Unloaded};
use aoto_ipc::{SampleState, SampleStatus};
use aoto_pcm::{resident_bytes, Pcm, Samples, Shelf};

use crate::jobs;

/// プロジェクトが 1 度に使える、読み込んだ音の大きさ (バイト)。48 kHz のステレオで約 23 分。
pub const SAMPLE_BUDGET_BYTES: u64 = 512 << 20;

/// 音の読み込みを進める先。アプリ本体が、スレッドを 1 つ持ってつなぐ ([`crate::App::with_loader`])。
///
/// 受け取ったものを [`Load::run`] し、返ったものを、同じ `App` の [`crate::App::execute`] に渡す。
/// `execute` の中から呼ばれるので、待たず、`App` に戻らない。
pub trait SampleLoader: Send {
    /// 読み込みを渡す。前に渡したものの [`Loaded`] を受け取るまで、次は渡さない。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。
    fn load(&mut self, load: Load) -> Result<(), String>;
}

/// 音 1 つの読み込み。`App` を借りていないので、ほかのスレッドで進められる。
#[must_use = "run して、返ったものを App::execute に渡すまで、次の読み込みは始まらない"]
pub struct Load {
    files: jobs::Disk,
    folder: AssetFolder,
    source: AssetSource,
    progress: Arc<Progress>,
}

/// 終わった読み込み。[`crate::App::execute`] に渡す。
#[must_use = "App::execute に渡すまで、次の読み込みは始まらない"]
pub struct Loaded {
    content: Identity,
    outcome: Result<Pcm, Unloaded>,
}

impl Load {
    /// 読む。長くかかる。`App` には触らない。中で panic しても、読めなかったものとして返る。
    pub fn run(self) -> Loaded {
        let read = || (self.folder).load(&self.files, &self.source, &self.progress);
        Loaded {
            content: self.source.content,
            outcome: catch_unwind(AssertUnwindSafe(read)).unwrap_or(Err(Unloaded::Unreadable)),
        }
    }
}

/// 読めなかった音。ファイルの見た目か、探すフォルダが変わったら、読み直す。
struct Failed {
    why: Unloaded,
    place: Place,
}

/// 音のファイルを、どこで探し、どう見えたか。
#[derive(Clone, PartialEq, Eq)]
struct Place {
    folder: Option<PathBuf>,
    seen: AssetCheck,
}

impl Place {
    fn of(folder: Option<&AssetFolder>, content: Identity) -> Self {
        let check = folder.and_then(|folder| folder.check([&content], Depth::Quick).pop());
        Self {
            folder: folder.map(AssetFolder::path),
            seen: check.unwrap_or(AssetCheck::Missing),
        }
    }
}

struct Running {
    content: Identity,
    progress: Arc<Progress>,
    /// 読みはじめたときの、ファイルの見え方。
    place: Place,
}

/// 読み込んだ音と、読み込みの世話。
pub(crate) struct Library {
    shelf: Shelf,
    /// 進める先。なければ (ファイルモード、テスト)、読み込まず、状態も言わない。
    pub(crate) loader: Option<Box<dyn SampleLoader>>,
    running: Option<Running>,
    failed: BTreeMap<Identity, Failed>,
}

/// サンプラーが使っている音。トラックの順で、同じ中身は 1 度だけ。
fn needed(project: &Project) -> Vec<&AssetSource> {
    let mut seen = BTreeSet::new();
    let used = project.tracks.iter().filter_map(aoto_core::Track::sample);
    let assets = used.filter_map(|id| project.assets.iter().find(|asset| asset.id == id));
    assets
        .map(|asset| &asset.source)
        .filter(|source| seen.insert(source.content))
        .collect()
}

fn size_of_sound(source: &AssetSource) -> u64 {
    resident_bytes(source.frames, source.channels)
}

/// 使っている音のうち、上限 `budget` に入るもの。
fn fitting(project: &Project, budget: u64) -> Vec<&AssetSource> {
    let mut left = budget;
    let mut fits = needed(project);
    fits.retain(|source| {
        let rest = left.checked_sub(size_of_sound(source));
        left = rest.unwrap_or(left);
        rest.is_some()
    });
    fits
}

const fn status_of(why: Unloaded) -> SampleStatus {
    match why {
        Unloaded::Missing => SampleStatus::Missing,
        Unloaded::Damaged => SampleStatus::Damaged,
        Unloaded::Unreadable => SampleStatus::Unreadable,
        Unloaded::NoMemory => SampleStatus::NoMemory,
        Unloaded::Cancelled => SampleStatus::Loading,
    }
}

/// 使っている音の状態。`ask` は、上限に入る音の状態。
fn states(
    project: &Project,
    budget: u64,
    samples: &Samples,
    ask: impl Fn(&Identity) -> SampleStatus,
) -> Vec<SampleState> {
    let fits: BTreeSet<Identity> = fitting(project, budget)
        .into_iter()
        .map(|source| source.content)
        .collect();
    let used: BTreeSet<_> = project
        .tracks
        .iter()
        .filter_map(aoto_core::Track::sample)
        .collect();
    let assets = project.assets.iter();
    assets
        .filter(|asset| used.contains(&asset.id))
        .map(|asset| {
            let content = &asset.source.content;
            let sound = samples.get(content);
            SampleState {
                asset: asset.id,
                state: match sound {
                    Some(_) => SampleStatus::Ready,
                    None if fits.contains(content) => ask(content),
                    None => SampleStatus::OverBudget,
                },
                bytes: size_of_sound(&asset.source),
                broken_samples: sound.map_or(0, |sound| sound.broken_samples()),
            }
        })
        .collect()
}

impl Library {
    pub(crate) const fn new() -> Self {
        Self {
            shelf: Shelf::new(2 * SAMPLE_BUDGET_BYTES),
            loader: None,
            running: None,
            failed: BTreeMap::new(),
        }
    }

    /// `project` が鳴らす音のうち、もう読み込んであるもの。
    pub(crate) fn lend(&mut self, project: &Project) -> Samples {
        let fits = fitting(project, SAMPLE_BUDGET_BYTES);
        let contents = || fits.iter().map(|source| &source.content);
        self.shelf.touch(contents());
        self.shelf.lend(contents())
    }

    /// 使っている音の状態。読み込まないアプリでは、空。
    pub(crate) fn states(&self, project: &Project, samples: &Samples) -> Vec<SampleState> {
        if self.loader.is_none() {
            return Vec::new();
        }
        states(project, SAMPLE_BUDGET_BYTES, samples, |content| {
            let failed = self.failed.get(content);
            failed.map_or(SampleStatus::Loading, |failed| status_of(failed.why))
        })
    }

    /// 読めなかったことを忘れる: 次に、もう 1 度読む。
    pub(crate) fn retry(&mut self) {
        self.failed.clear();
    }

    /// 進めている読み込みをやめる。
    pub(crate) fn stop(&mut self) {
        if let Some(running) = &self.running {
            running.progress.cancel();
        }
    }

    /// `project` に要る音のうち、まだないものを 1 つ、読みはじめる。もう要らないものを読んでいたら、やめさせる。
    /// `folder` は、音声ファイルのフォルダ (使えなければ `None`)。
    pub(crate) fn load_next(
        &mut self,
        files: &jobs::Disk,
        project: &Project,
        folder: impl Fn() -> Option<AssetFolder>,
    ) {
        if self.loader.is_none() {
            return;
        }
        let fits = fitting(project, SAMPLE_BUDGET_BYTES);
        if let Some(running) = &self.running {
            if !fits.iter().any(|source| source.content == running.content) {
                running.progress.cancel();
            }
            return;
        }
        let resident = &self.shelf;
        let mut waiting = fits
            .into_iter()
            .filter(|source| resident.get(&source.content).is_none())
            .peekable();
        if waiting.peek().is_none() {
            return;
        }
        let folder = folder();
        let failed = &self.failed;
        let next = waiting.find(|source| {
            let failed = failed.get(&source.content);
            failed.is_none_or(|failed| failed.place != Place::of(folder.as_ref(), source.content))
        });
        let Some(source) = next else {
            return;
        };
        let content = source.content;
        let place = Place::of(folder.as_ref(), content);
        let failed = |why| Failed {
            why,
            place: place.clone(),
        };
        let Some(folder) = folder else {
            self.failed.insert(content, failed(Unloaded::Missing));
            return;
        };
        // いま使っていない音は、上限の余りにだけ残す。
        (self.shelf).trim(SAMPLE_BUDGET_BYTES.saturating_sub(size_of_sound(source)));
        let progress = Arc::new(Progress::default());
        let load = Load {
            files: Arc::clone(files),
            folder,
            source: source.clone(),
            progress: Arc::clone(&progress),
        };
        let given = self.loader.as_mut().map(|loader| loader.load(load));
        if given == Some(Ok(())) {
            self.failed.remove(&content);
            self.running = Some(Running {
                content,
                progress,
                place,
            });
        } else {
            self.failed.insert(content, failed(Unloaded::Unreadable));
        }
    }

    /// 終わった読み込みを受け取る。返すのは、文書から見えるものが変わったか。
    pub(crate) fn take(&mut self, loaded: Loaded) -> bool {
        let Loaded { content, outcome } = loaded;
        let running = (self.running).take_if(|running| running.content == content);
        let Some(running) = running else {
            return false;
        };
        let stored = outcome.and_then(|pcm| {
            (self.shelf).trim(SAMPLE_BUDGET_BYTES.saturating_sub(pcm.bytes()));
            let stored = self.shelf.insert(content, pcm);
            // 前の音を、まだ誰かが鳴らしている。
            stored.map(drop).map_err(|_| Unloaded::NoMemory)
        });
        match stored {
            // やめたのは、ファイルのせいではない。要るなら、次に、はじめから読む。
            Err(Unloaded::Cancelled) => false,
            Err(why) => {
                let place = running.place;
                self.failed.insert(content, Failed { why, place });
                true
            }
            Ok(()) => true,
        }
    }
}

/// アプリなしで (ファイルの書き出しのために) 読み込んだ音。
pub struct Gathered {
    pub samples: Samples,
    /// 使っている音の状態。[`SampleStatus::Ready`] でないものは、鳴らない。
    pub states: Vec<SampleState>,
}

/// `project` のサンプラーが鳴らす音を、音声ファイルのフォルダ `folder` ([`aoto_ipc::View::asset_folder`]) からすべて読む。上限と、読めないときの扱いは、アプリと同じ。
/// 読み終わるまで返らない。
#[must_use]
pub fn gather(project: &Project, folder: Option<&Path>) -> Gathered {
    let mut shelf = Shelf::new(SAMPLE_BUDGET_BYTES);
    let mut failed = BTreeMap::new();
    let folder = folder.map(AssetFolder::at);
    let fits = fitting(project, SAMPLE_BUDGET_BYTES);
    for source in &fits {
        let loaded = match &folder {
            Some(Ok(folder)) => folder.load(&Disk, source, &Progress::default()),
            Some(Err(_)) => Err(Unloaded::Unreadable),
            None => Err(Unloaded::Missing),
        };
        let stored = loaded.and_then(|pcm| {
            let stored = shelf.insert(source.content, pcm);
            stored.map(drop).map_err(|_| Unloaded::NoMemory)
        });
        if let Err(why) = stored {
            failed.insert(source.content, why);
        }
    }
    let samples = shelf.lend(fits.iter().map(|source| &source.content));
    let states = states(project, SAMPLE_BUDGET_BYTES, &samples, |content| {
        let why = failed.get(content).copied();
        status_of(why.unwrap_or(Unloaded::Unreadable))
    });
    Gathered { samples, states }
}
