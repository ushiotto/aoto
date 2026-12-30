//! 頼んだ人が名指しした、aoto のものではない小さなファイルを、丸ごと読む。

use std::io::Read as _;
use std::path::Path;

use crate::{AssetError, FileError, Progress};

/// 1 度に読む大きさ。やめると言われたかを、このたびに見る。
const BLOCK: u64 = 256 * 1024;

/// `path` の中身。`most` バイトより大きければ、読む前に断る (読んでいるあいだに伸びても、`most` より多くは持たない)。
/// 音声ファイルの取り込みと同じく、リンクはたどり、ふつうのファイルだけを読む。
///
/// # Errors
///
/// 開けない・読めない・ふつうのファイルではない・大きすぎる・やめたとき。
pub fn read_whole(path: &Path, most: u64, progress: &Progress) -> Result<Vec<u8>, FileError> {
    let file = crate::dir::open_to_read(path).map_err(FileError::io(path))?;
    let found = file.metadata().map_err(FileError::io(path))?;
    if !found.is_file() {
        let path = path.to_owned();
        return Err(AssetError::NotAFile { path }.into());
    }
    let too_large = |bytes| {
        let path = path.to_owned();
        FileError::from(AssetError::OverLimit { path, bytes, most })
    };
    if found.len() > most {
        return Err(too_large(found.len()));
    }
    let mut content = Vec::new();
    loop {
        if progress.is_cancelled() {
            let source = std::io::Error::other("cancelled");
            return Err(FileError::io(path)(source));
        }
        let read = (&file).take(BLOCK).read_to_end(&mut content);
        let read = read.map_err(FileError::io(path))?;
        progress.answer();
        let bytes = u64::try_from(content.len()).unwrap_or(u64::MAX);
        if bytes > most {
            return Err(too_large(bytes));
        }
        if read == 0 {
            return Ok(content);
        }
    }
}
