//! ディレイ: 入った音を、決まった間隔で繰り返す。
//!
//! ```text
//! 入力 ─┬──────────────────────────────────────────────▶ 混ぜる ─▶
//!       └─▶ (＋) ─▶ 履歴 ─┬─ 間隔だけ前を読む ─────────────▶ ┘
//!            ▲            └─▶ ハイカット ─▶ ローカット ─▶ フィードバック ─▶ 曲げる ─┐
//!            └──────────────────── (行き来なら、左右を入れ替えて) ────────────────┘
//! ```
//!
//! # 間隔
//!
//! ミリ秒か、拍 ([`aoto_core::DelaySync`])。どちらもフレーム数に丸める: 繰り返しは、いつも整数フレームごと。拍で決めた長さが
//! 履歴 ([`aoto_core::MAX_DELAY_MS`]) に収まらないほど遅いテンポでは、収まるまで半分にする (拍の刻みには乗ったまま)。
//!
//! 鳴らしながら間隔を変えたとき (テンポを変えたときも、曲の途中でテンポが変わったときも) は、前の間隔の音と新しい間隔の音を、値の表が決める時間をかけてつなぐ
//! ([`Glide`])。テープのように音の高さが動くことはない。間隔は、曲の位置にはテンポでしか依らないので、同じテンポのところへの頭出し・ループの
//! 折り返しでは何も変わらず、残っているやまびこは、そのまま鳴り続ける。
//!
//! # フィードバックが 100 % を超えるとき
//!
//! 1 以上にもできる: 音は消えずに鳴り続ける (わざとそうする楽器)。止めなければ、いくらでも大きくなるので、**戻す音だけ**を曲げる
//! ([`bend`])。0 dB までは、そのまま通る。超えたぶんは丸くなり、+6 dB より大きくはならない。だから、出てくる音は、
//! 入った音のピーク + 6 dB の音 1 つぶんを超えない。出口では何も止めない: 0 dB を超える音を入れれば、1 つめのやまびこは、その大きさで出る。
//!
//! 繰り返すたびにローカットを通るので、直流は溜まらない。

use aoto_core::{
    DelaySettings, DeviceSettings, ParamId, SampleRate, MAX_DELAY_MS, MAX_DELAY_OFFSET_MS,
};

use super::effect::{no_ceiling, no_key, no_latency, no_reduction, no_sweep, Effect, Values};
use super::history::{Entrance, Glide, History, Tanks};
use super::{finite, peak, settled, Around, DevicePlan, Frame};

/// `ms` ミリ秒のフレーム数 (四捨五入)。
pub(super) fn frames_of(ms: f64, rate: f64) -> usize {
    whole(ms * rate / 1000.0)
}

/// 四捨五入したフレーム数。負なら 0。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "負にならず、数秒 (数百万フレーム) までの長さ"
)]
fn whole(frames: f64) -> usize {
    frames.round().max(0.0) as usize
}

/// 1 次のローパスの、1 フレームで近づく割合。
pub(super) fn one_pole(hz: f64, rate: f64) -> f64 {
    1.0 - (-std::f64::consts::TAU * hz.min(rate * 0.49) / rate).exp()
}

/// 戻す音の曲げ方。絶対値が 1 までは、そのまま。その先は 2 に近づく。傾きは 1 を超えない。
#[inline]
fn bend(x: f64) -> f64 {
    let over = x.abs() - 1.0;
    if over > 0.0 {
        (1.0 + over.tanh()).copysign(x)
    } else {
        x
    }
}

/// 戻す音の、いちばん大きな値 ([`bend`])。
const LOUDEST: f64 = 2.0;

/// 帰還が 1 以上のときの、小さな違いの大きくなり方 (上限がないので、とても大きな有限の数)。
const ENDLESS: f64 = 1e30;

/// 履歴の値を `f32` に丸めるぶん (と、計算の丸め) を、上界に含める割合。
pub(super) const ROUNDING: f64 = 1.0 + 1e-6;

#[derive(Debug)]
pub(super) struct Delay {
    history: History<2>,
    entrance: Entrance,
    /// 左と右が、何フレーム前を読むか。
    taps: Glide<2>,
    /// 帰還のフィルターの状態 (ハイカット、ローカット)。
    smooth: Frame,
    slow: Frame,
    /// 1 フレームで近づく割合。
    high: f64,
    low: f64,
    feedback: f64,
    /// 左右の行き来の割合。
    cross: f64,
    mix: f64,
}

impl Delay {
    /// 制御側で呼ぶ (履歴を確保する)。
    pub(super) fn new(tanks: &mut Tanks, plan: &DevicePlan, rate: SampleRate) -> Self {
        let longest = f64::from(MAX_DELAY_MS + MAX_DELAY_OFFSET_MS);
        let longest = frames_of(longest, rate.hz().into()) + 2;
        Self {
            history: History::new(tanks, (plan, 0), longest, rate),
            entrance: Entrance::new(rate),
            taps: Glide::new(),
            smooth: [0.0; 2],
            slow: [0.0; 2],
            high: 1.0,
            low: 0.0,
            feedback: 0.0,
            cross: 0.0,
            mix: 0.0,
        }
    }

    /// `settings` の間隔 (フレーム)。左と右。
    fn times(settings: &DelaySettings, beat: f64, rate: f64) -> [usize; 2] {
        let time = if let Some(beats) = settings.delay_sync.beats() {
            let mut time = beats * beat;
            while time > f64::from(MAX_DELAY_MS) * rate / 1000.0 {
                time /= 2.0;
            }
            whole(time).max(1)
        } else {
            frames_of(settings.delay_time_ms.into(), rate).max(1)
        };
        let offset = f64::from(settings.delay_offset_ms);
        let late = |ms: f64| time + frames_of(ms.max(0.0), rate);
        [late(-offset), late(offset)]
    }

    fn filters_rest(&self) -> bool {
        peak(&self.smooth) <= 0.0 && peak(&self.slow) <= 0.0
    }

    /// 曲がらないときの、持っている音と、入力の、大きくなる割合の上界: `(n + 1)·f^n` のいちばん大きいものと、和。
    fn linear(&self) -> Option<(f64, f64)> {
        let f = self.feedback * ROUNDING;
        if f >= 1.0 {
            return None;
        }
        // `(n + 1)·f^n` は、`n + 1 = 1 / (1 - f)` を超える手前まで増える。
        let turns = (1.0 / (1.0 - f)).ceil();
        let most = if f > 0.0 {
            turns * f.powf((turns - 1.0).max(0.0))
        } else {
            1.0
        };
        // 端数で 1 つ手前がいちばん大きいことがあるので、そのぶんを足しておく (隣どうしの比は 1/f まで)。
        let most = if f > 0.0 { (most / f).min(turns) } else { most };
        Some((most.max(1.0), 1.0 / (1.0 - f).powi(2)))
    }

    #[inline]
    fn read(&self, taps: [usize; 2]) -> Frame {
        let [left, right] = taps;
        [self.history.read(left, 0), self.history.read(right, 1)]
    }

    pub(super) fn run(&mut self, buf: &mut [Frame]) {
        for frame in buf {
            *frame = finite(*frame);
            if peak(frame) <= 0.0 && self.is_at_rest() && !self.history.is_paired() {
                self.entrance.rest(1);
                continue;
            }
            let (share, _) = self.taps.advance();
            let mut wet = self.read(self.taps.from);
            if share > 0.0 {
                for (x, next) in wet.iter_mut().zip(self.read(self.taps.to)) {
                    *x = *x * (1.0 - share) + next * share;
                }
                self.taps.landed();
            }
            let mut back = wet;
            let states = self.smooth.iter_mut().zip(&mut self.slow);
            for (x, (smooth, slow)) in back.iter_mut().zip(states) {
                *smooth = settled(*smooth + self.high * (*x - *smooth));
                *slow = settled(*slow + self.low * (*smooth - *slow));
                *x = bend((*smooth - *slow) * self.feedback);
            }
            let ([left, right], [from_left, from_right]) = (self.entrance.admit(*frame), back);
            let (stay, cross) = (1.0 - self.cross, self.cross);
            self.history.push([
                left * stay
                    + f64::midpoint(left, right) * cross
                    + from_left * stay
                    + from_right * cross,
                right * stay + from_right * stay + from_left * cross,
            ]);
            if self.history.is_quiet_for(self.taps.longest()) && self.filters_rest() {
                // もう何も読まれない。ここで忘れておけば、無音を通し続けたのと、通さずに休んだのが、同じ状態になる。
                self.history.forget();
                self.taps.arrive();
            }
            for (x, wet) in frame.iter_mut().zip(wet) {
                *x = *x * (1.0 - self.mix) + wet * self.mix;
            }
        }
    }
}

impl Effect for Delay {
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
            history,
            entrance,
            taps,
            smooth,
            slow,
            high,
            low,
            feedback,
            cross,
            mix,
        } = self;
        history.continue_from(&old.history);
        *entrance = old.entrance;
        taps.clone_from(&old.taps);
        (*smooth, *slow) = (old.smooth, old.slow);
        (*high, *low, *feedback) = (old.high, old.low, old.feedback);
        (*cross, *mix) = (old.cross, old.mix);
    }

    /// 履歴を捨てる (長さによらない時間で)。
    fn clear(&mut self) {
        self.history.clear();
        self.smooth = [0.0; 2];
        self.slow = [0.0; 2];
        self.taps.arrive();
    }

    /// `value` は、いまの値。`beat` は 1 拍のフレーム数。
    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, rate: SampleRate) {
        let value = |param| values.get(param);
        let DeviceSettings::Delay(settings) = &plan.settings else {
            return;
        };
        let fade = ParamId::DelayTimeMs.descriptor().smoothing;
        let hz = f64::from(rate.hz());
        self.taps
            .aim(Self::times(settings, plan.beat, hz), fade.frames(rate));
        if self.is_at_rest() {
            self.taps.arrive();
        }
        self.high = one_pole(value(ParamId::DelayHighCutHz), hz);
        self.low = one_pole(value(ParamId::DelayLowCutHz), hz);
        self.feedback = value(ParamId::DelayFeedback);
        self.cross = value(ParamId::DelayMode);
        self.mix = value(ParamId::DelayMix);
    }

    fn is_at_rest(&self) -> bool {
        self.history.is_empty() && self.filters_rest()
    }

    /// 履歴の、まだ読まれうるところをすべて数える (やまびこの間も)。
    ///
    /// - 帰還が 1 より小さく、曲がらない (どこも 1 を超えない) なら、`n` 回めの繰り返しは、フィルターを `n` 回通って
    ///   `feedback^n` 倍になったもの。フィルター `n` 回の応答の絶対値の和は `n + 1` を超えない
    ///   (`the_loop_filters_never_gain_more_than_their_bound` が測る)。
    /// - そうでなければ、いま履歴にある音か、入力に [`LOUDEST`] を足したものまで。
    fn reach(&self, _shut: bool, input: f64) -> f64 {
        let held = self.history.peak(self.taps.longest());
        let left = held + peak(&self.smooth) + peak(&self.slow);
        if left <= 0.0 && input <= 0.0 {
            return 0.0;
        }
        let bounded = held.max(input + LOUDEST);
        let wet = match self.linear() {
            Some((most, sum)) => {
                let straight = most * left + sum * input;
                if straight <= 1.0 {
                    straight
                } else {
                    bounded
                }
            }
            None => bounded,
        };
        (input * (1.0 - self.mix) + wet * self.mix) * ROUNDING
    }

    /// 曲がらないところにいれば [`Self::linear`]、そうでなければ、上限がないとみなす。
    fn gain(&self, _shut: bool) -> f64 {
        const SMALL: f64 = 1e-3;
        let bends = self.reach(false, SMALL) > 1.0;
        let wet = self
            .linear()
            .filter(|_| !bends)
            .map_or(ENDLESS, |(_, sum)| sum);
        ((1.0 - self.mix) + wet * self.mix) * ROUNDING
    }

    fn gliding(&self) -> bool {
        self.taps.gliding()
    }

    fn fork(&mut self) {
        self.history.fork();
    }

    /// [`History::join`]。
    fn join(&mut self, twin: &Self, wait: u32, frames: u32) {
        self.history.join(&twin.history, wait, frames);
    }

    /// [`History::hold`]。
    fn hold(&mut self, frames: u32) {
        self.history.hold(frames);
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
    use aoto_core::{DelayMode, DelaySync, DeviceKind, DeviceSettings, ParamId, ParamValue};

    use super::super::tests::{both, id, noise, Rig};
    use super::super::{peak, DevicePlan, Frame};
    use super::{one_pole, LOUDEST};

    const RATE: u32 = 48_000;
    /// 120 BPM の 1 拍。
    const BEAT: f64 = 24_000.0;

    fn delay(values: &[(ParamId, ParamValue)]) -> DevicePlan {
        let mut settings = DeviceSettings::default_of(DeviceKind::Delay);
        let open = [
            (ParamId::DelaySync, DelaySync::Free.into()),
            (ParamId::DelayLowCutHz, 20.0.into()),
            (ParamId::DelayHighCutHz, 20_000.0.into()),
            (ParamId::DelayMix, 1.0.into()),
        ];
        for (param, value) in open.iter().chain(values) {
            settings.set(*param, *value).expect("in range");
        }
        DevicePlan {
            id: id(1),
            arrived: 0,
            bypassed: false,
            settings,
            beat: BEAT,
            delay: 0,
            cue: None,
        }
    }

    /// `plan` に `input` を通し、そのあと無音を入れて、全部で `frames` フレーム。
    fn heard(plan: DevicePlan, input: &[Frame], frames: usize) -> Vec<Frame> {
        let mut rig = Rig::new(RATE);
        rig.settle(&[plan]);
        let mut out = input.to_vec();
        out.resize(frames, [0.0; 2]);
        rig.process(&mut out);
        out
    }

    /// 片側の、0 でないところが始まるフレーム (前のフレームが 0 のところ)。
    fn onsets(out: &[Frame], side: usize) -> Vec<usize> {
        let loud = |frame: usize| out[frame][side].abs() > 1e-2;
        let starts = (0..out.len()).filter(|n| loud(*n) && (*n == 0 || !loud(n - 1)));
        starts.collect()
    }

    /// 間隔は、フレームちょうど。ミリ秒でも、拍でも (直・付点・3 連)、どのテンポでも。
    #[test]
    fn echoes_are_spaced_by_exactly_the_time_asked_for() {
        let free = |ms: f32| delay(&[(ParamId::DelayTimeMs, ms.into())]);
        assert_eq!(
            onsets(&heard(free(100.0), &[[1.0; 2]], 15_000), 0),
            [4_800, 9_600, 14_400]
        );
        assert_eq!(onsets(&heard(free(1.0), &[[1.0; 2]], 100), 0)[0], 48);
        for (sync, bpm, frames) in [
            (DelaySync::Eighth, 120.0, 12_000),
            (DelaySync::EighthDotted, 120.0, 18_000),
            (DelaySync::EighthTriplet, 120.0, 8_000),
            (DelaySync::Sixteenth, 174.0, 4_138),
            (DelaySync::ThirtySecondTriplet, 300.0, 800),
            (DelaySync::Whole, 120.0, 96_000),
            // 1 小節が 4 秒: 2 秒に収まるまで半分にする。
            (DelaySync::Whole, 60.0, 96_000),
            (DelaySync::HalfDotted, 60.0, 72_000),
        ] {
            let mut plan = delay(&[(ParamId::DelaySync, sync.into())]);
            plan.beat = 60.0 * f64::from(RATE) / bpm;
            let out = heard(plan, &[[1.0; 2]], 2 * frames + 10);
            assert_eq!(onsets(&out, 0), [frames, 2 * frames], "{sync:?} {bpm}");
        }
    }

    /// 選べる音符の長さは、短いものから並び、名前どおりの長さ。
    #[test]
    fn note_lengths_mean_what_their_names_say() {
        for sync in &DelaySync::ALL {
            let Some(beats) = sync.beats() else {
                assert_eq!(*sync, DelaySync::Free);
                continue;
            };
            let name = sync.name().trim_start_matches("1/");
            let (part, scale) = match name.chars().last() {
                Some('d') => (name.trim_end_matches('d'), 1.5),
                Some('t') => (name.trim_end_matches('t'), 2.0 / 3.0),
                _ => (name, 1.0),
            };
            let expected = 4.0 / part.parse::<f64>().expect("a number") * scale;
            assert!((beats - expected).abs() < 1e-12, "{sync:?}: {beats}");
        }
        assert!(DelaySync::ALL.is_sorted_by_key(|sync| sync.beats().unwrap_or(0.0)));
    }

    #[test]
    fn ping_pong_alternates_and_the_offset_moves_one_side() {
        let cross = [
            (ParamId::DelayMode, DelayMode::PingPong.into()),
            (ParamId::DelayTimeMs, 10.0.into()),
            (ParamId::DelayFeedback, 0.8.into()),
        ];
        // 右だけに入れても、左から始まる。
        let out = heard(delay(&cross), &[[0.0, 1.0]], 2_000);
        assert_eq!(onsets(&out, 0), [480, 1_440]);
        assert_eq!(onsets(&out, 1), [960, 1_920]);
        assert!((out[480][0] - 0.5).abs() < 1e-6, "左右の和の半分");
        for (offset, left, right) in [(5.0, 480, 720), (-5.0, 720, 480)] {
            let plan = delay(&[
                (ParamId::DelayTimeMs, 10.0.into()),
                (ParamId::DelayOffsetMs, offset.into()),
            ]);
            let out = heard(plan, &[[1.0; 2]], 1_500);
            assert_eq!(onsets(&out, 0)[..2], [left, 2 * left], "{offset}");
            assert_eq!(onsets(&out, 1)[..2], [right, 2 * right], "{offset}");
        }
        // 左右別々なら、片側の音はもう片側に出ない。
        let out = heard(delay(&[]), &[[0.0, 1.0]], 40_000);
        assert!(out.iter().all(|[left, _]| *left == 0.0));
    }

    /// 1 つめのやまびこは、入った音そのもの (0 dB を超えていても)。2 つめからは、フィードバック倍ずつ小さくなる。
    #[test]
    fn the_first_echo_is_the_sound_itself_even_above_zero_db() {
        let plan = delay(&[
            (ParamId::DelayTimeMs, 50.0.into()),
            (ParamId::DelayFeedback, 0.5.into()),
        ]);
        let input: Vec<Frame> = (0..2_000)
            .map(|n| [8.0 * (f64::from(n) * 0.05).sin(); 2])
            .collect();
        let out = heard(plan, &input, 8_000);
        for (x, y) in input.iter().zip(&out[2_400..]) {
            assert!((x[0] - y[0]).abs() < 1e-5);
        }
        let quiet: Vec<Frame> = input.iter().map(|x| x.map(|x| x / 16.0)).collect();
        let out = heard(plan, &quiet, 8_000);
        let top = |from: usize| out[from..from + 2_000].iter().map(peak).fold(0.0, f64::max);
        let ratio = top(4_800) / top(2_400);
        assert!((ratio - 0.5).abs() < 0.02, "{ratio}");
        // 元の音だけなら、1 ビットも変わらない。
        let mut dry = plan;
        dry.settings
            .set(ParamId::DelayMix, 0.0.into())
            .expect("in range");
        assert_eq!(heard(dry, &input, 2_000), input);
    }

    /// 100 % を超えるフィードバックは、消えずに鳴り続け、入った音のピークに +6 dB の音 1 つぶんを足した大きさを超えない。
    #[test]
    fn feedback_above_one_keeps_sounding_and_stays_bounded() {
        for (mode, loud) in [(DelayMode::Stereo, 1.0), (DelayMode::PingPong, 6.0)] {
            let plan = delay(&[
                (ParamId::DelayTimeMs, 7.0.into()),
                (ParamId::DelayFeedback, 1.2.into()),
                (ParamId::DelayMode, mode.into()),
            ]);
            let input: Vec<f64> = noise(3, 48_000).iter().map(|x| x * loud).collect();
            let out = heard(plan, &both(&input), 480_000);
            let most = out.iter().map(peak).fold(0.0, f64::max);
            let top = input.iter().fold(0.0f64, |top, x| top.max(x.abs()));
            assert!(most <= top + LOUDEST, "{most} / {top}");
            let end = out[470_000..].iter().map(peak).fold(0.0, f64::max);
            assert!((0.5..=LOUDEST).contains(&end), "鳴り続けていません ({end})");
        }
    }

    /// 直流を入れ続けても溜まらない。止めたあとは、ちょうど 0 になる。
    #[test]
    fn a_constant_does_not_pile_up_and_the_line_empties_completely() {
        let plan = delay(&[
            (ParamId::DelayTimeMs, 5.0.into()),
            (ParamId::DelayFeedback, 0.95.into()),
        ]);
        let mut out = heard(plan, &vec![[0.5; 2]; 96_000], 480_000);
        let settled = out[90_000..96_000].iter().map(peak).fold(0.0, f64::max);
        assert!(settled < 0.51, "{settled}");
        assert_eq!(
            out.split_off(470_000).iter().map(peak).fold(0.0, f64::max),
            0.0
        );
    }

    /// 有限でない入力が来ても、履歴は壊れず、また元どおりに鳴る。
    #[test]
    fn a_broken_input_does_not_stay_in_the_line() {
        for kind in [DeviceKind::Delay, DeviceKind::Reverb] {
            let plan = DevicePlan {
                settings: DeviceSettings::default_of(kind),
                ..delay(&[])
            };
            let mut rig = Rig::new(RATE);
            rig.settle(&[plan]);
            rig.process(&mut [
                [f64::NAN, 1.0],
                [f64::INFINITY, f64::NEG_INFINITY],
                [1e300; 2],
            ]);
            let mut out = vec![[0.0; 2]; 480_000];
            rig.process(&mut out);
            assert!(out.as_flattened().iter().all(|x| x.is_finite()), "{kind:?}");
        }
    }

    /// 帰還のフィルターを `n` 回通した応答の、絶対値の和は、`n + 1` を超えない ([`super::Delay::reach`] が使う)。
    #[test]
    fn the_loop_filters_never_gain_more_than_their_bound() {
        for rate in [8_000.0, 48_000.0] {
            for (low, high) in [
                (20.0, 20_000.0),
                (300.0, 20_000.0),
                (3_000.0, 3_000.0),
                (20_000.0, 20_000.0),
                (20_000.0, 20.0),
                (1_000.0, 200.0),
            ] {
                let (low, high) = (one_pole(low, rate), one_pole(high, rate));
                let mut response = vec![0.0; 40_000];
                response[0] = 1.0;
                for n in 1..=40 {
                    let (mut smooth, mut slow) = (0.0, 0.0);
                    for x in &mut response {
                        smooth += high * (*x - smooth);
                        slow += low * (smooth - slow);
                        *x = smooth - slow;
                    }
                    let sum: f64 = response.iter().map(|x| x.abs()).sum();
                    assert!(sum <= f64::from(n) + 1.0, "{low} {high} {n}: {sum}");
                }
            }
        }
    }

    /// 帰還が 100 % の手前・ちょうど・超えたところで、間隔と両側のフィルターを動かしたあとも、何周鳴らしても、出てくる音は、
    /// そのたびに言った上界を超えない。
    #[test]
    fn the_bound_holds_for_many_rounds_near_full_feedback() {
        for feedback in [0.97f32, 0.999, 1.0, 1.001, 1.2] {
            for rate in [8_000u32, 48_000] {
                let plan = |ms: f32, low: f32, high: f32| {
                    delay(&[
                        (ParamId::DelayFeedback, feedback.into()),
                        (ParamId::DelayTimeMs, ms.into()),
                        (ParamId::DelayLowCutHz, low.into()),
                        (ParamId::DelayHighCutHz, high.into()),
                    ])
                };
                let mut rig = Rig::new(rate);
                rig.settle(&[plan(100.0, 20.0, 20_000.0)]);
                rig.process(&mut both(&noise(7, 3_000)));
                for (ms, low, high) in [
                    (33.0, 400.0, 3_000.0),
                    (2_000.0, 20.0, 800.0),
                    (50.0, 60.0, 20_000.0),
                ] {
                    rig.settle(&[plan(ms, low, high)]);
                    rig.process(&mut vec![[0.0; 2]; 2_000]);
                }
                assert!(!rig.chain.ramping());
                for round in 0..30 {
                    let reach = rig.reach();
                    let mut out = vec![[0.0; 2]; 3 * rate as usize / 20];
                    rig.process(&mut out);
                    let loudest = out.iter().map(peak).fold(0.0, f64::max);
                    assert!(
                        loudest <= reach && reach < 4.0,
                        "{feedback} {round}: {loudest} > {reach}"
                    );
                }
            }
        }
    }
}
