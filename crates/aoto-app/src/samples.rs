//! サンプラーとオーディオクリップが鳴らす音と、ウェーブテーブルの音源の表の読み込み。依頼ではない: いまの文書が要るものを見て、`App` が自分で始める。
//!
//! ```text
//! 依頼が通る ─▶ 要るもの (トラックの順。中はシーンの順) のうち、まだないものを 1 つ選ぶ ─▶ Load (長い。App の外)
//!     ▲                                                                              │
//!     └──────────── App::loaded(Loaded): 置き場に入れ、鳴らす側へ渡す (短い) ◀────────┘
//! ```
//!
//! - 要るものは、そのつど文書から決める ([`share`])。始めた・終わったを別に覚えて合わせるものがないので、Undo でも、
//!   文書が替わっても、保存でフォルダが移っても、次の依頼のあとに、いまの文書に要るものへ向かう。
//! - 音は、中身の指紋と、長さ・チャンネル・レートの組で引く ([`aoto_pcm::SoundKey`])。違う音が前の音の名前で鳴ることも、形式を
//!   偽った参照が、別の参照のために読んだ音で鳴ることもない。レートは変えずに置くので、出力のレートが変わっても、開き直しても、
//!   読み直さない。
//! - 読めない音があっても、文書は開き、ほかの音は鳴る。そのトラックは無音で、理由が [`aoto_ipc::View::samples`] に出る。
//! - 音声ファイルの仕事 ([`crate::jobs`]) とは別の列: 取り込みを待たせず、取り込みに断られもしない。
//!
//! # 大きさの上限
//!
//! いま要る音 (起動していないクリップの音も: 起動したら、その場で鳴るように) は、合わせて上限 (アプリでは [`SAMPLE_BUDGET_BYTES`]) まで、まるごと置く。
//! 入らないクリップの音は、記録だけを取り、鳴らしながら少しずつ読む (`streamed`)。まるごと要るのに入らないものだけが、読まれずに `over_budget` になる。
//! 分け方は 1 つ ([`share`]) で、書き出し ([`Gathered`]) も同じ。大きさは台帳の値から決めるので、読めた順にも、読めなかった音があるかにもよらず、開き直しても同じ答えになる
//! (台帳の値が実物と違う参照の音は、読み込まれない)。
//!
//! いま使っていない音は、同じ上限の余りにだけ残す。取り替えのあいだは、前の音をまだ誰かが鳴らしていることがあるので、置き場
//! そのものの上限は 2 倍。これには、前の音も、**読み込んでいる最中の音**も数える (場所は、読む前に取る: [`Shelf::reserve`])。
//! 場所がなければ、読まずに待つ (`waiting`)。ファイルのせいではないので、読めなかったことにはせず、前の音が返ってきたら読む:
//! 次の依頼か、[`crate::App::flush`] で。
//!
//! 表を作るあいだは、もとの音も要る ([`SoundKey::reading_bytes`])。それでも、上限に入る表が、いま使っているものだけのせいで
//! 待ちつづけることはない: ほかに使っているものは「上限 - 表」までなので、置き場には「上限 + 表」が空き、もとの音はいつも表より小さい。

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use aoto_core::{AssetId, AssetSource, Clip, Identity, Need, Project, Track};
use aoto_file::{AssetCheck, AssetFolder, Files, Progress, Unloaded};
use aoto_ipc::{SampleForm, SampleState, SampleStatus};
use aoto_pcm::table::WavetableError;
use aoto_pcm::{Cut, Pcm, Refused, Room, Samples, Shelf, SoundKey, Survey, Table};

use crate::jobs::{self, AssetsOf};
use crate::streaming::{KEPT_A_CLIP, KEPT_FOR_SLOTS};

mod gathered;

pub(crate) use gathered::gather_until;
pub use gathered::{gather, Gathered};

/// プロジェクトが 1 度に使える、読み込んだ音の大きさ (バイト)。48 kHz のステレオで約 23 分。
pub const SAMPLE_BUDGET_BYTES: u64 = 512 << 20;

/// 音の読み込みを進める先。アプリ本体が、スレッドを 1 つ持ってつなぐ ([`crate::App::with_loader`])。
///
/// 受け取ったものを [`Load::run`] し、返ったものを、同じ `App` の [`crate::App::loaded`] に渡す。
/// `App` の中から呼ばれるので、待たず、`App` に戻らない。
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

/// 音 1 つの読み込みか、読めなかった音のファイルが変わったかを見ること。`App` を借りていないので、ほかのスレッドで進められる。
#[must_use = "run して、返ったものを App::loaded に渡すまで、次の読み込みは始まらない"]
pub struct Load {
    files: jobs::Disk,
    place: AssetsOf,
    task: Task,
    progress: Arc<Progress>,
}

enum Task {
    /// 音を読んで、`SoundKey` の形にする。少しずつ読む音なら、ひととおり聞いて、記録を取る。
    Read(AssetSource, SoundKey),
    /// 読めなかった音のファイルを、見るだけ。
    Look(Vec<SoundKey>),
}

/// 終わった読み込み。[`crate::App::loaded`] に渡す。
#[must_use = "App::loaded に渡すまで、次の読み込みは始まらない"]
pub struct Loaded {
    /// どの [`Load`] のものか。
    progress: Arc<Progress>,
    outcome: Outcome,
}

enum Outcome {
    /// 読んだ音か、読めなかった理由と、読む前に見えたファイル。
    Read(Result<Fetched, (Unloaded, AssetCheck)>),
    /// 見えたファイル。途中でやめたら、見たところまで。
    Looked(BTreeMap<SoundKey, AssetCheck>),
}

impl Load {
    /// 読む (見る)。長くかかる。`App` には触らない。中で panic しても、読めなかったものとして返る。
    pub fn run(self) -> Loaded {
        let outcome = match &self.task {
            Task::Read(source, key) => Outcome::Read(self.read(source, key)),
            Task::Look(keys) => Outcome::Looked(self.look(keys)),
        };
        Loaded {
            progress: self.progress,
            outcome,
        }
    }

    /// 読めなかった音のファイルを見るだけのものか。終わっても、文書から見えるものは変わらない (変わっていれば、続けて読み込みが始まる)。
    #[must_use]
    pub const fn only_looks(&self) -> bool {
        matches!(self.task, Task::Look(_))
    }

    /// 見え方は、読む前に確かめる: 読んでいるあいだに直ったのなら、次に見たときに、変わったと分かる。
    fn read(
        &self,
        source: &AssetSource,
        key: &SoundKey,
    ) -> Result<Fetched, (Unloaded, AssetCheck)> {
        let seen = self.look(&[*key]);
        let read = || {
            let folder = self.place.find(&*self.files);
            let folder = folder.map_err(|_| Unloaded::Missing)?;
            Fetched::from(&folder, &*self.files, (source, key), &self.progress)
        };
        let read = catch_unwind(AssertUnwindSafe(read)).unwrap_or(Err(Unloaded::Unreadable));
        read.map_err(|why| {
            let seen = seen.into_values().next();
            (why, seen.unwrap_or(AssetCheck::Unreadable))
        })
    }

    fn look(&self, keys: &[SoundKey]) -> BTreeMap<SoundKey, AssetCheck> {
        let look = || {
            let Ok(folder) = self.place.find(&*self.files) else {
                return BTreeMap::new();
            };
            let inside = folder.look_inside(&*self.files);
            let left = keys.iter().take_while(|_| !self.progress.is_cancelled());
            left.filter_map(|key| {
                let seen = inside.check(&*self.files, [key.content()]).pop()?;
                Some((*key, seen))
            })
            .collect()
        };
        catch_unwind(AssertUnwindSafe(look)).unwrap_or_default()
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
    /// ディスクを見なくても、いまなら読めるかもしれないと分かるか。
    fn may_pass(&self, sounds: &Shelf, place: &AssetsOf) -> bool {
        self.place.of != *place || self.held.is_some_and(|held| sounds.bytes() < held)
    }
}

/// 音のファイルを、どこで探し、どう見えたか。
struct Place {
    of: AssetsOf,
    seen: AssetCheck,
}

struct Running {
    progress: Arc<Progress>,
    /// どの文書のフォルダを探しているか。
    place: AssetsOf,
    doing: Doing,
}

enum Doing {
    /// 読んでいる音と、そのために置き場に空けてある場所。
    Reading(SoundKey, Room),
    Looking,
}

impl Running {
    fn reads(&self, key: &SoundKey) -> bool {
        matches!(&self.doing, Doing::Reading(reading, _) if reading == key)
    }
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
    /// 依頼があったので、読めなかった音のファイルを、もう 1 度見る。見ているあいだに来た依頼は、いくつでも、1 度にまとめる。
    look_again: bool,
}

/// 使っているもの 1 つ。同じ音声ファイルでも、音のまま鳴らすのと、表にするのとは、別のもの (大きさも、状態も、べつべつ)。
#[derive(Clone, Copy)]
struct Wanted<'a> {
    asset: AssetId,
    source: &'a AssetSource,
    key: SoundKey,
}

impl<'a> Wanted<'a> {
    /// 長さが合わない表は、文書にはない ([`Project::validate`]) ので、`None` になるのは、ないアセットだけ。
    fn of(project: &'a Project, need: Need) -> Option<Self> {
        let asset = project.assets.iter().find(|own| own.id == need.asset())?;
        let key = match need {
            Need::Sound(_) => SoundKey::from(&asset.source),
            Need::Table(_) => SoundKey::table(&asset.source)?,
        };
        Some(Self {
            asset: asset.id,
            source: &asset.source,
            key,
        })
    }
}

/// 読んだもの。
enum Fetched {
    Sound(Pcm),
    Table(Cut),
    Record(Survey),
}

impl Fetched {
    /// `folder` から、`source` を `key` の形で読む。
    fn from(
        folder: &AssetFolder,
        files: &(impl Files + ?Sized),
        (source, key): (&AssetSource, &SoundKey),
        progress: &Progress,
    ) -> Result<Self, Unloaded> {
        if key.is_streamed() {
            return folder.survey(files, source, progress).map(Self::Record);
        }
        Self::of(key, folder.load(files, source, progress)?)
    }

    /// 読んだ音 `pcm` を、`key` の形にする。表にするのは、長くかかる (いちばん大きい表で、0.2 秒ほど)。
    fn of(key: &SoundKey, pcm: Pcm) -> Result<Self, Unloaded> {
        if !key.is_table() {
            return Ok(Self::Sound(pcm));
        }
        Cut::of(*key.content(), &pcm)
            .map(Self::Table)
            .map_err(|why| match why {
                WavetableError::NoMemory => Unloaded::NoMemory,
                // 長さは、台帳と合うことを確かめてから読む。
                _ => Unloaded::Unreadable,
            })
    }

    fn store(self, sounds: &mut Shelf, room: Room, key: &SoundKey) -> Result<(), Refused> {
        match self {
            Self::Sound(pcm) => sounds.insert(room, *key.content(), pcm).map(drop),
            Self::Table(cut) => sounds.insert_table(room, cut),
            Self::Record(survey) => sounds.insert_survey(room, *key.content(), survey),
        }
    }
}

/// サンプラーと、ドラムのパッドと、オーディオクリップが使っている音。同じ音は 1 度だけ。スロットのものが先 (トラックの順) で、曲だけが使うものは後ろ:
/// 曲に置いたもののために、スロットの音が上限からあふれることはない。
fn needed(project: &Project) -> Vec<Wanted<'_>> {
    let mut seen = BTreeSet::new();
    let slots = project.tracks.iter().flat_map(|track| {
        let clips = track.clips.iter().flatten();
        let clips = clips.filter_map(|clip| Some(Need::Sound(clip.audio()?.asset)));
        track.played().chain(clips)
    });
    let used = slots.chain(project.tracks.iter().flat_map(aoto_core::Track::sounds));
    used.filter_map(|need| Wanted::of(project, need))
        .filter(|wanted| seen.insert(wanted.key))
        .collect()
}

/// 中身が `content` の音を、`project` が鳴らせるか。まるごとでも、少しずつでも。
pub(crate) fn has_room_for(project: &Project, content: &Identity) -> bool {
    let Share { whole, streamed } = share(project, SAMPLE_BUDGET_BYTES);
    let mut sounds = whole.iter().chain(&streamed);
    sounds.any(|wanted| !wanted.key.is_table() && wanted.source.content == *content)
}

/// 中身が `content` の音が、上限 `budget` に入らず、少しずつ読まれるか。
pub(crate) fn is_streamed(project: &Project, budget: u64, content: &Identity) -> bool {
    let share = share(project, budget);
    share
        .streamed
        .iter()
        .any(|own| own.source.content == *content)
}

/// 使っているもののうち、鳴らせるもの。どちらにもなければ、上限に入らない。
#[derive(Default)]
struct Share<'a> {
    /// まるごと置くもの。
    whole: Vec<Wanted<'a>>,
    /// 少しずつ読んで鳴らすもの。
    streamed: Vec<Wanted<'a>>,
}

impl<'a> Share<'a> {
    /// 置き場に置くもの: まるごとの音か表と、少しずつ読む音の記録。`key` は、その置く形のもの。
    fn stored(&self) -> impl Iterator<Item = Wanted<'a>> + '_ {
        let records = self.streamed.iter().map(|own| Wanted {
            key: SoundKey::streamed(own.source),
            ..*own
        });
        self.whole.iter().copied().chain(records)
    }
}

/// 同じ音の、もう片方の置き方。表にはない。
fn other_way(Wanted { source, key, .. }: &Wanted<'_>) -> Option<SoundKey> {
    if key.is_table() {
        None
    } else if key.is_streamed() {
        Some(SoundKey::from(*source))
    } else {
        Some(SoundKey::streamed(source))
    }
}

/// まるごと置かなければ鳴らせない音: サンプラー、パッド、表、伸び縮みさせるクリップが使うもの。
pub(crate) fn whole_only<'a>(
    project: &'a Project,
    tracks: impl Iterator<Item = &'a Track> + Clone,
) -> BTreeSet<SoundKey> {
    let clips = tracks.clone().flat_map(|track| {
        let slots = track.clips.iter().flatten();
        slots.chain(track.song.iter().map(|own| &own.clip))
    });
    let warped = clips
        .filter_map(Clip::audio)
        .filter(|own| own.warped().is_some());
    let warped = warped.map(|own| Need::Sound(own.asset));
    let played = tracks.flat_map(Track::played);
    let needs = played.chain(warped);
    needs
        .filter_map(|need| Some(Wanted::of(project, need)?.key))
        .collect()
}

/// 中身が `content` の音を鳴らすスロットのクリップが、先に貸しておいてもらう塊の数の上限。同じところから鳴るクリップは、1 つに数える。
fn kept_for_slots(project: &Project, content: &Identity) -> usize {
    let clips = project.tracks.iter().flat_map(|track| &track.clips);
    let clips = clips.flatten().filter_map(Clip::audio).filter(|own| {
        let asset = project.asset(own.asset.into());
        asset.is_ok_and(|asset| asset.source.content == *content)
    });
    let starts: BTreeSet<_> = clips
        .map(|own| {
            let around = own.looping.then_some(own.loop_span);
            (own.start, around.map(|own| (own.start, own.end)))
        })
        .collect();
    starts.len().saturating_mul(KEPT_A_CLIP)
}

/// 上限 `budget` を、使っているもので分ける。文書だけから決まり、読めた順にはよらない。
///
/// すべて入るなら、すべてまるごと置く。入らなければ、まるごと要るものが先 (トラックの順)、残りに、そうでないクリップの音を短い順に置き、
/// あふれたクリップは少しずつ読む: まるごと要るものだけで上限を超えないかぎり、どの音も鳴る。ただし、スロットのクリップの頭は、いつ起動されても
/// 間に合うように先に貸しておくので、それが [`KEPT_FOR_SLOTS`] 個に入らない音は、鳴らせない。
fn share(project: &Project, budget: u64) -> Share<'_> {
    let mut wanted = needed(project);
    let whole_only = whole_only(project, project.tracks.iter());
    let streams = |wanted: &Wanted<'_>| !whole_only.contains(&wanted.key);
    let all = wanted.iter().map(|own| own.key.bytes());
    if all.fold(0, u64::saturating_add) > budget {
        // まるごと要るもののあいだの順は変わらない。
        wanted.sort_by_key(|own| streams(own).then(|| own.key.bytes()));
    }
    let mut left = budget;
    let mut share = Share::default();
    let mut kept = KEPT_FOR_SLOTS;
    for own in wanted {
        if let Some(rest) = left.checked_sub(own.key.bytes()) {
            left = rest;
            share.whole.push(own);
        } else if streams(&own) {
            if let Some(rest) = kept.checked_sub(kept_for_slots(project, &own.source.content)) {
                kept = rest;
                share.streamed.push(own);
            }
        }
    }
    share
}

pub(crate) const fn status_of(why: Unloaded) -> SampleStatus {
    match why {
        Unloaded::Missing => SampleStatus::Missing,
        Unloaded::Damaged => SampleStatus::Damaged,
        Unloaded::Unreadable => SampleStatus::Unreadable,
        Unloaded::NoMemory => SampleStatus::NoMemory,
        Unloaded::Cancelled => SampleStatus::Loading,
    }
}

/// 使っている音の状態。`ask` は、上限に入るのに `samples` にない音の状態。
fn states(
    project: &Project,
    share: &Share<'_>,
    samples: &Samples,
    ask: impl Fn(&SoundKey) -> SampleStatus,
) -> Vec<SampleState> {
    // もとの音か表から、置く形へ。
    let sounds = share.whole.iter().chain(&share.streamed);
    let fits = sounds.zip(share.stored());
    let fits: BTreeMap<SoundKey, SoundKey> = fits.map(|(own, put)| (own.key, put.key)).collect();
    let needs = project.tracks.iter().flat_map(aoto_core::Track::sounds);
    let used = needs.filter_map(|need| Wanted::of(project, need));
    // アセットの順。1 つを両方に使っていれば、音、表の順に 2 つ。
    let place = |asset: AssetId| project.assets.iter().position(|own| own.id == asset);
    let used: BTreeMap<_, _> = used
        .map(|wanted| ((place(wanted.asset), wanted.key.is_table()), wanted))
        .collect();
    let state = |wanted: Wanted<'_>| {
        let Wanted { asset, source, key } = wanted;
        let long = samples.streamed(source).filter(|_| !key.is_table());
        let (form, broken) = if key.is_table() {
            let table = samples.table(source);
            (SampleForm::Table, table.map(Table::broken_samples))
        } else {
            let sound = samples.get(source);
            (SampleForm::Sound, sound.map(|own| own.broken_samples()))
        };
        SampleState {
            asset,
            form,
            state: match broken {
                Some(_) => SampleStatus::Ready,
                None if long.is_some() => SampleStatus::Streamed,
                None => fits.get(&key).map_or(SampleStatus::OverBudget, &ask),
            },
            bytes: key.bytes(),
            broken_samples: broken.or(long.map(|own| own.broken_samples())).unwrap_or(0),
        }
    };
    used.into_values().map(state).collect()
}

impl Library {
    pub(crate) const fn new() -> Self {
        Self {
            shelf: Shelf::new(0),
            budget: SAMPLE_BUDGET_BYTES,
            loader: None,
            running: None,
            failed: BTreeMap::new(),
            waiting: false,
            look_again: false,
        }
    }

    /// いま要る音の、合わせた上限 (バイト)。
    pub(crate) const fn budget(&self) -> u64 {
        self.budget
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

    /// `project` が鳴らす音のうち、もう読み込んであるもの。編集で、まるごと置くか少しずつ読むかが替わった音は、新しいほうを読み終わるまで、
    /// いまあるほうを貸しておく: 替わるあいだも、黙らない。
    pub(crate) fn lend(&mut self, project: &Project) -> Samples {
        let fits = share(project, self.budget);
        let held = |wanted: Wanted<'_>| {
            let coming = !self.shelf.holds(&wanted.key) && !self.failed.contains_key(&wanted.key);
            let other = other_way(&wanted).filter(|_| coming);
            other.unwrap_or(wanted.key)
        };
        let keys: Vec<_> = fits.stored().map(held).collect();
        self.shelf.touch(keys.iter().copied());
        let lent = self.shelf.lend(keys);
        self.shelf.trim(self.budget);
        lent
    }

    /// 使っている音の状態。読み込まないアプリでは、空。
    pub(crate) fn states(&self, project: &Project, samples: &Samples) -> Vec<SampleState> {
        if self.loader.is_none() {
            return Vec::new();
        }
        let share = share(project, self.budget);
        states(project, &share, samples, |key| {
            let running = self.running.as_ref();
            match self.failed.get(key) {
                _ if running.is_some_and(|running| running.reads(key)) => SampleStatus::Loading,
                Some(failed) => status_of(failed.why),
                None if self.shelf.has_room(key.reading_bytes()) => SampleStatus::Loading,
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
    /// `place` は、音声ファイルのフォルダのある場所。`asked` は、依頼があったから呼ぶのか。
    ///
    /// 錠の中で呼ばれるので、ファイルは見ず、フォルダも開かない。前に読めなかった音のファイルが変わったかは、依頼があれば、読むものがなくなってから、
    /// 読み込みと同じ先に見てもらう ([`Task::Look`])。
    pub(crate) fn load_next(
        &mut self,
        files: &jobs::Disk,
        project: &Project,
        place: &AssetsOf,
        asked: bool,
    ) {
        if self.loader.is_none() {
            return;
        }
        self.look_again |= asked;
        let fits: Vec<_> = share(project, self.budget).stored().collect();
        if let Some(running) = &self.running {
            let mut keys = fits.iter().map(|wanted| wanted.key);
            let goes_on = match &running.doing {
                Doing::Reading(..) => keys.any(|key| running.reads(&key)),
                // 途中でやめさせるのは、依頼だけ: 見残したぶんは、その依頼のぶんとして、読んだあとで見る。
                Doing::Looking => !(asked && keys.any(|key| self.is_new(&key))),
            };
            if !goes_on {
                running.progress.cancel();
            }
            return;
        }
        self.waiting = false;
        let look = std::mem::take(&mut self.look_again);
        let mut missing = fits;
        missing.retain(|wanted| !self.shelf.holds(&wanted.key));
        if missing.is_empty() {
            return;
        }
        let nowhere = *place == AssetsOf::Nowhere;
        let mut chosen = None;
        for Wanted { source, key, .. } in missing.iter().copied() {
            if !self.may_read(&key, place) {
                continue;
            }
            if nowhere {
                let place = place.clone();
                self.fail(key, Unloaded::Missing, place, AssetCheck::Missing);
            } else if let Ok(room) = self.shelf.reserve(key.reading_bytes()) {
                chosen = Some((source.clone(), key, room));
                break;
            } else {
                self.waiting = true;
            }
        }
        if nowhere {
            return;
        }
        let (task, doing) = if let Some((source, key, room)) = chosen {
            // 見るのは、読むものがなくなってから。これから読んで失敗するものは、いま見たばかりなので、数えない。
            let mut keys = missing.into_iter().map(|wanted| wanted.key);
            self.look_again = look && keys.any(|other| self.failed.contains_key(&other));
            (Task::Read(source, key), Doing::Reading(key, room))
        } else {
            let keys = missing.into_iter().map(|wanted| wanted.key);
            let failed: Vec<_> = keys.filter(|key| self.failed.contains_key(key)).collect();
            if !look || failed.is_empty() {
                return;
            }
            (Task::Look(failed), Doing::Looking)
        };
        self.start(files, place, task, doing);
    }

    /// 進める先に渡す。
    fn start(&mut self, files: &jobs::Disk, place: &AssetsOf, task: Task, doing: Doing) {
        let progress = Arc::new(Progress::default());
        let load = Load {
            files: Arc::clone(files),
            place: place.clone(),
            task,
            progress: Arc::clone(&progress),
        };
        let given = self.loader.as_mut().map(|loader| loader.load(load));
        if given == Some(Ok(())) {
            if let Doing::Reading(key, _) = &doing {
                self.failed.remove(key);
            }
            self.running = Some(Running {
                progress,
                place: place.clone(),
                doing,
            });
        } else if let Doing::Reading(key, room) = doing {
            self.shelf.give_back(room);
            self.fail(
                key,
                Unloaded::Unreadable,
                place.clone(),
                AssetCheck::Unreadable,
            );
        }
    }

    /// まだ読んでみたことがなく、読む場所もあるか。
    fn is_new(&self, key: &SoundKey) -> bool {
        let known = self.shelf.holds(key) || self.failed.contains_key(key);
        !known && self.shelf.has_room(key.reading_bytes())
    }

    /// 前に読めなかったことがあっても、いまなら読めるかもしれないか。
    /// メモリが足りなかったのなら、いま使っていない音を、先にすべて手放す。
    fn may_read(&mut self, key: &SoundKey, place: &AssetsOf) -> bool {
        let failed = self.failed.get(key);
        if failed.is_some_and(|failed| failed.held.is_some()) {
            self.shelf.trim(0);
            self.waiting = true;
        }
        failed.is_none_or(|failed| failed.may_pass(&self.shelf, place))
    }

    /// `seen` は、読む前の見え方。そのあとで消えたのなら、覚えるのは「ない」: 戻ってきたときに、変わったと分かる。返すのは、覚えた見え方。
    fn fail(&mut self, key: SoundKey, why: Unloaded, of: AssetsOf, seen: AssetCheck) -> AssetCheck {
        let seen = match why {
            Unloaded::Missing => AssetCheck::Missing,
            _ => seen,
        };
        let place = Place { of, seen };
        let held = (why == Unloaded::NoMemory).then(|| self.shelf.bytes());
        self.failed.insert(key, Failed { why, place, held });
        seen
    }

    /// 終わった読み込みを受け取る。文書から見えるものが変わったら、読んだ音の中身と、そのファイルの見え方を返す。
    pub(crate) fn take(&mut self, loaded: Loaded) -> Option<(Identity, AssetCheck)> {
        let Loaded { progress, outcome } = loaded;
        let running = (self.running).take_if(|it| Arc::ptr_eq(&it.progress, &progress));
        let Running {
            place: of, doing, ..
        } = running?;
        match (doing, outcome) {
            (Doing::Reading(key, room), Outcome::Read(read)) => {
                let failed = match read {
                    Ok(own) => {
                        let stored = own.store(&mut self.shelf, room, &key);
                        stored.err().map(|_| (Unloaded::NoMemory, AssetCheck::Ok))
                    }
                    Err(failed) => {
                        self.shelf.give_back(room);
                        Some(failed)
                    }
                };
                match failed {
                    // やめたのは、ファイルのせいではない。要るなら、次に、はじめから読む。
                    Some((Unloaded::Cancelled, _)) => None,
                    Some((why, seen)) => Some((*key.content(), self.fail(key, why, of, seen))),
                    None => Some((*key.content(), AssetCheck::Ok)),
                }
            }
            (Doing::Looking, Outcome::Looked(seen)) => {
                let changed = |key: &SoundKey, place: &Place| {
                    place.of == of && seen.get(key).is_some_and(|seen| *seen != place.seen)
                };
                (self.failed).retain(|key, failed| !changed(key, &failed.place));
                None
            }
            // 1 つの `Load` は、頼んだことだけを返す。
            (Doing::Reading(_, room), Outcome::Looked(_)) => {
                self.shelf.give_back(room);
                None
            }
            (Doing::Looking, Outcome::Read(_)) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::mpsc::channel;

    use aoto_core::{Command, Session};
    use aoto_file::Disk;
    use proptest::prelude::*;

    use super::*;

    /// 使い方 1 つ: 長さ (フレーム) と、サンプラーか、ワープのあるクリップか、ないクリップか、同じ音のサンプラーとクリップか。
    fn project_of(uses: &[(u64, u8)]) -> Project {
        let mut session = Session::default();
        let run = |session: &mut Session, command: Command| {
            session.dispatch(&command).expect("command");
            session.project().tracks.len()
        };
        let own = &mut session;
        let scene = Command::SceneAdd {
            name: "A".to_owned(),
        };
        run(own, scene);
        for (index, (frames, how)) in uses.iter().enumerate() {
            let mark = u8::try_from(index + 1).expect("small");
            let source = Box::new(AssetSource {
                name: format!("{mark}.wav"),
                content: Identity::from_digest(1_000_000, [mark; 32]),
                channels: 1,
                sample_rate: 48_000,
                frames: *frames,
            });
            run(own, Command::AssetAdd { source });
            let asset = index + 1;
            let name = "T".to_owned();
            if matches!(how, 0 | 3) {
                let track = run(own, Command::TrackAdd { name: name.clone() }).into();
                let asset = asset.into();
                run(own, Command::TrackSetSample { track, asset });
            }
            if matches!(how, 1..=3) {
                let track = run(own, Command::AudioTrackAdd { name });
                let clip = Command::ClipSetAudio {
                    track: track.into(),
                    scene: 1.into(),
                    asset: asset.into(),
                    name: None,
                };
                run(own, clip);
                if *how == 1 {
                    let warp = Command::ClipSetWarpTempo {
                        track: track.into(),
                        scene: 1.into(),
                        bpm: 100.0,
                    };
                    run(own, warp);
                }
            }
        }
        session.project().clone()
    }

    fn keys(own: &[Wanted<'_>]) -> BTreeSet<SoundKey> {
        own.iter().map(|own| own.key).collect()
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 鳴らない音がありうるのは、まるごと要るものだけで上限を超えるときの、まるごと要るものだけ。
        /// すべて入るなら、何も変わらない。まるごと置くものは、いつも上限まで。
        #[test]
        fn only_what_must_be_whole_can_be_silent(
            uses in prop::collection::vec((1_u64..40_000, 0_u8..4), 1..9),
            budget in 1_000_u64..400_000,
        ) {
            let project = project_of(&uses);
            let Share { whole, streamed } = share(&project, budget);
            // 何番めの音かは、中身に書いてある。
            let only = needed(&project).into_iter().filter(|own| {
                let index = own.source.name.trim_end_matches(".wav").parse::<usize>();
                uses[index.expect("number") - 1].1 != 2
            });
            let only: BTreeSet<_> = only.map(|own| own.key).collect();
            let bytes = |keys: &BTreeSet<SoundKey>| keys.iter().map(SoundKey::bytes).sum::<u64>();
            if needed(&project).iter().map(|own| own.key.bytes()).sum::<u64>() <= budget {
                // すべて入るなら、読む順も、トラックの順のまま。
                let order = |own: &[Wanted<'_>]| own.iter().map(|own| own.key).collect::<Vec<_>>();
                prop_assert_eq!(order(&whole), order(&needed(&project)));
            }
            let (whole, streamed) = (keys(&whole), keys(&streamed));
            let all = keys(&needed(&project));
            prop_assert!(bytes(&whole) <= budget);
            prop_assert!(whole.is_disjoint(&streamed) && streamed.is_disjoint(&only));
            if bytes(&all) <= budget {
                prop_assert_eq!(&whole, &all);
            }
            let heard: BTreeSet<_> = whole.union(&streamed).copied().collect();
            let silent: BTreeSet<_> = all.difference(&heard).copied().collect();
            prop_assert!(silent.is_subset(&only));
            if bytes(&only) <= budget {
                prop_assert!(silent.is_empty());
            }
            // そうでないクリップは、短いものから、まるごと置く。
            let plain = whole.difference(&only).map(SoundKey::bytes).max();
            prop_assert!(streamed.iter().all(|own| plain.is_none_or(|most| own.bytes() >= most)));
        }
    }

    /// 1 本めのトラックの長いクリップが、2 本めのサンプラーを黙らせない: 両方が鳴る。
    #[test]
    fn a_long_clip_makes_room_for_a_sampler_behind_it() {
        let project = project_of(&[(30_000, 2), (20_000, 0)]);
        let bytes: Vec<_> = needed(&project).iter().map(|own| own.key.bytes()).collect();
        let budget = bytes[0].max(bytes[1]) + 100;
        let marks = |own: &[Wanted<'_>]| -> Vec<String> {
            own.iter().map(|own| own.source.name.clone()).collect()
        };
        let Share { whole, streamed } = share(&project, budget);
        assert_eq!(
            (marks(&whole), marks(&streamed)),
            (vec!["2.wav".to_owned()], vec!["1.wav".to_owned()])
        );
    }

    /// スロットのクリップの頭は、いつも貸しておく。それが入らない音は、少しずつでも鳴らせない。同じところから鳴るクリップは、いくつあっても 1 つ。
    /// 鳴るものは、トラックの順では決まらず、短い音から。
    #[test]
    fn a_sound_whose_slots_begin_in_too_many_places_is_over_the_budget() {
        let most = KEPT_FOR_SLOTS / KEPT_A_CLIP;
        let long = |places: usize, twice: bool| {
            let mut project = project_of(&[(40_000, 2), (30_000, 2)]);
            let first = project.tracks[0].clips[0].clone();
            for n in 1..places {
                let mut clip = first.clone();
                let clip = clip.as_mut().expect("a clip");
                let aoto_core::ClipContent::Audio(audio) = &mut clip.content else {
                    panic!("audio")
                };
                audio.start = n as u64;
                for track in &mut project.tracks[..=usize::from(twice)] {
                    track.clips.push(Some(clip.clone()));
                }
            }
            let Share { whole, streamed } = share(&project, 1);
            assert!(whole.is_empty());
            let names = streamed.iter().map(|own| own.source.name.clone());
            names.collect::<Vec<_>>()
        };
        // 短いほう (2.wav) が 1 つぶん使うので、長いほうは、残り。
        for twice in [false, true] {
            assert_eq!(long(most - 1, twice), ["2.wav", "1.wav"]);
            assert_eq!(long(most, twice), ["2.wav"]);
        }
    }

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
        let nowhere = AssetsOf::Project(folder.join("none"));
        let next = |project: &Project| {
            library
                .borrow_mut()
                .load_next(&files, project, &nowhere, false);
            loads.try_recv().ok().map(|load| load.progress)
        };
        let end = |progress, read: Result<Pcm, Unloaded>| {
            let read = read.map(Fetched::Sound);
            let outcome = Outcome::Read(read.map_err(|why| (why, AssetCheck::Ok)));
            library.borrow_mut().take(Loaded { progress, outcome })
        };
        let sound = || {
            let rate = aoto_core::SampleRate::new(48_000).expect("rate");
            let mut loader = aoto_pcm::Loader::new(100, 1, rate).expect("memory");
            loader.push(&[0.5; 100]);
            loader.finish().expect("sound")
        };
        let held = next(&first).expect("the first");
        assert!(end(held, Ok(sound())).is_some());
        let lent = library.borrow_mut().lend(&first);
        let key = next(&second).expect("the second");
        assert!(end(key, Err(Unloaded::NoMemory)).is_some());
        let state = || library.borrow().states(&second, &Samples::NONE)[0].state;
        assert_eq!(state(), SampleStatus::NoMemory);
        assert!(next(&second).is_none(), "何も空いていない");
        assert!(library.borrow().is_waiting());
        drop(lent);
        assert!(next(&second).is_some(), "前の音が返ってきた");
        assert_eq!(state(), SampleStatus::Loading);
    }
}
