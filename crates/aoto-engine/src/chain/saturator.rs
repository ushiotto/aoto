//! サチュレーター: 4 倍のレートで歪ませて、元の音と混ぜる。
//!
//! ```text
//! 入力 ─┬─▶ 2 倍 ─▶ 2 倍 ─▶ ドライブ → 歪みの形 ─▶ 半分 ─▶ 半分 ─▶ 出力の音量 ─┬─▶ 混ぜる
//!       └─▶ 同じだけ遅らせる ([`LATENCY`] フレーム) ─────────────────────────────┘
//! ```
//!
//! # Drive との違い
//!
//! Drive (`DeviceKind::Drive`) は、サンプルごとにそのまま折り返す・切る。遅れはなく、折り返し雑音 (エイリアス) も
//! そのまま音になる。前からあるプロジェクトの音なので、変えない。サチュレーターは、歪みで生まれる高い倍音を 4 倍のレートで
//! 受け止めてから落とすので、高い音でも倍音の列が濁らない。その代わりに、遅れと計算がある。
//!
//! 受け止めきれないものもある: サインの形は、ドライブを強くするほど倍音の幅が広がる (4990 Hz に +36 dB で 250 kHz を超える)。
//! そこでは 1 倍のときとほとんど変わらず、音程のない雑音になる。実測は
//! `oversampling_keeps_aliases_well_below_the_naive_shaper` の表。
//!
//! # 大きさを止めない
//!
//! 歪みの形そのもの (`tanh` など) は ±1 で頭打ちになるが、それはこのデバイスの音で、出口では何も止めない:
//! 出力の音量を上げれば 0 dB を超え、元の音を混ぜれば、その大きさのまま足される。
//!
//! # 遅れ
//!
//! レートを上げ下げするフィルターは直線位相で、往復の遅れはちょうど整数 ([`LATENCY`])。元の音も同じだけ遅らせるので、
//! 混ぜても打ち消し合わない。バイパス中も、割合が 0 のときも、同じだけ遅れる (入れ・切りで、音の時間がずれない)。
//!
//! # 切っているあいだと、戻すとき
//!
//! バイパス中と、割合が 0 のあいだは、歪ませない (計算しない)。戻すフレームで、フィルターの履歴を、直前の [`MEMORY`] フレームの
//! 入力から作り直す ([`Saturator::wake`])。履歴はその長さより前の音に依らないので、歪ませ続けていたのと 1 ビットも違わない
//! (`a_saturator_that_wakes_up_sounds_as_if_it_had_never_slept`)。代わりに、戻したブロックだけ、[`MEMORY`] フレームぶんの計算が増える。
//!
//! # 形を替えるとき
//!
//! 前の形と新しい形を、4 倍のレートのまま、同じドライブの音にかけて混ぜる。割合は、値の表が決める時間をかけて動く。
//! フィルターは 1 組のまま。つないでいる途中でまた替えたら、そのときの混ざり方から、新しい形へ向かう。

use aoto_core::{DeviceSettings, ParamId, SampleRate, SatShape};

use super::effect::{no_ceiling, no_history, no_key, no_reduction, no_sweep, Effect, Values};
use super::{Acts, Around, DevicePlan, Frame, Smoothed, Tanks};

/// 1 段めのハーフバンドフィルター (1 倍と 2 倍のあいだ) の、0 でないタップの数 (真ん中を除く)。
/// 48 kHz で 20 kHz まで通し、28 kHz から上を落とす。
const STEEP: usize = 32;
/// 2 段め (2 倍と 4 倍のあいだ)。落とす帯域が遠いので、短くてよい。
const GENTLE: usize = 12;
/// カイザー窓の形。阻止域でおよそ -80 dB。
const KAISER_BETA: f64 = 8.0;

/// 出力が入力より遅れるフレーム数。1 段めの往復が `STEEP` フレーム、2 段めの往復が、2 倍のレートで `GENTLE` フレーム。
pub(super) const LATENCY_FRAMES: u32 = 38;
const LATENCY: usize = LATENCY_FRAMES as usize;
const _: () = assert!(LATENCY == STEEP + GENTLE / 2);

/// 入力が 0 になってから、持っているものがすべて 0 になるまでのフレーム数 (多めに数える)。
/// 上げる履歴、2 段めの上げ・下げの履歴、下げる履歴を、順に抜けていく。
const MEMORY: usize = 2 * (STEEP + 1) + 2 * (GENTLE / 2 + 1);

/// ハーフバンドフィルターのタップの絶対値の和の上界: フィルター 1 つを通った音は、入った音のこの倍を超えない
/// (`no_filter_gains_more_than_its_bound` が確かめる)。
const TAPS_GAIN: f64 = 2.5;

/// 第 1 種の変形ベッセル関数 I0 (カイザー窓に使う)。
fn bessel_i0(x: f64) -> f64 {
    let quarter = x * x / 4.0;
    let (sum, _) = (1..40).fold((1.0, 1.0), |(sum, term), k| {
        let term = term * quarter / f64::from(k * k);
        (sum + term, term)
    });
    sum
}

/// ハーフバンドフィルター (カイザー窓をかけた sinc) の、0 でないタップ (真ん中を除く)。合計は 1。
fn halfband<const N: usize>() -> [f64; N] {
    let mut taps = [0.0; N];
    let edge = (N - 1) as f64;
    for (index, tap) in taps.iter_mut().enumerate() {
        // 真ん中から数えた位置 (奇数)。
        let n = 2.0 * index as f64 - edge;
        let angle = std::f64::consts::FRAC_PI_2 * n;
        let window = bessel_i0(KAISER_BETA * (1.0 - (n / edge).powi(2)).max(0.0).sqrt());
        *tap = angle.sin() / angle * window;
    }
    let sum: f64 = taps.iter().sum();
    taps.map(|tap| tap / sum)
}

/// フィルターのタップ。エンジンが 1 つ持ち、すべてのサチュレーターが使う。
#[derive(Debug)]
pub(crate) struct Tables {
    steep: [f64; STEEP],
    gentle: [f64; GENTLE],
}

impl Tables {
    pub(crate) fn new() -> Self {
        Self {
            steep: halfband(),
            gentle: halfband(),
        }
    }
}

/// 最後の `N` フレームの履歴。同じものを 2 つ並べて書くので、いつでも、新しい順にひと続きで読める。
#[derive(Debug, Clone)]
struct History<const N: usize> {
    twice: [[Frame; N]; 2],
    newest: usize,
}

impl<const N: usize> History<N> {
    const SILENT: Self = Self {
        twice: [[[0.0; 2]; N]; 2],
        newest: 0,
    };

    #[inline]
    fn push(&mut self, frame: Frame) {
        self.newest = self.newest.checked_sub(1).unwrap_or(N - 1);
        for copy in &mut self.twice {
            if let Some(place) = copy.get_mut(self.newest) {
                *place = frame;
            }
        }
    }

    /// 新しい順に `N` フレーム。
    #[inline]
    fn window(&self) -> &[Frame] {
        let all = self.twice.as_flattened();
        all.get(self.newest..self.newest + N).unwrap_or_default()
    }

    /// `age` フレーム前に入れたもの。
    #[inline]
    fn delayed(&self, age: usize) -> Frame {
        self.window().get(age).copied().unwrap_or_default()
    }

    /// 履歴の中の、いちばん大きな音。
    fn peak(&self) -> f64 {
        self.window().iter().map(super::peak).fold(0.0, f64::max)
    }

    /// 履歴とタップの積の和。4 つに分けて足す (左右と合わせて、8 本を並べて計算できる)。
    #[inline]
    fn convolve(&self, taps: &[f64; N]) -> Frame {
        let mut sums = [[0.0f64; 2]; 4];
        let (frames, _) = self.window().as_chunks::<4>();
        let (taps, _) = taps.as_chunks::<4>();
        for (frames, taps) in frames.iter().zip(taps) {
            for ((sum, frame), tap) in sums.iter_mut().zip(frames).zip(taps) {
                sum[0] += frame[0] * tap;
                sum[1] += frame[1] * tap;
            }
        }
        let [a, b, c, d] = sums;
        [(a[0] + b[0]) + (c[0] + d[0]), (a[1] + b[1]) + (c[1] + d[1])]
    }
}

// 4 つずつ足すので、余りのタップがあると、数えられない。
const _: () = assert!(STEEP.is_multiple_of(4) && GENTLE.is_multiple_of(4));

/// レートを 2 倍にして、戻すフィルターの履歴 (タップ `N` 本)。往復の遅れは、低いほうのレートで `N` フレーム。
#[derive(Debug, Clone)]
struct Halfband<const N: usize> {
    up: History<N>,
    /// 高いほうのレートの、偶数番めと奇数番め。
    even: History<N>,
    odd: History<N>,
}

impl<const N: usize> Halfband<N> {
    const SILENT: Self = Self {
        up: History::SILENT,
        even: History::SILENT,
        odd: History::SILENT,
    };

    #[inline]
    fn up(&mut self, taps: &[f64; N], frame: Frame) -> [Frame; 2] {
        self.up.push(frame);
        [self.up.delayed(N / 2), self.up.convolve(taps)]
    }

    #[inline]
    fn down(&mut self, taps: &[f64; N], [even, odd]: [Frame; 2]) -> Frame {
        self.even.push(even);
        let (center, sides) = (self.even.delayed(N / 2), self.odd.convolve(taps));
        self.odd.push(odd);
        [
            f64::midpoint(center[0], sides[0]),
            f64::midpoint(center[1], sides[1]),
        ]
    }
}

/// 歪みの形。どれも `f(0) = 0` で、0 での傾きは 1。
#[inline]
fn bend(shape: SatShape, x: f64) -> f64 {
    match shape {
        SatShape::Tanh => x.tanh(),
        SatShape::Hard => x.clamp(-1.0, 1.0),
        SatShape::Sine => x.sin(),
        SatShape::Diode if x > 0.0 => x.tanh(),
        SatShape::Diode => 0.5 * (2.0 * x).tanh(),
    }
}

/// サチュレーター 1 つぶんの状態と計算。
#[derive(Debug, Clone)]
pub(super) struct Saturator {
    steep: Halfband<STEEP>,
    gentle: Halfband<GENTLE>,
    /// 元の音の履歴。遅らせた元の音と、戻すときに歪ませ直す音 ([`Saturator::wake`]) を読む。
    dry: History<MEMORY>,
    /// 歪ませるほうの履歴が、`dry` の続きになっているか。
    wet: bool,
    /// 0 の入力が続いているフレーム数 ([`MEMORY`] で止まる。そのときは、どの履歴も 0)。
    quiet: usize,
    /// 目標の形。
    shape: SatShape,
    /// 形ごとの、混ぜる割合 ([`SatShape::ALL`] の順)。つないでいる途中でなければ、1 つだけが 1。
    shapes: [Smoothed; SatShape::ALL.len()],
    drive: f64,
    output: f64,
    mix: f64,
}

impl Saturator {
    pub(super) const fn new() -> Self {
        Self {
            steep: Halfband::SILENT,
            gentle: Halfband::SILENT,
            dry: History::SILENT,
            wet: false,
            quiet: MEMORY,
            shape: SatShape::Tanh,
            shapes: [Smoothed::IDLE; SatShape::ALL.len()],
            drive: 1.0,
            output: 1.0,
            mix: 0.0,
        }
    }

    /// 前の形から `shape` へ、`blend` フレームかけて向かう。歪ませた音が出ていなければ、いますぐ `shape` にする。
    pub(super) fn bend_as(&mut self, shape: SatShape, blend: u32) {
        let frames = if self.wet && !self.is_at_rest() {
            blend
        } else {
            0
        };
        self.shape = shape;
        for (own, share) in SatShape::ALL.into_iter().zip(&mut self.shapes) {
            let target = if own == shape { 1.0 } else { 0.0 };
            if frames == 0 {
                share.snap(target);
            } else {
                share.aim(target, frames);
            }
        }
    }

    /// `drive_db`・`output_db`・`mix` は、いまの値。
    pub(super) fn turn(&mut self, drive_db: f64, output_db: f64, mix: f64) {
        self.drive = super::db_to_gain(drive_db);
        self.output = super::db_to_gain(output_db);
        self.mix = mix;
    }

    fn blending(&self) -> bool {
        self.shapes.iter().any(Smoothed::ramping)
    }

    /// 形をつないでいる途中を終わらせる (歪ませた音が出ていない)。
    pub(super) fn settle(&mut self) {
        if self.blending() {
            for share in &mut self.shapes {
                share.arrive();
            }
        }
    }

    /// 歪ませるほうの履歴を、直前の [`MEMORY`] フレームの入力から作り直す。前の中身は残らない。
    fn wake(&mut self, tables: &Tables) {
        for age in (0..MEMORY).rev() {
            let input = self.dry.delayed(age);
            self.bent(tables, input);
        }
        self.wet = true;
    }

    /// つないでいる途中の形で歪ませる。
    fn blended(&self, x: f64) -> f64 {
        let shares = SatShape::ALL.into_iter().zip(&self.shapes);
        shares
            .map(|(shape, share)| share.current() * bend(shape, x))
            .sum()
    }

    #[inline]
    fn bent(&mut self, tables: &Tables, input: Frame) -> Frame {
        let blending = self.blending();
        let doubled = self.steep.up(&tables.steep, input);
        let shaped = doubled.map(|frame| {
            let fast = self.gentle.up(&tables.gentle, frame);
            let bent = fast.map(|frame| {
                frame.map(|x| {
                    if blending {
                        self.blended(x * self.drive)
                    } else {
                        bend(self.shape, x * self.drive)
                    }
                })
            });
            self.gentle.down(&tables.gentle, bent)
        });
        self.steep.down(&tables.steep, shaped)
    }

    /// `buf` を通す。`gate` は、デバイスが効いている割合 (バイパス中は 0。途中の値で、つなぐ)。
    pub(super) fn run(&mut self, tables: &Tables, gate: f64, buf: &mut [Frame]) {
        let mix = self.mix * gate;
        for frame in buf {
            if frame.iter().all(|x| *x == 0.0) {
                if self.is_at_rest() {
                    self.settle();
                    *frame = [0.0; 2];
                    continue;
                }
                self.quiet += 1;
            } else {
                self.quiet = 0;
            }
            let input = *frame;
            if mix > 0.0 && !self.wet {
                self.wake(tables);
            }
            self.dry.push(input);
            let dry = self.dry.delayed(LATENCY);
            // `+ 0.0` は、-0.0 を 0.0 にする (うしろのデバイスは、ちょうど +0.0 を無音とみなす)。
            *frame = if mix > 0.0 {
                self.shapes.iter_mut().for_each(Smoothed::advance);
                let wet = self.bent(tables, input).map(|x| x * self.output);
                if mix < 1.0 {
                    let blend = |dry: f64, wet: f64| dry * (1.0 - mix) + wet * mix + 0.0;
                    [blend(dry[0], wet[0]), blend(dry[1], wet[1])]
                } else {
                    wet.map(|x| x + 0.0)
                }
            } else {
                // 履歴はここで途切れる。次に歪ませ始めるときに、作り直す。
                self.wet = false;
                self.settle();
                dry.map(|x| x + 0.0)
            };
        }
    }
}

impl Effect for Saturator {
    const BLENDS_ITSELF: bool = true;

    fn fresh(_tanks: &mut Tanks, _plan: &DevicePlan, _rate: SampleRate) -> Self {
        Self::new()
    }

    fn copy_from(&mut self, old: &Self) {
        self.clone_from(old);
    }

    /// 歪ませるほうの履歴は、戻すときに、遅らせている音から作り直す。
    fn shut(&mut self) {}

    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, rate: SampleRate) {
        let DeviceSettings::Saturator { sat_shape, .. } = plan.settings else {
            return;
        };
        let blend = ParamId::SatShape.descriptor().smoothing;
        self.bend_as(sat_shape, blend.frames(rate));
        self.turn(
            values.get(ParamId::SatDriveDb),
            values.get(ParamId::SatOutputDb),
            values.get(ParamId::SatMix),
        );
    }

    fn shape(&mut self, around: Around<'_>, _plan: &DevicePlan, gate: f64, buf: &mut [Frame]) {
        self.run(around.tables, gate, buf);
    }

    fn gliding(&self) -> bool {
        false
    }

    fn restart_clock(&mut self) {}

    fn rest(&mut self, _frames: usize, shut: bool) {
        if !shut {
            self.settle();
        }
    }

    /// 履歴を消す (設定は残る)。確保も解放もしない。
    fn clear(&mut self) {
        self.steep = Halfband::SILENT;
        self.gentle = Halfband::SILENT;
        self.wet = false;
        self.dry = History::SILENT;
        self.quiet = MEMORY;
    }

    fn is_at_rest(&self) -> bool {
        self.quiet >= MEMORY
    }

    /// これから先に出うる、いちばん大きな音。音の通る順に、履歴とその段の倍率をたどる。
    /// `shut` は、バイパスしきっているか (遅らせた元の音だけが出る)。
    fn reach(&self, shut: bool, input: f64) -> f64 {
        let dry = self.dry.peak().max(input);
        if shut || self.mix <= 0.0 {
            return dry;
        }
        let up = |history: f64, input: f64| history.max(input) * TAPS_GAIN;
        let down = |even: f64, odd: f64, input: f64| {
            even.max(odd).max(input) * f64::midpoint(1.0, TAPS_GAIN)
        };
        let doubled = up(self.steep.up.peak(), dry);
        let fast = up(self.gentle.up.peak(), doubled);
        // どの形も、入った大きさを超えず、1 も超えない。
        let bent = (fast * self.drive).min(1.0);
        let halved = down(self.gentle.even.peak(), self.gentle.odd.peak(), bent);
        let wet = down(self.steep.even.peak(), self.steep.odd.peak(), halved) * self.output;
        dry * (1.0 - self.mix) + wet * self.mix
    }

    /// 入力の小さな違いが、出力で大きくなる割合の上界。どの形も、傾きは 1 を超えない。
    fn gain(&self, shut: bool) -> f64 {
        if shut || self.mix <= 0.0 {
            return 1.0;
        }
        let filters = (TAPS_GAIN * f64::midpoint(1.0, TAPS_GAIN)).powi(2);
        (1.0 - self.mix) + filters * self.drive * self.output * self.mix
    }

    fn latency(_settings: &DeviceSettings, _rate: SampleRate) -> u32 {
        LATENCY_FRAMES
    }

    fn acts(param: ParamId) -> Option<Acts> {
        match param {
            ParamId::SatDriveDb | ParamId::SatShape => Some(Acts::Between),
            ParamId::SatOutputDb | ParamId::SatMix => Some(Acts::Outside),
            _ => None,
        }
    }

    no_history!();
    no_reduction!();
    no_ceiling!();
    no_key!();
    no_sweep!();
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    fn device(shape: SatShape, drive_db: f64, output_db: f64, mix: f64) -> Saturator {
        let mut saturator = Saturator::new();
        saturator.bend_as(shape, 0);
        saturator.turn(drive_db, output_db, mix);
        saturator
    }

    fn sine(hz: f64, level: f64, frames: usize) -> Vec<Frame> {
        (0..frames)
            .map(|n| [level * (TAU * hz * n as f64 / 48_000.0).sin(); 2])
            .collect()
    }

    fn run(saturator: &mut Saturator, mut buf: Vec<Frame>) -> Vec<Frame> {
        saturator.run(&Tables::new(), 1.0, &mut buf);
        buf
    }

    #[test]
    fn no_filter_gains_more_than_its_bound() {
        let tables = Tables::new();
        for taps in [&tables.steep[..], &tables.gentle[..]] {
            let gain: f64 = taps.iter().map(|tap| tap.abs()).sum();
            assert!((1.0..TAPS_GAIN).contains(&gain), "{gain}");
        }
    }

    /// 遅れは、ちょうど [`LATENCY`] フレーム。元の音と混ぜても、打ち消し合わない。
    #[test]
    fn the_wet_and_the_dry_sound_are_late_by_exactly_the_reported_latency() {
        assert_eq!(LATENCY, 38);
        let input = sine(3_000.0, 1e-3, 4_000);
        // 小さい音では、どの形もほぼ直線: 歪ませた音は、遅らせた元の音そのもの。
        for shape in SatShape::ALL {
            for mix in [0.0, 0.5, 1.0] {
                let heard = run(&mut device(shape, 0.0, 0.0, mix), input.clone());
                for (now, before) in heard[LATENCY + 200..].iter().zip(&input[200..]) {
                    assert!(
                        (now[0] - before[0]).abs() < 1e-6,
                        "{shape:?} {mix}: {now:?} / {before:?}"
                    );
                }
            }
        }
        // 割合 0 は、1 ビットも違わない遅れ。
        let heard = run(&mut device(SatShape::Sine, 40.0, 24.0, 0.0), input.clone());
        assert_eq!(heard[LATENCY..], input[..input.len() - LATENCY]);
        assert_eq!(heard[..LATENCY], [[0.0; 2]; LATENCY]);
    }

    #[test]
    fn every_shape_is_silent_at_zero_with_unit_slope_and_bends_loud_sound_its_own_way() {
        for shape in SatShape::ALL {
            assert_eq!(bend(shape, 0.0).to_bits(), 0);
            assert!((bend(shape, 1e-6) / 1e-6 - 1.0).abs() < 1e-9, "{shape:?}");
            assert!((bend(shape, -1e-6) / -1e-6 - 1.0).abs() < 1e-9, "{shape:?}");
            for x in [-1e18, -300.0, -2.0, 2.0, 300.0, 1e18] {
                assert!(bend(shape, x).abs() <= 1.0, "{shape:?} {x}");
            }
        }
        let at = |x: f64| SatShape::ALL.map(|shape| (bend(shape, x) * 1e3).round() / 1e3);
        assert_eq!(at(3.0), [0.995, 1.0, 0.141, 0.995]);
        assert_eq!(at(-3.0), [-0.995, -1.0, -0.141, -0.5]);
    }

    /// ハーフバンドフィルターの阻止域は -75 dB より下、通過域は平ら。
    #[test]
    fn the_halfband_filters_reject_the_images() {
        fn magnitude<const N: usize>(taps: &[f64; N], ratio: f64) -> f64 {
            let edge = (N - 1) as f64;
            let sides = taps.iter().enumerate();
            let sum: f64 = sides
                .map(|(index, tap)| tap * (TAU * ratio * (2.0 * index as f64 - edge)).cos())
                .sum();
            f64::midpoint(1.0, sum)
        }
        let Tables { steep, gentle } = Tables::new();
        // 高いほうのレートとの比。48 kHz なら、1 段めは 20 kHz と 28 kHz、2 段めは 24 kHz と 72 kHz。
        for step in 0..=100 {
            let t = f64::from(step) / 100.0;
            let within = |x: f64| x.abs() < 10f64.powf(-75.0 / 20.0);
            assert!(within(magnitude(&steep, t * 20.0 / 96.0) - 1.0));
            assert!(within(magnitude(&steep, 0.5 - t * 20.0 / 96.0)));
            assert!(within(magnitude(&gentle, t * 24.0 / 192.0) - 1.0));
            assert!(within(magnitude(&gentle, 0.5 - t * 24.0 / 192.0)));
        }
    }

    /// 入力が止まって [`MEMORY`] フレームたったら、どの履歴もちょうど 0: そこで計算をやめても、音は変わらない。
    #[test]
    fn every_history_is_exactly_zero_after_its_memory() {
        let mut saturator = device(SatShape::Diode, 30.0, 0.0, 0.7);
        run(&mut saturator, sine(700.0, 0.9, 500));
        assert!(!saturator.is_at_rest());
        let tail = run(&mut saturator, vec![[0.0; 2]; MEMORY]);
        assert!(tail[LATENCY - 1][0] != 0.0);
        assert!(saturator.is_at_rest());
        let silent = |frames: &[Frame]| frames.iter().flatten().all(|x| *x == 0.0);
        assert!(silent(saturator.steep.up.window()) && silent(saturator.steep.even.window()));
        assert!(silent(saturator.steep.odd.window()) && silent(saturator.gentle.up.window()));
        assert!(silent(saturator.gentle.even.window()) && silent(saturator.gentle.odd.window()));
        assert!(silent(saturator.dry.window()));
    }

    /// バイパスしきったら、歪ませるほうの履歴は消える: 戻したときに、バイパスする前の音は出ない。
    #[test]
    fn a_saturator_switched_back_on_does_not_replay_what_it_heard_before_the_bypass() {
        let tables = Tables::new();
        let heard = |gate_before: f64| {
            let mut saturator = device(SatShape::Tanh, 12.0, 0.0, 1.0);
            saturator.run(&tables, gate_before, &mut sine(500.0, 0.9, 300));
            saturator.run(&tables, 0.0, &mut sine(700.0, 0.2, 100));
            let mut after = sine(900.0, 0.1, 200);
            saturator.run(&tables, 1.0, &mut after);
            after
        };
        assert_eq!(heard(1.0), heard(0.0));
    }

    use crate::chain::tests::{id, Rig};
    use crate::chain::DevicePlan;
    use aoto_core::DeviceSettings;

    /// チェーンの中の、サチュレーター 1 つ。
    fn plan(shape: SatShape, drive_db: f32, mix: f32, bypassed: bool) -> DevicePlan {
        DevicePlan {
            arrived: 0,
            beat: 24_000.0,
            delay: 0,
            cue: None,
            id: id(1),
            bypassed,
            settings: DeviceSettings::Saturator {
                sat_shape: shape,
                sat_drive_db: drive_db,
                sat_output_db: 0.0,
                sat_mix: mix,
            },
        }
    }

    /// `level` の 200 Hz の正弦波を、`steps` (設定と、その設定で鳴らすフレーム数) に順に通す。
    fn switched(rate: u32, level: f64, steps: &[(DevicePlan, usize)]) -> Vec<f64> {
        let mut rig = Rig::new(rate);
        let mut heard = Vec::new();
        for (plan, frames) in steps {
            let mut block: Vec<Frame> = (heard.len()..heard.len() + frames)
                .map(|n| [level * (TAU * 200.0 * n as f64 / f64::from(rate)).sin(); 2])
                .collect();
            rig.settle(std::slice::from_ref(plan));
            rig.process(&mut block);
            heard.extend(block.iter().map(|frame| frame[0]));
        }
        heard
    }

    /// 隣り合うフレームの差の、いちばん大きいもの。
    fn step(heard: &[f64]) -> f64 {
        heard
            .windows(2)
            .fold(0.0, |step, pair| step.max((pair[1] - pair[0]).abs()))
    }

    const RATES: [u32; 4] = [8_000, 44_100, 48_000, 96_000];

    /// 独立レビュー (#99): バイパスから戻すと (Mix を 0 から上げても)、フィルターの履歴が空なので、音が落ちてから跳ねていた
    /// (48 kHz で段差 0.072、定常は 0.013。8 kHz では 0.46)。`hard` でドライブ 0 dB なら素通しと同じ音なので、切り替えの
    /// どのフレームでも、遅らせた元の音のまま。途中で切り替え直しても同じ。
    #[test]
    fn switching_a_transparent_saturator_off_and_on_never_changes_the_sound() {
        let on = plan(SatShape::Hard, 0.0, 1.0, false);
        let bypassed = plan(SatShape::Hard, 0.0, 1.0, true);
        let dry = plan(SatShape::Hard, 0.0, 0.0, false);
        for rate in RATES {
            for off in [bypassed, dry] {
                for frames in [2_000, 30] {
                    let heard = switched(rate, 0.5, &[(on, 2_000), (off, frames), (on, 2_000)]);
                    let input = switched(rate, 0.5, &[(dry, 4_000 + frames)]);
                    let worst = heard[200..]
                        .iter()
                        .zip(&input[200..])
                        .fold(0.0f64, |worst, (a, b)| worst.max((a - b).abs()));
                    println!(
                        "{rate} Hz、{frames} フレーム: ずれ {worst:.5}、段差 {:.4}",
                        step(&heard[200..])
                    );
                    assert!(worst < 1e-3, "{rate} Hz、{frames} フレーム: ずれ {worst}");
                }
            }
        }
    }

    /// 歪ませている音でも、切り替えているあいだの段差は、効いているときと切っているときの段差の、大きいほうに、
    /// 2 つの音の開きをつなぐ長さで割ったものを足した大きさまで。入れるときも、切るときも。
    #[test]
    fn a_crossfade_of_a_driven_saturator_never_steps_in_either_direction() {
        for rate in RATES {
            let fade = f64::from(crate::chain::BYPASS.frames(aoto_core::SampleRate::clamped(rate)));
            for shape in SatShape::ALL {
                let on = plan(shape, 18.0, 1.0, false);
                for off in [plan(shape, 18.0, 1.0, true), plan(shape, 18.0, 0.0, false)] {
                    let wet = switched(rate, 0.5, &[(on, 4_000)]);
                    let dry = switched(rate, 0.5, &[(off, 4_000)]);
                    let gap = wet[200..]
                        .iter()
                        .zip(&dry[200..])
                        .fold(0.0f64, |gap, (a, b)| gap.max((a - b).abs()));
                    let limit = step(&wet[200..]).max(step(&dry[200..])) + 1.01 * gap / fade;
                    let heard = switched(rate, 0.5, &[(on, 1_000), (off, 1_000), (on, 2_000)]);
                    let worst = step(&heard[200..]);
                    assert!(
                        worst <= limit,
                        "{shape:?} {rate} Hz: {worst} (上限 {limit})"
                    );
                }
            }
        }
    }

    /// 独立レビュー (#99): 鳴らしながら歪みの形を替えると、その場で切り替わって、大きな段差が出ていた
    /// (hard → sine、+18 dB で 1.41、定常は 0.125)。12 通りの切り替えと、つなぐ途中でもう 1 度替えたときの段差は、
    /// 落ち着いているときの段差と、開きをつなぐ長さで割ったものの和まで。
    #[test]
    fn changing_the_shape_while_it_sounds_never_clicks() {
        let of = |shape| plan(shape, 18.0, 1.0, false);
        for from in SatShape::ALL {
            for to in SatShape::ALL {
                for via in SatShape::ALL {
                    let steady =
                        [from, via, to].map(|shape| switched(48_000, 0.6, &[(of(shape), 2_000)]));
                    // つないでいるあいだに混ざる 2 つの音の開きは、多くても 2。
                    let limit = steady
                        .iter()
                        .map(|heard| step(&heard[200..]))
                        .fold(0.0, f64::max)
                        + 2.0 * 2.0 / 240.0;
                    let heard = switched(
                        48_000,
                        0.6,
                        &[(of(from), 1_010), (of(via), 60), (of(to), 1_000)],
                    );
                    let worst = step(&heard[200..]);
                    assert!(
                        worst <= limit,
                        "{from:?} → {via:?} → {to:?}: 段差 {worst} (上限 {limit})"
                    );
                    // つなぎ終わったら、最初からその形だったのと同じ音。
                    let settled = 1_070 + 240 + MEMORY;
                    assert!(
                        heard[settled..2_000] == steady[2][settled..],
                        "{from:?} → {via:?} → {to:?}"
                    );
                }
            }
        }
    }

    /// 切っているあいだは歪ませない (計算しない) が、戻したときの音は、切らずに歪ませ続けていたのと 1 ビットも違わない。
    #[test]
    fn a_saturator_that_wakes_up_sounds_as_if_it_had_never_slept() {
        let tables = Tables::new();
        for asleep in [1, 7, MEMORY, 400] {
            let heard = |gate: f64| {
                let mut saturator = device(SatShape::Diode, 12.0, 0.0, 1.0);
                saturator.run(&tables, 1.0, &mut sine(500.0, 0.9, 300));
                saturator.run(&tables, gate, &mut sine(700.0, 0.2, asleep));
                let mut after = sine(900.0, 0.1, 200);
                saturator.run(&tables, 1.0, &mut after);
                after
            };
            assert!(heard(0.0) == heard(1.0), "{asleep}");
        }
    }

    /// 出口では何も止めない: 出力の音量と、混ぜた元の音は、0 dB を超えたまま出る。
    #[test]
    fn a_level_over_zero_db_leaves_the_saturator_untouched() {
        let peak = |heard: &[Frame]| heard.iter().fold(0.0f64, |peak, x| peak.max(x[0].abs()));
        let loud = run(
            &mut device(SatShape::Tanh, 24.0, 24.0, 1.0),
            sine(100.0, 1.0, 2_000),
        );
        assert!(peak(&loud) > 15.0, "{}", peak(&loud));
        let dry = run(
            &mut device(SatShape::Hard, 0.0, 0.0, 0.25),
            sine(100.0, 8.0, 2_000),
        );
        assert!(peak(&dry) > 6.0, "{}", peak(&dry));
    }

    /// 1 周期が `PERIOD` フレームに収まる音の、`hz` の倍音のほかの成分 (折り返し雑音) の、全体に対する大きさ (dB)。
    /// 見るのは 20 kHz まで。
    fn alias_db(heard: &[Frame], bin: usize) -> f64 {
        const BINS: usize = 20_000 / 10;
        let (mut harmonic, mut alias) = (0.0, 0.0);
        for index in 1..BINS {
            let (sin, cos) = (TAU * index as f64 / PERIOD as f64).sin_cos();
            let (mut re, mut im, mut c, mut s) = (0.0, 0.0, 1.0, 0.0);
            for x in heard {
                re += x[0] * c;
                im += x[0] * s;
                (c, s) = (c * cos - s * sin, c * sin + s * cos);
            }
            let power = re * re + im * im;
            if index % bin == 0 {
                harmonic += power;
            } else {
                alias += power;
            }
        }
        10.0 * (alias / (harmonic + alias)).log10()
    }

    /// 10 Hz を 1 本とする DFT の長さ (48 kHz)。
    const PERIOD: usize = 4_800;

    /// 折り返し雑音が、同じ形をそのまま (1 倍のレートで) かけたときより小さい。数は、実測に少し余裕を持たせた上限で、
    /// これより悪くなったら落ちる。`cargo test alias -- --nocapture` で実測が出る。
    #[test]
    fn oversampling_keeps_aliases_well_below_the_naive_shaper() {
        // 倍音と折り返しが重ならないよう、周波数は 48 kHz を割り切らない 10 Hz の倍数。
        for (hz, drive_db, limits) in ALIAS_LIMITS {
            for (shape, (limit, gain)) in SatShape::ALL.into_iter().zip(limits) {
                let bin = hz as usize / 10;
                let input = sine(f64::from(hz), 0.8, PERIOD + 400);
                let drive = crate::chain::db_to_gain(drive_db);
                let bent = input.iter().map(|x| x.map(|x| bend(shape, x * drive)));
                let naive = alias_db(&bent.skip(400).collect::<Vec<_>>(), bin);
                let heard = run(&mut device(shape, drive_db, 0.0, 1.0), input);
                let ours = alias_db(&heard[400..], bin);
                println!("{shape:?} {hz} Hz +{drive_db} dB: {naive:.1} → {ours:.1} dB");
                assert!(ours < limit, "{shape:?} {hz} Hz: {ours} dB (上限 {limit})");
                assert!(
                    naive - ours > gain,
                    "{shape:?} {hz} Hz: {naive} → {ours} dB"
                );
            }
        }
    }

    type Limits = [(f64, f64); 4];

    /// (周波数, ドライブ, 形ごとの (折り返しの上限 dB, 1 倍のときからの改善の下限 dB))。
    const ALIAS_LIMITS: [(u32, f64, Limits); 3] = [
        // サイン (指数 3.2) の倍音はもともと 24 kHz に届かず、どちらも計算の桁の下。
        (
            1_370,
            12.0,
            [
                (-150.0, 60.0),
                (-66.0, 25.0),
                (-200.0, -1.0),
                (-110.0, 55.0),
            ],
        ),
        (
            4_990,
            18.0,
            [(-77.0, 55.0), (-45.0, 28.0), (-90.0, 85.0), (-52.0, 35.0)],
        ),
        // いちばんきつい使い方。どの形も矩形波に近く、倍音は 4 倍のレートも超える。サインだけは、強くするほど倍音の幅が
        // そのまま広がり (ここでは 250 kHz を超える)、どのレートでも受け止められない: 音程のない雑音になる。
        (
            4_990,
            36.0,
            [(-26.0, 13.0), (-24.0, 12.0), (0.0, 0.0), (-25.0, 12.0)],
        ),
    ];
}
