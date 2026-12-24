//! 答え終えた依頼の覚え書き。同じ `id` がもう 1 度来たときに、実行せずに答えるためのもの。
//!
//! 依頼 1 つにつき、覚えるものは 2 つある。
//!
//! - **結果** ([`Outcome`]): 通ったか、どの文書の、どの revision・通し番号になったか。小さい。
//! - **中身** (依頼の 1 行と、応答の 1 行): 大きさは、プロジェクトの大きさで決まる。
//!
//! 上限も 2 つある。
//!
//! - **`id` の数** (`max_requests`): 枠は 2 列あり、それぞれ `max_requests` 個。**何かを変えた依頼** (通った、読むだけでない依頼) は
//!   1 つめの列の枠を、**何も変えなかった依頼** (通らなかった依頼と、`id` を付けた読むだけの依頼) は 2 つめの列の枠を使う。
//!   だから、断られた依頼や `show` をいくら送っても、何かを変えた依頼の覚え書きは押し出されない。
//!   列がいっぱいになったら、その列の古い `id` から忘れる。忘れた `id` の送り直し (`retry`) には「結果は分からない」と答え、
//!   実行はしない (`server.rs`)。
//! - **中身のバイト数の合計** (`max_bytes`、依頼と応答を合わせて): 超えたら、古い中身から捨てる。結果は残る。
//!   1 つで上限を超える中身は、はじめから残さない (ほかの依頼の中身は、そのまま残る)。
//!
//! 中身を返すのは、届いた依頼が、覚えている依頼と 1 バイトも違わないときだけ (指紋が同じだけでは返さない)。
//!
//! 中身には、そのときの文書の内容が入っている。文書が替わったら (新規・開く)、中身はすべて捨てて、結果だけを残す
//! ([`Recorded::observe`])。結果は消さない: 消すと、替わる前に実行した依頼がもう 1 度届いたときに、
//! 替わったあとの別の文書に対して実行されてしまう。

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use aoto_core::Revision;

use crate::identity::fnv1a;
use crate::{DocumentId, Failure, RequestId, Response};

/// 依頼 1 つの結果。中身を捨てたあとも残る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// 通らなかったときの、断りの種類 ([`Failure::kind`])。通ったなら `None`。
    pub(crate) failure: Option<&'static str>,
    /// 通ったあとの文書・revision・通し番号。通らなかったなら `None`。
    pub(crate) document: Option<DocumentId>,
    pub(crate) revision: Option<Revision>,
    pub(crate) sequence: Option<u64>,
}

impl Outcome {
    pub(crate) fn of(response: &Response) -> Self {
        match response {
            Response::Ok(answer) => Self {
                failure: None,
                document: Some(answer.document),
                revision: Some(answer.view.revision),
                sequence: Some(answer.sequence),
            },
            Response::Error(failure) => Self {
                failure: Some(failure.kind()),
                document: None,
                revision: None,
                sequence: None,
            },
        }
    }

    /// 中身が残っていないときの答え。
    pub(crate) fn already_done(self) -> Failure {
        Failure::AlreadyDone {
            succeeded: self.failure.is_none(),
            failure: self.failure.map(str::to_owned),
            document: self.document,
            revision: self.revision,
            sequence: self.sequence,
        }
    }
}

/// 依頼と応答の 1 行ずつ。
struct Body {
    /// 封筒の中の依頼 (`request` の値) の、届いたままのバイト列。
    request: Box<[u8]>,
    /// 応答の 1 行 (改行つき)。
    response: Arc<[u8]>,
}

impl Body {
    fn len(&self) -> usize {
        self.request.len().saturating_add(self.response.len())
    }
}

/// 覚えている依頼 1 つ。
struct Entry {
    /// 依頼の指紋。中身を捨てたあとに、同じ `id` で別の依頼が来たことを見分ける。
    print: u64,
    outcome: Outcome,
    /// 捨てたあとは `None`。
    body: Option<Body>,
}

/// 覚えている `id` についての答え。
pub(crate) enum Known {
    /// 同じ依頼 (1 バイトも違わない)。前の応答がある。
    Response(Arc<[u8]>),
    /// 同じ依頼 (指紋が同じ)。中身は捨てた。
    Outcome(Outcome),
    /// 同じ `id` の、別の依頼。
    Different,
}

pub(crate) struct Recorded {
    max_requests: usize,
    max_bytes: usize,
    entries: HashMap<RequestId, Entry>,
    /// 何かを変えた依頼の `id`。古い順。`max_requests` 個まで。
    changed: VecDeque<RequestId>,
    /// 何も変えなかった依頼の `id`。古い順。`max_requests` 個まで。
    unchanged: VecDeque<RequestId>,
    /// 中身を残した `id`。古い順。もう忘れた `id` や、中身を捨てた `id` が混じっていることがある。
    bodies: VecDeque<RequestId>,
    /// 残っている中身の合計バイト数。
    bytes: usize,
    /// 最後に見た文書。残っている中身は、どれもこの文書のあいだに覚えたもの。
    document: Option<DocumentId>,
}

impl Recorded {
    pub(crate) fn new(max_requests: usize, max_bytes: usize) -> Self {
        Self {
            max_requests,
            max_bytes,
            entries: HashMap::new(),
            changed: VecDeque::new(),
            unchanged: VecDeque::new(),
            bodies: VecDeque::new(),
            bytes: 0,
            document: None,
        }
    }

    /// `id` を覚えていれば、それについての答え。`request` は、いま届いた依頼 (封筒の中の `request` の値のバイト列)。
    pub(crate) fn find(&self, id: &RequestId, request: &[u8]) -> Option<Known> {
        let entry = self.entries.get(id)?;
        if entry.print != fnv1a(request) {
            return Some(Known::Different);
        }
        Some(match &entry.body {
            Some(body) if *body.request == *request => Known::Response(Arc::clone(&body.response)),
            // 指紋は同じで、中身が違う。
            Some(_) => Known::Different,
            None => Known::Outcome(entry.outcome),
        })
    }

    /// 答え終えた依頼を覚える。`changed` は、その依頼が何かを変えたか (通った、読むだけでない依頼か)。
    /// 上限を超えた分は、古いものから忘れる。
    pub(crate) fn insert(
        &mut self,
        id: RequestId,
        request: &[u8],
        changed: bool,
        outcome: Outcome,
        response: &Arc<[u8]>,
    ) {
        if self.max_requests == 0 || self.entries.contains_key(&id) {
            return;
        }
        let body = Body {
            request: request.into(),
            response: Arc::clone(response),
        };
        // 1 つで上限を超える中身は残さない。ほかの依頼の中身には触らない。
        let body = (body.len() <= self.max_bytes).then_some(body);
        if let Some(body) = &body {
            self.bytes = self.bytes.saturating_add(body.len());
            self.bodies.push_back(id.clone());
        }
        let entry = Entry {
            print: fnv1a(request),
            outcome,
            body,
        };
        self.entries.insert(id.clone(), entry);

        let row = if changed {
            &mut self.changed
        } else {
            &mut self.unchanged
        };
        row.push_back(id);
        while row.len() > self.max_requests {
            let Some(oldest) = row.pop_front() else {
                break;
            };
            if let Some(body) = self.entries.remove(&oldest).and_then(|entry| entry.body) {
                self.bytes = self.bytes.saturating_sub(body.len());
            }
        }
        while self.bytes > self.max_bytes {
            let Some(oldest) = self.bodies.pop_front() else {
                break;
            };
            self.drop_body(&oldest);
        }
        // 忘れた `id` を、中身の列に残し続けない (列の長さは、覚えている `id` の数に比例するまで)。
        if self.bodies.len() > self.entries.len().saturating_mul(2).saturating_add(16) {
            let entries = &self.entries;
            self.bodies
                .retain(|id| entries.get(id).is_some_and(|entry| entry.body.is_some()));
        }
    }

    /// いまの文書は `document` だと知らせる。前に見た文書と違えば、残っている中身 (前の文書の内容が入っている) を
    /// すべて捨てて `true` を返す。結果は残る。
    pub(crate) fn observe(&mut self, document: DocumentId) -> bool {
        let replaced = self.document.is_some_and(|before| before != document);
        self.document = Some(document);
        if replaced {
            while let Some(id) = self.bodies.pop_front() {
                self.drop_body(&id);
            }
        }
        replaced
    }

    fn drop_body(&mut self, id: &RequestId) {
        let dropped = self.entries.get_mut(id).and_then(|entry| entry.body.take());
        self.bytes = self
            .bytes
            .saturating_sub(dropped.map_or(0, |body| body.len()));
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

    fn outcome(succeeded: bool) -> Outcome {
        Outcome {
            failure: (!succeeded).then_some("rejected"),
            document: succeeded.then(|| DocumentId::named(b"a")),
            revision: succeeded.then(|| 3.into()),
            sequence: succeeded.then_some(7),
        }
    }

    /// 残っている中身を、実際に数え直す。
    fn recount(recorded: &Recorded) -> (usize, usize) {
        let kept = recorded.entries.values().filter_map(|e| e.body.as_ref());
        (kept.clone().count(), kept.map(Body::len).sum())
    }

    #[test]
    fn a_recorded_request_answers_with_the_same_bytes_and_another_request_with_its_id_is_told_apart(
    ) {
        let mut recorded = Recorded::new(8, 1000);
        assert!(recorded.find(&id(1), b"seven").is_none());
        let first = response(1, 10);
        recorded.insert(id(1), b"seven", true, outcome(true), &first);
        assert!(matches!(recorded.find(&id(1), b"seven"), Some(Known::Response(r)) if r == first));
        assert!(matches!(
            recorded.find(&id(1), b"eight"),
            Some(Known::Different)
        ));
        // 2 度めの記録は、最初のものを書き換えない。
        recorded.insert(id(1), b"nine", false, outcome(false), &response(2, 10));
        assert!(matches!(recorded.find(&id(1), b"seven"), Some(Known::Response(r)) if r == first));
        assert_eq!(recorded.len(), 1);
    }

    /// レビュー (#84): 比べていたのは 64 ビットの指紋だけだった。指紋が同じでも、バイト列が違えば、前の応答は返さない。
    #[test]
    fn a_request_with_the_same_fingerprint_but_other_bytes_does_not_get_the_recorded_response() {
        let mut recorded = Recorded::new(8, 1000);
        recorded.insert(id(1), b"seven", true, outcome(true), &response(1, 10));
        // 指紋がぶつかったことにする (64 ビットの衝突は、探して作れる大きさではない)。
        let entry = recorded.entries.get_mut(&id(1)).expect("entry");
        entry.print = fnv1a(b"eight");
        assert!(matches!(
            recorded.find(&id(1), b"eight"),
            Some(Known::Different)
        ));
        // 中身を捨てたあとは、指紋でしか比べられない。返すのは結果だけ (文書の内容は入っていない)。
        recorded.observe(DocumentId::named(b"a"));
        recorded.observe(DocumentId::named(b"b"));
        assert!(matches!(
            recorded.find(&id(1), b"eight"),
            Some(Known::Outcome(o)) if o == outcome(true)
        ));
    }

    #[test]
    fn a_hundred_thousand_ids_stay_within_both_limits_and_the_newest_are_the_ones_kept() {
        const REQUESTS: usize = 256;
        const BYTES: usize = 10_000;
        let mut recorded = Recorded::new(REQUESTS, BYTES);
        let mut squeezed = 0;
        let mut longest = 0;
        for n in 0..100_000 {
            // 小さい応答と大きい応答を混ぜる。ときどき、1 つで上限を超える応答も。
            let len = match (n % 7, n % 97) {
                (_, 3) => BYTES + 1,
                (0, _) => 3_000,
                _ => 40 + n % 50,
            };
            let kept_before = recount(&recorded).0;
            // 偶数は何かを変えた依頼、奇数は何も変えなかった依頼。
            recorded.insert(
                id(n),
                b"r",
                n % 2 == 0,
                outcome(n % 2 == 0),
                &response(n, len),
            );
            assert!(recorded.len() <= 2 * REQUESTS, "{n}");
            assert!(recorded.changed.len() <= REQUESTS, "{n}");
            assert!(recorded.unchanged.len() <= REQUESTS, "{n}");
            assert_eq!(
                recorded.changed.len() + recorded.unchanged.len(),
                recorded.len(),
                "{n}"
            );
            assert!(recorded.bytes <= BYTES, "{n}: {}", recorded.bytes);
            longest = longest.max(recorded.bodies.len());
            let (kept, bytes) = recount(&recorded);
            assert_eq!(bytes, recorded.bytes, "{n}");
            // バイト数の上限で、古い中身が実際に捨てられている (数の上限だけで収まっているのではない)。
            squeezed += usize::from(len <= BYTES && kept <= kept_before);
            // いま答えた依頼は、必ず覚えている。
            match recorded.find(&id(n), b"r") {
                Some(Known::Response(kept)) => assert_eq!(kept, response(n, len)),
                Some(Known::Outcome(known)) => {
                    assert!(len > BYTES, "{n}");
                    assert_eq!(known, outcome(n % 2 == 0));
                }
                _ => panic!("{n} を覚えていない"),
            }
            // 覚えているのは、それぞれの列の新しい側の REQUESTS 個。それより古いものは忘れている。
            if n >= 2 * REQUESTS {
                assert!(recorded.find(&id(n - 2 * REQUESTS), b"r").is_none(), "{n}");
                assert!(
                    recorded.find(&id(n - 2 * REQUESTS + 2), b"r").is_some(),
                    "{n}"
                );
            }
        }
        assert!(squeezed > 10_000, "{squeezed}");
        // 中身の列は、忘れた `id` を溜め込まない。
        assert!(longest <= 4 * REQUESTS + 16, "{longest}");
    }

    #[test]
    fn a_response_that_was_dropped_for_room_still_stops_the_request_from_running_again() {
        let mut recorded = Recorded::new(8, 100);
        recorded.insert(id(1), b"", true, outcome(true), &response(1, 60));
        recorded.insert(id(2), b"", false, outcome(false), &response(2, 60));
        assert!(matches!(
            recorded.find(&id(1), b""),
            Some(Known::Outcome(known)) if known == outcome(true)
        ));
        assert!(matches!(
            recorded.find(&id(2), b""),
            Some(Known::Response(_))
        ));
        assert_eq!(recorded.bytes, 60);
        // 依頼の 1 行も、バイト数に入る。
        recorded.insert(id(3), &[b'x'; 50], true, outcome(true), &response(3, 50));
        assert_eq!(recorded.bytes, 100);
        assert!(matches!(
            recorded.find(&id(2), b""),
            Some(Known::Outcome(_))
        ));
        // 数の上限が 0 なら、何も覚えない。
        let mut nothing = Recorded::new(0, 100);
        nothing.insert(id(1), b"", true, outcome(true), &response(1, 10));
        assert!(nothing.find(&id(1), b"").is_none());
    }

    /// レビュー (#84): 1 つで上限を超える応答が来ると、それまでに覚えた応答をすべて捨てていた。
    #[test]
    fn a_response_larger_than_the_whole_budget_is_not_kept_and_leaves_the_others_alone() {
        let mut recorded = Recorded::new(8, 100);
        recorded.insert(id(1), b"", true, outcome(true), &response(1, 40));
        recorded.insert(id(2), b"", false, outcome(false), &response(2, 40));
        recorded.insert(id(3), b"", true, outcome(true), &response(3, 101));
        for kept in [1, 2] {
            assert!(
                matches!(recorded.find(&id(kept), b""), Some(Known::Response(r)) if r == response(kept, 40)),
                "{kept}"
            );
        }
        assert!(matches!(
            recorded.find(&id(3), b""),
            Some(Known::Outcome(known)) if known == outcome(true)
        ));
        assert_eq!(recount(&recorded), (2, 80));
    }

    /// 枠を使うのは: 何かを変えた依頼は 1 つめの列、何も変えなかった依頼は 2 つめの列。
    /// レビュー (#84): 断られた依頼が、通った依頼の覚え書きを押し出していた。
    #[test]
    fn requests_that_changed_nothing_never_push_out_one_that_changed_something() {
        let mut recorded = Recorded::new(4, 1000);
        recorded.insert(id(0), b"", true, outcome(true), &response(0, 10));
        for n in 1..=1000 {
            recorded.insert(id(n), b"", false, outcome(false), &response(n, 10));
        }
        assert!(matches!(
            recorded.find(&id(0), b""),
            Some(Known::Response(r)) if r == response(0, 10)
        ));
        assert_eq!(recorded.len(), 5);
        // 何も変えなかった依頼は、新しい 4 つだけ。
        assert!(recorded.find(&id(996), b"").is_none());
        assert!(recorded.find(&id(997), b"").is_some());
        // 何かを変えた依頼を 4 つ足すと、最初のものが押し出される。
        for n in 1001..=1004 {
            recorded.insert(id(n), b"", true, outcome(true), &response(n, 10));
        }
        assert!(recorded.find(&id(0), b"").is_none());
        assert!(recorded.find(&id(997), b"").is_some());
    }

    #[test]
    fn when_the_document_is_replaced_every_body_is_dropped_and_every_outcome_stays() {
        let (a, b) = (DocumentId::named(b"a"), DocumentId::named(b"b"));
        let mut recorded = Recorded::new(8, 1000);
        // 最初に文書を知るときは、何も捨てない。
        recorded.insert(id(1), b"", false, outcome(false), &response(1, 10));
        assert!(!recorded.observe(a));
        recorded.insert(id(2), b"", true, outcome(true), &response(2, 10));
        assert!(!recorded.observe(a));
        assert_eq!(recount(&recorded), (2, 20));
        assert!(recorded.observe(b));
        assert_eq!(recount(&recorded), (0, 0));
        assert_eq!((recorded.bytes, recorded.bodies.len()), (0, 0));
        assert!(matches!(
            recorded.find(&id(1), b""),
            Some(Known::Outcome(known)) if known == outcome(false)
        ));
        assert!(matches!(
            recorded.find(&id(2), b""),
            Some(Known::Outcome(known)) if known == outcome(true)
        ));
        // 替わったあとに覚えた中身は残る。
        recorded.insert(id(3), b"", true, outcome(true), &response(3, 10));
        assert!(!recorded.observe(b));
        assert!(matches!(
            recorded.find(&id(3), b""),
            Some(Known::Response(_))
        ));
    }
}
