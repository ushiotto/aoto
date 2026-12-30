//! 減算方式の発音: オシレーター 2 つ・サブ・雑音 → フィルター → 音量。
//!
//! フィルターは、同じトラックの発音を横に並べて通す ([`choir`])。だから発音は、自分では音を足さず、フィルターに入る音
//! ([`Analog::feed`]) と、出てきた音にかける音量を渡す。
//!
//! オシレーターと包絡の状態は、途中から鳴らすときも式で求まる。フィルターは前の音を覚えているので、式では求まらない: 途中から鳴らすと、
//! 何も入っていない状態から始まる (チェーンのフィルターと同じ)。

use std::f64::consts::PI;

use super::amp::{Amp, Loudness, BATCH};
use super::envelope::{Contour, Envelope};
use super::source::Fade;
use crate::synth::filter::{MAX_FILTER_HZ, MIN_FILTER_HZ};
use crate::synth::group::{Feed, Group, Memory, Shape, SPAN};
use crate::synth::noise::WhiteNoise;
use crate::synth::osc::{Oscillator, Waveform, MAX_PHASE_INCREMENT};

const _: () = assert!(BATCH == SPAN, "発音とフィルターは、同じ長さずつ進む");

/// カットオフを求め直すフレームの間隔。あいだは直線。ノートの頭から数えるので、ブロックの切り方によらない。
const STEP: u8 = 16;

/// 音作りの済んだ減算方式。時間はエンジンのフレーム。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Patch {
    pub(super) loudness: Loudness,
    pub(super) first: Waveform,
    pub(super) second: Waveform,
    /// 2 つめの大きさと、1 つめに対する高さの比。
    pub(super) level: f64,
    pub(super) ratio: f64,
    pub(super) width: f64,
    pub(super) sub: f64,
    pub(super) noise: f64,
    pub(super) shape: Shape,
    pub(super) drive: f64,
    pub(super) cutoff_hz: f64,
    pub(super) resonance: f64,
    /// カットオフが、ノートの高さについていく割合。
    pub(super) track: f64,
    /// 包絡がカットオフを動かす幅 (オクターブ) と、その形。鍵を離しても続く。
    pub(super) amount: f64,
    pub(super) sweep: Contour,
    pub(super) rate: f64,
}

/// 発音 1 つ。
#[derive(Debug, Clone, Copy)]
pub(super) struct Analog {
    patch: Patch,
    first: Oscillator,
    second: Oscillator,
    sub: Oscillator,
    noise: WhiteNoise,
    increment: f64,
    amp: Amp,
    sweep: Envelope,
    /// いまのフィルターの係数と、1 フレームの進み、次に求め直すまでのフレーム数。
    warp: f64,
    slope: f64,
    left: u8,
    memory: Memory,
}

impl Analog {
    /// 発音から `age` フレームめ。`increment` は、ノートの高さの 1 フレームの位相の進み。
    pub(super) fn at(
        patch: &Patch,
        (increment, seed): (f64, u64),
        velocity: f64,
        age: u64,
    ) -> Self {
        #[expect(
            clippy::cast_precision_loss,
            reason = "経過フレーム数は、2^53 (48 kHz で 5900 年) よりずっと小さい"
        )]
        let frames = age as f64;
        let turned = |ratio: f64| {
            let mut own = Oscillator::new();
            own.set_phase(frames * (increment * ratio).min(MAX_PHASE_INCREMENT));
            own
        };
        // 折れ線の、いまのところ。最初の間隔だけは、平ら。
        let since = age % u64::from(STEP);
        let node = |age: u64| Envelope::at(&patch.sweep, age).tick(&patch.sweep);
        let from = age - since;
        let to = patch.warp(increment, node(from));
        let before = from.checked_sub(STEP.into());
        let before = before.map_or(to, |age| patch.warp(increment, node(age)));
        let slope = (to - before) / f64::from(STEP);
        Self {
            patch: *patch,
            first: turned(1.0),
            second: turned(patch.ratio),
            sub: turned(0.5),
            noise: WhiteNoise::at(seed, age),
            increment,
            amp: Amp::at(patch.loudness, velocity, age),
            sweep: Envelope::at(&patch.sweep, age),
            warp: before + slope * since as f64,
            slope,
            left: if since == 0 { 0 } else { STEP - (since as u8) },
            memory: Memory::default(),
        }
    }

    pub(super) fn tune(&mut self, increment: f64) {
        self.increment = increment;
    }

    pub(super) fn release(&mut self) {
        self.amp.release();
    }

    pub(super) fn is_done(&self) -> bool {
        self.amp.is_done()
    }

    /// フィルターに入る、次の `count` フレームの音と、フィルターの係数。
    fn feed(&mut self, count: usize) -> ([f64; SPAN], [f64; SPAN]) {
        let patch = &self.patch;
        let (increment, width) = (self.increment, patch.width);
        let (mut waves, mut warps) = ([0.0; SPAN], [0.0; SPAN]);
        let out = waves.get_mut(..count).unwrap_or_default();
        add(&mut self.first, (patch.first, increment, width), 1.0, out);
        // 大きさが 0 のものは、手間もかけない。
        if patch.level > 0.0 {
            let second = (patch.second, increment * patch.ratio, width);
            add(&mut self.second, second, patch.level, out);
        }
        if patch.sub > 0.0 {
            let sub = (Waveform::Square, increment * 0.5, 0.5);
            add(&mut self.sub, sub, patch.sub, out);
        }
        if patch.noise > 0.0 {
            for wave in out {
                *wave += patch.noise * self.noise.tick();
            }
        }
        for warp in warps.iter_mut().take(count) {
            let swept = self.sweep.tick(&patch.sweep);
            if self.left == 0 {
                let to = patch.warp(increment, swept);
                self.slope = (to - self.warp) / f64::from(STEP);
                self.left = STEP;
            }
            self.left -= 1;
            *warp = self.warp;
            self.warp += self.slope;
        }
        (waves, warps)
    }
}

/// `shape` の波を `level` 倍して足す。波の種類は、フレームごとではなく、ここで 1 度だけ選ぶ。
fn add(
    own: &mut Oscillator,
    (shape, increment, width): (Waveform, f64, f64),
    level: f64,
    out: &mut [f64],
) {
    match shape {
        Waveform::Sine => each(own, out, level, |own| {
            own.tick(Waveform::Sine, increment, width)
        }),
        Waveform::Saw => each(own, out, level, |own| {
            own.tick(Waveform::Saw, increment, width)
        }),
        Waveform::Square => each(own, out, level, |own| {
            own.tick(Waveform::Square, increment, width)
        }),
        Waveform::Triangle => {
            each(own, out, level, |own| {
                own.tick(Waveform::Triangle, increment, width)
            });
        }
    }
}

#[inline(always)]
fn each(own: &mut Oscillator, out: &mut [f64], level: f64, tick: impl Fn(&mut Oscillator) -> f64) {
    let mut turning = *own;
    for wave in out {
        *wave += level * tick(&mut turning);
    }
    *own = turning;
}

impl Patch {
    /// フィルターの係数 `tan(pi * fc / fs)`。
    fn warp(&self, increment: f64, swept: f64) -> f64 {
        // キートラックの真ん中は、中央の C。
        let key = (increment * self.rate / 261.625_565).max(1e-6).log2();
        let hz = self.cutoff_hz * (self.track * key + self.amount * swept).exp2();
        let top = MAX_FILTER_HZ.min(self.rate * 0.49);
        (PI * hz.clamp(MIN_FILTER_HZ, top) / self.rate).tan()
    }
}

/// `voices` (消えていくものには、消し方がつく) を並べてフィルターに通し、`out` に、渡した順に足す。
/// いちばん長く鳴ったものの、足したフレーム数を返す。
pub(super) fn choir<'a>(
    voices: impl Iterator<Item = (&'a mut Analog, Option<&'a mut Fade>)>,
    out: &mut [f64],
) -> usize {
    let mut lived = 0;
    let mut voices = voices.peekable();
    while let Some((lead, _)) = voices.peek() {
        let mut group = Group::of(lead.patch.shape);
        let mut row = [const { None }; crate::synth::group::WIDTH];
        for place in &mut row {
            *place = voices.next_if(|(own, _)| group.admits(own.patch.shape));
        }
        lived = lived.max(sing(&mut group, &mut row, out));
    }
    lived
}

type Singer<'a> = Option<(&'a mut Analog, Option<&'a mut Fade>)>;

/// 1 組ぶん。
fn sing(group: &mut Group, row: &mut [Singer<'_>], out: &mut [f64]) -> usize {
    let mut lived = 0;
    for (index, chunk) in out.chunks_mut(BATCH).enumerate() {
        group.empty();
        let mut parts = [([0.0; BATCH], 0); crate::synth::group::WIDTH];
        let mut longest = 0;
        for ((voice, fade), part) in row.iter_mut().flatten().zip(&mut parts) {
            // もう終わっていれば 0 フレーム。列は空けずに、並びを保つ。
            *part = voice.amp.levels(fade.as_deref_mut(), chunk.len());
            let (waves, warps) = voice.feed(part.1);
            let feeds = waves.into_iter().zip(warps).map(|(wave, warp)| Feed {
                wave,
                warp,
                resonance: voice.patch.resonance,
            });
            let filter = (voice.patch.shape, voice.patch.drive);
            group.push(filter, &voice.memory, feeds.take(part.1));
            longest = longest.max(part.1);
        }
        if longest == 0 {
            break;
        }
        group.run(longest);
        for (lane, ((voice, _), (levels, count))) in row.iter_mut().flatten().zip(parts).enumerate()
        {
            voice.memory = group.memory(lane);
            let heard = group.heard(lane).zip(levels).take(count);
            for (sample, (wave, level)) in chunk.iter_mut().zip(heard) {
                *sample += wave * level;
            }
            if count > 0 {
                lived = lived.max(index * BATCH + count);
            }
        }
    }
    lived
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::super::fm::Fm;
    use super::*;

    const RATE: f64 = 48_000.0;

    fn patch(shape: Shape) -> Patch {
        let held = Contour {
            attack: 0,
            decay: 4_800,
            sustain: 0.5,
        };
        Patch {
            loudness: Loudness {
                contour: held,
                release: 480,
                gain: 1.0,
            },
            first: Waveform::Saw,
            second: Waveform::Square,
            level: 0.7,
            ratio: 1.005,
            width: 0.3,
            sub: 0.4,
            noise: 0.1,
            shape,
            drive: 2.0,
            cutoff_hz: 300.0,
            resonance: 0.7,
            track: 0.5,
            amount: 3.0,
            sweep: held,
            rate: RATE,
        }
    }

    const SHAPES: [Shape; 4] = [
        Shape::Lowpass,
        Shape::Bandpass,
        Shape::Highpass,
        Shape::Ladder,
    ];

    fn voice(index: usize) -> Analog {
        let hz = 55.0 * (index as f64 / 5.0).exp2();
        Analog::at(&patch(SHAPES[index % 4]), (hz / RATE, index as u64), 0.8, 0)
    }

    /// 発音と、消し方、離すフレーム。
    fn cast(count: usize) -> Vec<(Analog, Option<Fade>, usize)> {
        let own = |index: usize| {
            let fade = (index % 3 == 1).then(|| Fade::over(100 + 70 * index as u32));
            (voice(index), fade, 97 * index)
        };
        (0..count).map(own).collect()
    }

    /// `cuts` で切りながら、2,000 フレーム。
    fn play(own: &mut [(Analog, Option<Fade>, usize)], cuts: &[usize]) -> Vec<f64> {
        let mut out = vec![0.0; 2_000];
        let mut at = 0;
        let releases: Vec<usize> = own.iter().map(|own| own.2).collect();
        let mut cuts = cuts.iter().copied().cycle();
        while at < out.len() {
            for (voice, _, _) in own.iter_mut().filter(|own| own.2 == at) {
                voice.release();
            }
            let next = releases.iter().copied().filter(|own| *own > at).min();
            let end = (at + cuts.next().expect("a cut")).min(out.len());
            let end = next.map_or(end, |own| own.min(end));
            choir(
                own.iter_mut().map(|own| (&mut own.0, own.1.as_mut())),
                &mut out[at..end],
            );
            at = end;
        }
        out
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(100))]

        /// 組の中で離されたり、横取りされて消えたりしても、合わせた音は、1 つずつ鳴らして足したものと 1 ビットも変わらない。
        /// ブロックの切り方でも変わらない。
        #[test]
        fn a_choir_is_the_sum_of_its_voices(
            count in 1..24_usize,
            cuts in prop::collection::vec(1..300_usize, 1..6),
        ) {
            // 足す順を同じにするため、1 つずつの音を、同じ種類の続きごとではなく、渡した順に足す。
            let together = play(&mut cast(count), &cuts);
            let mut sum = vec![0.0; together.len()];
            for own in cast(count) {
                let alone = play(&mut [own], &[together.len()]);
                for (sum, own) in sum.iter_mut().zip(alone) {
                    *sum += own;
                }
            }
            prop_assert!(together == sum);
        }
    }

    /// 途中から鳴らすと、フィルターが落ち着いたあとは、頭から鳴らしたものと同じ音。発振しているラダーだけは、揺れの位置が合わない。
    #[test]
    fn a_note_picked_up_in_the_middle_settles_into_the_same_sound() {
        for shape in SHAPES {
            for age in [1_u64, 15, 16, 17, 1_000, 7_001] {
                let own = patch(shape);
                let mut whole = vec![0.0; age as usize + 9_600];
                let mut first = Analog::at(&own, (110.0 / RATE, 7), 1.0, 0);
                choir(std::iter::once((&mut first, None)), &mut whole);
                let mut later = vec![0.0; 9_600];
                let mut second = Analog::at(&own, (110.0 / RATE, 7), 1.0, age);
                choir(std::iter::once((&mut second, None)), &mut later);
                let apart = later
                    .iter()
                    .zip(&whole[age as usize..])
                    .map(|(a, b)| (a - b).abs());
                let settled = apart
                    .enumerate()
                    .filter(|(_, own)| *own > 1e-4)
                    .map(|(at, _)| at);
                let settled = settled.max().unwrap_or(0) as f64 / 48.0;
                println!("{shape:?} from frame {age}: within -80 dB after {settled:.1} ms");
                assert!(settled < 60.0, "{shape:?} {age}: {settled}");
            }
        }
    }

    /// 手間を測る (合否はない)。機械の混み具合で変わるので、同じ回の FM との比で見る。
    #[test]
    #[ignore = "測定用。数字を出すだけで、合否はない"]
    #[expect(clippy::disallowed_methods, reason = "経過時間を測るのが仕事")]
    fn cost() {
        const VOICES: u32 = 32;
        fn lap(best: &mut f64, mut block: impl FnMut(&mut [f64])) {
            let start = std::time::Instant::now();
            for _ in 0..100 {
                let mut out = [0.0; 128];
                block(&mut out);
                std::hint::black_box(&out);
            }
            *best = best.min(start.elapsed().as_nanos() as f64 / 12_800.0);
        }
        let pitch = |own: u32| 0.002 + 0.0004 * f64::from(own);
        let full = Patch {
            second: Waveform::Saw,
            ..patch(Shape::Lowpass)
        };
        let two = Patch {
            sub: 0.0,
            noise: 0.0,
            ..full
        };
        let ladder = Patch {
            shape: Shape::Ladder,
            ..full
        };
        let fm = super::super::fm::Patch {
            loudness: full.loudness,
            ratio: 2.0,
            index: 4.0,
            sweep: full.sweep,
            shape: aoto_core::FmShape::Smooth,
        };
        let mut fms: Vec<Fm> = (0..VOICES)
            .map(|own| Fm::at(&fm, pitch(own), 0.8, 0))
            .collect();
        let mut own = [two, full, ladder].map(|patch| -> Vec<Analog> {
            (0..VOICES)
                .map(|own| Analog::at(&patch, (pitch(own), 1), 0.8, 0))
                .collect()
        });
        let (mut reference, mut best) = (f64::MAX, [f64::MAX; 3]);
        // 代わる代わる測る: 途中で機械が混んでも、比は偏らない。
        for _ in 0..60 {
            lap(&mut reference, |out| {
                for voice in &mut fms {
                    voice.render(None, None, out);
                }
            });
            for (voices, best) in own.iter_mut().zip(&mut best) {
                lap(best, |out| {
                    choir(voices.iter_mut().map(|own| (own, None)), out);
                });
            }
        }
        println!("FM: {reference:.0} ns per frame");
        for (name, best) in ["2 saws, 12 dB", "everything, 12 dB", "everything, ladder"]
            .iter()
            .zip(best)
        {
            println!(
                "{name}: {best:.0} ns per frame, {:.2} x FM",
                best / reference
            );
        }
    }
}
