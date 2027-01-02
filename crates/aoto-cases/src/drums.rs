//! テンポと 1 拍めの推定が答えられる、いちばん短い太鼓。

/// 4/4 の太鼓を `bars` 小節: 低い音が 1 拍め、中ほどの音が 3 拍め、高い小さな音が 8 分ごと。はじめの `late` 拍は切り落とす (弱起の音を作る)。
/// 値は 1.0 まで。テンポは `beat` (1 拍のフレーム数) で決める。
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "正の長さと、1.0 までの値"
)]
pub fn drums(rate: u32, beat: usize, bars: usize, late: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; beat * 4 * bars];
    let mut hit = |from: usize, hz: f64, size: f64, seconds: f64| {
        let long = seconds * f64::from(rate);
        for (at, value) in out.iter_mut().skip(from).take(long as usize).enumerate() {
            let turn = at as f64 * hz / f64::from(rate) * std::f64::consts::TAU;
            // はじめの山までを速く: 打音の頭が、鳴り始めに見つかる。
            let fall = (1.0 - at as f64 / long).powi(2);
            *value += (turn.sin() * size * fall) as f32;
        }
    };
    for eighth in 0..bars * 8 {
        let from = eighth * beat / 2;
        hit(from, 7_000.0, 0.08, 0.02);
        match eighth % 8 {
            0 => hit(from, 70.0, 0.9, 0.15),
            4 => hit(from, 900.0, 0.35, 0.08),
            _ => {}
        }
    }
    out.split_off(late * beat)
}
