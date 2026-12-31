//! 開く・取り戻すファイルを、アプリの錠を取る前に読む。
//!
//! 答えないドライブでは、読むだけでも返らない。だから、錠の中では「何を読むか」と、そのときの文書だけを書き留め ([`App::ahead`])、
//! 錠を放してから読み ([`Ahead::read`])、読めたものを依頼に添える ([`crate::Order::with`])。文書を替えるところは、もうディスクに
//! 触らない: 新しい文書の音のフォルダも、ここで開いて押さえておく。
//!
//! 読んでいるあいだに、いまの文書が編集されたか、保存されたか、別のものに替わっていたら、断る ([`Error::Overtaken`]): 替えると、その編集が失われる。
//! 続けて 2 つ開いたときに、先のものがあとから読めても、同じ。鳴らす・止める・見るのは、編集ではない。

use std::path::PathBuf;

use aoto_core::{Revision, Session};
use aoto_file::recovery::Recovered;
use aoto_file::{FileError, Identity};
use aoto_ipc::{DocumentId, Request};

use crate::jobs::{AssetsOf, Disk};
use crate::keeping::Keeping;
use crate::{App, Error};

/// 依頼を実行する前に読むもの。
#[must_use = "読まなければ、依頼が錠の中で読む"]
pub struct Ahead {
    files: Disk,
    seen: Seen,
    what: What,
}

enum What {
    Open(PathBuf),
    /// 記録のファイル。
    Recover(PathBuf),
}

/// 読みはじめたときの文書。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    document: DocumentId,
    revision: Revision,
    /// どのファイルの、どの中身か。いま開いているファイルを開き直すあいだに保存したら、読めたものは古い。
    file: (Option<PathBuf>, Option<Identity>),
}

/// 読めたもの。
pub struct Fetched {
    seen: Seen,
    pub(crate) found: Found,
    /// 読んだプロジェクトの、音のフォルダ。
    pub(crate) folder: Option<Keeping>,
}

pub(crate) enum Found {
    Project(Result<Box<(Session, Identity)>, FileError>),
    Journal(Result<Box<Journal>, FileError>),
}

/// 前の起動が残した作業と、いまのファイル。
pub(crate) struct Journal {
    pub(crate) recovered: Recovered,
    /// 記録の相手のファイルに、いまある中身。相手がないか、ファイルがなければ `None`。
    pub(crate) now: Option<Identity>,
}

impl Ahead {
    /// 読む。長くかかることがあるので、アプリの錠の外で。
    #[must_use]
    pub fn read(self) -> Fetched {
        let Self { files, seen, what } = self;
        let (found, project) = match what {
            What::Open(path) => {
                let read = aoto_file::load_identified(&*files, &path).map(Box::new);
                let project = read.is_ok().then_some(path);
                (Found::Project(read), project)
            }
            What::Recover(journal) => {
                let read = Journal::read(&files, &journal).map(Box::new);
                let project = read.as_ref().ok();
                let project = project.and_then(|own| own.recovered.origin.path.clone());
                (Found::Journal(read), project)
            }
        };
        let folder = project.map(|path| {
            let folder = Keeping::new(AssetsOf::Project(path));
            folder.shared().look(&*files);
            folder
        });
        Fetched {
            seen,
            found,
            folder,
        }
    }
}

impl Journal {
    fn read(files: &Disk, journal: &std::path::Path) -> Result<Self, FileError> {
        let recovered = aoto_file::recovery::read(journal).map_err(FileError::from)?;
        let now = match &recovered.origin.path {
            Some(path) => aoto_file::identity_on(&**files, path)?,
            None => None,
        };
        Ok(Self { recovered, now })
    }
}

impl App {
    /// 依頼 `request` を実行する前に、錠の外で読んでおくもの。なければ `None`: 読まない依頼か、読むまでもなく断る依頼。
    ///
    /// 断ると見て `None` を返したあと、錠を取るまでに事情が変わって (いまの文書が、前提の版になった、など) 通ることになれば、実行する側が、
    /// 錠の中で読む。まれで、答えるドライブなら害はない。
    #[must_use]
    pub fn ahead(&self, request: &Request) -> Option<Ahead> {
        let (what, expected) = match request {
            Request::Open { path, expected } => (What::Open(path.clone()), expected),
            Request::Recover {
                journal, expected, ..
            } => {
                let recovery = self.recovery.as_ref().ok()?;
                let file = recovery.pending(*journal)?;
                (What::Recover(file.to_owned()), expected)
            }
            _ => return None,
        };
        self.document.expect(*expected).ok()?;
        Some(Ahead {
            files: self.files.clone(),
            seen: self.seen(),
            what,
        })
    }

    fn seen(&self) -> Seen {
        Seen {
            document: self.document.id(),
            revision: self.document.session().revision(),
            file: self.document.file(),
        }
    }

    /// 読んでいるあいだに、文書が編集も保存も取り替えもされていないか。
    pub(crate) fn not_overtaken(&self, fetched: &Fetched) -> Result<(), Error> {
        if fetched.seen == self.seen() {
            Ok(())
        } else {
            Err(Error::Overtaken)
        }
    }

    /// 錠の外で開いておいたフォルダを、いまの文書のものとして持つ。文書が替わらなかったなら、錠を放してから閉じる。
    pub(crate) fn adopt(&mut self, folder: Option<Keeping>, replaced: bool) {
        let Some(folder) = folder else { return };
        let spare = if replaced && *folder.of() == self.assets_of() {
            self.keeping.replace(folder)
        } else {
            Some(folder)
        };
        self.parting.extend(spare.map(Keeping::part));
    }
}
