//! 見つけた音 1 つを読む仕事: いまは、波形の絵 ([`aoto_ipc::Request::SoundOutline`])。
//!
//! 一覧の中を動いているあいだに頼まれるので、答えが要るのは、いつも最後の 1 つ。だから、ほかの仕事 ([`crate::jobs`]、
//! [`crate::sounds`]) と並んで進む専用の列で、**新しい頼みが、前の頼みに代わる**:
//!
//! ```text
//! 答えを待っている頼み (Asked)   多くて 1 つ。新しいものが来たら、前のものには、すぐ ReadReplaced と答える
//! スレッドが読んでいるもの (Reading)   多くて 1 つ。代わられたら、やめる合図を送る。返るまで、次の頼みは待つ
//! ```
//!
//! # 答えないディスク
//!
//! 止まった読み込みは、やめる合図も見られない。だから、答えはスレッドが返るのを待たない: 代わられた・やめたは、すぐに答える。
//! 答えないと分かれば ([`crate::answering`])、[`Error::NotAnswering`] と答え、そのスレッドが返るまで、次の頼みも同じ理由で
//! すぐに断る。もう 1 本のスレッドは起こさない: それも止まりうるので、きりがない。
//!
//! 名指しで「やめる」と言われたときだけは、控えを書く瞬間を過ぎていたら断る ([`Error::TooLateToCancel`]): やめたと言ったあとに、
//! 書いたものが現れないように。代わる・終えるは、何も書かないとは言わないので、いつでもすぐに答える。
//!
//! # 文書とは関わらない
//!
//! [`Read`] も [`ReadDone`] も、文書も、確定すること ([`crate::jobs::Commit`]) も持たない。だから、読んでいるあいだに文書が替わっても
//! 答えは有効で、ここから文書を変える道はない。取り込みは、逆に [`crate::jobs::Running`] で、文書が替わればやめる。型が違うので、
//! 取り違えられない。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aoto_file::assets::Task;
use aoto_file::sounds::SoundHome;
use aoto_file::Progress;
use aoto_ipc::{Job, JobId, JobKind, JobState, Request, SoundReport, SoundSeen, View};

use crate::answering::{heard, Answering};
use crate::jobs::{shown, Disk, Stopped};
use crate::{looked, sounds, App, AssetWork, Begun, Error};

/// 控えのファイルを、ほかの aoto が書き終えるのを待つ時間。[`crate::STUCK_AFTER`] より短く: 待っているだけのものを、止まったとみなさない。
const KEEP_WAIT: Duration = Duration::from_secs(1);

/// 音を読む仕事を進める先。アプリ本体が、ほかの仕事とは別のスレッドを 1 つ持ってつなぐ ([`App::with_reader`])。
///
/// 受け取った仕事を [`Read::run`] し、返ったものを、同じ `App` の [`App::execute`] に渡す。
/// [`Reader::start`] は `execute` の中から呼ばれるので、待たず、`App` に戻らない。
pub trait Reader: Send {
    /// 仕事を渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。仕事は始まらなかったことになる。
    fn start(&mut self, read: Read) -> Result<(), String>;
}

/// 始まった、音を読む仕事の、長い部分。
#[must_use = "run して、返ったものを App::execute に渡すまで、次の音は読まれない"]
pub struct Read {
    id: JobId,
    files: Disk,
    /// `files` で終わった読み書きの数。
    answers: Arc<AtomicU64>,
    progress: Arc<Progress>,
    home: SoundHome,
    path: PathBuf,
    seen: SoundSeen,
}

/// 終わった、音を読む仕事。
#[must_use = "App::execute に渡すまで、次の音は読まれない"]
pub struct ReadDone {
    id: JobId,
    outcome: Result<Box<SoundReport>, Error>,
}

impl ReadDone {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }
}

impl Read {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }

    /// 読む。答えないディスクでは、戻らないこともある。`App` には触らない。中で panic しても、失敗した仕事として返る。
    pub fn run(self) -> ReadDone {
        let task = Task {
            files: self.files,
            wait: KEEP_WAIT,
            progress: &self.progress,
        };
        let read = || sounds::outline(&self.home, &task, &self.path, self.seen);
        let outcome = catch_unwind(AssertUnwindSafe(read)).unwrap_or(Err(Error::JobBroke));
        ReadDone {
            id: self.id,
            outcome: outcome.map(Box::new),
        }
    }
}

/// 答えを待っている頼み。
struct Asked {
    id: JobId,
    request: Request,
    progress: Arc<Progress>,
    /// スレッドが空くのを待っているなら、渡すもの。
    held: Option<Read>,
}

/// スレッドが、いま読んでいるもの。
struct Reading {
    id: JobId,
    /// 終わった読み書きの数と、それを見ていて分かったこと。
    answers: Arc<AtomicU64>,
    answering: Answering,
    /// もう答えたなら、その答え。返ってきたものは捨てる。
    answered: Option<Arc<Error>>,
}

/// 音を読む仕事の世話。
#[derive(Default)]
pub(crate) struct Reads {
    /// 進める先。なければ、依頼の中で続けて読む。
    reader: Option<Box<dyn Reader>>,
    asked: Option<Asked>,
    reading: Option<Reading>,
    /// スレッドが返る前に答えた頼み。始めた側に、まだ伝えていないもの。
    ended: Vec<(JobId, Arc<Error>)>,
}

impl Reads {
    fn is_stuck(&self) -> bool {
        (self.reading.as_ref()).is_some_and(|reading| reading.answering.has_given_up())
    }

    /// 時刻 `now` に、読み込みを見る。
    fn watch(&mut self, now: Duration) {
        if let Some(reading) = &mut self.reading {
            let answers = reading.answers.load(Ordering::SeqCst);
            reading.answering.look(now, answers);
        }
    }

    /// スレッドが空いていれば、待っている頼みを渡す。
    fn hand_over(&mut self) -> Result<(), Error> {
        let (None, Some(reader)) = (&self.reading, &mut self.reader) else {
            return Ok(());
        };
        let Some(read) = self.asked.as_mut().and_then(|asked| asked.held.take()) else {
            return Ok(());
        };
        let reading = Reading {
            id: read.id,
            answers: Arc::clone(&read.answers),
            answering: Answering::default(),
            answered: None,
        };
        reader.start(read).map_err(Error::NoWorker)?;
        self.reading = Some(reading);
        Ok(())
    }
}

impl App {
    /// 見つけた音を読む仕事を `reader` に任せる ([`Reader`])。任せる先のないアプリは、依頼の中で続けて読む。
    #[must_use]
    pub fn with_reader(mut self, reader: impl Reader + 'static) -> Self {
        self.reads.reader = Some(Box::new(reader));
        self
    }

    /// 答えを待っている、音を読む仕事。
    #[must_use]
    pub fn read(&self) -> Option<Job> {
        let asked = self.reads.asked.as_ref()?;
        Some(shown(
            asked.id,
            JobKind::Outline,
            JobState::Running,
            &asked.progress,
        ))
    }

    /// 見つけた音の波形の絵を読みはじめる。前の頼みがあれば、それに代わる。
    pub(crate) fn outline(
        &mut self,
        request: &Request,
        path: &Path,
        seen: &SoundSeen,
    ) -> Result<Begun, Error> {
        let home = self.sounds.clone().map_err(Error::NoSounds)?;
        if self.reads.is_stuck() {
            return Err(Error::NotAnswering);
        }
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let (files, answers) = heard(Arc::clone(&self.files));
        let read = Read {
            id,
            files,
            answers,
            progress: Arc::clone(&progress),
            home,
            path: path.to_owned(),
            seen: seen.clone(),
        };
        if self.reads.reader.is_none() {
            self.jobs.named(id);
            return Ok(Begun::Done(looked(read.run().outcome?)));
        }
        self.end_read(Error::ReadReplaced);
        self.reads.asked = Some(Asked {
            id,
            request: request.clone(),
            progress,
            held: Some(read),
        });
        if let Err(error) = self.reads.hand_over() {
            self.reads.asked = None;
            return Err(error);
        }
        self.jobs.named(id);
        Ok(Begun::Started(id))
    }

    /// 答えを待っている頼みに、スレッドを待たずに `error` と答える。読んでいるなら、やめさせる。
    fn end_read(&mut self, error: Error) {
        let Some(asked) = self.reads.asked.take() else {
            return;
        };
        asked.progress.cancel();
        let error = Arc::new(error);
        let name = (asked.id, JobKind::Outline, asked.progress);
        self.jobs.remember(name, Err(Arc::clone(&error)));
        let reading = self.reads.reading.as_mut();
        if let Some(reading) = reading.filter(|reading| reading.id == asked.id) {
            reading.answered = Some(Arc::clone(&error));
        }
        self.reads.ended.push((asked.id, error));
    }

    /// `job` が、答えを待っている頼みなら、頼まれたとおりにやめる。返すのは、やめたか。
    ///
    /// # Errors
    ///
    /// 控えを書く瞬間を過ぎていれば [`Error::TooLateToCancel`]。その頼みは、続きを待つ。
    pub(crate) fn cancel_read(&mut self, job: Option<JobId>) -> Result<bool, Error> {
        let asked = self.reads.asked.as_ref();
        let Some(asked) = asked.filter(|asked| Some(asked.id) == job) else {
            return Ok(false);
        };
        if !asked.progress.cancel() {
            return Err(Error::TooLateToCancel { job: asked.id });
        }
        self.end_read(Error::Cancelled {
            why: Stopped::Asked,
        });
        Ok(true)
    }

    /// アプリを終えるので、やめる。スレッドは待たない。
    pub(crate) fn quit_reads(&mut self) {
        self.end_read(Error::Cancelled {
            why: Stopped::Quitting,
        });
    }

    /// 読み込みが 1 つ返った。待っている頼みがあれば、次に渡す。
    pub(crate) fn read_done(&mut self, done: ReadDone) -> Result<View, Error> {
        let ReadDone { id, outcome } = done;
        let reading = self.reads.reading.take_if(|reading| reading.id == id);
        let reading = reading.ok_or(Error::NoSuchJob)?;
        if let Some(error) = reading.answered {
            if let Err(error) = self.reads.hand_over() {
                self.end_read(error);
            }
            return Err(Error::Job(error));
        }
        let asked = self.reads.asked.take().ok_or(Error::NoSuchJob)?;
        let name = (id, JobKind::Outline, asked.progress);
        match outcome {
            Ok(report) => {
                let work = AssetWork {
                    of: Some(Box::new(self.result_of())),
                    ..looked(report)
                };
                self.jobs.remember(name, Ok(work.clone()));
                Ok(self.passed(&asked.request, None, &work))
            }
            Err(error) => {
                let error = Arc::new(error);
                self.jobs.remember(name, Err(Arc::clone(&error)));
                Err(Error::Job(error))
            }
        }
    }

    /// 音を読む仕事を見回る。アプリ本体が、時間を決めて呼ぶ。`now` は、起動してからの時間 (戻らない時計)。
    ///
    /// 止まったままの読み込みを待っている頼みは、ここで終わる。返すのは、前に呼んでから、スレッドが返る前に答えた頼みと、その答え:
    /// 始めた側に伝える。
    pub fn tend_reads(&mut self, now: Duration) -> Vec<(JobId, Error)> {
        self.reads.watch(now);
        if self.reads.is_stuck() {
            self.end_read(Error::NotAnswering);
        }
        let ended = std::mem::take(&mut self.reads.ended).into_iter();
        ended.map(|(id, error)| (id, Error::Job(error))).collect()
    }
}
