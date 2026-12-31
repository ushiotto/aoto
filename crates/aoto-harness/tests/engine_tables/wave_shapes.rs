//! `WAVE_SHAPES.ts` — ウェーブテーブルの表の絵 (`aoto_pcm::wave_text`)。

use std::fmt::Write as _;

use aoto_core::WaveTable;
use aoto_engine::voices::{drawn_waves, NARROWEST};
use aoto_pcm::table::{MAX_WAVETABLE_FRAMES, WAVETABLE_SIZE};
use aoto_pcm::{wave_columns, wave_text, WAVE_LETTERS, WAVE_TOP};

pub fn wave_shapes(header: &str) -> String {
    let mut rows = String::new();
    for table in WaveTable::ALL {
        writeln!(rows, "  {}: [", table.name()).expect("a string");
        for wave in drawn_waves(table) {
            let points = wave_text(&wave);
            writeln!(rows, "    \"{points}\",").expect("a string");
        }
        rows.push_str("  ],\n");
    }
    format!(
        "{header}import type {{ WaveTable }} from \"./WaveTable\";\n\n\
         /** `WAVE_SHAPES` の高さを表す文字。先頭が下の端、末尾が上の端で、真ん中が 0。 */\n\
         export const WAVE_LEVELS = \"{WAVE_LETTERS}\";\n\n\
         /** ワープ 1 で、周期の前半が縮む先 (周期に対する割合)。 */\n\
         export const WAVE_NARROWEST = {NARROWEST};\n\n\
         /** 表にする音声ファイルの、波形 1 周期のフレーム数。 */\n\
         export const WAVE_CYCLE = {WAVETABLE_SIZE};\n\n\
         /** 1 つの表に並べられる、波形の数の上限。 */\n\
         export const WAVE_MOST = {MAX_WAVETABLE_FRAMES};\n\n\
         /** ウェーブテーブルの表ごとの、並んだ波形の 1 周期。同じ幅ごとの、いちばん低いところと高いところが 1 文字ずつ。 */\n\
         export const WAVE_SHAPES: {{ readonly [table in WaveTable]: readonly string[] }} = {{\n{rows}}};\n"
    )
}

/// 絵は、上の端まで使い、ほとんど切れず、隣の波形とは違う。
#[test]
fn the_pictures_fill_the_plot_and_differ() {
    for table in WaveTable::BUILT.iter().copied() {
        let waves = drawn_waves(table);
        assert_eq!(waves.len(), 16);
        let points: Vec<f64> = waves
            .iter()
            .flat_map(|own| wave_columns(own))
            .flatten()
            .collect();
        let over = points.iter().filter(|own| own.abs() > WAVE_TOP).count();
        assert!(
            over * 100 < points.len(),
            "{table:?}: {over} points are cut"
        );
        for wave in &waves {
            let peak = wave.iter().fold(0.0_f64, |peak, own| peak.max(own.abs()));
            assert!(peak > 0.3 * WAVE_TOP, "{table:?}: {peak}");
        }
        assert!(waves
            .windows(2)
            .any(|own| wave_text(&own[0]) != wave_text(&own[1])));
    }
}
