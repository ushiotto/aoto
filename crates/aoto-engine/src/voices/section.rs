//! ワープを入れたクリップの、もとの速さのまま鳴らすところ。決めるのは、マーカーのあいだの区間ごと。
//!
//! # もとの速さで鳴らす区間
//!
//! 区間を通して、もとの速さで読んだときのずれが 1 フレーム (出力の) に満たなければ、伸び縮みさせない: 録った音が、そのまま鳴る。マーカーは
//! 整数のフレームにしか置けないので、ぴったり同じ傾きにはならない。決まるのは区間とテンポだけで、どこから鳴らし始めたかにはよらない。
//!
//! # ずれは溜まらない
//!
//! 区間ごとのずれが 1 フレームに満たなくても、同じ向きに続けば、溜まる。だから、次の区間へそのまま読み進めてよいのは、**いま**読んでいるところが、
//! マーカーの言うところから、いまも、区間の終わりでも、1 フレームに満たないときだけ ([`Spot::keeps`])。そうでなければ、合うところから読み直す
//! ([`Spot::start`])。
//!
//! # 見るのは、マーカーの 1 フレームあと
//!
//! フレームの途中のテンポの変化は、次のフレームから効く。変化のすぐ手前のフレームに置いたマーカーで見ると、もう終わるテンポで、次の区間を決めることになる。

use super::map::Map;
use super::sampler::{step_of, Patch, ONE};

/// これに満たないずれ (出力のフレーム) なら、伸び縮みさせない。
pub(super) const MISS: f64 = 1.0;

/// クリップの中の 1 点と、それを含む区間。
#[derive(Debug)]
pub(super) struct Spot<'a> {
    patch: &'a Patch,
    map: &'a Map,
    /// 1 フレームに進む拍と、読む量 (ファイルのフレーム)。
    pace: f64,
    speed: f64,
    /// 音の中の拍と、何周めか。
    beat: f64,
    lap: f64,
    /// 区間の終わりの拍。
    end: f64,
    /// 区間を通したずれ。
    drift: f64,
    /// 区間の終わりの先に、まだ音があるか。
    goes_on: bool,
}

impl<'a> Spot<'a> {
    /// `patch` を鳴らし始めてから `since` 拍のところ。曲は 1 フレームに `pace` 拍進む。
    pub(super) fn of(patch: &'a Patch, map: &'a Map, pace: f64, since: f64) -> Self {
        let beat_at = |place: u64| map.beat_at(patch.frame_of(place.cast_signed()));
        // 境のちょうど手前に丸まっても、これから鳴るほうの区間にする。
        let half = 0.5 * pace;
        let mut ahead = beat_at(patch.skip) + since + half;
        let mut lap = 0.0;
        let last = patch.cycle.map_or(patch.length, |cycle| cycle.end);
        let last = beat_at(last);
        if let Some(cycle) = patch.cycle.filter(|_| ahead >= last) {
            let around = last - beat_at(cycle.start);
            lap = ((ahead - last) / around).floor() + 1.0;
            ahead -= lap * around;
        }
        let (from, to) = map.section(ahead);
        let (from, end) = (from.max(beat_at(0)), to.min(last));
        let mut spot = Self {
            patch,
            map,
            pace,
            speed: patch.pace(),
            beat: ahead - half,
            lap,
            end,
            drift: 0.0,
            goes_on: to < last || patch.cycle.is_some(),
        };
        spot.drift = spot.drift_from(from);
        spot
    }

    /// `beat` から区間の終わりまで、もとの速さで読んだときの、ずれ (出力のフレーム。行きすぎれば正)。
    fn drift_from(&self, beat: f64) -> f64 {
        let read = self.map.frame_at(self.end) - self.map.frame_at(beat);
        (self.end - beat) / self.pace - read / self.speed
    }

    /// この区間を、伸び縮みさせるか。
    pub(super) fn stretches(&self) -> bool {
        self.drift.abs() >= MISS
    }

    /// 区間の頭からの位置 `at` を読んでいるとき、いまのずれ (出力のフレーム)。くり返すなら、近いほうの周で数える。
    pub(super) fn miss(&self, at: u64) -> f64 {
        let mut far = self.patch.frame_of(at.cast_signed()) - self.map.frame_at(self.beat);
        if let Some(cycle) = self.patch.cycle {
            let around = (cycle.end - cycle.start) as f64 / ONE as f64;
            far -= (far / around).round() * around;
        }
        far / self.speed
    }

    /// 位置 `at` から、そのまま読み進めてよいか: いまも、区間の終わりでも、ずれが 1 フレームに満たない。
    pub(super) fn keeps(&self, at: u64) -> bool {
        let miss = self.miss(at);
        miss.abs() < MISS && (miss + self.drift_from(self.beat)).abs() < MISS
    }

    /// もとの速さで、ここから鳴らし始めるときの、鳴り始めてからのフレーム数 (速さは、変わっていないとして)。
    ///
    /// 頭から読んだときと同じ刻みの上にする: 書いた音の値が、補間されずに、そのまま鳴る。いまと区間の終わりのうち、遠いほうのずれを、
    /// いちばん小さくする。区間のずれが [`MISS`] に満たなければ、どちらも [`MISS`] に満たない。
    pub(super) fn start(&self) -> u64 {
        let around = self.patch.cycle.map_or(0, |cycle| cycle.end - cycle.start);
        let zero = self.patch.frame_of(self.patch.skip.cast_signed());
        let far = self.map.frame_at(self.beat) - zero + self.lap * (around as f64 / ONE as f64);
        let step = step_of(self.speed) as f64 / ONE as f64;
        // 2 つのずれの、まん中が 0 になるところ。
        let age = far / step - 0.5 * self.drift_from(self.beat);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "`as` は、負の数を 0 に、大きすぎる数を上限に寄せる"
        )]
        let age = age.round() as u64;
        age
    }

    /// 次に見るまでのフレーム数。この先に、ほかの区間がなければ `None`。
    pub(super) fn until_next(&self) -> Option<u64> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "`as` は、負の数を 0 に、大きすぎる数を上限に寄せる"
        )]
        let left = ((self.end - self.beat) / self.pace + 1.0 - 1e-3).ceil() as u64;
        self.goes_on.then_some(left.max(1))
    }
}
