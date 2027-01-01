//! 前回のプロジェクトを覚え、起動のときに開き直す。
//!
//! 覚えるのは、開いている文書のファイル 1 つか、「まだファイルがない」こと。置き場所は、設定ファイルの隣の `last-project.json`
//! (`AOTO_LAST_PROJECT` で別のファイルを指せる)。設定ファイルには入れない: 知らない項目のある設定を、前の aoto は読まない。
//!
//! ```json
//! {"format":"aoto-last-project","version":1,"project":{"file":"/Music/night drive.aoto"},"opening":true}
//! ```
//!
//! - **書くのは、文書が替わったとき** (新規・開く・別名で保存・取り戻す)。だれが、どこから替えても同じ ([`AppState::remember`])。
//!   開き直せなかったときは、文書が替わっていないので、「ファイルがない」とは書かず、前のものを覚えたままでいる。
//! - **開くのは、ふつうの [`Request::Open`]**。窓が出るのを待たせないように、背景で 1 度だけ頼む ([`AppState::reopen`])。ファイルは、
//!   文書の錠を取る前に読む (`aoto_app::Ahead`)。起動のときの文書と revision を前提にするので、先にだれかが編集していたら
//!   (読んでいるあいだでも)、断られて、その編集が残る。再生も録音も始めず、Undo の段にもならない。
//! - **開く前に `opening` をディスクまで届け、済んだら (断られても) 外す。** 起動のときに付いていたら、開いている途中で終わっている:
//!   また落ちるといけないので、開かずに、そう言う。だれかがそのファイルを開き直せば、外れる。
//!   ふつうに終えるときも、外す ([`AppState::leave_reopening`]): ディスクの答えを待つあいだに終えたのは、落ちたのではない。
//! - 開き直せなければ、空のプロジェクトのままで、ファイルの名前と理由を表示に添える ([`aoto_ipc::View::not_reopened`])。
//!
//! アプリを 2 つ動かすと、あとに書いたほうが残る。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aoto_core::{Revision, Session};
use aoto_ipc::{DocumentId, Expected, FailureKind, NotReopened, Numbered, Request, WhyNotReopened};
use serde::{Deserialize, Serialize};

use crate::answers::handle;
use crate::state::AppState;
use crate::{jobs, private_file, report};

const FORMAT: &str = "aoto-last-project";
const VERSION: u32 = 1;

/// 覚えるもの。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Project {
    /// まだファイルのないプロジェクト。
    Untitled,
    File(PathBuf),
}

/// ファイルの中身。
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    format: String,
    version: u32,
    project: Project,
    /// いま開き直しているところか。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    opening: bool,
}

/// 起動のときに、することになっていること。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// はじめての起動 (何も覚えていない): デモ。
    First,
    /// 空のプロジェクト。
    Untitled,
    /// 空のプロジェクトで始めて、`path` を開き直す。`interrupted` なら、前に開いている途中で終わっている: 開かない。
    Reopen { path: PathBuf, interrupted: bool },
}

impl Start {
    /// 起動してすぐの文書。
    pub fn session(&self) -> Session {
        match self {
            Self::First => Session::demo(),
            Self::Untitled | Self::Reopen { .. } => Session::default(),
        }
    }
}

/// 覚えておく場所。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Memory {
    /// `None` なら、どこにも残さない (設定フォルダが分からないとき)。
    path: Option<PathBuf>,
}

impl Memory {
    #[must_use]
    pub const fn at(path: Option<PathBuf>) -> Self {
        Self { path }
    }

    /// 読む。読めないものは、覚えていないのと同じ。ただし、はじめての起動ではないので、空のプロジェクトで始める。
    pub fn load(&self) -> Start {
        let Some(path) = &self.path else {
            return Start::First;
        };
        let text = match fs::read(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Start::First,
            Err(error) => return unread(path, &error),
        };
        match serde_json::from_slice::<Stored>(&text) {
            Ok(stored) if stored.format == FORMAT && stored.version == VERSION => {
                match stored.project {
                    Project::Untitled => Start::Untitled,
                    Project::File(path) => Start::Reopen {
                        path,
                        interrupted: stored.opening,
                    },
                }
            }
            Ok(_) => unread(
                path,
                &"its format or version is not the one this aoto reads",
            ),
            Err(error) => unread(path, &error),
        }
    }

    fn save(&self, project: Project, opening: bool) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut text = serde_json::to_vec(&Stored {
            format: FORMAT.to_owned(),
            version: VERSION,
            project,
            opening,
        })?;
        text.push(b'\n');
        private_file::replace(path, &text)
    }

    /// 覚える。書けなくても、いまの仕事には関わらない: 標準エラーに書くだけ。
    fn keep(&self, project: Project) {
        if let Err(error) = self.save(project, false) {
            report(format_args!("could not remember the project: {error}"));
        }
    }
}

fn unread(path: &Path, why: &dyn std::fmt::Display) -> Start {
    report(format_args!(
        "could not read which project was open last ({}): {why}",
        path.display()
    ));
    Start::Untitled
}

/// 文書が替わったかを見るとき、文書の錠を待つ、いちばん長い時間。取れなければ、次に見る。
const LOOK_LIMIT: Duration = Duration::from_millis(100);

/// 最後に覚えたのが、どの文書の、どのファイルか。
type Known = (DocumentId, Option<PathBuf>);

/// 覚えたもの。
#[derive(Default)]
struct Noted {
    known: Option<Known>,
    /// いまディスクに付いている、この起動が付けた印の、ファイル。
    opening: Option<PathBuf>,
    /// アプリが終わるところ。もう印を付けない。
    leaving: bool,
}

/// 前回のプロジェクトを覚えるところ。[`AppState`] に 1 つ。
#[derive(Default)]
pub struct Desk {
    memory: Memory,
    /// 書いているあいだ持つので、書く順番も決まる。取る順番は、`app` より先。持ったまま `app` を長くは待たない:
    /// 答えないディスクを `app` が待っていても、終わるときに印を外せる。
    noted: Mutex<Noted>,
}

impl Desk {
    fn noted(&self) -> MutexGuard<'_, Noted> {
        self.noted.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 背景で 1 度だけする、開き直し。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reopening {
    path: PathBuf,
    interrupted: bool,
    /// 起動のときの文書。
    document: DocumentId,
    revision: Revision,
}

impl AppState {
    /// `memory` に覚えていくようにする。`start` に従って始めた文書を渡す。返すのは、このあと背景ですること (なければ `None`)。
    pub fn with_memory(self, memory: Memory, start: Start) -> (Self, Option<Reopening>) {
        let (known, revision) = {
            let app = self.app();
            let document = app.document();
            (
                (document.id(), document.path().map(Path::to_owned)),
                document.session().revision(),
            )
        };
        let reopening = match start {
            Start::First | Start::Untitled => None,
            Start::Reopen { path, interrupted } => Some(Reopening {
                path,
                interrupted,
                document: known.0,
                revision,
            }),
        };
        let last = Desk {
            memory,
            noted: Mutex::new(Noted {
                known: Some(known),
                ..Noted::default()
            }),
        };
        (Self { last, ..self }, reopening)
    }

    /// 文書が替わっていたら (新規・開く・別名で保存・取り戻す)、覚える。書くあいだ、`app` の錠は持たない。
    pub fn remember(&self) {
        let mut noted = self.last.noted();
        let Some(now) = self.app_within(LOOK_LIMIT).map(|app| {
            let document = app.document();
            (document.id(), document.path().map(Path::to_owned))
        }) else {
            return;
        };
        if noted.known.as_ref().is_none_or(|known| *known == now) {
            return;
        }
        let project = now.1.clone().map_or(Project::Untitled, Project::File);
        noted.known = Some(now);
        noted.opening = None;
        self.last.memory.keep(project);
    }

    /// アプリが、ふつうに終わる。まだ開き直しているところなら、印だけを外す (次の起動で、また開く)。文書の錠は要らない。
    pub fn leave_reopening(&self) {
        let mut noted = self.last.noted();
        noted.leaving = true;
        if let Some(path) = noted.opening.take() {
            self.last.memory.keep(Project::File(path));
        }
    }

    /// 前回のプロジェクトを開き直す。返すのは、画面に知らせる表示と、その依頼 (開き直せなかったことだけを添えたなら、読むだけの依頼)。
    /// そのあいだに文書が替わっていたら、何も言わない。
    pub fn reopen(&self, reopening: Reopening) -> Option<(Numbered, Request)> {
        let Reopening {
            path,
            interrupted,
            document,
            revision,
        } = reopening;
        let why = if interrupted {
            // 印は、外さない: このファイルを開くと決めるのは、使う人。
            WhyNotReopened::Interrupted
        } else if let Err(error) = self.mark(document, &path)? {
            WhyNotReopened::Unmarked {
                detail: error.to_string(),
            }
        } else {
            let open = Request::Open {
                path: path.clone(),
                expected: Expected {
                    document: Some(document),
                    revision: Some(revision),
                },
            };
            let opened = open_apart(self, &path, &open);
            self.settle();
            match opened {
                Ok(view) => return Some((view, open)),
                Err(why) => why,
            }
        };
        let note = NotReopened {
            path: path.to_string_lossy().into_owned(),
            why,
        };
        let mut app = self.app();
        let view = app.could_not_reopen(document, note)?;
        let numbered = app.number(vec![(view, Request::Show)]).pop();
        drop(app);
        numbered.map(|(view, request)| (self.seeing.finish(view), request))
    }

    /// これから開く、と書き留める。文書がもう替わっていると覚えたか、アプリが終わるところなら `None`: 覚えたものを、上書きしない。
    /// 替わったばかりで、まだ覚えていなければ、このあと覚えるときに、印ごと消える。
    fn mark(&self, document: DocumentId, path: &Path) -> Option<io::Result<()>> {
        let mut noted = self.last.noted();
        if noted.leaving || noted.known.as_ref().is_none_or(|known| known.0 != document) {
            return None;
        }
        let saved = self.last.memory.save(Project::File(path.to_owned()), true);
        // 書けなかったと言われても、付いているかもしれない (置き換えたあとの失敗)。
        noted.opening = Some(path.to_owned());
        Some(saved)
    }

    /// 開き直しが済んだ。文書が替わっていれば、替わったものを覚える。起動のときのままなら (断られた)、印だけを外す。
    fn settle(&self) {
        self.remember();
        if let Some(path) = self.last.noted().opening.take() {
            self.last.memory.keep(Project::File(path));
        }
    }
}

/// ディスクが答えるのを、錠なしで確かめてから、開く。
fn open_apart(state: &AppState, path: &Path, open: &Request) -> Result<Numbered, WhyNotReopened> {
    let unreadable = |detail: String| WhyNotReopened::Unreadable { detail };
    match fs::File::open(path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(WhyNotReopened::Missing);
        }
        Err(error) => return Err(unreadable(error.to_string())),
    }
    handle(state, open, jobs::From::Cli).map_err(|error| {
        let refusal = aoto_app::refusal(&error);
        let overtaken = matches!(error, aoto_app::Error::Overtaken);
        if overtaken || refusal.kind == FailureKind::Stale {
            WhyNotReopened::Edited
        } else {
            unreadable(refusal.message)
        }
    })
}
