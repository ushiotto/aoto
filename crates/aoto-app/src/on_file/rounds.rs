//! 音声ファイルを写す編集を、プロジェクトファイルを長く排他せずに行う。
//!
//! 起動中のアプリの仕事 ([`crate::jobs`]) と同じ準備と確定を、同じ順で行う:
//!
//! 1. 排他せず: ファイルを読み、依頼の前提を確かめ、音声ファイルを写す ([`Work::run`])。ほかの aoto からは、前のプロジェクトと、
//!    押さえてある書きかけが見える。
//! 2. 排他して: ファイルが、読んだ版のままかを確かめる。違えば、何も変えずに 1 からやり直す。
//! 3. そのまま: 写したものに名前を付けてから、プロジェクトファイルを置き換える ([`aoto_file::edit_unchanged`])。
//!
//! [`ROUNDS`] 回とも先を越されたら、はじめから排他して行う (呼び手の [`aoto_file::edit_with`])。だから、先を越されたという理由で
//! 断ることはない: 並べて実行した編集は、1 つずつ順に、すべて当たる。
//!
//! **待ち合って止まらないために。** 準備は、音声ファイルのフォルダの排他 (`.import.lock`) を持ったまま、プロジェクトの排他を待つ。
//! はじめから排他する回は、逆の順に取る。だから、持ったまま待つのは [`ROUND_WAIT`] までで、過ぎたら両方とも手放してやり直し、
//! はじめから排他する回は、何も持たずに待つ。

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

use aoto_core::Session;
use aoto_file::sounds::Token;
use aoto_file::{Edited, Identity};
use aoto_ipc::{Request, View};

use crate::document::ProjectFile;
use crate::jobs::{Disk, Finished, Plan, Prepared, Work};
use crate::{App, Error, Worker};

/// 排他せずに準備してみる回数。
const ROUNDS: usize = 3;

/// 準備したものを持ったまま、プロジェクトの排他を待つ時間の上限。確定は短いので、ふつうは待たない。
const ROUND_WAIT: Duration = Duration::from_secs(1);

/// 仕事を、進めずに受け取る。
struct Taken(Sender<Work>);

impl Worker for Taken {
    fn start(&mut self, work: Work) -> Result<(), String> {
        self.0.send(work).map_err(|error| error.to_string())
    }
}

/// `request` を、準備と確定に分けて行う。`None` なら、していない: 仕事にならない編集か、続けて先を越された。
/// 呼び手が、はじめから排他して行う。
pub(super) fn prepared_apart(
    file: &ProjectFile,
    files: &Disk,
    request: &Request,
) -> Result<Option<View>, Error> {
    if !may_take_long(request) {
        return Ok(None);
    }
    let mut left = None;
    for _ in 0..ROUNDS {
        let (session, belief) = aoto_file::read_to_edit(file.path())?;
        let Some((mut app, work)) = begun(file, files, session, request)? else {
            return Ok(None);
        };
        let source = Source::of(&work.plan);
        let ready = Left::usable(left.take(), source.as_ref());
        let mut finished = Some(match ready {
            Some(ready) => work.with(ready),
            None => work.run(),
        });
        // 準備ができなかったなら、排他するまでもない。
        if let Some(Finished { outcome, .. }) = finished.take_if(|own| own.outcome.is_err()) {
            return outcome.map(|_| None);
        }
        let done = aoto_file::edit_unchanged(&**files, ROUND_WAIT, file.path(), belief, || {
            let view = app.conclude(finished.take().ok_or(Error::JobBroke)?)?;
            Ok::<_, Error>((app.document.into_session(), view))
        })?;
        match done {
            // 音声ファイルを見るのは、プロジェクトの排他を手放してから。
            Edited::Done(view) => return Ok(Some(view.as_news())),
            Edited::Changed => left = Left::of(source, finished),
            // 相手は、こちらの持つフォルダの排他を待っているのかもしれない。手放す。
            Edited::Busy => {}
        }
    }
    Ok(None)
}

/// 音声ファイルか、ライブラリか、MIDI ファイルを読む編集か。ほかは、プロジェクトファイルを読んで書くだけ。
const fn may_take_long(request: &Request) -> bool {
    matches!(
        request,
        Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::AssetLocate { .. }
            | Request::AssetCollect { .. }
            | Request::PresetLoad { .. }
            | Request::MidiImport { .. }
            | Request::Bounce { .. }
    )
}

/// 中身が `session` のアプリで `request` を始め、準備の前で止める。準備の要らない依頼だったなら `None`。
fn begun(
    file: &ProjectFile,
    files: &Disk,
    session: Session,
    request: &Request,
) -> Result<Option<(App, Work)>, Error> {
    let (sender, works) = channel();
    let mut app = file.app(files, session).with_worker(Taken(sender));
    let _ = app.execute(request)?;
    Ok(works.try_recv().ok().map(|work| (app, work)))
}

/// 先を越された回が、写し終えていたもの。フォルダの排他も持ったままなので、次の回まで、ほかの取り込みには越されない。
struct Left {
    source: Source,
    prepared: Prepared,
}

impl Left {
    fn of(source: Option<Source>, finished: Option<Finished>) -> Option<Self> {
        let prepared = finished?.outcome.ok()?;
        source.map(|source| Self { source, prepared })
    }

    /// 次の回が写すのも同じものなら、それ。違えば手放す (書きかけは消える)。
    fn usable(left: Option<Self>, wanted: Option<&Source>) -> Option<Prepared> {
        let left = left.filter(|left| wanted == Some(&left.source))?;
        Some(left.prepared)
    }
}

/// 準備が、どこの何を、どこへ写すか。同じなら、写したものも同じ。
///
/// 鳴らして書く (`Bounce`)・プリセットを読む・MIDI ファイルを読む準備には、ない: 新しいプロジェクトで結果が変わるか、写す量が少ない。
#[derive(Debug, PartialEq)]
enum Source {
    Files {
        to: PathBuf,
        files: Vec<Seen>,
        token: Option<Token>,
        hits: bool,
        /// 戻すときの、求める中身と、替えてよいか。
        wanted: Option<(Identity, bool)>,
    },
    Folder {
        from: PathBuf,
        to: PathBuf,
        contents: BTreeSet<Identity>,
    },
}

impl Source {
    fn of(plan: &Plan) -> Option<Self> {
        let files = |to: PathBuf, files: &[PathBuf]| {
            let files: Option<Vec<Seen>> = files.iter().map(|path| Seen::at(path)).collect();
            files.map(|files| (to, files))
        };
        Some(match plan {
            Plan::Import {
                folder,
                path,
                seen,
                hits,
            } => {
                let (to, files) = files(folder.path(), std::slice::from_ref(path))?;
                Self::Files {
                    to,
                    files,
                    token: seen.clone(),
                    hits: *hits,
                    wanted: None,
                }
            }
            Plan::Several {
                folder,
                files: paths,
            } => {
                let (to, files) = files(folder.path(), paths)?;
                Self::Files {
                    to,
                    files,
                    token: None,
                    hits: false,
                    wanted: None,
                }
            }
            Plan::Locate {
                folder,
                path,
                wanted,
                replace,
            } => {
                let (to, files) = files(folder.path(), std::slice::from_ref(path))?;
                Self::Files {
                    to,
                    files,
                    token: None,
                    hits: false,
                    wanted: Some((*wanted, *replace)),
                }
            }
            Plan::Bring { from, to, contents } => Self::Folder {
                from: from.path(),
                to: to.path(),
                contents: contents.clone(),
            },
            _ => return None,
        })
    }
}

/// 写すもとのファイルの、見た目。写しはじめる前に見る: そのあとで書き換えられていれば、次の回で見たものと違う。
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    path: PathBuf,
    volume: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Seen {
    fn at(path: &Path) -> Option<Self> {
        let found = std::fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_owned(),
            volume: found.dev(),
            inode: found.ino(),
            length: found.len(),
            modified: (found.mtime(), found.mtime_nsec()),
            changed: (found.ctime(), found.ctime_nsec()),
        })
    }
}
