//! イコライザー: 2 次のバンド 6 つを直列に通す。低いほうから、ローカット、ローシェルフ、ベル 1、ベル 2、ハイシェルフ、ハイカット。
//!
//! # 形: 台形積分のステートバリアブルフィルター
//!
//! どのバンドも、[`super::svf::Svf`] と同じ積分器 2 つ (`ic1`、`ic2`) に、出力の混ぜ方 (`m0`、`m1`、`m2`) を足したもの。
//! 直接型 (係数と、過去の入出力を持つ形) ではなくこの形にしたのは、つまみを動かしている最中のため:
//!
//! - **係数をどう動かしても発散しない。** 入力が 0 のとき、1 フレームで `ic1² + ic2²` はちょうど `4·g·k·v1²` だけ減る。`g` と `k` は
//!   正なので、フレームごとに別の周波数・Q・ゲインにしても、増えることがない
//!   (`the_energy_of_a_band_never_grows_whatever_the_parameters_do` が確かめる)。直接型の状態は係数に依る大きさを持つので、
//!   周波数を大きく動かすと、状態の読み替えで跳ねる。
//! - **途中の音が跳ねない。** 状態が増えなくても、出力は大きくなりうる: 共振しているバンドの積分器は、入力の `1/k` 倍に
//!   膨らんでいて、それを出力に混ぜる係数 (`m1`、`m2`) のほうが先に大きくなると、中身が抜けきるまで、そのぶん大きな音が出る
//!   (Q 20 → 0.1 で +43 dB)。そこで、積分器が出力に効く重み ([`Coefficients::weights`]) が増えるときは、同じ割合だけ中身を
//!   縮める ([`Band::rescale`])。どの値をどう動かしても、途中のピークは、落ち着いているときの +18 dB まで
//!   (`the_output_peak_is_bounded_while_any_knob_moves`)。
//! - **低い周波数で桁が落ちない。** 状態がそのまま帯域とローパスの出力なので、768 kHz で 20 Hz のバンドも同じ形で済む。
//!
//! 周波数特性は、同じ設定の RBJ の 2 次フィルターと同じ (どちらも、アナログの伝達関数を中心周波数で合わせた双一次変換)。
//! 式は [`Shape::magnitude`] にあり、画面が曲線を描くときも同じ式を使う。
//!
//! # ナイキスト周波数の近く
//!
//! 中心周波数は、サンプルレートの [`MAX_RATIO`] 倍で抑える (8 kHz で 20 kHz のバンドは、3.92 kHz のバンドになる)。
//! `tan` の値は 32 ほどで止まり、係数はどの設定・どのレートでも有限 (`every_coefficient_is_finite_over_the_whole_parameter_space`)。
//!
//! # 切と 0 dB
//!
//! 切のバンドと 0 dB のバンドは、計算もせず、音を 1 ビットも変えずに通す。入・切は、値の表が決める時間をかけて、
//! 通した音と通す前の音をつなぐ。

use aoto_core::{BandSwitch, EqSettings, SampleRate};

use super::effect::{
    no_ceiling, no_clock, no_history, no_key, no_latency, no_reduction, Effect, Values,
};
use super::{settled, Around, DevicePlan, Frame, Smoothed, Tanks};

/// 中心周波数の上限 (サンプルレートとの比)。
const MAX_RATIO: f64 = 0.49;

/// バンドの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    LowCut,
    LowShelf,
    Bell,
    HighShelf,
    HighCut,
}

/// バンドの並び。値は [`EqSettings`] の項目の順 (バンドごとに、入・切、周波数、(あれば) ゲイン、Q) に来る。
const SHAPES: [Shape; 6] = [
    Shape::LowCut,
    Shape::LowShelf,
    Shape::Bell,
    Shape::Bell,
    Shape::HighShelf,
    Shape::HighCut,
];

/// `hz` のところで合わせた、アナログの周波数 (双一次変換の `tan`)。
fn warp(hz: f64, rate: f64) -> f64 {
    (std::f64::consts::PI * hz.clamp(1.0, rate * MAX_RATIO) / rate).tan()
}

impl Shape {
    const fn has_gain(self) -> bool {
        matches!(self, Self::LowShelf | Self::Bell | Self::HighShelf)
    }

    /// 値の数: 入切、周波数、(あれば) ゲイン、Q。
    const fn count(self) -> usize {
        if self.has_gain() {
            4
        } else {
            3
        }
    }

    /// `first` 番めから並ぶ、このバンドの値。
    fn knobs(self, first: usize, now: impl Fn(usize) -> f64) -> Knobs {
        Knobs {
            level: now(first),
            hz: now(first + 1),
            db: if self.has_gain() { now(first + 2) } else { 0.0 },
            q: now(first + self.count() - 1),
        }
    }

    /// 伝達関数の大きさ。`w` は、中心周波数を 1 としたアナログの周波数、`a` は `10^(dB / 40)`。
    ///
    /// | 形 | `H(s)` |
    /// | --- | --- |
    /// | ローカット | `s² / (s² + s/Q + 1)` |
    /// | ハイカット | `1 / (s² + s/Q + 1)` |
    /// | ベル | `(s² + s·A/Q + 1) / (s² + s/(A·Q) + 1)` |
    /// | ローシェルフ | `A · (s² + s·√A/Q + A) / (A·s² + s·√A/Q + 1)` |
    /// | ハイシェルフ | `A · (A·s² + s·√A/Q + 1) / (s² + s·√A/Q + A)` |
    fn magnitude(self, w: f64, a: f64, q: f64) -> f64 {
        // `c2·s² + c1·s + c0` の、`s = jw` での大きさ。
        let poly = |c2: f64, c1: f64, c0: f64| (c0 - c2 * w * w).hypot(c1 * w);
        let slope = a.sqrt() / q;
        match self {
            Self::LowCut => w * w / poly(1.0, 1.0 / q, 1.0),
            Self::HighCut => 1.0 / poly(1.0, 1.0 / q, 1.0),
            Self::Bell => poly(1.0, a / q, 1.0) / poly(1.0, 1.0 / (a * q), 1.0),
            Self::LowShelf => a * poly(1.0, slope, a) / poly(a, slope, 1.0),
            Self::HighShelf => a * poly(a, slope, 1.0) / poly(1.0, slope, a),
        }
    }
}

/// 設定 1 つぶんの係数。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Coefficients {
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
    m0: f64,
    m1: f64,
    m2: f64,
}

impl Coefficients {
    const THROUGH: Self = Self {
        k: 1.0,
        a1: 1.0,
        a2: 0.0,
        a3: 0.0,
        m0: 1.0,
        m1: 0.0,
        m2: 0.0,
    };

    /// `g` は中心周波数の [`warp`]、`a` は `10^(dB / 40)`。
    fn new(shape: Shape, g: f64, a: f64, q: f64) -> Self {
        let (g, k, [m0, m1, m2]) = match shape {
            Shape::LowCut => (g, 1.0 / q, [1.0, -1.0 / q, -1.0]),
            Shape::HighCut => (g, 1.0 / q, [0.0, 0.0, 1.0]),
            Shape::Bell => {
                let k = 1.0 / (q * a);
                (g, k, [1.0, k * (a * a - 1.0), 0.0])
            }
            Shape::LowShelf => {
                let k = 1.0 / q;
                (g / a.sqrt(), k, [1.0, k * (a - 1.0), a * a - 1.0])
            }
            Shape::HighShelf => {
                let k = 1.0 / q;
                let m1 = k * (1.0 - a) * a;
                (g * a.sqrt(), k, [a * a, m1, 1.0 - a * a])
            }
        };
        let a1 = 1.0 / (1.0 + g * (g + k));
        Self {
            k,
            a1,
            a2: g * a1,
            a3: g * g * a1,
            m0,
            m1,
            m2,
        }
    }
}

impl Coefficients {
    /// 2 つの積分器の中身が、出力に効く重み: そのまま混ざるぶん (`m1`、`m2`) と、もう片方の積分器を回って出てくるぶん
    /// (回って出てくる大きさは、`k` が 1 より大きければ `1/k` 倍まで) の、大きいほう。
    fn weights(&self) -> [f64; 2] {
        let across = (1.0 / self.k).min(1.0);
        let (m1, m2) = (self.m1.abs(), self.m2.abs());
        [m1.max(m2 * across), m2.max(m1 * across)]
    }
}

/// バンドの、いまの値。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Knobs {
    /// 入で 1、切で 0。
    level: f64,
    hz: f64,
    db: f64,
    q: f64,
}

/// 値から 1 度だけ計算して、値が変わるまで使い回すもの。
#[derive(Debug, Clone, Copy)]
struct Kept {
    from: f64,
    made: f64,
}

impl Kept {
    /// まだ何からも計算していない (NaN は、どの値とも等しくない)。
    const NONE: Self = Self {
        from: f64::NAN,
        made: 0.0,
    };

    #[expect(
        clippy::float_cmp,
        reason = "同じ値から計算し直さないためなので、ちょうど同じかを見る"
    )]
    fn of(&mut self, from: f64, make: impl FnOnce() -> f64) -> f64 {
        if self.from != from {
            *self = Self { from, made: make() };
        }
        self.made
    }
}

#[derive(Debug, Clone, Copy)]
struct Band {
    shape: Shape,
    /// 周波数の [`warp`] と、ゲインの `10^(dB / 40)`: 係数の計算の、大半を占める。レートは、エンジンを作ってから変わらない。
    warped: Kept,
    gained: Kept,
    /// 最後に音を通したとき、音を変えなかった。積分器は、どの係数にとっても効き始めるときの状態 ([`Self::run`])。
    rested: bool,
    /// `coefficients` を作った値。
    knobs: Knobs,
    coefficients: Coefficients,
    ic1: Frame,
    ic2: Frame,
    /// 最後に入った音。
    last: Frame,
}

impl Band {
    const fn new(shape: Shape) -> Self {
        Self {
            shape,
            warped: Kept::NONE,
            gained: Kept::NONE,
            rested: false,
            knobs: Knobs {
                level: 0.0,
                hz: 0.0,
                db: 0.0,
                q: 0.0,
            },
            coefficients: Coefficients::THROUGH,
            ic1: [0.0; 2],
            ic2: [0.0; 2],
            last: [0.0; 2],
        }
    }

    /// 値を `knobs` にする。変わらなければ、係数を作り直さない。
    fn tune(&mut self, knobs: Knobs, rate: f64) {
        if knobs == self.knobs {
            return;
        }
        self.knobs = knobs;
        if self.rested && self.is_flat() {
            // 効き始めるまで、係数は使わない。`rescale` しても、積分器は `-0.0` が `0.0` になるだけで、音には出ない。
            return;
        }
        let g = self.warped.of(knobs.hz, || warp(knobs.hz, rate));
        let a = self.gained.of(knobs.db, || 10f64.powf(knobs.db / 40.0));
        let next = Coefficients::new(self.shape, g, a, knobs.q);
        self.rescale(&next);
        self.coefficients = next;
    }

    /// 係数が `next` になる前に、出力に効く重みが増えるぶんだけ、積分器の中身を縮める (増やすことはない)。
    ///
    /// `ic2` を縮める先は、[`Self::floor`]。
    fn rescale(&mut self, next: &Coefficients) {
        let shrink = |old: f64, new: f64| if new > old { old / new } else { 1.0 };
        let ([old_1, old_2], [new_1, new_2]) = (self.coefficients.weights(), next.weights());
        let (first, second) = (shrink(old_1, new_1), shrink(old_2, new_2));
        for x in &mut self.ic1 {
            *x *= first;
        }
        let floors = self.floor();
        for (x, floor) in self.ic2.iter_mut().zip(floors) {
            *x = floor + (*x - floor) * second;
        }
    }

    /// 出力に何も足さない `ic2`。ローカットとハイシェルフは、低い音 (`ic2` は入力と同じになる) を打ち消しで消すので、
    /// いまの入力 (0 にすると、打ち消しが外れて、消してあった音が出る)。ほかの形では 0。
    fn floor(&self) -> Frame {
        match self.shape {
            Shape::LowCut | Shape::HighShelf => self.last,
            Shape::LowShelf | Shape::Bell | Shape::HighCut => [0.0; 2],
        }
    }

    /// 音を変えないか (切か、0 dB)。
    fn is_flat(&self) -> bool {
        self.knobs.level <= 0.0 || (self.shape.has_gain() && self.knobs.db == 0.0)
    }

    fn clear(&mut self) {
        self.ic1 = [0.0; 2];
        self.ic2 = [0.0; 2];
        self.last = [0.0; 2];
    }

    /// 片側の 1 サンプルを通す。入力が 0 のあいだの終わり方は、[`super::svf::Svf::tick`] と同じ。
    #[inline]
    fn tick(c: &Coefficients, level: f64, x: &mut f64, ic1: &mut f64, ic2: &mut f64) {
        let silent = x.to_bits() == 0;
        if silent && ic1.to_bits() == 0 && ic2.to_bits() == 0 {
            return;
        }
        let v3 = *x - *ic2;
        let v1 = c.a1 * *ic1 + c.a2 * v3;
        let v2 = *ic2 + c.a2 * *ic1 + c.a3 * v3;
        let next = (2.0 * v1 - *ic1, 2.0 * v2 - *ic2);
        let y = c.m0 * *x + c.m1 * v1 + c.m2 * v2;
        *x = if level < 1.0 {
            *x + level * (y - *x)
        } else {
            y
        };
        (*ic1, *ic2) = if silent {
            (settled(next.0), settled(next.1))
        } else {
            next
        };
    }

    /// 音を変えないまま、`last` で終わる音を通した。積分器は、効き始めるときの状態にしておく。
    fn rest(&mut self, last: Frame) {
        self.last = last;
        self.ic1 = [0.0; 2];
        self.ic2 = self.floor();
        self.rested = true;
    }

    /// 値の変わらない、続いたフレームを通す。
    fn run(&mut self, buf: &mut [Frame]) {
        let last = buf.last().map_or(self.last, |last| *last);
        if self.is_flat() {
            self.rest(last);
            return;
        }
        (self.last, self.rested) = (last, false);
        let (c, level) = (self.coefficients, self.knobs.level);
        let ([mut left_1, mut right_1], [mut left_2, mut right_2]) = (self.ic1, self.ic2);
        for [left, right] in buf {
            Self::tick(&c, level, left, &mut left_1, &mut left_2);
            Self::tick(&c, level, right, &mut right_1, &mut right_2);
        }
        self.ic1 = [left_1, right_1];
        self.ic2 = [left_2, right_2];
    }

    /// 1 フレームだけの [`Self::run`]。値が毎フレーム動くときのもので、係数も状態も写さない。音を変えないバンドの状態は、`shown` の
    /// ときだけ残す: 次に値が替わるか、呼ぶ側が通し終える前のフレーム。
    #[inline]
    fn pass(&mut self, frame: &mut Frame, shown: bool) {
        if self.is_flat() {
            if shown {
                self.rest(*frame);
            }
            return;
        }
        (self.last, self.rested) = (*frame, false);
        let (c, level) = (&self.coefficients, self.knobs.level);
        let [left, right] = frame;
        let ([left_1, right_1], [left_2, right_2]) = (&mut self.ic1, &mut self.ic2);
        Self::tick(c, level, left, left_1, left_2);
        Self::tick(c, level, right, right_1, right_2);
    }
}

/// EQ 1 つぶんの状態と係数。
#[derive(Debug, Clone)]
pub(super) struct Eq {
    bands: [Band; SHAPES.len()],
}

impl Eq {
    pub(super) fn new() -> Self {
        Self {
            bands: SHAPES.map(Band::new),
        }
    }

    /// いまの値 ([`EqSettings`] の項目の順) から係数を作る。値の変わらないバンドは作り直さない。
    pub(super) fn turn(&mut self, values: &[Smoothed], rate: f64) {
        let mut first = 0;
        for band in &mut self.bands {
            let now = |index| values.get(index).map_or(0.0, Smoothed::current);
            band.tune(band.shape.knobs(first, now), rate);
            first += band.shape.count();
        }
    }

    /// 値の動かないあいだは、バンドごとに終わりまで通す: 音を変えないバンド (多くは、これ) を、1 度で済ませられる。
    pub(super) fn run(&mut self, buf: &mut [Frame]) {
        for band in &mut self.bands {
            band.run(buf);
        }
    }
}

impl Effect for Eq {
    const BLENDS_ITSELF: bool = false;

    fn fresh(_tanks: &mut Tanks, _plan: &DevicePlan, _rate: SampleRate) -> Self {
        Self::new()
    }

    fn copy_from(&mut self, old: &Self) {
        self.clone_from(old);
    }

    fn shut(&mut self) {
        self.clear();
    }

    fn tune(&mut self, _plan: &DevicePlan, values: Values<'_>, rate: SampleRate) {
        self.turn(values.all(), rate.hz().into());
    }

    fn shape(&mut self, _around: Around<'_>, _plan: &DevicePlan, _gate: f64, buf: &mut [Frame]) {
        self.run(buf);
    }

    fn gliding(&self) -> bool {
        false
    }

    fn clear(&mut self) {
        self.bands.iter_mut().for_each(Band::clear);
    }

    /// これから先に出うる、いちばん大きな音。バンドを順にたどる。
    fn reach(&self, _shut: bool, input: f64) -> f64 {
        self.bands.iter().fold(input, |input, band| {
            if band.is_flat() {
                return input;
            }
            let c = &band.coefficients;
            super::svf::ring_reach(c.k, [c.m0, c.m1, c.m2], &band.ic1, &band.ic2, input)
        })
    }

    /// 入力の小さな違いが、出力で大きくなる割合の上界。
    fn gain(&self, _shut: bool) -> f64 {
        let bands = self.bands.iter().filter(|band| !band.is_flat());
        let gains = bands.map(
            |Band {
                 coefficients: c, ..
             }| super::svf::driven(c.k, [c.m0, c.m1, c.m2]),
        );
        gains.product()
    }

    /// 余韻がないか。
    fn is_at_rest(&self) -> bool {
        let zero = |frame: &Frame| frame.iter().all(|x| x.to_bits() == 0);
        self.bands
            .iter()
            .all(|band| zero(&band.ic1) && zero(&band.ic2) && zero(&band.last))
    }

    const SWEEPS: bool = true;

    /// 通す順も、フレームごと。バンド 1 つの中では、どのフレームも 1 つ前を待つ。バンドを隣り合わせに並べると、待つあいだに、
    /// ほかのバンドの違うフレームを計算できる (バンドごとに終わりまで通すと、EQ だけで 1 割近く重かった)。
    fn sweep(
        &mut self,
        buf: &mut [Frame],
        moved: u32,
        now: impl Fn(usize, usize) -> f64,
        rate: SampleRate,
    ) {
        let rate = rate.hz().into();
        let last = buf.len().wrapping_sub(1);
        for (index, frame) in buf.iter_mut().enumerate() {
            let turned = moved >> index & 1 == 1;
            let shown = index == last || moved >> index >> 1 & 1 == 1;
            let mut first = 0;
            for band in &mut self.bands {
                if turned {
                    band.tune(band.shape.knobs(first, |value| now(value, index)), rate);
                }
                band.pass(frame, shown);
                first += band.shape.count();
            }
        }
    }

    no_clock!();
    no_history!();
    no_reduction!();
    no_ceiling!();
    no_key!();
    no_latency!();
}

/// `settings` の EQ が、`hz` の正弦波を何 dB 変えるか (値が動き終わったあと)。`rate` はサンプルレート (Hz)。
///
/// 設定だけから決まる式で、エンジンの状態は使わない (画面の曲線のためのもの)。エンジンの音がこの式どおりなことは、
/// `the_measured_response_matches_the_analytic_formula_at_every_rate` が確かめる。
#[must_use]
pub fn eq_response_db(settings: &EqSettings, hz: f64, rate: f64) -> f64 {
    let s = settings;
    let on = |switch: BandSwitch| switch == BandSwitch::Enabled;
    let bands = [
        (on(s.eq_low_cut), s.eq_low_cut_hz, 0.0, s.eq_low_cut_q),
        (
            on(s.eq_low_shelf),
            s.eq_low_shelf_hz,
            s.eq_low_shelf_db,
            s.eq_low_shelf_q,
        ),
        (on(s.eq_bell1), s.eq_bell1_hz, s.eq_bell1_db, s.eq_bell1_q),
        (on(s.eq_bell2), s.eq_bell2_hz, s.eq_bell2_db, s.eq_bell2_q),
        (
            on(s.eq_high_shelf),
            s.eq_high_shelf_hz,
            s.eq_high_shelf_db,
            s.eq_high_shelf_q,
        ),
        (on(s.eq_high_cut), s.eq_high_cut_hz, 0.0, s.eq_high_cut_q),
    ];
    let point = (std::f64::consts::PI * hz / rate).tan();
    SHAPES
        .iter()
        .zip(bands)
        .filter(|(_, (on, ..))| *on)
        .map(|(shape, (_, center, db, q))| {
            let w = point / warp(f64::from(center), rate);
            let a = 10f64.powf(f64::from(db) / 40.0);
            20.0 * shape.magnitude(w, a, f64::from(q)).log10()
        })
        .sum()
}

#[cfg(test)]
mod cookbook;

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings, ParamId, ParamValue, Range, SampleRate};
    use proptest::prelude::*;

    use super::cookbook::{Kind, Recipe};
    use super::*;

    const RATES: [u32; 7] = [8_000, 44_100, 48_000, 96_000, 192_000, 384_000, 768_000];

    /// 既定の EQ に `edits` を書いたもの。
    fn settings(edits: &[(ParamId, ParamValue)]) -> EqSettings {
        let mut device = DeviceSettings::default_of(DeviceKind::Eq);
        for (param, value) in edits {
            device.set(*param, *value).expect("in range");
        }
        match device {
            DeviceSettings::Eq(eq) => eq,
            other => panic!("{other:?}"),
        }
    }

    /// `settings` の値になりきった EQ。
    fn tuned(settings: &EqSettings, rate: u32) -> Eq {
        let device = DeviceSettings::Eq(*settings);
        let values: Vec<Smoothed> = DeviceKind::Eq
            .params()
            .iter()
            .map(|param| {
                let mut value = Smoothed::IDLE;
                let level = device.get(*param).and_then(ParamValue::level);
                value.snap(level.expect("a level"));
                value
            })
            .collect();
        let mut eq = Eq::new();
        eq.turn(&values, f64::from(rate));
        eq
    }

    /// インパルス応答の、`hz` での大きさ (dB)。
    fn measured_db(eq: &mut Eq, hz: f64, rate: u32, frames: usize) -> f64 {
        let mut buf = vec![[0.0; 2]; frames];
        buf[0] = [1.0; 2];
        eq.run(&mut buf);
        let step = std::f64::consts::TAU * hz / f64::from(rate);
        let (re, im) = buf.iter().enumerate().fold((0.0, 0.0), |(re, im), (n, x)| {
            let (sin, cos) = (step * n as f64).sin_cos();
            (re + x[0] * cos, im - x[0] * sin)
        });
        10.0 * (re * re + im * im).log10()
    }

    const ON: ParamValue = ParamValue::BandSwitch(BandSwitch::Enabled);
    const OFF: ParamValue = ParamValue::BandSwitch(BandSwitch::Disabled);

    /// バンド 1 つだけを効かせた設定と、同じ設定の RBJ の 2 次フィルター。
    fn one_band() -> Vec<(EqSettings, Recipe)> {
        let number = ParamValue::Number;
        let band = |kind, freq_hz, q, gain_db| Recipe {
            kind,
            freq_hz,
            q,
            gain_db,
        };
        vec![
            (
                settings(&[
                    (ParamId::EqLowCut, ON),
                    (ParamId::EqLowCutHz, number(250.0)),
                    (ParamId::EqLowCutQ, number(2.0)),
                ]),
                band(Kind::HighPass, 250.0, 2.0, 0.0),
            ),
            (
                settings(&[
                    (ParamId::EqLowShelfHz, number(300.0)),
                    (ParamId::EqLowShelfDb, number(-15.0)),
                    (ParamId::EqLowShelfQ, number(1.5)),
                ]),
                band(Kind::LowShelf, 300.0, 1.5, -15.0),
            ),
            (
                settings(&[
                    (ParamId::EqBell1Hz, number(1_000.0)),
                    (ParamId::EqBell1Db, number(24.0)),
                    (ParamId::EqBell1Q, number(4.0)),
                ]),
                band(Kind::Bell, 1_000.0, 4.0, 24.0),
            ),
            (
                settings(&[
                    (ParamId::EqBell2Hz, number(3_100.0)),
                    (ParamId::EqBell2Db, number(-12.0)),
                    (ParamId::EqBell2Q, number(0.5)),
                ]),
                band(Kind::Bell, 3_100.0, 0.5, -12.0),
            ),
            (
                settings(&[
                    (ParamId::EqHighShelfHz, number(2_500.0)),
                    (ParamId::EqHighShelfDb, number(9.0)),
                ]),
                band(
                    Kind::HighShelf,
                    2_500.0,
                    f64::from(std::f32::consts::FRAC_1_SQRT_2),
                    9.0,
                ),
            ),
            (
                settings(&[
                    (ParamId::EqHighCut, ON),
                    (ParamId::EqHighCutHz, number(3_500.0)),
                    (ParamId::EqHighCutQ, number(6.0)),
                ]),
                band(Kind::LowPass, 3_500.0, 6.0, 0.0),
            ),
        ]
    }

    /// エンジンの音 (インパルス応答)、公開している式、別に書いた RBJ のフィルターの 3 つが、どのレートでも同じ特性。
    #[test]
    fn the_measured_response_matches_the_analytic_formula_at_every_rate() {
        for rate in RATES {
            let hz_of = f64::from(rate);
            // 250 Hz・Q 2 の余韻が -150 dB まで減る長さ。
            let frames = rate as usize / 8;
            for (settings, twin) in one_band() {
                let mut eq = tuned(&settings, rate);
                for hz in [60.0, 250.0, 700.0, 1_000.0, 1_300.0, 3_100.0, 3_900.0] {
                    let formula = eq_response_db(&settings, hz, hz_of);
                    eq.clear();
                    let heard = measured_db(&mut eq, hz, rate, frames);
                    let rbj = twin.magnitude_db(hz, hz_of);
                    assert!(
                        (heard - formula).abs() < 1e-3,
                        "{rate} Hz, {hz} Hz: 音は {heard} dB、式は {formula} dB\n{settings:?}"
                    );
                    assert!(
                        (rbj - formula).abs() < 1e-6,
                        "{rate} Hz, {hz} Hz: RBJ は {rbj} dB、式は {formula} dB\n{settings:?}"
                    );
                }
            }
        }
        // 数で決めておく: 中心では、ベルはゲインそのもの、カットは 20·log10(Q)。シェルフの奥はゲインそのもの。
        let bands = one_band();
        let at = |index: usize, hz| eq_response_db(&bands[index].0, hz, 48_000.0);
        assert!((at(0, 250.0) - 20.0 * 2f64.log10()).abs() < 1e-9);
        assert!((at(1, 1.0) - -15.0).abs() < 1e-3);
        assert!((at(2, 1_000.0) - 24.0).abs() < 1e-9);
        assert!((at(4, 23_000.0) - 9.0).abs() < 1e-2);
        assert!((at(5, 3_500.0) - 20.0 * 6f64.log10()).abs() < 1e-9);
    }

    /// 全バンドを効かせた EQ も、バンドの特性の和 (dB)。
    #[test]
    fn the_whole_equalizer_is_the_sum_of_its_bands() {
        let number = ParamValue::Number;
        let all = settings(&[
            (ParamId::EqLowCut, ON),
            (ParamId::EqLowCutHz, number(150.0)),
            (ParamId::EqLowShelfDb, number(6.0)),
            (ParamId::EqBell1Db, number(-9.0)),
            (ParamId::EqBell2Db, number(12.0)),
            (ParamId::EqHighShelfDb, number(-4.0)),
            (ParamId::EqHighCut, ON),
        ]);
        let mut eq = tuned(&all, 48_000);
        for hz in [90.0, 400.0, 2_800.0, 9_000.0, 15_000.0] {
            eq.clear();
            let heard = measured_db(&mut eq, hz, 48_000, 12_000);
            let formula = eq_response_db(&all, hz, 48_000.0);
            assert!((heard - formula).abs() < 1e-3, "{hz}: {heard} / {formula}");
        }
    }

    /// 余韻は、非正規化数を通らずに、ちょうど 0 で終わる (落とさなければ、何秒も残る)。
    #[test]
    fn the_tail_of_a_band_ends_at_exact_zero() {
        for (settings, _) in one_band() {
            let mut eq = tuned(&settings, 48_000);
            eq.run(&mut [[1.0, -0.5]]);
            assert!(!eq.is_at_rest());
            let mut tail = vec![[0.0; 2]; 96_000];
            eq.run(&mut tail);
            assert!(eq.is_at_rest(), "{settings:?}");
            assert!(tail.iter().flatten().all(|x| *x == 0.0 || x.is_normal()));
        }
    }

    /// 値は並び順で読む: [`EqSettings`] の項目の順が、バンドの並びと合っていること。
    #[test]
    fn the_bands_read_their_own_parameters() {
        let mut expected = Vec::new();
        for (name, gain) in [
            ("eq_low_cut", false),
            ("eq_low_shelf", true),
            ("eq_bell1", true),
            ("eq_bell2", true),
            ("eq_high_shelf", true),
            ("eq_high_cut", false),
        ] {
            expected.extend([name.to_owned(), format!("{name}_hz")]);
            if gain {
                expected.push(format!("{name}_db"));
            }
            expected.push(format!("{name}_q"));
        }
        let names: Vec<_> = DeviceKind::Eq.params().iter().map(|p| p.name()).collect();
        assert_eq!(names, expected);
    }

    /// 既定の EQ と、切ったバンドは、音を 1 ビットも変えない。
    #[test]
    fn a_flat_equalizer_and_a_disabled_band_pass_the_sound_bit_for_bit() {
        let loud = ParamValue::Number(24.0);
        let disabled = settings(&[
            (ParamId::EqLowShelf, OFF),
            (ParamId::EqLowShelfDb, loud),
            (ParamId::EqBell1, OFF),
            (ParamId::EqBell1Db, loud),
        ]);
        for settings in [settings(&[]), disabled] {
            let input: Vec<Frame> = (0..500).map(|n| [f64::from(n).sin(), -0.3]).collect();
            let mut heard = input.clone();
            tuned(&settings, 48_000).run(&mut heard);
            assert_eq!(heard, input);
            assert_eq!(eq_response_db(&settings, 100.0, 48_000.0), 0.0);
        }
    }

    /// `param` の範囲の値 (端を多めに)。
    fn value(param: ParamId) -> BoxedStrategy<f64> {
        exact(param).prop_map(f64::from).boxed()
    }

    fn exact(param: ParamId) -> BoxedStrategy<f32> {
        match param.descriptor().range {
            Range::Number { min, max, .. } => prop_oneof![
                Just(min),
                Just(max),
                min..=max,
                (min.max(0.1).ln()..=max.ln()).prop_map(f32::exp)
            ]
            .boxed(),
            Range::Choice { .. } => panic!("{param} は数ではありません"),
        }
    }

    /// 値を動かしているあいだの、出力のピーク。
    #[derive(Debug, Clone, Copy)]
    struct Motion {
        /// 動かし始めてから、落ち着くまでの出力のピーク。
        peak: f64,
        /// 通り道のどこかの設定で落ち着いていたときのピークの、いちばん大きいもの (入力のピークより小さければ、入力のピーク)。
        steady: f64,
    }

    impl Motion {
        /// 落ち着いているときより、どれだけ大きいか (dB)。
        fn over_db(self) -> f64 {
            20.0 * (self.peak / self.steady).log10()
        }
    }

    /// [入なら 1・切なら 0, 周波数, ゲイン (dB), Q]。
    type Stop = [f32; 4];

    /// `path` の先頭の値で、大きさ 1・`tone` Hz の正弦波 (位相 `phase`) が落ち着くまで鳴らしてから、残りの値へ順に、エンジンと同じ
    /// なめらかさ (10 ms) で向かわせる。次の値を言うのは、`every` フレームごと (途中なら、そこから向かい直す)。
    fn moved(shape: Shape, path: &[Stop], every: u32, tone: f64, phase: f64, rate: u32) -> Motion {
        let hz_of = f64::from(rate);
        let mut values = path[0].map(|start| {
            let mut value = Smoothed::IDLE;
            value.snap(start);
            value
        });
        let mut band = Band::new(shape);
        let step = std::f64::consts::TAU * tone / hz_of;
        let mut frame = 0u32;
        let mut heard = |values: &[Smoothed; 4]| {
            let [level, hz, db, q] = values.each_ref().map(Smoothed::current);
            band.tune(Knobs { level, hz, db, q }, hz_of);
            let mut buf = [[(step * f64::from(frame) + phase).sin(); 2]];
            frame += 1;
            band.run(&mut buf);
            buf[0][0].abs()
        };
        // 切のあいだと、入・切の途中は、元の音 (とのあいだ)。
        let point = warp(tone, hz_of);
        let steady = |values: &[Smoothed; 4]| {
            let [level, hz, db, q] = values.each_ref().map(Smoothed::current);
            let a = 10f64.powf(if shape.has_gain() { db } else { 0.0 } / 40.0);
            let magnitude = shape.magnitude(point / warp(hz, hz_of), a, q);
            if level > 0.0 {
                magnitude.max(1.0)
            } else {
                1.0
            }
        };
        // いちばん遅い余韻の、6 倍の長さ。
        let [_, hz, db, q] = path[0].map(f64::from);
        let bell = if shape == Shape::Bell {
            10f64.powf(db / 40.0)
        } else {
            1.0
        };
        let k = 1.0 / (q * bell);
        let slowest = (2.0 / k).max(k) / (std::f64::consts::TAU * hz.min(MAX_RATIO * hz_of));
        let settled = 6.0 * slowest * hz_of;
        for _ in (0u32..).take_while(|n| f64::from(*n) < settled) {
            heard(&values);
        }
        let mut motion = Motion {
            peak: 0.0,
            steady: steady(&values),
        };
        let ramp = ParamId::EqBell1Q
            .descriptor()
            .smoothing
            .frames(SampleRate::clamped(rate));
        // 終わりの値に着いてから、4 周期 (か 50 ms) まで聴く。
        let last = f64::from(ramp) + (4.0 / tone).max(0.05) * hz_of;
        for (index, next) in path.iter().enumerate().skip(1) {
            for (value, target) in values.iter_mut().zip(next) {
                value.aim(*target, ramp);
            }
            let frames = if index + 1 == path.len() {
                last
            } else {
                f64::from(every)
            };
            for _ in (0u32..).take_while(|n| f64::from(*n) < frames) {
                values.iter_mut().for_each(Smoothed::advance);
                motion.steady = motion.steady.max(steady(&values));
                motion.peak = motion.peak.max(heard(&values));
            }
        }
        motion
    }

    /// 鳴っている音の真ん中で、つまみを動かす (独立レビュー #99 の表と、同じ仕組みで跳ねていたもの)。
    /// (形, 前, 後, 途中のピークが、落ち着いているときのピークを超えてよい dB)。
    /// 積分器の中身をそのままにすると、1 度に動かしたとき、上から +43、+24、+13、0、+10、+2、+36、+35 dB になる
    /// (いまは +3.0、0、0、0、0、+1.9、+7.1、+5.8 dB)。
    #[test]
    fn a_resonating_band_does_not_burst_when_its_knobs_move() {
        // (形, 前の (dB, Q), 後の (Hz, dB, Q), 上限)。前の周波数は、どれも音と同じ 110 Hz。
        let cases = [
            (Shape::Bell, (24.0, 20.0), (110.0, 24.0, 0.1), 4.0),
            (Shape::Bell, (24.0, 20.0), (110.0, 24.0, 1.0), 1.0),
            (Shape::Bell, (12.0, 8.0), (110.0, 12.0, 1.0), 1.0),
            (Shape::Bell, (24.0, 20.0), (440.0, 24.0, 20.0), 1.0),
            (Shape::LowCut, (0.0, 20.0), (110.0, 0.0, 0.1), 1.0),
            (Shape::LowShelf, (24.0, 20.0), (110.0, 24.0, 0.7), 3.0),
            (Shape::LowShelf, (0.5, 20.0), (110.0, 24.0, 20.0), 8.0),
            (Shape::HighShelf, (-0.5, 20.0), (110.0, 24.0, 20.0), 7.0),
        ];
        let mut loud = Vec::new();
        for (shape, (db, q), to, limit) in cases {
            // 1 度に動かすのと、20 回に分けて 0.3 秒かけるの。
            for steps in [1u8, 20] {
                let path: Vec<Stop> = (0..=steps)
                    .map(|n| {
                        let mix = |a: f32, b: f32| a + (b - a) * f32::from(n) / f32::from(steps);
                        [1.0, mix(110.0, to.0), mix(db, to.1), mix(q, to.2)]
                    })
                    .collect();
                let worst = (0..8)
                    .map(|n| moved(shape, &path, 720, 110.0, 0.4 * f64::from(n), 48_000))
                    .map(Motion::over_db)
                    .fold(f64::MIN, f64::max);
                println!("{shape:?} {db:+} dB Q {q} → {to:?}、{steps} 回: {worst:+.1} dB");
                if worst >= limit {
                    loud.push((shape, (db, q), to, steps, worst));
                }
            }
        }
        assert!(loud.is_empty(), "跳ねています: {loud:#?}");
    }

    fn any_stop() -> impl Strategy<Value = Stop> {
        (
            prop::bool::weighted(0.9),
            exact(ParamId::EqBell1Hz),
            exact(ParamId::EqBell1Db),
            exact(ParamId::EqBell1Q),
        )
            .prop_map(|(on, hz, db, q)| [f32::from(u8::from(on)), hz, db, q])
    }

    fn any_band() -> impl Strategy<Value = (Shape, f64, f64, f64)> {
        (
            prop::sample::select(&SHAPES[..]),
            value(ParamId::EqBell1Hz),
            value(ParamId::EqBell1Db),
            value(ParamId::EqBell1Q),
        )
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(1_000))]

        /// 鳴っている最中に、周波数・Q・ゲイン・入/切をどう動かしても (1 度に、少しずつ、途中で向きを変えて)、出力のピークは、
        /// 通り道のどこかで落ち着いているときのピーク (か、入力のピーク) の +18 dB まで。
        ///
        /// 上限いっぱいに近いのは、音の 1 周期より速く、山 (か段) を +24 dB で動かしたとき (山登りで探したいちばん大きい値は
        /// +15.7 dB)。同じ設定のフィルターに音が鳴り始めたときの跳ね (+24 dB まで) より小さい。
        #[test]
        fn the_output_peak_is_bounded_while_any_knob_moves(
            shape in prop::sample::select(&SHAPES[..]),
            stops in prop::collection::vec(any_stop(), 2..6),
            moves in (any::<bool>(), any::<bool>(), any::<bool>()),
            every in prop_oneof![Just(4_800u32), 1u32..1_000],
            (octaves, phase) in (prop_oneof![-0.2f64..0.2, -4.0f64..4.0], 0.0f64..6.3),
            rate in prop::sample::select(&[8_000u32, 48_000, 96_000][..]),
        ) {
            let mut path = stops;
            // 動かさないつまみは、先頭の値のまま。
            for index in 1..path.len() {
                for (knob, moves) in [(1, moves.0), (2, moves.1), (3, moves.2)] {
                    if !moves {
                        path[index][knob] = path[0][knob];
                    }
                }
            }
            let tone = (f64::from(path[0][1]) * octaves.exp2()).clamp(20.0, 0.45 * f64::from(rate));
            let motion = moved(shape, &path, every, tone, phase, rate);
            prop_assert!(motion.over_db() < 18.0, "{tone} Hz: {:+.1} dB {motion:?}", motion.over_db());
        }
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(4_000))]

        /// どの形・どの値・どのサンプルレート (ナイキスト周波数が中心周波数より低いレートも) でも、係数は有限で、
        /// 積分器の係数は安定な範囲にある。
        #[test]
        fn every_coefficient_is_finite_over_the_whole_parameter_space(
            (shape, hz, db, q) in any_band(),
            rate in prop_oneof![prop::sample::select(&RATES[..]), 8_000u32..=768_000],
        ) {
            let rate = f64::from(rate);
            let c = made(shape, hz, db, q, rate);
            for x in [c.a1, c.a2, c.a3, c.m0, c.m1, c.m2] {
                prop_assert!(x.is_finite(), "{c:?}");
                prop_assert!(x == 0.0 || x.is_normal(), "{c:?}");
            }
            prop_assert!(c.a1 > 0.0 && c.a1 < 1.0 && c.a2 > 0.0 && c.a3 > 0.0 && c.a3 < 1.0, "{c:?}");
            let point = warp(1_000.0, rate) / warp(hz, rate);
            prop_assert!(shape.magnitude(point, 10f64.powf(db / 40.0), q).is_finite());
        }

        /// 入力が止まったバンドの積分器の大きさは、毎フレーム別の形・周波数・ゲイン・Q にしても、増えない。
        #[test]
        fn the_energy_of_a_band_never_grows_whatever_the_parameters_do(
            steps in prop::collection::vec(any_band(), 1..40),
            start in (-1.0f64..1.0, -1.0f64..1.0),
            rate in prop::sample::select(&RATES[..]),
        ) {
            let (mut ic1, mut ic2) = start;
            for (shape, hz, db, q) in steps {
                let c = made(shape, hz, db, q, f64::from(rate));
                let before = ic1.hypot(ic2);
                Band::tick(&c, 1.0, &mut 0.0, &mut ic1, &mut ic2);
                prop_assert!(ic1.hypot(ic2) <= before * (1.0 + 1e-12), "{before} → {ic1} {ic2}");
            }
        }
    }

    /// 値からいちから作った係数。
    fn made(shape: Shape, hz: f64, db: f64, q: f64, rate: f64) -> Coefficients {
        Coefficients::new(shape, warp(hz, rate), 10f64.powf(db / 40.0), q)
    }

    /// 値が変わるたびに、いちから係数を作って、1 フレームずつ通す EQ ([`Eq::sweep`] と、使い回しの見本)。
    fn plainly(eq: &mut Eq, values: &[f64], rate: f64, frame: &mut [Frame]) {
        let mut first = 0;
        for band in &mut eq.bands {
            let knobs = band.shape.knobs(first, |index| values[index]);
            first += band.shape.count();
            if knobs != band.knobs {
                band.knobs = knobs;
                let next = made(band.shape, knobs.hz, knobs.db, knobs.q, rate);
                band.rescale(&next);
                band.coefficients = next;
            }
            // 見本は、休んでいたことを覚えない。
            band.rested = false;
            if !frame.is_empty() {
                band.run(frame);
            }
        }
    }

    /// 休んだあとで鳴ったバンドは、もう休んでいない: 音を通さないうちにゲインが 0 dB を通れば、積分器の中身はそこで縮む。
    #[test]
    fn a_band_that_has_sounded_is_no_longer_at_rest() {
        let rate = 48_000.0;
        let mut params = DeviceKind::Eq.params().iter();
        let db = params
            .position(|own| *own == ParamId::EqBell1Db)
            .expect("a gain");
        let mut values = [Smoothed::IDLE; 22];
        for (value, param) in values.iter_mut().zip(DeviceKind::Eq.params()) {
            value.snap(param.descriptor().default.level().expect("a level"));
        }
        let (mut eq, mut plain) = (Eq::new(), Eq::new());
        // 0 dB で通し、上げて通し、通さずに 0 dB を経て、また上げて通す。
        for (gain, frames) in [(0.0, 8), (6.0, 64), (0.0, 0), (12.0, 64)] {
            values[db].snap(gain);
            let sound = |at: i32| [(f64::from(at) * 0.07).sin(); 2];
            let mut buf: Vec<Frame> = (0..frames).map(sound).collect();
            let mut one = buf.clone();
            eq.turn(&values, rate);
            if !buf.is_empty() {
                eq.run(&mut buf);
            }
            plainly(
                &mut plain,
                &values.map(|value| value.current()),
                rate,
                &mut one,
            );
            assert_eq!(buf, one, "{gain} dB");
        }
    }

    /// EQ の値 1 つの動かし方: (フレーム, 値の番号, 目盛りの上の場所, 動き続けるか)。端と、0 dB にもよく当たる。
    fn motions() -> impl Strategy<Value = Vec<(usize, usize, f64, bool)>> {
        let at = prop_oneof![Just(0.0), Just(0.5), Just(1.0), 0.0..1.0];
        prop::collection::vec((0usize..600, 0usize..22, at, any::<bool>()), 1..60)
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 何フレームかまとめて通しても、係数の半ばを使い回しても、効いていないバンドの係数を作らなくても、1 フレームずつ、
        /// いちから作るのと 1 ビットも違わない (音も、積分器も)。
        #[test]
        fn a_sweep_equals_one_fresh_frame_at_a_time(
            motions in motions(),
            // まとめて通す長さと、そのあとで音を通さずに値を替えるか。替えなければ、値の変わらない区切りもまたぐ。
            sizes in prop::collection::vec((1usize..=32, prop::bool::weighted(0.3)), 1..20),
            silent in prop::collection::vec(any::<bool>(), 1..8),
            rate in prop::sample::select(&RATES),
        ) {
            let (own, rate) = (SampleRate::clamped(rate), f64::from(rate));
            prop_assert_eq!(f64::from(own.hz()), rate);
            let params = DeviceKind::Eq.params();
            prop_assert_eq!(params.len(), SHAPES.iter().map(|shape| shape.count()).sum::<usize>());
            let ranges: Vec<(f64, f64)> = params
                .iter()
                .map(|param| match param.descriptor().range {
                    Range::Number { min, max, .. } => (min.into(), max.into()),
                    Range::Choice { .. } => (0.0, 1.0),
                })
                .collect();
            let of = |index: usize, place: f64| {
                let (min, max) = ranges[index];
                min + (max - min) * place
            };
            let mut now: Vec<f64> = (0..params.len()).map(|index| of(index, 0.5)).collect();
            let mut steps = vec![0.0; params.len()];
            // フレームごとの値。
            let table: Vec<Vec<f64>> = (0..600)
                .map(|frame| {
                    for (_, index, place, on) in motions.iter().filter(|own| own.0 == frame) {
                        let to = of(*index, *place);
                        steps[*index] = if *on { (to - now[*index]) / 100.0 } else { 0.0 };
                        if !on {
                            now[*index] = to;
                        }
                    }
                    for (index, value) in now.iter_mut().enumerate() {
                        let (min, max) = ranges[index];
                        *value = (*value + steps[index]).clamp(min, max);
                    }
                    now.clone()
                })
                .collect();
            let sound = |frame: usize| {
                // 無音 (-0.0 も) と音を、かわるがわる。
                if silent[frame / 40 % silent.len()] {
                    return [0.0, -0.0];
                }
                let t = frame as f64;
                [(t * 0.7).sin(), (t * 2.9).cos() * 3.0]
            };
            let (mut swept, mut plain) = (Eq::new(), Eq::new());
            let mut before: Option<&Vec<f64>> = None;
            let (mut at, mut sizes) = (0, sizes.iter().cycle());
            while at < table.len() {
                let (size, turns) = *sizes.next().expect("a size");
                let len = size.min(table.len() - at);
                let mut moved = 0u32;
                for (frame, values) in table[at..at + len].iter().enumerate() {
                    moved |= u32::from(before != Some(values)) << frame;
                    before = Some(values);
                }
                let mut buf: Vec<Frame> = (at..at + len).map(sound).collect();
                let mut one = buf.clone();
                // エンジンと同じく、何も動かないところは `run`。
                if moved == 0 {
                    swept.run(&mut buf);
                } else {
                    swept.sweep(&mut buf, moved, |index, frame| table[at + frame][index], own);
                }
                for (frame, values) in one.iter_mut().zip(&table[at..]) {
                    plainly(&mut plain, values, rate, std::slice::from_mut(frame));
                }
                let bits = |frames: &[Frame]| -> Vec<u64> {
                    frames.as_flattened().iter().map(|x| x.to_bits()).collect()
                };
                prop_assert!(buf.as_flattened().iter().all(|x| x.is_finite()));
                prop_assert_eq!(bits(&buf), bits(&one), "from {}", at);
                for (band, own) in swept.bands.iter().zip(&plain.bands) {
                    let state = |band: &Band| bits(&[band.ic1, band.ic2, band.last]);
                    prop_assert_eq!(state(band), state(own), "{:?} after {}", band.shape, at + len);
                }
                prop_assert_eq!(swept.reach(false, 1.0).to_bits(), plain.reach(false, 1.0).to_bits());
                prop_assert_eq!(swept.gain(false).to_bits(), plain.gain(false).to_bits());
                at += len;
                if !turns {
                    continue;
                }
                // 音を通さないあいだにも、値は替わる: 切って、ほかの値も端まで動かし、また入れるまで、積分器の中身は残っている。
                for off in [true, false] {
                    let turned: Vec<f64> = (0..params.len())
                        .map(|index| match params[index].descriptor().range {
                            Range::Number { .. } if off => ranges[index].1,
                            Range::Number { .. } => table[at - 1][index],
                            Range::Choice { .. } => f64::from(u8::from(!off)),
                        })
                        .collect();
                    let mut values = [Smoothed::IDLE; 22];
                    for (value, now) in values.iter_mut().zip(&turned) {
                        value.show(*now);
                    }
                    swept.turn(&values, rate);
                    plainly(&mut plain, &turned, rate, &mut []);
                    before = None;
                }
            }
        }
    }
}
