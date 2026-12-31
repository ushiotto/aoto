//! 取り戻す作業のプロジェクトファイルを、時間を決めて見る。
//!
//! 答えないドライブでは、見るだけでも返らない。だから、ひとりで終わるスレッドで見て、[`STUCK_AFTER`] だけ待つ。待ちきれなければ、
//! 答えないと断る: 見ずに取り戻すかは、頼んだ人が選ぶ。スレッドは、ドライブが答えるか、外れるまで残る。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use aoto_app::{Look, Sight, STUCK_AFTER};

/// 返らないスレッドが、これだけ残っていたら、もう起こさない: 答えないとみなす。
const MOST: usize = 4;

/// `look` を、待ちきれるあいだだけ待つ。
pub fn within_limit(looking: &Arc<AtomicUsize>, look: Look) -> Option<Sight> {
    within(looking, look, STUCK_AFTER)
}

/// 見ているあいだ、1 つ数える。
struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "ひとりで終わる。アプリを終えるときも待たない: 見るだけで、何も書かない"
)]
fn within(looking: &Arc<AtomicUsize>, look: Look, limit: Duration) -> Option<Sight> {
    let before = looking.fetch_add(1, Ordering::SeqCst);
    let counted = Counted(Arc::clone(looking));
    if before >= MOST {
        return None;
    }
    let (sender, receiver) = channel();
    let run = move || {
        let sight = look();
        drop(counted);
        // もう待っていなければ、受け取られずに片づく。
        let _ = sender.send(sight);
    };
    let thread = std::thread::Builder::new().name("aoto looks at a project".to_owned());
    thread.spawn(run).ok()?;
    receiver.recv_timeout(limit).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 返らないものは、時間が来たら諦め、数が上限に届いたら、起こさない。返れば、また見られる。
    #[test]
    fn a_look_that_does_not_return_is_given_up_and_only_a_few_are_left_behind() {
        let looking = Arc::default();
        let short = Duration::from_millis(20);
        let mut doors = Vec::new();
        for _ in 0..MOST {
            let (open, shut) = channel::<()>();
            doors.push(open);
            let look = Box::new(move || {
                let _ = shut.recv();
                Sight::default()
            });
            assert!(within(&looking, look, short).is_none());
        }
        let refused = within(&looking, Box::new(|| panic!("a fifth thread")), short);
        assert!(refused.is_none());
        assert_eq!(looking.load(Ordering::SeqCst), MOST);
        drop(doors);
        let limit = Duration::from_secs(60);
        while looking.load(Ordering::SeqCst) > 0 {
            std::thread::yield_now();
        }
        assert!(within(&looking, Box::new(Sight::default), limit).is_some());
    }
}
