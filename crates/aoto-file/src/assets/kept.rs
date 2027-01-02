//! 文書の行き先 1 つの、音声ファイルのフォルダを、開いたまま持つところ ([`Kept`])。
//!
//! 開くことは、答えないドライブでは返らない。だから、ふだんの依頼は開かず、開き直して比べるのは、答えを取り出すとき ([`Kept::look`]。
//! 呼ぶ側の錠の外) にする。文書の行き先が替わったら、新しいものを作る: 遅れて終わった前の行き先の見直しが、新しいものを書き換えることはない。
//!
//! 錠は 2 つ。`now` は、入れ替えるあいだだけ持つ (ディスクには触らない)。`held` は、押さえ (`flock`) を動かすあいだ持つ: 片付けも、見直しも、
//! ここを通るので、自分の見直しを、ほかの aoto と取り違えない。取る順は `held` が先。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use super::{AssetFolder, Held, Looking};
use crate::{FileError, Files};

/// 開いて見えたフォルダ。
#[derive(Debug)]
pub struct Seen {
    path: Option<PathBuf>,
    inside: Looking,
}

impl Seen {
    fn of(files: &(impl Files + ?Sized), folder: Result<AssetFolder, FileError>) -> Self {
        match folder {
            Ok(folder) => Self {
                path: Some(folder.path()),
                inside: folder.look_inside(files),
            },
            Err(error) => Self {
                path: None,
                inside: Looking(Err(error)),
            },
        }
    }

    /// 人に見せるパス。場所も決められなければ `None`。
    #[must_use]
    pub const fn path(&self) -> Option<&PathBuf> {
        self.path.as_ref()
    }

    #[must_use]
    pub const fn inside(&self) -> &Looking {
        &self.inside
    }
}

/// いま持っているもの。
#[derive(Debug)]
struct Now {
    seen: Arc<Seen>,
    /// 入れ替えるたびに 1 増える。
    turn: u64,
}

/// 行き先 1 つの、開いたままのフォルダと、その押さえ。
#[derive(Debug)]
pub struct Kept {
    now: Mutex<Now>,
    held: Mutex<Held>,
    /// 文書が、もう別の行き先に移ったか。
    left: AtomicBool,
}

impl Default for Kept {
    fn default() -> Self {
        let seen = Seen {
            path: None,
            inside: Looking(Ok(None)),
        };
        Self {
            now: Mutex::new(Now {
                seen: Arc::new(seen),
                turn: 0,
            }),
            held: Mutex::default(),
            left: AtomicBool::new(false),
        }
    }
}

impl Kept {
    /// 開き直して、いま持っているものと比べる。違っていたら持ち替え、押さえる。返すのは、中を見てよいフォルダ。
    ///
    /// 文書がもう移っていたら、持っていたほうを返す: 前の場所がなくなっていても、答えを作ったときには、あった。
    ///
    /// 長く待つことがあるので、呼ぶ側の錠の外で。
    pub fn look(
        &self,
        files: &(impl Files + ?Sized),
        find: impl Fn() -> Result<AssetFolder, FileError>,
    ) -> Arc<Seen> {
        // 押さえは待ってもらえるので、1 度で決まる。
        loop {
            if let Some(seen) = self.look_with(files, &find, || Some(self.wait_for_held())) {
                return seen;
            }
        }
    }

    /// [`Kept::look`] と同じ。ただし、ほかの見直しが押さえを動かしている最中なら、待たずに、それに任せる。呼ぶ側の錠の中から。
    pub fn look_now(
        &self,
        files: &(impl Files + ?Sized),
        find: impl Fn() -> Result<AssetFolder, FileError>,
    ) {
        self.look_with(files, &find, || self.held_now());
    }

    /// `take` が押さえをくれなかったら `None`。
    fn look_with<'a>(
        &'a self,
        files: &(impl Files + ?Sized),
        find: &impl Fn() -> Result<AssetFolder, FileError>,
        take: impl Fn() -> Option<MutexGuard<'a, Held>>,
    ) -> Option<Arc<Seen>> {
        // 繰り返すのは、開いているあいだに、ほかの見直しが持ち替えたときだけ: どちらが新しいか分からないので、開き直す。
        loop {
            let (kept, turn) = self.now();
            let found = Seen::of(files, find());
            if self.has_left() {
                return Some(if kept.inside.is_open() {
                    kept
                } else {
                    Arc::new(found)
                });
            }
            if let Some(seen) = self.settle(take()?, (&kept, turn), found) {
                return Some(seen);
            }
        }
    }

    /// `turn` のときに持っていた `kept` を、開いて見えた `found` に合わせる。そのあいだに持ち替えられていたら、何もせず `None`。
    fn settle(
        &self,
        mut held: MutexGuard<'_, Held>,
        (kept, turn): (&Arc<Seen>, u64),
        found: Seen,
    ) -> Option<Arc<Seen>> {
        if self.now().1 != turn {
            return None;
        }
        if let (Some(own), Some(other)) = (kept.inside.dir(), found.inside.dir()) {
            if own.is_same(other) {
                // 片付けの最中などで押さえられなかったのなら、もう 1 度。
                held.take_open(own);
                return Some(Arc::clone(kept));
            }
        }
        let found = Arc::new(found);
        // 開けなかっただけ (ファイルを開ける数が尽きた、など) なら、なくなったとは言えない。持っているものは、手放さない。
        let unknown = found.inside.0.is_err();
        if unknown || (!found.inside.is_open() && !kept.inside.is_open()) {
            return Some(found);
        }
        match found.inside.dir() {
            Some(dir) if !self.has_left() => {
                held.take_open(dir);
            }
            _ => held.release(),
        }
        let old = {
            let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
            now.turn = now.turn.wrapping_add(1);
            std::mem::replace(&mut now.seen, Arc::clone(&found))
        };
        // 閉じるのは、錠を放してから。
        drop(held);
        drop(old);
        Some(found)
    }

    fn now(&self) -> (Arc<Seen>, u64) {
        let now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        (Arc::clone(&now.seen), now.turn)
    }

    /// 押さえ。持っているあいだ、見直しは押さえを動かさない。見直しの途中なら待つので、呼ぶ側の錠の外で: 答えないドライブでは、終わらない。
    pub fn wait_for_held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 押さえ。見直しの途中なら、待たずに `None`。
    pub fn held_now(&self) -> Option<MutexGuard<'_, Held>> {
        match self.held.try_lock() {
            Ok(held) => Some(held),
            Err(TryLockError::Poisoned(held)) => Some(held.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// 仕事が押さえていた `own` を引き継ぐ: 仕事が作ったフォルダを、文書がまだ押さえていないとき。もう押さえていれば、`own` は手放す。
    /// 移すだけなので、フォルダを探しも開きもしない。見直しの途中なら待つので、呼ぶ側の錠の外で。
    pub fn take_over(&self, own: Held) {
        let mut held = self.wait_for_held();
        if !held.holds() && !self.has_left() {
            *held = own;
        }
    }

    /// 文書が、別の行き先に移った。このあとの見直しは、何も持ち替えない。ディスクには触らない。
    pub fn leave(&self) {
        self.left.store(true, Ordering::SeqCst);
    }

    fn has_left(&self) -> bool {
        self.left.load(Ordering::SeqCst)
    }

    /// 押さえを手放す。ほかの片付けが、すぐに進める。見直しの途中なら、待たない: それが終わって、これを持つ者がいなくなったときに外れる。
    pub fn let_go(&self) {
        if let Some(mut held) = self.held_now() {
            held.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dir::Dir;
    use crate::Disk;

    struct Song(aoto_cases::Folder);

    impl Song {
        fn new(name: &str) -> Self {
            let song = Self(aoto_cases::Folder::new(name));
            std::fs::create_dir_all(song.assets()).expect("dir");
            song
        }

        fn assets(&self) -> PathBuf {
            self.0.join("song.aoto.assets")
        }

        fn find(&self) -> Result<AssetFolder, FileError> {
            AssetFolder::of_project(&Disk, &self.0.join("song.aoto"))
        }

        fn look(&self, kept: &Kept) -> Arc<Seen> {
            kept.look(&Disk, || self.find())
        }

        /// フォルダを、別のフォルダに置き換える。
        fn replace(&self, old: &str) {
            std::fs::rename(self.assets(), self.0.join(old)).expect("moved");
            std::fs::create_dir(self.assets()).expect("a new one");
        }

        /// ほかの aoto が片付けられるか。
        fn is_free(&self) -> bool {
            let folder = self.find().expect("folder");
            Held::default().exclusively(&Disk, &folder).is_ok()
        }
    }

    /// 古いフォルダを見つけたまま遅れている見直しは、そのあいだに新しいフォルダに持ち替えられていたら、古いほうへ戻さない。
    #[test]
    fn a_late_look_does_not_swap_back_to_an_older_folder() {
        let song = Song::new("kept-late");
        let kept = Kept::default();
        let first = song.look(&kept);
        song.replace("second");
        let finds = std::cell::Cell::new(0);
        let late = kept.look(&Disk, || {
            // 1 度めは、開いたあとで、また替わり、ほかの見直しが先に終わる。
            finds.set(finds.get() + 1);
            if finds.get() > 1 {
                return song.find();
            }
            let old = AssetFolder::at(&Disk, &song.0.join("third"));
            song.replace("third");
            song.look(&kept);
            old
        });
        assert_eq!(finds.get(), 2, "開き直す");
        let now = kept.now().0;
        assert!(Arc::ptr_eq(&late, &now));
        let same = |seen: &Seen, path: PathBuf| {
            let dir = Dir::open(&path).expect("dir");
            seen.inside.dir().expect("open").is_same(&dir)
        };
        assert!(same(&now, song.assets()));
        assert!(same(&first, song.0.join("second")));
        assert!(!song.is_free(), "押さえているのも、新しいほう");
    }

    /// 文書が移ったあとの見直しは、持っていたフォルダを見せ、何も持ち替えず、何も押さえない。
    #[test]
    fn a_look_for_a_place_that_was_left_changes_nothing() {
        let song = Song::new("kept-left");
        let kept = Kept::default();
        let first = song.look(&kept);
        kept.leave();
        kept.let_go();
        assert!(song.is_free());
        song.replace("old");
        assert!(Arc::ptr_eq(&song.look(&kept), &first));
        assert!(song.is_free());
        assert_eq!(kept.now().1, 1);
    }

    /// 片付けの最中は押さえられない。終わっていれば、次の見直しが押さえる。あとから現れたフォルダも。
    #[test]
    fn a_folder_that_was_busy_or_not_there_is_held_by_the_next_look() {
        let song = Song::new("kept-busy");
        let (kept, mut other) = (Kept::default(), Held::default());
        let folder = song.find().expect("folder");
        let clearing = other.exclusively(&Disk, &folder).expect("alone");
        assert!(song.look(&kept).inside.is_open());
        drop(clearing);
        other.release();
        assert!(song.is_free());
        song.look(&kept);
        assert!(!song.is_free());

        std::fs::rename(song.assets(), song.0.join("away")).expect("away");
        assert!(!song.look(&kept).inside.is_open());
        std::fs::rename(song.0.join("away"), song.assets()).expect("back");
        assert!(song.is_free(), "まだ見ていない");
        assert!(song.look(&kept).inside.is_open());
        assert!(!song.is_free());
    }

    /// 見直しの途中でも、呼ぶ側の錠の中からのものは、待たない (待てば、このテストは終わらない)。終われば、ふつうに押さえる。
    #[test]
    fn nothing_from_under_the_lock_waits_for_a_look_that_is_going_on() {
        let song = Song::new("kept-going-on");
        let kept = Kept::default();
        let going = kept.wait_for_held();
        assert!(kept.held_now().is_none());
        kept.look_now(&Disk, || song.find());
        kept.let_go();
        assert_eq!(kept.now().1, 0, "任せた");
        drop(going);
        kept.look_now(&Disk, || song.find());
        assert_eq!(kept.now().1, 1);
        assert!(!song.is_free());
        assert!(kept.held_now().is_some());
    }

    /// 開けなかっただけなら、押さえも、持っているフォルダも、手放さない。
    #[test]
    fn a_folder_that_could_not_be_opened_is_not_let_go() {
        let song = Song::new("kept-unknown");
        let kept = Kept::default();
        let first = song.look(&kept);
        let refused = || {
            Err(FileError::io(&song.assets())(
                std::io::ErrorKind::Other.into(),
            ))
        };
        assert!(!kept.look(&Disk, refused).inside.is_open());
        assert!(Arc::ptr_eq(&kept.now().0, &first));
        assert!(!song.is_free());
    }
}
