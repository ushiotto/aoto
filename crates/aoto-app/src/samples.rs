//! サンプラーとオーディオクリップが鳴らす音の読み込み。依頼ではない: いまの文書が要るものを見て、`App` が自分で始める。
//!
//! ```text
//! 依頼が通る ─▶ 要るもの (トラックの順。中はシーンの順) のうち、まだないものを 1 つ選ぶ ─▶ Load (長い。App の外)
//!     ▲                                                                              │
//!     └──────────── App::execute(Loaded): 置き場に入れ、鳴らす側へ渡す (短い) ◀───────┘
//! ```
//!
//! - 要るものは、そのつど文書から決める ([`fitting`])。始めた・終わったを別に覚えて合わせるものがないので、Undo でも、
//!   文書が替わっても、保存でフォルダが移っても、次の依頼のあとに、いまの文書に要るものへ向かう。
//! - 音は、中身の指紋と、長さ・チャンネル・レートの組で引く ([`aoto_pcm::SoundKey`])。違う音が前の音の名前で鳴ることも、形式を
//!   偽った参照が、別の参照のために読んだ音で鳴ることもない。レートは変えずに置くので、出力のレートが変わっても、開き直しても、
//!   読み直さない。
//! - 読めない音があっても、文書は開き、ほかの音は鳴る。そのトラックは無音で、理由が [`aoto_ipc::View::samples`] に出る。
//! - 音声ファイルの仕事 ([`crate::jobs`]) とは別の列: 取り込みを待たせず、取り込みに断られもしない。
//!
//! # 大きさの上限
//!
//! いま要る音 (起動していないクリップの音も: 起動したら、その場で鳴るように) は、合わせて上限 (アプリでは [`SAMPLE_BUDGET_BYTES`]) まで。トラックの順に入るだけ入れ、入らないものは読まずに
//! `over_budget` と言う。大きさは台帳の値から決めるので、読めた順にも、読めなかった音があるかにもよらず、書き出しと同じ答えになる
//! (台帳の値が実物と違う参照の音は、読み込まれない)。
//!
//! いま使っていない音は、同じ上限の余りにだけ残す。取り替えのあいだは、前の音をまだ誰かが鳴らしていることがあるので、置き場
//! そのものの上限は 2 倍。これには、前の音も、**読み込んでいる最中の音**も数える (場所は、読む前に取る: [`Shelf::reserve`])。
//! 場所がなければ、読まずに待つ (`waiting`)。ファイルのせいではないので、読めなかったことにはせず、前の音が返ってきたら読む:
//! 次の依頼か、[`crate::App::flush`] で。

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use aoto_core::{AssetSource, Identity, Project};
use aoto_file::{AssetCheck, AssetFolder, Disk, Looking, Progress, Unloaded};
use aoto_ipc::{SampleState, SampleStatus};
use aoto_pcm::{Pcm, Room, Samples, Shelf, SoundKey};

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

/// 進める側 (もう片方の口) に渡すだけ ([`crate::Worker`] と同じ)。
impl SampleLoader for Sender<Load> {
    fn load(&mut self, load: Load) -> Result<(), String> {
        self.send(load).map_err(|error| error.to_string())
    }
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
    key: SoundKey,
    outcome: Result<Pcm, Unloaded>,
}

impl Load {
    /// 読む。長くかかる。`App` には触らない。中で panic しても、読めなかったものとして返る。
    pub fn run(self) -> Loaded {
        let read = || (self.folder).load(&self.files, &self.source, &self.progress);
        Loaded {
            key: SoundKey::from(&self.source),
            outcome: catch_unwind(AssertUnwindSafe(read)).unwrap_or(Err(Unloaded::Unreadable)),
        }
    }
}

/// 読めなかった音。ファイルの見た目か、探すフォルダが変わったら、読み直す。
struct Failed {
    why: Unloaded,
    place: Place,
    /// メモリを確保できなかったなら、そのときの置き場の大きさ。それより減っていれば、読み直す。
    held: Option<u64>,
}

impl Failed {
    fn may_pass(&self, sounds: &Shelf, place: &Place) -> bool {
        self.place != *place || self.held.is_some_and(|held| sounds.bytes() < held)
    }
}

/// 音のファイルを、どこで探し、どう見えたか。
#[derive(Clone, PartialEq, Eq)]
struct Place {
    folder: Option<PathBuf>,
    seen: AssetCheck,
}

impl Place {
    fn of(folder: Option<(&AssetFolder, &Looking)>, files: &jobs::Disk, content: Identity) -> Self {
        let check = folder.and_then(|(_, inside)| inside.check(&**files, [&content]).pop());
        Self {
            folder: folder.map(|(folder, _)| folder.path()),
            seen: check.unwrap_or(AssetCheck::Missing),
        }
    }
}

struct Running {
    key: SoundKey,
    /// 置き場に空けてある場所。
    room: Room,
    progress: Arc<Progress>,
    /// 読みはじめたときの、ファイルの見え方。
    place: Place,
}

/// 読み込んだ音と、読み込みの世話。
pub(crate) struct Library {
    shelf: Shelf,
    /// いま要る音の、大きさの上限。
    budget: u64,
    /// 進める先。なければ (ファイルモード、テスト)、読み込まず、状態も言わない。
    loader: Option<Box<dyn SampleLoader>>,
    running: Option<Running>,
    failed: BTreeMap<SoundKey, Failed>,
    /// 場所が空くのを待っている音がある。
    waiting: bool,
}

/// サンプラーと、ドラムのパッドと、オーディオクリップが使っている音。同じ音は 1 度だけ。スロットのものが先 (トラックの順) で、曲だけが使うものは後ろ:
/// 曲に置いたもののために、スロットの音が上限からあふれることはない。
fn needed(project: &Project) -> Vec<&AssetSource> {
    let mut seen = BTreeSet::new();
    let slots = project.tracks.iter().flat_map(|track| {
        let clips = track.clips.iter().flatten();
        let clips = clips.filter_map(|clip| Some(clip.audio()?.asset));
        track.played().chain(clips)
    });
    let used = slots.chain(project.tracks.iter().flat_map(aoto_core::Track::sounds));
    let assets = used.filter_map(|id| project.assets.iter().find(|asset| asset.id == id));
    assets
        .map(|asset| &asset.source)
        .filter(|source| seen.insert(SoundKey::from(*source)))
        .collect()
}

/// 中身が `content` の音が、`project` の使う音の上限に入るか。
pub(crate) fn has_room_for(project: &Project, content: &Identity) -> bool {
    let fits = fitting(project, SAMPLE_BUDGET_BYTES);
    fits.iter().any(|source| source.content == *content)
}

/// 使っている音のうち、上限 `budget` に入るもの。
fn fitting(project: &Project, budget: u64) -> Vec<&AssetSource> {
    let mut left = budget;
    let mut fits = needed(project);
    fits.retain(|source| {
        let rest = left.checked_sub(SoundKey::from(*source).bytes());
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
    ask: impl Fn(&SoundKey) -> SampleStatus,
) -> Vec<SampleState> {
    let fits: BTreeSet<SoundKey> = fitting(project, budget)
        .into_iter()
        .map(SoundKey::from)
        .collect();
    let used: BTreeSet<_> = project
        .tracks
        .iter()
        .flat_map(aoto_core::Track::sounds)
        .collect();
    let assets = project.assets.iter();
    assets
        .filter(|asset| used.contains(&asset.id))
        .map(|asset| {
            let key = SoundKey::from(&asset.source);
            let sound = samples.get(&asset.source);
            SampleState {
                asset: asset.id,
                state: match sound {
                    Some(_) => SampleStatus::Ready,
                    None if fits.contains(&key) => ask(&key),
                    None => SampleStatus::OverBudget,
                },
                bytes: key.bytes(),
                broken_samples: sound.map_or(0, |sound| sound.broken_samples()),
            }
        })
        .collect()
}

impl Library {
    pub(crate) const fn new() -> Self {
        Self {
            shelf: Shelf::new(0),
            budget: 0,
            loader: None,
            running: None,
            failed: BTreeMap::new(),
            waiting: false,
        }
    }

    /// 読み込みを `loader` に任せる。いま要る音は、合わせて `budget` バイトまで。
    pub(crate) fn load_with(&mut self, loader: impl SampleLoader + 'static, budget: u64) {
        *self = Self {
            shelf: Shelf::new(budget.saturating_mul(2)),
            budget,
            loader: Some(Box::new(loader)),
            ..Self::new()
        };
    }

    /// `project` が鳴らす音のうち、もう読み込んであるもの。
    pub(crate) fn lend(&mut self, project: &Project) -> Samples {
        let fits = fitting(project, self.budget);
        let keys = || fits.iter().copied().map(SoundKey::from);
        self.shelf.touch(keys());
        let lent = self.shelf.lend(keys());
        self.shelf.trim(self.budget);
        lent
    }

    /// 使っている音の状態。読み込まないアプリでは、空。
    pub(crate) fn states(&self, project: &Project, samples: &Samples) -> Vec<SampleState> {
        if self.loader.is_none() {
            return Vec::new();
        }
        states(project, self.budget, samples, |key| {
            let running = self.running.as_ref();
            match self.failed.get(key) {
                _ if running.is_some_and(|running| running.key == *key) => SampleStatus::Loading,
                Some(failed) => status_of(failed.why),
                None if self.shelf.has_room(key.bytes()) => SampleStatus::Loading,
                None => SampleStatus::Waiting,
            }
        })
    }

    /// 場所が空くのを待っている音があるか。あれば、依頼がなくても、ときどき [`Library::load_next`] を呼ぶ。
    pub(crate) const fn is_waiting(&self) -> bool {
        self.waiting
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
        let fits = fitting(project, self.budget);
        if let Some(running) = &self.running {
            if !fits
                .iter()
                .any(|source| SoundKey::from(*source) == running.key)
            {
                running.progress.cancel();
            }
            return;
        }
        self.waiting = false;
        let mut missing = fits;
        missing.retain(|source| self.shelf.get(&SoundKey::from(*source)).is_none());
        if missing.is_empty() {
            return;
        }
        let folder = folder();
        // 開くのは 1 度だけ。フォルダが開けなければ、音の数だけ見に行くことはない。
        let inside = folder.as_ref().map(AssetFolder::look_inside);
        let mut chosen = None;
        for source in missing {
            let key = SoundKey::from(source);
            let place = Place::of(folder.as_ref().zip(inside.as_ref()), files, source.content);
            if !self.may_read(&key, &place) {
                continue;
            }
            if folder.is_none() {
                self.fail(key, Unloaded::Missing, place);
            } else if let Ok(room) = self.shelf.reserve(key.bytes()) {
                chosen = Some((source.clone(), key, place, room));
                break;
            } else {
                self.waiting = true;
            }
        }
        let (Some(folder), Some((source, key, place, room))) = (folder, chosen) else {
            return;
        };
        let progress = Arc::new(Progress::default());
        let load = Load {
            files: Arc::clone(files),
            folder,
            source,
            progress: Arc::clone(&progress),
        };
        let given = self.loader.as_mut().map(|loader| loader.load(load));
        if given == Some(Ok(())) {
            self.failed.remove(&key);
            self.running = Some(Running {
                key,
                room,
                progress,
                place,
            });
        } else {
            self.shelf.give_back(room);
            self.fail(key, Unloaded::Unreadable, place);
        }
    }

    /// 前に読めなかったことがあっても、いまなら読めるかもしれないか。
    /// メモリが足りなかったのなら、いま使っていない音を、先にすべて手放す。
    fn may_read(&mut self, key: &SoundKey, place: &Place) -> bool {
        let failed = self.failed.get(key);
        if failed.is_some_and(|failed| failed.held.is_some()) {
            self.shelf.trim(0);
            self.waiting = true;
        }
        failed.is_none_or(|failed| failed.may_pass(&self.shelf, place))
    }

    /// `place` は、読みはじめたときの見え方。そのあとで消えたのなら、覚えるのは「ない」: 戻ってきたときに、変わったと分かる。
    fn fail(&mut self, key: SoundKey, why: Unloaded, mut place: Place) {
        if why == Unloaded::Missing {
            place.seen = AssetCheck::Missing;
        }
        let held = (why == Unloaded::NoMemory).then(|| self.shelf.bytes());
        self.failed.insert(key, Failed { why, place, held });
    }

    /// 終わった読み込みを受け取る。返すのは、文書から見えるものが変わったか。
    pub(crate) fn take(&mut self, loaded: Loaded) -> bool {
        let Loaded { key, outcome } = loaded;
        let running = (self.running).take_if(|running| running.key == key);
        let Some(Running { room, place, .. }) = running else {
            return false;
        };
        let stored = match outcome {
            Ok(pcm) => {
                let stored = self.shelf.insert(room, *key.content(), pcm);
                stored.map(drop).map_err(|_| Unloaded::NoMemory)
            }
            Err(why) => {
                self.shelf.give_back(room);
                Err(why)
            }
        };
        match stored {
            // やめたのは、ファイルのせいではない。要るなら、次に、はじめから読む。
            Err(Unloaded::Cancelled) => false,
            Err(why) => {
                self.fail(key, why, place);
                true
            }
            Ok(()) => true,
        }
    }
}

/// アプリなしで (ファイルの書き出しのために) 読み込んだ音。
pub struct Gathered {
    // 捨てる順: 先に借りたものを返し、置き場が最後に解放する。
    samples: Samples,
    states: Vec<SampleState>,
    _shelf: Shelf,
}

impl Gathered {
    /// 鳴らす側に渡す音。写したものは、これより先に手放す (残っていると、その音のメモリは返らない)。
    #[must_use]
    pub const fn samples(&self) -> &Samples {
        &self.samples
    }

    /// 使っている音の状態。[`SampleStatus::Ready`] でないものは、鳴らない。
    #[must_use]
    pub fn states(&self) -> &[SampleState] {
        &self.states
    }
}

/// `project` のサンプラーとオーディオクリップが鳴らす音を、音声ファイルのフォルダ `folder` ([`aoto_ipc::View::asset_folder`]) からすべて読む。
/// 上限 `budget` と、読めないときの扱いは、アプリと同じ。読み終わるまで返らない。
#[must_use]
pub fn gather(project: &Project, folder: Option<&Path>, budget: u64) -> Gathered {
    let mut shelf = Shelf::new(budget);
    let mut failed = BTreeMap::new();
    let folder = folder.map(AssetFolder::at);
    let fits = fitting(project, budget);
    for source in &fits {
        let key = SoundKey::from(*source);
        let loaded = match &folder {
            Some(Ok(folder)) => folder.load(&Disk, source, &Progress::default()),
            Some(Err(_)) => Err(Unloaded::Unreadable),
            None => Err(Unloaded::Missing),
        };
        let stored = loaded.and_then(|pcm| {
            let room = shelf.reserve(key.bytes());
            let stored = room.and_then(|room| shelf.insert(room, source.content, pcm));
            stored.map(drop).map_err(|_| Unloaded::NoMemory)
        });
        if let Err(why) = stored {
            failed.insert(key, why);
        }
    }
    let samples = shelf.lend(fits.iter().copied().map(SoundKey::from));
    let states = states(project, budget, &samples, |key| {
        let why = failed.get(key).copied();
        status_of(why.unwrap_or(Unloaded::Unreadable))
    });
    Gathered {
        samples,
        states,
        _shelf: shelf,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::mpsc::channel;

    use aoto_core::{Command, Session};

    use super::*;

    /// メモリを確保できなかった音は、ファイルが変わらなくても、置き場が空いたら読み直す。空くまでは、読み直しを繰り返さない。
    #[test]
    fn a_failed_allocation_is_tried_again_only_when_something_was_let_go() {
        let mut session = Session::default();
        let source = |n: u8| AssetSource {
            name: "a.wav".to_owned(),
            content: Identity::from_digest(1_000, [n; 32]),
            channels: 1,
            sample_rate: 48_000,
            frames: 100,
        };
        let mut run = |command: Command| {
            session.dispatch(&command).expect("command");
            session.project().clone()
        };
        run(Command::TrackAdd {
            name: "T".to_owned(),
        });
        for n in [1, 2] {
            run(Command::AssetAdd {
                source: Box::new(source(n)),
            });
        }
        let mut choose = |asset: usize| {
            run(Command::TrackSetSample {
                track: 1.into(),
                asset: asset.into(),
            })
        };
        let (first, second) = (choose(1), choose(2));
        let (asked, loads) = channel();
        let library = RefCell::new(Library::new());
        library.borrow_mut().load_with(asked, 1 << 20);
        let files: jobs::Disk = Arc::new(Disk);
        let folder = aoto_cases::Folder::new("samples");
        let nowhere = folder.join("none.assets");
        let next = |project: &Project| {
            let folder = || AssetFolder::at(&nowhere).ok();
            library.borrow_mut().load_next(&files, project, folder);
            loads
                .try_recv()
                .ok()
                .map(|load| SoundKey::from(&load.source))
        };
        let end = |key: SoundKey, outcome| library.borrow_mut().take(Loaded { key, outcome });
        let sound = || {
            let rate = aoto_core::SampleRate::new(48_000).expect("rate");
            let mut loader = aoto_pcm::Loader::new(100, 1, rate).expect("memory");
            loader.push(&[0.5; 100]);
            loader.finish().expect("sound")
        };
        let held = next(&first).expect("the first");
        assert!(end(held, Ok(sound())));
        let lent = library.borrow_mut().lend(&first);
        let key = next(&second).expect("the second");
        assert!(end(key, Err(Unloaded::NoMemory)));
        let state = || library.borrow().states(&second, &Samples::NONE)[0].state;
        assert_eq!(state(), SampleStatus::NoMemory);
        assert_eq!(next(&second), None, "何も空いていない");
        assert!(library.borrow().is_waiting());
        drop(lent);
        assert_eq!(next(&second), Some(key), "前の音が返ってきた");
        assert_eq!(state(), SampleStatus::Loading);
    }
}
