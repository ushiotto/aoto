//! 画面が使う、エンジンの答えの表を、TypeScript の値として書き出す。
//!
//! - `EQ_RESPONSE.ts` — EQ の周波数特性 (`aoto_engine::chain::eq_response_db`) の、設定・レート・周波数ごとの答えと、
//!   画面に描く範囲でいちばん高いところ。
//!   画面の曲線の式 (`apps/desktop/src/logic/eqCurve.ts`) を、`eqCurve.test.ts` がこの表と突き合わせる。
//!   式は Rust のものが正で、ずれたら TypeScript の側を直す。
//! - `LATENCY_FRAMES.ts` — デバイスの種類ごとの遅れ (`aoto_engine::chain::latency`)。
//!
//! `aoto-ipc` は `aoto-engine` に依存できない (層) ので、表はここで作る。`scripts/gen-types.sh` が実行し、
//! コミット済みのものと違えば `scripts/check.sh types` が落ちる。

#![cfg(test)]

use std::path::PathBuf;

use aoto_core::{DeviceKind, DeviceSettings, EqSettings, ParamId, ParamValue, SampleRate};
use aoto_engine::chain::{eq_response_db, latency};
use serde_json::json;

const RATES: [u32; 6] = [8_000, 32_000, 44_100, 48_000, 96_000, 192_000];
/// 画面の曲線が描く範囲 (Hz)。レートの半分より下だけを描く。
const DRAWN: (f64, f64) = (20.0, 20_000.0);
/// 調べる周波数 (Hz)。レートの半分より下のものだけを使う。
const HZ: [f64; 14] = [
    0.0, 20.0, 45.0, 80.0, 120.0, 330.0, 500.0, 1_000.0, 2_500.0, 3_900.0, 8_000.0, 12_000.0,
    18_000.0, 20_000.0,
];

fn eq(edits: &[(ParamId, ParamValue)]) -> EqSettings {
    let mut device = DeviceSettings::default_of(DeviceKind::Eq);
    for (param, value) in edits {
        device.set(*param, *value).expect("in range");
    }
    match device {
        DeviceSettings::Eq(settings) => settings,
        other => panic!("{other:?}"),
    }
}

/// 調べる設定。バンドを 1 つずつと、全部を一度に。範囲の端 (Q、ゲイン、周波数) を含む。
fn cases() -> Vec<(&'static str, EqSettings)> {
    use aoto_core::BandSwitch::{Disabled, Enabled};
    use ParamId as P;
    vec![
        ("default", eq(&[])),
        ("low_cut", eq(&[(P::EqLowCut, Enabled.into())])),
        (
            "low_cut_resonant",
            eq(&[
                (P::EqLowCut, Enabled.into()),
                (P::EqLowCutHz, 1_000.0.into()),
                (P::EqLowCutQ, 20.0.into()),
            ]),
        ),
        (
            "low_shelf",
            eq(&[
                (P::EqLowShelfDb, (-24.0).into()),
                (P::EqLowShelfQ, 3.0.into()),
            ]),
        ),
        (
            "bell_narrow",
            eq(&[
                (P::EqBell1Db, 24.0.into()),
                (P::EqBell1Q, 20.0.into()),
                (P::EqBell1Hz, 330.0.into()),
            ]),
        ),
        // 8 kHz と 32 kHz では、中心がレートの 0.49 倍で抑えられる、いちばん細くて高いベル。
        (
            "bell_narrow_high",
            eq(&[
                (P::EqBell1Db, 24.0.into()),
                (P::EqBell1Q, 20.0.into()),
                (P::EqBell1Hz, 20_000.0.into()),
            ]),
        ),
        (
            "bell_wide",
            eq(&[(P::EqBell2Db, (-9.5).into()), (P::EqBell2Q, 0.1.into())]),
        ),
        (
            "bell_off",
            eq(&[(P::EqBell1Db, 24.0.into()), (P::EqBell1, Disabled.into())]),
        ),
        ("high_shelf", eq(&[(P::EqHighShelfDb, 12.0.into())])),
        (
            "high_cut",
            eq(&[(P::EqHighCut, Enabled.into()), (P::EqHighCutQ, 2.0.into())]),
        ),
        // レートの 0.49 倍で抑えられる中心周波数 (8 kHz のとき)。
        (
            "above_the_limit",
            eq(&[(P::EqBell2Hz, 20_000.0.into()), (P::EqBell2Db, 18.0.into())]),
        ),
        (
            "all_bands",
            eq(&[
                (P::EqLowCut, Enabled.into()),
                (P::EqLowCutHz, 40.0.into()),
                (P::EqLowShelfDb, 6.0.into()),
                (P::EqBell1Db, (-8.0).into()),
                (P::EqBell1Q, 4.0.into()),
                (P::EqBell2Db, 5.0.into()),
                (P::EqHighShelfDb, (-3.0).into()),
                (P::EqHighCut, Enabled.into()),
                (P::EqHighCutHz, 16_000.0.into()),
            ]),
        ),
    ]
}

/// 小数 4 桁に丸めた dB (OS の数学関数の、最下位の違いで表が変わらないように)。`-inf` は TypeScript の `-Infinity`。
fn number(db: f64) -> String {
    if db == f64::NEG_INFINITY {
        return "-Infinity".to_owned();
    }
    assert!(db.is_finite(), "{db}");
    let rounded = (db * 1e4).round() / 1e4;
    // `-0` を書かない。
    json!(rounded + 0.0).to_string()
}

/// 描く範囲でいちばん高いところ (dB)。粗い目盛りで山を見つけてから、その両隣のあいだを三分探索で詰める。
/// 中心周波数の抑え方は知らずに、式の答えだけから探す。
fn peak(settings: &EqSettings, rate: f64) -> f64 {
    const STEPS: u32 = 4_000;
    let (low, high) = (DRAWN.0, DRAWN.1.min(rate / 2.0 * 0.999_999));
    let at = |step: f64| low * (high / low).powf((step / f64::from(STEPS)).clamp(0.0, 1.0));
    let db = |step: f64| eq_response_db(settings, at(step), rate);
    let top = (0..=STEPS)
        .map(f64::from)
        .max_by(|a, b| db(*a).total_cmp(&db(*b)))
        .expect("there are steps");
    let (mut left, mut right) = (top - 1.0, top + 1.0);
    for _ in 0..60 {
        let third = (right - left) / 3.0;
        if db(left + third) < db(right - third) {
            left += third;
        } else {
            right -= third;
        }
    }
    db(f64::midpoint(left, right))
}

fn eq_response() -> String {
    let rows: Vec<String> = cases()
        .iter()
        .flat_map(|(name, settings)| {
            RATES.map(|rate| {
                let rate_hz = f64::from(rate);
                let points: Vec<String> = HZ
                    .iter()
                    .filter(|hz| **hz < rate_hz / 2.0)
                    .map(|hz| format!("[{hz}, {}]", number(eq_response_db(settings, *hz, rate_hz))))
                    .collect();
                format!(
                    "  {{ name: \"{name}\", rate: {rate}, settings: {}, peak: {}, points: [{}] }},\n",
                    json!(settings),
                    number(peak(settings, rate_hz)),
                    points.join(", ")
                )
            })
        })
        .collect();
    format!(
        "{}import type {{ EqSettings }} from \"./EqSettings\";\n\n\
         /**\n * EQ の周波数特性の答え: `points` は [Hz, dB] の並び、`peak` は、描く範囲 (20 Hz から 20 kHz、レートの半分より下) でいちばん高い dB。\n \
         * エンジンの `chain::eq_response_db` が作った。\n \
         * 画面の式 (src/logic/eqCurve.ts) を突き合わせるためのもので、アプリには入らない。\n */\n\
         export const EQ_RESPONSE: ReadonlyArray<{{\n  readonly name: string;\n  readonly rate: number;\n  \
         readonly settings: EqSettings;\n  readonly peak: number;\n  readonly points: ReadonlyArray<readonly [number, number]>;\n}}> = [\n{}];\n",
        header(),
        rows.concat()
    )
}

/// 種類の遅れを、レートによらないフレーム数と、長さ (ms。切り上げる) に分けたもの。どのレートでも、足せばエンジンの遅れになる。
fn latency_parts(kind: DeviceKind) -> (u32, f64) {
    let at = |rate: u32| latency(kind, SampleRate::clamped(rate)).get();
    let (frames, ms) = if at(48_000) == at(192_000) {
        (at(48_000), 0.0)
    } else {
        (0, f64::from(at(192_000)) / 192.0)
    };
    for rate in [22_050, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000] {
        let expected = f64::from(frames) + (ms * f64::from(rate) / 1_000.0).ceil();
        assert_eq!(f64::from(at(rate)), expected, "{kind:?} {rate}");
    }
    (frames, ms)
}

fn latency_frames() -> String {
    let rows: Vec<String> = DeviceKind::ALL
        .iter()
        .map(|kind| {
            let name = serde_json::to_value(kind).expect("json");
            let (frames, ms) = latency_parts(*kind);
            let name = name.as_str().expect("a kind is a string");
            format!("  {name}: {{ frames: {frames}, ms: {ms} }},\n")
        })
        .collect();
    format!(
        "{}import type {{ DeviceKind }} from \"./DeviceKind\";\n\n\
         /**\n * デバイスの種類ごとの、出力の遅れ: `frames` フレームと、`ms` ミリ秒 (フレームに切り上げる) の和。\n \
         * エンジンの `chain::latency` の写し。\n */\n\
         export const LATENCY_FRAMES: {{ readonly [kind in DeviceKind]: {{ readonly frames: number; readonly ms: number }} }} = {{\n{}}};\n",
        header(),
        rows.concat()
    )
}

fn header() -> &'static str {
    "// This file was generated by scripts/gen-types.sh (crates/aoto-harness/tests/engine_tables.rs). \
     Do not edit this file manually.\n"
}

/// `scripts/gen-types.sh` から呼ばれたとき (`TS_RS_EXPORT_DIR` があるとき) だけ書き出す。
#[test]
fn export_bindings_engine_tables() {
    let tables = [
        ("EQ_RESPONSE.ts", eq_response()),
        ("LATENCY_FRAMES.ts", latency_frames()),
    ];
    let Some(directory) = std::env::var_os("TS_RS_EXPORT_DIR") else {
        return;
    };
    let directory = PathBuf::from(directory);
    std::fs::create_dir_all(&directory).expect("create the bindings folder");
    for (name, text) in tables {
        std::fs::write(directory.join(name), text).expect("write the table");
    }
}

/// 表には、描く前に扱いを決めなければならない `-inf` (0 Hz のローカット) と、レートで変わる答えが入っている。
#[test]
fn the_table_covers_silence_and_the_sample_rate() {
    let text = eq_response();
    assert!(text.contains("[0, -Infinity]"), "{text}");
    let bell = eq(&[
        (ParamId::EqBell2Hz, 20_000.0.into()),
        (ParamId::EqBell2Db, 18.0.into()),
    ]);
    let at = |rate| eq_response_db(&bell, 3_900.0, rate);
    assert!((at(8_000.0) - at(48_000.0)).abs() > 3.0);
}

/// 細いベルの頂点は、中心がレートで抑えられても、そのゲインの高さにある。
#[test]
fn the_peak_of_a_narrow_bell_is_its_gain_at_every_rate() {
    for (name, settings) in cases() {
        if !name.starts_with("bell_narrow") {
            continue;
        }
        for rate in RATES {
            let found = peak(&settings, f64::from(rate));
            assert!((found - 24.0).abs() < 0.01, "{name} at {rate} Hz: {found}");
        }
    }
}
