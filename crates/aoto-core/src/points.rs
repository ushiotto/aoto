//! 線の点の並びを、前から後へ変える違い ([`PointsEdit`])。
//!
//! 曲の時間の線 ([`crate::Track::lines`]) は長くなるので、履歴は、前と後の線を丸ごとではなく、違う点だけを持つ。両端のそろった点は数だけを
//! 覚えるので、4,096 点の線の 1 点を動かす段は、2 点の大きさで済む。

use serde::{Deserialize, Serialize};

use crate::envelope::EnvelopePoint;
use crate::history::Direction;

/// 点の並びの書き換え: 頭の `head` 点と、終わりの `tail` 点はそのままで、あいだの `removed` が `added` になる。
///
/// 点のない線はないので、点がひとつもないことは、線がないこと。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PointsEdit {
    head: usize,
    tail: usize,
    removed: Vec<EnvelopePoint>,
    added: Vec<EnvelopePoint>,
}

/// `a` と `b` の、頭からそろっている数。
fn alike<'a>(
    a: impl Iterator<Item = &'a EnvelopePoint>,
    b: impl Iterator<Item = &'a EnvelopePoint>,
) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

/// `points` の、頭の `head` 点と終わりの `tail` 点のあいだ。
fn between(points: &[EnvelopePoint], head: usize, tail: usize) -> Option<&[EnvelopePoint]> {
    points.get(head..points.len().checked_sub(tail)?)
}

impl PointsEdit {
    /// `before` を `after` にする、いちばん小さい書き換え。
    pub(crate) fn new(before: &[EnvelopePoint], after: &[EnvelopePoint]) -> Self {
        let head = alike(before.iter(), after.iter());
        let (_, old) = before.split_at(head);
        let (_, new) = after.split_at(head);
        let tail = alike(old.iter().rev(), new.iter().rev());
        let own = |rest: &[EnvelopePoint]| between(rest, 0, tail).unwrap_or_default().to_vec();
        Self {
            head,
            tail,
            removed: own(old),
            added: own(new),
        }
    }

    /// `points` に当てたもの。`points` が、覚えている前 (`Back` なら後) の並びでなければ `None`。
    pub(crate) fn applied(
        &self,
        points: &[EnvelopePoint],
        direction: Direction,
    ) -> Option<Vec<EnvelopePoint>> {
        let (from, to) = direction.pick(&self.removed, &self.added);
        if between(points, self.head, self.tail)? != from.as_slice() {
            return None;
        }
        let head = points.get(..self.head)?;
        let tail = points.get(points.len().checked_sub(self.tail)?..)?;
        Some([head, to, tail].concat())
    }

    /// 何も変えないか。
    pub(crate) fn changes_nothing(&self) -> bool {
        self.removed == self.added
    }

    /// 前にも後にも、線があるか。なければ、線を作るか、消す書き換え。
    pub(crate) fn keeps_the_line(&self) -> bool {
        let kept = self.head > 0 || self.tail > 0;
        kept || !(self.removed.is_empty() || self.added.is_empty())
    }

    /// 続けて `next` を当てるのと同じ、1 つの書き換え。あいだの並びが合わないか、2 つが離れていて、すき間の点が分からなければ `None`。
    pub(crate) fn followed_by(&self, next: &Self) -> Option<Self> {
        // 2 つの書き換えのあいだの並びを、`self` は後の姿、`next` は前の姿として知っている。
        let (mine, theirs) = (self.added.len(), next.removed.len());
        let length = self.head.checked_add(mine)?.checked_add(self.tail)?;
        if next.head.checked_add(theirs)?.checked_add(next.tail) != Some(length) {
            return None;
        }
        let (head, tail) = (self.head.max(next.head), self.tail.max(next.tail));
        // どちらも知っている点は、同じはず。離れていれば、ここで取り出せない。
        let shared = |own: &'_ Self, points: &'_ [EnvelopePoint]| {
            let points = between(points, head - own.head, tail - own.tail)?;
            Some(points.to_vec())
        };
        if shared(self, &self.added)? != shared(next, &next.removed)? {
            return None;
        }
        // 相手だけが知っている点は、自分は触っていない: 頭のほうと、終わりのほう。
        let wrapped =
            |inner: &[EnvelopePoint], outer: &[EnvelopePoint], (own, other): (&Self, &Self)| {
                let before = outer.get(..own.head.saturating_sub(other.head))?;
                let after = own.tail.saturating_sub(other.tail);
                let after = outer.get(outer.len().checked_sub(after)?..)?;
                Some([before, inner, after].concat())
            };
        let removed = wrapped(&self.removed, &next.removed, (self, next))?;
        let added = wrapped(&next.added, &self.added, (next, self))?;
        let joined = Self::new(&removed, &added);
        let (head, tail) = (self.head.min(next.head), self.tail.min(next.tail));
        // 行って戻れば、違いはない。`new` と同じく、すべての点を、頭からそろった点として数える。
        let (head, tail) = if joined.changes_nothing() {
            (head + tail, 0)
        } else {
            (head, tail)
        };
        Some(Self {
            head: joined.head + head,
            tail: joined.tail + tail,
            ..joined
        })
    }

    /// ヒープに持つ大きさ (バイト)。
    pub(crate) fn heap_bytes(&self) -> usize {
        size_of_val(self.removed.as_slice()) + size_of_val(self.added.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::envelope::PointShape;
    use crate::parameters::ParamValue;

    /// 値の種類が少ないので、そろった点も、離れた書き換えも、よく出る。
    fn line() -> impl Strategy<Value = Vec<EnvelopePoint>> {
        let point = (0u8..12, 0u8..2);
        prop::collection::vec(point, 0..9).prop_map(|mut points| {
            points.sort_unstable();
            points.dedup_by_key(|own| own.0);
            let points = points.into_iter().map(|(beat, value)| EnvelopePoint {
                beat: f64::from(beat),
                value: ParamValue::Number(f32::from(value)),
                shape: PointShape::Linear,
            });
            points.collect()
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20_000))]

        /// 違いを当てれば後に、逆に当てれば前に、ビットまで戻る。違わない点は持たない。
        #[test]
        fn an_edit_is_the_whole_replacement(before in line(), after in line()) {
            let edit = PointsEdit::new(&before, &after);
            prop_assert_eq!(edit.applied(&before, Direction::Forward), Some(after.clone()));
            prop_assert_eq!(edit.applied(&after, Direction::Back), Some(before.clone()));
            prop_assert_eq!(edit.changes_nothing(), before == after);
            prop_assert_eq!(edit.keeps_the_line(), !before.is_empty() && !after.is_empty());
            let ends = edit.removed.first().zip(edit.added.first());
            prop_assert!(ends.is_none_or(|(old, new)| old != new));
            let ends = edit.removed.last().zip(edit.added.last());
            prop_assert!(ends.is_none_or(|(old, new)| old != new));
        }

        /// 覚えている並びでなければ、当てない: 当たるなら、逆に当てれば元に戻る。
        #[test]
        fn an_edit_of_another_line_is_refused(before in line(), after in line(), other in line()) {
            let edit = PointsEdit::new(&before, &after);
            if let Some(made) = edit.applied(&other, Direction::Forward) {
                prop_assert_eq!(other.len(), before.len());
                prop_assert_eq!(edit.applied(&made, Direction::Back), Some(other));
            }
        }

        /// 2 つを 1 つにしたものは、前から後への違いそのもの。1 つにならないのは、2 つのあいだに、どちらも知らない点があるときだけ。
        #[test]
        fn two_edits_join_into_the_edit_of_both(a in line(), b in line(), c in line()) {
            let (first, second) = (PointsEdit::new(&a, &b), PointsEdit::new(&b, &c));
            let apart = first.head + first.added.len() < second.head
                || second.head + second.removed.len() < first.head;
            match first.followed_by(&second) {
                Some(joined) => {
                    prop_assert_eq!(&joined, &PointsEdit::new(&a, &c));
                }
                None => prop_assert!(apart),
            }
            prop_assert!(!apart || first.followed_by(&second).is_none());
        }

        /// あいだの並びが、どちらも知っている点で食い違う 2 つは、長さが合っても 1 つにしない。
        #[test]
        fn edits_that_do_not_meet_are_not_joined(a in line(), b in line(), other in line(), c in line()) {
            let (first, second) = (PointsEdit::new(&a, &b), PointsEdit::new(&other, &c));
            let known = |own: &PointsEdit, points: &[EnvelopePoint], at: usize| {
                (own.head..points.len() - own.tail).contains(&at)
            };
            let differs = b.len() == other.len()
                && (0..b.len()).any(|at| {
                    b[at] != other[at]
                        && known(&first, &b, at)
                        && known(&second, &other, at)
                });
            prop_assert!(!differs || first.followed_by(&second).is_none());
        }

        /// 行って戻る 2 つは、何も変えない 1 つになる。
        #[test]
        fn there_and_back_is_no_edit(a in line(), b in line()) {
            let joined = PointsEdit::new(&a, &b).followed_by(&PointsEdit::new(&b, &a));
            prop_assert_eq!(joined, Some(PointsEdit::new(&a, &a)));
        }
    }
}
