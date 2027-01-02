//! リミッター。遅れと、止める・切る・頭出しは、コンプレッサーと同じ ([`super::dynamics`])。
//!
//! 天井に収めるのに要る音量を 1 フレームずつ求め、先読みの長さの最小を取り、リリースで戻し、同じ長さで平均する。平均する値は
//! どれも、出てくるサンプルが要る音量を超えないので、**どのサンプルも天井を超えない**。平均は整数で足し引きする: 長く鳴らしても
//! 誤差が溜まらず、下げるもののない音は 1 ビットも変わらない。先読みは、音が入ったときの入力と天井の値で数えるので、値が動いて
//! いれば、出ていくときの値でもう 1 度収める。
//!
//! 天井を守るのは、効ききっているあいだ。挿す・抜く・バイパスする・戻す 5 ms は、天井が、元の音の大きさと天井の値のあいだを動く
//! (いきなり天井に収めると、音量が段になる)。挿したときは、遅れた音が出てくるのを待たずに、その場で収め始める ([`Limiter::restrain`])。
//! バイパスしきれば、元の音がそのまま出る。並べ替えのつなぎで前の並びの音が混ざるあいだも、末尾のリミッターなら守る
//! ([`super::ceiling`])。見るのはサンプルの大きさで、サンプルのあいだの山 (true peak) は見ない。

use aoto_core::{DeviceSettings, ParamId, SampleRate};

use super::delay::ROUNDING;
use super::dynamics::{decay, lookahead_frames, lost_db, Recent, SHOWN_PER_SECOND};
use super::effect::{no_history, no_key, no_sweep, Effect, Values};
use super::{db_to_gain, finite, peak, Acts, Around, DevicePlan, Frame, Tanks};
use crate::route::Line;

#[cfg(doc)]
use crate::chain::dynamics::Compressor;

/// リミッターの音量の 1 (整数で足し引きする)。2 の 48 乗: 先読みのフレーム数だけ足しても、64 bit に収まる。
const ONE: u64 = 1 << 48;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上 1 以下の音量を、切り捨てて整数にするところ"
)]
fn quanta(gain: f64) -> u64 {
    if gain >= 1.0 {
        ONE
    } else {
        // 割り算とかけ算の丸めで天井を超えないように、1 つぶん小さくする。
        ((gain.max(0.0) * ONE as f64) as u64).saturating_sub(1)
    }
}

/// 音量の窓: 直近 `len` フレームの最小と平均。
#[derive(Debug)]
struct Window {
    /// 要る音量の、これから最小になりうるもの (入れたフレームの番号と)。古い順で、音量は増えていく。
    least: Box<[(u64, f64)]>,
    first: u64,
    last: u64,
    /// 平均する音量。
    steps: Box<[u64]>,
    sum: u64,
    /// 入れたフレームの数。
    count: u64,
}

impl Window {
    fn new(len: usize) -> Self {
        let mut window = Self {
            least: vec![(0, 1.0); len].into_boxed_slice(),
            first: 0,
            last: 0,
            steps: vec![ONE; len].into_boxed_slice(),
            sum: 0,
            count: 0,
        };
        window.clear();
        window
    }

    fn clear(&mut self) {
        (self.first, self.last, self.count) = (0, 0, 0);
        self.steps.fill(ONE);
        self.sum = self.whole();
    }

    const fn whole(&self) -> u64 {
        self.steps.len() as u64 * ONE
    }

    fn copy_from(&mut self, old: &Self) {
        self.least.copy_from_slice(&old.least);
        self.steps.copy_from_slice(&old.steps);
        (self.first, self.last) = (old.first, old.last);
        (self.sum, self.count) = (old.sum, old.count);
    }

    fn at(&self, number: u64) -> usize {
        usize::try_from(number % self.least.len().max(1) as u64).unwrap_or(0)
    }

    /// 要る音量 `need` を入れて、直近の最小。
    fn hold(&mut self, need: f64) -> f64 {
        while self.last > self.first {
            let newest = self.least.get(self.at(self.last - 1));
            if newest.is_some_and(|(_, gain)| *gain < need) {
                break;
            }
            self.last -= 1;
        }
        let oldest = self.least.get(self.at(self.first)).copied();
        let gone = |(number, _): (u64, f64)| number + self.least.len() as u64 <= self.count;
        if self.last > self.first && oldest.is_some_and(gone) {
            self.first += 1;
        }
        let place = self.at(self.last);
        if let Some(place) = self.least.get_mut(place) {
            *place = (self.count, need);
        }
        self.last += 1;
        let least = self.least.get(self.at(self.first));
        least.map_or(need, |(_, gain)| *gain)
    }

    /// 音量 `gain` を入れて、直近の平均。どれも 1 なら、ちょうど 1。
    fn average(&mut self, gain: f64) -> f64 {
        let place = self.at(self.count);
        let step = quanta(gain);
        if let Some(place) = self.steps.get_mut(place) {
            self.sum = self.sum + step - *place;
            *place = step;
        }
        self.count += 1;
        self.sum as f64 / self.whole() as f64
    }

    fn is_open(&self) -> bool {
        self.sum == self.whole()
    }
}

/// リリースの終わり: 1 までこれだけになったら、1 にする。
const OPEN: f64 = 1e-9;

#[derive(Debug)]
pub(super) struct Limiter {
    rate: SampleRate,
    line: Line,
    window: Window,
    /// リリースで戻っている途中の音量。
    released: f64,
    kept: Recent,
    shown: Recent,
    input: f64,
    ceiling: f64,
    release: f64,
}

impl Limiter {
    pub(super) fn new(rate: SampleRate) -> Self {
        let lookahead = lookahead_frames(rate);
        Self {
            rate,
            line: Line::new(lookahead),
            window: Window::new(usize::try_from(lookahead).unwrap_or(0) + 1),
            released: 1.0,
            kept: Recent::default(),
            shown: Recent::default(),
            input: 1.0,
            ceiling: 1.0,
            release: 0.0,
        }
    }

    /// いまの入力と天井で、`frame` を天井に収めるのに要る音量。
    fn need(&self, frame: &Frame) -> f64 {
        let loud = peak(frame) * self.input;
        if loud > self.ceiling {
            self.ceiling / loud
        } else {
            1.0
        }
    }

    /// リミッターを通さない音 `frame` (挿した・抜いている途中に混ざる) に、天井を割合 `share` だけ、その場で効かせる: 大きさは、
    /// 元の大きさから天井まで、`share` で動く。1 なら、ちょうど天井まで。
    pub(super) fn restrain_one(&self, share: f64, frame: &mut Frame) {
        let sound = finite(*frame);
        let loud = peak(&sound);
        if share <= 0.0 || loud <= self.ceiling {
            return;
        }
        let gain = 1.0 - share * (1.0 - self.ceiling / loud);
        *frame = sound.map(|x| x * gain);
        if share >= 1.0 {
            *frame = frame.map(|x| x.clamp(-self.ceiling, self.ceiling));
        }
    }

    pub(super) fn run(&mut self, gate: f64, buf: &mut [Frame]) {
        let (lookahead, shown) = (
            lookahead_frames(self.rate),
            self.rate.hz() / SHOWN_PER_SECOND,
        );
        for frame in buf {
            let now = finite(*frame);
            let dry = self.line.delayed(now, lookahead);
            *frame = dry;
            let mut lost = 0.0;
            if gate > 0.0 {
                let least = self.window.hold(self.need(&now));
                let rising = least + self.release * (self.released - least);
                self.released = if least >= 1.0 && rising > 1.0 - OPEN {
                    1.0
                } else {
                    rising.min(least)
                };
                // 窓は、入ったときの入力と天井で数えた。出ていくときの値でも収める。
                let gain = self.window.average(self.released).min(self.need(&dry));
                for (x, dry) in frame.iter_mut().zip(dry) {
                    // 掛け算の丸めでも、超えない。
                    let wet = (dry * self.input * gain).clamp(-self.ceiling, self.ceiling);
                    *x = if gate < 1.0 {
                        dry + gate * (wet - dry)
                    } else {
                        wet
                    };
                }
                let open = 1.0 + gate * (self.input - 1.0);
                lost = 1.0 - (1.0 + gate * (self.input * gain - 1.0)) / open;
            }
            self.shown.push(lost, shown);
            self.kept.push(peak(&now), lookahead);
            self.line.push_one(now);
        }
    }
}

impl Effect for Limiter {
    const BLENDS_ITSELF: bool = true;

    fn fresh(_tanks: &mut Tanks, _plan: &DevicePlan, rate: SampleRate) -> Self {
        Self::new(rate)
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, gate: f64, buf: &mut [Frame]) {
        self.run(gate, buf);
    }

    fn gliding(&self) -> bool {
        false
    }

    fn restart_clock(&mut self) {}

    fn restrain(&self, share: f64, buf: &mut [Frame]) {
        for frame in buf {
            self.restrain_one(share, frame);
        }
    }

    fn copy_from(&mut self, old: &Self) {
        self.line.copy_from(&old.line);
        self.window.copy_from(&old.window);
        self.released = old.released;
        self.kept = old.kept;
        self.shown = old.shown;
        (self.input, self.ceiling, self.release) = (old.input, old.ceiling, old.release);
    }

    fn clear(&mut self) {
        self.line.clear();
        self.shut();
        self.kept = Recent::default();
        self.shown = Recent::default();
    }

    fn shut(&mut self) {
        self.window.clear();
        self.released = 1.0;
    }

    fn tune(&mut self, _plan: &DevicePlan, values: Values<'_>, _rate: SampleRate) {
        let value = |param| values.get(param);
        self.input = db_to_gain(value(ParamId::LimInputDb));
        self.ceiling = db_to_gain(value(ParamId::LimCeilingDb));
        self.release = decay(value(ParamId::LimReleaseMs), f64::from(self.rate.hz()));
    }

    fn is_at_rest(&self) -> bool {
        self.line.is_quiet_for(lookahead_frames(self.rate))
    }

    fn reach(&self, shut: bool, input: f64) -> f64 {
        let loudest = self.kept.peak().max(input);
        if shut {
            loudest
        } else {
            (loudest * self.input * ROUNDING).min(self.ceiling)
        }
    }

    /// 小さな違いは、要る音量も動かす ([`Compressor::gain`])。
    fn gain(&self, shut: bool) -> f64 {
        if shut {
            1.0
        } else {
            2.0 * self.input
        }
    }

    fn rest(&mut self, frames: usize, shut: bool) {
        self.kept.rest(frames, lookahead_frames(self.rate));
        self.shown.rest(frames, self.rate.hz() / SHOWN_PER_SECOND);
        self.line.rest(frames);
        if !shut {
            // どれも 1 なので、入れても何も変わらない。数だけを進め、要る音量の列は、いちばん新しい 1 だけにする。
            self.window.count += frames as u64;
            let newest = self.window.count.saturating_sub(1);
            (self.window.first, self.window.last) = (0, 1);
            if let Some(place) = self.window.least.first_mut() {
                *place = (newest, 1.0);
            }
        }
    }

    fn reduction(&self) -> Option<f64> {
        Some(lost_db(self.shown.peak()))
    }

    fn is_still(&self, shut: bool) -> bool {
        self.is_at_rest() && (shut || (self.window.is_open() && self.released >= 1.0))
    }

    const HOLDS_CEILING: bool = true;

    fn latency(_settings: &DeviceSettings, rate: SampleRate) -> u32 {
        lookahead_frames(rate)
    }

    fn acts(param: ParamId) -> Option<Acts> {
        match param {
            ParamId::LimInputDb | ParamId::LimCeilingDb | ParamId::LimReleaseMs => {
                Some(Acts::Outside)
            }
            _ => None,
        }
    }

    no_history!();
    no_key!();
    no_sweep!();
}
