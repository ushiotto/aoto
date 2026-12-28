//! コーラス: 短い遅れをゆっくり揺らした声を、元の音に重ねる。
//!
//! ```text
//! 入力 ─┬───────────────────────────────────────────▶ 混ぜる ─▶
//!       └─▶ 履歴 ─┬─ 12 ms ＋ 揺れ (声 1) を読む ─┐        ▲
//!                 ├─ 12 ms ＋ 揺れ (声 2) を読む ─┼─ 平均 ─┘
//!                 └─ …                            ┘
//! ```
//!
//! 読みどころが動く速さが、そのまま音の高さのずれになる: 声は、速さ × 幅のぶんだけ、上下にずれては戻る。
//!
//! # 揺れの位置は、デバイスの時計
//!
//! 揺れは曲の位置からは決めない。位置から決めると、ループの折り返しと頭出しで読みどころが飛び、そのたびに音が切れる。テンポにも
//! 合わせない: 揺れは音の厚みで、拍に乗ると、かえって揺れとして聞こえる (ハードウェアのコーラスも、速さは Hz だけ)。拍に合わせて
//! 動かしたければ、トラックの LFO で値を動かせる。
//!
//! そのかわり、止めてから鳴らせば、いつも同じ位置 (0) から始まる ([`super::Unit::restart_clock`])。だから、書き出しは何度でも同じになる。
//! 前の音の余韻が残っているうちに鳴らし直したときは、残っている音が飛ばないように、前の位置と新しい位置で読んだ音を [`SWITCH`] かけてつなぐ。
//!
//! 位置は、1 周を 2^64 とする整数で持つ。1 フレームずつ進めても、休んでいるあいだをまとめて進めても、同じ値になる。
//!
//! # 声と広がり
//!
//! 声どうしは、揺れの別のところにいる: 1 周を 1 として、0・1/2・1/4・3/4 ([`Chorus::voices`])。2 つめは 1 つめのちょうど反対にいるので、2 声なら、片方が上がるあいだ、もう片方は同じだけ
//! 下がり、合わせた音の高さは動かない。位置は声の数によらないので、数を変えても、鳴っている声の揺れは飛ばない。
//!
//! 右の声は、左の声から [`RIGHT`] だけずれる。声の数がいくつでも、右の声のどれかが左の声と同じところに来ない (来れば、そこは真ん中に寄る。
//! 1/2 だと 2 声で、1/4 だと 4 声で、左右がまったく同じ音になる)。左右の入力は混ぜない: 広がりが 0 でも、元の音の左右は残る。
//!
//! # 大きさ
//!
//! 声は平均する (数で割る)。低い音は、どの声でもほとんど同じ波になるので、これより大きく足すと、声を増やすたびに低音だけが太る。
//! 平均なら、低音はそのままで、いくつ重ねても入力の大きさを (補間の山のほかは) 超えない。
//!
//! 声を元の音に戻す道 (フィードバック) はない: それはフランジャーで、別の楽器。

use std::f64::consts::FRAC_PI_2;

use aoto_core::{ParamId, SampleRate, MAX_CHORUS_DEPTH_MS, MAX_CHORUS_VOICES};

use super::delay::{frames_of, ROUNDING};
use super::history::{History, Tanks};
use super::{finite, peak, DevicePlan, Frame};
use crate::route::SWITCH;

/// 揺れの中心の遅れ (ms)。幅の上限より長いので、いちばん浅いところでも 2 ms はある: 元の音と打ち消し合って、櫛形に聞こえるところまで
/// 近づかない。
const CENTER_MS: f64 = 12.0;

/// 広がり 1 のとき、右の声が左の声からずれる量 (1 周を 1 として)。
const RIGHT: f64 = 0.375;

/// 4 点の補間 ([`between`]) が、いちばん大きくする割合: 真ん中を読むときの、係数の絶対値の和。
const OVERSHOOT: f64 = 1.25;

/// 揺れの 1 周。
const CYCLE: f64 = 18_446_744_073_709_551_616.0;

/// 揺れの `cycles` 周 (0 から 1 まで) を、位置の単位に直す。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "負にならず、1 周より短い"
)]
fn turn(cycles: f64) -> u64 {
    (cycles * CYCLE) as u64
}

/// 4 半周ぶんの位置。
const QUARTER: u64 = 1 << 62;

/// 揺れの位置が `phase` のときの正弦。
///
/// 級数の 11 次まで (誤差は 6e-8、読みどころでは 1 フレームの 1 万分の 1 より小さい)。足し算と掛け算だけなので、`sin` より速く、
/// どの OS でも同じ値になる。
#[expect(
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    reason = "1 周の後ろ半分を負の側に読む。53 ビットで足りる"
)]
#[inline]
fn sway(phase: u64) -> f64 {
    // 4 半周を 1 として、-2 から 2。山と谷の外は、折り返せば、中と同じ高さ。
    let quarters = phase as i64 as f64 / QUARTER as f64;
    let folded = if quarters > 1.0 {
        2.0 - quarters
    } else if quarters < -1.0 {
        -2.0 - quarters
    } else {
        quarters
    };
    let x = folded * FRAC_PI_2;
    let square = x * x;
    // 割り算をしないように、逆数で持つ (10×11、…、4×5、2×3)。
    let series = [1.0 / 110.0, 1.0 / 72.0, 1.0 / 42.0, 1.0 / 20.0, 1.0 / 6.0];
    x * series
        .iter()
        .fold(1.0, |inner, step| 1.0 - square * step * inner)
}

/// `y1` と `y2` のあいだの、`share` のところ (4 点の 3 次補間)。
#[inline]
fn between([y0, y1, y2, y3]: [f64; 4], share: f64) -> f64 {
    let a = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c = 0.5 * (y2 - y0);
    ((a * share + b) * share + c) * share + y1
}

#[derive(Debug)]
pub(super) struct Chorus {
    history: History<2>,
    /// いちばん古い読みどころ (フレーム)。
    longest: usize,
    /// 揺れの中心 (フレーム)。
    center: f64,
    /// 揺れの位置。
    phase: u64,
    /// 鳴らし直す前の揺れの位置と、つなぎ終えるまでのフレーム数。
    leaving: Option<(u64, u32)>,
    /// 鳴らし直したとき、つなぐ長さ (フレーム)。
    fade: u32,
    step: u64,
    /// 揺れの幅 (フレーム)。
    depth: f64,
    /// 右の声のずれ。
    offset: u64,
    /// 声ごとの大きさ。合わせて 1。
    weights: [f64; MAX_CHORUS_VOICES],
    mix: f64,
}

impl Chorus {
    /// 制御側で呼ぶ (履歴を確保する)。
    pub(super) fn new(tanks: &mut Tanks, plan: &DevicePlan, rate: SampleRate) -> Self {
        let hz = f64::from(rate.hz());
        // 補間は、読みどころの 2 フレーム先まで見る。もう 1 つは、丸めのぶん。
        let longest = frames_of(CENTER_MS + f64::from(MAX_CHORUS_DEPTH_MS), hz) + 3;
        Self {
            history: History::new(tanks, (plan, 0), longest, rate),
            longest,
            center: CENTER_MS * hz / 1000.0,
            phase: 0,
            leaving: None,
            fade: SWITCH.frames(rate).max(1),
            step: 0,
            depth: 0.0,
            offset: 0,
            weights: [0.0; MAX_CHORUS_VOICES],
            mix: 0.0,
        }
    }

    /// `value` は、いまの値。
    pub(super) fn tune(&mut self, value: impl Fn(ParamId) -> f64, rate: SampleRate) {
        let hz = f64::from(rate.hz());
        self.step = turn(value(ParamId::ChorusRateHz) / hz);
        self.depth = value(ParamId::ChorusDepthMs) * hz / 1000.0;
        self.offset = turn(value(ParamId::ChorusSpread) * RIGHT);
        self.mix = value(ParamId::ChorusMix);
        // 数を変えている途中の端数は、出入りしている声の大きさ。
        let voices = value(ParamId::ChorusVoices).max(1.0);
        let mut left = voices;
        for weight in &mut self.weights {
            *weight = left.clamp(0.0, 1.0) / voices;
            left -= 1.0;
        }
    }

    /// 履歴を捨てて、揺れを頭に戻す。
    pub(super) fn clear(&mut self) {
        self.shut();
        self.phase = 0;
    }

    /// 履歴を捨てる。揺れの位置は、そのまま。
    pub(super) fn shut(&mut self) {
        self.history.clear();
        self.leaving = None;
    }

    /// `old` の続きになる。
    pub(super) fn continue_from(&mut self, old: &Self) {
        let Self {
            history,
            longest: _,
            center: _,
            phase,
            leaving,
            fade: _,
            step,
            depth,
            offset,
            weights,
            mix,
        } = self;
        history.continue_from(&old.history);
        (*phase, *leaving, *step) = (old.phase, old.leaving, old.step);
        (*depth, *offset, *mix) = (old.depth, old.offset, old.mix);
        *weights = old.weights;
    }

    pub(super) fn fork(&mut self) {
        self.history.fork();
    }

    /// [`History::join`]。
    pub(super) fn join(&mut self, twin: &Self, wait: u32, frames: u32) {
        self.history.join(&twin.history, wait, frames);
    }

    pub(super) const fn gliding(&self) -> bool {
        self.leaving.is_some()
    }

    pub(super) const fn is_at_rest(&self) -> bool {
        self.history.is_empty()
    }

    /// 揺れを頭から始める。まだ音が残っていれば、前の位置で読んだ音からつなぐ。つないでいる途中なら、始めたばかりなので、そのまま。
    pub(super) fn restart(&mut self) {
        if self.leaving.is_none() {
            self.leaving = (!self.is_at_rest()).then_some((self.phase, self.fade));
            self.phase = 0;
        }
    }

    /// 無音を `frames` フレーム通したのと同じだけ、揺れを進める。
    pub(super) const fn rest(&mut self, frames: usize) {
        self.phase = self
            .phase
            .wrapping_add(self.step.wrapping_mul(frames as u64));
    }

    /// [`super::Unit::reach`]。
    pub(super) fn reach(&self, input: f64) -> f64 {
        let held = self.history.peak(self.longest).max(input);
        (input * (1.0 - self.mix) + held * OVERSHOOT * self.mix) * ROUNDING
    }

    /// [`super::Unit::gain`]。
    pub(super) fn gain(&self) -> f64 {
        ((1.0 - self.mix) + OVERSHOOT * self.mix) * ROUNDING
    }

    /// `delay` フレーム前の音。
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "2 ms から 22 ms までのフレーム数"
    )]
    #[inline]
    fn read(&self, delay: f64, side: usize) -> f64 {
        let whole = delay as usize;
        let at = |later: usize| self.history.read((whole + later).saturating_sub(1), side);
        between([at(0), at(1), at(2), at(3)], delay - whole as f64)
    }

    /// 揺れの位置が `phase` のときの、声を合わせた音。
    #[inline]
    fn voices(&self, phase: u64) -> Frame {
        let side = |side: usize, phase: u64| {
            // 声は 0・1/2・1/4・3/4 周のところにいるので、正弦と余弦 1 つずつで足りる。
            let (sin, cos) = (sway(phase), sway(phase.wrapping_add(QUARTER)));
            let sways = [sin, -sin, cos, -cos];
            let voices = self.weights.iter().zip(sways);
            voices
                .filter(|(weight, _)| **weight > 0.0)
                .map(|(weight, sway)| weight * self.read(self.center + self.depth * sway, side))
                .sum::<f64>()
        };
        [side(0, phase), side(1, phase.wrapping_add(self.offset))]
    }

    pub(super) fn run(&mut self, buf: &mut [Frame]) {
        for frame in buf {
            *frame = finite(*frame);
            if peak(frame) <= 0.0 && self.is_at_rest() && !self.history.is_paired() {
                self.rest(1);
                continue;
            }
            let mut wet = self.voices(self.phase);
            if let Some((phase, left)) = self.leaving {
                let share = f64::from(left) / f64::from(self.fade);
                for (x, old) in wet.iter_mut().zip(self.voices(phase)) {
                    *x = *x * (1.0 - share) + old * share;
                }
                self.leaving = (left > 1).then(|| (phase.wrapping_add(self.step), left - 1));
            }
            self.rest(1);
            self.history.push(*frame);
            if self.history.is_quiet_for(self.longest) {
                // もう何も読まれない。ここで忘れておけば、無音を通し続けたのと、通さずに休んだのが、同じ状態になる。
                self.history.forget();
                self.leaving = None;
            }
            for (x, wet) in frame.iter_mut().zip(wet) {
                *x = *x * (1.0 - self.mix) + wet * self.mix;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings, ParamId, ParamValue, SampleRate};

    use super::super::history::Tanks;
    use super::super::tests::{both, id, noise, Rig};
    use super::super::{peak, DevicePlan, Frame, Unit};
    use super::OVERSHOOT;

    const RATE: u32 = 48_000;
    /// 揺れの中心 (フレーム)。
    const CENTER: f64 = 576.0;
    /// ならした直線の、1 フレームの傾き。
    const SLOPE: f64 = 1e-5;

    fn chorus(values: &[(ParamId, f32)]) -> DevicePlan {
        let mut settings = DeviceSettings::default_of(DeviceKind::Chorus);
        for (param, value) in [(ParamId::ChorusMix, 1.0)].iter().chain(values) {
            settings
                .set(*param, ParamValue::Number(*value))
                .expect("in range");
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

    fn heard(plan: DevicePlan, input: &[Frame]) -> Vec<Frame> {
        let mut rig = Rig::new(RATE);
        rig.settle(&[plan]);
        let mut out = input.to_vec();
        rig.process(&mut out);
        out
    }

    /// 声が、いま何フレーム前を読んでいるか (声の平均)。まっすぐ上がる音は、補間しても直線のままなので、出てきた値から、遅れが分かる。
    fn delays(plan: DevicePlan, frames: u32) -> Vec<Frame> {
        let ramp: Vec<Frame> = (0..frames).map(|n| [f64::from(n) * SLOPE; 2]).collect();
        let out = heard(plan, &ramp);
        let pairs = out.iter().zip(&ramp);
        pairs
            .map(|(out, input)| [0, 1].map(|side| (input[side] - out[side]) / SLOPE))
            .collect()
    }

    /// 揺れの形は、1 周のどこでも正弦。
    #[test]
    fn the_sway_is_a_sine_all_the_way_round() {
        for n in 0..1_000u32 {
            let part = f64::from(n) / 1_000.0;
            let wanted = (part * std::f64::consts::TAU).sin();
            let found = super::sway(super::turn(part));
            assert!((found - wanted).abs() < 1e-7, "{part}: {found} / {wanted}");
        }
    }

    /// 1 声の遅れは、12 ms を中心に、言われた速さと幅で揺れる。右は、広がり 1 で 3/8 周、0 で同じところ。
    #[test]
    fn one_voice_sways_at_the_rate_and_by_the_depth_asked_for() {
        for (rate, depth, spread) in [(0.8f32, 2.0f32, 1.0f32), (5.0, 10.0, 0.0), (2.0, 0.0, 1.0)] {
            let plan = chorus(&[
                (ParamId::ChorusRateHz, rate),
                (ParamId::ChorusDepthMs, depth),
                (ParamId::ChorusSpread, spread),
                (ParamId::ChorusVoices, 1.0),
            ]);
            let found = delays(plan, 48_000);
            for (n, sides) in (0..).zip(&found).skip(2_000) {
                let turn = f64::from(rate) * f64::from(n) / f64::from(RATE);
                for (side, off) in sides.iter().zip([0.0, 0.375 * f64::from(spread)]) {
                    let sway = (std::f64::consts::TAU * (turn + off)).sin();
                    let wanted = CENTER + f64::from(depth) * 48.0 * sway;
                    assert!(
                        (side - wanted).abs() < 0.05,
                        "{rate} {n}: {side} / {wanted}"
                    );
                }
            }
        }
    }

    /// 2 つめの声は、1 つめの反対にいる: 平均の遅れは動かない。声を増やしても、左右はまったく同じ音にならない。広がりが 0 なら、同じ。
    #[test]
    fn voices_oppose_each_other_and_the_sides_never_coincide() {
        for voices in [2.0, 4.0] {
            let found = delays(chorus(&[(ParamId::ChorusVoices, voices)]), 48_000);
            let still = |sides: &Frame| sides.iter().all(|x| (x - CENTER).abs() < 0.05);
            assert!(found[2_000..].iter().all(still), "{voices}");
        }
        let input = both(&noise(5, 48_000));
        for voices in [1.0, 2.0, 3.0, 4.0] {
            for (spread, least, most) in [(1.0, 0.3, 2.0), (0.0, 0.0, 0.0)] {
                let plan = chorus(&[
                    (ParamId::ChorusVoices, voices),
                    (ParamId::ChorusSpread, spread),
                ]);
                let out = heard(plan, &input);
                let apart: f64 = out.iter().map(|[l, r]| (l - r).powi(2)).sum();
                let whole: f64 = out.iter().map(|[l, r]| l * l + r * r).sum();
                let share = apart / whole;
                assert!(
                    (least..=most).contains(&share),
                    "{voices} {spread}: {share}"
                );
            }
        }
    }

    /// 声を増やしても、低い音は太らず、どの音も、入力に補間の山を掛けた大きさを超えない。左右の入力は混ざらない。
    #[test]
    fn more_voices_do_not_swell_the_bass_and_the_sides_stay_apart() {
        let bass: Vec<Frame> = (0..48_000)
            .map(|n| [(f64::from(n) * 40.0 / 48_000.0 * std::f64::consts::TAU).sin(); 2])
            .collect();
        for voices in [1.0, 2.0, 3.0, 4.0] {
            let out = heard(chorus(&[(ParamId::ChorusVoices, voices)]), &bass);
            let top = out[4_800..].iter().map(peak).fold(0.0, f64::max);
            assert!((0.8..=1.001).contains(&top), "{voices}: {top}");
            let left: Vec<Frame> = noise(9, 9_600).iter().map(|x| [*x, 0.0]).collect();
            let out = heard(chorus(&[(ParamId::ChorusVoices, voices)]), &left);
            assert!(out.iter().all(|[_, right]| *right == 0.0));
            let top = |sound: &[Frame]| sound.iter().map(peak).fold(0.0, f64::max);
            assert!(top(&out) <= top(&left) * OVERSHOOT);
        }
    }

    /// 元の音だけなら 1 ビットも変わらない。入力が止まれば、履歴の長さ (22 ms) のあとは、ちょうど 0。
    #[test]
    fn a_dry_mix_changes_nothing_and_the_tail_ends_with_the_line() {
        let input = both(&noise(2, 4_800));
        assert_eq!(heard(chorus(&[(ParamId::ChorusMix, 0.0)]), &input), input);
        let mut held = input;
        held.resize(9_600, [0.0; 2]);
        let out = heard(chorus(&[(ParamId::ChorusDepthMs, 10.0)]), &held);
        assert!(out[4_800..5_000].iter().any(|frame| peak(frame) > 0.0));
        assert!(out[4_800 + 1_060..].iter().all(|frame| *frame == [0.0; 2]));
        // 3 つめの声は、揺れのいちばん深いところ (22 ms) から始まる。ゆっくり揺らせば、そこの音も、終わりまで出る。
        let deep = chorus(&[
            (ParamId::ChorusRateHz, 0.01),
            (ParamId::ChorusDepthMs, 10.0),
            (ParamId::ChorusVoices, 3.0),
        ]);
        let out = heard(deep, &held);
        assert!(out[4_800 + 1_040..].iter().any(|frame| peak(frame) > 1e-3));
    }

    /// どの値を大きく動かしても、音は飛ばない: 値は少しずつ動き、出入りする声は、大きさで出入りする。
    #[test]
    fn moving_any_value_does_not_make_the_sound_jump() {
        let sine = |frames: std::ops::Range<u32>| -> Vec<Frame> {
            let at = |n: u32| (f64::from(n) * 200.0 / 48_000.0 * std::f64::consts::TAU).sin();
            frames.map(|n| [at(n); 2]).collect()
        };
        for (param, from, to) in [
            (ParamId::ChorusVoices, 1.0, 4.0),
            (ParamId::ChorusVoices, 4.0, 1.0),
            (ParamId::ChorusDepthMs, 0.0, 10.0),
            (ParamId::ChorusSpread, 0.0, 1.0),
            (ParamId::ChorusRateHz, 0.01, 10.0),
            (ParamId::ChorusMix, 0.0, 1.0),
        ] {
            let mut rig = Rig::new(RATE);
            rig.settle(&[chorus(&[(param, from)])]);
            let mut out = sine(0..12_000);
            rig.process(&mut out);
            rig.settle(&[chorus(&[(param, to)])]);
            let mut after = sine(12_000..24_000);
            rig.process(&mut after);
            out.extend(after);
            // 200 Hz の正弦波は、1 フレームに 0.0262 まで動く。値が動いているあいだも、その 2 倍まで。
            let steps = out[2_000..].windows(2);
            let most = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
            let most = most.fold(0.0, f64::max);
            assert!(most < 0.053, "{param} {from} → {to}: {most}");
        }
    }

    fn unit(rig: &mut Rig) -> &mut super::Chorus {
        match &mut rig.chain.slots[0].unit {
            Unit::Chorus(chorus) => chorus,
            other => panic!("{other:?}"),
        }
    }

    /// 余韻が残っているうちに鳴らし直すと、揺れは頭から始まり、残っている音は飛ばない。
    #[test]
    fn starting_again_during_the_tail_begins_the_sway_anew_without_a_click() {
        let plan = chorus(&[(ParamId::ChorusDepthMs, 10.0), (ParamId::ChorusVoices, 1.0)]);
        let mut rig = Rig::new(RATE);
        rig.settle(&[plan]);
        let tone = |n: u32| [(f64::from(n) * 200.0 / 48_000.0 * std::f64::consts::TAU).sin(); 2];
        let mut out: Vec<Frame> = (0..15_000).map(tone).collect();
        rig.process(&mut out);
        assert_ne!(unit(&mut rig).phase, 0);
        rig.chain.slots[0].unit.restart_clock();
        assert_eq!(unit(&mut rig).phase, 0);
        assert!(unit(&mut rig).gliding());
        let mut after: Vec<Frame> = (15_000..16_000).map(tone).collect();
        rig.process(&mut after[..100]);
        // つないでいる途中にもう 1 度頼まれても、また飛ばさない。
        // 値の違う計画が届いても、揺れとつなぎは、そのまま続く。
        let phase = unit(&mut rig).phase;
        rig.settle(&[chorus(&[(ParamId::ChorusMix, 0.9)])]);
        assert_eq!(unit(&mut rig).phase, phase);
        assert!(unit(&mut rig).gliding());
        rig.settle(&[plan]);
        // 並びの変わった計画では、別の部品が続きになる。
        let rate = SampleRate::clamped(RATE);
        let mut next = super::Chorus::new(&mut Tanks::default(), &plan, rate);
        next.continue_from(unit(&mut rig));
        assert_eq!((next.phase, next.leaving), (phase, unit(&mut rig).leaving));
        rig.chain.slots[0].unit.restart_clock();
        assert_eq!(unit(&mut rig).phase, phase);
        rig.process(&mut after[100..]);
        assert!(!unit(&mut rig).gliding());
        out.extend(after);
        let steps = out[14_000..].windows(2);
        let most = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
        let most = most.fold(0.0, f64::max);
        assert!(most < 0.06, "{most}");
    }

    /// 休んでいるあいだにまとめて進めた揺れの位置は、無音を 1 フレームずつ通したのと同じ。
    #[test]
    fn resting_moves_the_sway_exactly_as_silence_does() {
        let plan = chorus(&[(ParamId::ChorusRateHz, 7.3)]);
        let rigs = [(); 2].map(|()| {
            let mut rig = Rig::new(RATE);
            rig.settle(&[plan]);
            rig.process(&mut both(&noise(4, 3_000)));
            rig.process(&mut vec![[0.0; 2]; 2_000]);
            rig
        });
        let [mut run, mut rest] = rigs;
        assert!(unit(&mut run).is_at_rest());
        unit(&mut run).run(&mut vec![[0.0; 2]; 123_457]);
        rest.chain.slots[0].unit.rest(123_457, false);
        assert_eq!(unit(&mut run).phase, unit(&mut rest).phase);
        assert_ne!(unit(&mut run).phase, 0);
        // まっさらに戻せば、揺れも頭から。
        run.chain.slots[0].unit.clear();
        assert_eq!(unit(&mut run).phase, 0);
    }

    /// 出てくる音は、そのたびに言った上界を超えない: いちばん大きくなる、1 フレームおきに向きの変わる音でも。
    #[test]
    fn the_bound_holds_for_the_worst_input() {
        for (mix, depth) in [(1.0, 0.0), (1.0, 10.0), (0.5, 3.3)] {
            for rate in [8_000, 48_000] {
                let mut rig = Rig::new(rate);
                let values = [(ParamId::ChorusMix, mix), (ParamId::ChorusDepthMs, depth)];
                rig.settle(&[chorus(&values)]);
                let mut most = 0.0f64;
                let gain = unit(&mut rig).gain();
                for block in 0..200 {
                    let mut out: Vec<Frame> = (0..64)
                        .map(|n| [if (n / 2 + block) % 2 == 0 { 1.0 } else { -1.0 }; 2])
                        .collect();
                    let reach = unit(&mut rig).reach(1.0);
                    rig.process(&mut out);
                    let top = out.iter().map(peak).fold(0.0, f64::max);
                    assert!(top <= reach && top <= gain, "{mix} {rate}: {top} > {reach}");
                    most = most.max(top);
                }
                assert!(most > 0.9, "{most}");
                // 入力が止まれば、持っている音までに下がり、最後は 0。
                rig.process(&mut vec![[0.0; 2]; 2_000]);
                assert_eq!(unit(&mut rig).reach(0.0), 0.0);
            }
        }
    }
}
