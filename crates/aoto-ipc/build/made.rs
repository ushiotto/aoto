//! 渡るものの形が、最後に変わった日時。指紋には順番がないので、どちらが古いかは、これで決める。

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// `folder` の `files` が最後に変わった日時 (1970 年からの秒)。コミットしていない変更があれば、`now`。
///
/// 分からなければ `None`: git がない、git の管理の外 (配られたソースの書庫)、履歴の浅い写し (最後に変えたコミットが、
/// 履歴の端のものに見える)。違う日時を言うより、分からないほうがよい。
pub fn made(folder: &Path, files: &BTreeSet<String>, now: u64) -> Option<u64> {
    let git = |arguments: &[&str], files: &BTreeSet<String>| {
        let mut git = Command::new("git");
        // フックの中のビルドでは、git が、コミットしているリポジトリを指す変数を渡してくる。
        for own in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            git.env_remove(own);
        }
        // 見るだけ: ほかで動いている git の、索引の錠を取らない。
        let git = git.env("GIT_OPTIONAL_LOCKS", "0").current_dir(folder);
        let done = git.args(arguments).arg("--").args(files).output().ok()?;
        let said = String::from_utf8(done.stdout).ok()?;
        done.status.success().then(|| said.trim().to_owned())
    };
    let nothing = BTreeSet::new();
    let shallow = git(&["rev-parse", "--is-shallow-repository"], &nothing)?;
    if shallow.lines().next() != Some("false") || git(&["ls-files"], files)?.is_empty() {
        return None;
    }
    if git(&["status", "--porcelain"], files)?.is_empty() {
        git(&["log", "-1", "--format=%ct"], files)?.parse().ok()
    } else {
        Some(now)
    }
}
