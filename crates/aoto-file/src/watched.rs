//! 本物のディスクに触ったところを、スレッドごとに書き付ける。テストのためだけのもの。
//!
//! 数えるのは、ここより下のない操作 ([`crate::dir`] と [`crate::Disk`]、開いてある書きかけと、保存の排他)。だから、[`crate::Files`] を通さないもの (開いてあるフォルダの中を見る、
//! 押さえを外す) も、値を手放したときに触るもの (書きかけを消す、フォルダを閉じる) も入る。
//!
//! 製品には入らない: feature `watched` がなければ、[`touched`] は空の関数で、書き付けるところも読むところもない
//! (`aoto-harness/tests/shared_features.rs` が、製品の feature を見る)。

#[cfg(feature = "watched")]
mod on {
    use std::cell::RefCell;
    use std::os::fd::{AsFd, BorrowedFd};
    use std::path::{Path, PathBuf};

    /// 触ったところ。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Touch {
        pub what: &'static str,
        /// 触ったフォルダかファイル。分からなければ空。
        pub path: PathBuf,
    }

    thread_local! {
        static SEEN: RefCell<Option<Vec<Touch>>> = const { RefCell::new(None) };
    }

    fn note(what: &'static str, path: impl FnOnce() -> PathBuf) {
        // スレッドの終わりに手放したものは、数えない。
        let _ = SEEN.try_with(|seen| {
            if let Some(seen) = &mut *seen.borrow_mut() {
                let path = path();
                seen.push(Touch { what, path });
            }
        });
    }

    pub(crate) fn touched(what: &'static str, path: &Path) {
        note(what, || path.to_owned());
    }

    pub(crate) fn touched_open(what: &'static str, file: impl AsFd) {
        note(what, || path_of(file.as_fd()).unwrap_or_default());
    }

    #[cfg(target_vendor = "apple")]
    fn path_of(file: BorrowedFd<'_>) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStringExt as _;
        let path = rustix::fs::getpath(file).ok()?;
        Some(std::ffi::OsString::from_vec(path.into_bytes()).into())
    }

    #[cfg(not(target_vendor = "apple"))]
    fn path_of(file: BorrowedFd<'_>) -> Option<PathBuf> {
        use std::os::fd::AsRawFd as _;
        std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()
    }

    /// `during` を実行するあいだに、このスレッドが触ったところ。重ねたら、外側のものにも入る。
    pub fn touches<T>(during: impl FnOnce() -> T) -> (T, Vec<Touch>) {
        let outer = SEEN.replace(Some(Vec::new()));
        let done = during();
        let own = SEEN.take().unwrap_or_default();
        SEEN.set(outer.map(|mut outer| {
            outer.extend(own.iter().cloned());
            outer
        }));
        (done, own)
    }
}

#[cfg(feature = "watched")]
pub(crate) use on::{touched, touched_open};
#[cfg(feature = "watched")]
pub use on::{touches, Touch};

#[cfg(not(feature = "watched"))]
pub(crate) const fn touched(_what: &'static str, _path: &std::path::Path) {}

#[cfg(not(feature = "watched"))]
pub(crate) fn touched_open(_what: &'static str, _file: impl std::os::fd::AsFd) {}
