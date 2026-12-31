//! アプリの設定フォルダに置く、利用者だけが読み書きできるファイルの書き方。
//!
//! - **途中で切れても、前の中身が残る。** 隣に新しく作ったファイルに書き、ディスクまで届けて (`sync_all`) から置き換え、
//!   フォルダもディスクまで届ける。
//! - **0600。** 書きかけのファイルは、作るときから 0600 で、必ず新しく作る (既にあるものを開かない: 誰かが置いたリンクの先を
//!   切り詰めない)。消すのは、自分で作った書きかけだけ。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// 書きかけのファイルの名前を、いくつまで試すか (`.<名前>.<プロセス番号>.<0 から>.tmp`)。
pub const TEMPORARY_NAMES: usize = 8;

/// `path` の中身を `text` に置き換える。戻ったときには、ディスクまで届いている。途中で失敗しても、前のファイルは残る。
///
/// 書きかけの名前に、すでに何かがあれば (前に落ちたときの残りか、ほかの誰かが置いたリンク)、それには触らず、別の名前を試す。
///
/// # Errors
///
/// フォルダを作れない、書きかけの名前がどれもふさがっている、書けない、置き換えられないとき。
pub fn replace(path: &Path, text: &[u8]) -> io::Result<()> {
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty());
    if let Some(folder) = folder {
        fs::create_dir_all(folder)?;
    }
    let (temporary, file) = create_beside(path)?;
    let written = write_through(file, text).and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        // 置き換えられなかった書きかけ (ここで作ったもの) は、残さない。
        let _ = fs::remove_file(&temporary);
    }
    written?;
    // 置き換えたことを、フォルダごとディスクまで届ける。
    File::open(folder.unwrap_or_else(|| Path::new(".")))?.sync_all()
}

/// `path` の隣に、書きかけのファイルを新しく作る。利用者だけが読み書きできる (作るときから 0600)。
/// 同じ名前のものが既にあれば、開かずに、次の名前を試す ([`TEMPORARY_NAMES`] 個まで)。
fn create_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut taken = None;
    for n in 0..TEMPORARY_NAMES {
        let temporary = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
        match options.open(&temporary) {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => taken = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(taken.unwrap_or_else(|| io::ErrorKind::AlreadyExists.into()))
}

/// `text` を `file` に書いて、ディスクまで届ける。
fn write_through(mut file: File, text: &[u8]) -> io::Result<()> {
    file.write_all(text)?;
    file.sync_all()
}
