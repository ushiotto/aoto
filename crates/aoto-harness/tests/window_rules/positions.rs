//! 曲の上の位置を、文字から読むのと、`小節:拍:tick` で書くの。

use aoto_core::{BarBeatTick, Beats, Command, Grid, Meter, Session, SongPosition, TimeSignature};
use serde_json::{json, Value};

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

/// 途中で拍子の変わる曲: 頭の拍子と、変わる拍と、そこからの拍子。3 つめと 4 つめは、小節の途中で変わる。
type Song = ((u8, u8), &'static [(f64, (u8, u8))]);
const SONGS: &[Song] = &[
    ((4, 4), &[(8.0, (3, 4))]),
    ((3, 4), &[(6.0, (7, 8)), (13.0, (4, 4)), (125.0, (5, 4))]),
    ((4, 4), &[(5.0, (6, 8)), (6.5, (4, 4))]),
    ((6, 8), &[(0.25, (13, 16)), (3.75, (3, 64)), (4.0, (5, 2))]),
];
/// 変わるところの、すぐ前とちょうどと後。
const NEAR: &[f64] = &[
    0.0, 0.25, 1.025, 3.75, 3.999, 4.0, 4.999, 5.0, 6.0, 6.5, 7.75, 8.0, 10.5, 11.0, 13.0, 40.1,
    123.25, 125.0, 130.0, 1000.1,
];

/// 途中で変わる曲の位置。`start` は小節の頭の拍、`here` はそこの拍子。
fn changing() -> Vec<Value> {
    let of = |(numerator, denominator)| TimeSignature::new(numerator, denominator).expect("one");
    let at = |beats| Beats::from_f64(beats).expect("a position");
    let songs = SONGS.iter().flat_map(|(first, changes)| {
        let parts = changes.iter().map(|(start, own)| (at(*start), of(*own)));
        let meter = Meter::changing(of(*first), parts).expect("in order");
        let told = changes.iter().map(|(start, own)| json!({"start": start, "signature": of(*own)}));
        let told: Vec<Value> = told.collect();
        NEAR.iter().map(move |beats| {
            let BarBeatTick { bar, beat, tick } = BarBeatTick::of(at(*beats), &meter);
            let (_, start, here) = meter.bar_of(at(*beats));
            json!({"beats": beats, "signature": of(*first), "changes": told, "shown": [bar, beat, tick],
                "start": start.to_f64(), "here": here})
        })
    });
    songs.collect()
}

/// 途中で変わる曲の、`bars` 小節ごとの線 (小節の番号は、曲の頭から数える): `beats` か、そのうしろの最初のものと、`beats` か、その手前の最後のもの。
fn borders() -> Vec<Value> {
    let of = |(numerator, denominator)| TimeSignature::new(numerator, denominator).expect("one");
    let at = |beats| Beats::from_f64(beats).expect("a position");
    let songs = SONGS.iter().flat_map(|(first, changes)| {
        let parts = changes.iter().map(|(start, own)| (at(*start), of(*own)));
        let meter = Meter::changing(of(*first), parts).expect("in order");
        let told = changes
            .iter()
            .map(|(start, own)| json!({"start": start, "signature": of(*own)}));
        let told: Vec<Value> = told.collect();
        let places = NEAR
            .iter()
            .flat_map(|beats| [1, 2, 4].map(|bars| (*beats, bars)));
        places.map(move |(beats, bars)| {
            let grid = Grid::Bars(bars);
            json!({"beats": beats, "bars": bars, "signature": of(*first), "changes": told,
                "after": meter.at_or_after(grid, at(beats)).to_f64(),
                "before": meter.at_or_before(grid, at(beats)).to_f64()})
        })
    });
    songs.collect()
}

/// 抜く範囲。変わるところを含む・端に当たる・含まない。
const REMOVED: &[(f64, f64)] = &[
    (0.0, 5.0),
    (0.0, 8.0),
    (0.0, 14.0),
    (2.0, 6.0),
    (3.0, 6.5),
    (3.75, 4.0),
    (4.0, 7.0),
    (4.0, 8.0),
    (4.0, 9.0),
    (5.0, 6.5),
    (6.0, 13.0),
    (6.0, 125.0),
    (6.0, 126.0),
    (0.25, 4.5),
    (20.0, 24.0),
];

/// 途中で変わる曲から範囲を抜くと、消えたと言う変化の数。
fn removals() -> Vec<Value> {
    let mut told = Vec::new();
    for (first, changes) in SONGS {
        for &(start, end) in REMOVED {
            let mut session = Session::demo();
            let mut run = |command| session.dispatch(&command).map(drop).expect("runs");
            run(Command::TimeSignatureSet {
                numerator: first.0,
                denominator: first.1,
            });
            for &(at, (numerator, denominator)) in *changes {
                run(Command::SignatureChangeSet {
                    at: at.into(),
                    numerator,
                    denominator,
                });
            }
            run(Command::ArrangeDeleteTime {
                start: start.into(),
                end: end.into(),
            });
            let removed = &session.aftermath().removed_time;
            let lost: usize = removed.iter().map(|own| own.signatures).sum();
            let of =
                |(numerator, denominator)| TimeSignature::new(numerator, denominator).expect("one");
            let changes: Vec<Value> = changes
                .iter()
                .map(|(start, own)| json!({"start": start, "signature": of(*own)}))
                .collect();
            told.push(json!({"signature": of(*first), "changes": changes, "start": start, "end": end, "lost": lost}));
        }
    }
    told
}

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
         export const POSITIONS: readonly {{\n  beats: number;\n  signature: TimeSignature;\n  shown: readonly [number, number, number];\n}}[] = [\n{}];\n\n\
         /** 途中で拍子の変わる曲で。`start` は、その小節の頭の拍、`here` は、そこの拍子。 */\n\
         export const CHANGING_POSITIONS: readonly {{\n  beats: number;\n  signature: TimeSignature;\n  \
         changes: readonly {{ start: number; signature: TimeSignature }}[];\n  \
         shown: readonly [number, number, number];\n  start: number;\n  here: TimeSignature;\n}}[] = [\n{}];\n\n\
         /** 途中で拍子の変わる曲の、`bars` 小節ごとの線。`beats` か、そのうしろの最初のもの (`after`) と、手前の最後のもの (`before`)。 */\n\
         export const CHANGING_BORDERS: readonly {{\n  beats: number;\n  bars: number;\n  signature: TimeSignature;\n  \
         changes: readonly {{ start: number; signature: TimeSignature }}[];\n  after: number;\n  before: number;\n}}[] = [\n{}];\n\n\
         /** 途中で拍子の変わる曲から、`start` から `end` を抜くと、消えたと言う変化の数。 */\n\
         export const REMOVED_CHANGES: readonly {{\n  signature: TimeSignature;\n  \
         changes: readonly {{ start: number; signature: TimeSignature }}[];\n  start: number;\n  end: number;\n  lost: number;\n}}[] = [\n{}];\n",
        lines(&rows),
        lined(shown.iter()),
        lined(changing().iter()),
        lined(borders().iter()),
        lined(removals().iter()),
    );
    ("positions.ts", text, rows)
}
