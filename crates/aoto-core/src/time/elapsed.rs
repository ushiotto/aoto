//! 曲の頭からの時間 ([`Elapsed`])。途中でテンポの変わる曲で、ある拍からいままでに何フレームたったかを、変化の数によらない手間で求める。
//!
//! 変化ごとに、曲の頭からそこまでの時間を、制御側で足しておく。音声スレッドは、2 つの拍をそれぞれ 1 度引いて、差を取るだけ。
//!
//! # 丸め
//!
//! 時間は [`SECOND`] 分の 1 秒の整数で、変化 1 つにつき 1 単位まで短い。時計のほうは、変化を 1 つ越えるたびに、わずかに先へ進む
//! ([`super::crossing`])。どちらも [`SLACK`] よりずっと小さく、1 tick は、いちばん速いテンポでも `SLACK` の 100 倍より長い。だから、
//! フレームの境から `SLACK` より近ければ、ちょうど境とみなしてよい。本当に境の手前にいることもあり (100 万回に 1 回ほど)、そのときは 1 フレーム
//! 多く数える。ただし、いまのフレームで始まるもの (0) だけは、時計が読む tick で決めるので、間違えない。

use std::hash::{DefaultHasher, Hash, Hasher};

use super::{Beats, Bpm, SampleFrame, TempoChange, TempoClock, MICRO_SECONDS_PER_MINUTE};

/// 1 秒の細かさ。
const SECOND: i128 = 1 << 50;
/// ちょうどとみなす幅: 1 フレームの、これだけ分の 1。
const SLACK: i128 = 1 << 20;

/// 進む長さを求めるときに、時間から落とす桁 (2 進)。残りは 2^-34 秒まで細かく、いちばん速いテンポでも 1 tick の 100 分の 1。
const DROPPED: u32 = 16;

/// 進む長さを求めるときの、秒の上限: 10 年より長い。
const LONGEST_SECONDS: f64 = 4e8;

/// 数える長さの上限 (tick)。
const LONGEST: i128 = 1 << 50;

/// テンポの変化ごとの、曲の頭からの時間。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Elapsed {
    reached: Vec<i128>,
    /// テンポの並びの印 (`Tempo::mark`)。
    pub(crate) mark: u64,
}

impl Elapsed {
    /// 確保する (制御側で使う)。`changes` は始まる順。
    pub(crate) fn new(initial: Bpm, changes: &[TempoChange]) -> Self {
        let (mut from, mut bpm, mut time) = (0, initial, 0);
        let reached = changes.iter().map(|change| {
            let at = i128::from(change.at.ticks());
            time += lasts(at - from, 0, bpm);
            (from, bpm) = (at, change.bpm);
            time
        });
        let reached = reached.collect();
        // 鍵の決まったハッシュなので、同じ並びは、どの計画でも同じ印になる。
        let mut mark = DefaultHasher::new();
        (initial, changes.len()).hash(&mut mark);
        for own in changes {
            (own.at, own.bpm).hash(&mut mark);
        }
        Self {
            reached,
            mark: mark.finish(),
        }
    }

    /// 曲の頭から、tick `tick` と端数 `fraction` (2^64 分のいくつか) までの時間。曲の頭より前 (負) は、はじめのテンポが続いていたものと
    /// して数える。
    fn at(&self, (initial, changes): (Bpm, &[TempoChange]), tick: i64, fraction: u64) -> i128 {
        let passed = changes.partition_point(|change| {
            u64::try_from(tick).is_ok_and(|tick| change.at.ticks() <= tick)
        });
        let last = passed.checked_sub(1);
        let last = last.and_then(|last| changes.get(last).zip(self.reached.get(last)));
        let (from, bpm, time) = last.map_or((0, initial, 0), |(change, time)| {
            (i128::from(change.at.ticks()), change.bpm, *time)
        });
        time + lasts(i128::from(tick) - from, fraction, bpm)
    }

    /// tick `since` から、時計 `clock` のフレーム `now` の頭までに進んだフレーム数。`since` を含むフレームから数える。
    ///
    /// 時計は、フレームの頭を tick に切り捨てて読む。だから、`since` が済んでいるのは、頭が次の tick に届いたフレームから。
    pub(crate) fn frames(
        &self,
        map: (Bpm, &[TempoChange]),
        since: i64,
        (clock, now): (&TempoClock, SampleFrame),
    ) -> u64 {
        let position = clock.position_at(now);
        let tick = i64::try_from(position.beats().ticks()).unwrap_or(i64::MAX);
        // まだ済んでいない: いまのフレームで始まるものは、いつもちょうど 0。足した時間で決めると、頭が次の tick の `SLACK` 手前にいる
        // とき 1 になり、鳴っている途中に入れたクリップでは、始まる音が、途中からの音とみなされる。
        if since >= tick {
            return 0;
        }
        let time =
            self.at(map, tick, position.fraction()) - self.at(map, since.saturating_add(1), 0);
        let parts = time * i128::from(clock.sample_rate().hz()) + SECOND / SLACK;
        // 折り返したフレームの頭は、折り返した先の、まだ手前にいる。
        let parts = parts - clock.short_of(now, SECOND);
        u64::try_from(parts.div_euclid(SECOND) + 1).unwrap_or(0)
    }

    /// 時計 `clock` のフレーム `now` の頭から、止まらずに `frames` フレーム進んだところ (切り捨て)。ループでは折り返さない。
    pub(crate) fn ahead(
        &self,
        map: (Bpm, &[TempoChange]),
        (clock, now): (&TempoClock, SampleFrame),
        frames: u64,
    ) -> Beats {
        let position = clock.position_at(now);
        let tick = i64::try_from(position.beats().ticks()).unwrap_or(i64::MAX);
        let gone = i128::from(frames) * SECOND / i128::from(clock.sample_rate().hz());
        let tick = self.reach(map, self.at(map, tick, position.fraction()) + gone);
        Beats::from_ticks(u64::try_from(tick).unwrap_or(0))
    }

    /// tick `from` (曲の頭より前なら負) から `seconds` 秒たった (負なら、さかのぼった) ところの tick (切り捨て)。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "大きすぎる値は、端に止まる"
    )]
    pub(crate) fn after(&self, map: (Bpm, &[TempoChange]), from: i64, seconds: f64) -> i128 {
        let gone = (seconds.clamp(-LONGEST_SECONDS, LONGEST_SECONDS) * SECOND as f64) as i128;
        self.reach(map, self.at(map, from, 0) + gone)
    }

    /// tick `from` (曲の頭より前なら負) から `ticks` 進むのにかかる秒。
    pub(crate) fn seconds(&self, map: (Bpm, &[TempoChange]), from: i64, ticks: i64) -> f64 {
        let until = self.at(map, from.saturating_add(ticks), 0);
        (until - self.at(map, from, 0)) as f64 / SECOND as f64
    }

    /// 曲の頭から `time` たったところの tick (切り捨て)。
    fn reach(&self, (initial, changes): (Bpm, &[TempoChange]), time: i128) -> i128 {
        let passed = self.reached.partition_point(|own| *own <= time);
        let last = passed.checked_sub(1);
        let last = last.and_then(|last| changes.get(last).zip(self.reached.get(last)));
        let (from, bpm, since) = last.map_or((0, initial, 0), |(own, since)| {
            (i128::from(own.at.ticks()), own.bpm, *since)
        });
        let (minute, pace) = (
            i128::from(MICRO_SECONDS_PER_MINUTE),
            i128::from(bpm.ticks_per_span()),
        );
        from + (((time - since) >> DROPPED) * pace).div_euclid(minute * (SECOND >> DROPPED))
    }
}

/// テンポ `bpm` で、`ticks` と端数 `fraction` だけ進む時間 (切り捨て)。
fn lasts(ticks: i128, fraction: u64, bpm: Bpm) -> i128 {
    // 2^50 tick は 1 億拍より長い。その先は、あふれさせずに止める。
    let ticks = ticks.clamp(-LONGEST, LONGEST);
    let (minute, pace) = (
        i128::from(MICRO_SECONDS_PER_MINUTE),
        i128::from(bpm.ticks_per_span()),
    );
    // 端数は、上の 32 桁で足りる (1 tick の 40 億分の 1)。
    let part = (i128::from(fraction >> 32) * minute * (SECOND >> 32)).div_euclid(pace);
    (ticks * minute * SECOND).div_euclid(pace) + part
}
