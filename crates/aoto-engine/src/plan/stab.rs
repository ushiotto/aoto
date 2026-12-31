//! 「ある tick をまたいでいるノート」を引く木。

use std::ops::ControlFlow;

use super::clip::{Id, Span, Table, NONE};

/// 区間の木の節。`center` をまたぐノート (`start < center <= end`) を持つ。
/// 左の子は `center` より前で終わるもの、右の子は `center` 以降に始まるもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Node {
    center: u64,
    /// この節のノートが、`by_start` と `by_end` のどこにあるか (どちらも同じ場所)。
    first: Id,
    count: Id,
    /// 子の節の番号。なければ [`NONE`]。
    left: Id,
    right: Id,
}

/// 「ある tick をまたいでいるノート」を引く木 (中心で分ける区間の木)。ノートは添字で持ち、位置は表から引く。
///
/// 深さは `log2(端の tick の種類) + 1` 以下: 節は、端の tick を小さい順に並べた列の真ん中で分ける。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StabTree {
    nodes: Vec<Node>,
    /// 節ごとに、発音の早い順。
    by_start: Vec<Id>,
    /// 節ごとに、消音の遅い順。
    by_end: Vec<Id>,
    root: Id,
}

impl StabTree {
    pub(super) fn new(spans: Vec<Span>) -> Self {
        let mut ticks: Vec<u64> = spans
            .iter()
            .flat_map(|span| [span.start, span.end])
            .collect();
        ticks.sort_unstable();
        ticks.dedup();
        let mut tree = Self {
            nodes: Vec::new(),
            by_start: Vec::with_capacity(spans.len()),
            by_end: Vec::with_capacity(spans.len()),
            root: NONE,
        };
        tree.root = tree.grow(spans, &ticks);
        tree.nodes.shrink_to_fit();
        tree
    }

    /// `spans` (端はどれも `ticks` にある) の木を作り、根の番号を返す (空なら [`NONE`])。
    fn grow(&mut self, spans: Vec<Span>, ticks: &[u64]) -> Id {
        let (before, rest) = ticks.split_at(ticks.len() / 2);
        let (Some(center), false) = (rest.first().copied(), spans.is_empty()) else {
            return NONE;
        };
        let mut here = Vec::new();
        let mut left = Vec::new();
        let mut right = Vec::new();
        for span in spans {
            if span.end < center {
                left.push(span);
            } else if span.start >= center {
                right.push(span);
            } else {
                here.push(span);
            }
        }
        // 節の数は端の tick の種類 (ノートの数の 2 倍以下) を超えず、ノートの数は MAX_NOTES_PER_CLIP 以下。どれも 16 bit に入る。
        let (Ok(index), Ok(first), Ok(count)) = (
            Id::try_from(self.nodes.len()),
            Id::try_from(self.by_start.len()),
            Id::try_from(here.len()),
        ) else {
            return NONE;
        };
        here.sort_unstable_by_key(|span| (span.start, span.note));
        self.by_start.extend(here.iter().map(|span| span.note));
        here.sort_unstable_by_key(|span| (std::cmp::Reverse(span.end), span.note));
        self.by_end.extend(here.iter().map(|span| span.note));
        self.nodes.push(Node {
            center,
            first,
            count,
            left: NONE,
            right: NONE,
        });
        let left = self.grow(left, before);
        // 端が 1 種類しかなければ、右に行くノートはない (始まりと終わりは違う tick)。同じ列で潜り続けない。
        let right = self.grow(right, if before.is_empty() { &[] } else { rest });
        if let Some(node) = self.nodes.get_mut(usize::from(index)) {
            node.left = left;
            node.right = right;
        }
        index
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.root == NONE
    }

    /// 根から、`point` をまたぐノートのありうる節を順に。渡すのは、節と、その節のノートを読む列 (またぐものが、必ず先に並ぶ)。
    fn path(&self, point: u64) -> impl Iterator<Item = (Side, &[Id])> {
        let mut next = self.root;
        std::iter::from_fn(move || {
            let node = self.nodes.get(usize::from(next))?;
            let side = point.cmp(&node.center);
            let range = usize::from(node.first)..usize::from(node.first) + usize::from(node.count);
            // 中心より前なら発音の早い順に、後なら消音の遅い順に、またがなくなるところまで読む。
            let ids = match side {
                Side::Greater => &self.by_end,
                Side::Less | Side::Equal => &self.by_start,
            };
            next = match side {
                Side::Equal => NONE,
                Side::Less => node.left,
                Side::Greater => node.right,
            };
            Some((side, ids.get(range).unwrap_or_default()))
        })
    }

    /// `start < point <= end` のノートを、はじめの `skip` 個を飛ばして、`found` に渡す。`found` が止めたら、そこまで。
    /// 順は [`Self::place`] の小さい順。読んだノートの数を `visited` に足す。
    pub(crate) fn stab(
        &self,
        table: &Table,
        (point, mut skip): (u64, usize),
        visited: &mut u64,
        mut found: impl FnMut(Span) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        for (side, mut ids) in self.path(point) {
            if skip > 0 {
                let run = crossing(ids, table, (point, side), visited);
                ids = ids.get(skip.min(run)..).unwrap_or_default();
                skip = skip.saturating_sub(run);
            }
            for id in ids {
                let span = table.span(*id, visited);
                let Some(span) = span.filter(|span| crosses(span, point, side)) else {
                    break;
                };
                found(span)?;
            }
        }
        ControlFlow::Continue(())
    }

    /// [`Self::stab`] が渡すノートの数。節ごとの二分探索で数える。
    pub(crate) fn count(&self, table: &Table, point: u64, visited: &mut u64) -> usize {
        let path = self.path(point);
        path.map(|(side, ids)| crossing(ids, table, (point, side), visited))
            .sum()
    }

    /// `start < point <= end` のノート `(start, end)` が、[`Self::stab`] の順のどこに来るか (同じなら、添字の順)。
    pub(crate) fn place(&self, (start, end): (u64, u64), point: u64) -> (u32, u64) {
        let mut next = self.root;
        let mut depth = 0;
        while let Some(node) = self.nodes.get(usize::from(next)) {
            next = if end < node.center {
                node.left
            } else if start >= node.center {
                node.right
            } else {
                let late = point > node.center;
                return (depth, if late { u64::MAX - end } else { start });
            };
            depth += 1;
        }
        (depth, start)
    }
}

/// `point` が、節の中心のどちら側にあるか。
type Side = std::cmp::Ordering;

/// 節のノート (中心をまたぐ) が、中心の `side` にある `point` もまたぐか。
const fn crosses(span: &Span, point: u64, side: Side) -> bool {
    match side {
        Side::Equal => true,
        Side::Less => span.start < point,
        Side::Greater => span.end >= point,
    }
}

/// 節の列 `ids` の頭から、`point` をまたぐものがいくつ続くか。
fn crossing(ids: &[Id], table: &Table, (point, side): (u64, Side), visited: &mut u64) -> usize {
    ids.partition_point(|id| {
        let span = table.span(*id, visited);
        span.is_some_and(|span| crosses(&span, point, side))
    })
}
