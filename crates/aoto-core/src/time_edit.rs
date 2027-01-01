//! 曲の時間を、入れる・抜く (`arrange-insert-time`・`arrange-delete-time`)。
//!
//! # 決まりは 1 つ: 継ぎ目からあとが動き、手前は動かない
//!
//! 曲の時間にあるものすべてに同じ決まりを当てる。どう動くかを決めるのは [`TimeEdit`] だけで、下の 3 つは、ものごとの切り口を決める。
//! 曲の時間にあるものを増やしたら、[`Project::retimed`] に 1 行足す。
//!
//! - **配置**: 継ぎ目に掛かるものは、そこで分ける (切った端のフェードは 0)。抜くところにあるものは消える。
//! - **線**: 入れた時間は、手前の値を保つ。抜いたところの左右は、それぞれの値のままで、違えば段になる ([`respaced`])。
//! - **ループとパンチ**: 端が動く。`[at, at + by)` ちょうどの範囲だけは、入れた時間の上に残る。短くなりすぎるものは、そのまま。
//!
//! 動かないもの: クリップの中身、スロット、起動、LFO の位相 (曲の頭から数える)、メトロノーム、再生位置。

use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::change::{line_change, Change};
use crate::command::{Command, CommandError};
use crate::envelope::{Automated, Envelope, EnvelopePoint, PointShape};
use crate::ids::{ClipId, IdAllocator, TrackId};
use crate::parameters::ParamValue;
use crate::project::{Project, Track};
use crate::song::{clear, Laid, Moved, Placement, SongPlace};
use crate::stroke;
use crate::time::Beats;
use crate::transport::{check_span, Span, MAX_SONG_BEATS};
use crate::value_error::ValueError;

/// 時間と一緒に、曲から消えたものの数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct RemovedTime {
    /// 残りのひとつもない配置。
    pub placements: usize,
    /// 曲の時間の線の点。
    pub points: usize,
    /// 途中の拍子の変化。
    pub signatures: usize,
    /// 途中のテンポの変化。置くコマンドができるまで (#306)、答えには出さない。
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub tempos: usize,
}

/// 曲の時間の、入れ方・抜き方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TimeEdit {
    /// `at` に、長さ `by` を入れる。
    Insert { at: Beats, by: Beats },
    /// `from` から `to` の手前までを抜く。
    Delete { from: Beats, to: Beats },
}

impl TimeEdit {
    pub(crate) fn insert(at: Beats, by: Beats) -> Result<Self, CommandError> {
        if by == Beats::ZERO {
            return Err(ValueError::NoTimeToInsert.into());
        }
        Ok(Self::Insert { at, by })
    }

    pub(crate) fn delete(from: Beats, to: Beats) -> Result<Self, CommandError> {
        if from >= to {
            return Err(ValueError::BackwardsRange.into());
        }
        Ok(Self::Delete { from, to })
    }

    /// 消える範囲。入れるなら、継ぎ目に長さ 0。
    pub(crate) const fn hole(self) -> (Beats, Beats) {
        match self {
            Self::Insert { at, .. } => (at, at),
            Self::Delete { from, to } => (from, to),
        }
    }

    /// 位置 `beat` の行き先。消える範囲の中なら、継ぎ目。
    pub(crate) fn place(self, beat: Beats) -> Beats {
        let (from, to) = self.hole();
        let Some(past) = beat.checked_sub(to) else {
            return beat.min(from);
        };
        let seam = match self {
            Self::Insert { at, by } => at.saturating_add(by),
            Self::Delete { from, .. } => from,
        };
        seam.saturating_add(past)
    }

    /// 範囲の行き先。`None` なら、変わらない。
    ///
    /// 継ぎ目で終わる範囲は、手前にあるものなので、延びない (そこで終わる配置と同じ)。
    fn ranged(self, own: &Span) -> Result<Option<(f64, f64)>, CommandError> {
        let Some(range) = own.beats() else {
            return Ok(None);
        };
        let (start, end) = (range.start(), range.end());
        if let Self::Insert { at, by } = self {
            if end <= at || (start, end) == (at, at.saturating_add(by)) {
                return Ok(None);
            }
        }
        let to = (self.place(start), self.place(end));
        if to == (start, end) {
            return Ok(None);
        }
        let to = (to.0.to_f64(), to.1.to_f64());
        if to.1 > MAX_SONG_BEATS {
            return Err(past_the_song(to.1));
        }
        Ok(check_span(to.0, to.1).is_ok().then_some(to))
    }
}

fn past_the_song(end: f64) -> CommandError {
    ValueError::PastTheSong { end }.into()
}

/// 点の拍を、時計の tick で。
fn tick(point: &EnvelopePoint) -> Result<Beats, CommandError> {
    Beats::from_f64(point.beat).map_err(|error| ValueError::from(error).into())
}

fn point(beat: Beats, value: ParamValue, shape: PointShape) -> EnvelopePoint {
    EnvelopePoint {
        beat: beat.to_f64(),
        value,
        shape,
    }
}

/// `from` から `to` への線の、`at` での値。`to` がなければ、`from` のまま。
fn value(
    target: Automated,
    from: &EnvelopePoint,
    to: Option<&EnvelopePoint>,
    at: Beats,
) -> Result<ParamValue, CommandError> {
    let knot = |own: &EnvelopePoint| tick(own).map(|at| (at.ticks(), own.value, own.shape));
    let to = to.map(knot).transpose()?;
    Ok(stroke::between(target, knot(from)?, to, at.ticks()))
}

/// `at` が、`from` から `to` までのどこか (0 から 1)。
fn share(from: &EnvelopePoint, to: &EnvelopePoint, at: Beats) -> Result<f64, CommandError> {
    let (from, to) = (tick(from)?.ticks(), tick(to)?.ticks());
    Ok(stroke::part_of(from, to, at.ticks()))
}

/// 線の点を、継ぎ目の左、消えるところ、右に分けたもの。
struct Parts<'a> {
    target: Automated,
    left: &'a [EnvelopePoint],
    inside: &'a [EnvelopePoint],
    right: &'a [EnvelopePoint],
    /// 右の点の、行き先。
    moved: Vec<EnvelopePoint>,
    /// 右の 1 つめの点が、消える範囲の終わりちょうどにあるか。
    begins: bool,
}

impl<'a> Parts<'a> {
    fn of(line: &'a Envelope, edit: TimeEdit) -> Result<Self, CommandError> {
        let points = line.points.as_slice();
        let ticks = points.iter().map(tick).collect::<Result<Vec<_>, _>>()?;
        let (from, to) = edit.hole();
        let head = ticks.partition_point(|own| *own < from);
        let tail = ticks.partition_point(|own| *own < to);
        let (left, rest) = points.split_at(head);
        let (inside, right) = rest.split_at(tail - head);
        let moved = right.iter().zip(ticks.iter().skip(tail));
        let moved = moved.map(|(point, at)| EnvelopePoint {
            beat: edit.place(*at).to_f64(),
            ..*point
        });
        Ok(Self {
            target: line.target,
            left,
            inside,
            right,
            moved: moved.collect(),
            begins: ticks.get(tail) == Some(&to),
        })
    }

    /// 左の最後の点の、次の点。
    fn next(&self) -> Option<&'a EnvelopePoint> {
        self.inside.first().or(self.right.first())
    }

    /// 左の最後の点が、次の点へ線で動いているか。
    fn rises(&self) -> bool {
        let last = self.left.last();
        last.is_some_and(|own| matches!(own.shape, PointShape::Line(_))) && self.next().is_some()
    }

    /// 左の最後の点から伸びる線が、値を変えるか。平らかは、線の両端で決める: 途中の値は、点のすぐそばなら、丸めると点の値と同じになる。
    fn climbs(&self) -> bool {
        let ends = self.left.last().zip(self.next());
        self.rises() && ends.is_some_and(|(last, next)| last.value != next.value)
    }

    /// 左の点と、最後の点から伸びる線を `at` で切ったときの、後ろの動き方。最後の点は、`at` までのぶんだけ曲がる。平らな線は、切らない。
    fn cut(&self, at: Beats) -> Result<(Vec<EnvelopePoint>, PointShape), CommandError> {
        let mut own = self.left.to_vec();
        let ends = own.last_mut().zip(self.next());
        let Some((last, next)) = ends.filter(|_| self.climbs()) else {
            return Ok((own, PointShape::LINEAR));
        };
        let (head, tail) = last.shape.split(share(last, next, at)?);
        last.shape = head;
        Ok((own, tail))
    }

    /// 左の最後の点から伸びる線の、`at` での値。1 つめの点より手前なら、その値。
    fn reached(&self, at: Beats) -> Result<Option<ParamValue>, CommandError> {
        match self.left.last() {
            Some(last) => value(self.target, last, self.next(), at).map(Some),
            None => Ok(self.next().map(|first| first.value)),
        }
    }

    /// `at` に、長さのある時間を入れた並び。空いたところは、手前の値を保つ。
    fn opened(self, at: Beats, seam: Beats) -> Result<Vec<EnvelopePoint>, CommandError> {
        let (mut own, rest) = self.cut(at)?;
        if let Some(reached) = self.reached(at)?.filter(|_| self.climbs()) {
            if self.begins {
                own.push(point(at, reached, PointShape::LINEAR));
            } else {
                own.push(point(at, reached, PointShape::Hold));
                own.push(point(seam, reached, rest));
            }
        }
        own.extend(self.moved);
        Ok(own)
    }

    /// `from` から `to` の手前までを抜いた並び。左右は、それぞれの値のまま。
    fn closed(self, from: Beats, to: Beats) -> Result<Vec<EnvelopePoint>, CommandError> {
        // 抜いた範囲の終わりで効いている点。なければ、右の点か、1 つめの点の手前。
        let governs = self.inside.last().or(self.left.last());
        let governs = governs.filter(|_| !self.begins);
        let first = self.right.first();
        let after = match governs {
            Some(own) => Some(value(self.target, own, first, to)?),
            None => first.map(|own| own.value),
        };
        let (Some(before), Some(after)) = (self.reached(from)?, after) else {
            return Ok(self.moved);
        };
        if let Some(shape) = self.over_a_gap(from)? {
            let mut own = self.left.to_vec();
            if let Some(last) = own.last_mut() {
                last.shape = shape;
            }
            own.extend(self.moved.into_iter().skip(1));
            return Ok(own);
        }
        // 抜いたのが線の平らなところだけなら、同じ線が続く。曲がった線は、どこも少しずつ違うので、値が同じでも切る。
        let straight = governs.is_some_and(|own| match own.shape {
            PointShape::Hold => true,
            PointShape::Line(bend) => bend.is_none(),
        });
        let goes_on = self.inside.is_empty() && before == after && (straight || !self.climbs());
        if goes_on && governs.is_some() {
            let mut own = self.left.to_vec();
            own.extend(self.moved);
            return Ok(own);
        }
        let (mut own, _) = self.cut(from)?;
        if before != after && (self.rises() || self.left.is_empty()) {
            // 手前の線を、継ぎ目の 1 tick 前で止める。
            if let Some(edge) = from.checked_sub(Beats::from_ticks(1)) {
                (own, _) = self.cut(edge)?;
                let held = self.reached(edge)?.unwrap_or(before);
                if let Some(last) = own.last() {
                    if tick(last)? == edge {
                        own.pop();
                    }
                }
                own.push(point(edge, held, PointShape::Hold));
            }
        }
        if let Some(governs) = governs {
            let last = own.last();
            let steps =
                last.is_some_and(|own| matches!(own.shape, PointShape::Hold) && own.value == after);
            let stays = matches!(governs.shape, PointShape::Hold) || first.is_none();
            if !(steps && stays) {
                let rest = match first {
                    Some(first) => governs.shape.split(share(governs, first, to)?).1,
                    None => governs.shape,
                };
                own.push(point(from, after, rest));
            }
        }
        own.extend(self.moved);
        Ok(own)
    }

    /// 抜くところと右の 1 つめの点が、[`opened`](Self::opened) が線の途中に足した 2 つなら、2 つを除いてつないだ線の動き方。除いても、
    /// 線は同じところを通る。
    fn over_a_gap(&self, seam: Beats) -> Result<Option<PointShape>, CommandError> {
        let (Some(last), [held], [joint, next, ..]) =
            (self.left.last(), self.inside, self.moved.as_slice())
        else {
            return Ok(None);
        };
        let (PointShape::Line(first), PointShape::Hold, PointShape::Line(second)) =
            (last.shape, held.shape, joint.shape)
        else {
            return Ok(None);
        };
        if !self.begins || tick(held)? != seam || held.value != joint.value {
            return Ok(None);
        }
        let bend = first.joined(second);
        let shape = PointShape::Line(bend);
        let whole = EnvelopePoint { shape, ..*last };
        let there = value(self.target, &whole, Some(next), seam)?;
        // つないだ曲がりを同じところで切って、同じ 2 つに戻るなら、同じ線。まっすぐな線は、値だけで分かる。
        let same = bend.split(share(last, next, seam)?) == (first, second);
        Ok((there == joint.value && same).then_some(shape))
    }
}

/// 線 `line` を `edit` に合わせたもの。
///
/// 入れて抜けば、点の数まで元に戻る。線の途中に入れたときだけ、値を保つ点 (`Hold`) と、線の続きを始める点の 2 つを足し、抜くときに、その形を
/// 見分けて両方を除く。継ぎ目に前から点があったなら、足すのは 1 つで、それは `Linear` にする: 書いた人の点は、除かない。
fn respaced(line: &Envelope, edit: TimeEdit) -> Result<Vec<EnvelopePoint>, CommandError> {
    let parts = Parts::of(line, edit)?;
    match edit {
        TimeEdit::Insert { at, .. } => parts.opened(at, edit.place(at)),
        TimeEdit::Delete { from, to } => parts.closed(from, to),
    }
}

/// `track` の曲から `laid` を当てたあとの配置 (並びは問わない)。
fn standing<'a>(track: &'a Track, laid: &'a Laid) -> impl Iterator<Item = &'a Placement> {
    let gone: HashSet<ClipId> = laid.removed.iter().map(|own| own.clip.id).collect();
    let stay = track.song.iter();
    stay.filter(move |own| !gone.contains(&own.clip.id))
        .chain(&laid.added)
}

impl Project {
    /// 曲の時間にあるものすべてを、`edit` に合わせる変更。何も動かなければ、空。
    pub(crate) fn retimed(
        &self,
        edit: TimeEdit,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (cut, moved) = self.placements_retimed(edit, ids)?;
        let mut changes = Laid::changes(cut);
        changes.extend((!moved.is_empty()).then_some(Change::SongMoved { moved }));
        changes.extend(self.lines_retimed(edit)?);
        changes.extend(self.tempos_retimed(edit).map_err(past_the_song)?);
        changes.extend(self.ranges_and_signatures_retimed(edit)?);
        Ok(changes)
    }

    /// トラックごとの切ったものと、動くもの。
    #[expect(clippy::type_complexity, reason = "この 1 か所だけの、2 つの並び")]
    fn placements_retimed(
        &self,
        edit: TimeEdit,
        ids: &mut IdAllocator,
    ) -> Result<(Vec<(TrackId, Laid)>, Vec<Moved>), CommandError> {
        let (mut cut, mut moved) = (Vec::new(), Vec::new());
        for track in &self.tracks {
            let laid = clear(&track.song, &[edit.hole()], ids)?;
            for own in standing(track, &laid) {
                let before = own.place(track.id);
                let start = edit.place(own.start);
                if own.start < edit.hole().1 || start == own.start {
                    continue;
                }
                let end = start.saturating_add(own.length());
                if end.to_f64() > MAX_SONG_BEATS {
                    return Err(past_the_song(end.to_f64()));
                }
                moved.push(Moved {
                    clip_id: own.clip.id,
                    before,
                    after: SongPlace {
                        start,
                        end,
                        ..before
                    },
                });
            }
            if !laid.removed.is_empty() {
                cut.push((track.id, laid));
            }
        }
        Ok((cut, moved))
    }

    fn lines_retimed(&self, edit: TimeEdit) -> Result<Vec<Change>, CommandError> {
        let mut changes = Vec::new();
        for (host, line) in self.song_lines() {
            let points = respaced(line, edit)?;
            if let Some(last) = points.last().filter(|own| own.beat > MAX_SONG_BEATS) {
                return Err(past_the_song(last.beat));
            }
            if points != *line.points {
                let after = Envelope {
                    target: line.target,
                    points: Arc::new(points),
                };
                changes.push(line_change(host, line.target, Some(line), Some(&after)));
            }
        }
        Ok(changes)
    }

    /// ループとパンチと、拍子。範囲は、使っていなくても動かす: あとで入れたときに、同じところを指しているように。
    fn ranges_and_signatures_retimed(&self, edit: TimeEdit) -> Result<Vec<Change>, CommandError> {
        let signatures = self.every_signature().retimed(edit).after;
        if let Some(last) = signatures.changes.last() {
            if last.at.to_f64() > MAX_SONG_BEATS {
                return Err(past_the_song(last.at.to_f64()));
            }
        }
        let mut after = self.transport;
        for own in [&mut after.loop_range, &mut after.punch] {
            if let Some((start, end)) = edit.ranged(own)? {
                (own.start, own.end) = (start, end);
            }
        }
        after.time_signature = signatures.first;
        let before = self.transport;
        let mut changes = Vec::new();
        changes.extend((before != after).then_some(Change::Transport { before, after }));
        changes.extend(
            (self.signatures != signatures.changes).then(|| Change::Signatures {
                before: self.signatures.clone(),
                after: signatures.changes,
            }),
        );
        Ok(changes)
    }

    /// 曲の時間を入れる・抜く `command` の、入れ方・抜き方。ほかのコマンドなら `None`。
    pub(crate) fn time_edit_of(&self, command: &Command) -> Option<TimeEdit> {
        match command {
            Command::ArrangeInsertTime { at, length } => {
                let by = Beats::from_f64(*length).ok()?;
                TimeEdit::insert(self.beats_of(*at).ok()?, by).ok()
            }
            Command::ArrangeDeleteTime { start, end } => {
                TimeEdit::delete(self.beats_of(*start).ok()?, self.beats_of(*end).ok()?).ok()
            }
            _ => None,
        }
    }

    /// 曲の時間を入れる・抜く `command` の変更 `planned` で、曲から消えるもの。ほかの編集と、何も消えないものは `None`。
    pub(crate) fn lost_with_time(
        &self,
        command: &Command,
        planned: &[Change],
    ) -> Option<RemovedTime> {
        let edit = self.time_edit_of(command)?;
        let (from, to) = edit.hole();
        let placements = planned.iter().map(|change| match change {
            Change::Song { removed, added, .. } => {
                let stays = |own: &&Placement| added.iter().all(|new| new.clip.id != own.clip.id);
                removed.iter().filter(stays).count()
            }
            _ => 0,
        });
        let points = self.song_lines().flat_map(|(_, line)| line.points.iter());
        let inside = |own: &&EnvelopePoint| tick(own).is_ok_and(|at| from <= at && at < to);
        let lost = RemovedTime {
            placements: placements.sum(),
            points: points.filter(inside).count(),
            signatures: self.every_signature().retimed(edit).lost,
            tempos: self.every_tempo().retimed(edit).lost,
        };
        (lost.placements + lost.points + lost.signatures + lost.tempos > 0).then_some(lost)
    }
}
