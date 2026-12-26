//! アルペジエーターのための索引: ある時刻に、どのノートを押さえているか。
//!
//! 発音と消音を順に追うのではなく、時刻から直接引く ([`ClipPlan::fingers`])。どこから鳴らし始めても、答えは同じ。
//! アルペジエーターのあるトラックのクリップだけが持つ。

use std::ops::Range;

use super::{ClipPlan, Id, Latest, Span, Table, NONE};
use crate::notes::{Reading, Tones};

/// 1 度に押さえていられるノートの数。超えたら、新しいものを残す。発音の数と同じ。
pub(crate) const FINGERS: usize = crate::voices::VOICES_PER_TRACK;

/// 鳴るノートすべて (長いものも短いものも) を、発音の早い順に引く索引。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepIndex {
    /// 発音の tick の順 (同じなら低いほう、その次は並び順)。
    by_start: Vec<Id>,
    latest: Latest,
    /// `by_start` のノートごとに、そのひと続き (重なってつながるノート) の、最初のノートの場所。
    phrase: Vec<Id>,
}

impl StepIndex {
    pub(super) fn new(spans: &[Span], pitch: impl Fn(Id) -> u8) -> Self {
        let mut spans = spans.to_vec();
        spans.sort_unstable_by_key(|span| (span.start, pitch(span.note), span.note));
        let (mut first, mut until) = (0, 0);
        let phrase = (0..NONE).zip(&spans).map(|(place, span)| {
            // 前のノートがすべて離れてから (同時でもよい) 始まるノートは、新しく弾き始めたもの。
            if span.start >= until {
                first = place;
            }
            until = until.max(span.end);
            first
        });
        let phrase = phrase.collect();
        let by_start: Vec<Id> = spans.iter().map(|span| span.note).collect();
        let mut ends = vec![0; usize::from(NONE)];
        for span in &spans {
            if let Some(end) = ends.get_mut(usize::from(span.note)) {
                *end = span.end;
            }
        }
        Self {
            latest: Latest::new(&by_start, |id| {
                ends.get(usize::from(id)).copied().unwrap_or(0)
            }),
            by_start,
            phrase,
        }
    }

    fn span(&self, place: usize, table: &Table, visited: &mut u64) -> Option<Span> {
        table.span(*self.by_start.get(place)?, visited)
    }
}

impl Latest {
    /// 列の先頭から `prefix` 個のうち、消音が `bound` 以降のものの場所を、列の後ろ (発音の遅いほう) から `limit` 個まで
    /// `found` に渡す。読むノートの数は [`each`](Latest::each) と同じ。
    fn newest(
        &self,
        table: &Table,
        (prefix, bound): (usize, u64),
        limit: usize,
        visited: &mut u64,
        found: &mut impl FnMut(usize),
    ) {
        // まだ見ていない節 (番号、持っている葉の最初と最後の手前)。深さは 16 段まで。
        let mut waiting = [(0usize, 0usize, 0usize); 20];
        let mut depth = 1;
        if let Some(root) = waiting.first_mut() {
            *root = (1, 0, self.leaves);
        }
        let mut left = limit;
        while left > 0 && depth > 0 {
            depth -= 1;
            let Some((node, first, last)) = waiting.get(depth).copied() else {
                return;
            };
            let id = self.nodes.get(node).copied().filter(|id| *id != NONE);
            let Some(id) = id.filter(|_| first < prefix) else {
                continue;
            };
            if table.span(id, visited).is_none_or(|span| span.end < bound) {
                continue;
            }
            if last - first <= 1 {
                found(first);
                left -= 1;
                continue;
            }
            let middle = first + (last - first) / 2;
            // 後ろの半分を先に見る。
            let halves = [(node * 2, first, middle), (node * 2 + 1, middle, last)];
            for half in halves {
                if let Some(place) = waiting.get_mut(depth) {
                    *place = half;
                    depth += 1;
                }
            }
        }
    }
}

/// 見つけたノートの、発音の時刻と場所。
struct Found {
    list: [(u64, usize); FINGERS * 3],
    count: usize,
}

impl Found {
    fn add(&mut self, on: u64, place: usize) {
        if let Some(own) = self.list.get_mut(self.count) {
            *own = (on, place);
            self.count += 1;
        }
    }

    /// 弾いた順に、重なりを除いて、新しいほうから [`FINGERS`] 個。
    fn newest(&mut self) -> &[(u64, usize)] {
        let list = self.list.get_mut(..self.count).unwrap_or_default();
        list.sort_unstable();
        let mut kept = 0;
        for at in 0..list.len() {
            let own = list.get(at).copied();
            let same = kept > 0 && own == list.get(kept - 1).copied();
            if let (false, Some(own), Some(place)) = (same, own, list.get_mut(kept)) {
                *place = own;
                kept += 1;
            }
        }
        let list = list.get(..kept).unwrap_or_default();
        list.get(kept.saturating_sub(FINGERS)..).unwrap_or_default()
    }
}

impl ClipPlan {
    /// アルペジエーターのための索引があるか。
    pub(super) const fn is_stepped(&self) -> bool {
        self.steps.is_some()
    }

    /// `reading` の時刻 (クリップの頭からの tick) に押さえているノートを、弾いた順に `tones` に入れ、いちばん新しい発音の
    /// 時刻を返す (まだ 1 つも弾いていなければ `None`)。読んだノートの数を `visited` に足す。
    ///
    /// 押さえているのは、次のどれか。多ければ新しいほうから [`FINGERS`] 個。
    ///
    /// - 発音がその時刻か前で、消音がその時刻より後。
    /// - 前のステップの頭より後に発音した (もう離れていても: ステップより短いノートも、1 度は鳴る)。
    /// - `hold` なら、いちばん新しいひと続き (重なってつながるノート) の、もう離れたもの。
    ///
    /// ノートはループの回ごとに弾き直す。同じノートは、いちばん新しい回だけを見る。
    pub(crate) fn fingers(
        &self,
        reading: Reading,
        visited: &mut u64,
        tones: &mut Tones,
    ) -> Option<i64> {
        let index = self.steps.as_ref()?;
        let at = u64::try_from(reading.at).ok()?;
        let base = at / self.length * self.length;
        let point = at - base;
        let count = index.by_start.len();
        let mut before = |bound: u64| {
            index.by_start.partition_point(|id| {
                let span = self.table.span(*id, visited);
                span.is_some_and(|span| span.start < bound)
            })
        };
        // この回で、もう発音したノート。
        let begun = before(point + 1);
        // この回と、前の回 (この回ではまだ発音していないノート) の、窓に入る範囲。
        let window = |base: u64| (at + 1).saturating_sub(reading.step).saturating_sub(base);
        let here = before(window(base)).min(begun)..begun;
        let past = base.checked_sub(self.length);
        let earlier = past.map(|past| (past, before(window(past)).clamp(begun, count)..count));
        let newest = match (begun.checked_sub(1), past) {
            (Some(place), _) => (base, place),
            (None, Some(past)) => (past, count.checked_sub(1)?),
            (None, None) => return None,
        };
        let mut found = Found {
            list: [(0, 0); FINGERS * 3],
            count: 0,
        };
        let mut take = |base: u64, range: Range<usize>, visited: &mut u64| {
            for place in range.rev().take(FINGERS) {
                if let Some(span) = index.span(place, &self.table, visited) {
                    found.add(base + span.start, place);
                }
            }
        };
        take(base, here, visited);
        if let Some((past, range)) = earlier {
            take(past, range, visited);
        }
        let (newest_base, newest_place) = newest;
        if reading.hold {
            let first = index.phrase.get(newest_place).copied().unwrap_or(0);
            take(newest_base, usize::from(first)..newest_place + 1, visited);
        } else {
            let mut places = [0; FINGERS];
            let mut held = 0;
            index.latest.newest(
                &self.table,
                (begun, point + 1),
                FINGERS,
                visited,
                &mut |place| {
                    if let Some(own) = places.get_mut(held) {
                        *own = place;
                        held += 1;
                    }
                },
            );
            for place in places.iter().take(held) {
                take(base, *place..place + 1, visited);
            }
        }
        for (_, place) in found.newest() {
            let id = index.by_start.get(*place).copied().unwrap_or(NONE);
            if let Some(note) = self.table.note(usize::from(id)) {
                tones.add(i32::from(note.pitch), note.velocity);
            }
        }
        let span = index.span(newest_place, &self.table, visited)?;
        i64::try_from(newest_base + span.start).ok()
    }
}
