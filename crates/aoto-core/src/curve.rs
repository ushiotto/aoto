//! 点から次の点までの曲がり ([`Bend`]) と、その式。式は、ここだけにある。
//!
//! # 式
//!
//! 曲がり `b` (-1 から 1) の区間を `p` (0 から 1) まで進んだところの高さは、`k = 8b` として
//!
//! ```text
//! (e^(k p) - 1) / (e^k - 1)     (下がる区間は k = 8b、上がる区間は k = -8b。b = 0 なら p)
//! ```
//!
//! 高さは、つまみの目盛りの上のもの (周波数なら対数) で、区間の頭を 0、終わりを 1 とする。`b` は **絵のこと** で、時間のことではない:
//! 正なら、上がる区間でも下がる区間でも、線はまっすぐより上を通る。点を動かして、上がる区間が下がる区間になっても、上のまま。
//!
//! # 切っても、同じ形
//!
//! 指数の一部は、また指数。`p` が `u` から `v` までのところだけを取り出すと、曲がり `b (v - u)` の、同じ式の区間になる。べき乗や
//! 放物線には、これがない。だから、曲がった区間を途中で切るときは、曲がりも同じ割合で分ける ([`Bend::split`])。分けた 2 つを足すと、
//! ちょうど元の曲がり: 入れて抜くことを何度くり返しても、値は動かず、範囲の外へも出ない。残る違いは、切ったところの値を `f32` に丸めたぶんだけ。
//!
//! 切った端の値が、丸めると同じになることがある (曲がりの、ほとんど動かないところ)。その区間は平らに鳴り、曲がりは持ったまま: 端が離れれば、
//! また曲がる。
//!
//! # いちばん急なところ
//!
//! 傾きは、区間の中で増えるだけか、減るだけ。`p` での傾きは、まっすぐな線の `k e^(k p) / (e^k - 1)` 倍で、多くて 8 倍 (`b = ±1` の端)。

/// 曲がりが 1 のときの `k`。まん中で、高さの 98 % に着く。
const STEEPEST: f64 = 8.0;

/// 点から次の点までの曲がり: -1 から 1。0 はまっすぐ、正は上へ、負は下へ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bend(f64);

impl Bend {
    pub const NONE: Self = Self(0.0);

    /// 書かれたとおりの曲がり。範囲に入るかは、拍や値と同じく、線を作るところが確かめる ([`crate::Envelope::new`])。
    pub(crate) fn written(bend: f64) -> Self {
        Self(bend + 0.0)
    }

    /// `bend` の曲がり。範囲の外と、数でないものは `None`。
    #[must_use]
    pub fn new(bend: f64) -> Option<Self> {
        // `-0` は `0` にする: 同じ形は、同じ書き方。
        (-1.0..=1.0).contains(&bend).then_some(Self(bend + 0.0))
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    #[must_use]
    pub fn is_none(self) -> bool {
        self.0 == 0.0
    }

    /// 区間を `share` (0 から 1) のところで切ったときの、前と後ろの曲がり。足すと、ちょうど元の曲がり。
    #[must_use]
    pub fn split(self, share: f64) -> (Self, Self) {
        // 1 度 `self` を足して引くと、前のぶんは `self` の最後の桁の倍数になり、後ろのぶんの引き算に、丸めが入らない。
        let head = (self.0 * share.clamp(0.0, 1.0) + self.0) - self.0;
        (Self(head + 0.0), Self((self.0 - head) + 0.0))
    }

    /// 切った 2 つをつなぎ直した曲がり。範囲に収める。
    #[must_use]
    pub fn joined(self, next: Self) -> Self {
        Self((self.0 + next.0).clamp(-1.0, 1.0) + 0.0)
    }

    /// 区間が `rising` (上がる) か下がるときの `k`。まっすぐなら `None`。
    #[must_use]
    pub fn rate(self, rising: bool) -> Option<f64> {
        let rate = self.0 * if rising { -STEEPEST } else { STEEPEST };
        // これより小さい曲がりは、まっすぐな線と、`f64` の桁では違わない。
        (rate.abs() > 1e-15).then_some(rate)
    }

    /// `part` (0 から 1) まで進んだところの高さ (区間の頭が 0、終わりが 1)。
    #[must_use]
    pub fn height(self, rising: bool, part: f64) -> f64 {
        self.rate(rising)
            .map_or(part, |rate| (rate * part).exp_m1() / rate.exp_m1())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn bend() -> impl Strategy<Value = Bend> {
        let own = prop_oneof![
            6 => -1.0..=1.0f64,
            2 => prop::sample::select(vec![-1.0, 1.0, 0.0, 0.5, 0.3]),
            1 => -1e-14..1e-14f64,
            1 => -1e-300..1e-300f64,
        ];
        own.prop_map(|own| Bend::new(own).expect("in range"))
    }

    /// 0 と 1 と、そのすぐそばも。
    fn share() -> impl Strategy<Value = f64> {
        prop_oneof![
            6 => 0.0..=1.0f64,
            1 => Just(0.0),
            1 => Just(1.0),
            1 => 0.0..1e-9f64,
            1 => (0.0..1e-9f64).prop_map(|own| 1.0 - own),
        ]
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(5_000))]

        /// 式は、定義 (まん中で半分に切ることのくり返し) と同じところを通る。
        #[test]
        fn the_formula_is_its_definition(bend in bend(), rising: bool, part in share()) {
            let own = bend.height(rising, part);
            let there = aoto_cases::bent(bend.get(), rising, part);
            prop_assert!((own - there).abs() < 1e-12, "{own} is not {there}");
        }

        /// 正は上、負は下。端は、ちょうど 0 と 1。
        #[test]
        fn a_bend_is_about_the_picture(bend in bend(), rising: bool, part in share()) {
            // 下がる区間では、絵の高さは逆さ。
            let drawn = |own: f64| if rising { own } else { 1.0 - own };
            let above = drawn(bend.height(rising, part)) - drawn(part);
            prop_assert!(above * bend.get().signum() >= -1e-15 || bend.is_none());
            prop_assert_eq!((bend.height(rising, 0.0), bend.height(rising, 1.0)), (0.0, 1.0));
        }

        /// 切った 2 つは、元と同じところを通り、足すと、ビットまで元に戻る。
        #[test]
        fn both_parts_of_a_cut_are_the_same_curve(
            bend in bend(), rising: bool, cut in share(), part in share(),
        ) {
            let (head, tail) = bend.split(cut);
            prop_assert_eq!(head.joined(tail).get().to_bits(), bend.get().to_bits());
            for own in [head, tail] {
                prop_assert!(own.get().abs() <= bend.get().abs());
                prop_assert!(own.is_none() || own.get().signum() == bend.get().signum());
            }
            let there = bend.height(rising, cut);
            let first = there * head.height(rising, part);
            let second = there + (1.0 - there) * tail.height(rising, part);
            prop_assert!((first - bend.height(rising, cut * part)).abs() < 1e-14);
            let after = bend.height(rising, cut + (1.0 - cut) * part);
            prop_assert!((second - after).abs() < 1e-14, "{second} is not {after}");
        }

        /// 切ってはつなぐことを、違うところで何度くり返しても、動かない。
        #[test]
        fn cutting_and_joining_never_creeps(bend in bend(), cuts in prop::collection::vec(share(), 1..40)) {
            let mut own = bend;
            for cut in cuts {
                let (head, tail) = own.split(cut);
                own = head.joined(tail);
            }
            prop_assert_eq!(own.get().to_bits(), bend.get().to_bits());
        }
    }

    #[test]
    fn only_numbers_in_range_are_bends() {
        for wrong in [1.000_001, -1.000_001, f64::NAN, f64::INFINITY] {
            assert_eq!(Bend::new(wrong), None);
        }
        assert_eq!(Bend::new(-0.0).map(|own| own.get().to_bits()), Some(0));
    }
}
