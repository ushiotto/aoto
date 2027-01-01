//! 曲がった線の、定義そのもの: 答え合わせ用の、遅い読み方。アプリの式 (`aoto_core::Bend`) は使わない。

/// 曲がり `bend` (-1 から 1) の区間を `part` (0 から 1) まで進んだところの高さ (区間の頭が 0、終わりが 1)。
///
/// 決まりは 2 つ。まん中の高さは `1 / (1 + e^(k/2))` (`k` は、下がる区間で `8 bend`、上がる区間で `-8 bend`)。まん中で切った 2 つは、曲がりが半分の、
/// 同じ形。だから、`part` のある側を取って半分にすることをくり返せば着く。
#[must_use]
pub fn bent(bend: f64, rising: bool, part: f64) -> f64 {
    let mut rate = bend * if rising { -8.0 } else { 8.0 };
    let (mut low, mut high) = (0.0, 1.0);
    let mut left = part;
    for _ in 0..60 {
        let middle = low + (high - low) / (1.0 + (rate / 2.0).exp());
        left *= 2.0;
        if left < 1.0 {
            high = middle;
        } else {
            left -= 1.0;
            low = middle;
        }
        rate /= 2.0;
    }
    low + (high - low) * left
}
