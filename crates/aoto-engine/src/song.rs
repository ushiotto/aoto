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
//!   線だけが替わる。境にフェードがあるものは、もとが 1 つでも、別のもの。
//! - **フェード**は、エフェクトの前で、オーディオクリップの発音に掛かる ([`fade`]、[`crate::voices`] の `shade`)。
//!
//! - **計画が替わっても、分け方が替わっただけなら続く。** 声は、名前 ([`crate::names`]) と頭が同じものへ引き継ぐ ([`Spot::follow`])。
//! - **折り返しと頭出しは、いつも入り直す。** 同じ配置の中へ戻るときも。起動したクリップは自分の時計で続くが、曲には、曲の位置しかない。
//! - **1 つのフレームで決めるのは 1 度。** 待っていた起動や停止が、配置の境や折り返しと同じフレームなら、依頼を先に当てる。
//!
//! 曲を鳴らすのは、[`Play::Song`] で作ったエンジンだけ: アプリと、曲の書き出し ([`crate::Offline`])。起動したものだけの書き出しでは、
//! トラックは「止めた」から始まる (#49)。

pub(crate) mod fade;

use std::sync::Arc;

use aoto_core::{Beats, Clip, ClipContent, ClipId, ClipOrigin, Fades, Placement, Project, Track};

use crate::launch::Entry;
use crate::names::{name, Names};
use crate::plan::ClipPlan;
use crate::timeline::Timeline;
use aoto_core::{SampleRate, SongTime, Tempo};
use fade::Slope;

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
    pub(crate) fades: Fades,
    /// クリップの頭 (曲の頭より前なら負)。
    pub(crate) origin: ClipOrigin,
    /// クリップの頭からここまでは、鳴らさない (tick)。
    pub(crate) floor: u64,
    /// 声を見分ける名前 ([`crate::names`])。頭も同じなら、分けただけの仲間。
    pub(crate) name: ClipId,
    /// 1 つの計画の中で、声が続くものどうしで同じ番号。
    pub(crate) run: usize,
    pub(crate) clip: Arc<ClipPlan>,
    /// どのクリップの線で動くか。
    pub(crate) line: ClipId,
}

impl Placed {
    /// 両端のフェード。なければ `None`。
    pub(crate) fn slope(&self) -> Option<Slope> {
        Slope::of(self.start, self.end, self.fades)
    }
}

/// トラック 1 つの配置。始まりの順で、重ならない。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Row(Vec<Placed>);

impl Row {
    /// `track` の曲。`index` は、クリップの索引を作るか、控えから出す。
    pub(crate) fn of(
        track: &Track,
        names: &Names,
        mut index: impl FnMut(&Placement) -> Arc<ClipPlan>,
    ) -> Self {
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
                    last.fades.fall = own.fade_out;
                    before = Some((own, line));
                    continue;
                }
                (Some(_), Some(last)) => (last.clone(), &own.clip),
                _ => {
                    let placed = Placed {
                        start: own.start,
                        end: own.end,
                        fades: own.fades(),
                        origin: origin(own),
                        floor: own.offset.ticks(),
                        name: name(own),
                        run,
                        clip: index(own),
                        line: names.line(own.clip.id),
                    };
                    (placed, &own.clip)
                }
            };
            all.push(Placed {
                start: own.start,
                end: own.end,
                fades: own.fades(),
                line: names.line(line.id),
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
pub(crate) fn origin(own: &Placement) -> ClipOrigin {
    ClipOrigin::at(own.start).moved_back(own.offset)
}

/// `own` が、すぐ前の `last` を分けた残りのままか: 声が続く。境にフェードがあれば、続かない。
fn goes_on(last: &Placement, own: &Placement) -> bool {
    last.stem.is_some()
        && last.stem == own.stem
        && last.end == own.start
        && last.fade_out == Beats::ZERO
        && own.fade_in == Beats::ZERO
        && origin(last) == origin(own)
        && sounds_the_same(sound(&last.clip), sound(&own.clip))
}

const fn sound(clip: &Clip) -> Sound<'_> {
    (&clip.content, clip.length_beats.to_bits())
}

/// クリップの中身と、長さのビット。
type Sound<'a> = (&'a ClipContent, u64);

/// ノートの ID のほかは同じ中身か (エンベロープは見ない)。
fn sounds_the_same(a: Sound<'_>, b: Sound<'_>) -> bool {
    a.1 == b.1
        && match (a.0, b.0) {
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
    /// 鳴らしているものの名前と頭: 計画が替わっても、同じものか。
    whose: Option<(ClipId, ClipOrigin)>,
    /// 入った回数。
    entries: u64,
    /// 次に見直す拍。
    next: Option<Beats>,
}

impl Spot {
    pub(crate) const NOWHERE: Self = Self {
        at: None,
        run: None,
        whose: None,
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
        let own = at.and_then(|place| row.get(place));
        let run = own.map(|own| own.run);
        self.entries += u64::from(run != self.run && run.is_some());
        self.whose = own.map(|own| (own.name, own.origin));
        (self.at, self.run, self.next) = (at, run, next);
    }

    /// 位置が飛んだ (動き出した・頭出し・ループの折り返し)。前と同じものでも、入り直す。
    pub(crate) fn enter(&mut self, row: &Row, before: Beats) {
        self.run = None;
        self.go(row, before);
    }

    /// 計画が替わった。`now` は、次に書くフレームの頭の拍。1 つ前のフレームで鳴っていたものが、新しい計画でも同じ名前と頭なら、
    /// 続いている: 中身の違いは、起動したクリップを直したときと同じに合わせる。
    ///
    /// 見るのは 1 つ前のフレームまでで、次のフレームで越える境には触らない。越えるのは、計画が替わらなかったときと同じところ
    /// ([`crate::launch::Lane::due`])。
    pub(crate) fn follow(&mut self, row: &Row, now: Beats) {
        let before = self.whose;
        let (at, _) = row.at(now);
        let own = at.and_then(|place| row.get(place));
        self.run = own
            .filter(|own| Some((own.name, own.origin)) == before)
            .map(|own| own.run);
        self.go(row, now);
    }
}

/// `project` の、最後の配置の終わり。配置がなければ `None`。
#[must_use]
pub fn song_end(project: &Project) -> Option<Beats> {
    let ends = project.tracks.iter().flat_map(|track| &track.song);
    ends.map(|own| own.end).max()
}

/// 書き出しの時計で、`beat` を含むフレーム。そこで始まるものは、このフレームから鳴る。
#[must_use]
pub fn frame_of(project: &Project, beat: Beats, sample_rate: u32) -> u64 {
    frame_in(SongTime::of(project).tempo(), beat, sample_rate)
}

/// [`frame_of`] を、テンポ `tempo` の曲で。
#[must_use]
pub fn frame_in(tempo: &Tempo, beat: Beats, sample_rate: u32) -> u64 {
    let clock = Timeline::along(SampleRate::clamped(sample_rate), tempo, beat);
    clock.frame_at(beat).get()
}

/// `project` の曲の長さ (フレーム)。拍 0 から、最後の配置の終わりまでで、端数は次のフレームへ切り上げる。配置がなければ `None`。
#[must_use]
pub fn song_frames(project: &Project, sample_rate: u32) -> Option<u64> {
    let end = song_end(project)?;
    Some(frames_to(SongTime::of(project).tempo(), end, sample_rate))
}

/// テンポ `tempo` の曲の、頭から拍 `end` までのフレーム数。端数は次のフレームへ切り上げる。
#[must_use]
pub fn frames_to(tempo: &Tempo, end: Beats, sample_rate: u32) -> u64 {
    let clock = Timeline::along(SampleRate::clamped(sample_rate), tempo, end);
    let frame = clock.frame_at(end);
    frame.get() + u64::from(clock.beats_at(frame) < end)
}

#[cfg(test)]
mod tests;

// 見張り役は、デバッグの検査つきのビルドにしかない。
#[cfg(all(test, debug_assertions))]
mod no_alloc;
