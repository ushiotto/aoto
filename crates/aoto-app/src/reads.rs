//! 音 1 つを読む仕事: 見つけた音の波形の絵 ([`Request::SoundOutline`]) とテンポ ([`Request::SoundTempo`])、少しずつ読むクリップのテンポ
//! ([`Request::ClipTempo`])。
//!
//! 一覧の中を動いているあいだに頼まれるので、答えが要るのは、いつも最後の 1 つ。だから、ほかの仕事 ([`crate::jobs`]、
//! [`crate::sounds`]) と並んで進む専用の列で、**新しい頼みが、前の頼みに代わる**。
//! 代わられた頼みには、すぐ [`Error::ReadReplaced`] と答える。スレッドは、いま読んでいるものをやめて返ってから、最後の頼みを読む。
//!
//! # 答えないディスク
//!
//! 列の決まりは [`crate::lane`]。答えないと分かれば、[`Error::NotAnswering`] と答え、そのスレッドが返るまで、次の頼みも同じ理由で
//! すぐに断る。
//!
//! 名指しで「やめる」と言われたときだけは、控えを書く瞬間を過ぎていたら断る ([`Error::TooLateToCancel`]): やめたと言ったあとに、
//! 書いたものが現れないように。代わる・終えるは、何も書かないとは言わないので、いつでもすぐに答える。
//!
//! # 文書とは関わらない
//!
//! [`Read`] も [`ReadDone`] も、文書も、確定すること ([`crate::jobs::Commit`]) も持たない (クリップのものが持つのは、頼まれたときの写し)。だから、読んでいるあいだに文書が替わっても
//! 答えは有効で、ここから文書を変える道はない。取り込みは、逆に [`crate::jobs::Running`] で、文書が替わればやめる。型が違うので、
//! 取り違えられない。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use aoto_file::assets::Task;
use aoto_file::sounds::SoundHome;
use aoto_file::{Heard, Progress};
use aoto_ipc::{ClipTempo, Job, JobId, JobKind, Request, SoundReport, SoundSeen, View};

use crate::app::looked;
use crate::jobs::{Disk, Line};
use crate::lane::Asked;
use crate::tempos::LongListening;
use crate::{sounds, App, AssetWork, Begun, Error};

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

/// 進める側 (もう片方の口) に渡すだけ ([`crate::Worker`] と同じ)。
impl Reader for Sender<Read> {
    fn start(&mut self, read: Read) -> Result<(), String> {
        self.send(read).map_err(|error| error.to_string())
    }
}

/// 音を読んで、何を答えるか。
#[derive(Debug, Clone, Copy)]
pub(crate) enum ReadFor {
    Outline,
    Tempo,
}

/// 読むもの。
enum Wanted {
    Found {
        home: Box<SoundHome>,
        path: PathBuf,
        seen: SoundSeen,
        wanted: ReadFor,
    },
    Clip(Box<LongListening>),
}

/// 読んで分かったこと。
enum Told {
    Found(Box<SoundReport>),
    Clip(Box<ClipTempo>),
}

impl From<Told> for AssetWork {
    fn from(told: Told) -> Self {
        match told {
            Told::Found(report) => looked(report),
            Told::Clip(tempo) => Self {
                clip_tempo: Some(tempo),
                ..Self::default()
            },
        }
    }
}

/// 始まった、音を読む仕事の、長い部分。
#[must_use = "run して、返ったものを App::execute に渡すまで、次の音は読まれない"]
pub struct Read {
    id: JobId,
    files: Disk,
    progress: Arc<Progress>,
    wanted: Wanted,
}

/// 終わった、音を読む仕事。
#[must_use = "App::execute に渡すまで、次の音は読まれない"]
pub struct ReadDone {
    id: JobId,
    outcome: Result<Told, Error>,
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
        let Self {
            id,
            files,
            progress,
            wanted,
        } = self;
        let read = || match wanted {
            Wanted::Found {
                home,
                path,
                seen,
                wanted,
            } => {
                let make = match wanted {
                    ReadFor::Outline => sounds::outline,
                    ReadFor::Tempo => sounds::tempo,
                };
                let task = Task {
                    files,
                    wait: KEEP_WAIT,
                    progress: &progress,
                };
                make(&home, &task, &path, seen).map(|report| Told::Found(Box::new(report)))
            }
            Wanted::Clip(long) => {
                let tempo = long.listen(&files, &progress);
                tempo.map(|tempo| Told::Clip(Box::new(tempo)))
            }
        };
        let outcome = catch_unwind(AssertUnwindSafe(read)).unwrap_or(Err(Error::JobBroke));
        ReadDone { id, outcome }
    }
}

impl App {
    /// 見つけた音を読む仕事を `reader` に任せる ([`Reader`])。任せる先のないアプリは、依頼の中で続けて読む。
    #[must_use]
    pub fn with_reader(mut self, mut reader: impl Reader + 'static) -> Self {
        self.reads.start_with(move |read| reader.start(read));
        self
    }

    /// 答えを待っている、音を読む仕事。
    #[must_use]
    pub fn read(&self) -> Option<Job> {
        self.reads.newest()
    }

    /// 見つけた音を読みはじめる。前の頼みがあれば、それに代わる。
    pub(crate) fn read_sound(
        &mut self,
        request: &Request,
        path: &Path,
        seen: &SoundSeen,
        wanted: ReadFor,
    ) -> Result<Begun, Error> {
        let home = self.sounds.clone().map_err(Error::NoSounds)?;
        let kind = match wanted {
            ReadFor::Outline => JobKind::Outline,
            ReadFor::Tempo => JobKind::Tempo,
        };
        let wanted = Wanted::Found {
            home: Box::new(home),
            path: path.to_owned(),
            seen: seen.clone(),
            wanted,
        };
        self.begin_read(request, kind, wanted)
    }

    /// 少しずつ読むクリップの、テンポを聞きはじめる。前の頼みがあれば、それに代わる。
    pub(crate) fn read_clip(
        &mut self,
        request: &Request,
        long: LongListening,
    ) -> Result<Begun, Error> {
        self.begin_read(request, JobKind::Tempo, Wanted::Clip(Box::new(long)))
    }

    fn begin_read(
        &mut self,
        request: &Request,
        kind: JobKind,
        wanted: Wanted,
    ) -> Result<Begun, Error> {
        if self.quitting {
            return Err(Error::Quitting);
        }
        if self.reads.is_stuck() {
            return Err(Error::NotAnswering);
        }
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let read = Read {
            id,
            files: Arc::new(Heard {
                files: Arc::clone(&self.files),
                progress: Arc::clone(&progress),
            }),
            progress: Arc::clone(&progress),
            wanted,
        };
        if !self.reads.has_thread() {
            self.jobs.named(id);
            return Ok(Begun::Done(Box::new(read.run().outcome?.into())));
        }
        self.reads.end_all(&mut self.jobs, Error::ReadReplaced);
        self.reads.push(Asked {
            id,
            kind,
            request: request.clone(),
            progress,
            held: Some(read),
        })?;
        self.jobs.named(id);
        Ok(Begun::Started(id))
    }

    /// 読み込みが 1 つ返った。
    pub(crate) fn read_done(&mut self, done: ReadDone) -> Result<View, Error> {
        let ReadDone { id, outcome } = done;
        let asked = self.reads.returned(&mut self.jobs, id)?;
        let name = (id, asked.kind, asked.progress);
        self.beside_done(
            Line::Reads,
            &asked.request,
            name,
            outcome.map(AssetWork::from),
        )
    }
}
