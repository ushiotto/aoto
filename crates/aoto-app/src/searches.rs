//! 音の索引を探す仕事 ([`aoto_ipc::Request::SoundSearch`]) と、フォルダの一覧 ([`aoto_ipc::Request::SoundFolders`])。
//!
//! 打つたびに頼まれるので、ほかの仕事を断らせてはいけないし、ほかの仕事のあいだも答えたい。読むのは aoto の設定と索引だけで、
//! 利用者のフォルダにも文書にも触らない。だから、専用の列 ([`crate::lane`]) で、頼まれた順に、並んで進む。
//!
//! 代わらせない: ページの続きも、別の人 (CLI) の頼みも、どれも答えが要る。いらなくなったものは、頼んだ人が名指しでやめる。
//! 並ぶのは [`WAITING`] 個までで、その先は、始めずに断る ([`Error::ManySearches`])。
//!
//! どの答えの [`View::job`] にも出ない: 進み具合を見るほど長くない。名指しで尋ねれば ([`aoto_ipc::Request::JobStatus`])、その答えに出る。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use aoto_file::sounds::SoundHome;
use aoto_file::Progress;
use aoto_ipc::{JobId, JobKind, Request, SoundReport, View};

use crate::app::looked;
use crate::jobs::Line;
use crate::lane::Asked;
use crate::sounds::Seek;
use crate::{App, Begun, Error};

/// 答えを待つ頼みを、いくつまで並べるか (探している途中のものも数える)。
pub const WAITING: usize = 16;

/// 音の索引を探す仕事を進める先。アプリ本体が、ほかの仕事とは別のスレッドを 1 つ持ってつなぐ ([`App::with_searcher`])。
///
/// 受け取った仕事を [`Search::run`] し、返ったものを、同じ `App` の [`App::execute`] に渡す。
/// [`Searcher::start`] は `execute` の中から呼ばれるので、待たず、`App` に戻らない。
pub trait Searcher: Send {
    /// 仕事を渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。仕事は始まらなかったことになる。
    fn start(&mut self, search: Search) -> Result<(), String>;
}

/// 進める側 (もう片方の口) に渡すだけ ([`crate::Worker`] と同じ)。
impl Searcher for Sender<Search> {
    fn start(&mut self, search: Search) -> Result<(), String> {
        self.send(search).map_err(|error| error.to_string())
    }
}

/// 始まった、音の索引を探す仕事の、長い部分。
#[must_use = "run して、返ったものを App::execute に渡すまで、次の頼みは始まらない"]
pub struct Search {
    id: JobId,
    progress: Arc<Progress>,
    home: SoundHome,
    seek: Seek,
}

/// 終わった、音の索引を探す仕事。
#[must_use = "App::execute に渡すまで、次の頼みは始まらない"]
pub struct Searched {
    id: JobId,
    outcome: Result<Box<SoundReport>, Error>,
}

impl Searched {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }
}

impl Search {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }

    /// 探す。`App` には触らない。中で panic しても、失敗した仕事として返る。
    pub fn run(self) -> Searched {
        let seek = || self.seek.run(&self.home, &self.progress);
        let outcome = catch_unwind(AssertUnwindSafe(seek)).unwrap_or(Err(Error::JobBroke));
        Searched {
            id: self.id,
            outcome: outcome.map(Box::new),
        }
    }
}

impl App {
    /// 音の索引を探す仕事を `searcher` に任せる ([`Searcher`])。任せる先のないアプリは、依頼の中で続けて探す。
    #[must_use]
    pub fn with_searcher(mut self, mut searcher: impl Searcher + 'static) -> Self {
        self.searches
            .start_with(move |search| searcher.start(search));
        self
    }

    /// 索引を探しはじめるか、列に並べる。
    pub(crate) fn search(&mut self, request: &Request, seek: Seek) -> Result<Begun, Error> {
        let home = self.sounds.clone().map_err(Error::NoSounds)?;
        if self.searches.is_stuck() {
            return Err(Error::IndexNotAnswering);
        }
        if self.searches.len() >= WAITING {
            return Err(Error::ManySearches);
        }
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let search = Search {
            id,
            progress: Arc::clone(&progress),
            home,
            seek,
        };
        if !self.searches.has_thread() {
            self.jobs.named(id);
            return Ok(Begun::Done(Box::new(looked(search.run().outcome?))));
        }
        self.searches.push(Asked {
            id,
            kind: JobKind::Sounds,
            request: request.clone(),
            progress,
            held: Some(search),
        })?;
        self.jobs.named(id);
        Ok(Begun::Started(id))
    }

    /// 探し終えたものが 1 つ返った。
    pub(crate) fn searched(&mut self, searched: Searched) -> Result<View, Error> {
        let Searched { id, outcome } = searched;
        let asked = self.searches.returned(&mut self.jobs, id)?;
        let name = (id, asked.kind, asked.progress);
        self.sounds_done(Line::Searches, &asked.request, name, outcome)
    }
}
