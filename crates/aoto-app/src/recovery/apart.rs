//! 記録の頭 (文書のまるごと) を、アプリの錠の外で書く。
//!
//! 大きい文書では、書いてディスクに届くまで 0.1 秒かかる。錠を持ったまま書くと、パッドも読むだけの依頼も、そのあいだ待つ。
//!
//! 1. 錠の中: 文書を写し、[`Writing`] にして [`Journalist`] に渡す。
//! 2. 錠の外: 書いて、ディスクに届かせる ([`Writing::run`])。まだ記録の名前は付けない。そのあいだに通った編集は、[`Attempt`] が
//!    取っておく。前の記録があれば、そこにも足す。
//! 3. 錠の中: 取っておいた編集を足し、届かせてから、記録の名前を付ける (`App::journalled`)。
//!
//! 決まりは 1 つ: **どの瞬間に落ちても、記録の名前のファイルだけから、答えた編集がすべて戻る。** 前の記録がないときは、3 が済むまで、
//! 編集に答えない ([`crate::Withheld`])。答えないのは錠の外なので、ほかの依頼は進む。
//!
//! 待つ者は、必ず放される: 書けた・書けなかった・要らなくなった (保存した) のほか、書く側が落ちたときも ([`Ticket`])。

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

use aoto_core::Session;
use aoto_file::recovery::{Journal, Origin, Ready, Unplaced};
use aoto_ipc::Protection;

use super::Problem;
use crate::jobs::Disk;

/// 書く側が、書き終えたと言わずに消えた理由。
const LOST: &str = "the part of aoto that writes the recovery journal stopped before it was done";

/// 記録の頭を書く先。アプリ本体が、スレッドを 1 つ持ってつなぐ ([`crate::App::with_journalist`])。
///
/// 受け取ったものを [`Writing::run`] し、返ったものを、同じ `App` の [`crate::App::journalled`] に渡す。
/// [`Journalist::start`] は、錠の中から呼ばれるので、待たず、`App` に戻らない。
pub trait Journalist: Send {
    /// 渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。そのときは、錠の中で書く。
    fn start(&mut self, writing: Writing) -> Result<(), String>;
}

/// 進める側 (もう片方の口) に渡すだけ ([`crate::Worker`] と同じ)。
impl Journalist for Sender<Writing> {
    fn start(&mut self, writing: Writing) -> Result<(), String> {
        self.send(writing).map_err(|error| error.to_string())
    }
}

/// 編集の答えを止めておく門。1 度だけ開き、開いたら閉じない。中身は、開いたときの守りの状態。
///
/// 誰かが握っているあいだ、ほかの者が待つもの (錠) ではない: 開けるのも、開いているか見るのも、待たない。待つのは、答えを
/// 取り出す側だけ ([`crate::Withheld::wait`]。アプリ本体が、アプリの錠を放してから呼ぶ)。
#[derive(Debug, Default)]
pub(crate) struct Gate(OnceLock<Protection>);

impl Gate {
    /// 開く。もう開いていれば、何もしない。
    pub(super) fn open(&self, protection: Protection) {
        let _ = self.0.set(protection);
    }

    pub(super) fn opened(&self) -> Option<&Protection> {
        self.0.get()
    }

    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.opened().is_some()
    }

    /// 開くまで待つ。アプリの錠を持ったまま呼ばない (開けるのに、錠が要る)。
    #[expect(
        clippy::disallowed_methods,
        reason = "待つのは、アプリの錠を放した呼び手だけ (`Withheld::wait`)"
    )]
    pub(crate) fn wait(&self) -> Protection {
        self.0.wait().clone()
    }
}

/// 書く側が持つ、門の札。渡し終えずに消えたら (スレッドが落ちた、渡されなかった)、門を開ける。
#[derive(Debug)]
pub(super) struct Ticket(Arc<Gate>);

impl Drop for Ticket {
    fn drop(&mut self) {
        self.0.open(Protection::Degraded {
            reason: LOST.to_owned(),
        });
    }
}

/// 錠の外で書く、記録の頭。
#[must_use = "run して、返ったものを App::journalled に渡すまで、編集の答えが待つ"]
pub struct Writing {
    id: u64,
    ticket: Ticket,
    files: Disk,
    path: PathBuf,
    origin: Origin,
    session: Box<Session>,
}

impl Writing {
    /// 書いて、ディスクに届かせる。アプリの錠を持たずに呼ぶ。
    pub fn run(self) -> Written {
        let Self {
            id,
            ticket,
            files,
            path,
            origin,
            session,
        } = self;
        // もう要らなくなっていれば (保存した、など)、書かない。
        let outcome = ticket.0.opened().is_none().then(|| {
            Journal::draft(&*files, &path, &origin, &session).map_err(|error| error.to_string())
        });
        Written {
            id,
            ticket,
            files,
            outcome,
        }
    }
}

/// 書き終えた (書けなかった)、記録の頭。
#[must_use = "App::journalled に渡すまで、編集の答えが待つ"]
pub struct Written {
    id: u64,
    /// 結果が門に伝わるまで、持っている。
    ticket: Ticket,
    files: Disk,
    outcome: Option<Result<Unplaced, Problem>>,
}

impl Written {
    /// `attempt` のものなら、書いた結果。そうでなければ (もう要らない)、書いたものを消す。札は、門を開けるまで捨てない。
    pub(super) fn of(
        self,
        attempt: Option<&Attempt>,
    ) -> (Option<Result<Unplaced, Problem>>, Ticket) {
        let wanted = attempt.is_some_and(|attempt| attempt.id == self.id);
        let outcome = match self.outcome {
            outcome if wanted => outcome,
            Some(Ok(unplaced)) => {
                unplaced.discard(&*self.files);
                None
            }
            _ => None,
        };
        (outcome, self.ticket)
    }
}

/// 進んでいる書き始め。
#[derive(Debug)]
pub(super) struct Attempt {
    id: u64,
    pub(super) gate: Arc<Gate>,
    /// 文書を写したあとに通った編集。
    pub(super) kept: Vec<Ready>,
    bytes: u64,
}

impl Attempt {
    /// `id` 番めの書き始めと、書く側に渡すもの。
    pub(super) fn new(
        id: u64,
        files: Disk,
        (path, origin): (PathBuf, &Origin),
        session: &Session,
    ) -> (Self, Writing) {
        let gate = Arc::<Gate>::default();
        let writing = Writing {
            id,
            ticket: Ticket(Arc::clone(&gate)),
            files,
            path,
            origin: origin.clone(),
            session: Box::new(session.clone()),
        };
        let attempt = Self {
            id,
            gate,
            kept: Vec::new(),
            bytes: 0,
        };
        (attempt, writing)
    }

    /// 通った編集を取っておく。返すのは、取っておいたものの大きさ。
    pub(super) fn keep(&mut self, lines: Vec<Ready>) -> u64 {
        let more: u64 = lines.iter().map(Ready::bytes).sum();
        self.bytes = self.bytes.saturating_add(more);
        self.kept.extend(lines);
        self.bytes
    }

    /// 書く側が、書き終えたと言わずに消えていれば、その理由。
    pub(super) fn lost(&self) -> Option<Problem> {
        match self.gate.opened()? {
            Protection::Degraded { reason } | Protection::Off { reason } => Some(reason.clone()),
            Protection::Protected => Some(LOST.to_owned()),
        }
    }
}
