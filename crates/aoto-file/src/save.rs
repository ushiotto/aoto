//! ファイルを、壊さずに置き換える。プロジェクトファイルの保存 ([`crate::save`]、[`crate::edit`]) と、
//! 復旧用の記録 ([`crate::recovery`]) が、同じ手順を使う。
//!
//! 手順は、この順に進む ([`replace`])。
//!
//! 0. 保存先のフォルダを、1 度だけ開く ([`resolve`])。このあとの操作は、すべて、開いたそのフォルダに対して行う
//!    ([`Dir`])。パスをたどり直さないので、途中のフォルダのリンクを付け替えられても、別のフォルダには触らない。
//! 1. 隣の `.<ファイル名>.lock` を排他する ([`lock`])。待つ時間には上限がある。
//! 2. いまディスクにある中身を、呼び手が信じている中身 ([`Belief`]) と比べる。違えば、何も書かずに断る。
//! 3. 止まった書き手が残した書きかけを片付ける (下の「書きかけ」)。
//! 4. 同じフォルダに、新しい名前のファイルを作る (`.<ファイル名>.aoto-tmp-<pid>-<番号>`)。もとのファイルの権限を写す。
//! 5. 中身を書き、**ファイルを装置に届くまで書き出す** (`F_FULLFSYNC`。[`crate::dir`] の `durable`)。
//! 6. もとの名前に置き換える (rename)。ここまで、もとのファイルは 1 バイトも変わっていない。
//!    「そこにファイルはない」と信じて書くときは、「なければ」置く (`RENAME_EXCL`): 比べたあとで誰かが作っていたら、置かずに断る。
//! 7. **フォルダを装置に届くまで書き出す** (置き換えたことを残す)。
//!
//! どこで止まっても (プロセスが落ちても、電源が切れても)、もとの名前にあるのは、もとの中身の全部か、
//! 新しい中身の全部のどちらか。5 より前に置き換えないので、置き換えたあとの名前が、書き終えていない中身を指すことはない。
//!
//! # 言えること・言えないこと
//!
//! - 5 と 7 が通ったあとは、装置とファイルシステムが `F_FULLFSYNC` を守るなら、新しい中身と名前は電源が切れても残る。
//!   守るかどうかは確かめられない (本物の電源断は試していない)。7 だけが失敗したら [`FileError::NotDurable`]:
//!   動いているあいだは新しい中身が見えるが、電源が切れたあとにどちらが残るかは決まらない。
//! - 排他 (`flock`) は、aoto どうしの約束。排他を取らない書き手 (ほかのプログラム) が、2 で比べたあと 6 までのあいだに
//!   書き換えたものは、置き換えで消えうる (ファイルがなかった場所への保存だけは、6 の「なければ」で守られる)。
//!
//! # シンボリックリンク
//!
//! 保存先がシンボリックリンクなら、リンクではなく、**リンクの先のファイル**を置き換える ([`resolve`])。
//! リンクは残り、排他も書きかけも、リンクの先のフォルダで行う。たどるのは保存 1 回につき 1 度だけ。
//! たどり終えたあとで、保存先の名前がリンクに替えられていたら、たどらずに断る。
//!
//! # 隣に置くもの
//!
//! 保存先の隣に、この手順が置く名前は 3 つ。どれも、自分が作ったと確かめられないものには書かず、消さない
//! (リンク・フォルダ・パイプ・ハードリンクつきのファイル・ほかの利用者のファイルがその名前にあったら、
//! [`FileError::Foreign`] で断る)。
//!
//! - `.<ファイル名>.lock`: 排他を掛ける相手。**読むためにしか開かず、1 バイトも書かない**。空のまま、消さずに残す
//!   (消すと、消す前に開いたプロセスと、消したあとに作ったプロセスが、別々のファイルに掛けてしまう)。
//! - `.<ファイル名>.aoto-tmp-<pid>-<番号>`: 書きかけ。新しく作れたときだけ使う (その名前に何かあれば、次の番号を試す)。
//! - `.<ファイル名>.aoto-note`: 書きかけを作ったことの書き留め (書きかけの名前と i ノード)。新しく作れたときだけ書く。
//!
//! # 書きかけ
//!
//! 書きかけと書き留めは、排他を持っているあいだだけ存在する。だから、排他を取れたのに書き留めが残っていたら、
//! それは途中で止まった書き手のもの (生きている書き手は、排他を持っている)。次の書き手が、書き留めにある名前と
//! i ノードの両方が合う書きかけだけを消す。書き留めのないファイルには、同じ名前の形でも触らない。
//! 書きかけを作った直後、書き留める前に止まった書き手の書きかけは、誰も消さない (空のファイルが残る)。
//!
//! # 失敗を差し込む
//!
//! ファイルシステムに触る操作は [`Files`] を通る。ふだんは [`Disk`]。テストは、決めた操作の前後で失敗する・
//! 止まる実装を渡して、どの段で止まっても上の約束が守られることを確かめる (`tests/durable/`)。

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::dir::{durable, ours_alone, Dir, Found};
use crate::identity::of_open;
use crate::removal::{self, Permit};
use crate::{AssetFolder, FileError, Identify, Identity};

/// 置き換えるとき、置き換える先にもうあるものをどうするか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replace {
    /// あれば、置き換える。
    Existing,
    /// 何かあれば、置き換えずに失敗する (`AlreadyExists`)。
    Never,
}

/// 保存がファイルシステムに頼む操作。どれも、開いてあるフォルダ ([`Dir`]) の中の名前に対して行う。
///
/// ふだんの実装は [`Disk`]。テストは、これを包んで、決めた操作で失敗する・止まる実装を作る。
pub trait Files {
    /// `dir` の `name` に、新しいファイルを権限 `mode` で作る。その名前にもう何かあれば失敗する (`AlreadyExists`)。
    ///
    /// # Errors
    ///
    /// 作れないとき。
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File>;

    /// 音声ファイル `file` の続きを、`buffer` に入るだけ読む。返すのは、読んだ長さ (終わりなら 0)。
    ///
    /// # Errors
    ///
    /// 読めないとき。
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        file.read(buffer)
    }

    /// `bytes` をすべて書く。
    ///
    /// # Errors
    ///
    /// 書ききれないとき (ディスクがいっぱいなど)。
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()>;

    /// ファイルの中身を、装置に届くまで書き出す (`F_FULLFSYNC`)。
    ///
    /// # Errors
    ///
    /// 書き出せないとき。
    fn sync(&self, file: &File) -> std::io::Result<()>;

    /// `dir` の `from` を `to` という名前にする。`to` にあるものは、`replace` のとおりに扱う。
    ///
    /// # Errors
    ///
    /// 置き換えられないとき。
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()>;

    /// フォルダ `dir` の中の名前の変更を、装置に届くまで書き出す。
    ///
    /// # Errors
    ///
    /// 書き出せないとき。
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()>;

    /// `from` の `name` を、別のフォルダ `to` の `new` という名前にする。そこに何かあれば失敗する (`AlreadyExists`)。
    ///
    /// # Errors
    ///
    /// 移せないとき。その場合、もとのまま。
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()>;

    /// `dir` の `name` のファイルを消す。`permit` を作れるのは [`crate::removal`] だけ。
    ///
    /// # Errors
    ///
    /// 消せないとき。
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()>;

    /// いまの時刻。隔離した日付と、その期限を数えるのに使う。
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// 指す先のファイルシステムに、そのまま頼む (借りたもの、スレッドの間で分け合うもの)。
macro_rules! forward {
    ($pointer:ty) => {
        impl<F: Files + ?Sized> Files for $pointer {
            fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
                (**self).create(dir, name, mode)
            }

            fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
                (**self).read(file, buffer)
            }

            fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
                (**self).write(file, bytes)
            }

            fn sync(&self, file: &File) -> std::io::Result<()> {
                (**self).sync(file)
            }

            fn rename(
                &self,
                dir: &Dir,
                from: &OsStr,
                to: &OsStr,
                replace: Replace,
            ) -> std::io::Result<()> {
                (**self).rename(dir, from, to, replace)
            }

            fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
                (**self).sync_dir(dir)
            }

            fn relocate(
                &self,
                from: &Dir,
                name: &OsStr,
                to: &Dir,
                new: &OsStr,
            ) -> std::io::Result<()> {
                (**self).relocate(from, name, to, new)
            }

            fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
                (**self).unlink(dir, name, permit)
            }

            fn now(&self) -> SystemTime {
                (**self).now()
            }
        }
    };
}

forward!(&F);
forward!(Box<F>);
forward!(std::sync::Arc<F>);

/// 本物のファイルシステム。
#[derive(Debug, Clone, Copy, Default)]
pub struct Disk;

impl Files for Disk {
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        dir.create(name, mode)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        file.write_all(bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        durable(file)
    }

    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        dir.rename(from, to, replace == Replace::Existing)
    }

    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        dir.sync()
    }

    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        from.relocate(name, to, new)
    }

    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        dir.unlink(name, permit)
    }
}

/// 保存する側が、いまディスクにあると信じている中身。保存は、排他の中でこれを確かめてから書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Belief {
    /// その場所に、ファイルはない (新しい場所への保存)。
    Absent,
    /// その場所に、この中身のファイルがある (読んだとき・前に保存したときの指紋)。
    Holds(Identity),
    /// 確かめない。何があっても置き換える。アプリは使わない (上書きは、置き換える版の指紋を添えて [`Belief::Holds`] で頼む)。
    Unchecked,
}

/// ディスクにあったものが、信じていた中身と、どう違ったか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Conflict {
    /// 別の中身になっている (読んだあとで、ほかの誰かが保存した)。
    #[error("the file was changed since it was read (another aoto, or another program, saved it in between)")]
    Changed,
    /// なくなっている。
    #[error("the file was removed or moved since it was read")]
    Vanished,
    /// ないはずの場所に、ファイルがある。
    #[error("there is already a file, and it is not the one this project was read from")]
    Exists,
}

impl Belief {
    /// いま `place` にあるものが信じていた中身と違えば、断る。`writing` は、これから書く中身。
    pub(crate) fn check_at(self, place: &Place, writing: Identity) -> Result<(), FileError> {
        let found = place.identity()?;
        self.check(found, writing)
            .map_err(|reason| FileError::Conflict {
                path: place.path.clone(),
                reason,
                found,
            })
    }

    /// `found` (いまディスクにある中身。なければ `None`) が、信じていた中身と合うか。
    /// これから書く中身 (`writing`) と同じものがもうあるなら、誰の変更も消さないので、合うものとして通す。
    fn check(self, found: Option<Identity>, writing: Identity) -> Result<(), Conflict> {
        if found == Some(writing) {
            return Ok(());
        }
        match (self, found) {
            (Self::Unchecked, _) | (Self::Absent, None) => Ok(()),
            (Self::Holds(believed), Some(found)) if believed == found => Ok(()),
            (Self::Absent, Some(_)) => Err(Conflict::Exists),
            (Self::Holds(_), Some(_)) => Err(Conflict::Changed),
            (Self::Holds(_), None) => Err(Conflict::Vanished),
        }
    }
}

/// 排他を、ふだん待つ時間の上限。書き手は、読んで・変えて・書くあいだしか排他を持たないので、
/// これだけ待っても取れないのは、相手が止まっているとき。
pub const LOCK_WAIT: Duration = Duration::from_secs(10);

/// 排他を取り直してみる間隔。
const LOCK_POLL: Duration = Duration::from_millis(2);

/// 書きかけを置く名前を、いくつまで試すか。
const TEMPORARY_ATTEMPTS: u32 = 1024;

/// 書き留めの長さの上限 (書きかけ 1 つで 150 バイトほど)。
const NOTE_BYTES: u64 = 4 * 1024 * 1024;

/// 書きかけの名前の、保存先の名前のうしろに付く部分の始まり。
const TEMPORARY_MARK: &str = ".aoto-tmp-";

/// `.<name><suffix>`。
fn hidden(name: &OsStr, suffix: &str) -> OsString {
    let mut hidden = OsString::from(".");
    hidden.push(name);
    hidden.push(suffix);
    hidden
}

/// `name` を置き換えるときの、`attempt` 番めの書きかけの名前: `.<name>.aoto-tmp-<pid>-<attempt>`。
///
/// うしろは「数字、`-`、数字」と決まっているので、名前を右から読めば、どの保存先の書きかけかが 1 つに決まる
/// (保存先の名前に `.` や数字がいくつ入っていても、別の保存先の書きかけと同じ名前にならない)。
#[must_use]
pub fn temporary_name(name: &OsStr, attempt: u32) -> OsString {
    hidden(
        name,
        &format!("{TEMPORARY_MARK}{}-{attempt}", std::process::id()),
    )
}

/// `candidate` が、`name` を置き換えるときの書きかけの名前の形か。
pub(crate) fn is_temporary_of(candidate: &OsStr, name: &OsStr) -> bool {
    let prefix = hidden(name, TEMPORARY_MARK);
    let (candidate, prefix) = (candidate.as_encoded_bytes(), prefix.as_encoded_bytes());
    let digits = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    candidate.strip_prefix(prefix).is_some_and(|rest| {
        let mut parts = rest.split(|byte| *byte == b'-');
        matches!((parts.next(), parts.next(), parts.next()), (Some(pid), Some(attempt), None) if digits(pid) && digits(attempt))
    })
}

/// `name` が書きかけの名前の形なら、どの名前を置き換えるときのものかと、作ったプロセス。
pub(crate) fn temporary_parts(name: &OsStr) -> Option<(&str, u32)> {
    let (target, rest) = name
        .to_str()?
        .strip_prefix('.')?
        .rsplit_once(TEMPORARY_MARK)?;
    let process = rest.split('-').next()?.parse().ok()?;
    is_temporary_of(name, OsStr::new(target)).then_some((target, process))
}

/// `path` が入っているフォルダ。
pub(crate) fn folder(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// シンボリックリンクを、いくつまでたどるか (輪になったリンクで止まらないため)。
const LINKS: usize = 32;

/// 保存が実際に置き換える場所: 開いたまま持つフォルダと、その中の名前。
///
/// 作るのは [`resolve`] だけ。読むのも、比べるのも、排他するのも、書くのも、この 1 つのフォルダに対して。
#[derive(Debug)]
pub struct Place {
    dir: Dir,
    name: OsString,
    /// エラーの文に出すパス。
    path: PathBuf,
}

impl Place {
    /// エラーの文に出すパス (操作には使わない)。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 開いてあるフォルダ `dir` の中の `name`。
    pub(crate) fn inside(dir: Dir, name: &OsStr) -> Self {
        Self {
            path: dir.shown(name),
            name: name.to_owned(),
            dir,
        }
    }

    pub(crate) fn dir(&self) -> &Dir {
        &self.dir
    }

    /// この場所のプロジェクトの、アセットのフォルダ。
    ///
    /// # Errors
    ///
    /// フォルダを開き直せないとき。
    pub(crate) fn assets(&self) -> Result<AssetFolder, FileError> {
        let dir = self.dir.enter(Path::new("."));
        let dir = dir.map_err(FileError::io(&self.path))?;
        Ok(AssetFolder::beside(dir, &self.name))
    }

    fn foreign(&self, name: &OsStr, problem: &str) -> FileError {
        FileError::Foreign {
            path: self.dir.shown(name),
            problem: problem.to_owned(),
        }
    }

    /// 保存先にいまあるファイルを、読むために開く。なければ `None`。
    ///
    /// # Errors
    ///
    /// 開けないとき、ふつうのファイルでないとき ([`FileError::Foreign`])。
    pub(crate) fn open(&self) -> Result<Option<(File, std::fs::Metadata)>, FileError> {
        match self
            .dir
            .find(&self.name, None)
            .map_err(FileError::io(&self.path))?
        {
            Found::Missing => Ok(None),
            Found::File(file, found) => Ok(Some((file, found))),
            Found::Other(what) => Err(self.foreign(&self.name, what)),
        }
    }

    /// 保存先にいまあるファイルの、中身の指紋。なければ `None`。
    ///
    /// # Errors
    ///
    /// [`Place::open`] と同じ。読めないとき。
    pub fn identity(&self) -> Result<Option<Identity>, FileError> {
        self.open()?
            .map(|(file, _)| of_open(&file))
            .transpose()
            .map_err(FileError::io(&self.path))
    }
}

/// 保存が実際に置き換える場所を決める: `path` のフォルダを開き、`path` がシンボリックリンクなら、その先のフォルダと名前
/// (リンクの先がまだなくても決まる)。
///
/// # Errors
///
/// `path` がファイル名で終わっていないとき、フォルダを開けないとき、リンクが輪になっているとき。
pub fn resolve(path: &Path) -> Result<Place, FileError> {
    let not_a_name = || FileError::NotAFileName {
        path: path.to_owned(),
    };
    let io = |error| FileError::io(path)(error);
    let mut dir = Dir::open(folder(path)).map_err(io)?;
    let mut name = path.file_name().ok_or_else(not_a_name)?.to_owned();
    let mut shown = path.to_owned();
    for _ in 0..LINKS {
        let Some(to) = dir.link(&name).map_err(io)? else {
            return Ok(Place {
                dir,
                name,
                path: shown,
            });
        };
        if let Some(parent) = to.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            dir = dir.enter(parent).map_err(io)?;
        }
        to.file_name().ok_or_else(not_a_name)?.clone_into(&mut name);
        shown = dir.shown(&name);
    }
    Err(io(std::io::Error::other(
        "too many levels of symbolic links",
    )))
}

/// 保存先を書き換える権利。持っているあいだ、ほかの aoto (別のプロセスも) は同じファイルを書き換えられない。
/// 手放す (drop する) と、待っていた 1 つが進む。
///
/// 排他は、隣に置く `.<ファイル名>.lock` に対して掛ける。プロジェクトファイルそのものは保存のたびに
/// 別のファイルで置き換わるので、掛ける相手にできない。lock ファイルは、読むためにしか開かない: この型を通して、
/// そのファイルに書く (切り詰める) 書き方はない。
#[derive(Debug)]
pub struct WriteLock {
    /// 排他を掛けてあるファイル。持っているあいだ、排他が続く。
    _held: File,
}

/// 書きかけを作ったことの書き留め (`.<ファイル名>.aoto-note` の中身)。
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    /// いつも [`NOTE_FORMAT`]。
    format: String,
    /// 書きかけのファイル名 (同じフォルダ)。
    temporary: String,
    device: u64,
    inode: u64,
}

/// 書き留めの形の名前。
const NOTE_FORMAT: &str = "aoto-note";

/// `place` を書き換える権利を取る。ほかの書き手が持っていれば、`wait` まで待つ。
///
/// # Errors
///
/// lock ファイルを作れないとき、その名前にあるものが aoto の lock ファイルの形でないとき ([`FileError::Foreign`])、
/// `wait` のあいだ待っても取れないとき ([`FileError::Locked`])。
pub(crate) fn lock(place: &Place, wait: Duration) -> Result<WriteLock, FileError> {
    let name = hidden(&place.name, ".lock");
    let shown = place.dir.shown(&name);
    let file = match place
        .dir
        .find(&name, Some(0o666))
        .map_err(FileError::io(&shown))?
    {
        Found::File(file, found) => {
            // aoto は lock ファイルに書かない。名前がほかにもある・中身があるなら、aoto が作ったものではない。
            if found.nlink() != 1 {
                return Err(place.foreign(&name, "a file with more than one name (a hard link)"));
            }
            if found.len() != 0 {
                return Err(place.foreign(&name, "a file with content"));
            }
            file
        }
        Found::Other(what) => return Err(place.foreign(&name, what)),
        Found::Missing => return Err(place.foreign(&name, "gone as soon as it was made")),
    };
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(WriteLock { _held: file }),
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(error)) => {
                return Err(FileError::io(&shown)(error));
            }
        }
        if started.elapsed() >= wait {
            return Err(FileError::Locked {
                path: place.path.clone(),
                waited: wait,
            });
        }
        std::thread::sleep(LOCK_POLL);
    }
}

/// 開いてある書き留め。1 行が、書きかけ 1 つ。まだ 1 つも書き留めていなければ、ファイルもない。
#[derive(Debug, Default)]
pub(crate) struct Notes(Option<File>);

// 書き留めを読み書きする 3 つは、排他を持っている証し (`&WriteLock`) を受け取る: 排他なしでは呼べない。
impl WriteLock {
    /// 止まった書き手が残した書きかけを消す。消すのは、書き留めにあって、名前も i ノードも合い、
    /// この利用者が持っている、ほかに名前のないファイルだけ。書き留めも消す。
    pub(crate) fn sweep(
        held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
    ) -> Result<(), FileError> {
        Self::sweep_with(held, place, |found| {
            found
                .iter()
                .try_for_each(|(name, _)| removal::stale_temporary(files, &place.dir, name))
        })
    }

    /// [`WriteLock::sweep`] と同じ。見つけた書きかけ (名前と、開いたファイル) は、`clear` が、まとめて片付ける。
    pub(crate) fn sweep_with(
        _held: &Self,
        place: &Place,
        clear: impl FnOnce(Vec<(OsString, File)>) -> std::io::Result<()>,
    ) -> Result<(), FileError> {
        let name = hidden(&place.name, ".aoto-note");
        let shown = place.dir.shown(&name);
        let (file, found) = match place.dir.find(&name, None).map_err(FileError::io(&shown))? {
            Found::Missing => return Ok(()),
            Found::File(file, found) => (file, found),
            Found::Other(what) => return Err(place.foreign(&name, what)),
        };
        ours_alone(&found).map_err(|what| place.foreign(&name, what))?;
        let mut text = Vec::new();
        file.take(NOTE_BYTES + 1)
            .read_to_end(&mut text)
            .map_err(FileError::io(&shown))?;
        let mut left = Vec::new();
        // 空の書き留めは、作った直後に止まった書き手のもの (書きかけのことは、もう分からない)。
        for (index, line) in text.split(|byte| *byte == b'\n').enumerate() {
            if line.is_empty() {
                continue;
            }
            let note = serde_json::from_slice::<Note>(line)
                .ok()
                .filter(|note| note.format == NOTE_FORMAT);
            let Some(note) = note else {
                // 前の行が書き留めなら、これは、書いている途中で止まった最後の行。
                if index > 0 {
                    break;
                }
                return Err(place.foreign(&name, "a file that is not a note written by aoto"));
            };
            let temporary = OsString::from(&note.temporary);
            if !is_temporary_of(&temporary, &place.name) {
                continue;
            }
            if let Ok(Found::File(file, found)) = place.dir.find(&temporary, None) {
                if found.dev() == note.device
                    && found.ino() == note.inode
                    && ours_alone(&found).is_ok()
                {
                    left.push((temporary, file));
                }
            }
        }
        if !left.is_empty() {
            clear(left).map_err(FileError::io(place.dir.path()))?;
        }
        removal::note(&place.dir, &name).map_err(FileError::io(&shown))
    }

    /// 書きかけ `temporary` を作ったことを、`notes` に書き足す。書き留めは、新しく作れたときだけ書く。
    pub(crate) fn note(
        _held: &Self,
        place: &Place,
        notes: &mut Notes,
        temporary: &OsStr,
        file: &File,
    ) -> std::io::Result<()> {
        let found = file.metadata()?;
        let note = Note {
            format: NOTE_FORMAT.to_owned(),
            temporary: temporary.to_string_lossy().into_owned(),
            device: found.dev(),
            inode: found.ino(),
        };
        let mut line = serde_json::to_vec(&note).map_err(std::io::Error::other)?;
        line.push(b'\n');
        let to = match &mut notes.0 {
            Some(to) => to,
            None => notes.0.insert(
                place
                    .dir
                    .create(&hidden(&place.name, ".aoto-note"), 0o600)?,
            ),
        };
        to.write_all(&line)
    }

    /// 書き留めを消す (書きかけは、もうない)。
    pub(crate) fn forget(_held: &Self, place: &Place, notes: &mut Notes) {
        notes.0 = None;
        let _ = removal::note(&place.dir, &hidden(&place.name, ".aoto-note"));
    }
}

/// 書きかけを置くファイルを、保存先の隣に新しく作る。すでにある名前は使わず、別の名前を試す。
/// だから、返したファイルはこの呼び出しが作ったもので、ほかの誰のものでもない。
/// `first` は、最初に試す番号 (いくつも作る書き手は、作った数を渡す)。
pub(crate) fn create_temporary(
    files: &(impl Files + ?Sized),
    place: &Place,
    mode: u32,
    first: u32,
) -> Result<(OsString, File), FileError> {
    let mut taken = None;
    for attempt in first..first.saturating_add(TEMPORARY_ATTEMPTS) {
        let temporary = temporary_name(&place.name, attempt);
        match files.create(&place.dir, &temporary, mode) {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => taken = Some(error),
            Err(error) => return Err(FileError::io(&place.path)(error)),
        }
    }
    let error = taken.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into());
    Err(FileError::io(&place.path)(error))
}

/// `path` が、aoto が片付けるフォルダの中でないことを確かめる: アセットのフォルダ (`….assets`) と、`managed`
/// (復旧用のフォルダ)。そこに保存すると、プロジェクトの音声の置き場所が、片付けの対象と重なる。
///
/// # Errors
///
/// 中のとき ([`FileError::Managed`])。
pub fn check_destination(path: &Path, managed: Option<&Path>) -> Result<(), FileError> {
    // 開けないフォルダのことは、保存そのものが言う。
    let Ok(place) = resolve(path) else {
        return Ok(());
    };
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let folder = real(folder(&place.path));
    let is_assets = |name: &OsStr| {
        let extension = Path::new(name).extension();
        extension.is_some_and(|extension| extension.eq_ignore_ascii_case("assets"))
    };
    let inside = folder.iter().any(is_assets)
        || is_assets(&place.name)
        || managed.is_some_and(|managed| folder.starts_with(real(managed)));
    if inside {
        return Err(FileError::Managed {
            path: path.to_owned(),
        });
    }
    Ok(())
}

/// 排他を持ったまま、`place` の中身を `bytes` に置き換える (モジュールの先頭の 2 〜 7)。返すのは、書いた中身の指紋。
///
/// # Errors
///
/// ディスクの中身が `belief` と違うとき ([`FileError::Conflict`])、書けないとき ([`FileError::Io`])、
/// 隣の名前に aoto のものでないものがあるとき ([`FileError::Foreign`])。
/// どれも、保存先は 1 バイトも変わらず、この呼び出しが作った書きかけも残らない。
/// 置き換えたあとでフォルダを書き出せなかったとき ([`FileError::NotDurable`]) だけは、保存先はもう新しい中身になっている。
pub(crate) fn replace(
    files: &(impl Files + ?Sized),
    lock: &WriteLock,
    place: &Place,
    bytes: &[u8],
    belief: Belief,
) -> Result<Identity, FileError> {
    let io = || FileError::io(&place.path);
    let writing = Identity::of(bytes);
    let (found, permissions) = match place.open()? {
        Some((file, metadata)) => (
            Some(of_open(&file).map_err(io())?),
            Some(metadata.permissions().mode() & 0o7777),
        ),
        None => (None, None),
    };
    belief
        .check(found, writing)
        .map_err(|reason| FileError::Conflict {
            path: place.path.clone(),
            reason,
            found,
        })?;
    if found.is_none() {
        check_destination(&place.path, None)?;
    }
    if found.is_some() {
        // 書き込めないファイル (読み取り専用にしてある) は、置き換えずに断る。
        place.dir.check_writable(&place.name).map_err(io())?;
    }
    WriteLock::sweep(lock, files, place)?;
    // 書きかけは、もとのファイルより広い権限では作らない (新しい場所なら、利用者の既定)。
    let (temporary, mut file) = create_temporary(files, place, permissions.unwrap_or(0o666), 0)?;
    let mut notes = Notes::default();
    let written = (|| {
        WriteLock::note(lock, place, &mut notes, &temporary, &file)?;
        if let Some(permissions) = permissions {
            file.set_permissions(std::fs::Permissions::from_mode(permissions))?;
        }
        files.write(&mut file, bytes)?;
        files.sync(&file)
    })();
    let made = file.metadata().map(|made| (made.dev(), made.ino()));
    drop(file);
    // ファイルがなかった場所には「なければ」置く: 比べたあとで誰かが作っていたら、置き換えない。
    let replacing = if found.is_none() && belief != Belief::Unchecked {
        Replace::Never
    } else {
        Replace::Existing
    };
    let renamed =
        written.and_then(|()| files.rename(&place.dir, &temporary, &place.name, replacing));
    // 「失敗した」と言われても、保存先がいま、この呼び出しが作ったファイルそのものなら、置き換えは済んでいる
    // (失敗として答えると、「失敗した依頼は何も変えていない」が嘘になる)。
    let landed = |made: &(u64, u64)| matches!(place.open(), Ok(Some((_, now))) if (now.dev(), now.ino()) == *made);
    let renamed = match renamed {
        Err(_) if made.as_ref().is_ok_and(landed) => Ok(()),
        other => other,
    };
    if let Err(error) = renamed {
        // 書きかけが確かに消えたときだけ、書き留めも消す (消せなければ、次の書き手が片付ける)。
        if removal::own_temporary(files, &place.dir, &temporary).is_ok() {
            WriteLock::forget(lock, place, &mut notes);
        }
        if replacing == Replace::Never && error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(FileError::Conflict {
                path: place.path.clone(),
                reason: Conflict::Exists,
                found: place.identity().ok().flatten(),
            });
        }
        return Err(io()(error));
    }
    WriteLock::forget(lock, place, &mut notes);
    files
        .sync_dir(&place.dir)
        .map_err(|source| FileError::NotDurable {
            path: place.path.clone(),
            written: writing,
            source,
        })?;
    Ok(writing)
}
