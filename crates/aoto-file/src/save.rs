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
//! 6. もとの名前のファイルと**入れ替える** (`RENAME_SWAP`)。ここまで、もとのファイルは 1 バイトも変わっていない。
//!    入れ替わって出てきたものを読み、2 で比べた版だと確かめてから消す。違えば (比べたあとで誰かが書いた)、もう 1 度
//!    入れ替えて戻し、断る。戻すあいだにまた書かれたら、見える名前 (`<名前>.other-<番号>.<拡張子>`) によける
//!    ([`FileError::Displaced`])。どの版も消えない。
//!    「そこにファイルはない」と信じて書くときは、「なければ」置く (`RENAME_EXCL`): 比べたあとで誰かが作っていたら、置かずに断る。
//! 7. **フォルダを装置に届くまで書き出す** (置き換えたことを残す)。
//!
//! 6 で動かすのも消すのも、名前ではなく実体で確かめたものだけ ([`crate::temporary`]、[`crate::moves`]、[`crate::removal`])。
//!
//! どこで止まっても (プロセスが落ちても、電源が切れても)、もとの名前にあるのは、もとの中身の全部か、
//! 新しい中身の全部のどちらか。5 より前に置き換えないので、置き換えたあとの名前が、書き終えていない中身を指すことはない。
//!
//! # 言えること・言えないこと
//!
//! - 5 と 7 が通ったあとは、装置とファイルシステムが `F_FULLFSYNC` を守るなら、新しい中身と名前は電源が切れても残る。
//!   守るかどうかは確かめられない (本物の電源断は試していない)。7 だけが失敗したら [`FileError::NotDurable`]:
//!   動いているあいだは新しい中身が見えるが、電源が切れたあとにどちらが残るかは決まらない。
//! - 排他 (`flock`) は、aoto どうしの約束。排他を取らない書き手 (ほかのプログラム) が、2 で比べたあとに書いた版も、
//!   6 で見つけて残す。防ぎきれないのは、次の 3 つ:
//!   - 6 で確かめてから消すまでのわずかなあいだの変化。もとのファイルを**開いたままの**書き手がそこへ書き足したもの、
//!     書きかけの名前に置かれたものは、消える (「開いてあるこのファイルの名前を外す」操作が、OS にない)。
//!     消したあとで、開いたままの書き手が書いたものも、どこにも残らない。
//!   - `RENAME_SWAP` のないボリューム (ネットワークの共有など)。直前に見た目 (i ノード・長さ・時刻) を比べて置き換えるので、
//!     比べてから置き換えるまでのわずかなあいだに書かれた版は消える。`RENAME_EXCL` もなければ、何もない場所への保存も同じ。
//!   - 見た目を何も変えずに中身だけを替える書き換え (時刻を戻すなど) は、6 の比べ (中身を読む) でしか分からない。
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
//!   入れ替える直前に、もとのファイルの i ノードと中身の指紋も書き足す。
//!
//! # 書きかけ
//!
//! 書きかけと書き留めは、排他を持っているあいだだけ存在する。だから、排他を取れたのに書き留めが残っていたら、
//! それは途中で止まった書き手のもの (生きている書き手は、排他を持っている)。次の書き手が、書き留めにある名前と
//! i ノードの両方が合う書きかけだけを消す。書き留めのないファイルには、同じ名前の形でも触らない。
//! 書きかけを作った直後、書き留める前に止まった書き手の書きかけは、誰も消さない (空のファイルが残る)。
//!
//! 入れ替えたあとで止まると、書きかけの名前にあるのは、もとの版。次の書き手は、中身が書き留めのとおりなら消し、
//! 違えば (ほかの誰かの版) 見える名前でよける。
//!
//! # 失敗を差し込む
//!
//! ファイルシステムに触る操作は [`Files`] を通る。ふだんは [`Disk`]。テストは、決めた操作の前後で失敗する・
//! 止まる実装を渡して、どの段で止まっても上の約束が守られることを確かめる (`tests/durable/`)。

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::dir::{is_exhausted, ours_alone, Dir, Found, Look};
use crate::identity::{exactly, Stamp};
use crate::moves;
use crate::progress::{Metered, Part, Progress};
use crate::removal::{self, Cleared};
use crate::temporary::{Draft, Own, Sealed};
use crate::validation::check_size;
use crate::{AssetFolder, Disk, Displaced, FileError, Files, Identify, Identity};

/// 保存する側が、いまディスクにあると信じている中身。保存は、排他の中でこれを確かめてから書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Belief {
    /// その場所に、ファイルはない (新しい場所への保存)。
    Absent,
    /// その場所に、この中身のファイルがある (読んだとき・前に保存したときの指紋)。
    Holds(Identity),
    /// 信じていることはない。排他を取ってから見つけた版を (なければ、何もないところに) 置き換える。
    /// アプリは使わない (上書きは、置き換える版の指紋を添えて [`Belief::Holds`] で頼む)。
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
    /// いま `place` にあるもの (`found`) が信じていた中身と違えば、断る。`writing` は、これから書く中身。
    fn hold(self, place: &Place, found: Option<Seen>, writing: Identity) -> Result<(), FileError> {
        let found = found.map(|seen| seen.identity);
        self.check(found, writing)
            .map_err(|reason| place.conflict(reason, found))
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

/// 書き留めの長さの上限 (書きかけ 1 つで 150 バイトほど)。
const NOTE_BYTES: u64 = 4 * 1024 * 1024;

/// 書き留めの名前の、保存先の名前のうしろに付く部分。
const NOTE_SUFFIX: &str = ".aoto-note";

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

/// 保存先 `name` に、ほかの誰かが同時に書いた版を残しておく名前: `song.aoto` なら `song.other-1.aoto`。
/// 見える名前で、そのまま開ける。
fn other_version(name: &OsStr, attempt: u32) -> OsString {
    let name = Path::new(name);
    let mut other = name.file_stem().unwrap_or_default().to_owned();
    other.push(format!(".other-{}", attempt.saturating_add(1)));
    if let Some(extension) = name.extension() {
        other.push(".");
        other.push(extension);
    }
    other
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
    /// 書き留めの名前の、うしろに付く部分。
    note: &'static str,
}

/// 保存先にあったファイルの、中身の指紋と、読んだときの見た目。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen {
    pub(crate) identity: Identity,
    pub(crate) stamp: Stamp,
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
            note: NOTE_SUFFIX,
        }
    }

    pub(crate) fn dir(&self) -> &Dir {
        &self.dir
    }

    pub(crate) fn name(&self) -> &OsStr {
        &self.name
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

    /// 書き留めを、`note` で終わる名前に置く。
    pub(crate) fn with_note(self, note: &'static str) -> Self {
        Self { note, ..self }
    }

    /// 書き留めの名前。
    pub(crate) fn note_name(&self) -> OsString {
        hidden(&self.name, self.note)
    }

    /// ここに、ほかの誰かが同時に書いた版を残しておく名前。
    pub(crate) fn other_version(&self, attempt: u32) -> OsString {
        other_version(&self.name, attempt)
    }

    pub(crate) fn foreign(&self, name: &OsStr, problem: &str) -> FileError {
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
    /// [`Place::open`] と同じ。読めないとき、プロジェクトファイルの上限より大きいとき。
    pub fn identity(&self) -> Result<Option<Identity>, FileError> {
        let progress = Progress::default();
        let seen = self.see(&Disk, &progress.part(0), None)?;
        Ok(seen.map(|(seen, _)| seen.identity))
    }

    /// 保存先にいまあるファイルの、中身の指紋・見た目・権限。なければ `None`。
    ///
    /// 読むのは、プロジェクトファイルの上限 ([`crate::MAX_FILE_BYTES`]) まで。それより大きければ、読まずに断る
    /// (保存先が、何 GB もある音声ファイルへのリンクかもしれない)。見た目が `known` のままなら、読まずに、その指紋を使う。
    ///
    /// # Errors
    ///
    /// [`Place::identity`] と同じ。やめると言われたとき。
    pub(crate) fn see(
        &self,
        files: &(impl Files + ?Sized),
        part: &Part<'_>,
        known: Option<Seen>,
    ) -> Result<Option<(Seen, u32)>, FileError> {
        let Some((file, found)) = self.open()? else {
            return Ok(None);
        };
        let stamp = Stamp::of(&found);
        let identity = if let Some(known) = known.filter(|known| known.stamp == stamp) {
            known.identity
        } else {
            check_size(found.len()).map_err(FileError::invalid(&self.path))?;
            let read = exactly(Metered::new(files, file, part), found.len());
            let changed = || std::io::Error::other("the file changed while it was being read");
            let read = read.and_then(|identity| identity.ok_or_else(changed));
            read.map_err(FileError::io(&self.path))?
        };
        let mode = found.permissions().mode() & 0o7777;
        Ok(Some((Seen { identity, stamp }, mode)))
    }

    /// 書きかけの名前 `temporary` に残った、ほかの誰かの版を、見える名前でよける。なければ、何もしない。
    fn keep_other(
        &self,
        files: &(impl Files + ?Sized),
        temporary: &OsStr,
    ) -> Result<(), FileError> {
        let io = || FileError::io(&self.path);
        if self.dir.look(temporary).map_err(io())? == Look::Missing {
            return Ok(());
        }
        let aside = |attempt| other_version(&self.name, attempt);
        let kept = moves::set_aside(files, &self.dir, temporary, aside);
        kept.map(drop).map_err(io())
    }

    fn conflict(&self, reason: Conflict, found: Option<Identity>) -> FileError {
        FileError::Conflict {
            path: self.path.clone(),
            reason,
            found,
        }
    }

    /// `name` (このフォルダの中) にあるファイルの中身が `content` なら、その見た目。
    fn holding(
        &self,
        files: &(impl Files + ?Sized),
        name: &OsStr,
        content: Identity,
    ) -> Option<Stamp> {
        let Ok(Found::File(file, found)) = self.dir.find(name, None) else {
            return None;
        };
        let progress = Progress::default();
        let part = progress.part(0);
        let same = found.len() == content.bytes()
            && matches!(exactly(Metered::new(files, file, &part), found.len()), Ok(Some(it)) if it == content);
        same.then(|| Stamp::of(&found))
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
                note: NOTE_SUFFIX,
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
    /// ある行は、書きかけと入れ替えて置き換えられる、もとのファイル (`device` と `inode` も、そのもの) の中身。
    /// 入れ替えたあとは、これが書きかけの名前にある。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaces: Option<Identity>,
    /// ある行は、書きかけのフォルダと、その中に作る名前 ([`crate::bundle`])。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<String>,
}

/// 書き留めの形の名前。
const NOTE_FORMAT: &str = "aoto-note";

/// `line` が、aoto の書き留めの行の始まりか (始まりだけで切れていてもよい)。
fn is_start_of_note(line: &[u8]) -> bool {
    let start = format!("{{\"format\":\"{NOTE_FORMAT}\"");
    let start = start.as_bytes();
    line.starts_with(start) || start.starts_with(line)
}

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

impl Notes {
    /// もう作ってある書き留め `file` に書き足す。
    pub(crate) fn made(file: File) -> Self {
        Self(Some(file))
    }
}

// 書き留めを読み書きする 3 つは、排他を持っている証し (`&WriteLock`) を受け取る: 排他なしでは呼べない。
impl WriteLock {
    /// 排他を掛けてある `file` を持つ。
    pub(crate) fn holding(file: File) -> Self {
        Self { _held: file }
    }

    /// 止まった書き手が残した書きかけを消す。消すのは、書き留めにあって、名前も i ノードも合い、
    /// この利用者が持っている、ほかに名前のないファイルだけ。書き留めも消す。
    ///
    /// 入れ替えたあとで止まっていたら、書きかけの名前にあるのは、もとのファイル: 中身が書き留めのままなら、置き換えは
    /// 済んでいるので、消す。違えば、ほかの誰かの版なので、見える名前でよける ([`other_version`])。
    pub(crate) fn sweep(
        held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
    ) -> Result<(), FileError> {
        Self::sweep_with(held, files, place, |found| {
            found.iter().try_for_each(|(name, stamp)| {
                removal::stale_temporary(files, &place.dir, name, stamp)
            })
        })
    }

    /// [`WriteLock::sweep`] と同じ。見つけた書きかけ (名前と、いまの見た目) は、`clear` が、まとめて片付ける。
    pub(crate) fn sweep_with(
        _held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
        clear: impl FnOnce(Vec<(OsString, Stamp)>) -> std::io::Result<()>,
    ) -> Result<(), FileError> {
        let name = place.note_name();
        let shown = place.dir.shown(&name);
        let (file, found) = match place.dir.find(&name, None).map_err(FileError::io(&shown))? {
            Found::Missing => return Ok(()),
            Found::File(file, found) => (file, found),
            Found::Other(what) => return Err(place.foreign(&name, what)),
        };
        ours_alone(&found).map_err(|what| place.foreign(&name, what))?;
        let note_file = Stamp::of(&found);
        let mut text = Vec::new();
        file.take(NOTE_BYTES + 1)
            .read_to_end(&mut text)
            .map_err(FileError::io(&shown))?;
        let mut left: Vec<(OsString, Stamp)> = Vec::new();
        // 空の書き留めは、作った直後に止まった書き手のもの (書きかけのことは、もう分からない)。
        for (index, line) in text.split(|byte| *byte == b'\n').enumerate() {
            if line.is_empty() {
                continue;
            }
            let note = serde_json::from_slice::<Note>(line)
                .ok()
                .filter(|note| note.format == NOTE_FORMAT);
            let Some(note) = note else {
                // 書いている途中で止まった行。前の行が書き留めか、書き留めの始まりのまま、行の終わりがない。
                let torn = !text.ends_with(b"\n") && is_start_of_note(line);
                if index > 0 || torn {
                    break;
                }
                return Err(place.foreign(&name, "a file that is not a note written by aoto"));
            };
            let temporary = OsString::from(&note.temporary);
            if !is_temporary_of(&temporary, &place.name)
                || left.iter().any(|(known, _)| *known == temporary)
            {
                continue;
            }
            if !note.parts.is_empty() {
                let folder = (temporary.as_os_str(), (note.device, note.inode));
                let aside = |attempt| place.other_version(attempt);
                removal::stale_bundle(files, &place.dir, folder, &note.parts, aside)
                    .map_err(FileError::io(&shown))?;
                continue;
            }
            if let Some(content) = note.replaces {
                match place.holding(files, &temporary, content) {
                    Some(stamp) => left.push((temporary, stamp)),
                    None => place.keep_other(files, &temporary)?,
                }
                continue;
            }
            match place.dir.find(&temporary, None) {
                Ok(Found::File(_, found)) => {
                    let stamp = Stamp::of(&found);
                    if stamp.file() == (note.device, note.inode) && ours_alone(&found).is_ok() {
                        left.push((temporary, stamp));
                    }
                }
                // 開けるファイルの数が足りないだけなら、書きかけがあることを忘れない。
                Err(error) if is_exhausted(&error) => return Err(FileError::io(&shown)(error)),
                _ => {}
            }
        }
        if !left.is_empty() {
            clear(left).map_err(FileError::io(place.dir.path()))?;
        }
        removal::note(&place.dir, &name, &note_file).map_err(FileError::io(&shown))
    }

    /// 書きかけ `draft` を作ったことを、`notes` に書き足す。書き留めは、新しく作れたときだけ書く。
    pub(crate) fn note(
        held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
        notes: &mut Notes,
        draft: &Draft,
    ) -> std::io::Result<()> {
        let made = Stamp::of(&draft.file().metadata()?);
        Self::note_line(held, files, place, notes, draft.name(), &made, None)
    }

    /// 書きかけのフォルダ (名前と、デバイスと i ノード) を作ったことと、その中に作る名前 `parts` を、`notes` に書き足す。
    pub(crate) fn note_folder(
        held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
        notes: &mut Notes,
        (temporary, (device, inode)): (&OsStr, (u64, u64)),
        parts: &[String],
    ) -> std::io::Result<()> {
        let note = Note {
            format: NOTE_FORMAT.to_owned(),
            temporary: temporary.to_string_lossy().into_owned(),
            device,
            inode,
            replaces: None,
            parts: parts.to_vec(),
        };
        Self::write_note(held, files, place, notes, &note)
    }

    /// 書きかけ `temporary` が、いま保存先にある `seen` と入れ替わることを、`notes` に書き足す。
    fn note_swap(
        held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
        notes: &mut Notes,
        temporary: &OsStr,
        seen: Seen,
    ) -> std::io::Result<()> {
        let replaces = Some(seen.identity);
        Self::note_line(held, files, place, notes, temporary, &seen.stamp, replaces)
    }

    fn note_line(
        held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
        notes: &mut Notes,
        temporary: &OsStr,
        file: &Stamp,
        replaces: Option<Identity>,
    ) -> std::io::Result<()> {
        let (device, inode) = file.file();
        let note = Note {
            format: NOTE_FORMAT.to_owned(),
            temporary: temporary.to_string_lossy().into_owned(),
            device,
            inode,
            replaces,
            parts: Vec::new(),
        };
        Self::write_note(held, files, place, notes, &note)
    }

    fn write_note(
        _held: &Self,
        files: &(impl Files + ?Sized),
        place: &Place,
        notes: &mut Notes,
        note: &Note,
    ) -> std::io::Result<()> {
        let mut line = serde_json::to_vec(note).map_err(std::io::Error::other)?;
        line.push(b'\n');
        if notes.0.is_none() {
            let name = place.note_name();
            notes.0 = Some(files.create(&place.dir, &name, 0o600)?);
        }
        let Some(to) = &mut notes.0 else {
            return Ok(());
        };
        files.write(to, &line)
    }

    /// 書き留めを消す (書きかけは、もうない)。消すのは、この書き手が作った書き留めだけ。
    pub(crate) fn forget(_held: &Self, place: &Place, notes: &mut Notes) {
        let made = notes.0.take().map(|note| note.metadata());
        if let Some(Ok(made)) = made {
            let name = place.note_name();
            let _ = removal::note(&place.dir, &name, &Stamp::of(&made));
        }
    }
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

/// 保存先を、長い準備のあいだに比べた結果 ([`crate::prepare_target`])。確定は、これがないとできない。
///
/// 比べたときの見た目のままなら、確定は、保存先を読まない。変わっていれば、上限まで読み直して、もう 1 度比べる。
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub(crate) belief: Belief,
    pub(crate) seen: Option<Seen>,
}

impl Target {
    /// `place` にあるものを読み、`belief` と違えば断る。`writing` は、これから書く中身。
    pub(crate) fn compare(
        files: &(impl Files + ?Sized),
        place: &Place,
        belief: Belief,
        known: Option<Seen>,
        writing: Identity,
        part: &Part<'_>,
    ) -> Result<(Self, Option<u32>), FileError> {
        let found = place.see(files, part, known)?;
        let (seen, mode) = found.unzip();
        belief.hold(place, seen, writing)?;
        Ok((Self { belief, seen }, mode))
    }
}

/// 排他を持ったまま、`place` の中身を `bytes` に置き換える (モジュールの先頭の 2 〜 8)。返すのは、書いた中身の指紋。
///
/// # Errors
///
/// ディスクの中身が `target` の信じるものと違うとき ([`FileError::Conflict`])、書けないとき ([`FileError::Io`])、
/// 隣の名前に aoto のものでないものがあるとき ([`FileError::Foreign`])。
/// どれも、保存先は 1 バイトも変わらず、この呼び出しが作った書きかけも残らない。
/// 置き換えたあとでフォルダを書き出せなかったとき ([`FileError::NotDurable`]) は、保存先はもう新しい中身になっている。
/// ほかの誰かが同時に書いていて、その版を隣によけたとき ([`FileError::Displaced`])。
pub(crate) fn replace(
    files: &(impl Files + ?Sized),
    lock: &WriteLock,
    place: &Place,
    bytes: &[u8],
    target: Target,
) -> Result<Identity, FileError> {
    replace_when(files, lock, place, bytes, target, || Ok(()))
}

/// [`replace`] と同じ。書き終えて、名前を付け替える直前に `moment` を呼び、断られたら、書きかけを消してやめる。
///
/// # Errors
///
/// [`replace`] と同じ。`moment` が断ったとき。
pub(crate) fn replace_when<E: From<FileError>>(
    files: &(impl Files + ?Sized),
    lock: &WriteLock,
    place: &Place,
    bytes: &[u8],
    target: Target,
    moment: impl FnOnce() -> Result<(), E>,
) -> Result<Identity, E> {
    let io = || FileError::io(&place.path);
    let writing = Identity::of(bytes);
    let progress = Progress::default();
    let part = progress.part(0);
    let Target { belief, seen } = target;
    let (Target { seen, .. }, mode) = Target::compare(files, place, belief, seen, writing, &part)?;
    if seen.is_none() {
        check_destination(&place.path, None)?;
    } else {
        // 書き込めないファイル (読み取り専用にしてある) は、置き換えずに断る。
        place.dir.check_writable(&place.name).map_err(io())?;
    }
    WriteLock::sweep(lock, files, place)?;
    // 書きかけは、もとのファイルより広い権限では作らない (新しい場所なら、利用者の既定)。
    let mut draft =
        Draft::create(files, &place.dir, &place.name, mode.unwrap_or(0o666), 0).map_err(io())?;
    let mut saving = Saving {
        files,
        lock,
        place,
        notes: Notes::default(),
    };
    let written = (|| {
        WriteLock::note(lock, files, place, &mut saving.notes, &draft)?;
        if let Some(mode) = mode {
            draft
                .file()
                .set_permissions(std::fs::Permissions::from_mode(mode))?;
        }
        draft.write(files, bytes)?;
        let sealed = draft.seal(files)?;
        if let Some(seen) = seen {
            WriteLock::note_swap(lock, files, place, &mut saving.notes, sealed.name(), seen)?;
        }
        Ok(sealed)
    })();
    let sealed = match written {
        Ok(sealed) => sealed,
        Err(error) => {
            saving.discard(&draft);
            return Err(io()(error).into());
        }
    };
    if let Err(refused) = moment() {
        saving.discard(&sealed);
        return Err(refused);
    }
    match seen {
        None => saving.place_new(&sealed)?,
        Some(seen) => saving.exchange(&draft, &sealed, seen, writing)?,
    }
    files
        .sync_dir(&place.dir)
        .map_err(|source| FileError::NotDurable {
            path: place.path.clone(),
            written: writing,
            source,
        })?;
    Ok(writing)
}

/// 書き終えた書きかけを、保存先に置くところ。
pub(crate) struct Saving<'a, F: ?Sized> {
    pub(crate) files: &'a F,
    pub(crate) lock: &'a WriteLock,
    pub(crate) place: &'a Place,
    pub(crate) notes: Notes,
}

impl<F: Files + ?Sized> Saving<'_, F> {
    pub(crate) fn forget(&mut self) {
        WriteLock::forget(self.lock, self.place, &mut self.notes);
    }

    /// 書きかけを消す。書きかけが確かに消えたときだけ、書き留めも消す (消せなければ、次の書き手が片付ける)。
    pub(crate) fn discard(&mut self, mine: &impl Own) {
        let cleared = match removal::own_temporary(self.files, &self.place.dir, mine) {
            // 誰かが、書きかけの中に書いていた。その人のものかもしれないので、見える名前で残す。
            Ok(Cleared::Altered) => self.place.keep_other(self.files, mine.name()).is_ok(),
            Ok(Cleared::Gone) => true,
            Err(_) => false,
        };
        if cleared {
            self.forget();
        }
    }

    /// ファイルのなかった場所に置く。比べたあとで誰かが作っていたら、置き換えない。
    fn place_new(&mut self, sealed: &Sealed) -> Result<(), FileError> {
        let place = self.place;
        let aside = |attempt| other_version(&place.name, attempt);
        let Err(error) = moves::promote(self.files, &place.dir, sealed, &place.name, aside) else {
            self.forget();
            return Ok(());
        };
        self.discard(sealed);
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(place.conflict(Conflict::Exists, place.identity().ok().flatten()));
        }
        Err(FileError::io(&place.path)(error))
    }

    /// 比べた版 `seen` と入れ替え、**入れ替わって出てきたもの**が、その版かを確かめてから消す。違えば、戻す。
    ///
    /// `draft` は、`sealed` を開いたままのもの。もとの名前にあるのが `sealed` でないとき、置いたあとで上書きされたのか、
    /// 置く直前に書きかけの名前を替えられたのかを、名前がまだどこかにあるかで見分ける。
    fn exchange(
        &mut self,
        draft: &Draft,
        sealed: &Sealed,
        seen: Seen,
        writing: Identity,
    ) -> Result<(), FileError> {
        let (files, place) = (self.files, self.place);
        let (dir, name, temporary) = (&place.dir, &place.name, sealed.name());
        let changed = || place.conflict(Conflict::Changed, place.identity().ok().flatten());
        let swapped = match moves::swap(files, dir, sealed, name) {
            Err(error) if error.kind() == std::io::ErrorKind::Unsupported => {
                // 入れ替えられないボリューム。直前に見た目を確かめて、置き換える (「言えること・言えないこと」)。
                let done = moves::overwrite(files, dir, sealed, name, Some(seen.stamp));
                if done.is_ok() {
                    self.forget();
                    return Ok(());
                }
                done
            }
            swapped => swapped,
        };
        if let Err(error) = swapped {
            self.discard(sealed);
            return Err(match (error.kind(), dir.look(name)) {
                (_, Ok(Look::Missing)) => place.conflict(Conflict::Vanished, None),
                (std::io::ErrorKind::AlreadyExists, _) => changed(),
                _ => FileError::io(&place.path)(error),
            });
        }
        let landed = moves::holds(dir, name, sealed);
        if landed {
            if let Some(old) = place.holding(files, temporary, seen.identity) {
                // 出てきたのは、置き換えると決めた版。消せなくても、保存は済んでいる (書き留めがあるので、次の書き手が
                // 片付ける)。
                if removal::displaced(files, dir, temporary, &old).is_ok() {
                    self.forget();
                }
                return Ok(());
            }
        }
        // 比べたあとで、誰かが別の版を書いていた。もとの名前に戻す。もとの名前に、もう次の版があれば、触らない。
        if landed || draft.is_named() {
            let _ = moves::swap_back(files, dir, sealed, name);
        }
        match dir.look(temporary) {
            Ok(Look::Missing) => {
                self.forget();
                return Err(changed());
            }
            Ok(Look::File(now)) => {
                if let Some(mine) = sealed.moved(&now) {
                    self.discard(&mine);
                    return Err(changed());
                }
            }
            _ => {}
        }
        // 書きかけの名前に残ったのも、誰かの版 (戻すあいだに書かれた、戻せなかった)。消さずに、隣に残す。
        let aside = |attempt| other_version(name, attempt);
        let kept = match moves::set_aside(files, dir, temporary, aside) {
            Ok(kept) => {
                self.forget();
                kept
            }
            Err(_) => temporary.to_owned(),
        };
        Err(Box::new(Displaced {
            path: place.path.clone(),
            kept: dir.shown(&kept),
            written: moves::holds(dir, name, sealed).then_some(writing),
            found: place.identity().ok().flatten(),
        })
        .into())
    }
}
