//! ノートの頭から始まる LFO ([`aoto_core::LfoStart::Note`]): 発音 1 つずつが、自分の頭から数えた揺れを、トラックの値 ([`super::moving`]) に
//! 足して聞く。
//!
//! # 足す順
//!
//! ```text
//! 聞く値 = 範囲に収める ( トラックの値 + ノートの LFO の和 )
//! ```
//!
//! トラックの値は、いままでどおり、トラックの LFO まで足して範囲に収めたもの。収めるのが 2 度になるのは、先に収めた値が、トラックのどの発音にも
//! 同じ 1 つの値だから: ノートの揺れは、画面のつまみが見せている値のまわりで動き、トラックの側の足しすぎが、ノートの揺れを端に張り付かせない。
//! 対数の目盛りでは、足すかわりに掛ける。
//!
//! # 頭だけで決まる
//!
//! 揺れは、鳴り始めてからのフレーム数と、そのあいだに進んだ拍だけで決まる ([`Wave::rounded`])。ほかのノートにも、曲の位置にも、ブロックの
//! 切り方にもよらない。離したあとも、横取りされて消えていくあいだも、そのまま続く。
//!
//! 1 フレームずつ求めると、発音の数だけの正弦と指数で、締め切りを超える。だから、**頭から数えて [`STEP`] フレームごと** の点だけを求め、
//! あいだは直線でつなぐ (アナログのカットオフと同じ)。点の場所が頭から決まっているので、どこから書いても同じ線になる。
//!
//! # 覚えておくのは、人が変えたときだけ
//!
//! LFO の設定かテンポが変わると、そのフレームで線が飛ぶ。飛んだぶんを、つまみを動かしたときと同じ時間をかけて 0 へ戻す ([`Sway::meet`])。
//! 中身の同じ計画がもう 1 度届いても、線は変わらないので、何も起きない。

use std::ops::Range;

use aoto_core::{Automated, Lfo, LfoStart, SampleRate, Smoothing};

use super::amp::BATCH;
use super::moving::{Moves, MAX_DIALS};
use crate::envelope::Scale;
use crate::lfo::{Since, Wave};

/// 点の間隔 (フレーム)。
const STEP: u64 = 16;
const SPACING: f64 = STEP as f64;

/// 飛んだところをつなぐ時間。音源の動く値の、つまみの傾斜と同じ。
const RAMP: Smoothing = Smoothing::Ramp { ms: 5 };

/// 動く値 1 つの、目盛りと、揺らす LFO ([`Swings::waves`] の番号) と、その量。
#[derive(Debug, Clone, PartialEq)]
struct Tilt {
    scale: Scale,
    pulls: Vec<(usize, f64)>,
}

/// 計画の中の、音源 1 つの、ノートの頭から始まる LFO。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Swings {
    /// 何かを動かす LFO の形と、角をつなぐフレーム数。
    waves: Vec<(Wave, f64)>,
    /// 動く値 ([`super::moving::Dials`]) の順。
    tilts: [Option<Tilt>; MAX_DIALS],
    /// [`RAMP`] のフレーム数。
    ramp: u64,
}

/// 動く値ごとの、点の値 (直線の目盛りなら足す量、対数なら掛ける倍率)。
type Point = [f64; MAX_DIALS];

impl Swings {
    /// `lfos` のうち、ノートの頭から始まるもの。`targets` は、音源の動く値。確保する (制御側で呼ぶ)。
    pub(super) fn of(
        lfos: &[Lfo],
        targets: impl Iterator<Item = Automated>,
        rate: SampleRate,
    ) -> Self {
        let ramp = RAMP.frames(rate);
        let mut targets: Vec<Automated> = targets.collect();
        targets.truncate(MAX_DIALS);
        let mut tilts: [Option<Tilt>; MAX_DIALS] = std::array::from_fn(|at| {
            Some(Tilt {
                scale: Scale::of(*targets.get(at)?, rate)?,
                pulls: Vec::new(),
            })
        });
        let mut waves = Vec::new();
        for lfo in lfos.iter().filter(|own| own.start == LfoStart::Note) {
            let mut furthest = 0.0_f64;
            for (target, tilt) in targets.iter().zip(tilts.iter_mut().flatten()) {
                let depth = lfo.depth(*target).map_or(0.0, f64::from);
                if depth != 0.0 {
                    tilt.pulls.push((waves.len(), depth));
                    furthest = furthest.max(depth.abs());
                }
            }
            if furthest > 0.0 {
                // 角は、量の 2 倍だけ飛ぶ。端から端までを、つまみより速くは動かない長さ。
                let corner = f64::from(ramp) * (2.0 * furthest).max(1.0);
                waves.push((Wave::new(lfo, rate), corner));
            }
        }
        Self {
            waves,
            tilts,
            ramp: u64::from(ramp),
        }
    }

    /// 何も揺らさないか。
    pub(crate) const fn is_still(&self) -> bool {
        self.waves.is_empty()
    }

    /// 揺れのない点。
    fn level(&self) -> Point {
        self.each(|tilt| tilt.scale.lean(0.0))
    }

    fn each(&self, own: impl Fn(&Tilt) -> f64) -> Point {
        let mut point = [0.0; MAX_DIALS];
        for (place, tilt) in point.iter_mut().zip(&self.tilts) {
            *place = tilt.as_ref().map_or(0.0, &own);
        }
        point
    }

    /// 頭から `frame` フレームめの点。
    fn point(&self, head: &Head, frame: u64) -> Point {
        let since = head.since(frame);
        let mut levels = [0.0; aoto_core::MAX_LFOS_PER_TRACK];
        for (level, (wave, ramp)) in levels.iter_mut().zip(&self.waves) {
            *level = wave.rounded(since, *ramp);
        }
        self.each(|tilt| {
            let pulls = tilt.pulls.iter();
            let level = |at: usize| levels.get(at).copied().unwrap_or(0.0);
            tilt.scale
                .lean(pulls.map(|(at, depth)| depth * level(*at)).sum())
        })
    }

    /// `dial` 番めの値を揺らす LFO があるか。
    fn tilts(&self, dial: usize) -> bool {
        let tilt = self.tilts.get(dial).and_then(Option::as_ref);
        tilt.is_some_and(|tilt| !tilt.pulls.is_empty())
    }
}

/// 発音が聞く、ノートの LFO と、いまのテンポでの、1 フレームに進む拍。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tide<'a> {
    pub(crate) swings: &'a Swings,
    pub(crate) pace: f64,
}

/// 音源の、動いている値と、それを発音ごとに揺らす LFO。
pub(crate) type Heard<'a> = (Option<Moves<'a>>, Option<Tide<'a>>);

/// `heard` のうち、`range` のフレームで聞くもの。
pub(crate) fn part_of<'a>((moves, tide): Heard<'a>, range: Range<usize>) -> Heard<'a> {
    (moves.map(|own| own.part(range)), tide)
}

/// 発音 1 つの頭: プールの時計の、どのフレームで鳴り始めたか。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Birth {
    frame: i64,
    /// いまのテンポでずっと鳴っていたことにしたときより、どれだけ多くの拍が進んだか。テンポが変わっていなければ 0。
    early: f64,
}

/// 揺れを求めるときに見る、発音の頭からの長さ。
#[derive(Debug, Clone, Copy)]
pub(super) struct Head {
    age: u64,
    early: f64,
    pace: f64,
}

impl Birth {
    pub(super) const UNBORN: Self = Self {
        frame: 0,
        early: 0.0,
    };

    /// 鳴り始めてから `age` フレームたち、`gone` 拍進んだ (テンポの変わらない曲では `None`) 発音。`now` は、プールの時計。
    pub(super) fn of(now: i64, pace: f64, (age, gone): (u64, Option<f64>)) -> Self {
        Self {
            frame: now.saturating_sub_unsigned(age),
            early: gone.map_or(0.0, |gone| gone - age as f64 * pace),
        }
    }

    fn age(&self, now: i64) -> u64 {
        u64::try_from(now.saturating_sub(self.frame)).unwrap_or(0)
    }

    /// `now` で、1 フレームに進む拍が `from` から `to` に変わった。
    pub(super) fn retime(&mut self, now: i64, (from, to): (f64, f64)) {
        self.early += self.age(now) as f64 * (from - to);
    }

    pub(super) fn head(&self, now: i64, pace: f64) -> Head {
        Head {
            age: self.age(now),
            early: self.early,
            pace,
        }
    }
}

impl Head {
    fn since(&self, frame: u64) -> Since {
        let frames = frame as f64;
        Since {
            frames,
            beats: frames.mul_add(self.pace, self.early),
            pace: self.pace,
        }
    }
}

/// 発音 1 つの、揺れの折れ線。
#[derive(Debug, Clone, Copy)]
pub(super) struct Sway {
    /// いまの区間の番号と、両端の点。
    place: u64,
    from: Point,
    to: Point,
    /// 線が飛んだぶんと、それが 0 になるフレーム (頭から) と、そこまでの長さ。
    gap: Point,
    end: u64,
    length: f64,
}

impl Sway {
    pub(super) const IDLE: Self = Self {
        place: 0,
        from: [0.0; MAX_DIALS],
        to: [0.0; MAX_DIALS],
        gap: [0.0; MAX_DIALS],
        end: 0,
        length: 1.0,
    };

    /// これから鳴り始める (途中からでも) 発音の。
    pub(super) fn begin(&mut self, swings: &Swings, head: &Head) {
        let place = head.age / STEP;
        *self = Self {
            place,
            from: swings.point(head, place * STEP),
            to: swings.point(head, (place + 1) * STEP),
            ..Self::IDLE
        };
    }

    /// 揺れずに鳴ってきた発音の。
    pub(super) fn rest(&mut self, swings: &Swings, head: &Head) {
        let level = swings.level();
        *self = Self {
            // 次に書くフレームより手前の区間。頭のフレームなら、その区間。
            place: head.age.saturating_sub(1) / STEP,
            from: level,
            to: level,
            ..Self::IDLE
        };
    }

    /// 設定かテンポが変わったかもしれない。線が変わっていれば、いまの値から、新しい線へつなぐ。
    pub(super) fn meet(&mut self, swings: &Swings, head: &Head) {
        let from = swings.point(head, self.place * STEP);
        let to = swings.point(head, (self.place + 1) * STEP);
        let same = |own: &Point, new: &Point| {
            let pairs = own.iter().zip(new);
            pairs.into_iter().all(|(a, b)| a.to_bits() == b.to_bits())
        };
        if same(&self.from, &from) && same(&self.to, &to) {
            return;
        }
        let before = self.now(head.age);
        (self.from, self.to) = (from, to);
        (self.gap, self.end) = ([0.0; MAX_DIALS], 0);
        let after = self.now(head.age);
        for (gap, (before, after)) in self.gap.iter_mut().zip(before.into_iter().zip(after)) {
            *gap = before - after;
        }
        // 点のところで終わる。
        self.end = (head.age + swings.ramp).next_multiple_of(STEP);
        self.length = (self.end - head.age) as f64;
    }

    /// 頭から `age` フレームめの値。`age` は、いまの区間の中か、終わり。
    fn now(&self, age: u64) -> Point {
        let along = age.saturating_sub(self.place * STEP) as f64;
        let left = self.end.saturating_sub(age) as f64 / self.length;
        let mut point = [0.0; MAX_DIALS];
        let ends = self.from.iter().zip(&self.to).zip(&self.gap);
        for (place, ((from, to), gap)) in point.iter_mut().zip(ends) {
            *place = from + (to - from) / SPACING * along + gap * left;
        }
        point
    }

    /// 飛んだぶんを戻し終えて、そのあとを 1 フレームでも聞いたか。
    pub(super) const fn is_over(&self, head: &Head) -> bool {
        head.age > self.end
    }
}

/// 発音 1 つの揺れを、書く順に読むもの。
pub(super) struct Sweep<'a> {
    own: &'a mut Sway,
    swings: &'a Swings,
    head: Head,
}

/// 次に書くフレーム ([`BATCH`] まで) の揺れ。
pub(super) struct Swell<'a> {
    swings: &'a Swings,
    rows: [[f64; BATCH]; MAX_DIALS],
    /// 飛んだぶんを戻しているのは、何フレームめの手前までか。
    gapped: usize,
}

impl<'a> Sweep<'a> {
    pub(super) const fn new(own: &'a mut Sway, swings: &'a Swings, head: Head) -> Self {
        Self { own, swings, head }
    }

    /// 次の `count` フレームの揺れ。
    pub(super) fn next(&mut self, count: usize) -> Swell<'a> {
        let mut rows = [[0.0; BATCH]; MAX_DIALS];
        let (own, first) = (&mut *self.own, self.head.age);
        let gapped =
            usize::try_from(own.end.saturating_sub(first)).map_or(count, |own| own.min(count));
        let mut done = 0;
        while done < count {
            let age = self.head.age;
            let place = age / STEP;
            if place != own.place {
                own.from = if place == own.place + 1 {
                    own.to
                } else {
                    self.swings.point(&self.head, place * STEP)
                };
                own.to = self.swings.point(&self.head, (place + 1) * STEP);
                own.place = place;
            }
            let along = age - place * STEP;
            let run = usize::try_from(STEP - along).map_or(count, |run| run.min(count - done));
            let ends = own.from.iter().zip(&own.to).zip(&own.gap);
            for (dial, (row, ((from, to), gap))) in rows.iter_mut().zip(ends).enumerate() {
                if gapped == 0 && !self.swings.tilts(dial) {
                    continue;
                }
                let slope = (to - from) / SPACING;
                let row = row.get_mut(done..done + run).unwrap_or_default();
                for (place, along) in row.iter_mut().zip(along..) {
                    *place = from + slope * along as f64;
                }
                for (place, age) in row.iter_mut().zip(age..own.end) {
                    *place += gap * ((own.end - age) as f64 / own.length);
                }
            }
            self.head.age += run as u64;
            done += run;
        }
        Swell {
            swings: self.swings,
            rows,
            gapped,
        }
    }
}

impl Swell<'_> {
    /// `dial` 番めの値が、トラックの値と違うかもしれないのは、何フレームめの手前までか。
    pub(super) fn reach(&self, dial: usize) -> usize {
        if self.swings.tilts(dial) {
            BATCH
        } else {
            self.gapped
        }
    }

    /// `dial` 番めの、トラックの値 `heard` を揺らして、`own` に書く。揺れていなければ、そのまま写す。
    #[inline]
    pub(super) fn lean(&self, dial: usize, heard: &[f64], own: &mut [f64; BATCH]) {
        for (own, heard) in own.iter_mut().zip(heard) {
            *own = *heard;
        }
        if self.reach(dial) == 0 {
            return;
        }
        let tilt = self.swings.tilts.get(dial).and_then(Option::as_ref);
        if let Some((tilt, row)) = tilt.zip(self.rows.get(dial)) {
            tilt.scale.tilt(own, row);
        }
    }
}

#[cfg(test)]
mod tests;
