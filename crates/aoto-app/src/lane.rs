//! ほかの仕事と並んで、専用のスレッド 1 つで進む仕事の列 ([`crate::reads`] と [`crate::searches`])。
//!
//! ```text
//! 答えを待っている頼み (Asked)      古い順。渡すのは、いちばん古いものだけ
//! スレッドが進めているもの (Going)   多くて 1 つ。返るまで、次は渡さない
//! ```
//!
//! スレッドは、OS の呼び出しの中で止まりうる。だから、答えはスレッドが返るのを待たない: やめる・代わる・ディスクが答えない
//! ([`crate::answering`]) は、すぐに答え、あとから返ったものは捨てる。もう 1 本のスレッドは起こさない: それも止まりうるので、きりがない。
//!
//! どの頼みを、いつ終わらせるか (新しいものが代わる、いくつまで並べる) は、使う側が決める。
//!
//! 音のフォルダを見る仕事 ([`crate::sounds::Scans`]) は、ここに入れない: 並ばず、進むものが 1 つだけで、書くので、やめたと答えるのは
//! スレッドが返ってから。進み具合を見せ、やめる途中も見せる。

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use aoto_file::Progress;
use aoto_ipc::{Job, JobId, JobKind, JobState, Request};

use crate::answering::Answering;
use crate::jobs::{shown, Jobs, Line, Stopped};
use crate::Error;

type Start<W> = Box<dyn FnMut(W) -> Result<(), String> + Send>;

/// 答えを待っている頼み。
pub(crate) struct Asked<W> {
    pub(crate) id: JobId,
    pub(crate) request: Request,
    pub(crate) progress: Arc<Progress>,
    /// まだスレッドに渡していないなら、渡すもの。
    pub(crate) held: Option<W>,
}

/// スレッドが、いま進めているもの。
struct Going {
    id: JobId,
    progress: Arc<Progress>,
    /// `progress` を見ていて分かったこと。
    answering: Answering,
    /// もう答えたなら、その答え。返ってきたものは捨てる。
    answered: Option<Arc<Error>>,
}

pub(crate) struct Lane<W> {
    line: Line,
    kind: JobKind,
    /// 進める先。なければ、依頼の中で続けて行う。
    start: Option<Start<W>>,
    asked: VecDeque<Asked<W>>,
    going: Option<Going>,
    /// スレッドが返る前に答えた頼み。始めた側に、まだ伝えていないもの。
    ended: Vec<(JobId, Arc<Error>)>,
}

impl<W> Lane<W> {
    pub(crate) const fn new(line: Line, kind: JobKind) -> Self {
        Self {
            line,
            kind,
            start: None,
            asked: VecDeque::new(),
            going: None,
            ended: Vec::new(),
        }
    }

    pub(crate) fn start_with(
        &mut self,
        start: impl FnMut(W) -> Result<(), String> + Send + 'static,
    ) {
        self.start = Some(Box::new(start));
    }

    pub(crate) const fn has_thread(&self) -> bool {
        self.start.is_some()
    }

    /// スレッドが、答えないディスクを待っているか。返るまで、変わらない。
    pub(crate) fn is_stuck(&self) -> bool {
        (self.going.as_ref()).is_some_and(|going| going.answering.has_given_up())
    }

    /// スレッドが、何かを進めているか (もう答えた頼みの、片付けも)。
    pub(crate) const fn is_busy(&self) -> bool {
        self.going.is_some()
    }

    /// 答えを待っている頼みの数。
    pub(crate) fn len(&self) -> usize {
        self.asked.len()
    }

    /// 答えを待っている頼みのうち、いちばん新しいもの。
    pub(crate) fn newest(&self) -> Option<Job> {
        self.asked.back().map(|asked| self.job(asked))
    }

    /// 答えを待っている頼み `id`。
    pub(crate) fn find(&self, id: JobId) -> Option<Job> {
        let asked = self.asked.iter().find(|asked| asked.id == id)?;
        Some(self.job(asked))
    }

    fn job(&self, asked: &Asked<W>) -> Job {
        shown(asked.id, self.kind, JobState::Running, &asked.progress)
    }

    /// 頼みを、列のうしろに足す。
    ///
    /// # Errors
    ///
    /// すぐに渡せるはずなのに、スレッドがもうなければ [`Error::NoWorker`]。足さなかったことになる。
    pub(crate) fn push(&mut self, asked: Asked<W>) -> Result<(), Error> {
        self.asked.push_back(asked);
        let handed = self.hand_over();
        if handed.is_err() {
            self.asked.pop_back();
        }
        handed
    }

    /// スレッドが空いていれば、いちばん古い頼みを渡す。
    fn hand_over(&mut self) -> Result<(), Error> {
        let (None, Some(start)) = (&self.going, &mut self.start) else {
            return Ok(());
        };
        let Some(asked) = self.asked.front_mut() else {
            return Ok(());
        };
        let Some(work) = asked.held.take() else {
            return Ok(());
        };
        start(work).map_err(Error::NoWorker)?;
        self.going = Some(Going {
            id: asked.id,
            progress: Arc::clone(&asked.progress),
            answering: Answering::default(),
            answered: None,
        });
        Ok(())
    }

    /// 答えを待っているすべての頼みに、スレッドを待たずに `error` と答える。進めているものは、やめさせる。
    pub(crate) fn end_all(&mut self, jobs: &mut Jobs, error: Error) {
        let error = Arc::new(error);
        for asked in std::mem::take(&mut self.asked) {
            self.answer(jobs, asked, &error);
        }
    }

    fn answer(&mut self, jobs: &mut Jobs, asked: Asked<W>, error: &Arc<Error>) {
        asked.progress.cancel();
        if let Some(going) = self.going.as_mut().filter(|going| going.id == asked.id) {
            going.answered = Some(Arc::clone(error));
        }
        jobs.remember(
            self.line,
            (asked.id, self.kind, asked.progress),
            Err(Arc::clone(error)),
        );
        self.ended.push((asked.id, Arc::clone(error)));
    }

    /// `job` が、答えを待っている頼みなら、頼まれたとおりにやめる。返すのは、やめたか。
    ///
    /// # Errors
    ///
    /// 確定する瞬間を過ぎていれば [`Error::TooLateToCancel`]。その頼みは、続きを待つ。
    pub(crate) fn cancel(&mut self, jobs: &mut Jobs, job: Option<JobId>) -> Result<bool, Error> {
        let at = self.asked.iter().position(|asked| Some(asked.id) == job);
        let Some((at, asked)) = at.and_then(|at| Some((at, self.asked.get(at)?))) else {
            return Ok(false);
        };
        if !asked.progress.cancel() {
            return Err(Error::TooLateToCancel { job: asked.id });
        }
        if let Some(asked) = self.asked.remove(at) {
            let why = Stopped::Asked;
            self.answer(jobs, asked, &Arc::new(Error::Cancelled { why }));
        }
        Ok(true)
    }

    /// スレッドが `id` を終えて返った。次があれば、渡す。返すのは、答えを待っていた頼み。
    ///
    /// # Errors
    ///
    /// もう答えてあったなら、その答え。
    pub(crate) fn returned(&mut self, jobs: &mut Jobs, id: JobId) -> Result<Asked<W>, Error> {
        let going = self.going.take_if(|going| going.id == id);
        let going = going.ok_or(Error::NoSuchJob)?;
        let asked = match &going.answered {
            Some(_) => None,
            None => self.asked.pop_front(),
        };
        if let Err(error) = self.hand_over() {
            self.end_all(jobs, error);
        }
        match (asked, going.answered) {
            (_, Some(error)) => Err(Error::Job(error)),
            (Some(asked), None) => Ok(asked),
            (None, None) => Err(Error::NoSuchJob),
        }
    }

    /// 時刻 `now` に見回る。スレッドが止まっていれば、待っている頼みは、どれも `stuck` で終わる。返すのは、前に呼んでから、
    /// スレッドが返る前に答えた頼みと、その答え。
    pub(crate) fn tend(
        &mut self,
        jobs: &mut Jobs,
        now: Duration,
        stuck: Error,
    ) -> Vec<(JobId, Error)> {
        if let Some(going) = &mut self.going {
            going.answering.look(now, going.progress.answers());
        }
        if self.is_stuck() {
            self.end_all(jobs, stuck);
        }
        self.told()
    }

    /// 前に呼んでから、スレッドが返る前に答えた頼みと、その答え。
    pub(crate) fn told(&mut self) -> Vec<(JobId, Error)> {
        let ended = std::mem::take(&mut self.ended).into_iter();
        ended.map(|(id, error)| (id, Error::Job(error))).collect()
    }
}
