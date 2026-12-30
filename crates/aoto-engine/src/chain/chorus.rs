//! コーラス: 短い遅れをゆっくり揺らした声を、元の音に重ねる。
//!
//! ```text
//! 入力 ─┬─ 低音 ────────────────────────────────────────────▶ (＋) ─▶
//!       └─ 残り ─┬─────────────────────────────────────▶ 混ぜる ─┘
//!                └─▶ 履歴 ─┬─ 12 ms ＋ 揺れ (声 1) を読む ─┐  ▲
//!                          ├─ 12 ms ＋ 揺れ (声 2) を読む ─┼─ 平均
//!                          └─ …                            ┘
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
//! 前の音 (発音の余韻も、声に残った音も) が残っているうちに鳴らし直したときは、残っている音が飛ばないように、前の位置と新しい位置で
//! 読んだ音を [`SWITCH`] かけてつなぐ。
//!
//! 位置は、1 周を 2^64 とする整数で持つ。1 フレームずつ進めても、休んでいるあいだをまとめて進めても、同じ値になる。
//!
//! # 声と広がり
//!
//! 声どうしは、揺れの別のところにいる: 1 周を 1 として、0・1/2・1/4・3/4 ([`Chorus::voices`])。2 つめは 1 つめのちょうど反対にいるので、2 声なら、片方が上がるあいだ、もう片方は同じだけ
//! 下がり、合わせた音の高さは動かない。位置は声の数によらないので、数を変えても、鳴っている声の揺れは飛ばない。
//!
//! 右の声は、左の声から [`RIGHT`] までずれる。4 声は 1/4 周おきにいるので、1/8 周で隣の声との真ん中に来て、いちばん離れる。その先へ
//! 動かすと隣の声に近づき、1/4 周で左右がまったく同じ音に戻る。だから、つまみの上の端を 1/8 周にする: 声の数がいくつでも、上げるほど広がる。
//! 左右の入力は混ぜない: 広がりが 0 でも、元の音の左右は残る。
//!
//! 広がりを動かすと、右の読みどころは、揺れより速く動く。いちばん速く深い揺れ (10 Hz、10 ms) で読みどころは 1 フレームに 0.63 フレーム
//! まで動き、そこに 1/8 周を 50 ms で動かすぶんの 0.16 が足されても、1 を超えない: 読みどころは止まらず、逆にも進まない。
//!
//! # 低音は揺らさない
//!
//! 遅らせた音を元の音と混ぜると、12 ms が半周期になる 42 Hz あたりの音は、打ち消し合ってほとんど消える (ベースの E1 は 41 Hz)。だから、
//! 1 次のローパスで低音を分け、声には残りだけを渡す。残りは「入力 − 低音」なので、足せば元の入力に戻る。揺らさない音は、
//! 混ぜる割合によらず、そのまま出る。
//!
//! # まだ読むものがないとき
//!
//! 鳴っている途中に挿した・バイパスを解いたとき、履歴には、それまでに通りすぎた音がない。0 として読むと、音が途切れてから飛び出すので、
//! いちばん古い読みどころまで溜まるのを待つあいだは元の音のまま出し、溜まってから [`SWITCH`] かけて声を入れる ([`Chorus::filled`])。
//! 無音のあとの音では待たない: 履歴の 0 は、ほんとうに鳴っていなかった音で、待てば頭が 2 度 (元の音と声で) 鳴る。
//! バイパスしているあいだは、無音でも溜まったと数えない。
//! 並びごとつなぐとき (並列の形が変わった、並べ替えた) と、つなぐのを待つあいだに挿したものは、その並びが聞こえ始めてから数える: それまでは
//! 道の線や動かしたデバイスに残っている音が出きる途中で、来る音の時刻が飛ぶ ([`Chorus::miss_for`])。前からいるものは、溜まったまま続く。
//!
//! # 大きさ
//!
//! 声は平均する (数で割る)。低い音は、どの声でもほとんど同じ波になるので、これより大きく足すと、声を増やすたびに低音だけが太る。
//! 平均なら、低音はそのままで、いくつ重ねても入力の大きさを (補間の山のほかは) 超えない。
//!
//! 声を元の音に戻す道 (フィードバック) はない: それはフランジャーで、別の楽器。

use std::f64::consts::FRAC_PI_2;

use aoto_core::{ParamId, SampleRate, MAX_CHORUS_DEPTH_MS, MAX_CHORUS_VOICES};

use super::delay::{frames_of, one_pole, ROUNDING};
use super::effect::{no_ceiling, no_key, no_reduction, Effect, Values};
use super::history::{History, Tanks};
use super::{finite, peak, settled, Around, DevicePlan, Frame};
use crate::route::SWITCH;

/// 揺れの中心の遅れ (ms)。幅の上限より長いので、いちばん浅いところでも 2 ms はある: 元の音と打ち消し合って、櫛形に聞こえるところまで
/// 近づかない。
const CENTER_MS: f64 = 12.0;

/// 広がり 1 のとき、右の声が左の声からずれる量 (1 周を 1 として)。
const RIGHT: f64 = 0.125;

/// 低音を分けるフィルターの、いちばん低い周波数 (Hz)。つまみの下の端で、オフ (0) へ動く途中は、低音の量のほうを減らす。
const LOWEST: f64 = 20.0;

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
    /// 声の読むところが、何フレーム前まで分かっているか (通した音か、無音)。`longest` で足り、そこから `fade` かけて声を入れる。
    filled: u32,
    /// `filled` に数え始めるまでの、残りのフレーム数 ([`Chorus::miss_for`])。
    unsure: u32,
    /// 分けた低音と、1 フレームで近づく割合、揺らさずに出す割合 (オフなら 0)。
    low: Frame,
    pole: f64,
    kept: f64,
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
        let fade = SWITCH.frames(rate).max(1);
        Self {
            history: History::new(tanks, (plan, 0), longest, rate),
            longest,
            center: CENTER_MS * hz / 1000.0,
            filled: u32::MAX,
            unsure: 0,
            low: [0.0; 2],
            pole: 0.0,
            kept: 0.0,
            phase: 0,
            leaving: None,
            fade,
            step: 0,
            depth: 0.0,
            offset: 0,
            weights: [0.0; MAX_CHORUS_VOICES],
            mix: 0.0,
        }
    }

    /// 持っている音を捨てる。
    fn forget(&mut self) {
        self.history.clear();
        self.leaving = None;
        self.low = [0.0; 2];
    }

    /// 無音を `frames` フレーム通したのと同じだけ、揺れを進める。
    fn go_on(&mut self, frames: usize) {
        self.phase = self
            .phase
            .wrapping_add(self.step.wrapping_mul(frames as u64));
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        let unsure = self.unsure.min(frames);
        self.unsure -= unsure;
        self.filled = self.filled.saturating_add(frames - unsure);
    }

    /// 声の入っている割合。
    #[inline]
    fn present(&self) -> f64 {
        let since = (self.filled as usize).saturating_sub(self.longest);
        if since >= self.fade as usize {
            1.0
        } else {
            since as f64 / f64::from(self.fade)
        }
    }

    /// `frame` の低音のうち、揺らさずに出すもの。
    #[inline]
    fn split(&mut self, frame: Frame) -> Frame {
        if self.kept <= 0.0 {
            self.low = [0.0; 2];
            return self.low;
        }
        for (low, x) in self.low.iter_mut().zip(frame) {
            *low = settled(*low + self.pole * (x - *low));
        }
        self.low.map(|low| low * self.kept)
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
                self.go_on(1);
                continue;
            }
            let low = self.split(*frame);
            let mix = self.mix * self.present();
            let mut wet = self.voices(self.phase);
            if let Some((phase, left)) = self.leaving {
                let share = f64::from(left) / f64::from(self.fade);
                for (x, old) in wet.iter_mut().zip(self.voices(phase)) {
                    *x = *x * (1.0 - share) + old * share;
                }
                self.leaving = (left > 1).then(|| (phase.wrapping_add(self.step), left - 1));
            }
            self.go_on(1);
            let mut rest = *frame;
            for (x, low) in rest.iter_mut().zip(low) {
                *x -= low;
            }
            self.history.push(rest);
            if self.history.is_quiet_for(self.longest) {
                // もう何も読まれない。ここで忘れておけば、無音を通し続けたのと、通さずに休んだのが、同じ状態になる。
                self.history.forget();
                self.leaving = None;
            }
            for ((x, rest), wet) in frame.iter_mut().zip(rest).zip(wet) {
                // 割合が 0 なら、ちょうど元の音。
                *x = (*x - rest * mix) + wet * mix;
            }
        }
    }
}

impl Effect for Chorus {
    const BLENDS_ITSELF: bool = false;

    fn fresh(tanks: &mut Tanks, plan: &DevicePlan, rate: SampleRate) -> Self {
        Self::new(tanks, plan, rate)
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    fn rest(&mut self, frames: usize, shut: bool) {
        if !shut {
            self.go_on(frames);
        }
    }

    fn miss(&mut self) {
        self.shut();
    }

    fn copy_from(&mut self, old: &Self) {
        let Self {
            history,
            longest: _,
            center: _,
            filled,
            unsure,
            low,
            pole,
            kept,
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
        (*filled, *low, *pole, *kept) = (old.filled, old.low, old.pole, old.kept);
        *weights = old.weights;
        *unsure = old.unsure;
    }

    /// 持っている音を捨てて、揺れを頭に戻す。聞き逃した音があるかどうかは、これでは変わらない。
    fn clear(&mut self) {
        self.forget();
        self.phase = 0;
    }

    /// 音が、通らずに過ぎていく。持っている音を捨てる。揺れの位置は、そのまま。
    fn shut(&mut self) {
        self.forget();
        (self.filled, self.unsure) = (0, 0);
    }

    /// `value` は、いまの値。
    fn tune(&mut self, _plan: &DevicePlan, values: Values<'_>, rate: SampleRate) {
        let value = |param| values.get(param);
        let hz = f64::from(rate.hz());
        self.step = turn(value(ParamId::ChorusRateHz) / hz);
        self.depth = value(ParamId::ChorusDepthMs) * hz / 1000.0;
        self.offset = turn(value(ParamId::ChorusSpread) * RIGHT);
        self.mix = value(ParamId::ChorusMix);
        let corner = value(ParamId::ChorusDryBelowHz);
        self.pole = one_pole(corner.max(LOWEST), hz);
        self.kept = (corner / LOWEST).clamp(0.0, 1.0);
        // 数を変えている途中の端数は、出入りしている声の大きさ。
        let voices = value(ParamId::ChorusVoices).max(1.0);
        let mut left = voices;
        for weight in &mut self.weights {
            *weight = left.clamp(0.0, 1.0) / voices;
            left -= 1.0;
        }
    }

    /// 分けた低音は、見なくてよい: 残っているあいだは「入力 − 低音」が 0 でなく、履歴は空にならない。
    fn is_at_rest(&self) -> bool {
        self.history.is_empty()
    }

    /// 低音は、いま持っているものと入力の大きいほうを、残りは、それと入力の和を超えない。
    fn reach(&self, _shut: bool, input: f64) -> f64 {
        let low = if self.kept > 0.0 {
            peak(&self.low).max(input)
        } else {
            0.0
        };
        let held = self.history.peak(self.longest).max(input + low);
        (input * (1.0 - self.mix) + (low + held * OVERSHOOT) * self.mix) * ROUNDING
    }

    fn gain(&self, _shut: bool) -> f64 {
        let low = if self.kept > 0.0 { 1.0 } else { 0.0 };
        ((1.0 - self.mix) + (low + (1.0 + low) * OVERSHOOT) * self.mix) * ROUNDING
    }

    fn gliding(&self) -> bool {
        self.leaving.is_some()
    }

    /// 揺れを頭から始める。まだ音が残っていれば、前の位置で読んだ音からつなぐ。つないでいる途中なら、始めたばかりなので、そのまま。
    fn restart_clock(&mut self) {
        if self.leaving.is_none() {
            self.leaving = (!self.is_at_rest()).then_some((self.phase, self.fade));
            self.phase = 0;
        }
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
        if self.unsure > 0 {
            self.unsure = self.unsure.max(frames);
        }
    }

    /// ここまでは無音だった: 履歴の 0 は、足りない音ではない。
    fn follow_silence(&mut self) {
        (self.filled, self.unsure) = (u32::MAX, 0);
    }

    /// これから `frames` フレームのあいだに通る音も、まだ、続いて出る音ではない: 溜まったと数えない。
    fn miss_for(&mut self, frames: u32) {
        (self.filled, self.unsure) = (0, frames);
    }

    no_reduction!();
    no_ceiling!();
    no_key!();
}

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings, ParamId, ParamValue, SampleRate};

    use super::super::effect::Effect;
    use super::super::history::Tanks;
    use super::super::tests::{both, id, noise, Rig};
    use super::super::{peak, DevicePlan, Frame, Unit};

    const RATE: u32 = 48_000;
    /// 揺れの中心 (フレーム)。
    const CENTER: f64 = 576.0;
    /// 4 点の補間が、入力の大きさを超えうる割合 (真ん中の係数 -1/16、9/16、9/16、-1/16 の絶対値の和)。
    const PEAK: f64 = 1.25;
    /// ならした直線の、1 フレームの傾き。
    const SLOPE: f64 = 1e-5;

    /// 揺れた声だけを、低音まで。ほかは既定。
    fn chorus(values: &[(ParamId, f32)]) -> DevicePlan {
        let mut settings = DeviceSettings::default_of(DeviceKind::Chorus);
        let wet = [(ParamId::ChorusMix, 1.0), (ParamId::ChorusDryBelowHz, 0.0)];
        for (param, value) in wet.iter().chain(values) {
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

    /// 1 声の遅れは、12 ms を中心に、言われた速さと幅で揺れる。右は、広がり 1 で 1/8 周、0 で同じところ。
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
                for (side, off) in sides.iter().zip([0.0, 0.125 * f64::from(spread)]) {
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
            assert!(top(&out) <= top(&left) * PEAK);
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
            (ParamId::ChorusDryBelowHz, 0.0, 500.0),
            (ParamId::ChorusDryBelowHz, 500.0, 0.0),
            (ParamId::ChorusDryBelowHz, 20.0, 150.0),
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

    /// `hz` の、`frames` フレームめの値。
    fn tone(hz: f64, rate: u32, frame: u32) -> Frame {
        [(f64::from(frame) * hz / f64::from(rate) * std::f64::consts::TAU).cos(); 2]
    }

    /// 隣のフレームとの、いちばん大きな差。
    fn steepest(sound: &[Frame]) -> f64 {
        let steps = sound.windows(2).flat_map(|pair| {
            let [before, after] = [pair[0], pair[1]];
            [0, 1].map(|side| (after[side] - before[side]).abs())
        });
        steps.fold(0.0, f64::max)
    }

    /// 鳴っているところでバイパスを解くと、読むところまで音が溜まるまでは元の音のまま。溜まってから声が入る: 音は途切れず、飛ばない。
    /// はじめからバイパスしていても、途中でバイパスしても同じ。
    #[test]
    fn a_voice_with_nothing_to_read_yet_leaves_the_dry_sound_in_place() {
        for rate in [8_000, 44_100, 48_000, 96_000, 192_000] {
            for (depth, mix) in [(0.0, 1.0), (10.0, 1.0), (2.0, 0.5)] {
                for first in [true, false] {
                    let on = chorus(&[(ParamId::ChorusDepthMs, depth), (ParamId::ChorusMix, mix)]);
                    let off = DevicePlan {
                        bypassed: true,
                        ..on
                    };
                    let mut rig = Rig::new(rate);
                    let mut now = 0;
                    let mut play = |rig: &mut Rig, plan, ms: u32| {
                        rig.settle(&[plan]);
                        let from = now;
                        now += ms * rate / 1_000;
                        let input: Vec<Frame> = (from..now).map(|n| tone(100.0, rate, n)).collect();
                        let mut out = input.clone();
                        rig.process(&mut out);
                        (input, out)
                    };
                    if !first {
                        play(&mut rig, on, 100);
                    }
                    play(&mut rig, off, 100);
                    let (input, out) = play(&mut rig, on, 200);
                    let case = format!("{rate} {depth} {mix} {first}");
                    let filled = 22 * rate as usize / 1_000;
                    for (n, (out, input)) in out.iter().zip(&input).take(filled).enumerate() {
                        assert!((out[0] - input[0]).abs() < 1e-12, "{case}: {n}");
                    }
                    assert_ne!(out[2 * filled..], input[2 * filled..], "{case}");
                    let most = steepest(&out) / steepest(&input);
                    assert!(most < 2.0, "{case}: {most}");
                    // どの 1 周期 (10 ms) にも、音がある。
                    let turns = out.chunks_exact(rate as usize / 100);
                    let least = turns.map(|turn| turn.iter().map(peak).fold(0.0, f64::max));
                    let least = least.fold(f64::INFINITY, f64::min);
                    assert!(least > 0.2, "{case}: {least}");
                }
            }
        }
    }

    /// 無音のあとの音は、頭から声だけになる: 声が読む無音は、足りない音ではない。元の音を足すと、頭が 2 度鳴る。
    #[test]
    fn after_silence_the_first_sound_of_a_full_mix_is_the_voice_alone() {
        let still = chorus(&[(ParamId::ChorusDepthMs, 0.0)]);
        let input = both(&noise(3, 4_000));
        let mut rig = Rig::new(RATE);
        rig.settle(&[still]);
        for rest in [0, 1, 5_000] {
            rig.process(&mut vec![[0.0; 2]; rest]);
            let mut out = input.clone();
            out.resize(8_000, [0.0; 2]);
            rig.process(&mut out);
            assert!(out[..576].iter().all(|frame| *frame == [0.0; 2]), "{rest}");
            for (n, (out, input)) in out[576..].iter().zip(&input).enumerate() {
                assert!((out[0] - input[0]).abs() < 1e-6, "{rest} {n}");
            }
        }
    }

    /// 音が止まっているあいだにバイパスを解いて待ち終えていれば、次の音は、頭から声だけになる。1 フレームずつ通しても、まとめて
    /// 休んでも同じ。並びの変わった計画の、別の部品も、待っているところを引き継ぐ。
    #[test]
    fn silence_fills_the_line_as_well_as_sound_does() {
        let still = chorus(&[(ParamId::ChorusDepthMs, 0.0)]);
        for rests in [false, true] {
            let mut rig = Rig::new(RATE);
            rig.settle(&[still]);
            rig.process(&mut both(&noise(8, 2_000)));
            unit(&mut rig).shut();
            assert!(unit(&mut rig).is_at_rest());
            assert_eq!(unit(&mut rig).present(), 0.0);
            let next = |own: &mut super::Chorus| {
                let rate = SampleRate::clamped(RATE);
                let mut next = super::Chorus::new(&mut Tanks::default(), &still, rate);
                next.copy_from(own);
                next.present()
            };
            assert_eq!(next(unit(&mut rig)), 0.0);
            // 22 ms と 5 ms。
            let mut wait = vec![[0.0; 2]; 1_300];
            if rests {
                unit(&mut rig).rest(wait.len(), false);
            } else {
                unit(&mut rig).run(&mut wait);
            }
            assert_eq!(next(unit(&mut rig)), 1.0);
            let mut out = both(&noise(3, 1_000));
            rig.process(&mut out);
            assert!(out[..576].iter().all(|frame| *frame == [0.0; 2]), "{rests}");
        }
    }

    /// バイパスしてすぐ休んでも、分けた低音は残らない: 解いたあとの音は、はじめて鳴らしたときと同じ。
    #[test]
    fn the_low_part_does_not_outlive_a_bypass() {
        let plan = chorus(&[(ParamId::ChorusDryBelowHz, 20.0)]);
        let input = both(&noise(9, 3_000));
        let mut rig = Rig::new(RATE);
        rig.settle(&[plan]);
        rig.process(&mut vec![[0.5; 2]; 2_000]);
        unit(&mut rig).shut();
        unit(&mut rig).rest(5_000, false);
        // 揺れの位置だけを、頭にそろえる。
        unit(&mut rig).restart_clock();
        let mut out = input.clone();
        rig.process(&mut out);
        assert_eq!(out, heard(plan, &input));
    }

    /// チェーンをまっさらに戻したら、溜まりきっていなくても、はじめて鳴らしたときと同じ。
    #[test]
    fn a_cleared_chain_does_not_wait() {
        let plan = chorus(&[]);
        let input = both(&noise(9, 3_000));
        let mut rig = Rig::new(RATE);
        rig.settle(&[plan]);
        unit(&mut rig).shut();
        rig.process(&mut input[..100].to_vec());
        assert_eq!(unit(&mut rig).present(), 0.0);
        rig.chain.clear();
        let mut out = input.clone();
        rig.process(&mut out);
        assert_eq!(out, heard(plan, &input));
    }

    /// 揺らさない低音の端は、言われた周波数にある: 段の音は、時定数 (1 / 2πf) で 63.2 % まで、待たずに出てくる。
    #[test]
    fn the_corner_is_at_the_frequency_asked_for() {
        for (hz, frames) in [(20.0, 382), (100.0, 76), (500.0, 15)] {
            let plan = chorus(&[(ParamId::ChorusDryBelowHz, hz)]);
            let out = heard(plan, &[[1.0; 2]; 400]);
            let risen = out[frames - 1][0];
            assert!((risen - 0.632).abs() < 0.03, "{hz}: {risen}");
        }
    }

    /// 低音を分けるのをやめて、また始めても、やめる前の低音は出てこない。40 Hz の音が鳴っていても、出し入れで飛ばない。
    #[test]
    fn turning_the_split_off_and_on_leaves_nothing_behind() {
        for (rate, hz) in [(48_000, 150.0), (48_000, 500.0), (192_000, 500.0)] {
            let on = chorus(&[(ParamId::ChorusDryBelowHz, hz)]);
            let mut rig = Rig::new(rate);
            let mut now = 0;
            let mut out = Vec::new();
            for plan in [on, chorus(&[]), on, chorus(&[])] {
                rig.settle(&[plan]);
                let next = now + rate / 10 + rate / 160;
                let mut part: Vec<Frame> = (now..next).map(|n| tone(40.0, rate, n)).collect();
                rig.process(&mut part);
                now = next;
                out.extend(part);
            }
            // 声が入ってくる段は、除く。
            let steps = steepest(&out[rate as usize / 25..]) * f64::from(rate) / 48_000.0;
            assert!(steps < 0.012, "{rate} {hz}: {steps}");
            rig.process(&mut vec![[0.0; 2]; rate as usize / 10]);
            assert!(unit(&mut rig).is_at_rest());
            rig.settle(&[on]);
            rig.process(&mut vec![[0.0; 2]; rate as usize / 10]);
            // 揺れの位置だけを、頭にそろえる。
            unit(&mut rig).restart_clock();
            let mut again = both(&noise(6, 2_000));
            let mut fresh = Rig::new(rate);
            fresh.settle(&[on]);
            let mut first = again.clone();
            rig.process(&mut again);
            fresh.process(&mut first);
            assert_eq!(again, first);
        }
    }

    /// 1 声の右の読みどころは、どの値をどう動かしても、前へ進む (逆に読まない)。
    #[test]
    fn the_read_point_never_runs_backwards() {
        for rate in [44_100, 48_000, 96_000, 192_000] {
            for (hz, depth) in [(10.0, 10.0), (5.0, 10.0), (0.5, 10.0), (10.0, 4.0)] {
                for (from, to) in [((0.0, depth), (1.0, depth)), ((0.0, 0.0), (1.0, depth))] {
                    let plan = |(spread, depth): (f32, f32)| {
                        chorus(&[
                            (ParamId::ChorusVoices, 1.0),
                            (ParamId::ChorusRateHz, hz),
                            (ParamId::ChorusSpread, spread),
                            (ParamId::ChorusDepthMs, depth),
                        ])
                    };
                    let mut rig = Rig::new(rate);
                    let mut now = 0u32;
                    let mut out = Vec::new();
                    // 揺れのいろいろなところで動かす。
                    for turn in 0..24 {
                        rig.settle(&[plan(if turn % 2 == 0 { from } else { to })]);
                        let next = now + rate * 67 / 1_000;
                        let mut ramp: Vec<Frame> = (now..next).map(|n| [f64::from(n); 2]).collect();
                        rig.process(&mut ramp);
                        now = next;
                        out.extend(ramp);
                    }
                    let filled = 30 * rate as usize / 1_000;
                    for side in [0, 1] {
                        let steps = out[filled..].windows(2);
                        let least = steps.map(|pair| pair[1][side] - pair[0][side]);
                        let least = least.fold(f64::INFINITY, f64::min);
                        assert!(least > 0.1, "{rate} {hz} {depth} {side}: {least}");
                    }
                }
            }
        }
    }

    /// 左右の違いの割合: 0 で左右が同じ、1 で、左右に関わりがない。
    fn width(plan: DevicePlan, input: &[Frame]) -> f64 {
        let out = heard(plan, input);
        let apart: f64 = out.iter().map(|[l, r]| (l - r).powi(2)).sum();
        let whole: f64 = out.iter().map(|[l, r]| l * l + r * r).sum();
        apart / whole
    }

    /// 広がりを上げるほど、左右は離れる。声がいくつでも、途中で真ん中に戻らない。
    ///
    /// 左右の遅れの差 (既定の幅で 1.5 ms まで) が半周期を超えない音では、上げただけ離れる。雑音では、わずかに上げるだけで離れきり、
    /// そこから戻らない。
    #[test]
    fn more_spread_is_never_narrower_however_many_voices() {
        let chord = |n: u32| {
            let parts = [101.0, 173.0, 311.0].map(|hz| tone(hz, RATE, n)[0]);
            [parts.iter().sum::<f64>() / 3.0; 2]
        };
        // 揺れ 1 周ぶん。
        let chord: Vec<Frame> = (0..24_000).map(chord).collect();
        let noise = both(&noise(1, 12_000));
        for voices in [1.0, 2.0, 3.0, 4.0] {
            let widths = |depth: f32, input: &[Frame]| {
                let at = |spread: f32| {
                    let plan = chorus(&[
                        (ParamId::ChorusVoices, voices),
                        (ParamId::ChorusDepthMs, depth),
                        (ParamId::ChorusSpread, spread),
                        (ParamId::ChorusRateHz, 2.0),
                    ]);
                    width(plan, input)
                };
                let widths: Vec<f64> = (0..=6u8).map(|n| at(f32::from(n) / 6.0)).collect();
                println!("{voices} {depth}: {widths:.4?}");
                assert_eq!(widths[0], 0.0);
                widths
            };
            let found = widths(2.0, &chord);
            assert!(found.is_sorted_by(|a, b| a < b), "{voices}: {found:?}");
            for depth in [2.0, 10.0] {
                let found = widths(depth, &noise);
                let least = found[1..].iter().copied().fold(f64::INFINITY, f64::min);
                assert!(least > 0.9, "{voices} {depth}: {found:?}");
            }
        }
    }

    /// 既定のつまみで、`hz` の音が何 dB になるか。揺れ 1 周ぶん。
    fn level(voices: f32, mix: f32, hz: f64) -> f64 {
        let plan = chorus(&[
            (ParamId::ChorusVoices, voices),
            (ParamId::ChorusMix, mix),
            (ParamId::ChorusDryBelowHz, 150.0),
        ]);
        let input: Vec<Frame> = (0..64_800).map(|n| tone(hz, RATE, n)).collect();
        let energy = |sound: &[Frame]| {
            let part = sound[4_800..].as_flattened();
            part.iter().map(|x| x * x).sum::<f64>()
        };
        10.0 * (energy(&heard(plan, &input)) / energy(&input)).log10()
    }

    /// 低音は抜けない: 揺らさない端より下では、既定のつまみで、どの声の数でも、元の音より 6 dB と下がらない。元の音だけなら、0 dB。
    #[test]
    fn the_bass_keeps_its_level_at_the_defaults() {
        let bass = [30.0, 41.2, 50.0, 62.0, 75.0, 90.0, 104.0, 125.0, 150.0];
        let above = [208.0, 291.0, 400.0, 800.0, 2_000.0, 5_000.0, 10_000.0];
        for voices in [1.0, 2.0, 3.0, 4.0] {
            let found = bass.map(|hz| level(voices, 0.5, hz));
            println!(
                "{voices}: {found:.1?} | {:.1?}",
                above.map(|hz| level(voices, 0.5, hz))
            );
            assert!(
                found.iter().all(|db| (-6.0..1.0).contains(db)),
                "{voices}: {found:?}"
            );
            assert!(bass
                .map(|hz| level(voices, 0.0, hz))
                .iter()
                .all(|db| *db == 0.0));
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
        next.copy_from(unit(&mut rig));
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
        // 7.3 Hz の揺れが、通したフレームのぶんだけ進んでいる。
        let turns = 7.3 * f64::from(3_000 + 2_000 + 123_457) / f64::from(RATE);
        let found = unit(&mut rest).phase as f64 / 2f64.powi(64);
        assert!((found - turns.fract()).abs() < 1e-6, "{found} / {turns}");
        // まっさらに戻せば、揺れも頭から。
        run.chain.slots[0].unit.clear();
        assert_eq!(unit(&mut run).phase, 0);
    }

    /// 出てくる音は、そのたびに言った上界を超えない: いちばん大きくなる、1 フレームおきに向きの変わる音でも。
    #[test]
    fn the_bound_holds_for_the_worst_input() {
        // 低音を分けると、分けた低音 (入力まで) と、残り (入力の 2 倍まで) の声が足される。
        for (mix, depth, dry_below, most_of_all) in [
            (1.0, 0.0, 0.0, PEAK),
            (1.0, 10.0, 0.0, PEAK),
            (0.5, 3.3, 0.0, 0.5 + 0.5 * PEAK),
            (1.0, 3.3, 500.0, 1.0 + 2.0 * PEAK),
            (0.0, 3.3, 500.0, 1.0),
        ] {
            for rate in [8_000, 48_000] {
                let mut rig = Rig::new(rate);
                let values = [
                    (ParamId::ChorusMix, mix),
                    (ParamId::ChorusDepthMs, depth),
                    (ParamId::ChorusDryBelowHz, dry_below),
                ];
                rig.settle(&[chorus(&values)]);
                let mut most = 0.0f64;
                let gain = unit(&mut rig).gain(false);
                for block in 0..200 {
                    let mut out: Vec<Frame> = (0..64)
                        .map(|n| [if (n / 2 + block) % 2 == 0 { 1.0 } else { -1.0 }; 2])
                        .collect();
                    let reach = unit(&mut rig).reach(false, 1.0);
                    rig.process(&mut out);
                    let top = out.iter().map(peak).fold(0.0, f64::max);
                    assert!(top <= reach && top <= gain, "{mix} {rate}: {top} > {reach}");
                    let own = most_of_all * 1.000_01;
                    assert!(reach <= own && gain <= own, "{mix} {rate}: {reach} {gain}");
                    most = most.max(top);
                }
                assert!(most > 0.9, "{most}");
                // 入力が止まれば、持っている音までに下がり、分けた低音も消えて、最後は 0。
                rig.process(&mut vec![[0.0; 2]; 4_000]);
                assert_eq!(unit(&mut rig).reach(false, 0.0), 0.0);
            }
        }
    }
}
