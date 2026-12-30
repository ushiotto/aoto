//! 鳴らしながら測る、マスターの大きさ (LUFS) とピーク (dBTP)。
//!
//! ```text
//! 音声スレッド                                             制御側 (1 人)
//! Tally ─ 重みを付けて足す、ピークを補う ─▶ Hop (100 ms ごと) ═(待たない列)═▶ Loud ─ 除いて平均する
//! ```
//!
//! - 音声スレッドは、100 ms ごとに [`Hop`] を 1 つ作るだけ。長さの決まらない仕事 (全体の平均) は、読む側がする。
//! - **抜けたら分かる。** [`Hop::number`] は 1 つずつ増える。列がいっぱいで入らなかったものがあれば、次に届いた番号が飛ぶので、
//!   読む側は、値が全部の音からのものではないと言える ([`Heard::missed`])。
//! - **再生を始めるたびに、測り直す。** [`Hop::start`] が変わったら、全体の大きさとピークは、そこから数える。
//!   ループの折り返しと頭出しは、始めたことにならない。直近の大きさは、音と同じく続く。
//! - 測る場所は、マスターのメーターと同じ: リミッターを通ったあとで、メトロノームを足す前。
//!
//! 書き出しの測り方 ([`super::LoudnessMeter`]) と同じ部品を使う: 同じ音なら、同じ値になる。

use aoto_core::Generation;

use super::{lufs, Recent, Spread, TruePeak, Weighted, BLOCK, FLOOR, SHORT};

/// 1 度のブロックで作れる [`Hop`] の数。アプリのブロックは 4096 フレームまでで、いちばん遅いレート (8 kHz) でも 6 つ。
/// 足りなければ、入らなかったぶんの番号が飛ぶ。
const MOST: usize = 8;

/// どの再生か: どの文書の、何度めの開始か。流れを開き直しても、同じ再生なら同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Start {
    pub document: Generation,
    pub starts: u64,
}

/// 100 ms ぶんの測ったもの。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Hop {
    /// 何番めか。
    pub number: u64,
    pub start: Start,
    /// 重みを付けた 2 乗平均 (左右の和)。
    pub power: f64,
    /// サンプルのあいだまで見たピーク (1.0 が 0 dB)。
    pub peak: f32,
}

/// 音声スレッドの側。作るときにだけ確保する。
#[derive(Debug, Clone)]
pub struct Tally {
    weighted: Weighted,
    peak: TruePeak,
    start: Start,
    number: u64,
    done: [Hop; MOST],
    count: usize,
}

impl Tally {
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            weighted: Weighted::new(sample_rate),
            peak: TruePeak::default(),
            start: Start::default(),
            number: 0,
            done: [Hop::default(); MOST],
            count: 0,
        }
    }

    /// 再生 `start` の、次のブロック (ステレオ interleaved)。前のブロックの [`hops`](Self::hops) は消える。
    pub fn add(&mut self, start: Start, samples: &[f32]) {
        self.count = 0;
        if start != self.start {
            // 前の再生の、100 ms に満たない残りは、どちらにも数えない。
            self.start = start;
            self.weighted.restart();
            self.peak.take();
        }
        let mut rest = samples.as_chunks::<2>().0;
        while !rest.is_empty() {
            let (now, later) = self.weighted.split(rest);
            self.peak.add(now.as_flattened());
            if let Some(sum) = self.weighted.add(now) {
                self.weighted.settle();
                let hop = Hop {
                    number: self.number,
                    start,
                    power: sum / f64::from(self.weighted.hop),
                    peak: self.peak.take(),
                };
                self.number += 1;
                // 数でない値のあった 100 ms は、渡さない: 番号が飛ぶので、抜けたものとして数えられる。
                let measured = hop.power.is_finite() && hop.peak.is_finite();
                if let Some(place) = self.done.get_mut(self.count).filter(|_| measured) {
                    *place = hop;
                    self.count += 1;
                }
            }
            rest = later;
        }
    }

    /// 最後のブロックでそろったもの (古い順)。
    #[must_use]
    pub fn hops(&self) -> &[Hop] {
        self.done.get(..self.count).unwrap_or_default()
    }
}

/// いまの値。どれも、測れなければ `None`。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Heard {
    /// 直近 0.4 秒と 3 秒の大きさ (LUFS)。-70 LUFS より小さければ、測れないとする。
    pub momentary: Option<f64>,
    pub short_term: Option<f64>,
    /// 測り始めてからの、全体の大きさ (LUFS) とピーク (dBTP)。
    pub integrated: Option<f64>,
    pub true_peak: Option<f64>,
    /// 測り始めてから、届かなかった 100 ms の数。0 でなければ、上の 2 つは、鳴った音の一部からのもの。
    pub missed: u64,
}

/// 読む側。
#[derive(Debug, Clone)]
pub struct Loud {
    /// 次に届くはずの番号。流れがまだ何も測っていなければ `None`。
    next: Option<u64>,
    start: Option<Start>,
    recent: Recent,
    /// 全体の平均に入れる 400 ms は、測り始めてからの音だけのもの。
    since: Recent,
    blocks: Spread,
    peak: f32,
    missed: u64,
}

impl Default for Loud {
    fn default() -> Self {
        Self {
            next: None,
            start: None,
            recent: Recent::NONE,
            since: Recent::NONE,
            blocks: Spread::new(),
            peak: 0.0,
            missed: 0,
        }
    }
}

impl Loud {
    /// 次の 1 つ (届いた順)。
    pub fn add(&mut self, hop: &Hop) {
        let lost = self.next.map_or(0, |next| hop.number.saturating_sub(next));
        self.next = Some(hop.number.saturating_add(1));
        if lost > 0 {
            // 続いていない音を、1 つのかたまりにしない。
            (self.recent, self.since) = (Recent::NONE, Recent::NONE);
            self.missed = self.missed.saturating_add(lost);
        }
        if self.start.replace(hop.start) != Some(hop.start) {
            // 抜けたものが、どちらの再生のものかは分からない: 新しいほうに数えておく。
            self.restart();
            self.missed = lost;
        }
        self.recent.add(hop.power);
        self.since.add(hop.power);
        if let Some(sum) = self.since.sum::<BLOCK>() {
            self.blocks.add(sum / BLOCK as f64);
        }
        self.peak = self.peak.max(hop.peak);
    }

    /// 全体の大きさとピークを、ここから測り直す。
    pub fn restart(&mut self) {
        self.since = Recent::NONE;
        self.blocks.clear();
        (self.peak, self.missed) = (0.0, 0);
    }

    /// 測っていた流れが終わった。次の流れの番号は、はじめから。あいだの音は測っていないので、1 つ抜けたことにする。
    pub const fn cut(&mut self) {
        if self.next.take().is_some() {
            (self.recent, self.since) = (Recent::NONE, Recent::NONE);
            self.missed = self.missed.saturating_add(1);
        }
    }

    /// 文書 `document` を鳴らして測った値。まだ別の文書のものしか届いていなければ `None`。
    #[must_use]
    pub fn of(&self, document: Generation) -> Option<Heard> {
        let own = self.start.filter(|start| start.document == document);
        own.map(|_| self.now())
    }

    fn now(&self) -> Heard {
        // 余韻が消えたあとも、フィルターには、ごく小さい値が残る。
        let loud = |power: f64| Some(lufs(power)).filter(|own| *own > FLOOR);
        Heard {
            momentary: self
                .recent
                .sum::<BLOCK>()
                .and_then(|sum| loud(sum / BLOCK as f64)),
            short_term: self
                .recent
                .sum::<SHORT>()
                .and_then(|sum| loud(sum / SHORT as f64)),
            integrated: self.blocks.loudness(),
            true_peak: (self.peak > 0.0).then(|| 20.0 * f64::from(self.peak).log10()),
            missed: self.missed,
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::super::LoudnessMeter;
    use super::*;

    const RATE: u32 = 8_000;

    fn run(starts: u64) -> Start {
        Start {
            document: Generation::FIRST,
            starts,
        }
    }

    fn noise(seed: u64, frames: usize) -> Vec<f32> {
        let mut state = seed | 1;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / 8_388_608.0 - 1.0
        };
        // 0.5 秒ごとに大きさを変える: 除くかたまりもできるように。
        (0..frames * 2)
            .map(|at| next() * [0.5, 0.02, 0.9, 0.0][at / 8_000 % 4])
            .collect()
    }

    /// `samples` を `cuts` の長さで渡したときに届くもの。
    fn hops(tally: &mut Tally, start: u64, samples: &[f32], cuts: &[usize]) -> Vec<Hop> {
        let (mut rest, mut found) = (samples, Vec::new());
        for cut in cuts.iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (now, later) = rest.split_at((cut * 2).min(rest.len()));
            tally.add(run(start), now);
            found.extend_from_slice(tally.hops());
            rest = later;
        }
        found
    }

    fn close(own: Option<f64>, told: Option<f64>) -> bool {
        match (own, told) {
            (Some(own), Some(told)) => (own - told).abs() < 1e-9,
            (own, told) => own == told,
        }
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(48))]

        /// 書き出しの測り方と、同じ値になる。ブロックの切り方によらず、届くものは 1 ビットも違わない。
        #[test]
        fn a_song_heard_live_measures_like_its_export(
            seed in any::<u64>(),
            tenths in 0_usize..60,
            cuts in prop::collection::vec(1_usize..4_096, 1..6),
        ) {
            let samples = noise(seed, tenths * 800);
            // ピークは、補うのに要るぶんだけ遅れて見えるので、あとに無音を 100 ms。
            let mut played = samples.clone();
            played.resize(samples.len() + 1_600, 0.0);
            let found = hops(&mut Tally::new(RATE), 1, &played, &cuts);
            prop_assert_eq!(&found, &hops(&mut Tally::new(RATE), 1, &played, &[128]));
            let mut loud = Loud::default();
            for hop in found.iter() { loud.add(hop); }
            let mut meter = LoudnessMeter::new(RATE);
            meter.add(&played);
            let (own, told) = (loud.now(), meter.finish());
            prop_assert!(close(own.integrated, told.lufs), "{own:?} {told:?}");
            prop_assert!(close(own.true_peak, told.true_peak_db), "{own:?} {told:?}");
            prop_assert_eq!(own.missed, 0);
        }

        /// どれが届かなくても、いくつ抜けたかが分かる (最後の 1 つが届いていれば)。
        #[test]
        fn every_hop_that_did_not_arrive_is_counted(
            arrives in prop::collection::vec(any::<bool>(), 0..80),
        ) {
            let mut loud = Loud::default();
            let hop = |number| Hop { number, start: run(3), power: 0.1, peak: 0.5 };
            loud.add(&hop(0));
            let mut lost = 0;
            for (number, arrives) in (1..).zip(&arrives) {
                if *arrives { loud.add(&hop(number)); } else { lost += 1; }
            }
            loud.add(&hop(arrives.len() as u64 + 1));
            prop_assert_eq!(loud.now().missed, lost);
        }
    }

    #[test]
    fn a_new_start_measures_anew_and_what_sounds_now_goes_on() {
        let (mut tally, mut loud) = (Tally::new(RATE), Loud::default());
        let soft: Vec<f32> = noise(5, 32_000)
            .iter()
            .map(|sample| sample * 0.01)
            .collect();
        for hop in hops(&mut tally, 1, &noise(9, 32_300), &[512]) {
            loud.add(&hop);
        }
        let before = loud.now();
        assert!(before.true_peak.is_some_and(|peak| peak > -3.0));
        let next = hops(&mut tally, 2, &soft, &[512]);
        loud.add(&next[0]);
        let first = loud.now();
        assert_eq!(first.integrated, None, "0.4 秒はまだない");
        assert!(first.true_peak < before.true_peak);
        assert!(first.short_term.is_some(), "直近の 3 秒は続く");
        for hop in next[1..].iter() {
            loud.add(hop);
        }
        let mut alone = Loud::default();
        for hop in next.iter() {
            alone.add(hop);
        }
        assert_eq!(loud.now(), alone.now(), "前の再生は残らない");
        assert_eq!(loud.now().missed, 0);
    }

    #[test]
    fn asking_to_measure_anew_forgets_the_whole_but_not_the_last_seconds() {
        let (mut tally, mut loud) = (Tally::new(RATE), Loud::default());
        for hop in hops(&mut tally, 1, &noise(9, 32_000), &[512]) {
            loud.add(&hop);
        }
        let before = loud.now();
        loud.restart();
        let now = loud.now();
        assert_eq!((now.integrated, now.true_peak), (None, None));
        assert_eq!(
            (now.momentary, now.short_term),
            (before.momentary, before.short_term)
        );
    }

    #[test]
    fn a_stream_that_was_replaced_leaves_a_gap_and_not_a_wrong_value() {
        let (mut tally, mut loud) = (Tally::new(RATE), Loud::default());
        loud.cut();
        assert_eq!(loud.now().missed, 0, "まだ何も測っていない");
        for hop in hops(&mut tally, 4, &noise(9, 32_000), &[512]) {
            loud.add(&hop);
        }
        let before = loud.now();
        loud.cut();
        loud.cut();
        for hop in hops(&mut Tally::new(RATE), 4, &noise(9, 8_000), &[512]) {
            loud.add(&hop);
        }
        let now = loud.now();
        assert_eq!(now.missed, 1);
        assert!(now.true_peak >= before.true_peak && now.integrated.is_some());
    }

    #[test]
    fn a_block_longer_than_promised_shows_as_missing() {
        let (mut tally, mut loud) = (Tally::new(RATE), Loud::default());
        tally.add(run(1), &vec![0.1; 800 * 2 * (MOST + 3)]);
        assert_eq!(tally.hops().len(), MOST);
        for hop in tally.hops().iter() {
            loud.add(hop);
        }
        tally.add(run(1), &vec![0.1; 1_600]);
        for hop in tally.hops().iter() {
            loud.add(hop);
        }
        assert_eq!(loud.now().missed, 3);
    }

    /// 数でない値が 1 つ混ざっても、失うのはその 100 ms だけ。そのあとは、また測れる。
    #[test]
    fn one_bad_sample_costs_one_hop_and_not_the_meter() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut played = noise(9, 16_000);
            played[1_600 * 7 + 11] = bad;
            let found = hops(&mut Tally::new(RATE), 1, &played, &[512]);
            let mut loud = Loud::default();
            for hop in found.iter() {
                loud.add(hop);
            }
            let numbers: Vec<u64> = found.iter().map(|hop| hop.number).collect();
            let expected: Vec<u64> = (0..20).filter(|number| *number != 7).collect();
            assert_eq!(numbers, expected, "{bad}");
            let now = loud.now();
            assert_eq!(now.missed, 1);
            assert!(now.integrated.is_some_and(f64::is_finite));
            assert!(now.true_peak.is_some_and(f64::is_finite));
        }
    }

    /// 大きい音のあとの長い無音で、フィルターは、非正規化数を通らずに、ちょうど 0 になる。
    #[test]
    fn silence_after_a_loud_sound_leaves_nothing_in_the_filters() {
        for rate in [8_000, 48_000, 192_000] {
            let mut tally = Tally::new(rate);
            let state = |tally: &Tally| tally.weighted.filters.map(|own| own.z);
            tally.add(run(1), &noise(9, rate as usize));
            let mut hops = 0;
            while state(&tally) != [[[0.0; 2]; 2]; 2] {
                assert!(hops < 100, "{rate}: 10 秒たっても 0 にならない");
                tally.add(run(1), &vec![0.0; rate as usize / 5]);
                let states = state(&tally);
                let mut left = states.as_flattened().as_flattened().iter();
                assert!(left.all(|x| !x.is_subnormal()), "{rate}: {states:?}");
                hops += 1;
            }
            tally.add(run(1), &vec![0.0; rate as usize / 5]);
            assert_eq!(tally.hops().last().map(|hop| hop.power), Some(0.0));
        }
    }

    #[test]
    fn the_values_of_another_document_are_not_shown() {
        let mut loud = Loud::default();
        assert_eq!(loud.of(Generation::FIRST), None);
        loud.add(&Hop {
            start: run(1),
            ..Hop::default()
        });
        assert!(loud.of(Generation::FIRST).is_some());
        assert_eq!(loud.of(Generation::FIRST.next()), None);
    }
}
