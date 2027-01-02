//! プロジェクトファイル (`.aoto`) の読み書き。CLI のファイルモードとアプリが同じ形式を使う。
//!
//! 中身は、版つきの封筒に入った [`Session`] (プロジェクト + Undo/Redo 履歴) の JSON ([`mod@format`])。
//! 履歴ごと保存するので、開き直しても Undo できる。再生の状態 (何が鳴っているか) は保存しない。
//! 読んだ直後は何も鳴っておらず、Undo / Redo で鳴り出すこともない。
//! 古い版のファイルは、読むときにいまの版まで上げる ([`migrations`])。保存はいつもいまの版で書く。

pub mod assets;
mod bundle;
mod dir;
mod export;
mod files;
mod foreign;
pub mod format;
mod identity;
pub mod keys;
mod kinds;
pub mod library;
pub mod migrations;
mod moves;
mod own;
pub mod presets;
pub mod progress;
mod quarantine;
pub mod recovery;
pub mod removal;
mod samples;
pub mod save;
mod setting;
pub mod sounds;
pub mod takes;
mod temporary;
mod unique;
mod v4;
pub mod validation;
pub mod watched;

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aoto_core::Session;
pub use aoto_core::{Identity, InvalidIdentity};

pub use assets::{
    AssetCheck, AssetError, AssetFolder, Depth, Held, LeftFile, Looking, References, Unused,
    UnusedFile, Verdict,
};
pub use bundle::{Bundle, Part};
pub use dir::Dir;
pub use export::{Before, Export, ExportError};
pub use files::{Disk, Files, Heard, Replace, Which};
pub use foreign::read_whole;
pub use format::{FormatError, CURRENT_VERSION};
pub use identity::Identify;
pub use keys::{KeyError, KeyHome};
pub use library::{Library, LibraryError, LibraryHome};
pub use progress::Progress;
pub use quarantine::Quarantined;
pub use samples::{read_sound, LooseSound, Unloaded};
pub use save::{Belief, Conflict, Place, Target, LOCK_WAIT};
pub use sounds::{SoundError, SoundHome};
pub use takes::Takes;
pub use validation::{InvalidFile, MAX_FILE_BYTES};

/// 読み書きの失敗。表示するとファイル名つきの文になる。
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    Format { path: PathBuf, source: FormatError },
    #[error("{}: {source}", path.display())]
    Invalid { path: PathBuf, source: InvalidFile },
    #[error("{}: not a file name", path.display())]
    NotAFileName { path: PathBuf },
    /// ディスクにあるものが、保存する側の信じていた中身と違う。何も書いていない。
    /// `found` は、そのときディスクにあった中身の指紋 (なければ `None`)。それを確かめたうえで置き換えるなら、
    /// その指紋を添えて頼み直す。
    #[error("{}: {reason}. Nothing was written. {}", path.display(), conflict_hint(path, found.as_ref()))]
    Conflict {
        path: PathBuf,
        reason: Conflict,
        found: Option<Identity>,
    },
    /// ほかの書き手が排他を持ったまま、待つ時間を過ぎた。何も書いていない。
    #[error(
        "{}: another aoto has been writing this file for more than {} ms. Nothing was written. Try again",
        path.display(),
        waited.as_millis()
    )]
    Locked { path: PathBuf, waited: Duration },
    /// aoto が使う名前 (保存先、隣の lock ファイル・書きかけ・書き留め、復旧用のフォルダ) に、aoto が作ったと
    /// 確かめられないものがある。何も書いていないし、それにも触っていない。
    #[error(
        "{}: is {problem}, and aoto did not make it. Nothing was written, and it was left alone. \
         Move it away or remove it, then try again",
        path.display()
    )]
    Foreign { path: PathBuf, problem: String },
    /// 保存先が、aoto が片付けるフォルダ (アセットのフォルダ、復旧用のフォルダ) の中。何も書いていない。
    #[error(
        "{}: is inside a folder that aoto keeps audio files or unsaved work in and clears by itself. \
         Nothing was written. Choose another place",
        path.display()
    )]
    Managed { path: PathBuf },
    /// 置き換えは済んだが、フォルダを書き出せなかった。**ファイルはもう新しい中身** (`written`) で、
    /// 電源が切れると元に戻るかもしれない。
    #[error(
        "{}: the file WAS replaced with the new content, but the folder could not be flushed to disk ({source}): \
         the new content may not survive a power loss. Do not run the command again (it would apply twice); \
         save again to make it durable",
        path.display()
    )]
    NotDurable {
        path: PathBuf,
        written: Identity,
        source: std::io::Error,
    },
    #[error(transparent)]
    Displaced(#[from] Box<Displaced>),
    #[error(transparent)]
    Asset(#[from] AssetError),
    #[error(transparent)]
    Recovery(#[from] recovery::JournalError),
    #[error("this project has no file yet: give a path to save to")]
    NoFileYet,
    #[error(transparent)]
    Encode(serde_json::Error),
}

impl FileError {
    /// 失敗したが、保存先はもう新しい中身になっているなら、その指紋 (書き出しを確かめられなかった、ほかの誰かの版を
    /// 隣によけた)。
    #[must_use]
    pub fn written(&self) -> Option<Identity> {
        match self {
            Self::NotDurable { written, .. } => Some(*written),
            Self::Displaced(displaced) => displaced.written,
            _ => None,
        }
    }
}

/// 保存しているあいだに、ほかの誰か (aoto の排他を守らない書き手) も同じファイルを書いた。どちらの版も消さず、
/// もとの名前に置けなかったほうを `kept` によけた。
#[derive(Debug, thiserror::Error)]
#[error(
    "{}: another program wrote this file at the same moment. Nothing was lost: {}, \
     and another version of it is now {}. Compare the two, then save again",
    path.display(),
    if written.is_some() { "the file holds what aoto saved" } else { "the file does NOT hold what aoto wanted to save" },
    kept.display()
)]
pub struct Displaced {
    pub path: PathBuf,
    /// もとの名前に置けなかった版の、いまの場所。
    pub kept: PathBuf,
    /// あれば、もとの名前にあるのは、この保存が書いた中身。なければ、ほかの誰かの版か、保存する前の版で、この保存は
    /// 何も残していない。
    pub written: Option<Identity>,
    /// もとの名前に、いまある中身。
    pub found: Option<Identity>,
}

/// 競合のあと、どうすればよいか。
fn conflict_hint(path: &Path, found: Option<&Identity>) -> String {
    match found {
        Some(found) => format!(
            "The file there now is {found}. Open it again to see what is there, save to another place, \
             or replace exactly that version on purpose (`aoto --live save {} --overwrite {}`)",
            path.display(),
            found.token()
        ),
        None => "Open the project again, or save to another place".to_owned(),
    }
}

impl FileError {
    pub(crate) fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    /// `path` の読み書きの失敗にする。
    pub fn io_at(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        Self::io(path)
    }

    pub(crate) fn io_at_owned(path: PathBuf) -> impl FnOnce(std::io::Error) -> Self {
        |source| Self::Io { path, source }
    }

    fn format(path: &Path) -> impl FnOnce(FormatError) -> Self + '_ {
        |source| Self::Format {
            path: path.to_owned(),
            source,
        }
    }

    fn invalid(path: &Path) -> impl FnOnce(InvalidFile) -> Self + '_ {
        |source| Self::Invalid {
            path: path.to_owned(),
            source,
        }
    }
}

/// プロジェクトファイルを読む。古い版のファイルは、いまの版まで上げて読む ([`format::decode`])。
/// コマンドでは作れない中身のファイルは断る ([`validation`])。ファイルそのものは書き換えない。
///
/// # Errors
///
/// ファイルが読めないとき、大きすぎるとき、中身が aoto のプロジェクトでないとき、
/// いまの aoto より新しい版のとき、プロジェクトや履歴にコマンドでは作れない値があるとき。
pub fn load(path: &Path) -> Result<Session, FileError> {
    load_identified(&Disk, path).map(|(session, _)| session)
}

/// 上限 ([`MAX_FILE_BYTES`]) を超えるファイルは、中身を読み込む前に断る。
fn read_within_limit(files: &(impl Files + ?Sized), path: &Path) -> Result<String, FileError> {
    let file = files.open_file(path).map_err(FileError::io(path))?;
    read_file_within_limit(file, path)
}

/// 開いてあるファイル `file` を、上限まで読む。`path` は、エラーの文に出すもの。
fn read_file_within_limit(file: std::fs::File, path: &Path) -> Result<String, FileError> {
    let size = |bytes: u64| validation::check_size(bytes).map_err(FileError::invalid(path));
    size(file.metadata().map_err(FileError::io(path))?.len())?;
    // 大きさを確かめたあとで伸びるファイルや、大きさを答えないファイルも上限で止める。
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(FileError::io(path))?;
    size(text.len() as u64)?;
    Ok(text)
}

/// ファイルがなければ空のプロジェクトを返す (CLI のファイルモード用)。
///
/// # Errors
///
/// ファイルはあるのに [`load`] が失敗したとき。
pub fn load_or_default(path: &Path) -> Result<Session, FileError> {
    if path.exists() {
        load(path)
    } else {
        Ok(Session::default())
    }
}

/// プロジェクトファイルを読み、中身の指紋も返す。指紋は、あとで保存するときに「読んだときと同じ中身か」を確かめるのに使う
/// ([`Belief::Holds`])。
///
/// # Errors
///
/// [`load`] と同じ。
pub fn load_identified(
    files: &(impl Files + ?Sized),
    path: &Path,
) -> Result<(Session, Identity), FileError> {
    decode_identified(&read_within_limit(files, path)?, path)
}

fn decode_identified(text: &str, path: &Path) -> Result<(Session, Identity), FileError> {
    let session = format::decode(text).map_err(FileError::format(path))?;
    validation::validate(&session).map_err(FileError::invalid(path))?;
    Ok((session, Identity::of(text.as_bytes())))
}

/// `path` にいまあるファイルの、中身の指紋 (保存が置き換える場所: シンボリックリンクなら、その先)。なければ `None`。
///
/// # Errors
///
/// 読めないとき、ふつうのファイルでないとき。
pub fn identity_at(path: &Path) -> Result<Option<Identity>, FileError> {
    identity_on(&Disk, path)
}

/// [`identity_at`] を、ファイルシステムの操作 (`files`) を決めて行う。
///
/// # Errors
///
/// [`identity_at`] と同じ。
pub fn identity_on(
    files: &(impl Files + ?Sized),
    path: &Path,
) -> Result<Option<Identity>, FileError> {
    save::resolve(files, path)?.identity(files)
}

/// プロジェクトファイルを読み、`change` で書き換え、保存する。ファイルがなければ空のプロジェクトから始める。
///
/// 保存されるのはプロジェクトと履歴だけ。`change` の中で再生のコマンド ([`aoto_core::CommandClass::Runtime`]) を実行しても、
/// ファイルには何も残らない (`aoto_app::execute_on_file` は、ファイルに対する再生のコマンドを、ここへ来る前に断る)。
///
/// 読む前から保存し終えるまで、ファイルを排他する。同じファイルを同時に書き換えようとした別の aoto は、
/// こちらが保存し終えたあとの中身を読む (待つのは [`LOCK_WAIT`] まで)。だから、同時に動いた編集は 1 つずつ順に当たり、
/// どれも消えない。同じ revision を前提にした書き換え ([`Session::dispatch_expecting`]) が 2 つ重なったら、
/// 成功するのは 1 つだけ。
///
/// # Errors
///
/// [`load`] か [`save()`] が失敗したとき、`change` が失敗したとき。`change` が失敗したら、ファイルは書き換えない。
pub fn edit<T, E: From<FileError>>(
    path: &Path,
    change: impl FnOnce(&mut Session) -> Result<T, E>,
) -> Result<T, E> {
    edit_with(&Disk, LOCK_WAIT, path, change)
}

/// [`edit`] を、ファイルシステムの操作 (`files`) と、排他を待つ時間 (`wait`) を決めて行う。
///
/// # Errors
///
/// [`edit`] と同じ。
pub fn edit_with<T, E: From<FileError>>(
    files: &(impl Files + ?Sized),
    wait: Duration,
    path: &Path,
    change: impl FnOnce(&mut Session) -> Result<T, E>,
) -> Result<T, E> {
    let place = save::resolve(files, path)?;
    let lock = save::lock(&place, wait)?;
    // 排他の中で読んだ中身が、書くときの前提。排他を守らない書き手が割り込んでも、黙って上書きしない。
    // 読むのも、書くのと同じ、開いてあるフォルダの同じ名前から。
    let (mut session, belief) = read_believing(&place)?;
    let value = change(&mut session)?;
    write(files, &lock, &place, &session, belief)?;
    Ok(value)
}

fn read_believing(place: &Place) -> Result<(Session, Belief), FileError> {
    let Some((file, _)) = place.open()? else {
        return Ok((Session::default(), Belief::Absent));
    };
    let text = read_file_within_limit(file, place.path())?;
    let (session, identity) = decode_identified(&text, place.path())?;
    Ok((session, Belief::Holds(identity)))
}

/// プロジェクトファイルを、排他せずに読む。長い準備をしてから [`edit_unchanged`] で書くためのもの。返すのは、中身と、
/// そのときの版 (ファイルがなければ、空のプロジェクトと「ない」)。
///
/// # Errors
///
/// [`load`] と同じ。
pub fn read_to_edit(path: &Path) -> Result<(Session, Belief), FileError> {
    read_believing(&save::resolve(&Disk, path)?)
}

/// [`edit_unchanged`] がしたこと。
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Edited<T> {
    /// 書いた。
    Done(T),
    /// 読んだあとで、ほかの誰かが書いた。何もしていない。
    Changed,
    /// ほかの書き手が、決めた時間のうちに排他を手放さなかった。何もしていない。
    Busy,
}

/// ファイルが `belief` ([`read_to_edit`]) の版のままなら、`change` の作った中身を保存する。
///
/// 排他は、版を確かめるところから書き終えるまで。長い準備は、その前に済ませておく。
///
/// 版が変わっていたら、`change` を呼ばない。新しい版に当て直すことも、しない: ファイルは、いまも同じ文書かを言わないので
/// (別のプロジェクトを上書きコピーされても分からない)、準備のときの「トラック 2」が、別のトラックになりうる。
/// 当て直すなら、呼び手が、新しい版を読むところからやり直す。
///
/// # Errors
///
/// 読めない・書けないとき、`change` が失敗したとき。どれでも、ファイルは変わらない ([`FileError::NotDurable`] を除く)。
pub fn edit_unchanged<T, E: From<FileError>>(
    files: &(impl Files + ?Sized),
    wait: Duration,
    path: &Path,
    belief: Belief,
    change: impl FnOnce() -> Result<(Session, T), E>,
) -> Result<Edited<T>, E> {
    let place = save::resolve(files, path)?;
    let lock = match save::lock(&place, wait) {
        Err(FileError::Locked { .. }) => return Ok(Edited::Busy),
        lock => lock?,
    };
    let Some(target) = Target::unchanged(files, &place, belief)? else {
        return Ok(Edited::Changed);
    };
    let (session, value) = change()?;
    let text = encode_within_limit(place.path(), &session)?;
    save::replace(files, &lock, &place, text.as_bytes(), target)?;
    Ok(Edited::Done(value))
}

/// いまの版 ([`CURRENT_VERSION`]) で保存する。返すのは、書いた中身の指紋。
///
/// 壊れない手順で置き換える ([`save`](mod@save) モジュール): 隣に新しく作ったファイルに書き、fsync してから置き換え、
/// フォルダも fsync する。`belief` (いまディスクにあると信じている中身) が違っていたら、何も書かずに断る。
/// ほかの aoto が同じファイルを書き換えているあいだは、それが終わるのを待つ ([`LOCK_WAIT`] まで)。
/// `path` がシンボリックリンクなら、リンクの先を置き換える。
///
/// # Errors
///
/// `path` がファイル名で終わっていないとき、書き込めないとき、[`load`] が読める大きさを超えるとき、
/// ディスクの中身が `belief` と違うとき ([`FileError::Conflict`])、排他を取れないとき ([`FileError::Locked`])。
/// 隣の名前に aoto のものでないものがあるとき ([`FileError::Foreign`])。
/// 元のファイルも、ほかのファイルも、そのまま残る。失敗しても増えうるのは、排他のための `.<ファイル名>.lock` だけ。
/// 例外は [`FileError::NotDurable`]: 置き換えは済んでいて、フォルダの書き出しだけが失敗した。
pub fn save(path: &Path, session: &Session, belief: Belief) -> Result<Identity, FileError> {
    save_with(&Disk, LOCK_WAIT, path, session, belief)
}

/// [`save()`] を、ファイルシステムの操作 (`files`) と、排他を待つ時間 (`wait`) を決めて行う。
///
/// # Errors
///
/// [`save()`] と同じ。
pub fn save_with(
    files: &(impl Files + ?Sized),
    wait: Duration,
    path: &Path,
    session: &Session,
    belief: Belief,
) -> Result<Identity, FileError> {
    save_contents(files, wait, path, &contents(path, session)?, belief)
}

/// [`save_with`] を、先に作っておいた中身で。
///
/// # Errors
///
/// [`save()`] と同じ。
pub fn save_contents(
    files: &(impl Files + ?Sized),
    wait: Duration,
    path: &Path,
    contents: &Contents,
    belief: Belief,
) -> Result<Identity, FileError> {
    let place = save::resolve(files, path)?;
    let lock = save::lock(&place, wait)?;
    let target = Target { belief, seen: None };
    save::replace(files, &lock, &place, contents.text.as_bytes(), target)
}

/// 別のスレッドでする保存 ([`save_unless_cancelled`]) が、途中でやめたか、失敗した。
#[derive(Debug, thiserror::Error)]
pub enum Unsaved {
    /// 名前を付け替える前に、やめると言われた。保存先は変わっていない。
    #[error("the save was cancelled")]
    Cancelled,
    #[error(transparent)]
    File(#[from] FileError),
}

/// [`save_contents`]。ただし、名前を付け替える直前まで、`progress` でやめられる。
///
/// `late` は、同じ文書の前の保存が書こうとして、書けたかどうかまだ分からない中身。保存先にそれがあれば、`belief` と違っても置き換える:
/// この文書の、前の状態なので、誰の変更も消えない。
///
/// # Errors
///
/// [`save()`] と同じ。やめたとき ([`Unsaved::Cancelled`])。
pub fn save_unless_cancelled(
    files: &(impl Files + ?Sized),
    wait: Duration,
    (path, contents): (&Path, &Contents),
    (belief, late): (Belief, &[Identity]),
    progress: &Progress,
) -> Result<Identity, Unsaved> {
    let place = save::resolve(files, path)?;
    let target = Target { belief, seen: None };
    save_at(
        files,
        wait,
        (&place, contents),
        (target, late),
        progress,
        || Ok(()),
    )
}

/// [`save_bringing`]。ただし、[`save_unless_cancelled`] と同じに、名前を付け替える直前までやめられる。写せなかったものは、先に
/// [`assets::Ready::left`] で分かる。
///
/// 順は、音に名前を付ける → プロジェクトファイルを置き換える → 付けた名前を残すと決める。置き換えられなければ、付けた名前を取り下げる。
/// 置き換える前に落ちたら、どこからも使われていない、完全なファイルが残る (`asset-unused` に出て、次の保存はそれを使う)。
///
/// # Errors
///
/// [`save_unless_cancelled`] と [`assets::Ready::commit`] の失敗、[`AssetError::MoreAssets`] (`sounds` は、`contents` が使う音)。
pub fn save_bringing_unless_cancelled<F: Files>(
    files: &(impl Files + ?Sized),
    wait: Duration,
    (path, contents, sounds): (&Path, &Contents, &BTreeSet<Identity>),
    accepted: (Target, &[Identity]),
    ready: assets::Ready<F>,
    progress: &Progress,
) -> Result<Identity, Unsaved> {
    save::check_destination(files, path, None)?;
    if !ready.covers(sounds) {
        return Err(FileError::from(AssetError::MoreAssets).into());
    }
    let place = save::resolve(files, path)?;
    let mut placed = None;
    let saved = save_at(files, wait, (&place, contents), accepted, progress, || {
        placed = Some(ready.place(&place.assets(files)?)?);
        Ok(())
    });
    let landed = match &saved {
        Ok(_) => true,
        Err(Unsaved::File(error)) => error.written().is_some(),
        Err(Unsaved::Cancelled) => false,
    };
    if let Some(mut placed) = placed.filter(|_| landed) {
        placed.keep();
    }
    saved
}

/// `place` を比べて、`before` をしてから、置き換える。
fn save_at(
    files: &(impl Files + ?Sized),
    wait: Duration,
    (place, contents): (&Place, &Contents),
    (Target { belief, seen }, late): (Target, &[Identity]),
    progress: &Progress,
    before: impl FnOnce() -> Result<(), FileError>,
) -> Result<Identity, Unsaved> {
    let going = |done: bool| done.then_some(()).ok_or(Unsaved::Cancelled);
    going(!progress.is_cancelled())?;
    let lock = save::lock(place, wait)?;
    going(!progress.is_cancelled())?;
    let part = progress.part(0);
    let compare =
        |belief, seen| Target::compare(files, place, belief, seen, contents.identity, &part);
    let target = match compare(belief, seen) {
        Err(FileError::Conflict {
            found: Some(own), ..
        }) if late.contains(&own) => compare(Belief::Holds(own), None),
        compared => compared,
    };
    let (target, _) = target?;
    before()?;
    let text = contents.text.as_bytes();
    save::replace_when(files, &lock, place, text, target, || {
        going(progress.commit())
    })
}

/// プロジェクトファイルに書く中身と、その指紋。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    text: String,
    identity: Identity,
}

impl Contents {
    /// 中身の指紋。
    #[must_use]
    pub const fn identity(&self) -> Identity {
        self.identity
    }
}

/// いま `session` を `path` に保存したら、書く中身。ディスクには触らない。
///
/// # Errors
///
/// プロジェクトファイルの上限より大きいとき。
pub fn contents(path: &Path, session: &Session) -> Result<Contents, FileError> {
    let text = encode_within_limit(path, session)?;
    let identity = Identity::of(text.as_bytes());
    Ok(Contents { text, identity })
}

/// `path` にいまあるもののために保存できないと、中身を読まずに分かるなら、断る (排他は取らず、何も変えない)。
///
/// # Errors
///
/// 保存先のフォルダを開けないとき。保存先にあるものが、プロジェクトファイルの上限より大きいとき。
pub fn check_present(files: &(impl Files + ?Sized), path: &Path) -> Result<(), FileError> {
    let place = save::resolve(files, path)?;
    if let Some((_, found)) = place.open()? {
        validation::check_size(found.len()).map_err(FileError::invalid(place.path()))?;
    }
    Ok(())
}

/// いま `session` を `path` に保存したら、書く中身の指紋 ([`prepare_target`] に渡す)。ディスクには触らない。
///
/// # Errors
///
/// 書く中身が、プロジェクトファイルの上限より大きいとき。
pub fn writing(path: &Path, session: &Session) -> Result<Identity, FileError> {
    Ok(contents(path, session)?.identity)
}

/// `path` に、いまファイルがあるか。中身は読まない。分からなければ、あることにする。
#[must_use]
pub fn is_taken(files: &(impl Files + ?Sized), path: &Path) -> bool {
    !matches!(
        save::resolve(files, path).and_then(|place| place.open()),
        Ok(None)
    )
}

/// `path` にあるものを読んで、`belief` と違えば断る。音声ファイルを写す前に行う: 断られる保存は、何も写さない。
///
/// 読むのは、プロジェクトファイルの上限まで。それでも長くかかりうるので、準備 ([`assets::Task`]) の中で行う。
/// `writing` は、書くつもりの中身 (同じものがもうあれば、断らない)。
///
/// # Errors
///
/// ディスクの中身が `belief` と違うとき。読めないとき、大きすぎるとき、やめると言われたとき。
pub fn prepare_target<F: Files>(
    task: &assets::Task<'_, F>,
    path: &Path,
    belief: Belief,
    writing: Identity,
) -> Result<Target, FileError> {
    let place = save::resolve(&task.files, path)?;
    let part = task.progress.part(0);
    let compared = Target::compare(&task.files, &place, belief, None, writing, &part)?;
    Ok(compared.0)
}

/// [`save_with`] と同じ。ただし、プロジェクトファイルを書く前に、写し終えてある音声ファイル `ready`
/// ([`assets::prepare_bring`]) に名前を付ける: 新しい場所のプロジェクトファイルが、まだ届いていないアセットを
/// 指すことはない。返すのは、持っていけなかったもの。
///
/// 書くのは、いまの `session` (`contents` は、その中身)。写しているあいだに編集されていてもよいが、写していないアセットを使うようになっていたら断る。
/// `target` は、準備で保存先を比べた結果 ([`prepare_target`]): そのときのままなら、保存先は読み直さない。
///
/// # Errors
///
/// [`save_with`] と [`assets::Ready::commit`] の失敗、[`AssetError::MoreAssets`]。どれでも、保存先のプロジェクトファイルは
/// 変わらない ([`FileError::NotDurable`] を除く)。`left` には、保存が失敗しても、持っていけなかったものが入る。
pub fn save_bringing<F: Files>(
    files: &(impl Files + ?Sized),
    wait: Duration,
    path: &Path,
    (session, contents): (&Session, &Contents),
    target: Target,
    ready: assets::Ready<F>,
    left: &mut Vec<LeftFile>,
) -> Result<Identity, FileError> {
    save::check_destination(files, path, None)?;
    if !ready.covers(&session.asset_contents()) {
        return Err(AssetError::MoreAssets.into());
    }
    let place = save::resolve(files, path)?;
    let lock = save::lock(&place, wait)?;
    let writing = contents.identity;
    let progress = Progress::default();
    let Target { belief, seen } = target;
    let part = progress.part(0);
    let (target, _) = Target::compare(files, &place, belief, seen, writing, &part)?;
    left.extend_from_slice(ready.left());
    let mut placed = ready.place(&place.assets(files)?)?;
    let saved = save::replace(files, &lock, &place, contents.text.as_bytes(), target);
    // 置き換えられなかったら、付けた名前は、手放すときに取り下げる。
    if saved
        .as_ref()
        .map_or_else(|error| error.written().is_some(), |_| true)
    {
        placed.keep();
    }
    saved
}

/// ファイル `path` のプロジェクトと履歴、`references` のどれからも使われていないアセットを隔離し、
/// 隔離の期限が来たものを消す ([`assets::Survey::purge`])。
///
/// プロジェクトファイルを排他したまま行う: ファイルモードの取り込み (同じ排他の中で、名前を付けて参照を書く) の途中の
/// ファイルに触らない。
///
/// # Errors
///
/// [`assets::Survey::purge`] と同じ。プロジェクトファイルがない・読めないとき (何が使われているか分からない)。
pub fn purge_assets<F: Files, E: From<FileError>>(
    survey: assets::Survey<F>,
    (wait, progress): (Duration, &Progress),
    path: &Path,
    held: &mut Held,
    references: impl FnOnce() -> Result<References, E>,
) -> Result<Unused, E> {
    let place = save::resolve(survey.files(), path)?;
    let _lock = save::lock(&place, wait)?;
    let folder = place.assets(survey.files())?;
    survey.purge(&folder, progress, held, || {
        Ok(with_file(&place, references()?)?)
    })
}

/// `references` に、プロジェクトファイル `path` のプロジェクトと履歴が指すものを足す。
///
/// # Errors
///
/// プロジェクトファイルがない・読めないとき。
pub fn references_of(
    files: &(impl Files + ?Sized),
    path: &Path,
    references: References,
) -> Result<References, FileError> {
    with_file(&save::resolve(files, path)?, references)
}

/// `references` に、`place` にいまあるプロジェクトファイルが指すものを足す。
fn with_file(place: &Place, mut references: References) -> Result<References, FileError> {
    let unknown = |problem: String| {
        AssetError::not_purged(format!(
            "{}: {problem}, so which audio files it uses is unknown",
            place.path().display()
        ))
    };
    let Some((file, _)) = place.open()? else {
        return Err(unknown("the project file is not there".to_owned()).into());
    };
    let read = read_file_within_limit(file, place.path())
        .and_then(|text| decode_identified(&text, place.path()));
    let (session, _) = read.map_err(|error| unknown(format!("it cannot be read ({error})")))?;
    references.keep.extend(session.asset_contents());
    references.needed.extend(used_now(&session));
    Ok(references)
}

/// `session` のプロジェクトが、いま使っているもの (履歴の中のものは含まない)。
#[must_use]
pub fn used_now(session: &Session) -> std::collections::BTreeSet<Identity> {
    let assets = session.project().assets.iter();
    assets.map(|asset| asset.source.content).collect()
}

/// 保存する中身。開き直せない大きさのファイルは作らない。
fn encode_within_limit(path: &Path, session: &Session) -> Result<String, FileError> {
    let text = format::encode(session).map_err(FileError::Encode)?;
    validation::check_size(text.len() as u64).map_err(FileError::invalid(path))?;
    Ok(text)
}

/// 排他を取ったあとの保存。
fn write(
    files: &(impl Files + ?Sized),
    lock: &save::WriteLock,
    place: &Place,
    session: &Session,
    belief: Belief,
) -> Result<Identity, FileError> {
    let text = encode_within_limit(place.path(), session)?;
    let target = Target { belief, seen: None };
    save::replace(files, lock, place, text.as_bytes(), target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aoto_core::{Command, Project};

    /// テストの `edit` が返すエラー (ファイルの失敗も、コマンドの失敗も入る)。
    type AnyError = Box<dyn std::error::Error + Send + Sync>;

    fn temp(name: &str) -> aoto_cases::Held {
        aoto_cases::Folder::new(&format!("file-{name}")).holding("song.aoto")
    }

    #[test]
    fn a_saved_session_loads_back_with_its_undo_history() {
        let path = temp("roundtrip");
        let mut session = Session::demo();
        session
            .dispatch(&Command::TempoSet { bpm: 140.0 })
            .expect("tempo");
        save(&path, &session, Belief::Unchecked).expect("save");
        let mut back = load(&path).expect("load");
        assert_eq!(back, session);
        back.dispatch(&Command::Undo).expect("undo");
        assert_eq!(back.project().tempo_at_start(), 174.0);
    }

    #[test]
    fn saving_replaces_the_file_and_leaves_no_temp_file() {
        let dir = aoto_cases::Folder::new("file-dir");
        let path = dir.join("song.aoto");
        save(&path, &Session::default(), Belief::Unchecked).expect("first");
        save(&path, &Session::demo(), Belief::Unchecked).expect("second");
        // 一覧の順は OS によって違うので、並べてから比べる。
        let names: std::collections::BTreeSet<_> = std::fs::read_dir(&dir)
            .expect("list")
            .flatten()
            .map(|e| e.file_name())
            .collect();
        let names: Vec<_> = names.into_iter().collect();
        let loaded = load(&path).expect("load");
        // 残るのは、プロジェクトファイルと、排他のための lock ファイルだけ (書きかけのファイルは残らない)。
        assert_eq!(names, [".song.aoto.lock", "song.aoto"]);
        assert_eq!(loaded.project(), &Project::demo());
    }

    /// `dir` の下のファイルすべてと、その中身。
    fn listing(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(dir)
            .expect("list")
            .flatten()
            .filter(|entry| entry.path().is_file())
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path()).expect("read"),
                )
            })
            .collect()
    }

    // 独立レビュー (#79): 書きかけを置く名前に別のファイルがあると、保存がその中身を消していた。
    // その名前が保存済みの曲へのハードリンクだと、失敗した別名保存が曲を書き換えた。
    #[test]
    fn writing_never_touches_a_file_that_already_has_the_temporary_name() {
        let dir = aoto_cases::Folder::new("file-collide");
        std::fs::create_dir_all(dir.join("folder.aoto")).expect("dir");
        let song = dir.join("song.aoto");
        let first = format!(".song.aoto.aoto-tmp-{}-0", std::process::id());
        assert_eq!(
            save::temporary_name(std::ffi::OsStr::new("song.aoto"), 0),
            std::ffi::OsString::from(&first),
            "ほかのテスト (aoto-app/tests/execute.rs) も、最初に試す名前がこれだと決めて衝突を作っている"
        );
        std::fs::write(dir.join(&first), "someone else's").expect("occupy");

        // 成功する保存も、`edit` も、その名前のファイルに触らない。書きかけも残さない。
        save(&song, &Session::demo(), Belief::Unchecked).expect("save");
        edit(&song, |session| -> Result<(), AnyError> {
            session.dispatch(&Command::TempoSet { bpm: 120.0 })?;
            Ok(())
        })
        .expect("edit");
        let saved = std::fs::read(&song).expect("read");
        let files = listing(&dir);
        let expected = [
            (".song.aoto.lock".to_owned(), Vec::new()),
            (first.clone(), b"someone else's".to_vec()),
            ("song.aoto".to_owned(), saved.clone()),
        ];
        assert_eq!(files, expected.into());

        // 失敗する保存 (保存先がフォルダ) も同じ。その名前が曲へのハードリンクでも、曲は変わらない。
        let folder = dir.join("folder.aoto");
        let link = dir.join(save::temporary_name(std::ffi::OsStr::new("folder.aoto"), 0));
        std::fs::hard_link(&song, &link).expect("hard link");
        let mut files = listing(&dir);
        let mut changed = load(&song).expect("load");
        changed
            .dispatch(&Command::TempoSet { bpm: 145.0 })
            .expect("tempo");
        save(&folder, &changed, Belief::Unchecked).expect_err("a folder");
        assert_eq!(std::fs::read(&song).expect("read"), saved);
        assert_eq!(std::fs::read(&link).expect("read"), saved);
        // 増えてよいのは、排他のためのファイルだけ。
        files.insert(".folder.aoto.lock".to_owned(), Vec::new());
        assert_eq!(listing(&dir), files);
    }

    #[test]
    fn of_edits_racing_from_the_same_revision_exactly_one_is_saved() {
        const WRITERS: usize = 16;
        let dir = aoto_cases::Folder::new("file-race");
        let path = dir.join("song.aoto");
        save(&path, &Session::demo(), Belief::Unchecked).expect("save");

        for round in 0..5 {
            let expected = load(&path).expect("load").revision();
            let start = std::sync::Barrier::new(WRITERS);
            let results: Vec<Result<aoto_core::ProjectView, String>> =
                std::thread::scope(|scope| {
                    let writers: Vec<_> = (0..WRITERS)
                        .map(|writer| {
                            let (path, start) = (&path, &start);
                            scope.spawn(move || {
                                let command = Command::TrackRename {
                                    track: 1.into(),
                                    name: format!("W{round}-{writer}"),
                                };
                                start.wait();
                                edit(path, |session| -> Result<_, AnyError> {
                                    session.dispatch_expecting(&command, Some(expected))?;
                                    Ok(session.view())
                                })
                                .map_err(|error| error.to_string())
                            })
                        })
                        .collect();
                    writers
                        .into_iter()
                        .map(|writer| writer.join().expect("join"))
                        .collect()
                });
            let won: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
            assert_eq!(won.len(), 1, "{results:?}");
            assert!(results
                .iter()
                .filter_map(|r| r.as_ref().err())
                .all(|error| error.contains("expected revision")));
            assert_eq!(&load(&path).expect("load").view(), won[0]);
        }
    }

    #[test]
    fn an_edit_that_fails_leaves_the_file_alone() {
        let path = temp("edit-fails");
        save(&path, &Session::demo(), Belief::Unchecked).expect("save");
        let before = std::fs::read(&path).expect("read");
        let result = edit(&path, |session| -> Result<(), AnyError> {
            session.dispatch(&Command::TempoSet { bpm: 99.0 })?;
            Err("changed my mind".into())
        });
        let after = std::fs::read(&path).expect("read");
        assert_eq!(result.expect_err("refused").to_string(), "changed my mind");
        assert_eq!(after, before);
    }

    #[test]
    fn a_failed_save_keeps_the_error_readable_and_the_old_file_intact() {
        let folder = aoto_cases::Folder::new("no-dir");
        let missing = folder.join("none/song.aoto");
        let error = save(&missing, &Session::default(), Belief::Unchecked)
            .expect_err("no directory")
            .to_string();
        assert!(error.contains("song.aoto"), "{error}");
    }

    #[test]
    fn files_that_are_not_projects_are_refused() {
        let path = temp("garbage");
        std::fs::write(&path, "not json").expect("write");
        let error = load(&path).expect_err("garbage").to_string();
        assert!(error.contains("not an aoto project"), "{error}");
        assert!(load(&temp("missing")).is_err());
        assert_eq!(
            load_or_default(&temp("missing")).expect("no file"),
            Session::default()
        );
    }
}
