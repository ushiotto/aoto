//! 設定ファイルと復旧用の記録の置き場所。

use std::ffi::OsString;
use std::path::PathBuf;

use crate::preferences::Preferences;
use crate::reopening::Memory;

/// 設定ファイルの場所。`AOTO_PREFERENCES` があれば、そのファイル。なければ、利用者の設定フォルダの `preferences.json`。
pub fn preferences_at(config_dir: Option<PathBuf>) -> Preferences {
    std::env::var_os("AOTO_PREFERENCES")
        .map(PathBuf::from)
        .or_else(|| config_dir.map(|dir| dir.join("preferences.json")))
        .map_or_else(Preferences::nowhere, Preferences::at)
}

/// 前回のプロジェクトを覚えるファイルの場所。`AOTO_LAST_PROJECT` があれば、そのファイル。なければ、設定ファイルの隣。
pub fn memory_at(config_dir: Option<PathBuf>) -> Memory {
    Memory::at(memory_from(
        std::env::var_os("AOTO_LAST_PROJECT"),
        std::env::var_os("AOTO_PREFERENCES"),
        config_dir,
    ))
}

pub fn memory_from(
    chosen: Option<OsString>,
    preferences: Option<OsString>,
    config_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    const NAME: &str = "last-project.json";
    chosen
        .map(PathBuf::from)
        .or_else(|| preferences.map(|file| PathBuf::from(file).with_file_name(NAME)))
        .or_else(|| config_dir.map(|dir| dir.join(NAME)))
}

/// 復旧用の記録を置くフォルダ: アプリの状態を置く場所の下 (プロジェクトファイルの隣ではない)。
/// `AOTO_RECOVERY` (aoto の記録だけを置くフォルダ) で上書きできる。決められなければ、その理由。
pub fn recovery_dir() -> Result<PathBuf, String> {
    recovery_dir_from(std::env::var_os("AOTO_RECOVERY"), std::env::var_os("HOME"))
}

pub fn recovery_dir_from(
    chosen: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, String> {
    let absolute = |name: &str, value: OsString| {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            Ok(path)
        } else {
            Err(format!(
                "{name} is \"{}\", which is not an absolute path",
                path.display()
            ))
        }
    };
    match (chosen, home) {
        (Some(chosen), _) => absolute("AOTO_RECOVERY", chosen),
        (None, Some(home)) => Ok(absolute("HOME", home)?
            .join("Library/Application Support/dev.aoto.app/recovery")),
        (None, None) => Err(
            "HOME is not set, so there is no place for the recovery folder (set AOTO_RECOVERY to choose one)"
                .to_owned(),
        ),
    }
}
