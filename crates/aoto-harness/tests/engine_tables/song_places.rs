//! `SONG_PLACES.ts` — 途中でテンポの変わる曲を、エンジンが何ミリ秒鳴らすとどこにいるか ([`Engine::resume_point`])。

use std::fmt::Write as _;

use aoto_core::{Beats, Bpm, Command, Generation, Session, Tempo, TempoChange, TempoMap};
use aoto_engine::{plan::RenderPlan, Engine};

use crate::digits::steady;

/// 1 ミリ秒が、ちょうど 8 フレーム。
const RATE: u32 = 8_000;
/// 曲の頭のテンポと、変わる拍とテンポ。
const START: f64 = 120.0;
const CHANGES: [(f64, f64); 5] = [
    (2.0, 60.0),
    (3.5, 240.0),
    (6.0, 90.0),
    (9.0, 20.0),
    (9.25, 999.0),
];
/// 鳴らし始める拍と、ループ: ないもの、中で変わるもの (手前から、中から、終わりより後ろから)、頭と終わりで変わるもの、中では変わらないもの。
const CASES: [(f64, Option<(f64, f64)>); 7] = [
    (0.0, None),
    (2.75, None),
    (0.0, Some((2.5, 5.0))),
    (3.0, Some((2.5, 5.0))),
    (5.5, Some((2.5, 5.0))),
    (2.0, Some((2.0, 3.5))),
    (6.0, Some((6.5, 8.0))),
];
/// 鳴らすミリ秒。折り返すちょうどは避ける: エンジンが折り返すのは次のフレームを書くときで、それまでは終わりの拍を答える。
const MS: [usize; 9] = [0, 1, 250, 999, 1_501, 2_500, 4_321, 9_001, 20_000];

fn tempo() -> Tempo {
    let bpm = |own| Bpm::new(own).expect("a tempo");
    let changes = CHANGES.iter().map(|(at, own)| TempoChange {
        at: Beats::from_f64(*at).expect("beats"),
        bpm: bpm(*own),
    });
    Tempo::changing(TempoMap::new(bpm(START), changes.collect()).expect("in order"))
}

/// `from` 拍めから鳴らして、[`MS`] のそれぞれでいる拍。
fn places(from: f64, turns: Option<(f64, f64)>) -> Vec<f64> {
    let mut song = Session::default();
    let (start, end) = turns.unwrap_or((0.0, 4.0));
    for command in [
        Command::LoopSet {
            start: start.into(),
            end: end.into(),
        },
        Command::LoopSetEnabled {
            enabled: turns.is_some(),
        },
        Command::TransportSeek {
            position: from.into(),
        },
        Command::TransportStart,
    ] {
        song.dispatch(&command).expect("a command");
    }
    let heard = (song.runtime(), &aoto_pcm::Samples::NONE);
    let plan = RenderPlan::with_tempo(tempo(), Generation::FIRST, song.project(), heard, RATE);
    let mut engine = Engine::new(RATE);
    let (mut out, mut before) = (Vec::new(), 0);
    let places = MS.iter().map(|ms| {
        out.clear();
        out.resize((ms - before) * 16, 0.0);
        before = *ms;
        engine.render(&plan, &mut out);
        let resume = engine.resume_point().expect("adopted");
        resume.position.beats().to_f64()
    });
    places.collect()
}

pub fn song_places(header: &str) -> String {
    let mut rows = String::new();
    for (from, turns) in CASES {
        let turns_text = turns.map_or_else(
            || "null".to_owned(),
            |(start, end)| format!("[{start}, {end}]"),
        );
        for (ms, beat) in MS.iter().zip(places(from, turns)) {
            let beat = steady(beat);
            writeln!(rows, "    [{from}, {turns_text}, {ms}, {beat}],").expect("a string");
        }
    }
    let changes = CHANGES.map(|(at, bpm)| format!("[{at}, {bpm}]")).join(", ");
    format!(
        "{header}\n/** 途中でテンポの変わる曲を鳴らしたとき、エンジンがいる拍。`changes` は変わる拍とそこからのテンポ、`places` は \
         鳴らし始めた拍・ループの範囲・鳴らしたミリ秒・いる拍 (tick 未満は切り捨て)。 */\n\
         export const SONG_PLACES: {{\n  readonly start: number;\n  readonly changes: readonly (readonly [at: number, bpm: number])[];\n  \
         readonly places: readonly (readonly [from: number, loop: readonly [start: number, end: number] | null, ms: number, beat: number])[];\n\
         }} = {{\n  start: {START},\n  changes: [{changes}],\n  places: [\n{rows}  ],\n}};\n"
    )
}

/// 表には、折り返したあとの位置も、変化を越えたあとの位置も入っている。
#[test]
fn the_table_goes_over_changes_and_back_to_the_start_of_a_loop() {
    let straight = places(0.0, None);
    assert!(
        straight.last().is_some_and(|beat| *beat > 9.25),
        "{straight:?}"
    );
    let looped = places(3.0, Some((2.5, 5.0)));
    assert!(looped.iter().all(|beat| *beat < 5.0), "{looped:?}");
    assert!(
        looped.windows(2).any(|pair| pair[1] < pair[0]),
        "{looped:?}"
    );
}
