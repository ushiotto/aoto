//! 発音を [`LANES`] つずつ横に並べて通すフィルター。遅れのない帰還 (zero-delay feedback) で、カットオフを毎フレーム動かしても発散しない。
//!
//! 状態は発音が持ち ([`Memory`])、通すあいだだけ並べる。どの発音と並んでも、出力は 1 ビットも変わらない。

use super::filter::LADDER_MAX_FEEDBACK;
use super::lanes::{Lanes, LANES};

/// 1 組に並べる発音の数。
pub const WIDTH: usize = LANES;

/// 1 度に通すフレーム数の上限。
pub const SPAN: usize = 32;

/// フィルターの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// 12 dB/oct。
    Lowpass,
    Bandpass,
    Highpass,
    /// 24 dB/oct のローパス。帰還の手前で歪む。レゾナンス 0.89 より上で、入力がなくても鳴り続ける。
    Ladder,
}

/// 発音 1 つの、フィルターの状態。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Memory([f64; 4]);

/// 発音 1 つの、1 フレームぶんの入力と設定。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Feed {
    pub wave: f64,
    /// 台形積分の係数 `tan(pi * fc / fs)`。
    pub warp: f64,
    /// 0 以上 1 以下。
    pub resonance: f64,
}

/// 並べた発音。
#[derive(Debug, Clone)]
pub struct Group {
    ladder: bool,
    used: usize,
    wave: [Lanes; SPAN],
    warp: [Lanes; SPAN],
    resonance: [Lanes; SPAN],
    drive: Lanes,
    /// 12 dB/oct の出力の混ぜ方: 高いところ、真ん中、低いところ。
    mix: [Lanes; 3],
    memory: [Lanes; 4],
}

impl Group {
    /// `like` と同じ種類 (ラダーか、ほかか) の発音を並べる、空の組。
    #[must_use]
    pub fn of(like: Shape) -> Self {
        let zero = Lanes::all(0.0);
        Self {
            ladder: like == Shape::Ladder,
            used: 0,
            wave: [zero; SPAN],
            warp: [zero; SPAN],
            resonance: [zero; SPAN],
            drive: zero,
            mix: [zero; 3],
            memory: [zero; 4],
        }
    }

    /// `shape` の発音を、もう 1 つ並べられるか。
    #[must_use]
    pub fn takes(&self, shape: Shape) -> bool {
        self.used < LANES && self.admits(shape)
    }

    /// 並べたものを降ろす。種類はそのまま。残った値は、次に並べるものが上書きする。
    pub fn empty(&mut self) {
        self.used = 0;
    }

    /// `shape` の発音と、同じ組で通せるか。
    #[must_use]
    pub fn admits(&self, shape: Shape) -> bool {
        self.ladder == (shape == Shape::Ladder)
    }

    /// 発音を 1 つ並べて、その列の番号を返す。`feeds` は [`SPAN`] フレームまで。
    pub fn push(
        &mut self,
        (shape, drive): (Shape, f64),
        memory: &Memory,
        feeds: impl Iterator<Item = Feed>,
    ) -> usize {
        let lane = self.used;
        self.used += 1;
        let rows = self.wave.iter_mut().zip(&mut self.warp);
        for (((wave, warp), resonance), feed) in rows.zip(&mut self.resonance).zip(feeds) {
            wave.put(lane, feed.wave);
            warp.put(lane, feed.warp);
            resonance.put(lane, feed.resonance);
        }
        self.drive.put(lane, drive);
        let mix = match shape {
            Shape::Highpass => [1.0, 0.0, 0.0],
            Shape::Bandpass => [0.0, 1.0, 0.0],
            Shape::Lowpass | Shape::Ladder => [0.0, 0.0, 1.0],
        };
        for (own, value) in self.mix.iter_mut().zip(mix) {
            own.put(lane, value);
        }
        for (own, value) in self.memory.iter_mut().zip(memory.0) {
            own.put(lane, value);
        }
        lane
    }

    /// 並べた全部を、頭から `count` フレーム通す。
    pub fn run(&mut self, count: usize) {
        if self.ladder {
            self.run_ladder(count);
        } else {
            self.run_state_variable(count);
        }
    }

    /// `lane` 列めの、通したあとの音。
    pub fn heard(&self, lane: usize) -> impl Iterator<Item = f64> + '_ {
        self.wave.iter().map(move |own| own.at(lane))
    }

    /// `lane` 列めの、通したあとの状態。
    #[must_use]
    pub fn memory(&self, lane: usize) -> Memory {
        Memory(self.memory.map(|own| own.at(lane)))
    }

    fn run_state_variable(&mut self, count: usize) {
        let (one, two) = (Lanes::all(1.0), Lanes::all(2.0));
        let [mut low, mut high, ..] = self.memory;
        let [top, middle, bottom] = self.mix;
        let rows = self.wave.iter_mut().zip(&self.warp).zip(&self.resonance);
        for ((wave, warp), resonance) in rows.take(count) {
            let damping = two - *resonance * Lanes::all(1.96);
            let a1 = (one + *warp * (*warp + damping)).recip();
            let a2 = *warp * a1;
            let a3 = *warp * a2;
            let rest = *wave - high;
            let band = a1 * low + a2 * rest;
            let under = high + a2 * low + a3 * rest;
            low = two * band - low;
            high = two * under - high;
            let over = *wave - damping * band - under;
            *wave = top * over + middle * band + bottom * under;
        }
        let [first, second, ..] = &mut self.memory;
        (*first, *second) = (low, high);
    }

    fn run_ladder(&mut self, count: usize) {
        let one = Lanes::all(1.0);
        let mut stages = self.memory;
        let rows = self.wave.iter_mut().zip(&self.warp).zip(&self.resonance);
        for ((wave, warp), resonance) in rows.take(count) {
            let gain = *warp * (one + *warp).recip();
            let feedback = *resonance * Lanes::all(LADDER_MAX_FEEDBACK);
            // 4 段ぶんの状態が、この 1 フレームの出力に寄与する量。これで帰還を遅れなしで解く。
            let [a, b, c, d] = stages;
            let held = (((a * gain + b) * gain + c) * gain + d) * (one - gain);
            let square = gain * gain;
            let looped = one + feedback * square * square;
            let mut out = ((*wave * self.drive - feedback * held) * looped.recip()).map(bend);
            for stage in &mut stages {
                let step = (out - *stage) * gain;
                out = step + *stage;
                *stage = out + step;
            }
            *wave = out;
        }
        self.memory = stages;
    }
}

/// `tanh` によく似た曲線 (割り算 1 つ)。±3 でちょうど ±1 になり、その外は平ら。
#[inline]
fn bend(x: f64) -> f64 {
    let x = x.clamp(-3.0, 3.0);
    let square = x * x;
    x * (27.0 + square) / (27.0 + 9.0 * square)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::super::filter::{Ladder, Svf, SvfMode};
    use super::*;

    const SHAPES: [Shape; 4] = [
        Shape::Lowpass,
        Shape::Bandpass,
        Shape::Highpass,
        Shape::Ladder,
    ];

    /// 発音 1 つ: 形と歪み、鳴り終わるフレーム、フレームごとの入力。
    #[derive(Debug, Clone)]
    struct Own {
        filter: (Shape, f64),
        feeds: Vec<Feed>,
    }

    fn own() -> impl Strategy<Value = Own> {
        let feed = (-4.0..4.0_f64, 0.0005..20.0_f64, 0.0..=1.0_f64);
        let feed = feed.prop_map(|(wave, warp, resonance)| Feed {
            wave,
            warp,
            resonance,
        });
        let filter = (prop::sample::select(SHAPES.to_vec()), 0.1..20.0_f64);
        // 長さが違う: 組の中で、先に終わる発音がある。
        (filter, prop::collection::vec(feed, 1..200))
            .prop_map(|(filter, feeds)| Own { filter, feeds })
    }

    /// `voices` を、`order` の順に、`span` フレームずつ、入るだけ並べて通す。発音ごとの音と、最後の状態。
    fn together(voices: &[Own], order: &[usize], span: usize) -> Vec<(Vec<u64>, Memory)> {
        let mut heard = vec![(Vec::new(), Memory::default()); voices.len()];
        let longest = voices.iter().map(|own| own.feeds.len()).max().unwrap_or(0);
        for at in (0..longest).step_by(span) {
            let mut groups: Vec<(Group, Vec<(usize, usize)>)> = Vec::new();
            for index in order {
                let own = &voices[*index];
                if at >= own.feeds.len() {
                    continue;
                }
                let part = &own.feeds[at..own.feeds.len().min(at + span)];
                if !groups
                    .last()
                    .is_some_and(|(group, _)| group.takes(own.filter.0))
                {
                    groups.push((Group::of(own.filter.0), Vec::new()));
                }
                let (group, lanes) = groups.last_mut().expect("a group");
                let lane = group.push(own.filter, &heard[*index].1, part.iter().copied());
                assert_eq!(lane, lanes.len());
                lanes.push((*index, part.len()));
            }
            for (mut group, lanes) in groups {
                // 先に終わる発音があっても、いちばん長いものまで通す。状態は、続く発音だけが使う。
                group.run(lanes.iter().map(|(_, count)| *count).max().unwrap_or(0));
                for (lane, (index, count)) in lanes.into_iter().enumerate() {
                    let own = &mut heard[index];
                    own.0
                        .extend(group.heard(lane).take(count).map(f64::to_bits));
                    if count == span {
                        own.1 = group.memory(lane);
                    }
                }
            }
        }
        heard
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(100))]

        /// どの発音と並んでも、どの順でも、先に終わる発音があっても、1 つだけで通したときと 1 ビットも変わらない。
        #[test]
        fn who_shares_a_group_changes_nothing(
            voices in prop::collection::vec(own(), 1..20),
            seed in any::<prop::sample::Index>(),
            span in 1..=SPAN,
        ) {
            let mut order: Vec<usize> = (0..voices.len()).collect();
            order.rotate_left(seed.index(voices.len()));
            let told: Vec<_> = (0..voices.len())
                .map(|index| together(&voices, &[index], span)[index].0.clone())
                .collect();
            let all: Vec<_> = together(&voices, &order, span).into_iter().map(|own| own.0).collect();
            prop_assert!(all == told);
            prop_assert!(all.iter().flatten().all(|own| f64::from_bits(*own).is_finite()));
        }

        /// ブロックの切り方でも変わらない。
        #[test]
        fn where_it_is_cut_changes_nothing(own in own(), span in 1..=SPAN) {
            let voices = [own];
            prop_assert!(together(&voices, &[0], span)[0].0 == together(&voices, &[0], SPAN)[0].0);
        }
    }

    /// 1 つずつ通すフィルターと同じ音: 12 dB/oct は丸めの違いだけ、ラダーは曲線の違いだけ。
    #[test]
    fn it_sounds_like_the_filters_one_at_a_time() {
        let (hz, rate, resonance) = (900.0, 48_000.0, 0.6);
        let warp = (std::f64::consts::PI * hz / rate).tan();
        let wave = |at: usize| 2.0 * (at as f64 * 0.004_58).fract() - 1.0;
        let feeds: Vec<Feed> = (0..4_800)
            .map(|at| Feed {
                wave: wave(at),
                warp,
                resonance,
            })
            .collect();
        for (shape, bound) in SHAPES.into_iter().zip([1e-10, 1e-10, 1e-10, 0.03]) {
            let (mut svf, mut ladder) = (Svf::new(), Ladder::new());
            svf.set(hz, resonance, rate);
            ladder.set(hz, rate);
            let own = Own {
                filter: (shape, 2.0),
                feeds: feeds.clone(),
            };
            let heard = together(&[own], &[0], SPAN);
            let mut apart = 0.0_f64;
            for (at, bits) in heard[0].0.iter().enumerate() {
                let told = match shape {
                    Shape::Lowpass => svf.tick(wave(at), SvfMode::Lowpass),
                    Shape::Bandpass => svf.tick(wave(at), SvfMode::Bandpass),
                    Shape::Highpass => svf.tick(wave(at), SvfMode::Highpass),
                    Shape::Ladder => ladder.tick(wave(at), resonance, 2.0),
                };
                apart = apart.max((f64::from_bits(*bits) - told).abs());
            }
            println!("{shape:?}: {apart:e}");
            assert!(apart < bound, "{shape:?}: {apart}");
        }
    }
}
