//! 保存を、アプリの錠の外で書く。
//!
//! ```text
//! 写す     (短い。錠の中)   中身を作り、これから書くことを記録に書き留める ([`Entry::Saving`])。ここからあとの編集は、入らない
//! 書く     (長い。錠の外)   Store::run: 比べて、書いて、名前を付け替え、ディスクに届かせる
//! 確かめる (短い。錠の中)   文書のファイルと「保存済み」の位置を、写したときのものにする。利用者のディスクには触らない
//! ```
//!
//! 答えないドライブで止まるのは、「書く」だけ: そのあいだも、編集・再生・停止・別の場所への保存は通る。
//!
//! - スレッドは、保存 1 つに 1 本。OS の呼び出しの中で止まったものは、起こした側からは止められないので、[`MOST`] 本まで残る。
//! - 1 つの文書の、同じ場所への保存は、済むまで次を断る ([`Error::SaveRunning`])。並べて待たせない: 答えないドライブの後ろに並んでも、進まない。
//! - 別の場所への保存は、前の保存をやめさせて、代わる。名前を付け替える瞬間を過ぎていたら、やめられない。あとから済んだと分かっても、
//!   文書がまだその場所にいるときだけ、文書に伝える ([`Saves::may_tell`])。
//! - 書けたか分からない中身は、この文書のもの。文書が覚えていて ([`Origin::also`](aoto_file::recovery::Origin::also))、
//!   あいだに始まった記録にも入り、同じ場所への次の保存は、それを人の変更とみなさない ([`Saves::late`])。
//! - 音声ファイルを持っていく保存は、写すところまでが、ふつうの仕事 ([`crate::jobs`])。写し終えたら、同じ名前のまま、ここへ移る
//!   ([`App::hand_over`]): 写す → 書く → 確かめる、で 1 つの仕事に見える。音に正式な名前を付けるのも、「書く」の中。
//! - 置いてきた音 (まだ保存していなかった文書のもの) は、書く前に書き付ける: 置き換えてから確かめるまでのあいだに落ちても、次の起動は片付けない。
//!   書かずに終わったら、取り下げる。

use std::collections::{BTreeSet, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

use aoto_core::{Position, Revision};
use aoto_file::assets::{AssetError, LeftFile, Ready};
use aoto_file::recovery::Entry;
use aoto_file::{Belief, Contents, FileError, Identity, Progress, Target, Unsaved, LOCK_WAIT};
use aoto_ipc::{DocumentId, Job, JobId, JobKind, JobState, Request, ResultOf, Saving, View};

use crate::app::assets::left_behind;
use crate::document::Tried;
use crate::jobs::{shown, AssetsOf, Disk, Jobs, Line, Running, Stopped};
use crate::keeping::Keeping;
use crate::{App, AssetWork, Begun, Error};

/// 返ってこないスレッドの数の上限。これだけ残っていたら、次の保存は断る。
const MOST: usize = 4;

/// 保存を書く先。アプリ本体が、1 つに 1 本、スレッドを起こす ([`crate::App::with_storer`])。
///
/// 受け取ったものを [`Store::run`] し、返ったものを、同じ `App` の [`crate::App::execute`] に渡す。
/// [`Storer::start`] は、錠の中から呼ばれるので、待たず、`App` に戻らない。前のものが返っていなくても、次を渡す。
pub trait Storer: Send {
    /// 渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。
    fn start(&mut self, store: Store) -> Result<(), String>;
}

impl Storer for Sender<Store> {
    fn start(&mut self, store: Store) -> Result<(), String> {
        self.send(store).map_err(|error| error.to_string())
    }
}

/// 錠の外で書く、保存 1 つ。
#[must_use = "run して、返ったものを App::execute に渡すまで、保存は終わらない"]
pub struct Store {
    id: JobId,
    files: Disk,
    progress: Arc<Progress>,
    path: PathBuf,
    contents: Contents,
    belief: Belief,
    late: Vec<Identity>,
    /// 写し終えた音。
    bringing: Option<Bringing>,
    /// 文書が移る先なら、その音のフォルダも、ここで開いておく。
    moves: bool,
    /// いまあるファイルの、リンクをたどった場所を、書く前に入れる。
    real: Arc<OnceLock<PathBuf>>,
}

impl Store {
    /// どの仕事か。
    #[must_use]
    pub const fn job(&self) -> JobId {
        self.id
    }

    /// 書く。答えないドライブでは返らない。アプリの錠を持たずに呼ぶ。中で panic しても、失敗した保存として返る。
    pub fn run(self) -> Stored {
        let id = self.id;
        let done = catch_unwind(AssertUnwindSafe(|| self.write()));
        let (outcome, folder) = done.unwrap_or((Err(Error::JobBroke), None));
        Stored {
            id,
            outcome,
            folder,
        }
    }

    fn write(self) -> (Result<Identity, Error>, Option<Keeping>) {
        let (path, late) = (self.path.as_path(), self.late.as_slice());
        if let Ok(real) = self.files.real_path(path) {
            // 入れるのは、ここだけ。
            let _ = self.real.set(real);
        }
        let (files, progress) = (&*self.files, &*self.progress);
        let saved = if let Some(bringing) = self.bringing {
            let own = (path, &self.contents, &bringing.sounds);
            let (accepted, ready) = ((bringing.target, late), bringing.ready);
            aoto_file::save_bringing_unless_cancelled(
                files, LOCK_WAIT, own, accepted, ready, progress,
            )
        } else {
            let own = (path, &self.contents);
            aoto_file::save_unless_cancelled(files, LOCK_WAIT, own, (self.belief, late), progress)
        };
        let saved = saved.map_err(|error| match error {
            Unsaved::Cancelled => Error::Cancelled {
                why: Stopped::Asked,
            },
            Unsaved::File(error) => error.into(),
        });
        let landed = saved.as_ref().map_or_else(Error::is_not_durable, |_| true);
        let folder = (self.moves && landed).then(|| {
            let folder = Keeping::new(AssetsOf::Project(self.path));
            folder.shared().look(&*self.files);
            folder
        });
        (saved, folder)
    }
}

/// 保存先に写し終えた音と、保存先を比べた結果。
struct Bringing {
    target: Target,
    ready: Ready<Disk>,
    /// 書く中身が使う音。
    sounds: BTreeSet<Identity>,
}

/// 保存の、書き方。
pub(crate) struct Writes {
    acknowledged: Option<Identity>,
    /// 写せなかった音。
    left: Vec<LeftFile>,
    /// 写し終えた仕事の続きなら、その名前と進み具合と、写したもの。
    job: Option<(JobId, Arc<Progress>, Target, Ready<Disk>)>,
}

impl Writes {
    pub(crate) const fn over(acknowledged: Option<Identity>, left: Vec<LeftFile>) -> Self {
        Self {
            acknowledged,
            left,
            job: None,
        }
    }
}

/// まだ保存していなかった文書の、置いてきた音を残すという書き付け。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Note {
    /// 書き付けるものがない。
    Needless,
    Written,
    /// 書き付けられなかった。記録を残す。
    Failed,
}

/// 書き終えた (書けなかった) 保存。
#[must_use = "App::execute に渡すまで、保存は終わらない"]
pub struct Stored {
    id: JobId,
    outcome: Result<Identity, Error>,
    folder: Option<Keeping>,
}

/// まだ返っていない保存。
struct Going {
    id: JobId,
    /// 始めた順。
    turn: u64,
    request: Request,
    progress: Arc<Progress>,
    document: DocumentId,
    revision: Revision,
    path: PathBuf,
    writing: Identity,
    saved: Position,
    belief: Belief,
    /// 写したときに、文書が使っていた音。
    sounds: BTreeSet<Identity>,
    /// 写していない音と、残っているフォルダ。
    left: (PathBuf, Vec<LeftFile>),
    /// 置いてきた音を残すという書き付け。
    note: Note,
    /// もう答えたなら、その答え。書いていないと決まっている。
    answered: Option<Arc<Error>>,
    /// 捨てた文書の記録を、書けたと分かるまで残してある。
    left_journal: bool,
    /// 長びいているので、人に見せる。
    shown: bool,
    /// 書く先の、リンクをたどった場所 ([`Store::write`])。
    real: Arc<OnceLock<PathBuf>>,
}

impl Going {
    /// ファイルに書くかもしれない。
    const fn is_open(&self) -> bool {
        self.answered.is_none()
    }
}

#[derive(Default)]
pub(crate) struct Saves {
    /// 書く先。なければ、依頼の中で書く。
    start: Option<Box<dyn Storer>>,
    going: Vec<Going>,
    turns: u64,
    /// 文書に伝えた、いちばん新しい保存の順。
    told_turn: u64,
    /// スレッドが返る前に答えたもの。始めた側に、まだ伝えていない。
    ended: Vec<(JobId, Arc<Error>)>,
    /// 書けた保存が、置いてきた音の書き付けに頼っている文書。
    noted: HashSet<DocumentId>,
}

impl Saves {
    pub(crate) fn start_with(&mut self, storer: impl Storer + 'static) {
        self.start = Some(Box::new(storer));
    }

    pub(crate) const fn has_thread(&self) -> bool {
        self.start.is_some()
    }

    /// 書くスレッドが残っているか。
    pub(crate) const fn is_busy(&self) -> bool {
        !self.going.is_empty()
    }

    fn open_of(&self, document: DocumentId) -> impl Iterator<Item = &Going> {
        let open = self.going.iter().filter(|going| going.is_open());
        open.filter(move |going| going.document == document)
    }

    /// 書いている途中の保存が指す音。どの文書のものでも: 捨てた文書の保存も、これからファイルに届く。いま開いている文書と、
    /// フォルダが同じこともある (同じファイルを、リンクから開いた)。
    pub(crate) fn sounds(&self) -> impl Iterator<Item = Identity> + '_ {
        let open = self.going.iter().filter(|going| going.is_open());
        open.flat_map(|going| &going.sounds).copied()
    }

    /// 文書 `document` を `path` に保存しはじめてよいか。
    pub(crate) fn may_begin(&self, document: DocumentId, path: &Path) -> Result<(), Error> {
        // 別の場所への保存に代わられたものは、待たない: その場所へ戻る保存は、排他の後ろで、短く待つ。
        let newest = self.open_of(document).last();
        if let Some(running) = newest.filter(|going| going.path == path) {
            return Err(running.is_running());
        }
        if self.going.len() >= MOST {
            return Err(Error::SavesStuck { count: MOST });
        }
        Ok(())
    }

    /// `path` (リンクをたどると `real`) を開いてよいか。書いている途中なら、読んだものが、すぐに替わる。
    pub(crate) fn may_open(&self, path: &Path, real: Option<&Path>) -> Result<(), Error> {
        let mut open = self.going.iter().filter(|going| going.is_open());
        let same = |going: &Going| {
            going.path == path
                || real.is_some_and(|real| going.real.get().is_some_and(|own| own == real))
        };
        let writing = open.find(|going| same(going));
        writing.map_or(Ok(()), |going| Err(going.is_running()))
    }

    /// 文書 `document` が `path` に書こうとして、書けたか分からない中身。
    fn late(&self, document: DocumentId, path: &Path) -> Vec<Identity> {
        let same = self.open_of(document).filter(|going| going.path == path);
        same.map(|going| going.writing).collect()
    }

    /// 仕事 `id` が、まだ答えていない保存なら、いまの様子。
    pub(crate) fn find(&self, id: JobId) -> Option<Job> {
        let going = self.going.iter().find(|going| going.id == id)?;
        let (progress, state) = (&going.progress, JobState::Running);
        (going.is_open()).then(|| shown(id, JobKind::Save, state, progress))
    }

    /// `which` の、進んでいる保存をやめさせる。やめたものは、書かれることがない。返すのは、やめたものがあるか。
    fn stop(&mut self, jobs: &mut Jobs, why: Stopped, which: impl Fn(&Going) -> bool) -> bool {
        let mut stopped = false;
        for going in &mut self.going {
            if !going.is_open() || !which(going) || !going.progress.cancel() {
                continue;
            }
            let error = Arc::new(Error::Cancelled { why });
            going.answered = Some(Arc::clone(&error));
            let name = (going.id, JobKind::Save, Arc::clone(&going.progress));
            jobs.remember(Line::Saves, name, Err(Arc::clone(&error)));
            self.ended.push((going.id, error));
            stopped = true;
        }
        stopped
    }

    /// 文書に伝えてよいか: いまの文書のもので、あとから始めた保存を、もう伝えていない。別の場所への保存に代わられていたら、
    /// 文書がまだその場所にいるときだけ。
    fn may_tell(&self, done: &Going, document: DocumentId, path: Option<&Path>) -> bool {
        let replaced = self.open_of(document).any(|other| other.turn > done.turn);
        done.document == document
            && done.turn > self.told_turn
            && (path == Some(&done.path) || !replaced)
    }

    /// 文書 `document` の記録を、書けたと分かるまで残す。残さなくてよければ `false`。
    pub(crate) fn leave_journal(&mut self, document: DocumentId) -> bool {
        let mut left = false;
        for going in &mut self.going {
            if going.is_open() && going.document == document {
                going.left_journal = true;
                left = true;
            }
        }
        left
    }

    /// 文書 `document` を捨てるのは、取り消しになった。
    pub(crate) fn take_journal_back(&mut self, document: DocumentId) {
        let own = self.going.iter_mut();
        own.filter(|going| going.document == document)
            .for_each(|going| going.left_journal = false);
    }

    /// 前に呼んでから、スレッドが返る前に答えたものと、その答え。
    pub(crate) fn told(&mut self) -> Vec<(JobId, Error)> {
        let ended = std::mem::take(&mut self.ended).into_iter();
        ended.map(|(id, error)| (id, Error::Job(error))).collect()
    }
}

impl Going {
    fn is_running(&self) -> Error {
        Error::SaveRunning {
            job: self.id,
            path: self.path.clone(),
        }
    }
}

impl App {
    /// 保存を、錠の外で書くようにする ([`Storer`])。書く先のないアプリは、依頼の中で書く。
    #[must_use]
    pub fn with_storer(mut self, storer: impl Storer + 'static) -> Self {
        self.saves.start_with(storer);
        self
    }

    /// 保存を書いているスレッドが残っているか。
    #[must_use]
    pub const fn is_saving(&self) -> bool {
        self.saves.is_busy()
    }

    /// 仕事 `job` が、書いている途中の保存か。
    #[must_use]
    pub fn is_saving_as(&self, job: JobId) -> bool {
        self.saves.find(job).is_some()
    }

    /// 保存 `job` が長びいているので、これからは [`View::saving`] に出す。
    pub fn save_takes_long(&mut self, job: JobId) {
        let own = self.saves.going.iter_mut().find(|going| going.id == job);
        if let Some(going) = own {
            going.shown = true;
        }
    }

    /// いまの文書の、長びいている保存。
    #[must_use]
    pub fn saving(&self) -> Option<Saving> {
        let newest = self.saves.open_of(self.document.id()).last();
        newest.filter(|going| going.shown).map(|going| Saving {
            job: going.id,
            path: going.path.to_string_lossy().into_owned(),
        })
    }

    /// 文書の、進んでいる保存をやめさせる: 別の場所への保存が代わる。
    pub(crate) fn give_up_saves(&mut self) {
        let document = self.document.id();
        let own = |going: &Going| going.document == document;
        self.saves.stop(&mut self.jobs, Stopped::Moved, own);
        self.say_what_is_written();
    }

    /// いまの文書のファイルに書いている保存を、文書に伝える ([`Document::dirty`](crate::Document::dirty))。始めた・やめた・済んだあとに。
    ///
    /// 済んだと聞いたものより前に始めたものは、まだ返っていなくても、もうファイルにない: 排他を放したあとで、あとのものが置き換えた。
    fn say_what_is_written(&mut self) {
        let path = self.document.path();
        let open = self.saves.open_of(self.document.id());
        let told = self.saves.told_turn;
        let here = open.filter(|going| path == Some(&going.path) && going.turn > told);
        let writing = here.map(|going| going.saved).collect();
        self.document.is_written_by(writing);
    }

    /// `job` が書いている途中の保存なら、頼まれたとおりにやめる。返すのは、やめたか。
    ///
    /// # Errors
    ///
    /// 名前を付け替える瞬間を過ぎていれば [`Error::TooLateToCancel`]。
    pub(crate) fn cancel_save(&mut self, job: Option<JobId>) -> Result<bool, Error> {
        let Some(job) = job.filter(|job| self.is_saving_as(*job)) else {
            return Ok(false);
        };
        let own = |going: &Going| going.id == job;
        if self.saves.stop(&mut self.jobs, Stopped::Asked, own) {
            self.say_what_is_written();
            Ok(true)
        } else {
            Err(Error::TooLateToCancel { job })
        }
    }

    /// 保存を始める: いまの中身を写して、書く側に渡す。始めてよいことは、[`Saves::may_begin`] で確かめてある。
    pub(crate) fn store(
        &mut self,
        request: &Request,
        path: &Path,
        writes: Writes,
    ) -> Result<Begun, Error> {
        let Writes {
            acknowledged,
            left,
            job,
        } = writes;
        let document = self.document.id();
        let sounds = self.document.session().asset_contents();
        let (named, bringing) = match job {
            Some((id, progress, target, ready)) => {
                if !ready.covers(&sounds) {
                    return Err(FileError::from(AssetError::MoreAssets).into());
                }
                let sounds = sounds.clone();
                let bringing = Bringing {
                    target,
                    ready,
                    sounds,
                };
                (Some((id, progress)), Some(bringing))
            }
            None => (None, None),
        };
        let belief = match &bringing {
            Some(bringing) => bringing.target.belief(),
            None => self.document.belief(path, acknowledged),
        };
        let held = self.hold_all();
        let (contents, saving) = match self.document.begin_save(path) {
            Ok(begun) => begun,
            Err(error) => {
                self.give_back(held);
                return Err(error.into());
            }
        };
        let lines = self.keep(held);
        self.give_up_saves();
        let late = self.saves.late(document, path);
        // 先に文書に覚えさせる: このあとで記録が始まっても、先頭の行に入る。
        self.document.may_hold(&saving);
        if !self.journal_saving(&lines, &saving) {
            self.journal(&lines);
        }
        if !lines.is_empty() {
            // つまみの線は、もう編集として通った。
            self.sequence = self.sequence.saturating_add(1);
            self.sound.publish(&mut self.document, &mut self.notes);
        }
        let note = if self.document.path().is_some() || left.is_empty() {
            Note::Needless
        } else if self.note_left(&left) {
            Note::Written
        } else {
            Note::Failed
        };
        let is_new = named.is_none();
        let real = Arc::default();
        let (id, progress) = named.unwrap_or_else(|| (self.jobs.name(), Arc::default()));
        let writing = contents.identity();
        let store = Store {
            id,
            files: Arc::clone(&self.files),
            progress: Arc::clone(&progress),
            path: path.to_owned(),
            contents,
            belief,
            late,
            bringing,
            moves: self.is_elsewhere(path),
            real: Arc::clone(&real),
        };
        let started = match &mut self.saves.start {
            Some(storer) => storer.start(store),
            None => Err("nothing writes saves".to_owned()),
        };
        if let Err(problem) = started {
            // アプリが生きているあいだは、起きない: 受け手を起こせなければアプリは起動せず、受け手は panic しても次を受け取り、
            // 自分からは口を閉じない。だから、ここまでに変えたもの (代わられた保存、書き留めた行) を、戻す道は作らない。
            return Err(Error::NoWorker(problem));
        }
        if is_new {
            self.jobs.named(id);
        }
        self.saves.turns = self.saves.turns.saturating_add(1);
        let session = self.document.session();
        self.saves.going.push(Going {
            id,
            turn: self.saves.turns,
            request: request.clone(),
            progress,
            document,
            revision: session.revision(),
            path: path.to_owned(),
            writing,
            saved: session.position(),
            belief,
            sounds,
            left: (self.assets_of().shown(), left),
            note,
            answered: None,
            left_journal: false,
            // 音を写す仕事の続きは、もう仕事として見えている。
            shown: !is_new,
            real,
        });
        self.say_what_is_written();
        Ok(Begun::Started(id))
    }

    /// 音を写し終えた仕事 `running` を、書く保存に移す。名前は変わらない: 頼んだ者には、1 つの仕事のまま。返すのは、まだ済んでいない答え。
    pub(crate) fn hand_over(
        &mut self,
        running: Running,
        path: &Path,
        (target, ready): (Target, Ready<Disk>),
    ) -> Result<View, Error> {
        self.saves.may_begin(self.document.id(), path)?;
        let writes = Writes {
            acknowledged: None,
            left: ready.left().to_vec(),
            job: Some((running.id, running.progress, target, ready)),
        };
        drop(self.store(&running.request, path, writes)?);
        // 始めたときの答えと同じ。まだ何も変わっていない。
        Ok(View {
            started: Some(running.id),
            ..self.bare_view()
        })
    }

    /// 保存が終わった。どこにも書かなかったなら、置いてきたものはないので、書き付けを取り下げる。同じ書き付けに頼る保存が、
    /// ほかに書いている途中か、もう書けているなら、残す。
    fn settle_note(&mut self, done: &Going, landed: bool) {
        if done.note != Note::Written {
            return;
        }
        if landed {
            self.saves.noted.insert(done.document);
            return;
        }
        let mut others = self.saves.going.iter();
        let needed = self.saves.noted.contains(&done.document)
            || others.any(|own| own.document == done.document && own.note == Note::Written);
        if let Some(recovery) = self.recovery.as_ref().ok().filter(|_| !needed) {
            recovery.forget_behind(done.document);
        }
    }

    /// 書き終えた保存を、確かめる。
    pub(crate) fn stored(&mut self, stored: Stored) -> Result<View, Error> {
        let Stored {
            id,
            outcome,
            folder,
        } = stored;
        let at = self.saves.going.iter().position(|going| going.id == id);
        let Some(done) = at.map(|at| self.saves.going.remove(at)) else {
            self.adopt(folder, false);
            return Err(Error::NoSuchJob);
        };
        let landed = (outcome.as_ref()).map_or_else(|error| error.written().is_some(), |_| true);
        self.settle_note(&done, landed);
        if let Some(error) = done.answered {
            self.adopt(folder, false);
            return Err(Error::Job(error));
        }
        let outcome = self.confirm(&done, outcome);
        self.say_what_is_written();
        self.adopt(folder, outcome.is_ok());
        let name = (id, JobKind::Save, Arc::clone(&done.progress));
        match outcome {
            Ok(()) => {
                let (from, left) = done.left;
                let work = AssetWork {
                    left_behind: left_behind(&from, left),
                    of: Some(Box::new(ResultOf {
                        document: done.document,
                        path: Some(done.path.to_string_lossy().into_owned()),
                        revision: done.revision,
                    })),
                    ..AssetWork::default()
                };
                self.jobs.remember(Line::Saves, name, Ok(work.clone()));
                Ok(self.passed(&done.request, None, &work))
            }
            Err(error) => {
                let error = Arc::new(self.applied_but_not_durable(error));
                self.jobs
                    .remember(Line::Saves, name, Err(Arc::clone(&error)));
                Err(Error::Job(error))
            }
        }
    }

    /// 書いた結果を、文書と記録に伝える。
    fn confirm(&mut self, done: &Going, outcome: Result<Identity, Error>) -> Result<(), Error> {
        let tells = (self.saves).may_tell(done, self.document.id(), self.document.path());
        let landed = match &outcome {
            Ok(written) => Some(*written),
            Err(error) => error.written(),
        };
        let Some(written) = landed else {
            // 前の、返ってこない保存が、排他を持ったまま。
            let locked = outcome.as_ref().is_err_and(Error::is_locked);
            let ours = self.saves.going.iter();
            let ours = ours.filter(|_| locked).find(|own| own.path == done.path);
            return Err(match (ours, outcome) {
                (Some(own), _) => own.is_running(),
                (None, Err(error)) => error,
                (None, Ok(_)) => return Ok(()),
            });
        };
        if outcome.is_ok() && done.left_journal {
            // 捨てた文書の、最後の保存が済んだ。
            if let Ok(recovery) = &mut self.recovery {
                recovery.erase(done.document);
            }
        }
        if !tells {
            return outcome.map(|_| ());
        }
        if self.document.path() != Some(&done.path) {
            let now = self.document.session().asset_contents();
            if !now.is_subset(&done.sounds) {
                return Err(Error::SavedWithoutNewSounds {
                    path: done.path.clone(),
                });
            }
        }
        self.saves.told_turn = done.turn;
        self.document.took(&Tried {
            path: &done.path,
            belief: done.belief,
            written,
            saved: outcome.is_ok().then_some(done.saved),
        });
        if done.left_journal {
            // 終えるところ。記録は、もう片づけた。
        } else if outcome.is_err() || done.note == Note::Failed {
            self.restart_journal();
        } else if self.document.session().revision() != done.revision {
            // 取り消して「保存済み」に戻っていても、やり直せるものは、ファイルにない。
            self.journal_saved(&Entry::Saved {
                path: done.path.clone(),
                base: written,
                saved: done.saved,
            });
        } else {
            self.forget_journal(self.document.id());
        }
        outcome.map(|_| ())
    }
}
