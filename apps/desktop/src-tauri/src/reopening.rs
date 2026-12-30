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
//! - **開くのは、ふつうの [`Request::Open`]**。窓が出るのを待たせないように、背景で 1 度だけ頼む ([`AppState::reopen`])。答えない
//!   ディスクを、文書の錠を持ったまま待たないように、先に錠なしで確かめる。起動のときの文書と revision を前提にするので、
//!   先にだれかが編集していたら、断られて、その編集が残る。再生も録音も始めず、Undo の段にもならない。
//! - **開く前に `opening` をディスクまで届け、済んだら (断られても) 外す。** 起動のときに付いていたら、開いている途中で終わっている:
//!   また落ちるといけないので、開かずに、そう言う。だれかがそのファイルを開き直せば、外れる。
//! - 開き直せなければ、空のプロジェクトのままで、ファイルの名前と理由を表示に添える ([`aoto_ipc::View::not_reopened`])。
//!
//! アプリを 2 つ動かすと、あとに書いたほうが残る。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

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

/// 最後に覚えたのが、どの文書の、どのファイルか。
type Known = (DocumentId, Option<PathBuf>);

/// 前回のプロジェクトを覚えるところ。[`AppState`] に 1 つ。
#[derive(Default)]
pub struct Desk {
    memory: Memory,
    /// 書いているあいだ持つので、書く順番も決まる。取る順番は、`app` より先。
    known: Mutex<Option<Known>>,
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
            known: Mutex::new(Some(known)),
        };
        (Self { last, ..self }, reopening)
    }

    /// 文書が替わっていたら (新規・開く・別名で保存・取り戻す)、覚える。書くあいだ、`app` の錠は持たない。
    pub fn remember(&self) {
        let mut known = self
            .last
            .known
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = {
            let app = self.app();
            let document = app.document();
            (document.id(), document.path().map(Path::to_owned))
        };
        if known.as_ref().is_none_or(|known| *known == now) {
            return;
        }
        let project = now.1.clone().map_or(Project::Untitled, Project::File);
        *known = Some(now);
        self.last.memory.keep(project);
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
            self.settle(document, &path);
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
        numbered.map(|(view, request)| (view.as_news(), request))
    }

    /// これから開く、と書き留める。文書が、もう起動のときのものでなければ `None`: 覚えたものを、上書きしない。
    fn mark(&self, document: DocumentId, path: &Path) -> Option<io::Result<()>> {
        // 持っているあいだは、替わった文書を覚えるほうが待つ: 印のあとに書かれて、印は消える。
        let _known = self
            .last
            .known
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let current = self.app().document().id();
        (current == document).then(|| self.last.memory.save(Project::File(path.to_owned()), true))
    }

    /// 開き直しが済んだ。文書が替わっていれば、替わったものを覚える。起動のときのままなら (断られた)、印だけを外す。
    fn settle(&self, document: DocumentId, path: &Path) {
        self.remember();
        let known = self
            .last
            .known
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if known
            .as_ref()
            .is_some_and(|known| known.0 == document && known.1.is_none())
        {
            self.last.memory.keep(Project::File(path.to_owned()));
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
        if refusal.kind == FailureKind::Stale {
            WhyNotReopened::Edited
        } else {
            unreadable(refusal.message)
        }
    })
}
