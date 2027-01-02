//! 台形積分のステートバリアブルフィルター。フィルターのデバイスと、コンプレッサーの鍵が使う。

use aoto_core::Filter;

use super::{settled, Frame};

/// 台形積分のステートバリアブルフィルターから、これから先に出うる、いちばん大きな音 ([`super::Unit::reach`])。
/// 出力は `m0·入力 + m1·v1 + m2·v2` (`v1`・`v2` は、バンドパスとローパスの出力)、入力は `input` を超えない。
///
/// - 状態の余韻: 入力が 0 なら `ic1² + ic2²` は増えない。`(v1, v2)` は前後の状態の真ん中なので、その長さも超えない。
/// - 入力のぶん: `v1` と `v2` のインパルス応答の絶対値の和は、どの周波数でも `3/k` と `2 + 2/k` を超えない
///   (`the_gain_of_a_band_never_exceeds_its_bound` が測る)。
pub(super) fn ring_reach(
    k: f64,
    [m0, m1, m2]: [f64; 3],
    ic1: &Frame,
    ic2: &Frame,
    input: f64,
) -> f64 {
    let side = |index: usize| {
        let of = |frame: &Frame| frame.get(index).copied().unwrap_or(0.0);
        of(ic1).hypot(of(ic2))
    };
    let state = side(0).max(side(1));
    m1.hypot(m2) * state + driven(k, [m0, m1, m2]) * input
}

/// [`ring_reach`] の、入力のぶんの倍率。
pub(super) fn driven(k: f64, [m0, m1, m2]: [f64; 3]) -> f64 {
    m0.abs() + m1.abs() * 3.0 / k + m2.abs() * (2.0 + 2.0 / k)
}

/// ステートバリアブルフィルター (台形積分)。カットオフやレゾナンスをどう動かしても発散しない。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Svf {
    kind: Filter,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
}

impl Svf {
    pub(super) fn new(
        kind: Filter,
        cutoff_hz: f64,
        resonance: f64,
        sample_rate: f64,
    ) -> Option<Self> {
        (kind != Filter::Off).then(|| Self::tuned(kind, cutoff_hz, resonance, sample_rate))
    }

    /// 係数。`kind` がオフでも作る: 種類をオフへつないでいるあいだも、積分器は動いている ([`Self::blend`])。
    pub(super) fn tuned(kind: Filter, cutoff_hz: f64, resonance: f64, sample_rate: f64) -> Self {
        let cutoff = cutoff_hz.clamp(1.0, sample_rate * 0.49);
        let g = (std::f64::consts::PI * cutoff / sample_rate).tan();
        // レゾナンス 0 で Q = 0.5 (山なし)、1 で Q = 25。
        let k = 2.0 - 1.96 * resonance.clamp(0.0, 1.0);
        let a1 = 1.0 / (1.0 + g * (g + k));
        Self {
            kind,
            k,
            a1,
            a2: g * a1,
            a3: g * g * a1,
        }
    }

    pub(super) const fn k(&self) -> f64 {
        self.k
    }

    /// 出力に混ざる、入力・`v1`・`v2` の重み ([`Self::out`] と同じもの)。
    pub(super) const fn mix(&self) -> [f64; 3] {
        match self.kind {
            Filter::Off => [1.0, 0.0, 0.0],
            Filter::Lowpass => [0.0, 0.0, 1.0],
            Filter::Bandpass => [0.0, 1.0, 0.0],
            Filter::Highpass => [1.0, -self.k, -1.0],
        }
    }

    /// 入力 `x` と積分器の値から、バンドパスとローパスの出力 (`v1`、`v2`)。次の積分器の値は `2·v1 - ic1` と `2·v2 - ic2`。
    #[inline]
    fn turn(&self, x: f64, ic1: f64, ic2: f64) -> (f64, f64) {
        let v3 = x - ic2;
        let v1 = self.a1 * ic1 + self.a2 * v3;
        let v2 = ic2 + self.a2 * ic1 + self.a3 * v3;
        (v1, v2)
    }

    /// 種類が `kind` のときの出力。どの種類も、同じ積分器から取る。
    #[inline]
    fn out(&self, kind: Filter, x: f64, (v1, v2): (f64, f64)) -> f64 {
        match kind {
            Filter::Off => x,
            Filter::Lowpass => v2,
            Filter::Bandpass => v1,
            Filter::Highpass => x - self.k * v1 - v2,
        }
    }

    /// 片側の 1 サンプルを通す。
    ///
    /// 入力が (正の) 0 のあいだだけ、余韻の終わりを見る: 鳴っているあいだは、積分器の計算に何も足さない。
    /// 消えきったあと (積分器が 0 で、入力も 0) は、計算しない: 計算しても、積分器も出力も (正の) 0 のまま (係数はどれも正)。
    #[inline]
    fn tick(&self, x: &mut f64, ic1: &mut f64, ic2: &mut f64) {
        self.tick_as(|x, turned| self.out(self.kind, x, turned), x, ic1, ic2);
    }

    /// [`Self::tick`] の、出力を `out(入力, (v1, v2))` で取るもの。
    #[inline]
    fn tick_as(
        &self,
        out: impl Fn(f64, (f64, f64)) -> f64,
        x: &mut f64,
        ic1: &mut f64,
        ic2: &mut f64,
    ) {
        let silent = x.to_bits() == 0;
        if silent && ic1.to_bits() == 0 && ic2.to_bits() == 0 {
            return;
        }
        let (v1, v2) = self.turn(*x, *ic1, *ic2);
        *x = out(*x, (v1, v2));
        let (a, b) = (2.0 * v1 - *ic1, 2.0 * v2 - *ic2);
        (*ic1, *ic2) = if silent {
            (settled(a), settled(b))
        } else {
            (a, b)
        };
    }

    /// `buf` を、その場で通す。係数は左右で同じ、積分器は左右別々。
    pub(super) fn run(&self, ic1: &mut Frame, ic2: &mut Frame, buf: &mut [Frame]) {
        let ([mut left_1, mut right_1], [mut left_2, mut right_2]) = (*ic1, *ic2);
        for [left, right] in buf {
            self.tick(left, &mut left_1, &mut left_2);
            self.tick(right, &mut right_1, &mut right_2);
        }
        *ic1 = [left_1, right_1];
        *ic2 = [left_2, right_2];
    }

    /// 1 フレームを、種類ごとの割合 `shares` ([`Filter::ALL`] の順。和は 1) で混ぜて通す。オフの割合は、元の音。
    pub(super) fn blend(
        &self,
        shares: &[f64; Filter::ALL.len()],
        ic1: &mut Frame,
        ic2: &mut Frame,
        frame: &mut Frame,
    ) {
        let mixed = |x: f64, turned: (f64, f64)| {
            let kinds = Filter::ALL.into_iter().zip(shares);
            kinds
                .map(|(kind, share)| share * self.out(kind, x, turned))
                .sum()
        };
        for ((x, ic1), ic2) in frame.iter_mut().zip(ic1).zip(ic2) {
            self.tick_as(mixed, x, ic1, ic2);
        }
    }
}
