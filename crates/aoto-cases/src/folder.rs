//! テスト 1 つだけのフォルダ ([`Folder`])。

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// 1 なら、テストのフォルダを消さずに残す。落ちたテストが何を書いたかを見るときに使う。
pub const KEEP: &str = "AOTO_KEEP_FOLDERS";

/// テスト 1 つだけの、空のフォルダ。持っているあいだだけあり、テストが途中で落ちても、手放すときに中身ごと消える。
///
/// 名前は呼ぶたびに違うので、並んで動くテストも、前の実行の残りも、混ざらない。[`Path`] として使える。
/// `Folder::new("x").join("y")` と続けて書くと、その場で手放して、フォルダが消える。いちど変数に入れて持つ。
#[derive(Debug)]
#[must_use = "持っていないと、すぐに消える"]
pub struct Folder(PathBuf);

impl Folder {
    /// `name` は、残したときに、どのテストのものかが分かる名前。
    ///
    /// # Panics
    ///
    /// 作れないとき。
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        #[expect(
            clippy::disallowed_methods,
            reason = "テストのフォルダを作る、ただ 1 つの場所"
        )]
        let temp = std::env::temp_dir();
        let dir = temp.join(format!("aoto-{name}-{}-{own}", std::process::id()));
        // 前に同じ番号だったプロセスが、消せずに終わった残り。
        let _ = std::fs::remove_dir_all(&dir);
        #[expect(clippy::expect_used, reason = "作れなければ、テストは始められない")]
        std::fs::create_dir_all(&dir).expect("a folder for the test");
        Self(dir)
    }

    /// 同じフォルダを、リンクのない本当の名前で持つ (macOS の一時フォルダは、リンクの先にある)。
    ///
    /// # Panics
    ///
    /// 名前を調べられないとき。
    pub fn real(mut self) -> Self {
        #[expect(clippy::expect_used, reason = "作ったばかりのフォルダ")]
        let real = std::fs::canonicalize(&self.0).expect("the folder is there");
        self.0 = real;
        self
    }
}

impl Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Folder {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if !std::env::var_os(KEEP).is_some_and(|keep| keep == "1") {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Folder;

    #[test]
    fn a_folder_is_new_each_time_and_gone_afterwards_even_after_a_panic() {
        let (one, other) = (Folder::new("own"), Folder::new("own"));
        assert_ne!(&*one, &*other);
        assert_eq!(std::fs::read_dir(&one).expect("list").count(), 0);
        std::fs::write(one.join("left"), "a file").expect("write");
        let path = one.to_path_buf();
        let broken = std::thread::spawn(move || {
            let _held = one;
            panic!("on purpose");
        });
        broken.join().expect_err("it broke");
        assert!(!path.exists());
        assert!(other.is_dir());
    }

    #[test]
    fn the_real_name_is_the_same_folder() {
        let folder = Folder::new("real");
        std::fs::write(folder.join("a"), "a").expect("write");
        let real = folder.real();
        assert_eq!(std::fs::canonicalize(&real).expect("there"), &*real);
        assert!(real.join("a").exists());
    }
}
