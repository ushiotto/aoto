//! アプリの錠の中で、利用者のドライブに触ったところ ([`Locked`])。

use std::path::{Path, PathBuf};

use aoto_file::watched::{touches, Touch};

/// 錠の中で進むところを包んで、触ったところを返す。数え方は [`aoto_file::watched`]: 開いてあるフォルダやファイルに触るのも、手放したときに
/// 触るのも入る。このスレッドのものだけ。
pub struct Locked {
    own: Vec<PathBuf>,
}

impl Locked {
    /// もうあるフォルダ `own` (aoto 自身の復旧用のフォルダ。利用者のドライブにはない) の中は、数えない。リンクをたどったパスでも。
    #[must_use]
    pub fn sparing(own: &Path) -> Self {
        let real = std::fs::canonicalize(own);
        Self {
            own: real.into_iter().chain([own.to_owned()]).collect(),
        }
    }

    /// 錠の中で、`during` を進める。
    pub fn run<T>(&self, during: impl FnOnce() -> T) -> (T, Vec<Touch>) {
        let (done, mut seen) = touches(during);
        seen.retain(|touch| !self.own.iter().any(|own| touch.path.starts_with(own)));
        (done, seen)
    }
}
