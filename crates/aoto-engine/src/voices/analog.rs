//! 減算方式の発音: オシレーター 2 つ・サブ・雑音 → フィルター → 音量。
//!
//! フィルターは、同じトラックの発音を横に並べて通す ([`choir`])。だから発音は、自分では音を足さず、フィルターに入る音
//! ([`Analog::feed`]) と、出てきた音にかける音量を渡す。
//!
//! オシレーターと包絡の状態は、途中から鳴らすときも式で求まる。フィルターは前の音を覚えているので、式では求まらない: 途中から鳴らすと、
//! 何も入っていない状態から始まる (チェーンのフィルターと同じ)。

use std::f64::consts::PI;

use aoto_core::{AnalogFilter, AnalogWave, DeviceSettings, SampleRate};

use super::amp::{Amp, Loudness, BATCH};
use super::envelope::{Contour, Envelope};
use super::moving::{detune, Own, Shaping};
use super::sampler::{frames, gain_of};
use super::source::Fade;
use super::sway::Sweep;
use crate::synth::group::{Feed, Group, Memory, Shape, MAX_FILTER_HZ, MIN_FILTER_HZ, SPAN};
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
    /// まだ 1 フレームも書いていなければ、発音からのフレーム数。フィルターの係数は、はじめに聞くカットオフから求める。
    entering: Option<u64>,
}

/// フィルターに入る音と、フレームごとの係数とレゾナンス。
type Rows = [[f64; SPAN]; 3];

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
        Self {
            patch: *patch,
            first: turned(1.0),
            second: turned(patch.ratio),
            sub: turned(0.5),
            noise: WhiteNoise::at(seed, age),
            increment,
            amp: Amp::at(patch.loudness, velocity, age),
            sweep: Envelope::at(&patch.sweep, age),
            warp: 0.0,
            slope: 0.0,
            left: 0,
            memory: Memory::default(),
            entering: Some(age),
        }
    }

    /// カットオフの折れ線の、発音から `age` フレームめのところに着く。最初の間隔だけは、平ら。
    fn enter(&mut self, age: u64) {
        let patch = &self.patch;
        let node = |age: u64| {
            let swept = Envelope::at(&patch.sweep, age).tick(&patch.sweep);
            patch.warp(self.increment, swept)
        };
        let since = u8::try_from(age % u64::from(STEP)).unwrap_or_default();
        let from = age - u64::from(since);
        let to = node(from);
        let before = from.checked_sub(STEP.into()).map_or(to, node);
        self.slope = (to - before) / f64::from(STEP);
        self.warp = before + self.slope * f64::from(since);
        self.left = if since == 0 { 0 } else { STEP - since };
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

    /// 自分の揺れのある発音の [`feed`](Self::feed)。揺れないノートの道には混ぜない。
    #[inline(never)]
    fn swaying(&mut self, moves: Shaping<'_>, sweep: &mut Sweep<'_>, count: usize) -> Rows {
        let mut own = Own::default();
        self.feed(Some(moves.swung(&sweep.next(count), &mut own)), count)
    }

    /// 次の `count` フレームの、フィルターに入るもの。`moves` があれば、そのフレームごとの値を聞く。
    fn feed(&mut self, moves: Option<Shaping<'_>>, count: usize) -> Rows {
        let mut widths = [self.patch.width; SPAN];
        let mut cutoffs = [self.patch.cutoff_hz; SPAN];
        let mut resonances = [self.patch.resonance; SPAN];
        if let Some(moves) = moves {
            let patch = &mut self.patch;
            for (row, (heard, last)) in [&mut widths, &mut cutoffs, &mut resonances]
                .into_iter()
                .zip([
                    (moves.width, &mut patch.width),
                    (moves.cutoff, &mut patch.cutoff_hz),
                    (moves.resonance, &mut patch.resonance),
                ])
            {
                for (own, heard) in row.iter_mut().zip(heard).take(count) {
                    (*own, *last) = (*heard, *heard);
                }
            }
        }
        let mut waves = [0.0; SPAN];
        self.sound(&widths, waves.get_mut(..count).unwrap_or_default());
        let mut warps = [0.0; SPAN];
        for (warp, cutoff) in warps.iter_mut().zip(cutoffs).take(count) {
            self.patch.cutoff_hz = cutoff;
            if let Some(age) = self.entering.take() {
                self.enter(age);
            }
            let swept = self.sweep.tick(&self.patch.sweep);
            if self.left == 0 {
                let to = self.patch.warp(self.increment, swept);
                self.slope = (to - self.warp) / f64::from(STEP);
                self.left = STEP;
            }
            self.left -= 1;
            *warp = self.warp;
            self.warp += self.slope;
        }
        [waves, warps, resonances]
    }

    /// オシレーターと雑音を、`out` に足す。
    fn sound(&mut self, widths: &[f64; SPAN], out: &mut [f64]) {
        let patch = &self.patch;
        let increment = self.increment;
        add(&mut self.first, (patch.first, increment, widths), 1.0, out);
        // 大きさが 0 のものは、手間もかけない。
        if patch.level > 0.0 {
            let second = (patch.second, increment * patch.ratio, widths);
            add(&mut self.second, second, patch.level, out);
        }
        if patch.sub > 0.0 {
            let sub = (Waveform::Square, increment * 0.5, &[0.5; SPAN]);
            add(&mut self.sub, sub, patch.sub, out);
        }
        if patch.noise > 0.0 {
            for wave in out {
                *wave += patch.noise * self.noise.tick();
            }
        }
    }
}

/// `shape` の波を `level` 倍して足す。波の種類は、フレームごとではなく、ここで 1 度だけ選ぶ。
fn add(
    own: &mut Oscillator,
    (shape, increment, widths): (Waveform, f64, &[f64; SPAN]),
    level: f64,
    out: &mut [f64],
) {
    let rows = out.iter_mut().zip(widths);
    match shape {
        Waveform::Sine => each(own, rows, level, |own, width| {
            own.tick(Waveform::Sine, increment, width)
        }),
        Waveform::Saw => each(own, rows, level, |own, width| {
            own.tick(Waveform::Saw, increment, width)
        }),
        Waveform::Square => each(own, rows, level, |own, width| {
            own.tick(Waveform::Square, increment, width)
        }),
        Waveform::Triangle => each(own, rows, level, |own, width| {
            own.tick(Waveform::Triangle, increment, width)
        }),
    }
}

#[inline]
fn each<'a>(
    own: &mut Oscillator,
    rows: impl Iterator<Item = (&'a mut f64, &'a f64)>,
    level: f64,
    tick: impl Fn(&mut Oscillator, f64) -> f64,
) {
    let mut turning = *own;
    for (wave, width) in rows {
        *wave += level * tick(&mut turning, *width);
    }
    *own = turning;
}

const fn waveform(wave: AnalogWave) -> Waveform {
    match wave {
        AnalogWave::Sawtooth => Waveform::Saw,
        AnalogWave::Pulse => Waveform::Square,
        AnalogWave::Triangle => Waveform::Triangle,
        AnalogWave::SineWave => Waveform::Sine,
    }
}

impl Patch {
    /// 音源の設定から、`rate` のエンジンのための 1 組を作る。
    pub(super) fn of(settings: &DeviceSettings, rate: SampleRate) -> Option<Self> {
        let DeviceSettings::Instrument {
            sampler, analog, ..
        } = settings
        else {
            return None;
        };
        Some(Self {
            loudness: Loudness::of(sampler, rate),
            first: waveform(analog.an_wave1),
            second: waveform(analog.an_wave2),
            level: analog.an_level2.into(),
            ratio: detune(f64::from(analog.an_semi2) * 100.0 + f64::from(analog.an_fine2)),
            width: analog.an_width.into(),
            sub: analog.an_sub.into(),
            noise: analog.an_noise.into(),
            shape: match analog.an_filter {
                AnalogFilter::Lp12 => Shape::Lowpass,
                AnalogFilter::Bp12 => Shape::Bandpass,
                AnalogFilter::Hp12 => Shape::Highpass,
                AnalogFilter::Ladder => Shape::Ladder,
            },
            drive: gain_of(analog.an_drive_db),
            cutoff_hz: analog.an_cutoff_hz.into(),
            resonance: analog.an_resonance.into(),
            track: analog.an_track.into(),
            amount: f64::from(analog.an_amount) / 12.0,
            sweep: Contour {
                attack: frames(analog.an_attack_ms, rate),
                decay: frames(analog.an_decay_ms, rate),
                sustain: analog.an_sustain.into(),
            },
            rate: rate.hz().into(),
        })
    }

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
    voices: impl Iterator<Item = Part<'a>>,
    moves: Option<Shaping<'_>>,
    out: &mut [f64],
) -> usize {
    let mut lived = 0;
    let mut voices = voices.peekable();
    while let Some((lead, ..)) = voices.peek() {
        let mut group = Group::of(lead.patch.shape);
        let mut row = [const { None }; crate::synth::group::WIDTH];
        for place in &mut row {
            *place = voices.next_if(|(own, ..)| group.admits(own.patch.shape));
        }
        lived = lived.max(sing(&mut group, &mut row, moves, out));
    }
    lived
}

/// 並べる発音 1 つと、消し方と、自分の揺れ。
pub(super) type Part<'a> = (&'a mut Analog, Option<&'a mut Fade>, Option<Sweep<'a>>);

type Singer<'a> = Option<Part<'a>>;

/// 1 組ぶん。
fn sing(
    group: &mut Group,
    row: &mut [Singer<'_>],
    moves: Option<Shaping<'_>>,
    out: &mut [f64],
) -> usize {
    let mut lived = 0;
    for (index, chunk) in out.chunks_mut(BATCH).enumerate() {
        group.empty();
        let mut parts = [([0.0; BATCH], 0); crate::synth::group::WIDTH];
        let mut longest = 0;
        for ((voice, fade, sweep), part) in row.iter_mut().flatten().zip(&mut parts) {
            // もう終わっていれば 0 フレーム。列は空けずに、並びを保つ。
            *part = voice.amp.levels(fade.as_deref_mut(), chunk.len());
            let from = index * BATCH;
            let moves = moves.map(|own| own.part(from..from + part.1));
            let rows = match moves.zip(sweep.as_mut()) {
                Some((moves, sweep)) => voice.swaying(moves, sweep, part.1),
                None => voice.feed(moves, part.1),
            };
            let [waves, warps, resonances] = rows;
            let feeds = waves.into_iter().zip(warps).zip(resonances);
            let feeds = feeds.map(|((wave, warp), resonance)| Feed {
                wave,
                warp,
                resonance,
            });
            let filter = (voice.patch.shape, voice.patch.drive);
            group.push(filter, &voice.memory, feeds.take(part.1));
            longest = longest.max(part.1);
        }
        if longest == 0 {
            break;
        }
        group.run(longest);
        for (lane, ((voice, ..), (levels, count))) in
            row.iter_mut().flatten().zip(parts).enumerate()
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
        let own = |(index, length): (usize, u32)| {
            let fade = (index % 3 == 1).then(|| Fade::over(100 + 70 * length));
            (voice(index), fade, 97 * index)
        };
        (0..count).zip(0..).map(own).collect()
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
                own.iter_mut().map(|own| (&mut own.0, own.1.as_mut(), None)),
                None,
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
            for age in [1_usize, 15, 16, 17, 1_000, 7_001] {
                let own = patch(shape);
                let mut whole = vec![0.0; age + 9_600];
                let mut first = Analog::at(&own, (110.0 / RATE, 7), 1.0, 0);
                choir(std::iter::once((&mut first, None, None)), None, &mut whole);
                let mut later = vec![0.0; 9_600];
                let mut second = Analog::at(&own, (110.0 / RATE, 7), 1.0, age as u64);
                choir(std::iter::once((&mut second, None, None)), None, &mut later);
                let apart = later.iter().zip(&whole[age..]).map(|(a, b)| (a - b).abs());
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

    /// 途中から鳴らしても、カットオフの折れ線の角は、ノートの頭から数えたところにある。
    #[test]
    fn the_cutoff_bends_at_the_same_frames_wherever_the_note_is_picked_up() {
        let own = patch(Shape::Lowpass);
        let warps = |age: u64| {
            let mut voice = Analog::at(&own, (110.0 / RATE, 7), 1.0, age);
            let mut heard = Vec::new();
            while heard.len() < 6_400 {
                let [_, warps, _] = voice.feed(None, SPAN);
                heard.extend(warps);
            }
            heard
        };
        let whole = warps(0);
        for age in [1_usize, 15, 16, 17, 1_000, 4_790] {
            let later = warps(age as u64);
            for (at, (own, told)) in later.iter().zip(&whole[age..]).enumerate() {
                assert!(
                    (own - told).abs() < 1e-9,
                    "from {age}, frame {at}: {own} {told}"
                );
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
                    voice.render(None, (None, None), out);
                }
            });
            for (voices, best) in own.iter_mut().zip(&mut best) {
                lap(best, |out| {
                    choir(voices.iter_mut().map(|own| (own, None, None)), None, out);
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
