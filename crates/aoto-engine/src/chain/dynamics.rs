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
//! 鍵が消えれば、(アタックがずっと短いかぎり) リリースの時間で 37 % まで戻る。左右は別々にならし、そのあとでつなぐ: つながりが
//! 1 なら、いつも左右が同じだけ下がる。
//!
//! 測り方の道が替わるとき (鍵を足す・外す・替える、鍵のフィルターを入れる・切る、ピークと二乗平均) は、替わる直前の目標から、
//! 新しい道の目標へ、dB の上で [`SWITCH`] かけてつなぐ。大きさの上でつなぐと、しきい値が低いとき、つなぎ始めの小さな音で
//! 一気に下がる。だから、いちばん速いアタックでも、音量が段になって飛ぶことはない。先読みは、目標を遅らせる長さで決まる。
//!
//! # リミッター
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
//!
//! # 止める・切る・頭出し
//!
//! 頭出しでは、下げる量はそのまま続く。止めたトラックの余韻が終わったところと、バイパスしきったところで、0 に戻る。

use aoto_core::{
    BandSwitch, Detector, DeviceSettings, Filter, ParamId, SampleRate, TrackId, MAX_LOOKAHEAD_MS,
};

use super::delay::ROUNDING;
use super::effect::{no_ceiling, no_history, no_key, no_sweep, Effect, Values};
use super::svf::Svf;
use super::{db_to_gain, finite, peak, Acts, Around, DevicePlan, Frame, Smoothed, Tanks};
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
    /// 二乗平均の、1 フレームの倍率。ピークだけを見るなら `None`。
    rms: Option<f64>,
    link: f64,
    makeup: f64,
    mix: f64,
    cuts: [Option<Svf>; 2],
}

#[derive(Debug)]
pub(super) struct Compressor {
    rate: SampleRate,
    /// 入ってきた音。`tap` が、出す位置。
    line: Line,
    tap: Tap,
    /// 先読みする前の、下げる量の目標。`ear` が、読む位置 (音が出る何フレーム前まで見ないか)。
    targets: Line,
    ear: Tap,
    /// 測り方の道。替わったら、替わる直前の目標 `before` から、いまの道の目標へ、`turn` でつなぐ。
    path: Path,
    before: Frame,
    turn: Smoothed,
    /// 最後の目標。
    target: Frame,
    /// 鍵のローカットとハイカットの積分器。
    cut: [[Frame; 2]; 2],
    power: Frame,
    /// 1 段め (リリース) と 2 段め (アタック) の、下げる量 (dB)。
    released: Frame,
    held: Frame,
    /// `line` に残っている音の大きさの上界。
    kept: Recent,
    /// 画面に見せる、出口の音が失った割合 ([`lost_db`])。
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
            targets: Line::new(lookahead),
            ear: Tap::at(late(plan, rate)),
            path: Path::of(plan),
            before: [0.0; 2],
            turn: Smoothed::at(1.0),
            target: [0.0; 2],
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
                cuts: [None; 2],
            },
        }
    }

    /// 測り方の道を、つなぎ終えたことにする。
    fn settle_path(&mut self) {
        self.ear.settle();
        self.turn.arrive();
    }

    fn shown_each(&self) -> u32 {
        self.rate.hz() / SHOWN_PER_SECOND
    }

    /// 鍵の 1 フレームから、左右の下げる量の目標 (dB)。
    fn measure(&mut self, now: &Settings, mut key: Frame) -> Frame {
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
        let target = level.map(|level| {
            if level <= now.start {
                0.0
            } else {
                now.curve.reduction(to_db * level.log10())
            }
        });
        self.target = if self.turn.ramping() {
            self.turn.advance();
            mix(self.before, target, self.turn.current())
        } else {
            target
        };
        self.target
    }

    /// 目標へ、左右を別々にならしてから、つなぐ。
    fn smooth(&mut self, now: &Settings, target: Frame) -> Frame {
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
        let deepest = peak(&self.held);
        if now.link >= 1.0 {
            [deepest; 2]
        } else {
            mix(self.held, [deepest; 2], now.link)
        }
    }

    /// `cue` は、鍵のトラックの音 (`buf` と同じフレームから)。なければ無音。
    pub(super) fn run(&mut self, cue: &[Frame], gate: f64, buf: &mut [Frame]) {
        let now = self.now;
        let shown = self.shown_each();
        if gate <= 0.0 && self.gliding() {
            // 測っていないので、つなぐものがない (音の時間だけは、つなぐ)。
            self.settle_path();
        }
        for (index, frame) in buf.iter_mut().enumerate() {
            let input = finite(*frame);
            let dry = self.tap.next(&self.line, input, self.rate);
            if gate > 0.0 {
                let key = if self.path.key.is_some() {
                    finite(cue.get(index).copied().unwrap_or_default())
                } else {
                    // 鍵のトラックがなければ、待つものもない: 遅れは先読みのぶんだけ。
                    input
                };
                let target = self.measure(&now, key);
                let heard = self.ear.next(&self.targets, target, self.rate);
                self.targets.push_one(target);
                let [left, right] = self.smooth(&now, heard);
                let low = lower(left);
                let gains = [
                    low,
                    if left.to_bits() == right.to_bits() {
                        low
                    } else {
                        lower(right)
                    },
                ];
                let share = gate * now.mix;
                let gains = gains.map(|gain| 1.0 + share * (gain * now.makeup - 1.0));
                for ((x, dry), gain) in frame.iter_mut().zip(dry).zip(gains) {
                    *x = dry * gain;
                }
                let [left, right] = gains;
                let open = 1.0 + share * (now.makeup - 1.0);
                self.shown.push(1.0 - left.min(right) / open, shown);
            } else {
                self.shown.push(0.0, shown);
                *frame = dry;
            }
            self.kept.push(peak(&input), self.tap.longest());
            self.line.push_one(input);
        }
    }
}

impl Effect for Compressor {
    const BLENDS_ITSELF: bool = true;

    fn fresh(_tanks: &mut Tanks, plan: &DevicePlan, rate: SampleRate) -> Self {
        Self::new(plan, rate)
    }

    fn shape(&mut self, around: Around<'_>, plan: &DevicePlan, gate: f64, buf: &mut [Frame]) {
        self.run(around.cue(plan), gate, buf);
    }

    fn restart_clock(&mut self) {}

    /// `old` の写しにする。`old` もそのまま鳴る。遅らせる長さが変わるなら、並べ替えなかったとき ([`Self::grow`]) と同じに、線に
    /// 溜まるまで前の長さで読み、つなぐ: すぐに移ると、なかった無音を聞かせて、うしろのデバイスが覚えてしまう。前の長さが、
    /// 短くなった線に残っていないときだけ、すぐに移る (新しい長さのぶんは、残っている)。
    fn copy_from(&mut self, old: &Self) {
        self.line.copy_from(&old.line);
        if self.line.holds(old.tap.reads()) {
            self.tap = old.tap;
        }
        self.targets.copy_from(&old.targets);
        (self.ear, self.path) = (old.ear, old.path);
        (self.before, self.turn, self.target) = (old.before, old.turn, old.target);
        self.cut = old.cut;
        self.power = old.power;
        self.released = old.released;
        self.held = old.held;
        self.kept = old.kept;
        self.shown = old.shown;
        self.now = old.now;
    }

    fn clear(&mut self) {
        self.line.clear();
        self.tap.settle();
        self.kept = Recent::default();
        self.shut();
        self.shown = Recent::default();
    }

    /// バイパスし終わった: 鍵の側をまっさらに戻す。遅らせている音は残る。
    fn shut(&mut self) {
        self.targets.clear();
        self.settle_path();
        self.target = [0.0; 2];
        self.cut = [[[0.0; 2]; 2]; 2];
        self.power = [0.0; 2];
        self.released = [0.0; 2];
        self.held = [0.0; 2];
    }

    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, _rate: SampleRate) {
        let value = |param| values.get(param);
        let rate = f64::from(self.rate.hz());
        let curve = Curve::new(
            value(ParamId::CompThresholdDb),
            value(ParamId::CompRatio),
            value(ParamId::CompKneeDb),
        );
        let path = Path::of(plan);
        if path != self.path {
            self.path = path;
            self.before = self.target;
            self.turn.snap(0.0);
            self.turn.aim(1.0, SWITCH.frames(self.rate));
            for (on, state) in path.cuts.iter().zip(&mut self.cut) {
                if !on {
                    *state = [[0.0; 2]; 2];
                }
            }
        }
        let early = early(value(ParamId::CompLookaheadMs), self.rate);
        self.ear
            .aim(lookahead_frames(self.rate).saturating_sub(early));
        self.tap.aim(plan.delay);
        let [low, high] = path.cuts;
        let cut = |on: bool, kind, hz| {
            let on = on.then_some(());
            on.and_then(|()| Svf::new(kind, value(hz), FLAT, rate))
        };
        self.now = Settings {
            curve,
            start: if path.averages {
                curve.start().powi(2)
            } else {
                curve.start()
            },
            attack: decay(value(ParamId::CompAttackMs), rate),
            release: decay(value(ParamId::CompReleaseMs), rate),
            rms: path.averages.then(|| decay(RMS_MS, rate)),
            link: value(ParamId::CompLink),
            makeup: db_to_gain(value(ParamId::CompMakeupDb)),
            mix: value(ParamId::CompMix),
            cuts: [
                cut(low, Filter::Highpass, ParamId::CompKeyLowCutHz),
                cut(high, Filter::Lowpass, ParamId::CompKeyHighCutHz),
            ],
        };
    }

    /// 0 を入れれば、ちょうど 0 が出るか。
    fn is_at_rest(&self) -> bool {
        self.line.is_quiet_for(self.tap.longest())
    }

    fn reach(&self, shut: bool, input: f64) -> f64 {
        let loudest = self.kept.peak().max(input);
        if shut {
            return loudest;
        }
        loudest * (1.0 + self.now.mix * (self.now.makeup - 1.0)) * ROUNDING
    }

    /// 小さな違いは、鍵の大きさも動かす: 下げる量が動くぶんで、多くても倍になる。
    fn gain(&self, shut: bool) -> f64 {
        if shut {
            1.0
        } else {
            2.0 * (1.0 + self.now.mix * (self.now.makeup - 1.0))
        }
    }

    /// 音の時間か、測り方の道を、つなぎ替えている途中か。
    fn gliding(&self) -> bool {
        self.tap.moving() || self.ear.moving() || self.turn.ramping()
    }

    /// もう動かないもの ([`Self::is_still`]) に、0 を `frames` フレーム通したのと同じにする。
    fn rest(&mut self, frames: usize, shut: bool) {
        self.kept.rest(frames, self.tap.longest());
        self.shown.rest(frames, self.shown_each());
        self.line.rest(frames);
        if !shut {
            self.targets.rest(frames);
        }
    }

    /// 直近に、いちばん大きく下げた量 (dB)。メイクアップを除いた、出口の音の減り方: 元の音を混ぜていれば、そのぶん小さい。
    fn reduction(&self) -> Option<f64> {
        Some(lost_db(self.shown.peak()))
    }

    /// 鍵の側も、もう動かないか (鍵にも 0 が入り続けるとして)。
    fn is_still(&self, shut: bool) -> bool {
        let zero = |frame: &Frame| frame.iter().all(|x| x.to_bits() == 0);
        let calm = zero(&self.held)
            && zero(&self.released)
            && zero(&self.power)
            && self.cut.iter().flatten().all(zero)
            && self.targets.is_quiet_for(lookahead_frames(self.rate));
        self.is_at_rest() && !self.gliding() && (shut || calm)
    }

    /// 前の計画の、同じデバイスの中身を受け取った (`fresh` は、この計画が持ってきた、まっさらなもの): 線が短ければ、長いほうに移す。
    fn grow(&mut self, fresh: &mut Self) {
        if fresh.line.is_longer_than(&self.line) {
            let needed = self.tap.longest();
            fresh.line.follow(&mut self.line, needed);
            std::mem::swap(&mut self.line, &mut fresh.line);
        }
    }

    /// 音の時間を、つなぐ途中なしで、目標にする。
    fn settle_delay(&mut self) {
        self.tap.settle();
        self.ear.settle();
    }

    fn latency(_settings: &DeviceSettings, rate: SampleRate) -> u32 {
        lookahead_frames(rate)
    }

    fn acts(param: ParamId) -> Option<Acts> {
        match param {
            ParamId::CompMakeupDb | ParamId::CompMix => Some(Acts::Outside),
            ParamId::CompThresholdDb
            | ParamId::CompRatio
            | ParamId::CompKneeDb
            | ParamId::CompAttackMs
            | ParamId::CompReleaseMs
            | ParamId::CompLookaheadMs
            | ParamId::CompDetector
            | ParamId::CompLink
            | ParamId::CompKeyLowCut
            | ParamId::CompKeyLowCutHz
            | ParamId::CompKeyHighCut
            | ParamId::CompKeyHighCutHz => Some(Acts::Inside),
            _ => None,
        }
    }

    #[cfg(debug_assertions)]
    fn reads_within(&self, _delay: u32, heard: u32) -> bool {
        self.tap.reads_within(heard)
    }

    no_history!();
    no_ceiling!();
    no_sweep!();
}

/// `from` と `to` を、`share` で混ぜる。
fn mix(from: Frame, to: Frame, share: f64) -> Frame {
    [
        from[0] + share * (to[0] - from[0]),
        from[1] + share * (to[1] - from[1]),
    ]
}

/// 出口の音が失った割合 (0 なら、下げていない) を、下げた量 (dB) にする。
fn lost_db(lost: f64) -> f64 {
    if lost > 0.0 {
        -20.0 * (1.0 - lost).max(f64::MIN_POSITIVE).log10()
    } else {
        0.0
    }
}

fn lower(down_db: f64) -> f64 {
    if down_db > 0.0 {
        db_to_gain(-down_db)
    } else {
        1.0
    }
}

/// 測り方の道: 何を聞き、どう切り、どう測るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Path {
    key: Option<TrackId>,
    cuts: [bool; 2],
    averages: bool,
}

impl Path {
    fn of(plan: &DevicePlan) -> Self {
        let DeviceSettings::Compressor { compressor, key } = &plan.settings else {
            return Self::default();
        };
        let cuts = [compressor.comp_key_low_cut, compressor.comp_key_high_cut];
        Self {
            key: *key,
            cuts: cuts.map(|cut| cut == BandSwitch::Enabled),
            averages: compressor.comp_detector == Detector::Rms,
        }
    }
}

/// 鍵を、音が出る何フレーム前まで見ないか。
fn late(plan: &DevicePlan, rate: SampleRate) -> u32 {
    let DeviceSettings::Compressor { compressor, .. } = &plan.settings else {
        return 0;
    };
    lookahead_frames(rate).saturating_sub(early(compressor.comp_lookahead_ms.into(), rate))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上 1.5 ms 以下 (表の範囲) のフレーム数"
)]
fn early(lookahead_ms: f64, rate: SampleRate) -> u32 {
    let frames = lookahead_ms * f64::from(rate.hz()) / 1_000.0;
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

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use aoto_core::{DeviceKind, ParamValue};
    use proptest::prelude::*;

    use super::super::tests::{id, Rig};
    use super::super::{drive::fold, gain::Gain};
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

    fn lead_of(rate: u32) -> usize {
        lookahead_frames(SampleRate::clamped(rate)) as usize
    }

    /// 1.5 ms (切り上げ)。
    #[test]
    fn the_lookahead_is_one_and_a_half_milliseconds() {
        assert_eq!(RATES.map(lead_of), [67, 72, 133, 144, 288]);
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
                let (lead, loud) = (lead_of(rate), frames(f64::from(attack) * 12.0));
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

    /// 鍵のトラックの音 `cue` を聞く、コンプレッサーだけ。計画の値へ、すぐに着く。
    fn hear(
        unit: &mut Compressor,
        plan: &DevicePlan,
        cue: &[Frame],
        mut sound: Vec<Frame>,
    ) -> Vec<Frame> {
        let params = plan.settings.kind().params();
        let values: Vec<Smoothed> = params
            .iter()
            .map(|param| {
                let mut value = Smoothed::IDLE;
                let level = plan.settings.get(*param).and_then(ParamValue::level);
                value.snap(level.unwrap_or(0.0));
                value
            })
            .collect();
        unit.tune(plan, Values::new(params, &values), unit.rate);
        unit.run(cue, 1.0, &mut sound);
        sound
    }

    fn keyed(mut plan: DevicePlan) -> DevicePlan {
        let DeviceSettings::Compressor { key, .. } = &mut plan.settings else {
            panic!("a compressor");
        };
        *key = Some(id(9));
        plan
    }

    /// 隣のフレームとの、音量の違いのいちばん大きいところ (dB)。
    fn steepest(heard: &[Frame]) -> f64 {
        let steps = heard.windows(2).map(|two| db(two[1][0] / two[0][0]).abs());
        steps.fold(0.0, f64::max)
    }

    /// 鳴っている音に鍵を足しても外しても、下げる量は 5 ms かけて入れ替わる: いちばん速いアタックでも、音量は段にならない。
    /// 鍵のほうが遅れて着くとき (自分の音を待たせている) も、鍵にローカットがあるときも。
    #[test]
    fn a_key_fades_in_and_out() {
        for (own_level, key_level) in [(1e-4, 1.0), (1.0, 0.0), (1.0, 0.05), (0.05, 0.5)] {
            for (late, cut) in [(0, false), (500, false), (0, true), (500, true)] {
                let mut own = compressor(&[
                    (ParamId::CompThresholdDb, -60.0),
                    (ParamId::CompRatio, 100.0),
                    (ParamId::CompAttackMs, 0.05),
                    (ParamId::CompReleaseMs, 20.0),
                    (ParamId::CompKeyLowCutHz, 100.0),
                ]);
                if cut {
                    let on = BandSwitch::Enabled.into();
                    own.settings
                        .set(ParamId::CompKeyLowCut, on)
                        .expect("a switch");
                }
                own.delay = 72;
                let keyed = DevicePlan {
                    delay: 72 + late,
                    ..keyed(own)
                };
                let mut unit = Compressor::new(&keyed, SampleRate::clamped(48_000));
                let cue = vec![[key_level; 2]; 20_000];
                let sound = || vec![[own_level; 2]; 20_000];
                let mut heard = hear(&mut unit, &own, &[], sound());
                for _ in 0..2 {
                    heard.extend(hear(&mut unit, &keyed, &cue, sound()));
                    heard.extend(hear(&mut unit, &own, &[], sound()));
                }
                let step = steepest(&heard[1_000..]);
                assert!(
                    step < 0.7,
                    "{own_level} {key_level} {late} {cut}: {step} dB"
                );
                if !cut {
                    let down = |at: usize| db(heard[at][0] / own_level);
                    let expected = |level: f64| -(0.99 * (db(level.max(1e-9)) + 60.0)).max(0.0);
                    assert!((down(19_999) - expected(own_level)).abs() < 0.01);
                    assert!((down(39_999) - expected(key_level)).abs() < 0.01);
                    assert!((down(59_999) - expected(own_level)).abs() < 0.01);
                }
            }
        }
    }

    /// 同じ大きさの鍵に替えたなら、いちばん速いリリースでも、音量は動かない: つなぎは、替わる直前の下げる量から始まる。
    #[test]
    fn swapping_equal_keys_moves_nothing() {
        let own = compressor(&[
            (ParamId::CompThresholdDb, -60.0),
            (ParamId::CompAttackMs, 0.05),
            (ParamId::CompReleaseMs, 1.0),
        ]);
        let own = DevicePlan { delay: 72, ..own };
        let mut unit = Compressor::new(&own, SampleRate::clamped(48_000));
        let level = vec![[1.0; 2]; 2_000];
        let mut heard = hear(&mut unit, &own, &[], level.clone());
        for plan in [keyed(own), own] {
            heard.extend(hear(&mut unit, &plan, &level, level.clone()));
        }
        assert!(steepest(&heard[1_000..]) < 1e-9);
    }

    /// 測り方の道 (鍵のフィルター、ピークか二乗平均か、先読み) を鳴っている途中で替えても、いちばん速いアタックで段にならない。
    #[test]
    fn changing_how_the_key_is_measured_never_steps() {
        let base = [
            (ParamId::CompThresholdDb, ParamValue::Number(-60.0)),
            (ParamId::CompRatio, 100.0.into()),
            (ParamId::CompAttackMs, 0.05.into()),
            (ParamId::CompReleaseMs, 100.0.into()),
            (ParamId::CompKeyLowCutHz, 100.0.into()),
            (ParamId::CompKeyHighCutHz, 1_000.0.into()),
        ];
        let square: Vec<Frame> = (0..12_000)
            .map(|n| if n / 40 % 2 == 0 { [1.0; 2] } else { [0.25; 2] })
            .collect();
        for (param, on, off) in [
            (
                ParamId::CompKeyLowCut,
                BandSwitch::Enabled.into(),
                BandSwitch::Disabled.into(),
            ),
            (
                ParamId::CompKeyHighCut,
                BandSwitch::Enabled.into(),
                BandSwitch::Disabled.into(),
            ),
            (
                ParamId::CompDetector,
                ParamValue::Detector(Detector::Rms),
                ParamValue::Detector(Detector::Peak),
            ),
        ] {
            let plan = |value: ParamValue| {
                let mut values = base.to_vec();
                values.push((param, value));
                device(DeviceKind::Compressor, &values)
            };
            let mut rig = Rig::new(48_000);
            let mut heard = Vec::new();
            for value in [off, on, off, on, off] {
                heard.extend(run(&mut rig, plan(value), vec![[1.0; 2]; 12_000]));
            }
            let step = steepest(&heard[1_000..]);
            assert!(step < 0.7, "{param:?}: {step} dB");
        }
        // 先読みを替えると、四角い波の角の時刻がずれるだけで、角より急にはならない (リリースの中)。
        let plan = |ms: f32| {
            let mut values = base.to_vec();
            values.push((ParamId::CompLookaheadMs, ms.into()));
            device(DeviceKind::Compressor, &values)
        };
        let mut rig = Rig::new(48_000);
        let mut gains = Vec::new();
        for ms in [0.0, 1.5, 0.0] {
            let heard = run(&mut rig, plan(ms), square.clone());
            let input = square.iter().cycle().skip(12_000 - 72);
            gains.extend(heard.iter().zip(input).map(|(out, x)| [out[0] / x[0]; 2]));
        }
        assert!(steepest(&gains[1_000..]) < 0.7);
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

    /// 左右の下げる量をならしてからつなぐ: つまみが 1 に着いたフレームから、左右は同じだけ下がる。
    #[test]
    fn both_sides_agree_as_soon_as_the_link_is_whole() {
        let plan = |link: f32| {
            compressor(&[
                (ParamId::CompThresholdDb, -20.0),
                (ParamId::CompKneeDb, 0.0),
                (ParamId::CompAttackMs, 250.0),
                (ParamId::CompLink, link),
            ])
        };
        let sound = || vec![[1.0, 0.05]; 120_000];
        let mut rig = Rig::new(48_000);
        let apart = run(&mut rig, plan(0.0), sound())[119_999];
        assert!((db(apart[0]) + 15.0).abs() < 0.01 && (db(apart[1] / 0.05)).abs() < 1e-9);
        let heard = run(&mut rig, plan(1.0), sound());
        for [left, right] in &heard[240..] {
            assert!(
                (db(*left) - db(right / 0.05)).abs() < 1e-9,
                "{left} {right}"
            );
        }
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

    /// 下げる量は、2 段の漸化式 (1 段めは増えるときすぐ、減るときリリース。2 段めはアタック) と、1 フレームずつ同じ。
    /// アタックがリリースより長くても。
    #[test]
    fn the_reduction_follows_the_two_stages_frame_by_frame() {
        for rate in RATES {
            for (attack, release) in [(1.0f32, 50.0f32), (30.0, 30.0), (250.0, 5.0), (0.05, 1.0)] {
                let plan = compressor(&[
                    (ParamId::CompThresholdDb, -30.0),
                    (ParamId::CompRatio, 2.0),
                    (ParamId::CompKneeDb, 0.0),
                    (ParamId::CompAttackMs, attack),
                    (ParamId::CompReleaseMs, release),
                ]);
                let level = |n: usize| {
                    if (3_000..9_000).contains(&n) {
                        1.0
                    } else {
                        0.01
                    }
                };
                let sound: Vec<Frame> = (0..24_000).map(|n| [level(n); 2]).collect();
                let heard = run(&mut Rig::new(rate), plan, sound);
                let keep = |ms: f32| (-1_000.0 / (f64::from(ms) * f64::from(rate))).exp();
                let (mut one, mut two) = (0.0f64, 0.0f64);
                let lead = lead_of(rate);
                for n in 0..24_000 - lead {
                    let target = (db(level(n)) + 30.0).max(0.0) / 2.0;
                    one = target.max(keep(release) * one + (1.0 - keep(release)) * target);
                    two = keep(attack) * two + (1.0 - keep(attack)) * one;
                    // 先読みなし: 音と、その音で決まる下げる量は、一緒に出る。
                    let down = -db(heard[n + lead][0] / level(n));
                    assert!(
                        (down - two).abs() < 3e-4,
                        "{rate} {attack} {release} {n}: {down} {two}"
                    );
                }
            }
        }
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

    /// 数でない値を含む音は、それを 0 にした音と、遅れて出てくるところまで 1 ビットも違わない。大きすぎる値も、数のまま出る。
    #[test]
    fn broken_input_sounds_like_silence_all_the_way_out() {
        for plan in [
            compressor(&[(ParamId::CompMakeupDb, 24.0), (ParamId::CompMix, 0.5)]),
            limiter(&[(ParamId::LimInputDb, 24.0)]),
        ] {
            let mut bad = vec![[0.3, -0.2]; 2_000];
            bad[100] = [f64::NAN, 0.5];
            bad[101] = [f64::INFINITY, f64::NEG_INFINITY];
            let mut clean = bad.clone();
            clean[100] = finite(bad[100]);
            clean[101] = finite(bad[101]);
            assert!(clean.as_flattened().iter().all(|x| x.is_finite()));
            let broken = run(&mut Rig::new(48_000), plan, bad);
            let whole = run(&mut Rig::new(48_000), plan, clean);
            assert_eq!(broken, whole);
            let mut huge = vec![[0.3, -0.2]; 2_000];
            huge[100] = [1e200, -1e200];
            let heard = run(&mut Rig::new(48_000), plan, huge);
            assert!(heard.as_flattened().iter().all(|x| x.is_finite()));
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
            let lead = lead_of(rate);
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

    /// 見せるのは、メイクアップを除いた出口の音が、下げないときよりどれだけ小さいか: 元の音を混ぜていれば、そのぶん浅い。
    #[test]
    fn the_shown_reduction_is_what_the_output_lost() {
        for (mix, makeup) in [
            (0.0f32, 0.0f32),
            (0.25, 0.0),
            (1.0, 0.0),
            (0.5, 12.0),
            (1.0, 24.0),
        ] {
            let plan = compressor(&[
                (ParamId::CompThresholdDb, -40.0),
                (ParamId::CompRatio, 4.0),
                (ParamId::CompKneeDb, 0.0),
                (ParamId::CompMix, mix),
                (ParamId::CompMakeupDb, makeup),
            ]);
            let mut rig = Rig::new(48_000);
            let heard = run(&mut rig, plan, vec![[1.0; 2]; 48_000])[47_999][0];
            let (mix, up) = (f64::from(mix), db_to_gain(f64::from(makeup)));
            let gain = db_to_gain(-30.0);
            assert!((heard - (1.0 - mix + mix * gain * up)).abs() < 1e-6 * up);
            let shown = rig.chain.reductions().next().expect("a compressor").1;
            assert!(
                (shown - db((1.0 - mix + mix * up) / heard)).abs() < 1e-6,
                "{mix}: {shown}"
            );
        }
        // リミッターの入力を上げている途中でも、見せるのは、そのとき掛けた量。
        let mut rig = Rig::new(48_000);
        run(&mut rig, limiter(&[]), vec![[1.0; 2]; 5_000]);
        let louder = limiter(&[(ParamId::LimInputDb, 24.0)]);
        run(&mut rig, louder, vec![[1.0; 2]; 120]);
        let shown = rig.chain.reductions().next().expect("a limiter").1;
        assert!((shown - 12.0).abs() < 1e-6, "{shown}");
    }

    /// 深く下げるリミッターを挿しても、抜いても、バイパスしても戻しても、音量は段にならない。バイパスしたまま挿せば、音はそのまま。
    #[test]
    fn the_limiter_comes_and_goes_without_a_step() {
        let on = limiter(&[(ParamId::LimCeilingDb, -20.0)]);
        let off = DevicePlan {
            bypassed: true,
            ..on
        };
        let sound = vec![[1.0; 2]; 2_000];
        let play = |rig: &mut Rig, plans: &[DevicePlan]| {
            let mut heard = sound.clone();
            rig.settle(plans);
            rig.process(&mut heard);
            heard
        };
        let mut rig = Rig::new(48_000);
        let mut heard = Vec::new();
        for plans in [&[][..], &[on], &[off], &[on], &[]] {
            heard.extend(play(&mut rig, plans));
        }
        assert!(steepest(&heard) < 0.4, "{}", steepest(&heard));
        for (part, wanted) in [(0, 1.0), (1, 0.1), (2, 1.0), (3, 0.1), (4, 1.0)] {
            assert!((heard[part * 2_000 + 1_999][0] - wanted).abs() < 1e-12);
        }
        let mut rig = Rig::new(48_000);
        play(&mut rig, &[]);
        assert_eq!(play(&mut rig, &[off]), sound);
    }

    /// リミッターへの出来事 1 つ。
    #[derive(Debug, Clone, Copy)]
    enum Turn {
        Input(f32),
        Ceiling(f32),
        Bypass(bool),
        Present(bool),
    }

    /// リミッター 1 つの、いまの天井と、効いている割合。
    #[derive(Debug)]
    struct Held {
        ceiling: Smoothed,
        gate: Smoothed,
        within: Smoothed,
    }

    impl Held {
        fn is_shut(&self) -> bool {
            self.gate.current() <= 0.0 && !self.gate.ramping()
        }

        /// 1 フレーム進める。大きさ `comes` までの音が入ったとき、出てよい大きさ。遅れて出てくるのは、前のデバイスが効き始めるより
        /// 前の音かもしれないので、その割合だけ、もとの大きさ `loudest` で数える。
        fn advance(&mut self, comes: f64, loudest: f64) -> f64 {
            self.gate.advance();
            if self.is_shut() {
                self.ceiling.arrive();
            } else {
                self.ceiling.advance();
            }
            self.within.advance();
            let within = self.within.current();
            let comes = comes + within * (loudest - comes);
            let share = within * self.gate.current();
            let limit = db_to_gain(self.ceiling.current());
            if share >= 1.0 {
                limit
            } else if share <= 0.0 {
                comes
            } else {
                ((1.0 - share) * comes + share * limit) * (1.0 + 1e-12)
            }
        }
    }

    fn turn() -> impl Strategy<Value = Turn> {
        prop_oneof![
            (0.0f32..36.0).prop_map(Turn::Input),
            (-36.0f32..0.0).prop_map(Turn::Ceiling),
            any::<bool>().prop_map(Turn::Bypass),
            any::<bool>().prop_map(Turn::Present),
        ]
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(64))]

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
                prop_assert!(peak(&frame) <= top, "{frame:?} {top}");
            }
        }

        /// 値を動かしても、挿しても抜いても、バイパスしても戻しても、出てくるどのサンプルも、**そのフレームの**天井を超えない。
        /// 効いている割合が `g` のとちゅうでは、天井は、入ってくる音の大きさから天井の値まで、`g` で動く。抜けきる前に戻れば、新しいものと、抜けかけのものが並ぶ。
        #[test]
        fn no_sample_exceeds_the_ceiling_of_its_moment(
            rate in prop::sample::select(&RATES[..]),
            turns in prop::collection::vec((turn(), 1usize..900), 1..12),
            steady in any::<bool>(),
            seed in 0.0f64..1.0,
        ) {
            let ends = SWITCH.frames(SampleRate::clamped(rate));
            let mut rig = Rig::new(rate);
            let (mut input, mut top, mut bypassed, mut present) = (0.0f32, 0.0f32, false, true);
            // 新しいものが先 (抜けかけのものは、戻ったもののうしろにいる)。
            let mut own = vec![Held { ceiling: Smoothed::at(0.0), gate: Smoothed::at(1.0), within: Smoothed::at(1.0) }];
            let mut arrived = 0;
            let loudest = 4.0;
            let mut count = 0u32;
            let smoothing = |param: ParamId| super::super::ramp_frames(param.descriptor().smoothing, SampleRate::clamped(rate));
            for (turn, frames) in std::iter::once((Turn::Input(0.0), 500)).chain(turns) {
                let before = present;
                match turn {
                    Turn::Input(db) => input = db,
                    Turn::Ceiling(db) => top = db,
                    Turn::Bypass(on) => bypassed = on,
                    Turn::Present(on) => present = on,
                }
                // 消えて戻ったデバイスには、いつも新しい番号が付く (`Runtime::arrived_at`): 前のものの続きではない。
                arrived += u64::from(present && !before);
                let plan = DevicePlan {
                    arrived,
                    bypassed,
                    ..limiter(&[(ParamId::LimInputDb, input), (ParamId::LimCeilingDb, top)])
                };
                rig.settle(if present { std::slice::from_ref(&plan) } else { &[] });
                if present && !before {
                    own.insert(0, Held { ceiling: Smoothed::at(top), gate: Smoothed::at(plan.gate()), within: Smoothed::at(0.0) });
                    own[0].within.aim(1.0, ends);
                } else if present {
                    let now = &mut own[0];
                    if now.is_shut() {
                        now.ceiling.snap(top);
                    } else {
                        now.ceiling.aim(top, smoothing(ParamId::LimCeilingDb));
                    }
                    now.gate.aim(plan.gate(), super::super::BYPASS.frames(SampleRate::clamped(rate)));
                } else if before {
                    own[0].within.aim(0.0, ends);
                }
                let sound: Vec<Frame> = (0..frames).map(|_| {
                    count += 1;
                    let size = if steady { 1.0 } else { fold(f64::from(count / 50) * 1.7 + seed).abs() };
                    [loudest * size, loudest * size * fold(f64::from(count) * 0.913 + seed)]
                }).collect();
                let mut heard = sound;
                rig.process(&mut heard);
                for frame in heard {
                    let bound = own.iter_mut().fold(loudest, |comes, own| own.advance(comes, loudest));
                    prop_assert!(peak(&frame) <= bound, "{turn:?} {frame:?} {bound} {own:?}");
                }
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
        assert_eq!(Gain::new().reduction(), None);
    }
}
