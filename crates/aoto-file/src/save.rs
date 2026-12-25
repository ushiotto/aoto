//! ファイルを、壊さずに置き換える。プロジェクトファイルの保存 ([`crate::save`]、[`crate::edit`]) と、
//! 復旧用の記録 ([`crate::recovery`]) が、同じ手順を使う。
//!
//! 手順は、この順に進む ([`replace`])。
//!
//! 1. 隣の `.<ファイル名>.lock` を排他する ([`lock`])。待つ時間には上限がある。
//! 2. いまディスクにある中身を、呼び手が信じている中身 ([`Belief`]) と比べる。違えば、何も書かずに断る。
//! 3. 止まった書き手が残した書きかけを片付ける (下の「書きかけ」)。
//! 4. 同じフォルダに、新しい名前のファイルを作る (`.<ファイル名>.<pid>.tmp`)。もとのファイルの権限を写す。
//! 5. 中身を書き、**ファイルを fsync する**。
//! 6. もとの名前に置き換える (rename)。ここまで、もとのファイルは 1 バイトも変わっていない。
//! 7. **フォルダを fsync する** (置き換えたことを残す)。
//!
//! どこで止まっても (プロセスが落ちても、電源が切れても)、もとの名前にあるのは、もとの中身の全部か、
//! 新しい中身の全部のどちらか。5 より前に置き換えないので、置き換えたあとの名前が、書き終えていない中身を指すことはない。
//!
//! # シンボリックリンク
//!
//! 保存先がシンボリックリンクなら、リンクではなく、**リンクの先のファイル**を置き換える ([`resolve`])。
//! リンクは残り、排他も書きかけも、リンクの先のフォルダで行う。たどるのは保存 1 回につき 1 度だけで、
//! 比べるのも書くのも、そのとき決めた 1 つの場所に対して。
//!
//! # 書きかけ
//!
//! 書きかけのファイルは、排他を持っているあいだだけ存在する。作ったら、その名前と i ノードを lock ファイルに書き、
//! 置き換えるか消したら、lock ファイルを空に戻す。だから、排他を取れたのに lock ファイルに名前が残っていたら、
//! それは途中で止まった書き手のもの (生きている書き手は、排他を持っている)。次の書き手が、名前と i ノードの両方が
//! 合うときだけ消す。lock ファイルに書かれていないファイルには、同じ名前の形でも触らない。
//!
//! # 失敗を差し込む
//!
//! ファイルシステムに触る操作は [`Files`] を通る。ふだんは [`Disk`]。テストは、決めた操作の前後で失敗する・
//! 止まる実装を渡して、どの段で止まっても上の約束が守られることを確かめる (`tests/durable.rs`)。

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{FileError, Identity};

/// 保存がファイルシステムに頼む操作。
///
/// ふだんの実装は [`Disk`]。テストは、これを包んで、決めた操作で失敗する・止まる実装を作る。
pub trait Files {
    /// `path` に、新しいファイルを作る。その名前にもうファイルがあれば失敗する (`AlreadyExists`)。
    ///
    /// # Errors
    ///
    /// 作れないとき。
    fn create(&self, path: &Path) -> std::io::Result<File>;

    /// `bytes` をすべて書く。
    ///
    /// # Errors
    ///
    /// 書ききれないとき (ディスクがいっぱいなど)。
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()>;

    /// ファイルの中身を、ディスクに届くまで書き出す (fsync)。
    ///
    /// # Errors
    ///
    /// 書き出せないとき。
    fn sync(&self, file: &File) -> std::io::Result<()>;

    /// `from` を `to` という名前にする。`to` にファイルがあれば、置き換える。
    ///
    /// # Errors
    ///
    /// 置き換えられないとき。
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()>;

    /// フォルダ `dir` の中の名前の変更を、ディスクに届くまで書き出す (フォルダの fsync)。
    ///
    /// # Errors
    ///
    /// 書き出せないとき。
    fn sync_dir(&self, dir: &Path) -> std::io::Result<()>;

    /// ファイルを消す。
    ///
    /// # Errors
    ///
    /// 消せないとき。
    fn remove(&self, path: &Path) -> std::io::Result<()>;
}

/// 本物のファイルシステム。
#[derive(Debug, Clone, Copy, Default)]
pub struct Disk;

impl Files for Disk {
    fn create(&self, path: &Path) -> std::io::Result<File> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
    }

    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        file.write_all(bytes)
    }

    fn sync(&self, file: &File) -> std::io::Result<()> {
        file.sync_all()
    }

    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::rename(from, to)
    }

    fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
        File::open(dir)?.sync_all()
    }

    fn remove(&self, path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }
}

/// 保存する側が、いまディスクにあると信じている中身。保存は、排他の中でこれを確かめてから書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Belief {
    /// その場所に、ファイルはない (新しい場所への保存)。
    Absent,
    /// その場所に、この中身のファイルがある (読んだとき・前に保存したときの指紋)。
    Holds(Identity),
    /// 確かめない。何があっても置き換える (「それでも上書きする」と明示されたときだけ)。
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

/// lock ファイルに書く、書きかけの記録の長さの上限。
const NOTE_BYTES: u64 = 4096;

/// `path` と同じフォルダの、`.<ファイル名><suffix>`。
pub(crate) fn sibling(path: &Path, suffix: &str) -> Result<PathBuf, FileError> {
    let name = path.file_name().ok_or_else(|| FileError::NotAFileName {
        path: path.to_owned(),
    })?;
    let mut hidden = std::ffi::OsString::from(".");
    hidden.push(name);
    hidden.push(suffix);
    Ok(path.with_file_name(hidden))
}

/// 書きかけを置く、`attempt` 番めの名前 (`path` と同じフォルダ。置き換えは同じフォルダの中でしかできない)。
pub(crate) fn temporary_sibling(path: &Path, attempt: u32) -> Result<PathBuf, FileError> {
    let pid = std::process::id();
    if attempt == 0 {
        sibling(path, &format!(".{pid}.tmp"))
    } else {
        sibling(path, &format!(".{pid}.{attempt}.tmp"))
    }
}

/// `path` が入っているフォルダ。
fn folder(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// シンボリックリンクを、いくつまでたどるか (輪になったリンクで止まらないため)。
const LINKS: usize = 32;

/// 保存が実際に置き換える場所: `path` がシンボリックリンクなら、その先 (リンクの先がまだなくても決まる)。
///
/// # Errors
///
/// リンクが読めないとき、リンクが輪になっているとき。
pub fn resolve(path: &Path) -> Result<PathBuf, FileError> {
    let mut target = path.to_owned();
    for _ in 0..LINKS {
        match std::fs::symlink_metadata(&target) {
            Ok(found) if found.file_type().is_symlink() => {
                let to = std::fs::read_link(&target).map_err(FileError::io(&target))?;
                target = folder(&target).join(to);
            }
            _ => return Ok(target),
        }
    }
    Err(FileError::io(path)(std::io::Error::other(
        "too many levels of symbolic links",
    )))
}

/// `target` のプロジェクトファイルを書き換える権利。持っているあいだ、ほかの aoto (別のプロセスも) は
/// 同じファイルを書き換えられない。手放す (drop する) と、待っていた 1 つが進む。
///
/// 排他は、隣に置く `.<ファイル名>.lock` に対して掛ける。プロジェクトファイルそのものは保存のたびに
/// 別のファイルで置き換わるので、掛ける相手にできない。lock ファイルは消さずに残す
/// (消すと、消す前に開いたプロセスと、消したあとに作ったプロセスが、別々のファイルに掛けてしまう)。
#[derive(Debug)]
pub struct WriteLock {
    file: File,
}

/// lock ファイルに書く、書きかけの記録。
#[derive(Debug, Serialize, Deserialize)]
struct Note {
    /// 書きかけのファイル名 (lock ファイルと同じフォルダ)。
    temporary: String,
    device: u64,
    inode: u64,
}

impl WriteLock {
    fn read_note(&mut self) -> std::io::Result<Vec<u8>> {
        self.file.rewind()?;
        let mut text = Vec::new();
        (&self.file).take(NOTE_BYTES).read_to_end(&mut text)?;
        Ok(text)
    }

    fn write_note(&mut self, text: &[u8]) -> std::io::Result<()> {
        self.file.set_len(0)?;
        self.file.rewind()?;
        self.file.write_all(text)
    }

    /// 書きかけを作ったことを書き留める。
    fn note(&mut self, temporary: &Path, file: &File) -> std::io::Result<()> {
        let found = file.metadata()?;
        let note = Note {
            temporary: temporary
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            device: found.dev(),
            inode: found.ino(),
        };
        self.write_note(&serde_json::to_vec(&note).map_err(std::io::Error::other)?)
    }

    /// 止まった書き手が残した書きかけを消す。消すのは、lock ファイルに書き留めてあって、
    /// 名前も i ノードも合うファイルだけ。片付けの失敗は、保存の失敗にしない (書きかけが残るだけ)。
    fn sweep(&mut self, files: &impl Files, target: &Path) {
        let Ok(text) = self.read_note() else { return };
        if text.is_empty() {
            return;
        }
        if let Ok(note) = serde_json::from_slice::<Note>(&text) {
            let ours = sibling(target, "")
                .ok()
                .and_then(|prefix| Some(prefix.file_name()?.to_string_lossy().into_owned()))
                .is_some_and(|prefix| {
                    note.temporary.starts_with(&format!("{prefix}."))
                        && Path::new(&note.temporary).extension() == Some(OsStr::new("tmp"))
                        && !note.temporary.contains('/')
                });
            let left = target.with_file_name(&note.temporary);
            let same = std::fs::symlink_metadata(&left).is_ok_and(|found| {
                found.is_file() && found.dev() == note.device && found.ino() == note.inode
            });
            if ours && same && files.remove(&left).is_err() {
                // 消せなかった。記録を残して、次の書き手に任せる。
                return;
            }
        }
        let _ = self.write_note(b"");
    }
}

/// `target` を書き換える権利を取る。ほかの書き手が持っていれば、`wait` まで待つ。
///
/// # Errors
///
/// lock ファイルを作れないとき、`wait` のあいだ待っても取れないとき ([`FileError::Locked`])。
pub(crate) fn lock(target: &Path, wait: Duration) -> Result<WriteLock, FileError> {
    let lock_path = sibling(target, ".lock")?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(FileError::io(&lock_path))?;
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(WriteLock { file }),
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(error)) => {
                return Err(FileError::io(&lock_path)(error));
            }
        }
        if started.elapsed() >= wait {
            return Err(FileError::Locked {
                path: target.to_owned(),
                waited: wait,
            });
        }
        std::thread::sleep(LOCK_POLL);
    }
}

/// 書きかけを置くファイルを、`target` の隣に新しく作る。すでにある名前は使わず、別の名前を試す。
/// だから、返したファイルはこの呼び出しが作ったもので、ほかの誰のものでもない。
fn create_temporary(files: &impl Files, target: &Path) -> Result<(PathBuf, File), FileError> {
    let mut taken = None;
    for attempt in 0..TEMPORARY_ATTEMPTS {
        let temporary = temporary_sibling(target, attempt)?;
        match files.create(&temporary) {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => taken = Some(error),
            Err(error) => return Err(FileError::io(target)(error)),
        }
    }
    let error = taken.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into());
    Err(FileError::io(target)(error))
}

/// もとのファイルの権限。ファイルがなければ `None`。
/// 書き込めないファイル (読み取り専用にしてある) は、置き換えずに断る。
fn permissions_to_keep(target: &Path) -> std::io::Result<Option<std::fs::Permissions>> {
    let found = match std::fs::metadata(target) {
        Ok(found) => found,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    std::fs::OpenOptions::new().write(true).open(target)?;
    Ok(Some(found.permissions()))
}

/// 排他を持ったまま、`target` の中身を `bytes` に置き換える (モジュールの先頭の 2 〜 7)。返すのは、書いた中身の指紋。
///
/// # Errors
///
/// ディスクの中身が `belief` と違うとき ([`FileError::Conflict`])、書けないとき ([`FileError::Io`])。
/// どちらも、`target` は 1 バイトも変わらず、この呼び出しが作った書きかけも残らない。
/// 置き換えたあとでフォルダを書き出せなかったとき ([`FileError::NotDurable`]) だけは、`target` はもう新しい中身になっている。
pub(crate) fn replace(
    files: &impl Files,
    lock: &mut WriteLock,
    target: &Path,
    bytes: &[u8],
    belief: Belief,
) -> Result<Identity, FileError> {
    let writing = Identity::of(bytes);
    let found = Identity::of_file(target).map_err(FileError::io(target))?;
    belief
        .check(found, writing)
        .map_err(|reason| FileError::Conflict {
            path: target.to_owned(),
            reason,
        })?;
    let permissions = permissions_to_keep(target).map_err(FileError::io(target))?;
    lock.sweep(files, target);
    let (temporary, mut file) = create_temporary(files, target)?;
    let written = (|| {
        lock.note(&temporary, &file)?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        files.write(&mut file, bytes)?;
        files.sync(&file)
    })();
    drop(file);
    if let Err(error) = written.and_then(|()| files.rename(&temporary, target)) {
        // 書きかけが確かに消えたときだけ、記録も消す (消せなければ、次の書き手が片付ける)。
        if files.remove(&temporary).is_ok() {
            let _ = lock.write_note(b"");
        }
        return Err(FileError::io(target)(error));
    }
    let _ = lock.write_note(b"");
    files
        .sync_dir(folder(target))
        .map_err(|source| FileError::NotDurable {
            path: target.to_owned(),
            source,
        })?;
    Ok(writing)
}
