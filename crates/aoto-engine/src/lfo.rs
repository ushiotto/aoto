//! トラックの LFO ([`aoto_core::Lfo`]) を鳴らす: 計画の中の形と量と、それを読む曲の時計。
//!
//! # 置き場所
//!
//! 計画には、トラックごとの形と、つまみごとの量 ([`TrackMods`])。エンジンには、曲の時計の履歴が 1 つだけ ([`SongClock`])。値を使うところは、
//! エンベロープと同じ [`crate::envelope::Cursor`] で読む: もとの値 (手、エンベロープ、つまみ) を決めたあとで、ここの [`Knob::swing`] が
//! 揺れを足し、全部足してから 1 度だけ範囲に収める。LFO のないつまみの計算は、何も変わらない。
//!
//! # 時計
//!
//! 形の値は、時計の 1 点 ([`Instant`]) だけから決まる: 前のフレームの値も、ブロックの切り方も、計画の取り替えも、入らない。
//! 拍の速さは曲の位置から、秒の速さは再生を始めてから鳴らしたフレーム数から。曲が止まっていれば、どちらも動かない。
//!
//! 履歴は、エンベロープの時計 ([`crate::envelope::Score`]) と同じ理由で、同じ長さだけ要る: 音が遅れて届くところは、そのぶん前を読む。
//! 長さは、**その計画でいちばん遅れて読むところ** から決めて、計画が持ってくる。だから、履歴より長い遅れは作れない。遅れが
//! 長くなったときは、読むところ ([`crate::envelope::Reading`]) が、伸びたぶんだけ待ってから移る。LFO が 1 つもなくても
//! 書く: 鳴っている途中に足した LFO も、はじめから正しいところを読む。
//!
//! # 飛び
//!
//! 値の飛ぶところ (四角、のこぎり、サンプルホールド、頭出し、折り返し、計画の中身が替わった) では、つまみを動かしたときと同じ時間を
//! かけてつなぐ。どこでも、つまみの端から端までを、その値の傾斜の時間 (多くは 5 ms) より速くは動かない。

use aoto_core::{
    Automated, Beats, Lfo, LfoRate, LfoShape, LfoStart, SampleFrame, SampleRate, TICKS_PER_BEAT,
};

use crate::envelope::{Ring, Scale};
use crate::timeline::Timeline;

mod rounded;

pub(crate) use rounded::Since;

/// 曲の時計の 1 点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Instant {
    /// 曲の位置 (tick)。
    beat: u64,
    /// 再生を始めてから鳴らしたフレーム数。
    played: u64,
    /// 続けて鳴っているとき、1 フレームで進む tick の上限。
    step: u64,
}

/// 曲の時計の履歴。エンジンに 1 つ。
#[derive(Debug)]
pub(crate) struct SongClock {
    ring: Ring<Option<Instant>>,
    /// いま書いている音のかたまりのフレーム数。
    chunk: usize,
    /// 再生を始めてから鳴らしたフレーム数と、その再生 (止めた数。進んでいなければ `None`)。
    played: u64,
    run: Option<u64>,
}

impl SongClock {
    /// `late` フレーム前まで読める履歴。確保する (制御側で呼ぶ)。
    pub(crate) fn new(late: u32) -> Self {
        Self {
            ring: Ring::reaching(late),
            ..Self::none()
        }
    }

    /// 置き場のないもの (計画をまだ受け取っていない)。
    pub(crate) fn none() -> Self {
        Self {
            ring: Ring::none(),
            chunk: 0,
            played: 0,
            run: None,
        }
    }

    /// 前の計画の履歴 `old` の続きになる。確保も解放もしない。
    pub(crate) fn follow(&mut self, old: &mut Self) {
        self.ring.follow(&mut old.ring);
        (self.played, self.run) = (old.played, old.run);
    }

    /// 別の文書になった (か、頭に戻した): 前の再生の長さを忘れる。
    pub(crate) const fn forget(&mut self) {
        (self.played, self.run) = (0, None);
        self.ring.clear();
    }

    /// `start` から `len` フレームの時計を書く。`rolling` は、進んでいる曲の時計。進んでいなければ、`held` で止まっている。
    /// `stops` は、これまでに止めた数: 続けて進んでいても、違えば別の再生。
    pub(crate) fn record(
        &mut self,
        rolling: Option<&Timeline>,
        (held, stops): (Beats, u64),
        start: SampleFrame,
        len: usize,
    ) {
        self.chunk = len;
        let run = rolling.map(|_| stops);
        if run.is_some() && self.run != run {
            self.played = 0;
        }
        self.run = run;
        let Some(timeline) = rolling else {
            let now = Instant {
                beat: held.ticks(),
                played: self.played,
                step: 0,
            };
            (0..len).for_each(|_| self.ring.push(Some(now)));
            return;
        };
        let step = timeline.whole_ticks_per_frame() + 1;
        for beat in timeline.beats_from(start).take(len) {
            self.ring.push(Some(Instant {
                beat: beat.ticks(),
                played: self.played,
                step,
            }));
            self.played += 1;
        }
    }

    /// 再生を始めてから鳴らしたフレーム数。止まっているあいだは、止めたところのまま。
    pub(crate) const fn played(&self) -> u64 {
        self.played
    }

    /// いま書いている音の `at` フレームめから、`late` フレーム前。書き始める前なら、いちばん古いところ。
    pub(crate) fn at(&self, at: usize, late: u32) -> Option<Instant> {
        let late = usize::try_from(late).unwrap_or(usize::MAX);
        let back = self.chunk.saturating_sub(at).saturating_add(late);
        debug_assert!(
            back <= self.ring.len(),
            "曲の時計の履歴より前を読んでいます。plan.rs の racks で、いちばん遅れて読むところを数え落としていないか見てください"
        );
        self.ring.back(back.min(self.ring.written()))
    }
}

/// 1 周の進み方。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Turn {
    /// 1 周の tick。整数に丸めない: 1 周の誤差は、曲が進むほど、周の数だけ溜まる。
    Beats { period: f64 },
    /// 1 フレームに回る数。
    Hz { pace: f64 },
}

/// LFO 1 つの形。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Wave {
    shape: LfoShape,
    seed: u32,
    turn: Turn,
    /// ずらす割合 (0 以上 1 未満)。
    offset: f64,
}

/// 時計の 1 点での、LFO 1 つの居どころ。
#[derive(Debug, Clone, Copy)]
struct Place {
    /// 何周めか。
    cycle: u64,
    /// 周の中の位置 (0 以上 1 未満)。
    phase: f64,
}

impl Wave {
    pub(crate) fn new(lfo: &Lfo, rate: SampleRate) -> Self {
        Self {
            shape: lfo.shape,
            seed: lfo.seed,
            turn: match lfo.rate {
                LfoRate::Beats(beats) => Turn::Beats {
                    period: beats * TICKS_PER_BEAT as f64,
                },
                LfoRate::Hz(hz) => Turn::Hz {
                    pace: hz / f64::from(rate.hz()),
                },
            },
            // 1 周ずらすのは、ずらさないのと同じ。
            offset: f64::from(lfo.phase).fract(),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "負にならない周の数"
    )]
    fn place(&self, now: Instant) -> Place {
        let (cycle, phase) = match self.turn {
            Turn::Beats { period } => {
                // 周の数を先に決めて、残りを丸めずに引く (`mul_add`)。どれだけ進んでも、位相の桁が減らない。
                let beat = now.beat as f64;
                let cycle = (beat / period).floor();
                let rest = cycle.mul_add(-period, beat) / period;
                // 割り算の丸めで、ちょうど周の境目を越えていることがある。
                let over = rest.floor();
                (cycle + over, rest - over)
            }
            Turn::Hz { pace } => {
                let gone = now.played as f64 * pace;
                (gone.floor(), gone.fract())
            }
        };
        let phase = phase + self.offset;
        let over = phase.floor();
        Place {
            cycle: (cycle + over) as u64,
            phase: phase - over,
        }
    }

    /// 形の値 (-1 から 1)。
    fn level(&self, place: Place) -> f64 {
        let phase = place.phase;
        match self.shape {
            LfoShape::Sine => sine(phase),
            LfoShape::Triangle => 1.0 - 4.0 * ((phase + 0.25).fract() - 0.5).abs(),
            LfoShape::SawUp => 2.0 * phase - 1.0,
            LfoShape::SawDown => 1.0 - 2.0 * phase,
            LfoShape::Square if phase < 0.5 => 1.0,
            LfoShape::Square => -1.0,
            LfoShape::SampleHold => drawn(self.seed, place.cycle),
        }
    }

    /// 続けて読んだ 2 点 `before` と `now` のあいだで、値が飛んだか。
    fn jumps(&self, before: Instant, now: Instant) -> bool {
        self.leaps((before, self.place(before)), (now, self.place(now)))
    }

    /// `before` のあとに続く `now` での値を `out` に書く。返すのは、1 つ前から飛んだところ (0 番めのビットから)。
    pub(crate) fn follow(&self, before: Instant, now: &[Instant], out: &mut [f64]) -> u32 {
        let mut last = (before, self.place(before));
        let mut leaps = 0;
        for (index, (now, out)) in now.iter().zip(out).enumerate() {
            let next = (*now, self.place(*now));
            *out = self.level(next.1);
            leaps |= u32::from(last.0 != next.0 && self.leaps(last, next)) << index;
            last = next;
        }
        leaps
    }

    /// 続けて読んだ 2 点 (と、そこでの居どころ) のあいだで、値が飛んだか。
    fn leaps(&self, (before, was): (Instant, Place), (now, place): (Instant, Place)) -> bool {
        let edge = match self.shape {
            LfoShape::Sine | LfoShape::Triangle => false,
            LfoShape::SawUp | LfoShape::SawDown => place.phase < was.phase,
            LfoShape::Square | LfoShape::SampleHold => {
                self.level(was).to_bits() != self.level(place).to_bits()
            }
        };
        edge || match self.turn {
            Turn::Beats { period } => {
                // 曲が跳んでも、ちょうど周の続きなら、飛ばない (1 tick より近ければ、丸めの違い)。
                let gone = place.phase - was.phase;
                let gone = (gone - gone.floor()) * period;
                gone > 2.0 * before.step.max(now.step) as f64 && gone < period - 1.0
            }
            Turn::Hz { .. } => now
                .played
                .checked_sub(before.played)
                .is_none_or(|gone| gone > 1),
        }
    }
}

/// サイン。`phase` は 0 以上 1 未満。誤差は 1e-9 より小さい (`the_sine_is_a_sine` が測る)。
fn sine(phase: f64) -> f64 {
    // -1/4 から 1/4 周に折り返して、べき級数で。
    let folded = if phase < 0.25 {
        phase
    } else if phase < 0.75 {
        0.5 - phase
    } else {
        phase - 1.0
    };
    let x = folded * std::f64::consts::TAU;
    let square = x * x;
    // 1/3!, 1/5!, … 1/13!。
    let series = [
        6.0,
        120.0,
        5_040.0,
        362_880.0,
        39_916_800.0,
        6_227_020_800.0_f64,
    ];
    let mut term = x;
    let mut sum = x;
    for factorial in series {
        term *= -square;
        sum += term / factorial;
    }
    sum.clamp(-1.0, 1.0)
}

/// 種と周から決まる、でたらめな値 (-1 から 1)。splitmix64。
fn drawn(seed: u32, cycle: u64) -> f64 {
    let mut x = cycle
        .wrapping_add(u64::from(seed) << 32)
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    (x >> 32) as f64 / f64::from(u32::MAX) * 2.0 - 1.0
}

/// 揺れるつまみ 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Knob {
    target: Automated,
    scale: Scale,
    /// LFO と、その量 (並び順に足す)。
    pulls: Vec<(Wave, f64)>,
    /// 並び順での、それぞれの LFO の番号。
    lfos: Vec<usize>,
}

impl Knob {
    /// もとの値 `base` を、`now` のぶん揺らした値。
    pub(crate) fn swing(&self, base: f32, now: Instant) -> f32 {
        let pulls = self.pulls.iter();
        let sum: f64 = pulls
            .map(|(wave, depth)| depth * wave.level(wave.place(now)))
            .sum();
        self.scale.shift(base, sum)
    }

    /// LFO の番号と、形と、量 (並び順に足す)。
    pub(crate) fn pulls(&self) -> impl Iterator<Item = (usize, &Wave, f64)> {
        let pulls = self.lfos.iter().zip(&self.pulls);
        pulls.map(|(index, (wave, depth))| (*index, wave, *depth))
    }

    /// もとの値 `base` を、目盛り全体の `share` だけ動かした値。
    pub(crate) fn shift(&self, base: f32, share: f64) -> f32 {
        self.scale.shift(base, share)
    }

    /// 続けて読んだ 2 点のあいだで、どれかの LFO が飛んだか。量が 0 の LFO は、何も動かさないので、飛びにも数えない: 数えると、一緒に
    /// 揺らすほかの LFO が、つなぎのあいだ遅れる。
    pub(crate) fn jumps(&self, before: Instant, now: Instant) -> bool {
        let mut pulls = self.pulls.iter().filter(|(_, depth)| *depth != 0.0);
        pulls.any(|(wave, _)| wave.jumps(before, now))
    }
}

/// トラック 1 つ (かマスター) の、LFO が揺らすつまみ。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TrackMods {
    knobs: Vec<Knob>,
}

impl TrackMods {
    /// トラックかマスターの LFO `lfos` のうち、トラックの時計で回るもの。ノートの頭から始まるものは、発音が自分で読む ([`crate::voices`] の
    /// `sway.rs`)。確保する (制御側で呼ぶ)。
    pub(crate) fn of(lfos: &[Lfo], rate: SampleRate) -> Self {
        let mut knobs: Vec<Knob> = Vec::new();
        let own = lfos.iter().enumerate();
        for (index, lfo) in own.filter(|(_, own)| own.start == LfoStart::Track) {
            let wave = Wave::new(lfo, rate);
            for own in &lfo.targets {
                let pull = (wave, f64::from(own.depth));
                if let Some(knob) = knobs.iter_mut().find(|knob| knob.target == own.target) {
                    knob.pulls.push(pull);
                    knob.lfos.push(index);
                } else if let Some(scale) = Scale::of(own.target, rate) {
                    knobs.push(Knob {
                        target: own.target,
                        scale,
                        pulls: vec![pull],
                        lfos: vec![index],
                    });
                }
            }
        }
        Self { knobs }
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.knobs.is_empty()
    }

    pub(crate) fn targets(&self) -> impl Iterator<Item = Automated> + '_ {
        self.knobs.iter().map(|knob| knob.target)
    }

    /// `target` を揺らすつまみの番号。
    pub(crate) fn find(&self, target: Automated) -> Option<usize> {
        self.targets().position(|own| own == target)
    }

    pub(crate) fn knob(&self, at: usize) -> Option<&Knob> {
        self.knobs.get(at)
    }
}

/// もとの値が `base` のつまみ `target` を、`lfos` が揺らした、曲の `at` での値。飛びをつなぐ前のもの。動かさなければ `None`。`played` は、
/// 再生を始めてから鳴らしたフレーム数 (秒の速さの LFO は、これで回る)。画面の式を突き合わせる表 (`aoto-harness/tests/engine_tables.rs`) が使う。確保する。
#[must_use]
pub fn swung(
    lfos: &[Lfo],
    target: Automated,
    base: f32,
    (at, played): (Beats, u64),
    rate: SampleRate,
) -> Option<f32> {
    let mods = TrackMods::of(lfos, rate);
    let knob = mods.knob(mods.find(target)?)?;
    let now = Instant {
        beat: at.ticks(),
        played,
        step: 0,
    };
    Some(knob.swing(base, now))
}

#[cfg(test)]
mod tests;
