//! 開く・取り戻すプロジェクトファイルと、これから書く先を、時間を決めて見る。
//!
//! 答えないドライブでは、見るだけでも返らない。だから、ひとりで終わるスレッドで見て、[`STUCK_AFTER`] だけ待つ。待ちきれなければ、
//! 答えないと断る: 見ずに取り戻すか、ほかの場所に保存するかは、頼んだ人が選ぶ。スレッドは、ドライブが答えるか、外れるまで残る。
//!
//! 1 つの場所 ([`place_of`]) を見るのは、同時に 1 つだけ。答えないドライブを何度見ようとしても、残るスレッドは 1 つで、答える場所への
//! 保存をふさがない: それが、ただ 1 つの逃げ道。

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use aoto_app::{Look, STUCK_AFTER};

/// 同時に見ている場所の数の上限 (スレッドの数でもある)。
const MOST: usize = 16;

/// いま見ている場所。
#[derive(Debug, Default)]
pub struct Places {
    seen: Mutex<HashSet<PathBuf>>,
    freed: Condvar,
}

/// `look` を、待ちきれるあいだだけ待つ。返すのは、見終えたか。
pub fn within_limit(places: &Arc<Places>, look: Look) -> bool {
    within(places, look, STUCK_AFTER)
}

/// `path` が、どの場所のものか。つないだボリュームなら、その全体: 答えなくなるのは、まとめて。ほかは、そのパスだけ: 答えないドライブへの
/// リンクが、隣の答えるファイルをふさがない。ディスクには尋ねない (それも、返らないかもしれない)。
fn place_of(path: &Path) -> PathBuf {
    let own = path.strip_prefix("/Volumes").ok();
    match own.and_then(|own| own.components().next()) {
        Some(Component::Normal(volume)) => Path::new("/Volumes").join(volume),
        _ => path.to_owned(),
    }
}

/// 見ているあいだ、場所を 1 つふさぐ。
struct Held {
    places: Arc<Places>,
    place: PathBuf,
}

impl Held {
    /// 場所が空くまで、`limit` まで待つ。
    fn by(places: &Arc<Places>, place: PathBuf, limit: Duration) -> Option<Self> {
        let seen = places.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let full = |seen: &mut HashSet<PathBuf>| seen.contains(&place) || seen.len() >= MOST;
        let waited = places.freed.wait_timeout_while(seen, limit, full);
        let (mut seen, waited) = waited.unwrap_or_else(PoisonError::into_inner);
        if waited.timed_out() {
            return None;
        }
        seen.insert(place.clone());
        drop(seen);
        let places = Arc::clone(places);
        Some(Self { places, place })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let places = &*self.places;
        let mut seen = places.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.remove(&self.place);
        drop(seen);
        places.freed.notify_all();
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "ひとりで終わる。アプリを終えるときも待たない: 見るだけで、何も書かない"
)]
fn within(places: &Arc<Places>, look: Look, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    let Some(held) = Held::by(places, place_of(look.at()), limit) else {
        return false;
    };
    let (sender, receiver) = channel();
    let run = move || {
        look.run();
        drop(held);
        let _ = sender.send(());
    };
    let thread = std::thread::Builder::new().name("aoto looks at a project".to_owned());
    thread.spawn(run).is_ok()
        && receiver
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .is_ok()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::Sender;

    use super::*;

    const SHORT: Duration = Duration::from_millis(20);
    const LONG: Duration = Duration::from_secs(60);

    fn held(places: &Places) -> usize {
        places.seen.lock().expect("lock").len()
    }

    /// `path` を見て、返らない。返すのは、落とすと放すもの。
    fn hang(places: &Arc<Places>, path: &str) -> Sender<()> {
        let (open, shut) = channel::<()>();
        let look = Look::new(path, move || {
            let _ = shut.recv();
        });
        assert!(!within(places, look, SHORT));
        open
    }

    /// 返らない場所は、時間が来たら諦め、そこをまた見ようとしても、スレッドを増やさない。ほかの場所は、すぐに見られる。返れば、また見られる。
    #[test]
    fn a_place_that_hangs_keeps_one_thread_and_no_other_place() {
        let places = Arc::default();
        let door = hang(&places, "/Volumes/gone/song.aoto");
        for again in ["/Volumes/gone/song.aoto", "/Volumes/gone/others/new.aoto"] {
            let look = Look::new(again, || panic!("a second thread"));
            assert!(!within(&places, look, SHORT), "{again}");
        }
        assert_eq!(held(&places), 1);
        for other in ["/Volumes/here/song.aoto", "/Users/me/song.aoto"] {
            assert!(within(&places, Look::new(other, || {}), LONG), "{other}");
        }
        drop(door);
        let back = Look::new("/Volumes/gone/song.aoto", || {});
        assert!(within(&places, back, LONG));
        assert_eq!(held(&places), 0);
    }

    #[test]
    fn only_so_many_threads_are_left_behind() {
        let places = Arc::default();
        let doors: Vec<_> = (0..MOST)
            .map(|name| hang(&places, &format!("/mnt/{name}")))
            .collect();
        let more = Look::new("/mnt/more", || panic!("one thread too many"));
        assert!(!within(&places, more, SHORT));
        drop(doors);
        assert!(within(&places, Look::new("/mnt/more", || {}), LONG));
    }

    /// 一度にたくさん頼まれても、答えるディスクを、答えないとは言わない。
    #[test]
    fn many_looks_at_once_take_turns() {
        let places = Arc::default();
        let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let counts = Arc::new((now, most));
        std::thread::scope(|scope| {
            for _ in 0..32 {
                scope.spawn(|| {
                    let counts = Arc::clone(&counts);
                    let look = Look::new("/Volumes/here/song.aoto", move || {
                        let now = counts.0.fetch_add(1, Ordering::SeqCst) + 1;
                        counts.1.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(2));
                        counts.0.fetch_sub(1, Ordering::SeqCst);
                    });
                    assert!(within(&places, look, LONG));
                });
            }
        });
        assert_eq!(counts.1.load(Ordering::SeqCst), 1);
        assert_eq!(held(&places), 0);
    }

    /// 見ている途中で落ちても、場所は空く。
    #[test]
    fn a_look_that_breaks_frees_its_place() {
        let places = Arc::default();
        let broken = Look::new("/Volumes/here/song.aoto", || panic!("a test"));
        assert!(!within(&places, broken, LONG));
        assert!(within(
            &places,
            Look::new("/Volumes/here/song.aoto", || {}),
            LONG
        ));
    }

    #[test]
    fn a_mounted_volume_is_one_place_and_anything_else_is_its_own() {
        let same = |a: &str, b: &str| place_of(Path::new(a)) == place_of(Path::new(b));
        assert!(same("/Volumes/a/x.aoto", "/Volumes/a/deep/y.wav"));
        assert!(!same("/Volumes/a/x.aoto", "/Volumes/b/x.aoto"));
        assert!(!same("/music/x.aoto", "/music/y.aoto"));
        assert!(!same("/Volumes", "/Volumes/a"));
    }
}
