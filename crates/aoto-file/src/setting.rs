//! プロジェクトの外の、小さい設定ファイル (ライブラリのフォルダ、音のフォルダ)。アプリと CLI のファイルモードが、同じものを読む。
//!
//! ない設定は、ない。読めない・新しい aoto の設定は、断る: 既定に戻すと、利用者が選んだものと違うものを使い、書けば消してしまう。

use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::path::Path;

use serde_json::Value;

use crate::assets::Task;
use crate::save::{lock, replace, resolve, Belief, Target};
use crate::unique::Unique;
use crate::{AssetFolder, FileError, Files};

/// 設定ファイルの長さの上限 (バイト)。
pub(crate) const MAX_SETTING_BYTES: u64 = 1024 * 1024;

/// いま読み書きできる、設定ファイルの版。
const VERSION: u64 = 1;

/// 小さい文字のファイルを読む。`limit` より長ければ、頭だけを読んだことにせず、失敗する。
pub(crate) fn read_short(file: File, limit: u64) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        let problem = format!("it is larger than {limit} bytes");
        return Err(std::io::Error::other(problem));
    }
    String::from_utf8(bytes).map_err(std::io::Error::other)
}

/// `path` が、本当にないか。途中か `path` そのものがリンク切れなら、あるはずのものに届かないだけで、ないのではない。
pub(crate) fn is_absent(path: &Path) -> bool {
    for part in path.ancestors() {
        match std::fs::symlink_metadata(part) {
            // いちばん近い、あるもの。そこまではたどれて、その中に何もない。
            Ok(_) => return part != path && part.is_dir(),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    false
}

/// 印 `format` の設定ファイル `path` の中身。なければ `None`。読めなければ、その理由。
pub(crate) fn read(path: &Path, format: &str) -> Result<Option<Value>, String> {
    let file = match crate::dir::open_to_read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound && is_absent(path) => return Ok(None),
        file => file.map_err(|error| error.to_string())?,
    };
    let text = read_short(file, MAX_SETTING_BYTES).map_err(|error| error.to_string())?;
    let Unique(value) = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    if value.get("format").and_then(Value::as_str) != Some(format) {
        return Err("it is not a setting of aoto".to_owned());
    }
    if value.get("version").and_then(Value::as_u64) != Some(VERSION) {
        return Err("it was written by a newer aoto".to_owned());
    }
    Ok(Some(value))
}

/// 設定ファイル `path` を、排他してから、`change` の返す中身に置き換える。`change` は、排他したあとで読み直す。
/// 入っているフォルダがなければ作る。
///
/// # Errors
///
/// `change` が断ったとき、書けないとき。ファイルは変わらない ([`FileError::NotDurable`] のほかは)。
pub(crate) fn change<F: Files, E: From<FileError>>(
    task: &Task<'_, F>,
    path: &Path,
    format: &str,
    change: impl FnOnce() -> Result<serde_json::Map<String, Value>, E>,
) -> Result<(), E> {
    AssetFolder::at(crate::save::folder(path))?.open_or_make(&task.files)?;
    let place = resolve(path)?;
    let lock = task.patiently(|wait| lock(&place, wait))?;
    let mut value = change()?;
    value.insert("format".to_owned(), format.into());
    value.insert("version".to_owned(), VERSION.into());
    let target = Target {
        belief: Belief::Unchecked,
        seen: None,
    };
    let text = Value::Object(value).to_string();
    replace(&task.files, &lock, &place, text.as_bytes(), target)?;
    Ok(())
}
