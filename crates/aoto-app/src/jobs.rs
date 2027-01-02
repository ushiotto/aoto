//! 長い仕事: 音声ファイルの中身を読み書きする依頼を、ほかの依頼を止めずに進める。
//!
//! ```text
//! 始める (短い。App::execute の中)     確かめて、フォルダを押さえ、仕事 (Work) を渡す
//! 準備   (長い。App の外)              Work::run: 写す・指紋を取る。App もそのロックも要らない
//! 確定   (短い。App::execute の中)     いまの文書を確かめて、名前を付け、ふつうの編集として参照を足す
//! ```
//!
//! - 準備をどこで行うかは、アプリ本体が決める ([`Worker`])。このクレートはスレッドを持たない。渡す先がなければ
//!   ([`crate::App::with_worker`] を呼んでいない: ファイルモード、テスト)、依頼の中で続けて行い、終わってから答える。
//! - 仕事は 1 度に 1 つ。進んでいるあいだの、ほかの仕事は断る ([`Error::JobRunning`])。並べて待たせない: 待っている
//!   あいだに文書が変わると、頼んだ人が見ていないものに対して始まるため。
//! - 尋ねるだけの仕事 (切るところ。[`aoto_ipc::JobKind::TableAsk`]) は、数えない。何も書かず、画面が値を変えるたびに頼むものなので、
//!   ほかの仕事が**始まったら**、やめて代わる ([`Jobs::take_place`])。断られた依頼は、尋ねているものをやめさせない。
//! - 仕事のあいだも、編集・再生・保存・開くは、ふつうに通る。仕事が頼まれたときの文書と場所がもうなければ、
//!   仕事のほうをやめる ([`Stopped`])。決めるのは `App::stop_if_overtaken` だけで、どの依頼のあとにも通る。
//! - 利用者の音のフォルダを見る仕事と、見つけた音を読む仕事は、ここに入らず、並んで進む ([`crate::sounds`]、[`crate::reads`]):
//!   文書も音声ファイルも持たないので。
//! - 音を持っていく保存は、書く先があれば、写し終えたところで、同じ名前のまま [`crate::saves`] に移る: 確定でも、利用者のディスクを待たない。
//! - やめた仕事は、もう確定しない。書きかけは、準備したものを手放すときに消える ([`aoto_file::assets::Ready`])。
//!
//! # 別の文書への確定も、2 度めの確定も、書けない
//!
//! 準備の結果 [`Finished`] は、[`Work::run`] からしか手に入らず、写せず、[`crate::App::execute`] が使い切る。
//! 何を確定するか (どの文書の、どの参照か) は `App` が持っていて、`Finished` からは変えられない。
//!
//! ```compile_fail,E0382
//! fn twice(app: &mut aoto_app::App, finished: aoto_app::Finished) {
//!     let _ = app.execute(finished);
//!     let _ = app.execute(finished);
//! }
//! ```
//!
//! ```compile_fail,E0599
//! fn copied(finished: &aoto_app::Finished) -> aoto_app::Finished {
//!     finished.clone()
//! }
//! ```
//!
//! ```compile_fail,E0451
//! fn forged(work: aoto_app::Work, id: aoto_ipc::JobId) -> aoto_app::Work {
//!     aoto_app::Work { id, ..work }
//! }
//! ```

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use aoto_core::{AssetId, AssetSource, Beats, Revision, SceneId, TakeTurn, TimeSignature, TrackId};
use aoto_file::assets::{self, Located, Ready, Survey, Task, Unused};
use aoto_file::recovery::Recovered;
use aoto_file::sounds::Token;
use aoto_file::takes::{Hold, Listing, Takes};
use aoto_file::{
    AssetCheck, AssetError, AssetFolder, Belief, FileError, Files, Held, Identity, LeftFile,
    LibraryHome, Progress, References, SoundHome, Target, UnusedFile, LOCK_WAIT,
};
use aoto_ipc::{
    DocumentId, Job, JobId, JobKind, JobState, MidiListing, MidiWritten, PresetReport, Request,
    SoundReport,
};

use crate::app::without_folder;
use crate::bounces::{Bouncing, Heard, Performance};
use crate::imports::Landing;
use crate::keeping::Shared;
use crate::midi_export::MidiWriting;
use crate::midi_files::{MidiClip, MidiWant};
use crate::placing::{Copied, Laid, Made, Named};
use crate::presets::{fetch, Act, PresetReady, Spot};
use crate::purging;
use crate::purging::PutAway;
use crate::several::Landings;
use crate::table_cuts::{TableCutting, TableReady};
use crate::{recording, sounds, AssetWork, Error};

#[cfg(doc)]
use crate::App;

/// ファイルシステム。`App` と、仕事を進めるスレッドが分け合う。
pub(crate) type Disk = Arc<dyn Files + Send + Sync>;

/// 確定が、ほかの aoto の書き込みを待つ時間の上限。過ぎたら、何も変えずに断る ([`Error::is_locked`])。
/// 確定は、画面と CLI の依頼を止めて行うので、ふつうの保存 ([`LOCK_WAIT`]) ほどは待たない。
pub const COMMIT_WAIT: Duration = Duration::from_millis(250);

/// 終わった仕事の結果を、いくつまで覚えておくか。
const REMEMBERED: usize = 16;

/// 仕事の準備を進める先。アプリ本体が、スレッドを 1 つ持ってつなぐ ([`crate::App::with_worker`])。
///
/// 受け取った仕事を [`Work::run`] し、返ったものを、同じ `App` の [`crate::App::execute`] に渡す。
/// [`Worker::start`] は `execute` の中から呼ばれるので、待たず、`App` に戻らない ([`crate::Sound`] と同じ)。
pub trait Worker: Send {
    /// 仕事を渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。仕事は始まらなかったことになる。
    fn start(&mut self, work: Work) -> Result<(), String>;
}

/// 仕事を、進める側 (もう片方の口) に渡すだけ。口が閉じていたら、始まらない。
impl Worker for Sender<Work> {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.send(work).map_err(|error| error.to_string())
    }
}

/// 始まった仕事 1 つの、長い部分。`App` を借りていないので、ほかのスレッドで進められる。
#[must_use = "run して、返ったものを App::execute に渡すまで、仕事は終わらない"]
pub struct Work {
    pub(crate) id: JobId,
    pub(crate) files: Disk,
    pub(crate) progress: Arc<Progress>,
    pub(crate) plan: Plan,
}

/// 準備ですること。
///
/// いまの文書のフォルダは、文書を開いているあいだ `App` が押さえている。写す先は、準備が書きはじめる前に自分でも押さえ、
/// 確定のあと、アプリの錠が放されるまで放さない ([`crate::placing`])。
pub(crate) enum Plan {
    Import {
        folder: AssetsOf,
        path: PathBuf,
        /// 索引で見つけた音なら、そのしるし。
        seen: Option<Token>,
        /// 打音の頭も見つける。
        hits: bool,
    },
    /// いくつもの音声ファイル。
    Several {
        folder: AssetsOf,
        files: Vec<PathBuf>,
    },
    Locate {
        folder: AssetsOf,
        path: PathBuf,
        wanted: Identity,
        replace: bool,
    },
    /// 見つかったフォルダ `from` から、足りないものを写す。
    Collect {
        from: PathBuf,
        to: AssetsOf,
        contents: BTreeSet<Identity>,
    },
    Bring {
        from: AssetFolder,
        to: AssetsOf,
        contents: BTreeSet<Identity>,
    },
    /// 別の場所への保存: 保存先を読んで `belief` と比べてから、音声ファイルを写す。
    SaveAs {
        path: PathBuf,
        belief: Belief,
        /// 書くつもりの中身。
        writing: Identity,
        from: Arc<AssetFolder>,
        to: Arc<AssetFolder>,
        contents: BTreeSet<Identity>,
    },
    Verify {
        folder: AssetsOf,
        contents: BTreeSet<Identity>,
    },
    Survey {
        folder: AssetsOf,
        /// 保存してあるプロジェクト。そのファイルが指すものも、使われている。
        project: Option<PathBuf>,
        /// アプリと、復旧用の記録が使っているもの。
        references: References,
        /// 片付けるなら、いまの文書の押さえ。
        purging: Option<Shared>,
    },
    /// 確かめたもののうち、片付けると決まったものを、隔離に移す ([`crate::purging`])。
    PutAway(Box<PutAway>),
    Restore {
        folder: AssetsOf,
        batch: Option<String>,
    },
    /// テイクの音を取り込む。記録を読むのも、ここ (長い録音では、時間がかかる)。
    Take {
        folder: AssetsOf,
        takes: Takes,
        take: String,
        /// クリップにする周の番号。なければ、録り終えたときに選んだ周。
        lap: Option<u32>,
    },
    /// 利用者のライブラリを読み書きする。プロジェクトには触らないので、書くのも、ここで済ませる。
    Library { home: LibraryHome, act: Act },
    /// 見るフォルダから外す。利用者のフォルダには触らない。
    Sounds { home: SoundHome, path: PathBuf },
    /// プリセットを読んで、要る音を写す。
    Preset {
        home: LibraryHome,
        name: String,
        folder: AssetsOf,
    },
    /// 置いてあるテイクの記録を、すべて読む。
    ListTakes { takes: Takes },
    /// MIDI ファイルを読む。
    Midi {
        path: PathBuf,
        want: MidiWant,
        meter: TimeSignature,
    },
    /// MIDI ファイルを書く。プロジェクトには触らないので、置くのも、ここで済ませる。
    MidiExport(MidiWriting),
    /// トラックの音を鳴らして書く。
    Bounce {
        folder: AssetsOf,
        performance: Box<Performance>,
    },
    /// 音から表を切る。
    TableCut(Box<TableCutting>),
}

/// 頼まれたときの文書の、音声ファイルのフォルダ。どこかを書き留めただけで、まだディスクを見ていない:
/// 外付けのディスクなら、パスを引くだけでも待つので、見るのは準備の中。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssetsOf {
    /// 保存してあるプロジェクトの隣。
    Project(PathBuf),
    /// 復旧用のフォルダの中。
    Unsaved(PathBuf, DocumentId),
    /// 復旧用のフォルダも使えない。
    Nowhere,
}

impl AssetsOf {
    /// 人に見せるパス。ディスクを見ないので、プロジェクトファイルのリンクをたどらない。
    pub(crate) fn shown(&self) -> PathBuf {
        let beside = |path: &Path| PathBuf::from(assets::folder_name(path.as_os_str()));
        match self {
            Self::Project(path) => beside(path),
            Self::Unsaved(folder, document) => beside(&folder.join(document.to_string())),
            Self::Nowhere => PathBuf::new(),
        }
    }

    pub(crate) fn find(&self, files: &(impl Files + ?Sized)) -> Result<AssetFolder, FileError> {
        Ok(match self {
            Self::Project(path) => AssetFolder::of_project(files, path)?,
            Self::Unsaved(folder, document) => {
                AssetFolder::staging(files, folder, &document.to_string())?
            }
            Self::Nowhere => return Err(AssetError::NoFolder.into()),
        })
    }
}

/// 準備できたもの。曲のフォルダに置く音は、別に持つ ([`Made`])。
pub(crate) enum Prepared {
    /// 音と、頼まれたなら、その中の打音の頭。
    Import(AssetSource, Vec<u32>),
    /// ファイルの順。
    Several(Vec<AssetSource>),
    Locate(Located),
    /// 見つかったフォルダ。
    Collect(PathBuf),
    Bring,
    /// 置くのは、プロジェクトファイルと一緒。
    SaveAs(Target, Ready<Disk>),
    Verify(BTreeMap<Identity, AssetCheck>),
    /// 片付けてよいかもしれないもの。決めるのは、錠の中 ([`App::onward`])。
    Survey(Survey<Disk>),
    /// 使われていないもの。確かめたあとで指されたものも、まだ入っている。
    Unused(Box<Unused>),
    PutAway(Box<Unused>),
    /// 戻したものと、戻せなかったもの。
    Restored(Vec<UnusedFile>, Vec<LeftFile>),
    Take(Box<TakeReady>),
    Takes(Listing),
    Library(Box<PresetReport>),
    Sounds(Box<SoundReport>),
    Preset(Box<PresetReady>),
    Bounce(AssetSource, Heard),
    TableCut(Box<TableReady>),
    MidiListing(Box<MidiListing>),
    MidiClip(Box<MidiClip>),
    MidiWritten(Box<MidiWritten>),
}

impl Prepared {
    /// 確定が、文書のフォルダの音を動かすか。動かす前に、文書のものとして押さえる。
    pub(crate) const fn moves_sounds(&self) -> bool {
        matches!(self, Self::SaveAs(..))
    }
}

/// 取り込む準備のできたテイク。
pub(crate) struct TakeReady {
    pub(crate) source: AssetSource,
    /// クリップにする周。テイクの全部なら `None`。
    pub(crate) turn: Option<TakeTurn>,
    /// 読んでから確定するまで、テイクを押さえておくもの。
    pub(crate) hold: Hold,
}

/// 準備の終わった仕事。[`crate::App::execute`] に渡すと、確定する (か、やめた・失敗したことが記録される)。
///
/// 渡さずに手放すと、`App` は仕事が進んでいると思ったままになる。置いた音は、残る: もう指されているかもしれない。
#[must_use = "App::execute に渡すまで、仕事は終わらない"]
pub struct Finished {
    pub(crate) id: JobId,
    pub(crate) outcome: Result<Prepared, Error>,
    /// 準備が置いた音。準備が失敗していても、途中まで置いたもの。
    pub(crate) sounds: Option<Laid>,
}

impl Finished {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }
}

impl Work {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }

    /// 準備を、前に済ませた `made` で済ませる。
    pub(crate) fn with(self, made: Made) -> Copied {
        Copied {
            id: self.id,
            files: self.files,
            outcome: Ok(made),
        }
    }

    /// 準備をする。長くかかる。`App` には触らない。やめると言われたら、書きかけを消して、すぐに返る。
    ///
    /// 中で panic しても、失敗した仕事として返る (進んでいる仕事が、いつまでも残らない)。
    pub fn run(self) -> Finished {
        self.prepare().placed()
    }

    /// [`Work::run`] の、音を置く前まで。続けるには [`Copied::placed`]。
    pub fn prepare(self) -> Copied {
        let Self {
            id,
            files,
            progress,
            plan,
        } = self;
        let task = Task {
            files: Arc::clone(&files),
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| plan.prepare(task, &progress)));
        let outcome = outcome.unwrap_or(Err(Error::JobBroke));
        Copied { id, files, outcome }
    }
}

impl Plan {
    /// `job` は、`task` のものと同じ。
    fn prepare(self, task: Task<'_, Disk>, job: &Arc<Progress>) -> Result<Made, Error> {
        let with = |what, of, ready| Made {
            what,
            sounds: Some((of, ready)),
        };
        let what = match self {
            Self::Import {
                folder,
                path,
                seen,
                hits,
            } => {
                let found = folder.find(&task.files)?;
                let (held, seen) = (Held::default(), seen.as_ref());
                let (source, hits, ready) = if hits {
                    assets::prepare_import_with_hits(task, &found, held, &path, seen)?
                } else {
                    let (source, ready) = assets::prepare_import(task, &found, held, &path, seen)?;
                    (source, Vec::new(), ready)
                };
                return Ok(with(Prepared::Import(source, hits), folder, ready));
            }
            Self::Several { folder, files } => {
                let found = folder.find(&task.files)?;
                let held = Held::default();
                let (sources, ready) = assets::prepare_import_several(task, &found, held, &files)?;
                return Ok(with(Prepared::Several(sources), folder, ready));
            }
            Self::Locate {
                folder,
                path,
                wanted,
                replace,
            } => {
                let found = folder.find(&task.files)?;
                let (located, ready) =
                    assets::prepare_locate(task, &found, Held::default(), &path, &wanted, replace)?;
                return Ok(with(Prepared::Locate(located), folder, ready));
            }
            Self::Collect { from, to, contents } => {
                let from = AssetFolder::at(&task.files, &from)?;
                if !from.exists(&task.files)? {
                    let missing = std::io::ErrorKind::NotFound.into();
                    return Err(FileError::io_at(&from.path())(missing).into());
                }
                let found = to.find(&task.files)?;
                let ready = assets::prepare_bring(task, &from, &found, Held::default(), &contents)?;
                return Ok(with(Prepared::Collect(from.path()), to, ready));
            }
            Self::Bring { from, to, contents } => {
                let found = to.find(&task.files)?;
                let ready = assets::prepare_bring(task, &from, &found, Held::default(), &contents)?;
                return Ok(with(Prepared::Bring, to, ready));
            }
            Self::SaveAs {
                path,
                belief,
                writing,
                from,
                to,
                contents,
            } => {
                let target = aoto_file::prepare_target(&task, &path, belief, writing)?;
                let ready = assets::prepare_bring(task, &from, &to, Held::default(), &contents)?;
                Prepared::SaveAs(target, ready)
            }
            Self::Verify { folder, contents } => Prepared::Verify(match folder.find(&task.files) {
                Ok(folder) => folder.verify(&task.files, &contents, task.progress)?,
                Err(error) => {
                    let state = without_folder(&error);
                    contents.into_iter().map(|own| (own, state)).collect()
                }
            }),
            Self::Survey {
                folder,
                project,
                references,
                purging,
            } => purging::survey(task, &folder, (project.as_deref(), references), purging)?,
            Self::PutAway(own) => Prepared::PutAway(Box::new(own.run(&task.files, task.progress)?)),
            Self::Take {
                folder,
                takes,
                take,
                lap,
            } => {
                let found = folder.find(&task.files)?;
                let hold = takes.hold(&take)?;
                let stored = hold.take();
                if stored.frames == 0 {
                    return Err(Error::EmptyTake { take });
                }
                let name = recording::sound_name(&stored.about.track_name);
                let turn = recording::picked(stored, lap)?;
                let (source, ready) =
                    assets::prepare_take(task, &found, Held::default(), hold.sound()?, &name)?;
                let take = TakeReady { source, turn, hold };
                return Ok(with(Prepared::Take(Box::new(take)), folder, ready));
            }
            Self::Sounds { home, path } => {
                Prepared::Sounds(Box::new(sounds::remove(&home, &task, &path)?))
            }
            Self::Library { home, act } => Prepared::Library(Box::new(act.run(&home, task)?)),
            Self::Preset { home, name, folder } => {
                return fetch(&home, &name, folder, task);
            }
            Self::Bounce {
                folder,
                performance,
            } => {
                let found = folder.find(&task.files)?;
                let (source, ready, heard) = performance.write((task, job), &found)?;
                return Ok(with(Prepared::Bounce(source, heard), folder, ready));
            }
            Self::TableCut(cutting) => return cutting.run(task),
            Self::Midi { path, want, meter } => want.read(&path, meter, task.progress)?,
            Self::MidiExport(writing) => {
                Prepared::MidiWritten(Box::new(writing.run(task.files, task.progress)?))
            }
            Self::ListTakes { takes } => {
                let listing = takes.list(task.progress);
                Prepared::Takes(listing.map_err(|error| Error::NoTakes(error.to_string()))?)
            }
            Self::Restore { folder, batch } => {
                let (files, progress) = (Arc::clone(&task.files), task.progress);
                let old = folder.find(&files)?;
                let found = assets::prepare_restore(task, &old, Held::default(), batch.as_deref())?;
                let now = folder.find(&files)?;
                // 足りない音が戻るだけで、参照は変わらない。ここから先は、やめられない。
                if !progress.commit() {
                    return Err(Error::Cancelled {
                        why: Stopped::Asked,
                    });
                }
                let (restored, left) = found.commit(&now)?;
                Prepared::Restored(restored, left)
            }
        };
        Ok(what.into())
    }
}

/// 確定ですること。頼まれたときに決まり、`App` が持つ (準備するスレッドには渡らない)。
pub(crate) enum Commit {
    Bounce(Box<Bouncing>),
    /// 切った表を鳴らすところ。尋ねるだけなら、ない。
    TableCut(Option<Landing>),
    Import {
        landing: Landing,
    },
    /// まとめて取り込む。
    Several(Landings),
    Take {
        take: String,
        /// クリップを置くスロット。
        slot: (TrackId, SceneId),
    },
    ListTakes,
    MidiRead,
    /// クリップを置くスロット。
    MidiImport {
        slot: (TrackId, SceneId),
        /// テンポの変化も置くなら、ファイルの頭を合わせる曲の位置。
        tempos_at: Option<Beats>,
    },
    /// 済んだことを答えるだけ。
    MidiExport,
    /// 済んだことを答えるだけ。
    Library,
    /// 済んだことを答えるだけ。
    Sounds,
    Preset {
        name: String,
        spot: Spot,
    },
    Locate {
        asset: AssetId,
        wanted: Identity,
    },
    Collect,
    Verify,
    Unused,
    Purge,
    Restore,
    Save {
        path: PathBuf,
    },
    Recover {
        journal: DocumentId,
        recovered: Box<Recovered>,
        /// 捨てることになる作業を、頼んだ人が見たときの revision。
        replacing: Revision,
    },
}

impl Commit {
    /// 尋ねるだけの仕事か。何も書かず、何も押さえていないので、ほかの仕事に、いつでも場所を譲れる。
    const fn is_question(&self) -> bool {
        matches!(self, Self::TableCut(None))
    }

    pub(crate) fn kind(&self) -> JobKind {
        match self {
            Self::Bounce(_) => JobKind::Bounce,
            Self::TableCut(Some(_)) => JobKind::TableCut,
            Self::TableCut(None) => JobKind::TableAsk,
            Self::Import { .. } | Self::Several(_) => JobKind::Import,
            Self::Take { .. } => JobKind::Take,
            Self::ListTakes => JobKind::Takes,
            Self::MidiRead | Self::MidiImport { .. } | Self::MidiExport => JobKind::Midi,
            Self::Library => JobKind::Library,
            Self::Sounds => JobKind::Sounds,
            Self::Preset { .. } => JobKind::Preset,
            Self::Locate { .. } => JobKind::Locate,
            Self::Collect { .. } => JobKind::Collect,
            Self::Verify => JobKind::Verify,
            Self::Unused => JobKind::Unused,
            Self::Purge => JobKind::Purge,
            Self::Restore => JobKind::Restore,
            Self::Save { .. } => JobKind::Save,
            Self::Recover { .. } => JobKind::Recover,
        }
    }
}

/// 仕事をやめた理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Stopped {
    #[error("it was cancelled")]
    Asked,
    #[error("another project was opened")]
    Replaced,
    #[error("the project was saved elsewhere")]
    Moved,
    #[error("the project was edited, and recovering would have thrown that edit away")]
    Edited,
    #[error("the asset it was for was removed or replaced")]
    Retargeted,
    #[error("the slot it was for is no longer an empty slot, so nothing was put into it")]
    SlotLost,
    #[error("the track it was for was removed, so nothing was added")]
    TrackLost,
    #[error(
        "another sound or instrument was chosen for its track meanwhile, so nothing was added"
    )]
    SamplerChanged,
    #[error(
        "the track was edited meanwhile, and replacing it would have thrown that edit away, so the project was left as it is: bounce it again"
    )]
    SourceEdited,
    #[error("the scene it was for was removed, so nothing was added")]
    SceneLost,
    #[error("the pad it was for was removed, so nothing was added")]
    PadLost,
    #[error("there is no room for its pad any more (the track is full, or another pad plays that note), so nothing was added")]
    PadTaken,
    #[error("there is no room for another track any more, so nothing was added")]
    TracksFull,
    #[error("the device chain it was for was changed or removed, so the preset was not loaded")]
    ChainChanged,
    #[error("the app is quitting")]
    Quitting,
}

/// 進んでいる仕事。
pub(crate) struct Running {
    pub(crate) id: JobId,
    pub(crate) request: Request,
    pub(crate) commit: Commit,
    pub(crate) progress: Arc<Progress>,
    /// 頼まれたときの文書と、その場所。
    pub(crate) document: DocumentId,
    pub(crate) path: Option<PathBuf>,
    /// 確定しなくても、取り下げない音。
    pub(crate) named: Named,
    pub(crate) stopped: Option<Stopped>,
}

impl Running {
    /// やめる。最初の理由だけが残る。返すのは、やめられたか: もう確定していれば、何も変えない。
    pub(crate) fn stop(&mut self, why: Stopped) -> bool {
        let stopping = self.progress.cancel();
        if stopping {
            self.stopped.get_or_insert(why);
        }
        stopping
    }

    /// 読み書きするところ: 依頼が書いたものと、プロジェクト。
    pub(crate) fn places(&self) -> Vec<PathBuf> {
        let named = match &self.request {
            Request::AssetImport { path, .. }
            | Request::AssetLocate { path, .. }
            | Request::MidiRead { path }
            | Request::SoundFolderRemove { path, .. } => Some(path),
            Request::AssetsImport { order, .. } => order.files.first(),
            Request::AssetCollect { folder, .. } => Some(folder),
            Request::MidiImport { order, .. } => Some(&order.path),
            Request::MidiExport { order } => Some(&order.out),
            Request::Save { path, .. } => path.as_ref(),
            Request::LibrarySet { folder, .. } => folder.as_ref(),
            _ => None,
        };
        let mut places: Vec<PathBuf> = named.into_iter().chain(&self.path).cloned().collect();
        places.dedup();
        places
    }

    /// 覚えておくための、名前と進み具合。
    pub(crate) fn name(&self) -> (JobId, JobKind, Arc<Progress>) {
        (self.id, self.commit.kind(), Arc::clone(&self.progress))
    }

    pub(crate) fn shown(&self) -> Job {
        shown(
            self.id,
            self.commit.kind(),
            if self.stopped.is_some() {
                JobState::Cancelling
            } else {
                JobState::Running
            },
            &self.progress,
        )
    }
}

pub(crate) fn shown(id: JobId, kind: JobKind, state: JobState, progress: &Progress) -> Job {
    let (done_bytes, total_bytes) = progress.bytes();
    Job {
        id,
        kind,
        state,
        done_bytes,
        total_bytes,
        found: (kind == JobKind::Scan).then(|| progress.found()),
    }
}

/// 仕事が進む列。終わった結果は、列ごとに覚える: 一覧の中を動く・打つだけで次々に終わるものが、ほかの列の結果を押し出さない。
/// 仕事の種類では分けない: 同じ種類が、別の列でも進む (音を探すことと、音のフォルダを外すこと)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Line {
    /// 1 度に 1 つの、ほかのすべて ([`Jobs::running`])。
    Jobs,
    /// 音のフォルダを調べる ([`crate::sounds`])。
    Scans,
    /// 見つけた音を読む ([`crate::reads`])。
    Reads,
    /// 索引を探す ([`crate::searches`])。
    Searches,
    /// 音を書き出す ([`crate::exports`])。
    Exports,
    /// 保存を書く ([`crate::saves`])。
    Saves,
}

/// 終わった仕事。
struct Ended {
    job: Job,
    result: Result<AssetWork, Arc<Error>>,
}

/// 仕事の世話: 進んでいるもの 1 つと、最近終わったもの。
pub(crate) struct Jobs {
    /// 次の仕事の名前。
    next: JobId,
    pub(crate) running: Option<Running>,
    /// 列ごとに、[`REMEMBERED`] 個まで。
    ended: BTreeMap<Line, VecDeque<Ended>>,
    /// 準備を進める先。なければ、依頼の中で続けて行う。
    pub(crate) worker: Option<Box<dyn Worker>>,
}

impl Jobs {
    pub(crate) fn new() -> Self {
        Self {
            next: JobId::fresh(),
            running: None,
            ended: BTreeMap::new(),
            worker: None,
        }
    }

    /// ほかの仕事を断らせる仕事。尋ねるだけのものは、数えない ([`Jobs::take_place`])。
    pub(crate) fn busy(&self) -> Option<&Running> {
        self.running
            .as_ref()
            .filter(|running| !running.commit.is_question())
    }

    /// 渡し終えた仕事 `running` を、進んでいる仕事にする。尋ねるだけの仕事が進んでいたら、やめて、代わる: 答えは、ここで決まる。
    /// スレッドは、それが読むのをやめて返ってから、次へ進む。
    pub(crate) fn take_place(&mut self, running: Running) {
        if let Some(question) = self.running.replace(running) {
            question.progress.cancel();
            let gave_way = Err(Arc::new(Error::QuestionGaveWay));
            self.remember(Line::Jobs, question.name(), gave_way);
        }
    }

    /// 次の仕事の名前。始まったら [`Jobs::named`] を呼ぶまで、同じものを返す。
    pub(crate) const fn name(&self) -> JobId {
        self.next
    }

    /// 仕事 `id` が始まった。渡せなかった仕事には呼ばないので、始まらなかったものは番号を使わない。
    pub(crate) fn named(&mut self, id: JobId) {
        self.next = id.next();
    }

    /// `line` で終わった仕事の結果を覚える。
    pub(crate) fn remember(
        &mut self,
        line: Line,
        (id, kind, progress): (JobId, JobKind, Arc<Progress>),
        result: Result<AssetWork, Arc<Error>>,
    ) {
        let ended = self.ended.entry(line).or_default();
        if ended.len() >= REMEMBERED {
            ended.pop_front();
        }
        let job = shown(id, kind, JobState::Done, &progress);
        ended.push_back(Ended { job, result });
    }

    /// 終わった仕事 `id` の結果。知らなければ `None`。
    pub(crate) fn result(&self, id: JobId) -> Option<Result<(Job, AssetWork), Error>> {
        let ended = self
            .ended
            .values()
            .flatten()
            .find(|ended| ended.job.id == id)?;
        Some(match &ended.result {
            Ok(work) => Ok((ended.job.clone(), work.clone())),
            Err(error) => Err(Error::Job(Arc::clone(error))),
        })
    }
}
