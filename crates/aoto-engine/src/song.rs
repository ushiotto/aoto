//! 曲 (アレンジメント) を鳴らす: 計画の中の配置の並びと、トラックがいまどれを鳴らしているか。
//!
//! # 道は 1 つ
//!
//! 配置は、頭が `start - offset` にあるクリップ。鳴らすクリップと頭を答えるのは、起動したクリップと同じ [`crate::launch::Lane::sounding`]
//! だけで、その先 (途中から鳴らす、索引を引く、エンベロープの時計、ノートのデバイス) は、曲から来たものかどうかを知らない。
//!
//! # 契約
//!
//! - **始まりの拍を含むフレームから鳴り、終わりの拍を含むフレームでは、もう鳴らない** ([`Row::at`])。離すのも、次に入るのも、そのフレーム。
//!   同じフレームでは、離すのが先 (起動し直したときと同じ)。
//! - **入るときは、`offset` から後ろだけ。** 始まりの拍はフレームの頭とは限らないので、フレームの頭から数えると、`offset` より手前で始まる
//!   ノートまで鳴ってしまう ([`Placed::floor`])。手前に始まって伸びているノートは、途中から 1 度だけ鳴る。
//! - **分けただけの配置は、分ける前と同じ音。** 同じ株 ([`aoto_core::Placement::stem`]) で、すき間なく接し、頭も中身も同じものは、
//!   計画を作るときに 1 つへ戻す。エンベロープだけが違うなら、別の 1 つのまま、同じ索引と同じ組 ([`Placed::run`]) を持つ: 声は続き、
//!   線だけが替わる。
//!
//! 曲を鳴らすのは書き出し ([`crate::Offline`]) だけで、1 つの計画を頭から終わりまで鳴らす。ループの折り返しと、分け方の違う計画への
//! 取り替えは、まだない (#49)。

use std::sync::Arc;

use aoto_core::{Beats, Bpm, Clip, ClipContent, ClipId, ClipOrigin, Placement, Project, Track};

use crate::launch::Entry;
use crate::plan::ClipPlan;
use crate::timeline::Timeline;

/// 何を鳴らすか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Play {
    /// 起動しているクリップ。頼んでいないトラックは「止めた」から始まり、曲は鳴らない。
    #[default]
    Launched,
    /// 曲。どのトラックも「曲」から始まり、起動の依頼も、保存されたループも使わない。
    Song,
}

/// 計画の中の配置 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placed {
    pub(crate) start: Beats,
    pub(crate) end: Beats,
    /// クリップの頭 (曲の頭より前なら負)。
    pub(crate) origin: ClipOrigin,
    /// クリップの頭からここまでは、鳴らさない (tick)。
    pub(crate) floor: u64,
    /// 声が続くものどうしで同じ番号。
    pub(crate) run: usize,
    pub(crate) clip: Arc<ClipPlan>,
    /// どのクリップの線で動くか。
    pub(crate) line: ClipId,
}

/// トラック 1 つの配置。始まりの順で、重ならない。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Row(Vec<Placed>);

impl Row {
    /// `track` の曲。`index` は、クリップの索引を作るか、控えから出す。
    pub(crate) fn of(track: &Track, mut index: impl FnMut(&Clip) -> Arc<ClipPlan>) -> Self {
        let mut all: Vec<Placed> = Vec::with_capacity(track.song.len());
        // 1 つ前の配置と、`all` の最後に入っているものの線のもと。
        let mut before: Option<(&Placement, &Clip)> = None;
        for own in &track.song {
            let joined = before.filter(|(last, _)| goes_on(last, own));
            let lined = joined.is_some_and(|(_, line)| line.envelopes == own.clip.envelopes);
            let (run, last) = (all.len(), all.last_mut());
            let (placed, line) = match (joined, last) {
                (Some((_, line)), Some(last)) if lined => {
                    last.end = own.end;
                    before = Some((own, line));
                    continue;
                }
                (Some(_), Some(last)) => (last.clone(), &own.clip),
                _ => {
                    let placed = Placed {
                        start: own.start,
                        end: own.end,
                        origin: origin(own),
                        floor: own.offset.ticks(),
                        run,
                        clip: index(&own.clip),
                        line: own.clip.id,
                    };
                    (placed, &own.clip)
                }
            };
            all.push(Placed {
                start: own.start,
                end: own.end,
                line: line.id,
                ..placed
            });
            before = Some((own, line));
        }
        Self(all)
    }

    pub(crate) fn get(&self, place: usize) -> Option<&Placed> {
        self.0.get(place)
    }

    /// 次のフレームの頭の拍が `before` のフレームで鳴る配置と、その次に見直す拍 (鳴っているものの終わりか、次の始まり)。
    /// 二分探索 1 回。
    fn at(&self, before: Beats) -> (Option<usize>, Option<Beats>) {
        let after = self.0.partition_point(|own| own.start < before);
        let last = after.checked_sub(1);
        let last = last.and_then(|place| Some((place, self.get(place)?)));
        match last.filter(|(_, own)| own.end >= before) {
            Some((place, own)) => (Some(place), Some(own.end)),
            None => (None, self.get(after).map(|next| next.start)),
        }
    }
}

/// クリップの頭が来る、曲の上の位置。
fn origin(own: &Placement) -> ClipOrigin {
    ClipOrigin::at(own.start).moved_back(own.offset)
}

/// `own` が、すぐ前の `last` を分けた残りのままか: 声が続く。
fn goes_on(last: &Placement, own: &Placement) -> bool {
    last.stem.is_some()
        && last.stem == own.stem
        && last.end == own.start
        && origin(last) == origin(own)
        && sounds_the_same(&last.clip, &own.clip)
}

/// ノートの ID のほかは同じ中身か (エンベロープは見ない)。
fn sounds_the_same(a: &Clip, b: &Clip) -> bool {
    a.length_beats.to_bits() == b.length_beats.to_bits()
        && match (&a.content, &b.content) {
            (ClipContent::Notes(a), ClipContent::Notes(b)) => {
                let mut pairs = a.iter().zip(b.iter());
                a.len() == b.len()
                    && pairs.all(|(a, b)| {
                        (a.pitch, a.velocity) == (b.pitch, b.velocity)
                            && a.start.to_bits() == b.start.to_bits()
                            && a.length.to_bits() == b.length.to_bits()
                    })
            }
            (ClipContent::Audio(a), ClipContent::Audio(b)) => a == b,
            (ClipContent::Notes(_), ClipContent::Audio(_))
            | (ClipContent::Audio(_), ClipContent::Notes(_)) => false,
        }
}

/// トラックが、曲のどこを鳴らしているか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Spot {
    /// 鳴らしている配置。
    at: Option<usize>,
    /// 鳴らしている組 ([`Placed::run`])。
    run: Option<usize>,
    /// 組に入った回数。
    entries: u64,
    /// 次に見直す拍。
    next: Option<Beats>,
}

impl Spot {
    pub(crate) const NOWHERE: Self = Self {
        at: None,
        run: None,
        entries: 0,
        next: None,
    };

    pub(crate) fn of<'a>(&self, row: &'a Row) -> Option<&'a Placed> {
        row.get(self.at?)
    }

    pub(crate) const fn next(&self) -> Option<Beats> {
        self.next
    }

    /// いま鳴らしているものに入ったのが、何度めか。
    pub(crate) const fn entry(&self) -> Entry {
        if self.at.is_some() {
            Entry::Song(self.entries)
        } else {
            Entry::Silent
        }
    }

    /// 曲を離れた。入った回数は覚えておく: 戻ってきたときに、前と同じ数にならない。
    pub(crate) const fn leave(&mut self) {
        *self = Self {
            entries: self.entries,
            ..Self::NOWHERE
        };
    }

    /// 次のフレームの頭の拍が `before` のフレームに来た。
    pub(crate) fn go(&mut self, row: &Row, before: Beats) {
        let (at, next) = row.at(before);
        let run = at.and_then(|place| Some(row.get(place)?.run));
        self.entries += u64::from(run != self.run && run.is_some());
        (self.at, self.run, self.next) = (at, run, next);
    }
}

/// `project` の曲の長さ (フレーム)。拍 0 から、最後の配置の終わりまでで、端数は次のフレームへ切り上げる。配置がなければ `None`。
#[must_use]
pub fn song_frames(project: &Project, sample_rate: u32) -> Option<u64> {
    let ends = project.tracks.iter().flat_map(|track| &track.song);
    let end = ends.map(|own| own.end).max()?;
    let rate = aoto_core::SampleRate::clamped(sample_rate);
    let clock = Timeline::new(rate, Bpm::clamped(project.tempo));
    let frame = clock.frame_at(end);
    Some(frame.get() + u64::from(clock.beats_at(frame) < end))
}

#[cfg(test)]
mod tests;

// 見張り役は、デバッグの検査つきのビルドにしかない。
#[cfg(all(test, debug_assertions))]
mod no_alloc;
