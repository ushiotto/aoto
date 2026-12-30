//! リバーブ: 16 本の遅延線を、音の大きさを変えない行列で混ぜて回す (フィードバック・ディレイ・ネットワーク)。
//!
//! ```text
//! 入力 ─▶ 直流を抜く ─▶ 間 (pre-delay) ─▶ 拡散 (オールパス 2 段、左右別々) ─▶ (＋) ─▶ 遅延線 16 本 ─┬─▶ 左右へ ─▶ 広がり ─▶ 混ぜる
//!                                                                      ▲                        │
//!                                                                      └── 混ぜる (アダマール) ◀─ 減らす ◀┘
//! ```
//!
//! # 金属的に鳴らない
//!
//! 遅延線の長さは、どの 2 本も簡単な比にならない ([`Reverb::lengths`])。響きの中の山 (モード) の数は、1 Hz あたり、
//! 線の長さの合計 (秒) と同じだけある。大きさ 0 で 0.28、1 で 1.0。残響の周波数の並びが、同じように消える雑音と見分けられないことを、
//! `the_tail_has_no_metallic_ringing` が測る。読みどころは揺らさない (コーラスのような揺れは付かない)。
//!
//! # 残響時間
//!
//! 長さ `L` フレームの線は、1 度通るたびに `10^(-3L / (残響時間・レート))` 倍になる: どの線を通っても、同じ時間で -60 dB。
//! 出口も、同じだけ減らしたあとの音を読む: はじめて線を通った音も、入ってからの時間のぶん小さい。だから、いちばん長い線より短い
//! 残響時間も、頼んだとおりになる。
//! 高い音は、線ごとの 1 次のローパスが、[`BRIGHT`] で「残響時間 / 10^damping」になるように減らす。ローパスの境は [`DARKEST`] より
//! 下げない: それより低くすると、低い音まで減り、ローパス自身が残響より長く残る。だから、高い音をそれより早くは消せない。
//! 入れる大きさと出す大きさは残響時間に合わせて直すので、長くしても、雑音を入れたときの響きの大きさはほとんど変わらない。
//!
//! # 大きさを止めない
//!
//! どこも曲げない。回るたびに必ず小さくなるので、いくらでも大きくなることはない。0 dB を超える音を入れれば、響きも 0 dB を超える。

use aoto_core::{DeviceSettings, ParamId, ReverbSettings, SampleRate, MAX_PRE_DELAY_MS};

use super::delay::{frames_of, one_pole, ROUNDING};
use super::effect::{no_ceiling, no_key, no_latency, no_reduction, no_sweep, Effect, Values};
use super::history::{Entrance, Glide, History, Tanks};
use super::{finite, peak, settled, Around, DevicePlan, Frame};

/// 遅延線の数。
const LINES: usize = 16;
/// 読みどころの数: 線と、響き始めるまでの間。
const TAPS: usize = LINES + 1;

/// 遅延線の、いちばん短いものと長いもの (ms)。大きさが 0 のときと 1 のとき。
const SMALL: [f64; 2] = [10.0, 27.0];
const LARGE: [f64; 2] = [32.0, 110.0];

/// 拡散の遅れ (ms。段ごとに左と右) と、係数。どれも、いちばん短い線より短い。
const DIFFUSERS: [[f64; 2]; 2] = [[4.73, 5.27], [8.61, 7.79]];
/// 係数の上限。拡散も自分の余韻を持つので、短い残響では、残響の倍の速さで消えるところまで下げる (`Reverb::diffusion`)。
const DIFFUSION: f64 = 0.6;

/// [`ParamId::ReverbDamping`] が減り方を決める周波数 (Hz)。
const BRIGHT: f64 = 8_000.0;

/// 線のローパスの境の、いちばん低いところ (Hz)。
const DARKEST: f64 = 500.0;

/// 残響時間が動くとき、値が動く長さを、係数をつなぐ区切りいくつに分けるか。
const JOINS: u32 = 4;

/// 入口で抜く、直流とごく低い音の境 (Hz)。
const RUMBLE: f64 = 20.0;

/// 線へ入れる・線から出すときの符号。左と右は直交し、どれも混ぜる行列の行とは似ていない。
const IN: [[f64; LINES]; 2] = [signs(0b0010_1110_0111_0100), signs(0b0100_1011_0010_0111)];
const OUT: [[f64; LINES]; 2] = [signs(0b0111_0010_1000_1101), signs(0b0001_0111_1101_1000)];

/// 長さ 1 の、符号だけの並び。
const fn signs(bits: u32) -> [f64; LINES] {
    let mut all = [0.25; LINES];
    let mut index = 0;
    let mut left: &mut [f64] = &mut all;
    while let Some((first, rest)) = left.split_first_mut() {
        if (bits >> index) & 1 == 1 {
            *first = -0.25;
        }
        index += 1;
        left = rest;
    }
    all
}

#[cfg(test)]
thread_local! {
    /// 係数を作った回数。
    static SHAPES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// 線 1 組の長さから決まる係数。
#[derive(Debug, Clone)]
struct Lines {
    /// 1 度通るたびの倍率。
    gain: [f64; LINES],
    /// ローパスの、1 フレームで近づく割合。0 にはならない ([`DARKEST`])。
    pass: [f64; LINES],
    /// 出口の倍率: `gain` を、線の平均の大きさが 1 になるように直したもの。
    out: [f64; LINES],
    /// 入れる大きさ。
    level: f64,
}

impl Lines {
    const IDLE: Self = Self {
        gain: [0.0; LINES],
        pass: [1.0; LINES],
        out: [0.0; LINES],
        level: 0.0,
    };

    /// `lengths` フレームの線が、低い音で `decay`、[`BRIGHT`] で `bright` フレームかけて -60 dB になる係数。
    fn new(lengths: &[usize], decay: f64, bright: f64, rate: f64) -> Self {
        let mut lines = Self::IDLE;
        let cos = (std::f64::consts::TAU * BRIGHT.min(rate * 0.4) / rate).cos();
        let each = -3.0 * std::f64::consts::LN_10;
        let slowest = one_pole(DARKEST, rate);
        let own = lines.gain.iter_mut().zip(&mut lines.pass);
        for ((gain, pass), length) in own.zip(lengths) {
            let length = *length as f64;
            *gain = (each * length / decay).exp();
            // 1 次のローパスが、[`BRIGHT`] でちょうど `ratio` 倍になる極。
            let ratio = (each * length * (1.0 / bright - 1.0 / decay)).exp().powi(2);
            *pass = if ratio < 1.0 - 1e-12 {
                // 極は `1 + e - sqrt(e(e + 2))`。1 からの差を、桁落ちしない形で求める。
                let e = ratio * (1.0 - cos) / (1.0 - ratio);
                (2.0 * e / (e + (e * (e + 2.0)).sqrt())).max(slowest)
            } else {
                1.0
            };
        }
        let kept = lines.gain.iter().map(|gain| gain * gain).sum::<f64>() / LINES as f64;
        // 左右に雑音を入れたとき、線の 1/16 ずつを読む左右の出口に、同じ大きさの雑音が出る。
        lines.level = (LINES as f64 / 2.0 * (1.0 - kept)).sqrt();
        lines.out = lines.gain.map(|gain| gain / kept.sqrt());
        lines
    }

    fn blend(&self, next: &Self, share: f64) -> Self {
        let mix = |a: f64, b: f64| a * (1.0 - share) + b * share;
        let each = |own: &[f64; LINES], next: &[f64; LINES]| {
            let mut out = *own;
            for (x, next) in out.iter_mut().zip(next) {
                *x = mix(*x, *next);
            }
            out
        };
        Self {
            gain: each(&self.gain, &next.gain),
            pass: each(&self.pass, &next.pass),
            out: each(&self.out, &next.out),
            level: mix(self.level, next.level),
        }
    }
}

/// ある残響時間での係数。
#[derive(Debug, Clone)]
struct Shape {
    /// 残響時間 (フレーム)。低い音と、[`BRIGHT`] で。
    decay: [f64; 2],
    /// `taps.from` と `taps.to` の線の係数。
    from: Lines,
    to: Lines,
    /// 拡散の係数 ([`DIFFUSION`] まで)。
    diffusion: f64,
}

impl Shape {
    const IDLE: Self = Self {
        decay: [1.0; 2],
        from: Lines::IDLE,
        to: Lines::IDLE,
        diffusion: DIFFUSION,
    };

    /// `longest` は、拡散のいちばん長い遅れ。
    fn new(decay: [f64; 2], taps: &Glide<TAPS>, longest: f64, rate: f64) -> Self {
        #[cfg(test)]
        SHAPES.set(SHAPES.get() + 1);
        let [slow, bright] = decay;
        let from = Lines::new(&taps.from, slow, bright, rate);
        Self {
            decay,
            to: if taps.from == taps.to {
                from.clone()
            } else {
                Lines::new(&taps.to, slow, bright, rate)
            },
            from,
            diffusion: DIFFUSION.min(10f64.powf(-6.0 * longest / slow)),
        }
    }

    fn blend(&self, next: &Self, share: f64) -> Self {
        Self {
            decay: next.decay,
            from: self.from.blend(&next.from, share),
            to: self.to.blend(&next.to, share),
            diffusion: self.diffusion * (1.0 - share) + next.diffusion * share,
        }
    }
}

/// 長さを変えずに 16 個を混ぜる (アダマール行列 / 4)。
#[inline]
fn scatter(x: &mut [f64; LINES]) {
    let mut half = LINES / 2;
    while half > 0 {
        for block in x.chunks_exact_mut(2 * half) {
            let (a, b) = block.split_at_mut(half);
            for (a, b) in a.iter_mut().zip(b) {
                (*a, *b) = (*a + *b, *a - *b);
            }
        }
        half /= 2;
    }
    for x in x {
        *x *= 0.25;
    }
}

fn weigh(x: &[f64; LINES], by: &[f64; LINES]) -> [f64; LINES] {
    let mut out = *x;
    for (x, by) in out.iter_mut().zip(by) {
        *x *= by;
    }
    out
}

fn dot(a: &[f64; LINES], b: &[f64; LINES]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[derive(Debug)]
pub(super) struct Reverb {
    /// 響き始めるまでの間。直流を抜いた入力。
    before: History<2>,
    /// 拡散 2 段の、左右。
    diffused: History<4>,
    diffusers: [[usize; 2]; 2],
    lines: History<LINES>,
    entrance: Entrance,
    /// 線 16 本の長さと、最後に間の長さ + 1。
    taps: Glide<TAPS>,
    /// いまの係数と、残響時間が動いているあいだの、つなぎの両端 ([`Self::follow_decay`])。
    shape: Shape,
    ends: [Shape; 2],
    /// つなぎの残りのフレーム数。0 なら、つないでいない。
    left: u32,
    /// つなぎの長さ (フレーム)。
    join: u32,
    /// 読みどころを決めた値 (大きさと間)。同じあいだは、計算し直さない。
    asked: Option<[f32; 2]>,
    /// 線ごとのローパスの状態。
    smooth: [f64; LINES],
    /// 入口の、直流の見積もり。
    slow: Frame,
    rumble: f64,
    rate: f64,
    /// 残響時間 (フレーム)。低い音と、[`BRIGHT`] で。
    decay: [f64; 2],
    width: f64,
    mix: f64,
}

impl Reverb {
    /// 制御側で呼ぶ (履歴を確保する)。
    pub(super) fn new(tanks: &mut Tanks, plan: &DevicePlan, sample_rate: SampleRate) -> Self {
        let rate = f64::from(sample_rate.hz());
        let [_, longest] = LARGE;
        let diffusers = DIFFUSERS.map(|side| side.map(|ms| frames_of(ms, rate).max(1)));
        let diffused = diffusers.as_flattened().iter().copied().max().unwrap_or(1);
        let before = frames_of(MAX_PRE_DELAY_MS.into(), rate) + 2;
        let lines = frames_of(longest, rate) + 2;
        Self {
            before: History::new(tanks, (plan, 0), before, sample_rate),
            diffused: History::new(tanks, (plan, 1), diffused, sample_rate),
            diffusers,
            lines: History::new(tanks, (plan, 2), lines, sample_rate),
            entrance: Entrance::new(sample_rate),
            taps: Glide::new(),
            shape: Shape::IDLE,
            ends: [Shape::IDLE; 2],
            left: 0,
            join: ParamId::ReverbDecayS
                .descriptor()
                .smoothing
                .frames(sample_rate)
                .div_ceil(JOINS),
            asked: None,
            smooth: [0.0; LINES],
            slow: [0.0; 2],
            rumble: one_pole(RUMBLE, rate),
            rate,
            decay: [1.0; 2],
            width: 0.0,
            mix: 0.0,
        }
    }

    /// 読みどころ: 線の長さは、短いものから長いものへ同じ比で並べ、少しずつずらす。最後が、間の長さ + 1。
    fn lengths(settings: &ReverbSettings, rate: f64) -> [usize; TAPS] {
        let size = f64::from(settings.reverb_size);
        let [short, long] = [0, 1].map(|end| {
            let of = |all: &[f64; 2]| all.get(end).copied().unwrap_or(0.0);
            of(&SMALL) * (of(&LARGE) / of(&SMALL)).powf(size)
        });
        let mut all = [0; TAPS];
        for (index, length) in all.iter_mut().take(LINES).enumerate() {
            let index = index as f64;
            // 黄金比の倍数の端数 (どの 2 つも重ならない) で、並びの規則正しさを崩す。
            let jitter = (index * 0.618_033_988_75).fract() - 0.5;
            let place = ((index + 0.6 * jitter) / (LINES - 1) as f64).clamp(0.0, 1.0);
            *length = frames_of(short * (long / short).powf(place), rate).max(1);
        }
        if let Some(before) = all.last_mut() {
            *before = frames_of(settings.reverb_pre_delay_ms.into(), rate) + 1;
        }
        all
    }

    fn shape_at(&self, decay: [f64; 2]) -> Shape {
        let longest = self.diffusers.as_flattened().iter().copied().max();
        Shape::new(decay, &self.taps, longest.unwrap_or(0) as f64, self.rate)
    }

    /// 読みどころが替わった。つないでいる途中なら、両端とも作り直すので、つなぎは続く。
    fn shape_lines(&mut self) {
        if self.left > 0 {
            self.ends = [0, 1].map(|end| {
                let decay = self.ends.get(end).map_or(self.decay, |end| end.decay);
                self.shape_at(decay)
            });
            self.blend_ends();
        } else {
            self.shape = self.shape_at(self.shape.decay);
        }
    }

    /// いまの残響時間の係数に、いますぐする。
    fn settle_decay(&mut self) {
        self.left = 0;
        if self.shape.decay != self.decay {
            self.shape = self.shape_at(self.decay);
        }
    }

    fn blend_ends(&mut self) {
        let share = 1.0 - f64::from(self.left) / f64::from(self.join.max(1));
        let [from, to] = &self.ends;
        self.shape = from.blend(to, share);
    }

    /// 残響時間の動きに、係数を 1 フレームぶんついていかせる。
    ///
    /// 係数を作る (線ごとに `exp` を 2 度) のは [`Self::join`] フレームに 1 度だけで、あいだはまっすぐつなぐ。値がまた動いていれば、
    /// つなぎ終えてから、そのときの値へ向かう。だから、着くのは、値が着いてから、つなぎ 2 つぶんまで遅れる。
    /// 数えるのはフレームなので、ブロックの切り方によらない。
    #[inline]
    fn follow_decay(&mut self) {
        if self.left == 0 {
            if self.shape.decay == self.decay {
                return;
            }
            self.ends = [self.shape.clone(), self.shape_at(self.decay)];
            self.left = self.join.max(1);
        }
        self.left -= 1;
        if self.left == 0 {
            // ちょうど、その値の係数。
            let [_, to] = &self.ends;
            self.shape.clone_from(to);
        } else {
            self.blend_ends();
        }
    }

    fn decaying(&self) -> bool {
        self.left > 0 || self.shape.decay != self.decay
    }

    /// 履歴が空なので、読みどころと残響時間を、いますぐ目標のところにする。
    fn settle_taps(&mut self) {
        self.settle_decay();
        if self.taps.gliding() {
            self.taps.arrive();
            self.shape_lines();
        }
    }

    fn filters_rest(&self) -> bool {
        peak(&self.slow) <= 0.0 && self.smooth.iter().all(|x| x.abs() <= 0.0)
    }

    /// 読みどころの、線の短いものと長いもの、間の長さ (フレーム)。
    fn spans(&self) -> [usize; 3] {
        let all = [&self.taps.from, &self.taps.to, &self.taps.want];
        let lines = || all.iter().flat_map(|taps| taps.iter().take(LINES)).copied();
        let before = all.iter().filter_map(|taps| taps.last()).copied().max();
        [
            lines().min().unwrap_or(1).max(1),
            lines().max().unwrap_or(1),
            before.unwrap_or(1),
        ]
    }

    /// 入力のぶんの倍率の上界。いちばん長い線を通るあいだに入った音の長さを、1 周で減る割合で足し続けたもの。
    /// (ローパスが持ち越すぶんを、2 周と数える。)
    fn driven(&self) -> f64 {
        let [shortest, longest, _] = self.spans();
        let (shortest, longest) = (shortest as f64, longest as f64);
        let kept = self.shape.from.gain.iter().chain(&self.shape.to.gain);
        let kept = kept.fold(0.0f64, |most, gain| most.max(*gain));
        let level = self.shape.from.level.max(self.shape.to.level);
        // 直流を抜くフィルター (2 倍まで) と、拡散。
        let each = 2.0 * (1.0 + 2.0 * DIFFUSION).powi(2) * level * std::f64::consts::SQRT_2;
        2.0 * each * shortest.sqrt() * (longest / shortest + 1.0) / (1.0 - kept)
    }

    /// 1 フレームの入力を、直流を抜き、間をおき、拡散する。
    #[inline]
    fn enter(&mut self, frame: Frame, share: f64) -> Frame {
        let mut dry = frame;
        for (x, slow) in dry.iter_mut().zip(&mut self.slow) {
            *slow = settled(*slow + self.rumble * (*x - *slow));
            *x -= *slow;
        }
        self.before.push(dry);
        let tap = |taps: &[usize; TAPS]| taps.last().copied().unwrap_or(1);
        let (from, to) = (tap(&self.taps.from), tap(&self.taps.to));
        let mut x = [0, 1].map(|side| self.before.read(from, side));
        if share > 0.0 && from != to {
            let next = [0, 1].map(|side| self.before.read(to, side));
            for (x, next) in x.iter_mut().zip(next) {
                *x = *x * (1.0 - share) + next * share;
            }
        }
        let mut row = [0.0; 4];
        let mut columns = row.iter_mut().enumerate();
        for delays in &self.diffusers {
            for (x, delay) in x.iter_mut().zip(delays) {
                if let Some((column, kept)) = columns.next() {
                    let old = self.diffused.read(*delay, column);
                    *kept = *x + self.shape.diffusion * old;
                    *x = old - self.shape.diffusion * *kept;
                }
            }
        }
        self.diffused.push(row);
        x
    }

    fn read_lines(&self, taps: &[usize; TAPS]) -> [f64; LINES] {
        let mut out = [0.0; LINES];
        for (column, (x, age)) in out.iter_mut().zip(taps).enumerate() {
            *x = self.lines.read(*age, column);
        }
        out
    }

    /// 読まれうるところに、もう何も残っていないか。
    fn is_spent(&self) -> bool {
        // 鳴っているあいだ (最後の行が 0 でない) は、読みどころを数えない。
        self.lines.is_quiet_for(1) && {
            let [_, longest, before] = self.spans();
            self.lines.is_quiet_for(longest)
                && self.before.is_quiet_for(before)
                && self.filters_rest()
        }
    }

    pub(super) fn run(&mut self, buf: &mut [Frame]) {
        for frame in buf {
            *frame = finite(*frame);
            if peak(frame) <= 0.0 && self.is_at_rest() && !self.lines.is_paired() {
                self.entrance.rest(1);
                continue;
            }
            let (share, begins) = self.taps.advance();
            if begins {
                self.shape_lines();
            }
            self.follow_decay();
            let entered = self.entrance.admit(*frame);
            let entered = self.enter(entered, share);
            let mut lines = self.read_lines(&self.taps.from);
            let blended;
            let coefficients = if share > 0.0 {
                for (x, next) in lines.iter_mut().zip(self.read_lines(&self.taps.to)) {
                    *x = *x * (1.0 - share) + next * share;
                }
                blended = self.shape.from.blend(&self.shape.to, share);
                &blended
            } else {
                &self.shape.from
            };
            for ((x, smooth), pass) in lines
                .iter_mut()
                .zip(&mut self.smooth)
                .zip(&coefficients.pass)
            {
                *smooth = settled(*smooth + pass * (*x - *smooth));
                *x = *smooth;
            }
            let heard = weigh(&lines, &coefficients.out);
            let [left, right] = OUT.map(|out| dot(&heard, &out));
            let mut lines = weigh(&lines, &coefficients.gain);
            scatter(&mut lines);
            let [in_left, in_right] = IN;
            let [enter_left, enter_right] = entered.map(|x| x * coefficients.level);
            for ((x, left), right) in lines.iter_mut().zip(in_left).zip(in_right) {
                *x += left * enter_left + right * enter_right;
            }
            self.lines.push(lines);
            if self.taps.landed() {
                for shape in self.ends.iter_mut().chain([&mut self.shape]) {
                    shape.from.clone_from(&shape.to);
                }
            }
            if self.is_spent() {
                // もう何も読まれない ([`super::delay::Delay::run`] と同じ)。
                self.before.forget();
                self.diffused.forget();
                self.lines.forget();
                self.settle_taps();
            }
            let (middle, side) = (f64::midpoint(left, right), (left - right) / 2.0);
            let wet = [middle + side * self.width, middle - side * self.width];
            for (x, wet) in frame.iter_mut().zip(wet) {
                *x = *x * (1.0 - self.mix) + wet * self.mix;
            }
        }
    }
}

impl Effect for Reverb {
    const BLENDS_ITSELF: bool = false;

    fn fresh(tanks: &mut Tanks, plan: &DevicePlan, rate: SampleRate) -> Self {
        Self::new(tanks, plan, rate)
    }

    fn shut(&mut self) {
        self.clear();
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    fn restart_clock(&mut self) {}

    fn rest(&mut self, frames: usize, shut: bool) {
        if !shut {
            self.entrance.rest(frames);
        }
    }

    fn follow_silence(&mut self) {
        self.entrance.open();
    }

    fn miss(&mut self) {
        self.entrance.close_for(0);
    }

    fn miss_for(&mut self, frames: u32) {
        self.entrance.close_for(frames);
    }

    fn copy_from(&mut self, old: &Self) {
        let Self {
            before,
            diffused,
            diffusers,
            lines,
            entrance,
            taps,
            shape,
            ends,
            left,
            join,
            asked,
            smooth,
            slow,
            rumble,
            rate,
            decay,
            width,
            mix,
        } = self;
        before.continue_from(&old.before);
        diffused.continue_from(&old.diffused);
        lines.continue_from(&old.lines);
        *entrance = old.entrance;
        taps.clone_from(&old.taps);
        shape.clone_from(&old.shape);
        ends.clone_from(&old.ends);
        (*left, *join) = (old.left, old.join);
        *diffusers = old.diffusers;
        (*smooth, *slow) = (old.smooth, old.slow);
        *asked = old.asked;
        (*rumble, *rate, *decay) = (old.rumble, old.rate, old.decay);
        (*width, *mix) = (old.width, old.mix);
    }

    /// 履歴を捨てる (長さによらない時間で)。
    fn clear(&mut self) {
        self.before.clear();
        self.diffused.clear();
        self.lines.clear();
        self.smooth = [0.0; LINES];
        self.slow = [0.0; 2];
        self.settle_taps();
    }

    /// `value` は、いまの値。
    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, rate: SampleRate) {
        let value = |param| values.get(param);
        let DeviceSettings::Reverb(settings) = &plan.settings else {
            return;
        };
        let asked = Some([settings.reverb_size, settings.reverb_pre_delay_ms]);
        if self.asked != asked {
            self.asked = asked;
            let fade = ParamId::ReverbSize.descriptor().smoothing.frames(rate);
            self.taps.aim(Self::lengths(settings, self.rate), fade);
        }
        let decay = value(ParamId::ReverbDecayS) * self.rate;
        let bright = decay / 10f64.powf(value(ParamId::ReverbDamping));
        self.decay = [decay, bright];
        self.width = value(ParamId::ReverbWidth);
        self.mix = value(ParamId::ReverbMix);
        if self.is_at_rest() {
            self.left = 0;
            if self.shape.decay != self.decay || self.taps.gliding() {
                self.taps.arrive();
                self.shape = self.shape_at(self.decay);
            }
        }
    }

    fn is_at_rest(&self) -> bool {
        self.lines.is_empty() && self.filters_rest()
    }

    /// 大きさ (ピーク) でなく、線の中のエネルギー (2 乗の和) で見積もる。
    ///
    /// - 混ぜる行列は長さを変えず、線の倍率とローパスは小さくするだけなので、何も入らなければ、線とローパスが持つエネルギーは増えない。
    ///   出口は、長さ 1 の並びとの内積なので、その平方根を超えない。
    /// - いちばん短い線より短い時間に入れた音は、別々の行に入る。だから、入れた音のぶんは、その時間ごとの長さ (2 乗の和の平方根) の
    ///   和を超えない。間に残っている音は、区切り ([`History::lengths`]) がその時間より短いので、またぐのは 2 つまで。
    /// - オールパス 1 段の応答の絶対値の和は `1 + 2g`、中に残っている音のぶんは `1 + g`。
    fn reach(&self, _shut: bool, input: f64) -> f64 {
        const G: f64 = DIFFUSION;
        let [_, longest, before] = self.spans();
        let mut stored = self.lines.energy(longest);
        for ((x, a), b) in self
            .smooth
            .iter()
            .zip(&self.shape.from.pass)
            .zip(&self.shape.to.pass)
        {
            let pass = a.min(*b);
            stored += (1.0 - pass) / pass * x * x;
        }
        let passed = (1.0 + 2.0 * G).powi(2);
        let level = self.shape.from.level.max(self.shape.to.level);
        let slow = self.slow.iter().map(|x| x.abs()).sum::<f64>() / self.rumble;
        let waiting = passed * (self.before.lengths(before) + slow);
        let inside = self.diffusers.as_flattened().iter().copied().max();
        let inside = self.diffused.energy(inside.unwrap_or(0)).sqrt();
        let inside = (1.0 + G) * (2.0 + 2.0 * G) * inside;
        let coming = level * std::f64::consts::SQRT_2 * (waiting + inside);
        let wet = stored.sqrt() + coming + self.driven() * input;
        (input * (1.0 - self.mix) + wet * self.mix) * ROUNDING
    }

    fn gain(&self, _shut: bool) -> f64 {
        ((1.0 - self.mix) + self.driven() * self.mix) * ROUNDING
    }

    fn gliding(&self) -> bool {
        self.taps.gliding() || self.decaying()
    }

    fn fork(&mut self) {
        self.before.fork();
        self.diffused.fork();
        self.lines.fork();
    }

    /// [`History::join`]。
    fn join(&mut self, twin: &Self, wait: u32, frames: u32) {
        self.before.join(&twin.before, wait, frames);
        self.diffused.join(&twin.diffused, wait, frames);
        self.lines.join(&twin.lines, wait, frames);
    }

    /// [`History::hold`]。
    fn hold(&mut self, frames: u32) {
        self.before.hold(frames);
        self.diffused.hold(frames);
        self.lines.hold(frames);
        self.entrance.hold(frames);
    }

    no_reduction!();
    no_ceiling!();
    no_key!();
    no_latency!();
    no_sweep!();
}

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings, ParamId};

    use super::super::tests::{both, id, noise, Rig};
    use super::super::{peak, DevicePlan, Frame};
    use super::{scatter, IN, LINES, OUT};

    const RATE: u32 = 48_000;

    fn reverb(values: &[(ParamId, f32)]) -> DevicePlan {
        let mut settings = DeviceSettings::default_of(DeviceKind::Reverb);
        let base = [
            (ParamId::ReverbPreDelayMs, 0.0),
            (ParamId::ReverbDamping, 0.0),
            (ParamId::ReverbMix, 1.0),
        ];
        for (param, value) in base.iter().chain(values) {
            settings.set(*param, (*value).into()).expect("in range");
        }
        DevicePlan {
            id: id(1),
            arrived: 0,
            bypassed: false,
            settings,
            beat: 24_000.0,
            delay: 0,
            cue: None,
        }
    }

    fn heard(plan: DevicePlan, input: &[Frame], frames: usize) -> Vec<Frame> {
        heard_at(RATE, plan, input, frames)
    }

    fn heard_at(rate: u32, plan: DevicePlan, input: &[Frame], frames: usize) -> Vec<Frame> {
        let mut rig = Rig::new(rate);
        rig.settle(&[plan]);
        let mut out = input.to_vec();
        out.resize(frames, [0.0; 2]);
        rig.process(&mut out);
        out
    }

    fn left(out: &[Frame]) -> Vec<f64> {
        out.iter().map(|[left, _]| *left).collect()
    }

    fn energy(samples: &[f64]) -> f64 {
        samples.iter().map(|x| x * x).sum()
    }

    /// `hz` のまわりだけを残す。となりの、もっと長く残る音が混ざらないように、3 度通す。
    fn around(samples: &[f64], hz: f64, rate: u32) -> Vec<f64> {
        (0..3).fold(samples.to_vec(), |samples, _| resonate(&samples, hz, rate))
    }

    fn resonate(samples: &[f64], hz: f64, rate: u32) -> Vec<f64> {
        let w = std::f64::consts::TAU * hz / f64::from(rate);
        let alpha = w.sin() / 10.0;
        let (a0, a1, a2) = (1.0 + alpha, -2.0 * w.cos(), 1.0 - alpha);
        let (mut x, mut y) = ([0.0; 2], [0.0; 2]);
        let each = samples.iter().map(|now| {
            let out = (alpha * now - alpha * x[1] - a1 * y[0] - a2 * y[1]) / a0;
            (x, y) = ([*now, x[0]], [out, y[0]]);
            out
        });
        each.collect()
    }

    /// 残響時間 (秒): これから先のエネルギーが -5 dB から -35 dB まで減る時間の 2 倍。
    fn decay_time(samples: &[f64], rate: u32) -> f64 {
        let mut left = energy(samples);
        let whole = left;
        let mut ends = [None; 2];
        for (frame, x) in samples.iter().enumerate() {
            left -= x * x;
            for (end, db) in ends.iter_mut().zip([-5.0, -35.0]) {
                if end.is_none() && left < whole * 10f64.powf(db / 10.0) {
                    *end = Some(frame as f64);
                }
            }
        }
        let [from, to] = ends.map(|end| end.expect("the tail decays"));
        2.0 * (to - from) / f64::from(rate)
    }

    #[test]
    fn the_vectors_have_length_one_and_the_mixing_keeps_it() {
        for [a, b] in [IN, OUT] {
            assert!((super::dot(&a, &a) - 1.0).abs() < 1e-12);
            assert!(super::dot(&a, &b).abs() < 1e-12);
        }
        let mut x: [f64; LINES] = std::array::from_fn(|n| noise(5, 16)[n]);
        let before = energy(&x);
        scatter(&mut x);
        assert!((energy(&x) - before).abs() < 1e-12 * before);
    }

    /// 残響時間は、どのレートでも、どの大きさでも (いちばん長い線より短くても)、頼んだ秒数。高い音は、damping のぶん早く消える。
    #[test]
    fn the_tail_decays_in_the_time_asked_for() {
        let settings = [(0.1, 0.0), (0.5, 0.0), (2.0, 0.0), (2.0, 0.5), (4.0, 1.0)];
        // ほかのレートでは、違いが出るもの (長さと係数の換算) だけを見る。
        for (rate, sizes, settings) in [
            (48_000, &[0.0, 0.5, 1.0][..], &settings[..]),
            (44_100, &[0.5][..], &settings[3..4]),
            (96_000, &[0.5][..], &settings[3..4]),
            (192_000, &[1.0][..], &settings[..1]),
            (192_000, &[0.5][..], &settings[3..4]),
        ] {
            for size in sizes.iter().copied() {
                for (decay, damping) in settings.iter().copied() {
                    let plan = reverb(&[
                        (ParamId::ReverbSize, size),
                        (ParamId::ReverbDecayS, decay),
                        (ParamId::ReverbDamping, damping),
                    ]);
                    let frames = super::frames_of(f64::from(decay) * 1_500.0 + 200.0, rate.into());
                    let out = left(&heard_at(rate, plan, &[[1.0; 2]], frames));
                    let short = decay < 0.2;
                    // 測るフィルターの余韻 (250 Hz で 0.05 秒ほど) より短い響きは、フィルターを通さずに測る。
                    let near = |hz| {
                        if short {
                            out.clone()
                        } else {
                            around(&out, hz, rate)
                        }
                    };
                    let [low, high] = [250.0, 8_000.0].map(|hz| decay_time(&near(hz), rate));
                    let bright = f64::from(decay) / 10f64.powf(damping.into());
                    println!("{rate} Hz size {size} decay {decay} damping {damping}: 250 Hz {low:.3} s, 8 kHz {high:.3} s (期待 {bright:.3})");
                    // 線が数本しか通らないうちに消える響きは、なめらかには減らない。
                    let loose = if short { 0.25 } else { 0.2 };
                    assert!((low / f64::from(decay) - 1.0).abs() < loose, "{low}");
                    assert!((high / bright - 1.0).abs() < loose, "{high}");
                }
            }
        }
    }

    /// どの設定の隅でも、鳴っている途中でどの隅へ動かしても: 上界は有限で、実際の音より小さくならず、響きは直流にならずに
    /// 消えきって休む。
    #[test]
    fn every_corner_of_the_settings_dies_away_under_a_finite_bound() {
        let corners: Vec<DevicePlan> = (0..16u8)
            .map(|bits| {
                let pick = |bit: u8, ends: [f32; 2]| ends[usize::from(bits >> bit & 1)];
                reverb(&[
                    (ParamId::ReverbSize, pick(0, [0.0, 1.0])),
                    (ParamId::ReverbDecayS, pick(1, [0.1, 20.0])),
                    (ParamId::ReverbDamping, pick(2, [0.0, 1.0])),
                    (ParamId::ReverbPreDelayMs, pick(3, [0.0, 250.0])),
                ])
            })
            .collect();
        for rate in [44_100u32, 48_000, 96_000, 192_000] {
            // 大きい部屋の、短くて暗い響き (5) が、線のローパスの境のいちばん低いところ。
            let some = [(5, 5), (3, 5), (5, 3)];
            let all = (0..16).map(|from| (from, 15 - from));
            for (from, to) in all.filter(|_| rate == 48_000).chain(some) {
                let mut rig = Rig::new(rate);
                rig.settle(&corners[from..=from]);
                rig.process(&mut vec![[1.0, 0.3]; 5_500]);
                rig.settle(&corners[to..=to]);
                let mut frames = 0;
                while !rig.chain.is_at_rest() {
                    if to & 2 != 0 && frames == rate as usize {
                        // 20 秒の響きは、消えるまで待たず、1 秒たったところで短くする。
                        rig.settle(&corners[to & !2..=to & !2]);
                    }
                    let reach = rig.reach();
                    let mut out = vec![[0.0; 2]; rate as usize / 20];
                    // 読みどころをつなぎ終えるまでは、上界を尋ねない ([`super::super::Chain::at_rest`])。
                    let gliding = rig.chain.ramping();
                    rig.process(&mut out);
                    let loudest = out.iter().map(peak).fold(0.0, f64::max);
                    assert!(reach.is_finite());
                    assert!(gliding || loudest <= reach, "{loudest} > {reach}");
                    frames += out.len();
                    // -300 dB まで減って、0 になる。
                    assert!(
                        frames < 40 * rate as usize,
                        "{rate} Hz: {from} → {to} が消えません ({loudest:e})"
                    );
                }
                assert!(rig.reach().abs() <= 0.0);
            }
        }
    }

    /// 混ぜる割合と広がりを動かしているあいだは、線の係数も長さも計算し直さない。
    #[test]
    fn a_ramp_of_the_mix_or_the_width_does_not_shape_the_lines_again() {
        let mut rig = Rig::new(RATE);
        rig.settle(&[reverb(&[])]);
        rig.process(&mut vec![[0.1; 2]; 100]);
        let shapes = super::SHAPES.get();
        rig.settle(&[reverb(&[
            (ParamId::ReverbMix, 0.2),
            (ParamId::ReverbWidth, 0.0),
        ])]);
        // 新しい計画の置き場は、受け取る前に 1 度だけ自分の係数を作る。
        let handed = super::SHAPES.get();
        assert!(handed <= shapes + 2);
        rig.process(&mut vec![[0.1; 2]; 100]);
        assert_eq!(super::SHAPES.get(), handed);
    }

    /// 残響時間を動かしても、係数を作るのは、つなぎの区切りごとに 1 度だけ。着いたら、ちょうどその値の係数になり、大きさと
    /// 間 (読みどころ) が同時に動いても同じ。出る音は、ブロックの切り方によらない。
    #[test]
    fn a_ramp_of_the_decay_shapes_the_lines_a_few_times_and_lands_on_its_value() {
        let goal = [(ParamId::ReverbDecayS, 9.0), (ParamId::ReverbDamping, 0.1)];
        for with_size in [false, true] {
            let mut goal = goal.to_vec();
            if with_size {
                goal.push((ParamId::ReverbSize, 0.9));
            }
            let run = |sizes: &[usize]| {
                let mut rig = Rig::new(RATE);
                rig.settle(&[reverb(&[])]);
                rig.process(&mut vec![[0.1; 2]; 3_000]);
                let shapes = super::SHAPES.get();
                rig.settle(&[reverb(&goal)]);
                let input = both(&noise(5, 2_400));
                let mut out = Vec::new();
                for size in sizes.iter().cycle() {
                    let rest = &input[out.len()..];
                    let mut part = rest[..rest.len().min(*size)].to_vec();
                    if part.is_empty() {
                        break;
                    }
                    rig.process(&mut part);
                    out.extend(part);
                }
                (rig, out, super::SHAPES.get() - shapes)
            };
            let (mut rig, whole, shapes) = run(&[2_400]);
            println!("size {with_size}: {shapes} 度");
            assert!((1..=9).contains(&shapes), "{shapes}");
            for sizes in [&[1][..], &[7, 64, 1, 130], &[128]] {
                assert_eq!(run(sizes).1, whole, "{sizes:?}");
            }
            let unit = rig.chain.slots[0].unit.reverb().expect("a reverb");
            assert!(!unit.decaying() && !unit.taps.gliding());
            let exact = unit.shape_at(unit.decay);
            assert_eq!(unit.decay[0], 9.0 * f64::from(RATE));
            assert_eq!(format!("{:?}", unit.shape), format!("{exact:?}"));
        }
    }

    /// 響きの中に、いつまでも残る音程がない: 減り方を打ち消した響きのスペクトルの、いちばん高い山と平均の比を、同じ長さの雑音と比べる。
    #[test]
    fn the_tail_has_no_metallic_ringing() {
        const N: usize = 16_384;
        let crest = |samples: &[f64]| {
            let bins = (100..1_400).map(|bin| {
                // 200〜4100 Hz。ゲルツェルのアルゴリズム。
                let w = std::f64::consts::TAU * f64::from(bin) / N as f64;
                let (mut a, mut b) = (0.0, 0.0);
                for (n, x) in samples.iter().enumerate() {
                    let window = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / N as f64).cos();
                    (a, b) = (x * window + 2.0 * w.cos() * a - b, a);
                }
                a * a + b * b - 2.0 * w.cos() * a * b
            });
            let powers: Vec<f64> = bins.collect();
            let mean = powers.iter().sum::<f64>() / powers.len() as f64;
            10.0 * (powers.iter().fold(0.0f64, |most, x| most.max(*x)) / mean).log10()
        };
        let even = (1..5)
            .map(|seed| crest(&noise(seed, N)))
            .fold(0.0, f64::max);
        for (size, decay) in [
            (0.0, 0.8),
            (0.0, 2.0),
            (0.5, 1.0),
            (0.5, 2.5),
            (0.5, 6.0),
            (1.0, 2.5),
            (1.0, 8.0),
        ] {
            let plan = reverb(&[(ParamId::ReverbSize, size), (ParamId::ReverbDecayS, decay)]);
            let from = 12_000;
            let out = left(&heard(plan, &[[1.0, 0.0]], from + N));
            let flat = out[from..].iter().zip(0u32..);
            let flat: Vec<f64> = flat
                .map(|(x, n)| {
                    x * 10f64.powf(3.0 * f64::from(n) / f64::from(decay) / f64::from(RATE))
                })
                .collect();
            let rms = (energy(&flat) / N as f64).sqrt();
            let fourth = flat.iter().map(|x| (x / rms).powi(4)).sum::<f64>() / N as f64;
            println!("size {size} decay {decay}: 山 {:.1} dB (雑音 {even:.1} dB)、4 次 {fourth:.2} (雑音 3)", crest(&flat));
            assert!(crest(&flat) < even + 4.0);
            assert!(fourth < 4.0, "響きがまばらです");
        }
    }

    /// 残響時間と大きさを変えても、雑音を入れ続けたときの響きの大きさは、元の音と 3 dB も違わない。
    #[test]
    fn the_level_does_not_depend_on_the_decay() {
        for (size, decay) in [(0.0, 0.3), (0.5, 0.3), (0.5, 2.5), (1.0, 1.0), (1.0, 10.0)] {
            let plan = reverb(&[(ParamId::ReverbSize, size), (ParamId::ReverbDecayS, decay)]);
            let frames = 720_000;
            let (a, b) = (noise(3, frames), noise(4, frames));
            let input: Vec<Frame> = a.iter().zip(&b).map(|(a, b)| [*a, *b]).collect();
            let out = left(&heard(plan, &input, frames));
            let db = 10.0 * (energy(&out[480_000..]) / energy(&a[480_000..])).log10();
            println!("size {size} decay {decay}: {db:+.2} dB");
            assert!(db.abs() < 3.0);
        }
    }

    #[test]
    fn the_width_goes_from_mono_to_unrelated_sides() {
        let sides = |width: f32| {
            let plan = reverb(&[(ParamId::ReverbWidth, width)]);
            let out = heard(plan, &both(&noise(9, 48_000)), 96_000);
            let [a, b] = [0, 1].map(|side| out.iter().map(|x| x[side]).collect::<Vec<_>>());
            let together: f64 = a.iter().zip(&b).map(|(a, b)| a * b).sum();
            together / (energy(&a) * energy(&b)).sqrt()
        };
        assert!((sides(0.0) - 1.0).abs() < 1e-12);
        let (half, full) = (sides(0.5), sides(1.0));
        println!("0.5: {half:.2}, 1: {full:.2}");
        assert!(full.abs() < 0.2 && half > full + 0.2 && half < 0.9);
    }

    /// 響き始めるのは、いちばん短い線のあと。どのレートでも、間のミリ秒のぶんだけ、ちょうど遅れる。
    #[test]
    fn the_pre_delay_moves_the_whole_tail_by_exactly_its_length() {
        for rate in [44_100u32, 48_000, 96_000, 192_000] {
            let second = rate as usize;
            let (quarter, first) = (second / 4, second / 100);
            let at = |ms: f32| {
                let plan = reverb(&[(ParamId::ReverbPreDelayMs, ms)]);
                heard_at(rate, plan, &[[1.0; 2]], second / 2)
            };
            let (now, later) = (at(0.0), at(250.0));
            let loudest = |out: &[Frame]| out.iter().map(peak).fold(0.0, f64::max);
            assert_eq!(loudest(&now[..first]), 0.0);
            assert!(loudest(&now) > 1e-2 * (48_000.0 / f64::from(rate)).sqrt());
            assert_eq!(loudest(&later[..quarter + first]), 0.0);
            assert_eq!(later[quarter..], now[..now.len() - quarter]);
        }
    }

    /// 大きさを動かし続けても、響きは増えていかない。動かした瞬間にも飛ばない。
    #[test]
    fn sweeping_the_size_neither_builds_up_nor_steps() {
        let plan = |size: f32| {
            reverb(&[
                (ParamId::ReverbSize, size),
                (ParamId::ReverbDecayS, 20.0),
                (ParamId::ReverbPreDelayMs, 100.0 * size),
            ])
        };
        let tone: Vec<Frame> = (0..48_000)
            .map(|n| [(f64::from(n) * 0.02).sin(); 2])
            .collect();
        let still = heard(plan(0.5), &tone, 240_000);
        let most = still.iter().map(peak).fold(0.0, f64::max);
        let step = |out: &[Frame]| {
            out.windows(2)
                .map(|x| (x[1][0] - x[0][0]).abs())
                .fold(0.0, f64::max)
        };
        for every in [100usize, 960, 1_111, 5_000] {
            let mut rig = Rig::new(RATE);
            rig.settle(&[plan(0.5)]);
            let mut out = tone.clone();
            out.resize(240_000, [0.0; 2]);
            for (block, size) in out
                .chunks_mut(every)
                .zip([0.0, 1.0, 0.3, 0.7].iter().cycle())
            {
                rig.settle(&[plan(*size)]);
                rig.process(block);
            }
            let moved = out.iter().map(peak).fold(0.0, f64::max);
            println!(
                "{every}: {moved:.2} (動かさなければ {most:.2})、段差 {:.4} / {:.4}",
                step(&out),
                step(&still)
            );
            assert!(moved < 2.0 * most, "{moved} / {most}");
            assert!(step(&out) < 3.0 * step(&still));
        }
    }

    /// 一定の値 (直流) は、響きに溜まらない: 鳴り始めの響きが消えたら、何も出ない。
    #[test]
    fn a_constant_does_not_ring() {
        let plan = reverb(&[(ParamId::ReverbDecayS, 0.5)]);
        let out = heard(plan, &vec![[1.0, 0.5]; 144_000], 144_000);
        let loudest = |out: &[Frame]| out.iter().map(peak).fold(0.0, f64::max);
        assert!(loudest(&out[..24_000]) > 0.05);
        assert!(
            loudest(&out[96_000..]) < 1e-4,
            "{}",
            loudest(&out[96_000..])
        );
    }

    /// どこも曲げず、止めない: 8 倍の音を入れれば、8 倍の響き。
    #[test]
    fn a_loud_sound_rings_as_loudly_as_it_is() {
        let plan = reverb(&[]);
        let input = noise(2, 4_800);
        let loud: Vec<f64> = input.iter().map(|x| x * 8.0).collect();
        let (a, b) = (
            heard(plan, &both(&input), 48_000),
            heard(plan, &both(&loud), 48_000),
        );
        assert!(b.iter().map(peak).fold(0.0, f64::max) > 2.0);
        for (a, b) in a.as_flattened().iter().zip(b.as_flattened()) {
            assert!((a * 8.0 - b).abs() < 1e-5);
        }
    }
}
