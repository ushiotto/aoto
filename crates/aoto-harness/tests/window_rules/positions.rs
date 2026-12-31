//! 曲の上の位置を、文字から読むのと、`小節:拍:tick` で書くの。

use aoto_core::{BarBeatTick, Beats, Meter, SongPosition, TimeSignature};
use serde_json::json;

use super::{lined, lines, Row};

/// 欄に打つもの。`1e3` や `+1` のような、画面がわざと読まない数の書き方は入れない。
const TEXTS: &[&str] = &[
    "3:2:120", "3:2", "1:1:0", "2:1:007", "12:4:479", "9.5", "0", "128", "0.125", "", "a", "3:",
    ":2", "3:2:1:0", "3:2:", "-1:1", "1.5:1", "3:2:1.5", "NaN", "inf", "3 2", "3:b",
];
const SIGNATURES: &[(u8, u8)] = &[
    (4, 4),
    (3, 4),
    (6, 8),
    (7, 8),
    (5, 2),
    (1, 1),
    (13, 16),
    (3, 64),
];
/// 2 進の小数で、tick ちょうどにならないものも (1.025 拍 = 492 tick は、かけ算が、わずかに下へ外れる)。
const BEATS: &[f64] = &[
    0.0,
    0.25625,
    1.025,
    8.45,
    0.1,
    0.3,
    0.7,
    1.0,
    2.0 / 3.0,
    3.75,
    3.999,
    4.0,
    6.5,
    9.0,
    123.25,
    1000.1,
    86_399.9,
];

fn texts() -> Vec<Row> {
    let row = |text: &&str| {
        let read = text.parse::<SongPosition>().ok();
        Row {
            rule: "read",
            refused: read.is_none().then(|| "InvalidPosition".to_owned()),
            told: json!({"text": text, "read": read}),
        }
    };
    TEXTS.iter().map(row).collect()
}

pub fn table() -> (&'static str, String, Vec<Row>) {
    let rows = texts();
    let mut shown = Vec::new();
    for &(numerator, denominator) in SIGNATURES {
        let signature = TimeSignature::new(numerator, denominator).expect("a signature");
        for &beats in BEATS {
            let at = Beats::from_f64(beats).expect("a position");
            let BarBeatTick { bar, beat, tick } = BarBeatTick::of(at, &Meter::constant(signature));
            shown.push(json!({"beats": beats, "signature": signature, "shown": [bar, beat, tick]}));
        }
    }
    let text = format!(
        "import type {{ SongPosition, TimeSignature }} from \"../../types\";\n\n\
         /** 欄に打った文字を、CLI が読むと。読めなければ null。 */\n\
         export const POSITION_TEXTS: readonly {{ text: string; read: SongPosition | null }}[] = [\n{}];\n\n\
         /** 曲の頭からの拍を、その拍子で書いた、小節・拍・tick。 */\n\
         export const POSITIONS: readonly {{\n  beats: number;\n  signature: TimeSignature;\n  shown: readonly [number, number, number];\n}}[] = [\n{}];\n",
        lines(&rows),
        lined(shown.iter()),
    );
    ("positions.ts", text, rows)
}
