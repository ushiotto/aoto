//! ウェーブテーブルの波形の絵を、文字の並びにする。数を並べると大きいので、高さ 1 つを 1 文字にする。
//!
//! aoto の表 (`WAVE_SHAPES`、作るときに書き出す) も、音声ファイルから作った表 (アプリへの依頼) も、同じ形: 画面は、同じやり方で描く。

use crate::table::Wavetable;

/// 高さを表す文字。先頭が下の端、末尾が上の端で、真ん中が 0。
pub const WAVE_LETTERS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// 1 周期を分ける幅の数。
pub const WAVE_COLUMNS: usize = 128;
/// 上の端の値。aoto の表は、大きさ (RMS) が 1/√3 で、これより高い山は、いちばん荒い表にだけある。超えた値は、端に寄せる。
pub const WAVE_TOP: f64 = 1.8;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 から文字の数までに寄せてある"
)]
fn letter(value: f64) -> char {
    let most = WAVE_LETTERS.len() - 1;
    let level = f64::midpoint(value / WAVE_TOP, 1.0) * most as f64;
    let level = level.round().clamp(0.0, most as f64) as usize;
    WAVE_LETTERS
        .as_bytes()
        .get(level)
        .copied()
        .map_or('V', char::from)
}

/// 波形 1 周期 `wave` を [`WAVE_COLUMNS`] 等分した幅ごとの、いちばん低い値と高い値。次の幅の頭まで見るので、隣どうしはつながる。
#[must_use]
pub fn wave_columns(wave: &[f64]) -> Vec<[f64; 2]> {
    let width = wave.len() / WAVE_COLUMNS;
    let column = |index: usize| {
        let own = wave.iter().cycle().skip(index * width).take(width + 1);
        own.fold([f64::MAX, f64::MIN], |[low, high], own| {
            [low.min(*own), high.max(*own)]
        })
    };
    (0..WAVE_COLUMNS).map(column).collect()
}

/// [`wave_columns`] を、低いほう、高いほうの順の文字にしたもの。
#[must_use]
pub fn wave_text(wave: &[f64]) -> String {
    wave_columns(wave)
        .into_iter()
        .flatten()
        .map(letter)
        .collect()
}

impl Wavetable {
    /// 並んだ波形すべての、絵の文字 ([`wave_text`])。
    #[must_use]
    pub fn texts(&self) -> Vec<String> {
        (0..self.frames())
            .map(|frame| wave_text(&self.cycle(frame)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::WAVETABLE_SIZE;

    /// 段差のある波形は、段差のところだけ、幅の中に高いほうと低いほうが入る。表にしても、絵は同じ高さ (倍音を切ったぶんの波は除いて)。
    #[test]
    fn the_text_shows_the_edges_of_every_cycle() {
        let square = |level: f64| {
            (0..WAVETABLE_SIZE).map(move |at| {
                if at < WAVETABLE_SIZE / 2 {
                    level
                } else {
                    -level
                }
            })
        };
        let plain: Vec<f64> = square(0.9).collect();
        // 0.9 は上の端の半分: 61 段のうちの、上から 1/4 と 3/4。
        let text = wave_text(&plain);
        assert_eq!(text.len(), 2 * WAVE_COLUMNS);
        let (high, low) = (letter(0.9), letter(-0.9));
        let flat = [vec![high; 126], vec![low, high], vec![low; 127], vec![high]];
        assert_eq!(text, flat.concat().into_iter().collect::<String>());

        let cycles: Vec<f64> = square(0.9).chain(square(0.45)).collect();
        let table = Wavetable::from_frames(&cycles).expect("two cycles");
        let texts = table.texts();
        assert_eq!(texts.len(), 2);
        // 段差から遠いところ。
        for (text, level) in texts.iter().zip([0.9, 0.45]) {
            let far: String = text.chars().skip(60).take(8).collect();
            assert!(far.chars().all(|own| own == letter(level)), "{far}");
        }
    }

    /// 上の端を超えた値は端に寄せ、文字はいつも表にある。
    #[test]
    fn values_past_the_edge_stay_on_the_edge() {
        assert_eq!([-9.0, 0.0, 9.0].map(letter), ['0', 'V', 'z']);
    }
}
