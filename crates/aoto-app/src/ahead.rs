//! 開く・取り戻すファイルを、アプリの錠を取る前に読む。書き出す先と、別の場所への保存先も、錠を取る前に見る。
//!
//! 答えないドライブでは、読むだけでも返らない。だから、錠の中では「何を読むか」と、そのときの文書だけを書き留め ([`App::ahead`])、
//! 錠を放してから読み ([`Ahead::read`])、読めたものを依頼に添える ([`crate::Order::with`])。文書を替えるところは、もうディスクに
//! 触らない: 新しい文書の音のフォルダも、ここで開いて押さえておく。
//!
//! 読んでいるあいだに、いまの文書が編集されたか、保存されたか、別のものに替わっていたら、断る ([`Error::Overtaken`]): 替えると、その編集が失われる。
//! 続けて 2 つ開いたときに、先のものがあとから読めても、同じ。鳴らす・止める・見るのは、編集ではない。
//! 書く先を見ただけなら、断らない: 書くのは、錠を取ってからの文書。
//!
//! 書く先と、開くファイルと、記録の相手のプロジェクトは、時間を決めて見る ([`Look`]): 待ちきれなければ、答えないと断る。画面は、依頼を 1 つずつ送るので、
//! 返らない依頼は、あとの編集も待たせる。

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::Arc;

use aoto_core::{Revision, Session};
use aoto_file::recovery::Recovered;
use aoto_file::{AssetFolder, Before, FileError, Files, Identity};
use aoto_ipc::{DocumentId, Request};

use crate::jobs::{AssetsOf, Disk};
use crate::keeping::{Keeping, Leaving};
use crate::{App, Error};

/// 依頼を実行する前に読むもの。
#[must_use = "読まなければ、依頼が錠の中で読む"]
pub struct Ahead {
    files: Disk,
    /// 文書を替える依頼なら、いまの文書。
    seen: Option<Seen>,
    what: What,
}

enum What {
    Open(PathBuf),
    /// 記録のファイル。`force` なら、その相手のプロジェクトは見ない。
    Recover {
        journal: PathBuf,
        force: bool,
    },
    /// 書き出す先。
    Aim(Aiming),
    /// 別の場所への保存先と、いまの文書の音のフォルダ。
    SaveAs(Aiming, AssetsOf),
    /// 音のない文書の、別の場所への保存先。
    SaveTo(Aiming),
}

/// これから書く先。
struct Aiming {
    path: PathBuf,
    /// aoto が片付けるフォルダ (復旧用)。その中には書かない。
    managed: Option<PathBuf>,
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
    seen: Option<Seen>,
    pub(crate) found: Found,
    /// 読んだプロジェクトの、音のフォルダ。
    pub(crate) folder: Option<Keeping>,
}

pub(crate) enum Found {
    /// 読んだプロジェクトと、そのファイルの、リンクをたどった場所。
    Project(Result<Box<(Session, Identity)>, FileError>, Option<PathBuf>),
    Journal(Result<Box<Journal>, FileError>),
    Aim(Aim),
    SaveAs(Box<SaveAim>),
    /// 音のない文書の保存先に、置いてよいか。
    SaveTo(Result<(), FileError>),
    /// 書く先か、開くファイルのディスクが答えない。
    Silent,
}

impl Found {
    /// 見るために開いたフォルダ。使わずに断っても、錠を放してから閉じるように、先に取っておく。
    pub(crate) fn opened(&self) -> impl Iterator<Item = Leaving> + use<> {
        let aim = match self {
            Self::SaveAs(aim) => Some(aim),
            _ => None,
        };
        let to = aim.and_then(|aim| aim.to.as_ref().ok().cloned());
        let from = aim.and_then(|aim| aim.from.clone());
        to.into_iter().chain(from).map(Leaving::Opened)
    }
}

/// 書き出す先を見た結果。断る理由は、依頼を受けるところで、ほかの断りと同じ順に言う。
pub(crate) struct Aim {
    pub(crate) checked: Result<(), FileError>,
    /// 書き出す先に、いまあるもの。書き出しは、これが替わっていたら置き換えない。
    ///
    /// 見るのは、頼まれてすぐ、錠を取る前。仕事の準備 (`run`) へ移してはいけない: 順番を待つあいだに置かれたファイル (保存した
    /// プロジェクトなど) を「はじめからあったもの」とみなして、黙って置き換える。見るのが早いほど、守りは強い。
    pub(crate) before: Before,
}

impl Aim {
    fn at(files: &Disk, aiming: &Aiming) -> Self {
        Self {
            checked: aiming.check(files),
            before: Before::at(&**files, &aiming.path),
        }
    }
}

/// 別の場所への保存先を見た結果。
pub(crate) struct SaveAim {
    pub(crate) checked: Result<(), FileError>,
    /// 保存先に、もう何かあるか。
    pub(crate) taken: bool,
    /// 保存先の、音のフォルダ。保存先が、読まずに分かる理由で断られるなら、その理由。
    pub(crate) to: Result<Arc<AssetFolder>, FileError>,
    /// 音を写すもとのフォルダと、それが誰のものか。開けなければ `None`。
    of: AssetsOf,
    pub(crate) from: Option<Arc<AssetFolder>>,
}

impl SaveAim {
    /// 先に保存先を見る: 答えなければ `None` で、いまのフォルダは見ない。いまのフォルダのほうが答えなければ、開けないのと同じ:
    /// 答えないドライブから、答えるドライブへ逃げる道を、ふさがない。
    fn at(files: &Disk, aiming: Aiming, of: AssetsOf, run: &impl Fn(Look) -> bool) -> Option<Self> {
        let (own, at) = (Arc::clone(files), aiming.path.clone());
        let (checked, taken, to) = looked(run, &at, move || {
            let path = &aiming.path;
            let to = aoto_file::check_present(&*own, path)
                .and_then(|()| AssetFolder::of_project(&*own, path))
                .map(Arc::new);
            (aiming.check(&*own), aoto_file::is_taken(&*own, path), to)
        })?;
        let (own, folder) = (Arc::clone(files), of.clone());
        let from = looked(run, &of.shown(), move || {
            folder.find(&*own).ok().map(Arc::new)
        })
        .flatten();
        Some(Self {
            checked,
            taken,
            to,
            of,
            from,
        })
    }
}

impl Aiming {
    fn check(&self, files: &(impl Files + ?Sized)) -> Result<(), FileError> {
        aoto_file::save::check_destination(files, &self.path, self.managed.as_deref())
    }
}

/// 前の起動が残した作業と、いまのファイル。
pub(crate) struct Journal {
    pub(crate) recovered: Recovered,
    pub(crate) target: Beside,
}

/// 記録の相手のプロジェクトファイル。
pub(crate) enum Beside {
    /// 見た。いまある中身。相手がないか、ファイルがなければ `None`。
    Seen(Result<Option<Identity>, FileError>),
    /// ディスクが答えない。
    Silent,
    /// 見ていない: どうなっていても取り戻すと頼まれた。答えないドライブでも、取り戻せる。
    Unasked,
}

/// 利用者のディスクを見る仕事。答えないドライブでは返らない。見えたものは、待っている側に渡る。
#[must_use = "run しなければ、何も見ない"]
pub struct Look {
    at: PathBuf,
    see: Box<dyn FnOnce() + Send>,
}

impl Look {
    /// `at` を見る仕事 `see`。
    pub fn new(at: impl Into<PathBuf>, see: impl FnOnce() + Send + 'static) -> Self {
        let (at, see) = (at.into(), Box::new(see));
        Self { at, see }
    }

    /// 見る場所。
    #[must_use]
    pub fn at(&self) -> &Path {
        &self.at
    }

    /// 見る。
    pub fn run(self) {
        (self.see)();
    }
}

/// `at` を見る `look` を `run` に頼んで、見えたもの。待ちきれなければ `None`。遅れて見えたものは、見たスレッドが片づける。
fn looked<T: Send + 'static>(
    run: &impl Fn(Look) -> bool,
    at: &Path,
    look: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, seen) = channel();
    let look = move || drop(sender.send(look()));
    run(Look::new(at, look))
        .then(|| seen.try_recv().ok())
        .flatten()
}

/// 記録の相手の、いまの中身と、音のフォルダ。
struct Sight {
    now: Result<Option<Identity>, FileError>,
    folder: Option<Keeping>,
}

/// 遅れて返って、だれも受け取らなかったフォルダは、押さえを外して閉じる。
impl Drop for Sight {
    fn drop(&mut self) {
        drop(self.folder.take().map(Keeping::part));
    }
}

impl Ahead {
    /// 読む。長くかかることがあるので、アプリの錠の外で。
    #[must_use]
    pub fn read(self) -> Fetched {
        self.read_by(|look| {
            look.run();
            true
        })
    }

    /// [`Ahead::read`]。書く先と、開くファイルがあるかと、記録の相手のプロジェクトは、`run` が見る。`run` が待ちきれずに `false` を返したら、ディスクが答えない
    /// とみなす。
    #[must_use]
    pub fn read_by(self, run: impl Fn(Look) -> bool) -> Fetched {
        let Self { files, seen, what } = self;
        let (found, project) = match what {
            What::Open(path) => {
                // 時間を決めるのは、そこにあるかを見るところだけ: 答えるなら、大きいプロジェクトを読むのは、いくらでも待つ。
                let (own, at) = (Arc::clone(&files), path.clone());
                match looked(&run, &path, move || own.real_path(&at).ok()) {
                    Some(place) => {
                        let read = aoto_file::load_identified(&*files, &path).map(Box::new);
                        let project = read.is_ok().then_some(path);
                        (Found::Project(read, place), project)
                    }
                    None => (Found::Silent, None),
                }
            }
            What::Recover { journal, force } => {
                let (read, folder) = match aoto_file::recovery::read(&journal) {
                    Ok(recovered) => {
                        let (target, folder) = look_at(&files, &recovered, force, &run);
                        (Ok(Box::new(Journal { recovered, target })), folder)
                    }
                    Err(error) => (Err(error.into()), None),
                };
                return Fetched {
                    seen,
                    found: Found::Journal(read),
                    folder,
                };
            }
            What::Aim(aiming) => {
                let (own, at) = (Arc::clone(&files), aiming.path.clone());
                let aim = looked(&run, &at, move || Aim::at(&own, &aiming));
                (aim.map_or(Found::Silent, Found::Aim), None)
            }
            What::SaveAs(aiming, of) => {
                let aim = SaveAim::at(&files, aiming, of, &run);
                let found = aim.map(|aim| Found::SaveAs(Box::new(aim)));
                (found.unwrap_or(Found::Silent), None)
            }
            What::SaveTo(aiming) => {
                let at = aiming.path.clone();
                let checked = looked(&run, &at, move || aiming.check(&*files));
                let found = checked.map_or(Found::Silent, Found::SaveTo);
                return Fetched {
                    seen,
                    found,
                    folder: None,
                };
            }
        };
        let folder = project.map(|path| opened(&files, path));
        Fetched {
            seen,
            found,
            folder,
        }
    }
}

/// プロジェクト `path` の音のフォルダを、開いて押さえたもの。
fn opened(files: &Disk, path: PathBuf) -> Keeping {
    let folder = Keeping::new(AssetsOf::Project(path));
    folder.shared().look(&**files);
    folder
}

/// 記録の相手のプロジェクトと、その音のフォルダ。見なかったフォルダは、開かずに渡す: 錠の中では開かず、答えを取り出すときに開く。
fn look_at(
    files: &Disk,
    recovered: &Recovered,
    force: bool,
    run: &impl Fn(Look) -> bool,
) -> (Beside, Option<Keeping>) {
    let Some(path) = recovered.origin.path.clone() else {
        return (Beside::Seen(Ok(None)), None);
    };
    if force {
        let folder = Keeping::new(AssetsOf::Project(path));
        return (Beside::Unasked, Some(folder));
    }
    let (files, at) = (files.clone(), path.clone());
    let look = move || {
        let now = aoto_file::identity_on(&*files, &path);
        let folder = now.is_ok().then(|| opened(&files, path));
        Sight { now, folder }
    };
    match looked(run, &at, look) {
        Some(mut sight) => {
            let folder = sight.folder.take();
            let now = std::mem::replace(&mut sight.now, Ok(None));
            (Beside::Seen(now), folder)
        }
        None => (Beside::Silent, None),
    }
}

pub(crate) fn silent(path: &Path) -> Error {
    Error::PlaceNotAnswering {
        path: path.to_owned(),
    }
}

impl App {
    /// 依頼 `request` を実行する前に、錠の外で読んでおくもの。なければ `None`: 読まない依頼か、読むまでもなく断る依頼。
    ///
    /// 断ると見て `None` を返したあと、錠を取るまでに事情が変わって (いまの文書が、前提の版になった、など) 通ることになれば、実行する側が断る
    /// ([`Error::Overtaken`]。まれで、もう 1 度頼めばよい)。
    #[must_use]
    pub fn ahead(&self, request: &Request) -> Option<Ahead> {
        let (what, expected) = match request {
            Request::Open { path, expected } => (What::Open(path.clone()), expected),
            Request::Recover {
                journal,
                force,
                expected,
            } => {
                let recovery = self.recovery.as_ref().ok()?;
                let what = What::Recover {
                    journal: recovery.pending(*journal)?.to_owned(),
                    force: *force,
                };
                (what, expected)
            }
            Request::Export { order } => return Some(self.aim_ahead(&order.out)),
            Request::MidiExport { order } => return Some(self.aim_ahead(&order.out)),
            Request::Save {
                path: Some(path),
                expected,
                ..
            } if self.is_elsewhere(path) => {
                self.document.expect(*expected).ok()?;
                let aiming = self.aiming(path);
                // 写す音がなければ、いまのフォルダは見ない: 答えないドライブから、別の場所へ逃げる道になる。
                let what = if self.stores_alone() {
                    What::SaveTo(aiming)
                } else {
                    What::SaveAs(aiming, self.assets_of())
                };
                return Some(self.look_ahead(what));
            }
            _ => return None,
        };
        self.document.expect(*expected).ok()?;
        Some(Ahead {
            seen: Some(self.seen()),
            ..self.look_ahead(what)
        })
    }

    /// 書く先を見るだけ。そのあいだに文書が替わっても、断らない。
    fn look_ahead(&self, what: What) -> Ahead {
        Ahead {
            files: self.files.lent(),
            seen: None,
            what,
        }
    }

    fn aim_ahead(&self, out: &Path) -> Ahead {
        self.look_ahead(What::Aim(self.aiming(out)))
    }

    fn aiming(&self, path: &Path) -> Aiming {
        Aiming {
            path: path.to_owned(),
            managed: self.recovery_area.clone(),
        }
    }

    /// `path` が、いま開いているファイルでないか。
    pub(crate) fn is_elsewhere(&self, path: &Path) -> bool {
        self.document.path() != Some(path)
    }

    /// 見ておいたものがないか、古いときに、ここで見るためのディスク。アプリ本体では、錠の中なので見ずに断る: もう 1 度頼めば、見てから来る。
    fn here(&self) -> Result<&Disk, Error> {
        self.files.here().ok_or(Error::Overtaken)
    }

    /// 書き出す先 `out` を見た結果。見ておいたものがなければ、ここで見る。
    pub(crate) fn aimed(&self, out: &Path, found: Option<Found>) -> Result<Aim, Error> {
        match found {
            Some(Found::Aim(aim)) => Ok(aim),
            Some(Found::Silent) => Err(silent(out)),
            _ => Ok(Aim::at(self.here()?, &self.aiming(out))),
        }
    }

    /// 別の場所への保存を、音の仕事にせず、書くだけにできるか ([`crate::saves`])。
    pub(crate) fn stores_alone(&self) -> bool {
        self.saves.has_thread() && self.document.session().asset_contents().is_empty()
    }

    /// 音のない文書の保存先 `path` に、置いてよいか。
    pub(crate) fn may_save_to(&self, path: &Path, found: Option<Found>) -> Result<(), Error> {
        match found {
            Some(Found::SaveTo(checked)) => checked?,
            Some(Found::Silent) => return Err(silent(path)),
            _ => self.aiming(path).check(&**self.here()?)?,
        }
        Ok(())
    }

    /// 別の場所への保存先 `path` を見た結果。見ておいたものがないか、いまの文書の音のフォルダが、そのあと替わっていたら、ここで見る。
    pub(crate) fn save_aimed(&self, path: &Path, found: Option<Found>) -> Result<SaveAim, Error> {
        let here = |look: Look| {
            look.run();
            true
        };
        let aim = match found {
            Some(Found::SaveAs(aim)) if aim.of == self.assets_of() => Some(*aim),
            Some(Found::Silent) => None,
            _ => SaveAim::at(self.here()?, self.aiming(path), self.assets_of(), &here),
        };
        aim.ok_or_else(|| silent(path))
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
        if fetched
            .seen
            .as_ref()
            .is_none_or(|seen| *seen == self.seen())
        {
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
        self.leaving.extend(spare.map(Keeping::part));
    }
}
