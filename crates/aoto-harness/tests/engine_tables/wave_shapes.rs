//! `WAVE_SHAPES.ts` — ウェーブテーブルの表の絵 (`aoto_engine::voices::wave_outlines`)。
//!
//! 数を並べると大きいので、高さ 1 つを 1 文字にする: 文字の番号が、下の端 (0) から上の端までの高さ。

use std::fmt::Write as _;

use aoto_core::WaveTable;
use aoto_engine::voices::{wave_outlines, NARROWEST};

/// 点の高さを表す文字。真ん中が 0。
const LEVELS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// 1 周期を分ける幅の数。
const COLUMNS: usize = 128;
/// 上の端の値。どの波形も、大きさ (RMS) は 1/√3 で、これより高い山は、いちばん荒い表にだけある。
const TOP: f64 = 1.8;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 から LEVELS の長さまでに寄せてある"
)]
fn letter(value: f64) -> char {
    let most = (LEVELS.len() - 1) as f64;
    let level = (f64::midpoint(value / TOP, 1.0) * most)
        .round()
        .clamp(0.0, most);
    char::from(LEVELS.as_bytes()[level as usize])
}

pub fn wave_shapes(header: &str) -> String {
    let mut rows = String::new();
    for table in WaveTable::ALL {
        writeln!(rows, "  {}: [", table.name()).expect("a string");
        for wave in wave_outlines(table, COLUMNS) {
            let points: String = wave.into_iter().flatten().map(letter).collect();
            writeln!(rows, "    \"{points}\",").expect("a string");
        }
        rows.push_str("  ],\n");
    }
    format!(
        "{header}import type {{ WaveTable }} from \"./WaveTable\";\n\n\
         /** `WAVE_SHAPES` の高さを表す文字。先頭が下の端、末尾が上の端で、真ん中が 0。 */\n\
         export const WAVE_LEVELS = \"{LEVELS}\";\n\n\
         /** ワープ 1 で、周期の前半が縮む先 (周期に対する割合)。 */\n\
         export const WAVE_NARROWEST = {NARROWEST};\n\n\
         /** ウェーブテーブルの表ごとの、並んだ波形の 1 周期。同じ幅ごとの、いちばん低いところと高いところが 1 文字ずつ。 */\n\
         export const WAVE_SHAPES: {{ readonly [table in WaveTable]: readonly string[] }} = {{\n{rows}}};\n"
    )
}

/// 絵は、上の端まで使い、ほとんど切れず、隣の波形とは違う。
#[test]
fn the_pictures_fill_the_plot_and_differ() {
    for table in WaveTable::BUILT.iter().copied() {
        let waves = wave_outlines(table, COLUMNS);
        assert_eq!(waves.len(), 16);
        let points: Vec<f64> = waves.concat().concat();
        let over = points.iter().filter(|own| own.abs() > TOP).count();
        assert!(
            over * 100 < points.len(),
            "{table:?}: {over} points are cut"
        );
        for wave in &waves {
            let peak = wave
                .concat()
                .iter()
                .fold(0.0_f64, |peak, own| peak.max(own.abs()));
            assert!(peak > 0.3 * TOP, "{table:?}: {peak}");
        }
        let drawn =
            |wave: &Vec<[f64; 2]>| -> String { wave.concat().into_iter().map(letter).collect() };
        assert!(waves.windows(2).any(|own| drawn(&own[0]) != drawn(&own[1])));
    }
}
