//! 開いている文書が、アセットのフォルダを押さえておくこと。片付けは、ほかの誰も押さえていないときだけ、独り占めして進む。

use std::sync::Arc;
use std::time::Duration;

use super::{AssetError, AssetFolder};
use crate::dir::{Dir, Taken};
use crate::{FileError, Files};

/// 開いている文書の、アセットのフォルダを共有で押さえておくもの。
///
/// 掛ける相手は、開いたフォルダそのもの (`flock`)。ファイルは増えない。持っているあいだ、ほかの aoto の片付けは進まない。
#[derive(Debug, Default)]
pub struct Held {
    dir: Option<Arc<Dir>>,
    /// 押さえられなかった理由 (ほかの aoto が片付けている最中、排他のできないファイルシステム)。
    problem: Option<String>,
}

/// 手放したら、すぐに、ほかの誰かの片付けが進める ([`crate::dir::Locked`] と同じわけ)。
impl Drop for Held {
    fn drop(&mut self) {
        if let Some(dir) = &self.dir {
            dir.unlock();
        }
    }
}

impl Held {
    /// `folder` を押さえる。もう押さえてあるなら、何もしない。まだないフォルダなら、何も押さえない。
    /// 待たない。押さえられなければ、次に呼ばれたときにまた試す。
    pub fn follow(&mut self, files: &(impl Files + ?Sized), folder: &AssetFolder) {
        let _ = self.take(files, folder);
    }

    /// 押さえているか。
    pub(super) const fn holds(&self) -> bool {
        self.dir.is_some()
    }

    /// 何も押さえない。
    pub fn release(&mut self) {
        *self = Self::default();
    }

    /// [`Held::follow`] と同じ。返すのは、ほかの誰かが片付けている最中でないか。
    fn take(&mut self, files: &(impl Files + ?Sized), folder: &AssetFolder) -> bool {
        let Ok(Some(dir)) = folder.open(files) else {
            self.release();
            return true;
        };
        self.take_open(&Arc::new(dir))
    }

    /// 開いてあるフォルダ `dir` を押さえる。もう押さえてあるなら、何もしない。返すのは、ほかの誰かが片付けている最中でないか。
    pub(super) fn take_open(&mut self, dir: &Arc<Dir>) -> bool {
        if self.dir.as_ref().is_some_and(|held| held.is_same(dir)) {
            return true;
        }
        let (dir, problem, free) = match dir.share() {
            Ok(Taken::Yes) => (Some(Arc::clone(dir)), None, true),
            Ok(Taken::Busy) => (None, Some("another aoto is clearing it".to_owned()), false),
            Err(error) => (None, Some(cannot_lock(&error)), true),
        };
        *self = Self { dir, problem };
        free
    }

    /// 書く前に押さえる。片付けの最中なら、`wait` まで待つ: 写し終えたばかりのものを、片付けられないように。
    pub(super) fn before_writing(
        &mut self,
        files: &(impl Files + ?Sized),
        folder: &AssetFolder,
        wait: Duration,
    ) -> Result<(), FileError> {
        let started = std::time::Instant::now();
        while !self.take(files, folder) {
            if started.elapsed() >= wait {
                return Err(FileError::Locked {
                    path: folder.path(),
                    waited: wait,
                });
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }

    /// ほかの誰も押さえていないと確かめて、独り占めする。返したものを手放すと、共有に戻る。
    pub(super) fn exclusively(
        &mut self,
        files: &(impl Files + ?Sized),
        folder: &AssetFolder,
    ) -> Result<Exclusive<'_>, AssetError> {
        self.take(files, folder);
        let path = folder.path();
        let refuse = |why: &str| AssetError::not_purged(format!("{}: {why}", path.display()));
        let problem = self.problem.as_deref();
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| refuse(problem.unwrap_or("it cannot be opened")))?;
        match why_not_alone(dir.claim()) {
            None => Ok(Exclusive(dir)),
            Some(why) => Err(refuse(&why)),
        }
    }
}

/// 独り占めを試した結果 `taken` から、独り占めできたと言えない理由。
fn why_not_alone(taken: std::io::Result<Taken>) -> Option<String> {
    match taken {
        Ok(Taken::Yes) => None,
        Ok(Taken::Busy) => Some(
            "another aoto has this project open, and may use files that this one cannot see. \
             Close it there first"
                .to_owned(),
        ),
        Err(error) => Some(cannot_lock(&error)),
    }
}

fn cannot_lock(error: &std::io::Error) -> String {
    format!(
        "this file system cannot lock a folder ({error}), so whether another aoto uses it is unknown"
    )
}

/// 独り占めしているフォルダ。
pub(super) struct Exclusive<'a>(&'a Dir);

impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        let _ = self.0.share();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 排他できないファイルシステムでは、ほかの誰かが使っていても分からない。独り占めできたことにしない。
    #[test]
    fn a_folder_that_cannot_be_locked_is_never_taken_for_free() {
        assert_eq!(why_not_alone(Ok(Taken::Yes)), None);
        let busy = why_not_alone(Ok(Taken::Busy)).expect("a reason");
        assert!(busy.contains("another aoto"), "{busy}");
        let unsupported = why_not_alone(Err(std::io::ErrorKind::Unsupported.into()));
        let unsupported = unsupported.expect("a reason");
        assert!(unsupported.contains("cannot lock"), "{unsupported}");
    }

    /// 子プロセスが写しをまだ持っていても、文書を閉じたら、すぐに片付けられる (#462)。
    #[test]
    fn a_folder_let_go_is_free_even_while_a_child_still_holds_a_copy() {
        let dir = aoto_cases::Folder::new("held-child");
        std::fs::create_dir_all(dir.join("song.aoto.assets")).expect("dir");
        let folder = AssetFolder::of_project(&crate::Disk, &dir.join("song.aoto")).expect("folder");
        let (mut open, mut other) = (Held::default(), Held::default());
        open.follow(&crate::Disk, &folder);
        let copy = open.dir.as_ref().expect("held").copy_of_a_child();
        assert!(
            other.exclusively(&crate::Disk, &folder).is_err(),
            "開いているあいだは、だめ"
        );
        open.release();
        assert!(
            other.exclusively(&crate::Disk, &folder).is_ok(),
            "手放したら、すぐ"
        );
        drop(copy);
    }
}
