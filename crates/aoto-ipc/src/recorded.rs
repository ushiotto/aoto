//! 答え終えた依頼の覚え書き。同じ `id` の送り直しに、実行せずに前の応答を返すためのもの。
//!
//! 覚える量には上限が 2 つある。
//!
//! - **`id` の数** (`max_requests`): 超えたら、古い `id` から忘れる。忘れた `id` の送り直しは、新しい依頼として実行される。
//! - **応答のバイト数の合計** (`max_bytes`): 超えたら、古い応答から捨てる。`id` と「通ったかどうか」は残るので、
//!   送り直しは実行されない (答えは [`Failure::AlreadyDone`])。1 つで上限を超える応答は、はじめから残さない。
//!
//! 文書が替わっても (新規・開く)、覚え書きは消さない: 消すと、替わる前に実行した依頼の送り直しが、
//! 替わったあとの別の文書に対してもう 1 度実行される。

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::RequestId;

/// 覚えている依頼 1 つ。
struct Entry {
    /// 依頼の 1 行の指紋。同じ `id` で別の依頼が来たことを見分ける。
    print: u64,
    /// 通ったか ([`crate::Response::Ok`] だったか)。
    succeeded: bool,
    /// 応答の 1 行 (改行つき)。捨てたあとは `None`。
    response: Option<Arc<[u8]>>,
}

/// 覚えている `id` についての答え。
pub(crate) enum Known {
    /// 同じ依頼。前の応答がある。
    Response(Arc<[u8]>),
    /// 同じ依頼。応答は捨てた。
    Dropped { succeeded: bool },
    /// 同じ `id` の、別の依頼。
    Different,
}

pub(crate) struct Recorded {
    max_requests: usize,
    max_bytes: usize,
    entries: HashMap<RequestId, Entry>,
    /// 覚えている `id`。古い順。
    order: VecDeque<RequestId>,
    /// そのうち、応答が残っているものの数 (`order` の後ろから数えて)。応答は古いものから捨てるので、
    /// 残っているのは、いつも新しい側のひと続き。
    kept: usize,
    /// 残っている応答の合計バイト数。
    bytes: usize,
}

impl Recorded {
    pub(crate) fn new(max_requests: usize, max_bytes: usize) -> Self {
        Self {
            max_requests,
            max_bytes,
            entries: HashMap::new(),
            order: VecDeque::new(),
            kept: 0,
            bytes: 0,
        }
    }

    /// `id` を覚えていれば、それについての答え。`print` は、いま来た依頼の指紋。
    pub(crate) fn find(&self, id: &RequestId, print: u64) -> Option<Known> {
        let entry = self.entries.get(id)?;
        Some(match &entry.response {
            _ if entry.print != print => Known::Different,
            Some(response) => Known::Response(Arc::clone(response)),
            None => Known::Dropped {
                succeeded: entry.succeeded,
            },
        })
    }

    /// 答え終えた依頼を覚える。上限を超えた分は、古いものから忘れる。
    pub(crate) fn insert(
        &mut self,
        id: RequestId,
        print: u64,
        succeeded: bool,
        response: &Arc<[u8]>,
    ) {
        if self.max_requests == 0 || self.entries.contains_key(&id) {
            return;
        }
        let keep = response.len() <= self.max_bytes;
        if !keep {
            // 残さない応答より古い応答を残すと「残っているのは新しい側のひと続き」でなくなる。
            self.drop_responses_until(0);
        }
        self.entries.insert(
            id.clone(),
            Entry {
                print,
                succeeded,
                response: keep.then(|| Arc::clone(response)),
            },
        );
        self.order.push_back(id);
        if keep {
            self.kept = self.kept.saturating_add(1);
            self.bytes = self.bytes.saturating_add(response.len());
        }
        while self.order.len() > self.max_requests {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            // いちばん古い `id` の応答がまだ残っているのは、残っているのが全部のとき。
            self.kept = self.kept.min(self.order.len());
            if let Some(response) = self
                .entries
                .remove(&oldest)
                .and_then(|entry| entry.response)
            {
                self.bytes = self.bytes.saturating_sub(response.len());
            }
        }
        self.drop_responses_until(self.max_bytes);
    }

    /// 残っている応答の合計が `max` バイト以下になるまで、古い応答から捨てる。
    fn drop_responses_until(&mut self, max: usize) {
        while self.kept > 0 && (self.bytes > max || max == 0) {
            let oldest = self.order.len().saturating_sub(self.kept);
            let dropped = self
                .order
                .get(oldest)
                .and_then(|id| self.entries.get_mut(id))
                .and_then(|entry| entry.response.take());
            self.bytes = self
                .bytes
                .saturating_sub(dropped.map_or(0, |response| response.len()));
            self.kept -= 1;
        }
    }

    /// 覚えている `id` の数。
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> RequestId {
        format!("request-{n}").parse().expect("id")
    }

    fn response(n: usize, len: usize) -> Arc<[u8]> {
        let mut bytes = format!("{n}:").into_bytes();
        bytes.resize(len, b'.');
        bytes.into()
    }

    /// 残っている応答を、実際に数え直す。
    fn recount(recorded: &Recorded) -> (usize, usize) {
        let kept = recorded
            .entries
            .values()
            .filter_map(|e| e.response.as_ref());
        (kept.clone().count(), kept.map(|r| r.len()).sum())
    }

    #[test]
    fn a_recorded_request_answers_with_the_same_bytes_and_another_request_with_its_id_is_told_apart(
    ) {
        let mut recorded = Recorded::new(8, 1000);
        assert!(recorded.find(&id(1), 7).is_none());
        let first = response(1, 10);
        recorded.insert(id(1), 7, true, &first);
        assert!(matches!(recorded.find(&id(1), 7), Some(Known::Response(r)) if r == first));
        assert!(matches!(recorded.find(&id(1), 8), Some(Known::Different)));
        // 2 度めの記録は、最初のものを書き換えない。
        recorded.insert(id(1), 9, false, &response(2, 10));
        assert!(matches!(recorded.find(&id(1), 7), Some(Known::Response(r)) if r == first));
        assert_eq!(recorded.len(), 1);
    }

    #[test]
    fn a_hundred_thousand_ids_stay_within_both_limits_and_the_newest_are_the_ones_kept() {
        const REQUESTS: usize = 256;
        const BYTES: usize = 10_000;
        let mut recorded = Recorded::new(REQUESTS, BYTES);
        let mut squeezed = 0;
        for n in 0..100_000 {
            // 小さい応答と大きい応答を混ぜる。ときどき、1 つで上限を超える応答も。
            let len = match (n % 7, n % 97) {
                (_, 3) => BYTES + 1,
                (0, _) => 3_000,
                _ => 40 + n % 50,
            };
            let kept_before = recorded.kept;
            recorded.insert(id(n), 1, n % 2 == 0, &response(n, len));
            assert!(recorded.len() <= REQUESTS, "{n}");
            assert_eq!(recorded.order.len(), recorded.len(), "{n}");
            assert!(recorded.bytes <= BYTES, "{n}: {}", recorded.bytes);
            // バイト数の上限で、古い応答が実際に捨てられている (数の上限だけで収まっているのではない)。
            squeezed += usize::from(len <= BYTES && recorded.kept <= kept_before);
            assert_eq!(recount(&recorded), (recorded.kept, recorded.bytes), "{n}");
            // いま答えた依頼は、必ず覚えている。
            match recorded.find(&id(n), 1) {
                Some(Known::Response(kept)) => assert_eq!(kept, response(n, len)),
                Some(Known::Dropped { succeeded }) => {
                    assert!(len > BYTES, "{n}");
                    assert_eq!(succeeded, n % 2 == 0);
                }
                _ => panic!("{n} を覚えていない"),
            }
            // 覚えているのは、新しい側の REQUESTS 個。それより古いものは忘れている。
            if n >= REQUESTS {
                assert!(recorded.find(&id(n - REQUESTS), 1).is_none(), "{n}");
                assert!(recorded.find(&id(n - REQUESTS + 1), 1).is_some(), "{n}");
            }
        }
        assert!(squeezed > 10_000, "{squeezed}");
        // 応答が残っているのは、新しい側のひと続き。
        let kept: Vec<bool> = recorded
            .order
            .iter()
            .map(|id| recorded.entries[id].response.is_some())
            .collect();
        let first_kept = kept.iter().position(|kept| *kept).expect("some are kept");
        assert!(kept[first_kept..].iter().all(|kept| *kept));
        assert_eq!(kept.len() - first_kept, recorded.kept);
    }

    #[test]
    fn a_response_that_was_dropped_for_room_still_stops_the_request_from_running_again() {
        let mut recorded = Recorded::new(8, 100);
        recorded.insert(id(1), 1, true, &response(1, 60));
        recorded.insert(id(2), 1, false, &response(2, 60));
        assert!(matches!(
            recorded.find(&id(1), 1),
            Some(Known::Dropped { succeeded: true })
        ));
        assert!(matches!(recorded.find(&id(2), 1), Some(Known::Response(_))));
        assert_eq!(recorded.bytes, 60);
        // 数の上限が 0 なら、何も覚えない。
        let mut nothing = Recorded::new(0, 100);
        nothing.insert(id(1), 1, true, &response(1, 10));
        assert!(nothing.find(&id(1), 1).is_none());
    }
}
