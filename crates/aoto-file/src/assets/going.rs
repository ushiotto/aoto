//! いま片付けている中身 ([`Going`])。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use aoto_core::Identity;

/// どのフォルダの、どの中身を片付けているか。
///
/// 片付けるのは、呼ぶ側の錠の外なので、そのあいだに、同じ中身を指す編集が来ることがある。通せば、指したファイルが、すぐになくなる。
/// だから、錠の中で「もう指されていない」と決めたときに書き付け ([`Going::begin`])、終わるまで、指す編集を断る
/// ([`aoto_core::Session::bar`])。
///
/// 持つ錠は、書き付けを読み書きするあいだだけで、ディスクには触らない。
#[derive(Debug, Clone, Default)]
pub struct Going(Arc<Mutex<Vec<Arc<Own>>>>);

#[derive(Debug)]
struct Own {
    folder: PathBuf,
    contents: BTreeSet<Identity>,
}

/// 片付けているあいだ持つもの。手放すと、また指せる。
#[derive(Debug)]
#[must_use = "片付け終えるまで持つ"]
pub struct Away {
    going: Going,
    own: Arc<Own>,
}

impl Going {
    /// `folder` の `contents` を片付けはじめる。
    pub fn begin(&self, folder: PathBuf, contents: BTreeSet<Identity>) -> Away {
        let own = Arc::new(Own { folder, contents });
        self.all().push(Arc::clone(&own));
        Away {
            going: self.clone(),
            own,
        }
    }

    /// `folder` の、いま片付けている中身。
    #[must_use]
    pub fn of(&self, folder: &Path) -> BTreeSet<Identity> {
        let all = self.all();
        let own = all.iter().filter(|own| own.folder == folder);
        own.flat_map(|own| own.contents.iter().copied()).collect()
    }

    fn all(&self) -> MutexGuard<'_, Vec<Arc<Own>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Away {
    fn drop(&mut self) {
        let own = &self.own;
        self.going.all().retain(|other| !Arc::ptr_eq(own, other));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Identify as _;

    /// 同じ中身を 2 つの手が片付けていても、片方が終わっただけでは、指せるようにならない。ほかのフォルダには、関わらない。
    #[test]
    fn a_content_is_going_until_the_last_hand_that_puts_it_away_is_done() {
        let (here, there) = (PathBuf::from("/a"), PathBuf::from("/b"));
        let (one, two) = (Identity::of(b"one"), Identity::of(b"two"));
        let going = Going::default();
        let first = going.begin(here.clone(), BTreeSet::from([one, two]));
        let second = going.begin(here.clone(), BTreeSet::from([one]));
        assert_eq!(going.of(&here), BTreeSet::from([one, two]));
        assert_eq!(going.of(&there), BTreeSet::new());
        drop(first);
        assert_eq!(going.of(&here), BTreeSet::from([one]));
        drop(second);
        assert_eq!(going.of(&here), BTreeSet::new());
    }
}
