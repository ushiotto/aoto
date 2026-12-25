//! コンプレッサーとリミッター。
//!
//! ```text
//! 入力 ─┬─▶ 遅らせる (先読み + 鍵を待つぶん) ───────────────────────────────▶ × 音量 ─▶ 元の音と混ぜる
//!       └─▶ 鍵 (自分の入力か、ほかのトラック) ─▶ 切る ─▶ 大きさ ─▶ 下げる量 ─▶ アタック・リリース ─▲
//! ```
//!
//! # 遅れ
//!
//! どちらも、音をいつも [`LOOKAHEAD_MS`] だけ遅らせる。先読みの値は、鍵をどれだけ先に見るかだけを決める: 動かしても、
//! 切っても、音の時間は動かない。鍵のトラックの音が自分より遅く着くなら、そのぶんも遅らせて待つ ([`crate::route`] が決める)。
//!
//! # 下げる量の動き
//!
//! 下げる量は dB で持つ。鍵の大きさから決まる目標 ([`Curve::reduction`]) へ、2 段で向かう: 1 段めは、増えるときはすぐに、
//! 減るときはリリースで動く。2 段めは、アタックでならす。だから、鍵が急に大きくなれば、下げる量はアタックの時間で 63 % に着き、
//! 鍵が消えれば、(アタックがずっと短いかぎり) リリースの時間で 37 % まで戻る。音量が段になって飛ぶことはない。
//!
//! # リミッター
//!
//! 天井に収めるのに要る音量を 1 フレームずつ求め、先読みの長さの最小を取り、リリースで戻し、同じ長さで平均する。平均する値は
//! どれも、出てくるサンプルが要る音量を超えないので、**どのサンプルも天井を超えない**。平均は整数で足し引きする: 長く鳴らしても
//! 誤差が溜まらず、下げるもののない音は 1 ビットも変わらない。見るのはサンプルの大きさで、サンプルのあいだの山 (true peak) は見ない。
//!
//! # 止める・切る・頭出し
//!
//! 頭出しでは、下げる量はそのまま続く。止めたトラックの余韻が終わったところと、バイパスしきったところで、0 に戻る。

use aoto_core::{
    BandSwitch, CompressorSettings, Detector, Filter, LimiterSettings, ParamId, SampleRate,
    MAX_LOOKAHEAD_MS,
};

use super::delay::ROUNDING;
use super::{db_to_gain, finite, peak, DevicePlan, Frame, Smoothed, Svf};
use crate::route::{Line, Tap, SWITCH};

/// コンプレッサーとリミッターが、音をいつも遅らせる長さ (ms)。
pub(super) const LOOKAHEAD_MS: f32 = MAX_LOOKAHEAD_MS;

/// [`LOOKAHEAD_MS`] のフレーム数 (切り上げ)。10 分の 1 ms を単位に、整数で数える。
pub(super) const fn lookahead_frames(rate: SampleRate) -> u32 {
    (rate.hz() * 15).div_ceil(10_000)
}
const _: () = assert!(LOOKAHEAD_MS.to_bits() == 1.5f32.to_bits());

/// 二乗平均を取る時間 (ms)。
const RMS_MS: f64 = 10.0;
/// これより小さな下げる量 (dB) は、減っていくところで 0 にする。
const STILL_DB: f64 = 1e-4;
/// 二乗平均の、これより小さな値は 0 にする (-200 dB)。
const STILL_POWER: f64 = 1e-20;
/// 大きさの上限 (+300 dB)。二乗しても、無限大にならない。
const LOUDEST_KEY: f64 = 1e15;
/// 鍵を切るフィルターの、山のない (バターワースの) レゾナンス。
const FLAT: f64 = 0.298_9;
/// 画面に見せる下げた量を、これだけの長さ (1 秒の何分の 1) ずつ、2 つぶん覚える。
const SHOWN_PER_SECOND: u32 = 20;

/// `ms` で 1/e になる、1 フレームの倍率。
fn decay(ms: f64, rate: f64) -> f64 {
    (-1_000.0 / (ms * rate)).exp()
}

/// 直近のいちばん大きな値の上界。`each` フレームずつに分けて、いまの分と 1 つ前の分の最大を持つ。
#[derive(Debug, Clone, Copy, Default)]
struct Recent {
    now: f64,
    before: f64,
    filled: u32,
}

impl Recent {
    fn push(&mut self, value: f64, each: u32) {
        if self.filled >= each {
            *self = Self {
                now: 0.0,
                before: self.now,
                filled: 0,
            };
        }
        self.filled += 1;
        self.now = self.now.max(value);
    }

    /// 0 を `frames` 回入れたのと同じ。
    fn rest(&mut self, mut frames: usize, each: u32) {
        while frames > 0 {
            self.push(0.0, each);
            let left = usize::try_from(each.saturating_sub(self.filled)).unwrap_or(0);
            let run = left.min(frames - 1);
            self.filled += u32::try_from(run).unwrap_or(0);
            frames -= 1 + run;
        }
    }

    fn peak(&self) -> f64 {
        self.now.max(self.before)
    }
}

/// 鍵の大きさから、下げる量を決める曲線。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Curve {
    threshold_db: f64,
    /// しきい値を 1 dB 超えるごとに下げる量 (dB)。
    slope: f64,
    knee_db: f64,
}

impl Curve {
    pub(super) fn new(threshold_db: f64, ratio: f64, knee_db: f64) -> Self {
        Self {
            threshold_db,
            slope: 1.0 - 1.0 / ratio.max(1.0),
            knee_db: knee_db.max(0.0),
        }
    }

    /// 大きさ `level_db` の鍵で、下げる量 (dB。0 以上)。
    pub(super) fn reduction(&self, level_db: f64) -> f64 {
        let over = level_db - self.threshold_db;
        let half = self.knee_db / 2.0;
        if over <= -half {
            0.0
        } else if over < half {
            self.slope * (over + half).powi(2) / (2.0 * self.knee_db)
        } else {
            self.slope * over
        }
    }

    /// 下げ始める大きさ。
    fn start(&self) -> f64 {
        db_to_gain(self.threshold_db - self.knee_db / 2.0)
    }
}

/// コンプレッサーの、いまの値から作った計算。
#[derive(Debug, Clone, Copy)]
struct Settings {
    curve: Curve,
    /// 下げ始める大きさ (二乗平均なら、その二乗)。これより小さければ、対数を取らない。
    start: f64,
    attack: f64,
    release: f64,
    /// 二乗平均の、1 フレームの倍率。ピークなら `None`。
    rms: Option<f64>,
    link: f64,
    makeup: f64,
    mix: f64,
    /// 鍵を、音が出る何フレーム前まで見ないか。
    late: u32,
    cuts: [Option<Svf>; 2],
}

#[derive(Debug)]
pub(super) struct Compressor {
    rate: SampleRate,
    /// 入ってきた音。`tap` が、出す位置。
    line: Line,
    tap: Tap,
    /// 先読みする前の鍵。
    key: Line,
    /// ほかのトラックを鍵にしている割合。
    external: Smoothed,
    /// 鍵のローカットとハイカットの積分器。
    cut: [[Frame; 2]; 2],
    power: Frame,
    /// 1 段め (リリース) と 2 段め (アタック) の、下げる量 (dB)。
    released: Frame,
    held: Frame,
    /// `line` に残っている音の大きさの上界。
    kept: Recent,
    /// 画面に見せる、下げた量。
    shown: Recent,
    now: Settings,
}

impl Compressor {
    pub(super) fn new(plan: &DevicePlan, rate: SampleRate) -> Self {
        let lookahead = lookahead_frames(rate);
        Self {
            rate,
            line: Line::new(plan.delay.max(lookahead)),
            tap: Tap::at(plan.delay),
            key: Line::new(lookahead),
            external: Smoothed::at(share(plan)),
            cut: [[[0.0; 2]; 2]; 2],
            power: [0.0; 2],
            released: [0.0; 2],
            held: [0.0; 2],
            kept: Recent::default(),
            shown: Recent::default(),
            now: Settings {
                curve: Curve::new(0.0, 1.0, 0.0),
                start: 1.0,
                attack: 0.0,
                release: 0.0,
                rms: None,
                link: 1.0,
                makeup: 1.0,
                mix: 1.0,
                late: 0,
                cuts: [None; 2],
            },
        }
    }

    pub(super) fn clear(&mut self) {
        self.line.clear();
        self.tap.settle();
        self.external.arrive();
        self.kept = Recent::default();
        self.shut();
        self.shown = Recent::default();
    }

    /// バイパスし終わった: 鍵の側をまっさらに戻す。遅らせている音は残る。
    pub(super) fn shut(&mut self) {
        self.key.clear();
        self.cut = [[[0.0; 2]; 2]; 2];
        self.power = [0.0; 2];
        self.released = [0.0; 2];
        self.held = [0.0; 2];
    }

    /// 前の計画の、同じデバイスの中身を受け取った (`fresh` は、この計画が持ってきた、まっさらなもの): 線が短ければ、長いほうに移す。
    pub(super) fn grow(&mut self, fresh: &mut Self) {
        if fresh.line.is_longer_than(&self.line) {
            let needed = self.tap.longest();
            fresh.line.follow(&mut self.line, needed);
            std::mem::swap(&mut self.line, &mut fresh.line);
        }
    }

    /// `old` の写しにする。`old` もそのまま鳴る。前の並びからつなぐので、遅らせる長さは、向かう途中なしで変わる。
    pub(super) fn copy_from(&mut self, old: &Self) {
        self.line.copy_from(&old.line);
        self.key.copy_from(&old.key);
        self.external = old.external;
        self.cut = old.cut;
        self.power = old.power;
        self.released = old.released;
        self.held = old.held;
        self.kept = old.kept;
        self.shown = old.shown;
        self.now = old.now;
    }

    pub(super) fn tune(
        &mut self,
        settings: &CompressorSettings,
        value: impl Fn(ParamId) -> f64,
        plan: &DevicePlan,
    ) {
        let rate = f64::from(self.rate.hz());
        let curve = Curve::new(
            value(ParamId::CompThresholdDb),
            value(ParamId::CompRatio),
            value(ParamId::CompKneeDb),
        );
        let rms = settings.comp_detector == Detector::Rms;
        let cut = |on: BandSwitch, kind, hz| {
            let on = (on == BandSwitch::Enabled).then_some(());
            on.and_then(|()| Svf::new(kind, value(hz), FLAT, rate))
        };
        self.now = Settings {
            curve,
            start: if rms {
                curve.start().powi(2)
            } else {
                curve.start()
            },
            attack: decay(f64::from(settings.comp_attack_ms), rate),
            release: decay(f64::from(settings.comp_release_ms), rate),
            rms: rms.then(|| decay(RMS_MS, rate)),
            link: value(ParamId::CompLink),
            makeup: db_to_gain(value(ParamId::CompMakeupDb)),
            mix: value(ParamId::CompMix),
            late: lookahead_frames(self.rate).saturating_sub(early(settings, self.rate)),
            cuts: [
                cut(
                    settings.comp_key_low_cut,
                    Filter::Highpass,
                    ParamId::CompKeyLowCutHz,
                ),
                cut(
                    settings.comp_key_high_cut,
                    Filter::Lowpass,
                    ParamId::CompKeyHighCutHz,
                ),
            ],
        };
        for (cut, state) in self.now.cuts.iter().zip(&mut self.cut) {
            if cut.is_none() {
                *state = [[0.0; 2]; 2];
            }
        }
        self.tap.aim(plan.delay);
        let share = share(plan);
        if share > 0.0 {
            self.external.aim(share, SWITCH.frames(self.rate));
        } else {
            // 前の鍵の音は、もう来ない。
            self.external.snap(share);
        }
    }

    /// 音の時間を、つなぎ替えている途中か。
    pub(super) fn gliding(&self) -> bool {
        self.tap.moving() || self.external.ramping()
    }

    /// 0 を入れれば、ちょうど 0 が出るか。
    pub(super) fn is_at_rest(&self) -> bool {
        self.line.is_quiet_for(self.tap.longest())
    }

    /// 鍵の側も、もう動かないか (鍵にも 0 が入り続けるとして)。
    pub(super) fn is_still(&self, shut: bool) -> bool {
        let zero = |frame: &Frame| frame.iter().all(|x| x.to_bits() == 0);
        let calm = zero(&self.held)
            && zero(&self.released)
            && zero(&self.power)
            && self.cut.iter().flatten().all(zero)
            && self.key.is_quiet_for(lookahead_frames(self.rate));
        self.is_at_rest() && !self.gliding() && (shut || calm)
    }

    /// もう動かないもの ([`Self::is_still`]) に、0 を `frames` フレーム通したのと同じにする。
    pub(super) fn rest(&mut self, frames: usize, shut: bool) {
        self.kept.rest(frames, self.tap.longest());
        self.shown.rest(frames, self.shown_each());
        self.line.rest(frames);
        if !shut {
            self.key.rest(frames);
        }
    }

    fn shown_each(&self) -> u32 {
        self.rate.hz() / SHOWN_PER_SECOND
    }

    /// 直近に、いちばん大きく下げた量 (dB)。
    pub(super) fn reduction(&self) -> f64 {
        self.shown.peak()
    }

    pub(super) fn reach(&self, shut: bool, input: f64) -> f64 {
        let loudest = self.kept.peak().max(input);
        if shut {
            return loudest;
        }
        loudest * (1.0 + self.now.mix * (self.now.makeup - 1.0)) * ROUNDING
    }

    /// 小さな違いは、鍵の大きさも動かす: 下げる量が動くぶんで、多くても倍になる。
    pub(super) fn gain(&self, shut: bool) -> f64 {
        if shut {
            1.0
        } else {
            2.0 * (1.0 + self.now.mix * (self.now.makeup - 1.0))
        }
    }

    /// 鍵の 1 フレームから、左右の下げる量 (dB)。
    fn detect(&mut self, now: &Settings, mut key: Frame) -> Frame {
        for (cut, state) in now.cuts.iter().zip(&mut self.cut) {
            if let Some(cut) = cut {
                let [one, two] = state;
                cut.run(one, two, std::slice::from_mut(&mut key));
            }
        }
        let level = key.map(|x| x.abs().min(LOUDEST_KEY));
        let level = if let Some(keep) = now.rms {
            for (power, x) in self.power.iter_mut().zip(level) {
                *power = x * x + keep * (*power - x * x);
                if x <= 0.0 && *power < STILL_POWER {
                    *power = 0.0;
                }
            }
            self.power
        } else {
            self.power = [0.0; 2];
            level
        };
        let to_db = if now.rms.is_some() { 10.0 } else { 20.0 };
        let own = level.map(|level| {
            if level <= now.start {
                0.0
            } else {
                now.curve.reduction(to_db * level.log10())
            }
        });
        let loud = peak(&own);
        let target = own.map(|own| own + now.link * (loud - own));
        let stages = self.released.iter_mut().zip(&mut self.held);
        for ((released, held), target) in stages.zip(target) {
            *released = target.max(target + now.release * (*released - target));
            if target <= 0.0 && *released < STILL_DB {
                *released = 0.0;
            }
            *held = *released + now.attack * (*held - *released);
            if *released <= 0.0 && *held < STILL_DB {
                *held = 0.0;
            }
        }
        self.held
    }

    /// `cue` は、鍵のトラックの音 (`buf` と同じフレームから)。なければ無音。
    pub(super) fn run(&mut self, cue: &[Frame], gate: f64, buf: &mut [Frame]) {
        let now = self.now;
        let (lookahead, shown) = (lookahead_frames(self.rate), self.shown_each());
        for (index, frame) in buf.iter_mut().enumerate() {
            let input = finite(*frame);
            let dry = self.tap.next(&self.line, input, self.rate);
            if gate > 0.0 {
                // 鍵を待って遅らせているぶんは、自分の入力を鍵にするときも遅らせる。
                self.external.advance();
                let share = self.external.current();
                let mut key = [0.0; 2];
                if share < 1.0 {
                    let wait = self.tap.longest().saturating_sub(lookahead);
                    key = self.line.delayed(input, wait).map(|x| x * (1.0 - share));
                }
                if share > 0.0 {
                    let cue = finite(cue.get(index).copied().unwrap_or_default());
                    key = [key[0] + share * cue[0], key[1] + share * cue[1]];
                }
                let heard = self.key.delayed(key, now.late);
                self.key.push_one(key);
                let down = self.detect(&now, heard);
                self.shown.push(peak(&down) * gate, shown);
                let [left, right] = down;
                let left = lower(left);
                let gains = [
                    left,
                    if down[0].to_bits() == down[1].to_bits() {
                        left
                    } else {
                        lower(right)
                    },
                ];
                let share = gate * now.mix;
                for ((x, dry), gain) in frame.iter_mut().zip(dry).zip(gains) {
                    *x = dry * (1.0 + share * (gain * now.makeup - 1.0));
                }
            } else {
                self.external.advance();
                self.shown.push(0.0, shown);
                *frame = dry;
            }
            self.kept.push(peak(&input), self.tap.longest());
            self.line.push_one(input);
        }
    }
}

fn lower(down_db: f64) -> f64 {
    if down_db > 0.0 {
        db_to_gain(-down_db)
    } else {
        1.0
    }
}

/// ほかのトラックを鍵にしているか。
fn share(plan: &DevicePlan) -> f32 {
    if plan.settings.key().is_some() {
        1.0
    } else {
        0.0
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上 1.5 ms 以下 (表の範囲) のフレーム数"
)]
fn early(settings: &CompressorSettings, rate: SampleRate) -> u32 {
    let frames = f64::from(settings.comp_lookahead_ms) * f64::from(rate.hz()) / 1_000.0;
    frames.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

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

    pub(super) fn clear(&mut self) {
        self.line.clear();
        self.shut();
        self.kept = Recent::default();
        self.shown = Recent::default();
    }

    pub(super) fn shut(&mut self) {
        self.window.clear();
        self.released = 1.0;
    }

    pub(super) fn copy_from(&mut self, old: &Self) {
        self.line.copy_from(&old.line);
        self.window.copy_from(&old.window);
        self.released = old.released;
        self.kept = old.kept;
        self.shown = old.shown;
        (self.input, self.ceiling, self.release) = (old.input, old.ceiling, old.release);
    }

    pub(super) fn tune(&mut self, settings: &LimiterSettings, value: impl Fn(ParamId) -> f64) {
        self.input = db_to_gain(value(ParamId::LimInputDb));
        self.ceiling = db_to_gain(value(ParamId::LimCeilingDb));
        self.release = decay(
            f64::from(settings.lim_release_ms),
            f64::from(self.rate.hz()),
        );
    }

    pub(super) fn is_at_rest(&self) -> bool {
        self.line.is_quiet_for(lookahead_frames(self.rate))
    }

    pub(super) fn is_still(&self, shut: bool) -> bool {
        self.is_at_rest() && (shut || (self.window.is_open() && self.released >= 1.0))
    }

    pub(super) fn rest(&mut self, frames: usize, shut: bool) {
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

    pub(super) fn reduction(&self) -> f64 {
        self.shown.peak()
    }

    pub(super) fn reach(&self, shut: bool, input: f64) -> f64 {
        let loudest = self.kept.peak().max(input);
        if shut {
            loudest
        } else {
            (loudest * self.input * ROUNDING).min(self.ceiling)
        }
    }

    /// 小さな違いは、要る音量も動かす ([`Compressor::gain`])。
    pub(super) fn gain(&self, shut: bool) -> f64 {
        if shut {
            1.0
        } else {
            2.0 * self.input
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
            let mut down = 0.0;
            if gate > 0.0 {
                let loud = peak(&now) * self.input;
                let need = if loud > self.ceiling {
                    self.ceiling / loud
                } else {
                    1.0
                };
                let least = self.window.hold(need);
                let rising = least + self.release * (self.released - least);
                self.released = if least >= 1.0 && rising > 1.0 - OPEN {
                    1.0
                } else {
                    rising.min(least)
                };
                let gain = self.window.average(self.released);
                for (x, dry) in frame.iter_mut().zip(dry) {
                    let wet = dry * self.input * gain;
                    *x = if gate < 1.0 {
                        dry + gate * (wet - dry)
                    } else {
                        wet
                    };
                }
                if gain < 1.0 {
                    down = -20.0 * gain.max(f64::MIN_POSITIVE).log10() * gate;
                }
            }
            self.shown.push(down, shown);
            self.kept.push(peak(&now), lookahead);
            self.line.push_one(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use aoto_core::{DeviceKind, DeviceSettings, ParamValue};
    use proptest::prelude::*;

    use super::super::tests::{id, Rig};
    use super::super::{fold, Unit};
    use super::*;

    const RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];

    fn device(kind: DeviceKind, values: &[(ParamId, ParamValue)]) -> DevicePlan {
        let mut settings = DeviceSettings::default_of(kind);
        for (param, value) in values {
            settings.set(*param, *value).expect("in range");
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

    fn compressor(values: &[(ParamId, f32)]) -> DevicePlan {
        let values: Vec<_> = values
            .iter()
            .map(|(param, value)| (*param, ParamValue::Number(*value)))
            .collect();
        device(DeviceKind::Compressor, &values)
    }

    fn limiter(values: &[(ParamId, f32)]) -> DevicePlan {
        DevicePlan {
            settings: {
                let mut settings = DeviceSettings::default_of(DeviceKind::Limiter);
                for (param, value) in values {
                    settings
                        .set(*param, ParamValue::Number(*value))
                        .expect("in range");
                }
                settings
            },
            ..compressor(&[])
        }
    }

    fn run(rig: &mut Rig, plan: DevicePlan, mut sound: Vec<Frame>) -> Vec<Frame> {
        rig.settle(&[plan]);
        rig.process(&mut sound);
        sound
    }

    fn db(gain: f64) -> f64 {
        20.0 * gain.log10()
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "テストの、正の短い時間"
    )]
    fn frames(ms: f64, rate: u32) -> usize {
        (ms * f64::from(rate) / 1_000.0).round() as usize
    }

    fn late(rate: u32) -> usize {
        lookahead_frames(SampleRate::clamped(rate)) as usize
    }

    /// 1.5 ms (切り上げ)。
    #[test]
    fn the_lookahead_is_one_and_a_half_milliseconds() {
        assert_eq!(RATES.map(late), [67, 72, 133, 144, 288]);
    }

    /// 落ち着いたあとの音量は、教科書の式 (Giannoulis ほか, 2012) のとおり: しきい値・レシオ・ニー・メイクアップ・割合。
    #[test]
    fn the_settled_gain_follows_the_transfer_curve() {
        let expected = |x: f64, t: f64, r: f64, w: f64| {
            if 2.0 * (x - t) < -w {
                x
            } else if 2.0 * (x - t).abs() <= w && w > 0.0 {
                x + (1.0 / r - 1.0) * (x - t + w / 2.0).powi(2) / (2.0 * w)
            } else {
                t + (x - t) / r
            }
        };
        // 手で書いた点: -20 dB・4:1 に -8 dB を入れると、12 dB の超過が 3 dB になる。
        assert!((expected(-8.0, -20.0, 4.0, 0.0) - -17.0).abs() < 1e-12);
        for (threshold, ratio, knee) in [
            (-20.0f32, 4.0f32, 0.0f32),
            (-20.0, 4.0, 12.0),
            (-60.0, 100.0, 24.0),
            (0.0, 2.0, 6.0),
            (-30.0, 1.0, 10.0),
        ] {
            let plan = compressor(&[
                (ParamId::CompThresholdDb, threshold),
                (ParamId::CompRatio, ratio),
                (ParamId::CompKneeDb, knee),
                (ParamId::CompAttackMs, 0.05),
                (ParamId::CompReleaseMs, 1.0),
            ]);
            for level in (-70..=12).step_by(2).map(f64::from) {
                let x = db_to_gain(level);
                let heard = run(&mut Rig::new(48_000), plan, vec![[x, -x]; 3_000]);
                let [left, right] = heard[2_999];
                let wanted = expected(
                    level,
                    f64::from(threshold),
                    f64::from(ratio),
                    f64::from(knee),
                );
                assert!(
                    (db(left) - wanted).abs() < 1e-6 && left.to_bits() == (-right).to_bits(),
                    "{threshold} {ratio} {knee} {level}: {} ({wanted})",
                    db(left)
                );
            }
        }
        // 並列: 元の音の 4 分の 3 と、12 dB 下げて 6 dB 上げた音の 4 分の 1。
        let plan = compressor(&[
            (ParamId::CompThresholdDb, -16.0),
            (ParamId::CompRatio, 4.0),
            (ParamId::CompKneeDb, 0.0),
            (ParamId::CompMakeupDb, 6.0),
            (ParamId::CompMix, 0.25),
        ]);
        let heard = run(&mut Rig::new(48_000), plan, vec![[1.0; 2]; 48_000]);
        let wanted = 0.75 + 0.25 * db_to_gain(-6.0);
        assert!((heard[47_999][0] - wanted).abs() < 1e-6);
    }

    /// 鍵が急に大きくなると、下げる量はアタックの時間で 63.2 %、小さくなると、リリースの時間で 36.8 % になる。どのレートでも。
    #[test]
    fn the_attack_and_the_release_take_the_time_they_say_at_every_rate() {
        for rate in RATES {
            let frames = |ms: f64| frames(ms, rate);
            for (attack, release) in [(1.0f32, 50.0f32), (30.0, 1_000.0), (0.5, 5.0)] {
                let plan = compressor(&[
                    (ParamId::CompThresholdDb, -30.0),
                    (ParamId::CompRatio, 2.0),
                    (ParamId::CompKneeDb, 0.0),
                    (ParamId::CompAttackMs, attack),
                    (ParamId::CompReleaseMs, release),
                ]);
                // しきい値より下 → 30 dB 超える (15 dB 下げる)。鍵を先に見ないので、下げる量は、出てくる音と同じ時刻で動く。
                let soft = db_to_gain(-50.0);
                let (lead, loud) = (late(rate), frames(f64::from(attack) * 12.0));
                let mut sound = vec![[soft; 2]; lead];
                sound.extend(vec![[1.0; 2]; loud]);
                sound.extend(vec![[soft; 2]; frames(f64::from(release)) + lead + 10]);
                let input = sound.clone();
                let heard = run(&mut Rig::new(rate), plan, sound);
                let down = |at: usize| -db(heard[at + lead][0] / input[at][0]);
                let share = down(lead + frames(f64::from(attack)) - 1) / 15.0;
                assert!(
                    (share - 0.632).abs() < 0.01,
                    "{rate} attack {attack}: {share}"
                );
                let top = down(lead + loud - 1);
                assert!((top - 15.0).abs() < 0.001, "{top}");
                let share = down(lead + loud + frames(f64::from(release)) - 1) / 15.0;
                // リリースは、アタックのならしのぶんだけ遅れる。
                let lag = f64::from(attack / release);
                let wanted = 0.368 * (1.0 + 1.2 * lag);
                assert!(
                    (share - wanted).abs() < 0.01 + 0.4 * lag,
                    "{rate} release {release}: {share} {wanted}"
                );
            }
        }
    }

    /// 先読みは、下げ始める時刻だけを早める。音の時刻は、どの値でも、切っても、割合が 0 でも同じ。
    #[test]
    fn the_lookahead_moves_the_reduction_and_never_the_sound() {
        let rate = 48_000;
        let mut sound = vec![[0.01; 2]; 400];
        sound.extend(vec![[1.0; 2]; 400]);
        let start = |lookahead: f32| {
            let plan = compressor(&[
                (ParamId::CompThresholdDb, -20.0),
                (ParamId::CompAttackMs, 0.05),
                (ParamId::CompLookaheadMs, lookahead),
            ]);
            let heard = run(&mut Rig::new(rate), plan, sound.clone());
            let edge = heard
                .windows(2)
                .position(|two| two[1][0] > 10.0 * two[0][0].max(0.001));
            assert_eq!(edge, Some(399 + 72), "音の時刻");
            let first = heard.iter().position(|x| x[0] > 0.0 && x[0] < 0.009_99);
            first.unwrap_or(400 + 72)
        };
        // 超えたフレームから下げ始める (先読みなし) か、ちょうど先読みのぶん早く。
        assert_eq!(start(0.0), 472);
        assert_eq!(start(0.5), 472 - 24);
        assert_eq!(start(1.5), 472 - 72);
        for plan in [
            compressor(&[(ParamId::CompMix, 0.0), (ParamId::CompThresholdDb, -60.0)]),
            DevicePlan {
                bypassed: true,
                ..compressor(&[(ParamId::CompThresholdDb, -60.0)])
            },
            DevicePlan {
                bypassed: true,
                ..limiter(&[(ParamId::LimInputDb, 30.0)])
            },
            limiter(&[]),
        ] {
            let heard = run(&mut Rig::new(rate), plan, sound.clone());
            assert_eq!(heard[72..], sound[..sound.len() - 72]);
            assert_eq!(heard[..72], [[0.0; 2]; 72]);
        }
    }

    /// 深く下げているところでバイパスし、しきい値より小さな音で戻すと、前の下げ方は残っていない。
    #[test]
    fn a_bypass_forgets_how_far_it_was_down() {
        for on in [
            compressor(&[
                (ParamId::CompThresholdDb, -20.0),
                (ParamId::CompReleaseMs, 2_500.0),
            ]),
            limiter(&[
                (ParamId::LimCeilingDb, -20.0),
                (ParamId::LimReleaseMs, 1_000.0),
            ]),
        ] {
            let off = DevicePlan {
                bypassed: true,
                ..on
            };
            let mut rig = Rig::new(48_000);
            let loud = run(&mut rig, on, vec![[1.0; 2]; 9_600]);
            assert!(loud[9_599][0] < 0.5);
            run(&mut rig, off, vec![[0.01; 2]; 1_000]);
            let back = run(&mut rig, on, vec![[0.01; 2]; 1_000]);
            assert_eq!(back, vec![[0.01; 2]; 1_000]);
        }
    }

    /// 鳴っている音に鍵を替えても、その大きさは 5 ms かけて入る: いちばん速いアタックでも、音量は段にならない。
    #[test]
    fn a_new_key_fades_in() {
        let own = compressor(&[
            (ParamId::CompThresholdDb, -20.0),
            (ParamId::CompRatio, 100.0),
            (ParamId::CompAttackMs, 0.05),
        ]);
        let mut keyed = own;
        let DeviceSettings::Compressor { key, .. } = &mut keyed.settings else {
            panic!("a compressor");
        };
        *key = Some(aoto_core::Session::demo().project().tracks[0].id);
        let rate = SampleRate::clamped(48_000);
        let mut unit = Compressor::new(&own, rate);
        let mut play = |plan: &DevicePlan| {
            let DeviceSettings::Compressor { compressor, .. } = &plan.settings else {
                panic!("a compressor");
            };
            let value = |param| match plan.settings.get(param) {
                Some(ParamValue::Number(value)) => f64::from(value),
                other => panic!("{param:?}: {other:?}"),
            };
            unit.tune(compressor, value, plan);
            let mut sound = vec![[0.05; 2]; 1_000];
            unit.run(&vec![[1.0; 2]; 1_000], 1.0, &mut sound);
            sound
        };
        assert_eq!(play(&own)[999], [0.05; 2]);
        let heard = play(&keyed);
        assert!((db(heard[999][0] / 0.05) + 19.8).abs() < 0.1);
        // 鍵 (0.05 から 1 へ、240 フレーム) がニーの下の端 (-23 dB) を超えるのは、先読みしないぶんの 72 フレームと、5 フレームのあと。
        assert!(heard[..77].iter().all(|x| x[0] >= 0.05 * (1.0 - 1e-12)));
        for two in heard.windows(2) {
            assert!(db(two[0][0] / two[1][0]) < 0.5, "{two:?}");
        }
    }

    /// 二乗平均は、正弦波をピークより 3 dB 小さく測る。
    #[test]
    fn the_rms_detector_reads_a_sine_three_decibels_lower() {
        let sine: Vec<Frame> = (0..96_000)
            .map(|n| [(TAU * 1_000.0 * f64::from(n) / 48_000.0).sin(); 2])
            .collect();
        let deepest = |detector| {
            let plan = device(
                DeviceKind::Compressor,
                &[
                    (ParamId::CompThresholdDb, (-20.0).into()),
                    (ParamId::CompRatio, 2.0.into()),
                    (ParamId::CompKneeDb, 0.0.into()),
                    (ParamId::CompDetector, ParamValue::Detector(detector)),
                    (ParamId::CompAttackMs, 1.0.into()),
                    (ParamId::CompReleaseMs, 2_500.0.into()),
                ],
            );
            let heard = run(&mut Rig::new(48_000), plan, sine.clone());
            -db(heard[90_000..].iter().fold(0.0, |top, x| x[0].max(top)))
        };
        let (peak, rms) = (deepest(Detector::Peak), deepest(Detector::Rms));
        assert!((peak - 10.0).abs() < 0.05, "{peak}");
        assert!((peak - rms - 1.505).abs() < 0.05, "{peak} {rms}");
    }

    /// つながり 1 では、片側だけが大きくても左右を同じだけ下げる (音像が動かない)。0 では、静かな側に 1 ビットも触らない。
    #[test]
    fn the_link_keeps_the_image_or_leaves_the_quiet_side_alone() {
        let settled = |link: f32| {
            let plan = compressor(&[
                (ParamId::CompThresholdDb, -20.0),
                (ParamId::CompKneeDb, 0.0),
                (ParamId::CompLink, link),
            ]);
            run(&mut Rig::new(48_000), plan, vec![[1.0, 0.05]; 20_000])[19_999]
        };
        let [left, right] = settled(1.0);
        assert!((db(left) - -15.0).abs() < 1e-3 && (db(right / 0.05) - -15.0).abs() < 1e-3);
        let [left, right] = settled(0.0);
        assert!((db(left) - -15.0).abs() < 1e-3);
        assert_eq!(right.to_bits(), 0.05f64.to_bits());
        assert!((db(settled(0.5)[1] / 0.05) - -7.5).abs() < 1e-3);
    }

    /// 鍵のフィルターは、測る音だけを切る: 切った帯域の音では下がらず、通る音は変わらない。
    #[test]
    fn the_key_filters_shape_only_what_is_measured() {
        let sine = |hz: f64| -> Vec<Frame> {
            let at = move |n| [0.5 * (TAU * hz * f64::from(n) / 48_000.0).sin(); 2];
            (0..48_000).map(at).collect()
        };
        let down = |hz: f64, cut: Option<ParamId>| {
            let mut values = vec![
                (ParamId::CompThresholdDb, (-20.0).into()),
                (ParamId::CompKeyLowCutHz, 1_000.0.into()),
                (ParamId::CompKeyHighCutHz, 1_000.0.into()),
            ];
            values.extend(cut.map(|cut| (cut, BandSwitch::Enabled.into())));
            let sound = sine(hz);
            let heard = run(
                &mut Rig::new(48_000),
                device(DeviceKind::Compressor, &values),
                sound.clone(),
            );
            let top = |sound: &[Frame]| sound[24_000..].iter().fold(0.0, |a: f64, x| a.max(x[0]));
            -db(top(&heard) / top(&sound))
        };
        assert!(down(60.0, None) > 8.0 && down(12_000.0, None) > 8.0);
        assert!(down(60.0, Some(ParamId::CompKeyLowCut)) < 1e-9);
        assert!(down(12_000.0, Some(ParamId::CompKeyHighCut)) < 1e-9);
        assert!(down(12_000.0, Some(ParamId::CompKeyLowCut)) > 8.0);
        // -3 dB の周波数で 3 dB 小さく測る (ニーなしなら、下げる量は 3 dB の 4 分の 3 だけ減る)。
        let lost = down(1_000.0, None) - down(1_000.0, Some(ParamId::CompKeyLowCut));
        assert!((lost - 3.01 * 0.75).abs() < 0.05, "{lost}");
    }

    /// どの値を端から端へ動かしても、効いている音量は段にならない: 一定の音を入れて、隣のフレームとの違いを見る。
    #[test]
    fn no_parameter_moves_the_gain_in_a_step() {
        let ends = |param: ParamId| match param.descriptor().range {
            aoto_core::Range::Number { min, max, .. } => {
                [ParamValue::Number(min), ParamValue::Number(max)]
            }
            aoto_core::Range::Choice { choices } => [choices[0], choices[choices.len() - 1]],
        };
        for kind in [DeviceKind::Compressor, DeviceKind::Limiter] {
            for param in kind.params() {
                let [low, high] = ends(*param);
                let base = match kind {
                    DeviceKind::Compressor => vec![
                        (ParamId::CompThresholdDb, (-30.0).into()),
                        (ParamId::CompAttackMs, 1.0.into()),
                    ],
                    _ => vec![(ParamId::LimInputDb, 6.0.into())],
                };
                let mut rig = Rig::new(48_000);
                let mut heard = Vec::new();
                for value in [low, high, low, high] {
                    let mut values = base.clone();
                    values.push((*param, value));
                    if *param == ParamId::CompAttackMs {
                        values.remove(1);
                    }
                    heard.extend(run(
                        &mut rig,
                        device(kind, &values),
                        vec![[0.7, 0.3]; 5_000],
                    ));
                }
                // 36 dB を 5 ms で動く傾きの 1 フレーム (0.15 dB) と、1 ms のアタックで 27 dB 下げ始める 1 フレーム (0.56 dB)。
                for (at, two) in heard.windows(2).enumerate().skip(400) {
                    for side in 0..2 {
                        let step = db(two[1][side] / two[0][side]).abs();
                        assert!(step < 0.8, "{param:?} {at}: {step} dB");
                    }
                }
            }
        }
    }

    /// 数でない値・無限大・とても大きな値は、その場で終わる: 次の音は、何もなかったように出る。
    #[test]
    fn broken_input_does_not_stay_in_the_envelope() {
        for plan in [
            compressor(&[(ParamId::CompReleaseMs, 1.0)]),
            device(
                DeviceKind::Compressor,
                &[
                    (ParamId::CompDetector, ParamValue::Detector(Detector::Rms)),
                    (ParamId::CompKeyLowCut, BandSwitch::Enabled.into()),
                    (ParamId::CompReleaseMs, 1.0.into()),
                ],
            ),
            limiter(&[(ParamId::LimReleaseMs, 1.0)]),
        ] {
            let mut rig = Rig::new(48_000);
            let bad = vec![
                [f64::NAN, 1.0],
                [f64::INFINITY, f64::NEG_INFINITY],
                [1e200, -1e200],
                [f64::MIN_POSITIVE / 2.0, 0.0],
            ];
            let heard = run(&mut rig, plan, bad);
            assert!(heard.as_flattened().iter().all(|x| x.is_finite()));
            run(&mut rig, plan, vec![[0.0; 2]; 96_000]);
            let heard = run(&mut rig, plan, vec![[0.01; 2]; 1_000]);
            assert!(heard.as_flattened().iter().all(|x| x.is_finite()));
            assert_eq!(heard[999], [0.01; 2]);
        }
    }

    /// 無音のあと、下げる量も、鍵のフィルターも、二乗平均も、ちょうど 0 に戻る (非正規化数で残り続けない)。
    #[test]
    fn every_state_settles_to_exactly_zero_in_silence() {
        for detector in Detector::ALL {
            let plan = device(
                DeviceKind::Compressor,
                &[
                    (ParamId::CompThresholdDb, (-60.0).into()),
                    (ParamId::CompDetector, ParamValue::Detector(detector)),
                    (ParamId::CompKeyLowCut, BandSwitch::Enabled.into()),
                    (ParamId::CompKeyHighCut, BandSwitch::Enabled.into()),
                ],
            );
            let mut rig = Rig::new(48_000);
            run(&mut rig, plan, vec![[1.0; 2]; 2_000]);
            assert!(!still(&rig));
            run(&mut rig, plan, vec![[0.0; 2]; 192_000]);
            assert!(still(&rig), "{detector:?}");
        }
        let mut rig = Rig::new(48_000);
        let plan = limiter(&[(ParamId::LimInputDb, 24.0)]);
        run(&mut rig, plan, vec![[1.0; 2]; 2_000]);
        assert!(!still(&rig));
        run(&mut rig, plan, vec![[0.0; 2]; 192_000]);
        assert!(still(&rig));
    }

    fn still(rig: &Rig) -> bool {
        rig.chain.slots.iter().all(|slot| slot.unit.is_still(false))
    }

    /// 天井を超えない音は、遅れるだけで、1 ビットも変わらない。長く下げたあとでも。
    #[test]
    fn the_limiter_is_transparent_until_something_exceeds_the_ceiling() {
        let quiet: Vec<Frame> = (0..5_000)
            .map(|n| [(f64::from(n) * 0.37).sin(), (f64::from(n) * 0.11).cos()])
            .collect();
        let mut rig = Rig::new(48_000);
        let plan = limiter(&[(ParamId::LimReleaseMs, 5.0)]);
        for _ in 0..40 {
            let loud: Vec<Frame> = quiet.iter().map(|x| x.map(|x| x * 7.3)).collect();
            run(&mut rig, plan, loud);
        }
        run(&mut rig, plan, vec![[0.0; 2]; 48_000]);
        let heard = run(&mut rig, plan, quiet.clone());
        assert_eq!(heard[72..], quiet[..5_000 - 72]);
    }

    /// 1 サンプルの山も天井に収まり、左右の比は変わらず、下げた量はリリースの時間で戻る。
    #[test]
    fn the_limiter_catches_a_single_sample_and_lets_go_in_the_time_it_says() {
        for rate in RATES {
            let lead = late(rate);
            let release = frames(50.0, rate);
            let mut sound = vec![[0.5, 0.25]; 2 * release + 4 * lead];
            sound[2 * lead] = [4.0, -2.0];
            let plan = limiter(&[(ParamId::LimReleaseMs, 50.0)]);
            let heard = run(&mut Rig::new(rate), plan, sound);
            let [left, right] = heard[3 * lead];
            assert!(left <= 1.0 && left > 1.0 - 1e-9, "{left}");
            assert!((right + left / 2.0).abs() < 1e-12);
            let share = |at: usize| (0.5 - heard[at][0]) / (0.5 - heard[3 * lead][0] / 8.0);
            // 山が窓を出てから (平均の半分のところを 0 として) リリースの時間。
            let share = share(3 * lead + lead / 2 + release);
            assert!((share - 0.368).abs() < 0.01, "{rate}: {share}");
        }
    }

    /// 余韻を見積もる上界 ([`Unit::reach`]) と、下げる量の表示。
    #[test]
    fn the_shown_reduction_is_the_deepest_recent_one() {
        let mut rig = Rig::new(48_000);
        let plan = limiter(&[(ParamId::LimInputDb, 12.0)]);
        run(&mut rig, plan, vec![[1.0; 2]; 1_000]);
        let shown = |rig: &Rig| rig.chain.reductions().next().expect("a limiter").1;
        assert!((shown(&rig) - 12.0).abs() < 1e-6);
        // 0.1 秒たてば、もう見えない (リリースは 80 ms: まだ少し下げている)。
        run(&mut rig, plan, vec![[0.0; 2]; 9_600]);
        assert!(shown(&rig) < 5.0);
        run(&mut rig, plan, vec![[0.0; 2]; 96_000]);
        assert_eq!(shown(&rig), 0.0);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// どんな音でも、どんな設定でも、リミッターを出たどのサンプルも天井を超えない。
        #[test]
        fn nothing_leaves_the_limiter_above_the_ceiling(
            rate in prop::sample::select(&RATES[..]),
            input in 0.0f32..36.0,
            ceiling in -36.0f32..0.0,
            release in 1.0f32..1_000.0,
            loudness in 0.1f64..20.0,
            grain in 1u32..400,
            seed in 0.0f64..1.0,
        ) {
            let plan = limiter(&[
                (ParamId::LimInputDb, input),
                (ParamId::LimCeilingDb, ceiling),
                (ParamId::LimReleaseMs, release),
            ]);
            // `grain` フレームごとに大きさの変わる、荒い音。
            let sound: Vec<Frame> = (0..6_000u32).map(|n| {
                let size = loudness * fold(f64::from(n / grain) * 1.7 + seed).abs();
                [size * fold(f64::from(n) * 0.913 + seed), size * fold(f64::from(n) * 2.41)]
            }).collect();
            let heard = run(&mut Rig::new(rate), plan, sound);
            let top = db_to_gain(f64::from(ceiling));
            for frame in heard {
                prop_assert!(peak(&frame) <= top * (1.0 + 1e-12), "{frame:?} {top}");
            }
        }

        /// 休ませる ([`Unit::rest`]) のは、0 を通したのと同じ: そのあとの音も、表示も、1 ビットも違わない。
        #[test]
        fn resting_is_the_same_as_hearing_silence(
            frames in 1usize..9_000,
            limits in any::<bool>(),
            bypassed in any::<bool>(),
        ) {
            let mut plan = if limits { limiter(&[(ParamId::LimInputDb, 20.0), (ParamId::LimReleaseMs, 5.0)]) } else {
                compressor(&[(ParamId::CompThresholdDb, -50.0), (ParamId::CompReleaseMs, 3.0)])
            };
            plan.bypassed = bypassed;
            let mut heard = Vec::new();
            for rests in [false, true] {
                let mut rig = Rig::new(48_000);
                run(&mut rig, plan, vec![[1.0, 0.4]; 3_000]);
                run(&mut rig, plan, vec![[0.0; 2]; 60_000]);
                prop_assert!(rig.chain.is_still(&[]));
                if rests {
                    rig.chain.rest(frames);
                } else {
                    run(&mut rig, plan, vec![[0.0; 2]; frames]);
                }
                let shown: Vec<_> = rig.chain.reductions().collect();
                let mut later = run(&mut rig, plan, vec![[0.9, -0.2]; 700]);
                later.extend(run(&mut rig, plan, vec![[0.0; 2]; 3_000]));
                heard.push((shown, later, rig.reach().to_bits()));
            }
            prop_assert_eq!(&heard[0], &heard[1]);
        }
    }

    /// 置き場の種類を取り違えない (コンパイルのためだけでなく、`is_still` がどの種類にも答えること)。
    #[test]
    fn a_device_without_dynamics_shows_no_reduction() {
        assert_eq!(Unit::Gain(1.0).reduction(), None);
    }
}
