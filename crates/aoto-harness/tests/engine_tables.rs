//! 画面が使う、エンジンの答えの表を、TypeScript の値として書き出す。
//!
//! - `EQ_RESPONSE.ts` — EQ の周波数特性 (`aoto_engine::chain::eq_response_db`) の、設定・レート・周波数ごとの答えと、
//!   画面に描く範囲でいちばん高いところ。
//!   画面の曲線の式 (`apps/desktop/src/logic/eqCurve.ts`) を、`eqCurve.test.ts` がこの表と突き合わせる。
//!   式は Rust のものが正で、ずれたら TypeScript の側を直す。
//! - `LATENCY_FRAMES.ts` — デバイスの種類ごとの遅れ (`aoto_engine::chain::latency`)。
//! - `SAMPLE_REGIONS.ts` — サンプラーの鳴らす区間とループのつなぎ方 (`aoto_engine::voices::Regions`) の、設定・長さ・レート
//!   ごとの答え。画面の波形の区間 (`apps/desktop/src/logic/waveform.ts`) を、`waveform.test.ts` が突き合わせる。
//! - `CLIP_REGIONS.ts` — オーディオクリップの、鳴り始め・区間・ループ・つなぎ方 (`Regions::of_clip`)、フェードの長さ (発音そのものから。
//!   `clip_slopes`)、鳴らしきるのに要る拍 (`AudioClip::beats`)。画面の式は `apps/desktop/src/logic/clipWave.ts`。
//! - `LFO_SWINGS.ts` — LFO が揺らした値 (`aoto_engine::swung`): 形・ずらし・種・量の足し算・目盛り・範囲の端。画面の帯と印の式
//!   (`apps/desktop/src/logic/lfoWave.ts`) を、`lfoWave.test.ts` が突き合わせる。
//! - `MACRO_REACHES.ts` — マクロの位置ごとの、先の値 (`aoto_core::MacroTarget::at`)。画面の式 (`apps/desktop/src/logic/macroKnobs.ts` の
//!   `reached`) を、`src/test/macroReaches.test.ts` が突き合わせる。
//! - `SAMPLE_JOIN.ts` — そのつなぎ方を分ける長さ (画面の式が読む)。
//! - `OUTLINE_LIMIT.ts` — 波形の絵 1 枚の、点の数の上限 (画面が、細かい絵を尋ねるとき)。
//! - `WARP_JOIN.ts` — 伸び縮みさせるループのつなぎ方を決める長さ (画面の式が読む)。
//! - `WARP_TEMPOS.ts` — ワープのマーカーのあいだの、もとのテンポの範囲 (画面の式が読む)。
//! - `QUANTIZE_GRIDS.ts` — ノートをそろえる格子と、その間隔 (画面の欄が並べ、そろえることがあるかを見る)。
//! - `WARP_ROOMS.ts` — マーカーを、拍を変えずに動かせる範囲 (コマンドが通るかどうか)。画面の式は `apps/desktop/src/logic/warpRoom.ts`。
//! - `SONG_CUTS.ts` — 曲の配置を置いたとき、下にあるものがどう切られるか (コマンドの答え)。画面の式は `apps/desktop/src/logic/songCut.ts`。
//! - `MIN_PLACEMENT.ts` — 曲の配置の、いちばん短い長さ (画面の式が読む)。
//! - `TABLE_CUT_LIMITS.ts` — 音から表を切るときの、1 周期の長さの範囲と、ふつうの混ぜる割合。
//! - `BOUNCE_LIMITS.ts` — バウンスの周の数と、余韻を待つ長さの上限。
//! - `IMPORT_LIMITS.ts` — まとめて取り込めるファイルの数の上限。
//! - `PAD_LIMITS.ts` — トラック 1 つの、ドラムのパッドの数の上限と、聞くときの強さ。
//! - `WAVE_SHAPES.ts` — ウェーブテーブルの表の絵。
//! - `CLIP_LIMIT.ts` — クリップの長さの上限。
//! - `BENDS.ts` — 曲がった線の高さ (`aoto_core::Bend::height`)。画面の式は `apps/desktop/src/logic/pointShape.ts`。
//! - `SONG_PLACES.ts` — 途中でテンポの変わる曲を鳴らしたとき、エンジンがいる拍。画面の数え方は `apps/desktop/src/logic/songTempo.ts`。
//! - `SONG_LIMIT.ts` — 曲の限り (曲の時間の線の、点を置ける終わり)。
//!
//! `aoto-ipc` は `aoto-engine` に依存できない (層) ので、表はここで作る。`scripts/gen-types.sh` が実行し、
//! コミット済みのものと違えば `scripts/check.sh types` が落ちる。

#![cfg(test)]

#[path = "engine_tables/bends.rs"]
mod bends;
#[path = "engine_tables/digits.rs"]
mod digits;
#[path = "engine_tables/limits.rs"]
mod limits;
#[path = "engine_tables/macro_reaches.rs"]
mod macro_reaches;
#[path = "engine_tables/song_cuts.rs"]
mod song_cuts;
#[path = "engine_tables/song_places.rs"]
mod song_places;
#[path = "engine_tables/wave_shapes.rs"]
mod wave_shapes;

use std::path::PathBuf;

use digits::steady;

use aoto_core::{
    AssetSource, AudioClip, Automated, BandSwitch, Beats, ChainPart, Command, DeviceKind,
    DeviceSettings, EqSettings, FrameSpan, Identity, Lfo, LfoRate, ParamId, ParamValue,
    QuantizeGrid, SampleMode, SampleRate, SamplerSettings, ScaleType, Session, WarpMarker,
    MAX_AUDIO_CLIP_BEATS, MAX_CHAINS_PER_RACK, MAX_CLIP_BEATS, MAX_EFFECTS_PER_TRACK,
    MAX_MACROS_PER_RACK, MAX_MACRO_TARGETS, MAX_PADS_PER_TRACK, MAX_RACKS_PER_HOST, MAX_SONG_BEATS,
    WARP_TEMPOS,
};
use aoto_engine::chain::{eq_response_db, latency};
use aoto_engine::swung;
use aoto_engine::voices::{
    clip_lap, clip_slopes, Join, Regions, WarpJoin, EDGE_SECONDS, LONG_LOOP_SECONDS,
};
use aoto_ipc::{BounceOrder, SampleOutline};
use aoto_pcm::{Cutting, Loader, Shelf};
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
    let at =
        |rate: u32| latency(&DeviceSettings::default_of(kind), SampleRate::clamped(rate)).get();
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

/// 区間を調べる 1 件: 音の長さ (フレーム) とレート、設定。
type Cut = (u64, u32, SamplerSettings);

/// `[始点, 終点, ループの始点, ループの終点]` と、クロスフェード (ミリ秒)、逆再生。
fn cut(frames: u64, rate: u32, at: [f32; 4], fade_ms: f32, reverse: bool) -> Cut {
    let [smp_start, smp_end, smp_loop_start, smp_loop_end] = at;
    let DeviceSettings::Instrument {
        sampler: default, ..
    } = DeviceSettings::default_of(DeviceKind::Instrument)
    else {
        panic!("an instrument has a sampler");
    };
    let settings = SamplerSettings {
        smp_start,
        smp_end,
        smp_loop: BandSwitch::Enabled,
        smp_loop_start,
        smp_loop_end,
        smp_loop_fade_ms: fade_ms,
        smp_reverse: if reverse {
            BandSwitch::Enabled
        } else {
            BandSwitch::Disabled
        },
        ..default
    };
    (frames, rate, settings)
}

/// 調べる件。わざと選んだ端 (32-bit float と 64-bit float で丸めが違う場所、つなぎ方の変わり目) と、散らばった値。
fn cuts() -> Vec<Cut> {
    let mut cuts = vec![
        // 0.3 と 0.35 は、32-bit float では 3 フレームめと 3 フレームめになり、空。
        cut(10, 48_000, [0.3, 0.35, 0.0, 1.0], 10.0, false),
        cut(48_000, 48_000, [0.0, 1.0, 0.25, 1.0], 0.5, false),
        cut(48_000, 48_000, [0.0, 1.0, 0.25, 1.0], 0.99, false),
        cut(48_000, 48_000, [0.0, 1.0, 0.25, 1.0], 1.0, false),
        cut(48_000, 48_000, [0.0, 1.0, 0.25, 1.0], 0.0, false),
        cut(48_000, 48_000, [0.0, 1.0, 0.0, 1.0], 10.0, false),
        cut(48_000, 48_000, [0.0, 1.0, 0.0, 0.5], 10.0, true),
        cut(48_000, 48_000, [0.0, 1.0, 0.0, 1.0], 10.0, true),
        // ループが 0.05 秒ちょうどと、1 フレーム短いとき。
        cut(48_000, 48_000, [0.0, 1.0, 0.5, 0.55], 0.5, false),
        cut(48_000, 48_000, [0.0, 1.0, 0.5, 0.549_98], 0.5, false),
        cut(1_000, 48_000, [0.0, 1.0, 0.0, 1.0], 10.0, false),
        cut(96_000, 48_000, [0.5, 0.6, 0.0, 1.0], 10.0, false),
        cut(96_000, 48_000, [0.8, 1.0, 0.25, 0.75], 10.0, false),
        cut(96_000, 48_000, [1.0, 1.0, 0.25, 0.75], 10.0, false),
        cut(96_000, 48_000, [0.0, 1.0, 0.75, 0.25], 10.0, false),
    ];
    for (loops, mode) in [
        (BandSwitch::Disabled, SampleMode::Gated),
        (BandSwitch::Enabled, SampleMode::OneShot),
    ] {
        let (frames, rate, settings) = cut(96_000, 48_000, [0.1, 0.9, 0.25, 0.75], 10.0, false);
        let settings = SamplerSettings {
            smp_loop: loops,
            smp_mode: mode,
            ..settings
        };
        cuts.push((frames, rate, settings));
    }
    // 決まった並びの散らばった値 (線形合同法)。
    let mut state = 12_345_u32;
    let mut next = |bound: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 8) % bound
    };
    for index in 0..200 {
        let frames = [3, 10, 97, 1_000, 44_100, 480_000, 7_000_001];
        let frames = frames[next(7) as usize];
        let rate = [8_000, 44_100, 48_000, 96_000][next(4) as usize];
        let mut share = |low: u32, high: u32| (low + next(high - low)) as f32 / 1_000.0;
        let at = [
            share(0, 400),
            share(600, 1_001),
            share(0, 600),
            share(400, 1_001),
        ];
        let fade = [0.0, 0.3, 1.0, 5.0, 40.0, 333.3, 1_000.0][next(7) as usize];
        cuts.push(cut(frames, rate, at, fade, index % 2 == 1));
    }
    cuts
}

fn sample_regions() -> String {
    let rows: Vec<String> = cuts()
        .iter()
        .map(|(frames, rate, settings)| {
            let hz = SampleRate::new(*rate).expect("a rate in range");
            let regions = Regions::of(settings, *frames, hz);
            let played = regions.map(|regions| [regions.start, regions.end]);
            let repeated = regions.and_then(|regions| regions.repeated);
            let looped = repeated.map(|repeated| [repeated.from, repeated.to]);
            let join = repeated.map(|repeated| join_of(repeated.join));
            // 画面に届く書き方 (32-bit float のいちばん短い 10 進) のまま書く。`json!` は 64-bit float に広げてしまい、
            // 画面の式が 32-bit float で丸めているかを確かめられない。
            let cut = format!(
                "{{ smp_start: {}, smp_end: {}, smp_mode: {}, smp_reverse: {}, smp_loop: {}, \
                 smp_loop_start: {}, smp_loop_end: {}, smp_loop_fade_ms: {} }}",
                settings.smp_start,
                settings.smp_end,
                json!(settings.smp_mode),
                json!(settings.smp_reverse),
                json!(settings.smp_loop),
                settings.smp_loop_start,
                settings.smp_loop_end,
                settings.smp_loop_fade_ms,
            );
            format!(
                "  {{ frames: {frames}, rate: {rate}, settings: {cut}, played: {}, loop: {}, join: {} }},\n",
                json!(played),
                json!(looped),
                json!(join)
            )
        })
        .collect();
    format!(
        "{}import type {{ DeviceSettings }} from \"./DeviceSettings\";\n\n\
         /**\n * サンプラーの鳴らす区間 `played` と、くり返す区間 `loop` (どちらもファイルのフレームで [頭, 終わりの次])、つなぎ方 `join`\n \
         * (重ねる長さ、`exact` はそのまま、`dip` は音量を下げてつなぐ)。エンジンの `voices::Regions` が作った。\n \
         * 画面の式 (src/logic/waveform.ts) を突き合わせるためのもので、アプリには入らない。\n */\n\
         export const SAMPLE_REGIONS: ReadonlyArray<{{\n  readonly frames: number;\n  readonly rate: number;\n  \
         readonly settings: Pick<\n    Extract<DeviceSettings, {{ kind: \"instrument\" }}>,\n    \
         | \"smp_start\"\n    | \"smp_end\"\n    | \"smp_mode\"\n    | \"smp_reverse\"\n    | \"smp_loop\"\n    \
         | \"smp_loop_start\"\n    | \"smp_loop_end\"\n    | \"smp_loop_fade_ms\"\n  >;\n  \
         readonly played: readonly [number, number] | null;\n  readonly loop: readonly [number, number] | null;\n  \
         readonly join: number | \"exact\" | \"dip\" | null;\n}}> = [\n{}];\n",
        header(),
        rows.concat()
    )
}

fn source(frames: u64, sample_rate: u32) -> AssetSource {
    AssetSource {
        name: "a.wav".to_owned(),
        content: Identity::from_digest(1, [1; 32]),
        channels: 1,
        sample_rate,
        frames,
    }
}

/// ファイルの長さとレート、クリップと、曲のテンポ。
type ClipRow = (u64, u32, AudioClip, f64);

/// オーディオクリップの調べる件: ファイルの長さとレート、クリップと、曲のテンポ。
fn clips() -> Vec<ClipRow> {
    let clip = |frames: u64, rate: u32, edit: &dyn Fn(&mut AudioClip)| {
        let asset = serde_json::from_value(json!(1)).expect("an id");
        let mut audio = AudioClip::whole(asset, &source(frames, rate));
        edit(&mut audio);
        (frames, rate, audio, 120.0)
    };
    let span = |start, end| FrameSpan { start, end };
    let mut clips = vec![
        clip(48_000, 48_000, &|_| {}),
        // 短いファイルに差し替えたあと: はみ出す区間と、まったく外の区間。
        clip(1_000, 48_000, &|it| it.region = span(500, 2_000)),
        clip(1_000, 48_000, &|it| it.region = span(1_000, 2_000)),
        // 始まりが、区間の外・ループの終わりちょうど・その 1 つ前。
        clip(9_600, 48_000, &|it| {
            it.region = span(2_000, 8_000);
            it.start = 8_000;
        }),
        clip(9_600, 48_000, &|it| {
            (it.looping, it.start, it.loop_span) = (true, 5_000, span(1_000, 5_000));
        }),
        clip(9_600, 48_000, &|it| {
            (it.looping, it.start, it.loop_span) = (true, 4_999, span(1_000, 5_000));
        }),
        // ループが、区間の外。
        clip(9_600, 48_000, &|it| {
            (it.looping, it.region) = (true, span(0, 4_000));
            it.loop_span = span(4_000, 5_000);
        }),
        // フェードが、区間より長い。
        clip(9_600, 48_000, &|it| {
            (it.fade_in_ms, it.fade_out_ms, it.start) = (1_000.0, 1_000.0, 4_800);
        }),
        clip(9_600, 48_000, &|it| {
            (it.fade_in_ms, it.looping) = (1_000.0, true);
        }),
    ];
    let mut state = 777_u32;
    let mut next = |bound: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 8) % bound
    };
    for index in 0..150 {
        let frames = [3, 97, 1_000, 44_100, 200_000][next(5) as usize];
        let rate = [8_000, 44_100, 48_000, 96_000][next(4) as usize];
        let written = [frames, frames, frames * 2][next(3) as usize];
        let mut cut = || {
            let written = u32::try_from(written).expect("small");
            let start = next(written);
            span(start.into(), u64::from(start + 1 + next(written - start)))
        };
        let (region, loop_span) = (cut(), cut());
        let start = u64::from(next(u32::try_from(written).expect("small")));
        let ms = [0.0, 0.3, 1.0, 10.0, 333.3, 1_000.0];
        let [fade_in, fade_out, fade] = [(); 3].map(|()| ms[next(6) as usize]);
        let transpose = [0.0, 12.0, -7.5, 48.0, -48.0][next(5) as usize];
        let fine = [0.0, 33.3, -100.0][next(3) as usize];
        clips.push(clip(frames, rate, &|it| {
            (it.region, it.loop_span, it.start) = (region, loop_span, start);
            it.looping = index % 3 != 0;
            (it.fade_in_ms, it.fade_out_ms, it.loop_fade_ms) = (fade_in, fade_out, fade);
            (it.transpose, it.fine) = (transpose, fine);
        }));
    }
    // ワープ: 同じクリップを、入れて・切って、いくつものテンポで。テンポが音と同じもの (もとの速さで読む) もある。
    let plain: Vec<_> = clips.iter().filter(|row| row.0 >= 1_000).cloned().collect();
    for (index, (frames, rate, mut audio, _)) in plain.into_iter().enumerate() {
        let own = [60.0, 97.3, 150.0][next(3) as usize];
        // マーカー 2〜4 個。区間ごとのテンポは、`own` の 0.7〜1.4 倍。
        let mut markers = vec![json!({ "frame": 0, "beat": 0.0 })];
        let (parts, mut beat) = (1 + next(3), 0.0);
        for part in 1..=u64::from(parts) {
            let [from, to] = [part - 1, part].map(|part| frames * part / u64::from(parts));
            let tempo = own * f64::from(700 + next(700)) / 1_000.0;
            let tempo = if parts == 1 { own } else { tempo };
            beat += (to - from) as f64 / f64::from(rate) * tempo / 60.0;
            markers.push(json!({ "frame": to, "beat": steady(beat) }));
        }
        let warp = json!({ "enabled": index % 5 != 0, "mode": "beats", "markers": markers });
        audio.warp = serde_json::from_value(warp).expect("a map in range");
        let tempo = [own, 120.0, 60.0, 174.5, 31.0][next(5) as usize];
        clips.push((frames, rate, audio, tempo));
    }
    clips.extend(inner_markers());
    clips
}

/// 端にマーカーが無いワープ: 最初のマーカーより前と、最後のマーカーより後ろは、いちばん近い区間の傾きのまま続く。前と後ろで
/// 傾きが違うので、取り違えると、答えが変わる。
fn inner_markers() -> Vec<ClipRow> {
    let mut rows = Vec::new();
    for (frames, rate) in [(48_000, 48_000), (200_000, 44_100)] {
        for (looping, start) in [(false, 0), (false, frames / 10), (true, frames / 10)] {
            for beats in [[1.0, 1.5, 3.0], [-2.0, 0.0, 0.5]] {
                let asset = serde_json::from_value(json!(1)).expect("an id");
                let mut audio = AudioClip::whole(asset, &source(frames, rate));
                (audio.looping, audio.start) = (looping, start);
                (audio.fade_in_ms, audio.fade_out_ms) = (250.0, 250.0);
                let seconds = frames as f64 / f64::from(rate);
                let places = [frames / 4, frames / 2, frames * 3 / 4];
                let markers: Vec<_> = places
                    .into_iter()
                    .zip(beats)
                    .map(|(frame, beat)| json!({ "frame": frame, "beat": steady(beat * seconds) }))
                    .collect();
                let warp = json!({ "enabled": true, "mode": "beats", "markers": markers });
                audio.warp = serde_json::from_value(warp).expect("a map in range");
                rows.push((frames, rate, audio, 120.0));
            }
        }
    }
    rows
}

/// 伸び縮みさせてくり返すクリップと、その音の打音の頭: 重ねる長さは、設定のほかに、上限・高さ・頭のすぐ前の打音・終わりの前の
/// 打音・頭の手前の音の長さで決まる。
///
/// 長さはエンジン (出力) のレートで数えるので、ファイルと違うレートのエンジンの件も入れる。
fn crossed() -> Vec<(ClipRow, Vec<u64>, u32)> {
    const FRAMES: u64 = 120_000;
    let (from, to) = (30_000_u64, 90_000_u64);
    // 頭からと、終わりからの、手前へのフレーム数。0 は、頭ちょうどの打音。
    let places: [(&[u64], &[u64]); 9] = [
        (&[], &[]),
        (&[0], &[]),
        (&[60], &[]),
        // 重ねるか、下げるかが、出力のレートで分かれる。
        (&[260], &[]),
        (&[700], &[20_000]),
        (&[1_300, 9_000], &[]),
        (&[4_000], &[400]),
        (&[], &[1_500]),
        (&[], &[3_000, 12_000]),
    ];
    let mut rows = Vec::new();
    let rates = [
        (44_100, 44_100),
        (48_000, 48_000),
        (96_000, 96_000),
        (48_000, 96_000),
        (96_000, 48_000),
        (44_100, 48_000),
        (48_000, 44_100),
    ];
    for (rate, output) in rates {
        for (index, (heads, tails)) in places.iter().enumerate() {
            for (fade, transpose, own) in [
                (5.0, 0.0, 97.3),
                (30.0, -7.5, 150.0),
                (100.0, 0.0, 150.0),
                (300.0, 12.0, 97.3),
                (0.0, 0.0, 97.3),
                (100.0, 36.5, 150.0),
                // もとの速さのまま鳴る。
                (100.0, 0.0, 120.0),
                // 曲が進むよりずっと遅く読む: 終わりの打音の後ろは、読める音ではなく、折り返すまでの時間で決まる。
                (100.0, -24.0, 150.0),
                (100.0, 0.0, 50.0),
            ] {
                if (transpose == -24.0 || own == 50.0) && tails.is_empty() {
                    continue;
                }
                // レートの違う組は、重ねる長さが分かれるものだけ。
                if rate != output && (fade < 30.0 || transpose > 12.0 || own == 120.0) {
                    continue;
                }
                let asset = serde_json::from_value(json!(1)).expect("an id");
                let mut audio = AudioClip::whole(asset, &source(FRAMES, rate));
                (audio.looping, audio.loop_fade_ms, audio.transpose) = (true, fade, transpose);
                audio.loop_span = FrameSpan {
                    start: from,
                    end: to,
                };
                // 頭の手前の音が、短いもの。
                if index == 1 {
                    audio.region.start = from - 1_000;
                    audio.start = from;
                }
                let beats = FRAMES as f64 / f64::from(rate) * own / 60.0;
                let markers = json!([{ "frame": 0, "beat": 0.0 }, { "frame": FRAMES, "beat": steady(beats) }]);
                let warp = json!({ "enabled": true, "mode": "beats", "markers": markers });
                audio.warp = serde_json::from_value(warp).expect("a map in range");
                let hits = heads.iter().map(|back| from - back);
                let hits = hits.chain(tails.iter().map(|back| to - back)).collect();
                rows.push(((FRAMES, rate, audio, 120.0), hits, output));
            }
        }
    }
    rows
}

/// 打音が、波形の絵に入りきる数 ([`MAX_OUTLINE_ONSETS`](aoto_ipc::MAX_OUTLINE_ONSETS)) より多い音の、終わりのほうのループ。端は、すぐ手前の打音からの距離を
/// 変えてある: 重ねるか、短くするか、下げるかが、分かれる。
fn crowded() -> Vec<(ClipRow, Vec<u64>, u32)> {
    const RATE: u32 = 8_000;
    const FRAMES: u64 = 2_100_000;
    // 頭は、1 秒に 20 個まで (400 フレームより空ける)。
    const GAP: u64 = 410;
    let hits: Vec<u64> = (1..=5_000).map(|hit| hit * GAP).collect();
    let mut rows = Vec::new();
    for (head, tail, output) in [
        (0, 0, 48_000),
        (20, 400, 48_000),
        (60, 300, 8_000),
        (300, 409, 44_100),
        (350, 380, 48_000),
        (409, 30, 48_000),
    ] {
        let asset = serde_json::from_value(json!(1)).expect("an id");
        let mut audio = AudioClip::whole(asset, &source(FRAMES, RATE));
        (audio.looping, audio.loop_fade_ms) = (true, 100.0);
        audio.loop_span = FrameSpan {
            start: 4_500 * GAP + head,
            end: 4_900 * GAP + tail,
        };
        let beats = FRAMES as f64 / f64::from(RATE) * 150.0 / 60.0;
        let markers =
            json!([{ "frame": 0, "beat": 0.0 }, { "frame": FRAMES, "beat": steady(beats) }]);
        let warp = json!({ "enabled": true, "mode": "beats", "markers": markers });
        audio.warp = serde_json::from_value(warp).expect("a map in range");
        rows.push(((FRAMES, RATE, audio, 120.0), hits.clone(), output));
    }
    rows
}

/// 折り返しを鳴らすのは、ループの終わりを含む、マーカーのあいだの読み方: そこが、もとの速さから 1 フレームも離れないなら、ほかの区間が
/// 伸び縮みしていても、もとの音のまま折り返す。分かれ目の両側と、区間の頭やループの終わりで切った長さで決まるもの。
fn by_section() -> Vec<(ClipRow, Vec<u64>, u32)> {
    const FRAMES: u64 = 120_000;
    let mut rows = Vec::new();
    for (rate, output) in [(48_000, 48_000), (44_100, 48_000), (96_000, 48_000)] {
        // 120 BPM の曲で、もとの速さのとき、1 フレームに進む拍。
        let own = 2.0 / f64::from(rate);
        for (middle, off, end) in [
            // (あいだのマーカーのフレーム、あとの区間のずれ (出力のフレーム)、ループの終わり)。
            (50_000_u64, 0.0, 90_000_u64),
            (50_000, 0.9, FRAMES),
            (50_000, -0.9, FRAMES),
            (50_000, 1.1, FRAMES),
            (50_000, -1.1, FRAMES),
            // 区間の全体では 1 フレームを超えるが、ループの終わりまでなら、超えない。
            (50_000, 1.5, 90_000),
            // ループの終わりは、伸び縮みさせるほうの区間にある。
            (100_000, 0.0, 90_000),
            // ちょうどマーカーの上で終わる。
            (90_000, 0.0, 90_000),
        ] {
            let asset = serde_json::from_value(json!(1)).expect("an id");
            let mut audio = AudioClip::whole(asset, &source(FRAMES, rate));
            (audio.looping, audio.loop_fade_ms) = (true, 30.0);
            audio.loop_span = FrameSpan { start: 30_000, end };
            let first = middle as f64 * own * 1.25;
            let second = (FRAMES - middle) as f64 * own + off * 2.0 / f64::from(output);
            let markers = json!([
                { "frame": 0, "beat": 0.0 },
                { "frame": middle, "beat": steady(first) },
                { "frame": FRAMES, "beat": steady(first + second) },
            ]);
            let warp = json!({ "enabled": true, "mode": "beats", "markers": markers });
            audio.warp = serde_json::from_value(warp).expect("a map in range");
            rows.push(((FRAMES, rate, audio, 120.0), Vec::new(), output));
        }
    }
    rows
}

/// 伸び縮みさせるループのつなぎ方を決める長さ。
fn warp_join() -> String {
    let WarpJoin {
        longest,
        shortest,
        away,
        same,
        miss,
        reaches,
    } = WarpJoin::new();
    // 画面は、百万分の 1 のゆとりを持って比べる。
    let reaches: Vec<_> = reaches
        .into_iter()
        .map(|(fastest, half)| (steady(fastest), half))
        .collect();
    format!(
        "{}/**\n * 伸び縮みさせるループの、つなぎ方を決める値 (エンジンの `voices::WarpJoin` の写し)。\n \
         * 重ねる時間は `longest` まで、`shortest` に満たなければ重ねない。打音の頭からは `away` 離す (どれも秒)。\n \
         * 音の速さとテンポの違い (割合) が、どこでも `same` より小さければ、伸び縮みさせない。マーカーのあいだを、もとの速さで読んだときの\n \
         * ずれが `miss` (出力のフレーム) に満たなければ、そこは伸び縮みさせない。\n \
         * `reaches` は、読む速さの上限と、そこまでの速さで片側に読むフレーム数 (遅いものから)。\n */\n\
         export const WARP_JOIN: {{\n  readonly longest: number;\n  readonly shortest: number;\n  readonly away: number;\n  \
         readonly same: number;\n  readonly miss: number;\n  readonly reaches: ReadonlyArray<readonly [fastest: number, half: number]>;\n}} = \
         {{ longest: {longest}, shortest: {shortest}, away: {away}, same: {same}, miss: {miss:?}, reaches: {} }};\n",
        header(),
        json!(reaches)
    )
}

/// 1 度だけ鳴るクリップが、鳴らしきる拍の半分で読んでいる、ファイルのフレーム。
fn halfway(audio: &AudioClip, source: &AssetSource, tempo: f64) -> Option<f64> {
    let half = audio.beats(source, tempo)? / 2.0;
    let spans = audio.spans(source.frames)?;
    let [start, end] = [spans.start, spans.region.end].map(|frame| frame as f64);
    Some(audio.warped().map_or(f64::midpoint(start, end), |warp| {
        warp.frame_at(warp.beat_at(start) + half)
    }))
}

fn join_of(join: Join) -> serde_json::Value {
    match join {
        Join::Cross(fade) => json!(fade),
        Join::Exact => json!("exact"),
        Join::Dip => json!("dip"),
    }
}

fn clip_regions() -> String {
    let plain = clips().into_iter().map(|row| {
        let rate = row.1;
        (row, Vec::new(), rate)
    });
    let rows: Vec<String> = plain
        .chain(crossed())
        .chain(by_section())
        .chain(crowded())
        .map(|((frames, rate, audio, tempo), hits, output)| {
            let out = SampleRate::new(output).expect("a rate in range");
            let (frames, rate, audio, tempo) = (&frames, &rate, &audio, &tempo);
            let hz = SampleRate::new(*rate).expect("a rate in range");
            let found = Regions::of_clip(audio, *frames, hz);
            let played = found.map(|(_, regions)| [regions.start, regions.end]);
            let repeated = found.and_then(|(_, regions)| regions.repeated);
            let looped = repeated.map(|repeated| [repeated.from, repeated.to]);
            let mut loader = Loader::new(*frames, 1, hz).expect("a small sound");
            let mut samples = vec![0.0; usize::try_from(*frames).expect("small")];
            for hit in hits {
                samples[usize::try_from(hit).expect("small")] = 0.5;
            }
            loader.push(&samples);
            let pcm = loader.finish().expect("complete");
            let mut shelf = Shelf::new(1 << 24);
            let room = shelf.reserve(pcm.bytes()).expect("room");
            let source = source(*frames, *rate);
            let sample = shelf.insert(room, source.content, pcm).expect("room");
            let lap = clip_lap(audio, &sample, out, *tempo);
            // アプリが画面に答えるもの: 音の全体の絵と、ループの範囲の絵。
            let outline = |span: FrameSpan| {
                SampleOutline::new((audio.asset, source.content), span, Vec::new(), sample.onsets())
            };
            let whole = outline(FrameSpan {
                start: 0,
                end: *frames,
            });
            let listed = if whole.onsets_left_out == 0 {
                whole.onsets
            } else {
                Vec::new()
            };
            let edges = looped.map(|[start, end]| {
                let part = outline(FrameSpan { start, end });
                [part.hit_before, part.last_hit]
            });
            format!(
                "  {{ frames: {frames}, rate: {rate}, output: {output}, tempo: {tempo}, audio: {}, onsets: {}, left_out: {}, edges: {}, start: {}, played: {}, loop: {}, join: {}, lap: {}, slopes: {}, beats: {}, half: {}, own_tempo: {} }},\n",
                // 32-bit float のいちばん短い 10 進のまま。
                serde_json::to_string(audio).expect("json"),
                json!(listed),
                whole.onsets_left_out,
                json!(edges),
                json!(found.map(|(start, _)| start)),
                json!(played),
                json!(looped),
                json!(repeated.map(|repeated| join_of(repeated.join))),
                lap.map_or_else(
                    || "null".to_owned(),
                    |lap| format!("[{}, {}]", join_of(lap.join), steady(lap.heard))
                ),
                json!(clip_slopes(audio, &sample, out, *tempo).map(|slopes| slopes.map(steady))),
                json!(audio.beats(&source, *tempo).map(steady)),
                json!(halfway(audio, &source, *tempo).map(steady)),
                json!(audio.warp.as_ref().map(|warp| steady(warp.tempo(&source)))),
            )
        })
        .collect();
    format!(
        "{}import type {{ AudioClip }} from \"./AudioClip\";\n\n\
         /**\n * 長さ `frames`・レート `rate` のファイルを、レート `output` のエンジンで鳴らすときの、オーディオクリップの鳴り始め `start`、鳴らす区間 `played`、くり返す区間 `loop`、つなぎ方 `join` (SAMPLE_REGIONS と同じ書き方)、\n \
         * 伸び縮みさせてくり返すときのつなぎ方 (重ねる長さは、出力のフレーム) と、そのあいだに読むファイルのフレーム `lap`、打音の頭 `onsets`、\n \
         * 絵に入りきらなかった打音の数 `left_out` (あれば、`onsets` は空にしてある)、ループの頭と終わりの、それぞれすぐ手前の打音 `edges`、\n \
         * 立ち上がりと終わりの消える部分の長さ `slopes` (ファイルのフレーム)、テンポ `tempo` の曲で鳴らしきるのに要る拍 `beats` と、\n \
         * その半分の拍で読んでいるファイルのフレーム `half`、ワープのもとのテンポ `own_tempo`。\n \
         * 画面の式 (src/logic/clipWave.ts) を突き合わせるためのもので、アプリには入らない。\n */\n\
         export const CLIP_REGIONS: ReadonlyArray<{{\n  readonly frames: number;\n  readonly rate: number;\n  readonly output: number;\n  readonly tempo: number;\n  \
         readonly audio: AudioClip;\n  readonly onsets: readonly number[];\n  readonly left_out: number;\n  \
         readonly edges: readonly [before: number | null, last: number | null] | null;\n  readonly start: number | null;\n  \
         readonly lap: readonly [join: number | \"exact\" | \"dip\", heard: number] | null;\n  \
         readonly played: readonly [number, number] | null;\n  readonly loop: readonly [number, number] | null;\n  \
         readonly join: number | \"exact\" | \"dip\" | null;\n  \
         readonly slopes: readonly [number, number] | null;\n  readonly beats: number | null;\n  readonly half: number | null;\n  readonly own_tempo: number | null;\n}}> = [\n{}];\n",
        header(),
        rows.concat()
    )
}

fn sample_join() -> String {
    format!(
        "{}/**\n * ループのつなぎ方を分ける長さ (秒)。`long_loop` 以上のループで、重ねる音が `edge` より短ければ、重ねずに音量を下げてつなぐ。\n \
         * エンジンの `voices::LONG_LOOP_SECONDS` と `voices::EDGE_SECONDS` の写し。\n */\n\
         export const SAMPLE_JOIN = {{ long_loop: {LONG_LOOP_SECONDS}, edge: {EDGE_SECONDS} }} as const;\n",
        header()
    )
}

fn json_name(value: impl serde::Serialize) -> String {
    let value = serde_json::to_value(value).expect("json");
    value.as_str().expect("a name is a string").to_owned()
}

/// デバイスの種類ごとの、チェーンの中の部分 (`DeviceKind::part`)。
fn chain_parts() -> String {
    let rows: Vec<String> = DeviceKind::ALL
        .iter()
        .map(|kind| {
            let part = match kind.part() {
                ChainPart::Notes => "notes",
                ChainPart::Instrument => "instrument",
                ChainPart::Audio => "audio",
            };
            format!("  {}: \"{part}\",\n", json_name(kind))
        })
        .collect();
    format!(
        "{}import type {{ DeviceKind }} from \"./DeviceKind\";\n\n\
         /** デバイスの種類ごとの、チェーンの中の部分。並びは、ノート・音源・音の順 (Rust の `DeviceKind::part` の写し)。 */\n\
         export const CHAIN_PARTS: {{ readonly [kind in DeviceKind]: \"notes\" | \"instrument\" | \"audio\" }} = {{\n{}}};\n",
        header(),
        rows.concat()
    )
}

/// デバイスの種類ごとの、画面での名前 (`DeviceKind::label`)。
fn device_names() -> String {
    let rows = DeviceKind::ALL.iter();
    let rows = rows.map(|kind| format!("  {}: \"{}\",\n", kind.name(), kind.label()));
    format!(
        "{}import type {{ DeviceKind }} from \"./DeviceKind\";\n\n\
         /** デバイスの種類の、画面での名前 (Rust の `DeviceKind::label` の写し)。 */\n\
         export const KIND_NAMES: {{ readonly [kind in DeviceKind]: string }} = {{\n{}}};\n",
        header(),
        rows.collect::<String>()
    )
}

/// ラックとチェーンとマクロの数の上限。
fn rack_limits() -> String {
    format!(
        "{}/** ラックの数と音源でないデバイスの数 (どちらも持ち主 1 つに)、チェーンの数とマクロの数 (どちらもラック 1 つに)、マクロ 1 つの先の数の上限。Rust の `MAX_RACKS_PER_HOST`、`MAX_EFFECTS_PER_TRACK`、`MAX_CHAINS_PER_RACK`、`MAX_MACROS_PER_RACK`、`MAX_MACRO_TARGETS` の写し。 */\n\
         export const RACK_LIMITS = {{ racks: {MAX_RACKS_PER_HOST}, effects: {MAX_EFFECTS_PER_TRACK}, chains: {MAX_CHAINS_PER_RACK}, macros: {MAX_MACROS_PER_RACK}, targets: {MAX_MACRO_TARGETS} }} as const;\n",
        header(),
    )
}

/// 音から表を切るときの、1 周期の長さの範囲と、ふつうの混ぜる割合。
fn table_cut_limits() -> String {
    let (least, most) = (Cutting::LENGTHS.start(), Cutting::LENGTHS.end());
    let fade = Cutting::FADE;
    format!(
        "{}\n/** 音から表を切るときの、1 周期のフレーム数の範囲と、ふつうの混ぜる割合。Rust の `Cutting::LENGTHS`、`Cutting::FADE` の写し。 */\nexport const TABLE_CUT_LIMITS = {{ least: {least}, most: {most}, fade: {fade} }} as const;\n",
        header(),
    )
}

/// バウンスの上限。
fn bounce_limits() -> String {
    let (turns, tail) = (BounceOrder::MAX_TURNS, BounceOrder::TAIL_SECONDS);
    format!(
        "{}\n/** バウンスで鳴らす周の数と、曲の終わりから余韻を待つ長さ (秒) の上限。Rust の `BounceOrder::MAX_TURNS`、`BounceOrder::TAIL_SECONDS` の写し。 */\nexport const BOUNCE_LIMITS = {{ turns: {turns}, tail_seconds: {tail} }} as const;\n",
        header(),
    )
}

/// ドラムのパッドの数の上限と、聞くときの強さ (`pad_play` で省いたときのもの)。
fn pad_limits() -> String {
    let press = serde_json::json!({ "op": "pad_play", "track": 1, "pad": 1 });
    let press = serde_json::from_value(press).expect("a press without its strength");
    let aoto_ipc::Request::PadPlay { velocity, .. } = press else {
        panic!("pad_play is no press of a pad: {press:?}");
    };
    format!(
        "{}\n/** トラック 1 つのパッドの数の上限と、パッドを聞くときの強さ。Rust の `MAX_PADS_PER_TRACK` と、`pad_play` の既定の強さの写し。 */\nexport const PAD_LIMITS = {{ pads: {MAX_PADS_PER_TRACK}, velocity: {velocity} }} as const;\n",
        header(),
    )
}

/// まとめて取り込めるファイルの数の上限。
fn import_limits() -> String {
    format!(
        "{}\n/** まとめて取り込めるファイルの数の上限。Rust の `MAX_FILES_AT_ONCE` の写し。 */\nexport const IMPORT_LIMITS = {{ files: {} }} as const;\n",
        header(),
        aoto_ipc::MAX_FILES_AT_ONCE,
    )
}

/// クリップの長さの上限。
fn clip_limit() -> String {
    format!(
        "{}\n/** クリップの長さの上限 (拍)。中身で違う。ノート 1 つの長さも `notes` まで。Rust の `ClipContent::most_beats` の写し。 */\nexport const CLIP_LIMIT = {{ notes: {MAX_CLIP_BEATS}, audio: {MAX_AUDIO_CLIP_BEATS} }} as const;\n",
        header(),
    )
}

/// 曲の時間の線の、点を置けるいちばんうしろ。
fn song_limit() -> String {
    format!(
        "{}\n/** 曲の限り (拍)。曲の時間の線の点は、ここまで。Rust の `MAX_SONG_BEATS` の写し。 */\nexport const SONG_LIMIT = {MAX_SONG_BEATS};\n",
        header(),
    )
}

/// スケールの種類ごとの、主音から数えた半音 (`ScaleType::degrees`)。
fn scales() -> String {
    let rows: Vec<String> = ScaleType::ALL
        .iter()
        .map(|scale| format!("  {}: {:?},\n", json_name(scale), scale.degrees()))
        .collect();
    format!(
        "{}import type {{ ScaleType }} from \"./ScaleType\";\n\n\
         /** スケールの種類ごとの、主音から数えた半音 (Rust の `ScaleType::degrees` の写し)。 */\n\
         export const SCALES: {{ readonly [scale in ScaleType]: readonly number[] }} = {{\n{}}};\n",
        header(),
        rows.concat()
    )
}

/// ワープのマーカーのあいだの、もとのテンポの範囲。
fn warp_tempos() -> String {
    format!(
        "{}/** ワープのマーカーのあいだの、もとのテンポ (BPM) の、いちばん小さい値と大きい値 (丸めのぶんを含む)。Rust の `WARP_TEMPOS` の写し。 */\n\
         export const WARP_TEMPOS = {} as const;\n",
        header(),
        json!([WARP_TEMPOS.0, WARP_TEMPOS.1])
    )
}

/// ノートをそろえる格子 (`QuantizeGrid::ALL` の並び) と、その間隔。
fn quantize_grids() -> String {
    let rows: Vec<String> = QuantizeGrid::ALL
        .iter()
        .map(|grid| {
            format!(
                "  {{ grid: \"{}\", beats: {} }},\n",
                json_name(grid),
                json!(grid.beats())
            )
        })
        .collect();
    format!(
        "{}import type {{ QuantizeGrid }} from \"./QuantizeGrid\";\n\n\
         /** ノートをそろえる格子と、その間隔 (拍)。Rust の `QuantizeGrid` の並びのまま。 */\n\
         export const QUANTIZE_GRIDS: readonly {{ readonly grid: QuantizeGrid; readonly beats: number }}[] = [\n{}];\n",
        header(),
        rows.concat()
    )
}

/// 波形の絵 1 枚の、点の数の上限。
fn outline_limit() -> String {
    format!(
        "{}/** 波形の絵 1 枚の、点の数の上限。Rust の `MAX_OUTLINE_POINTS` の写し。 */\n\
         export const OUTLINE_LIMIT = {};\n",
        header(),
        aoto_ipc::MAX_OUTLINE_POINTS
    )
}

/// マーカー `marker` (1 始まり) を、拍を変えずに動かせる、いちばん手前と奥のフレーム。コマンドを送って、通るかどうかで確かめる。
/// どこへも動かせなければ `None`。
fn room(
    session: &Session,
    track: usize,
    marker: usize,
    now: WarpMarker,
    frames: u64,
) -> Option<[u64; 2]> {
    let passes = |frame: u64| {
        let command = Command::WarpMarkerMove {
            track: track.into(),
            scene: 1.into(),
            marker,
            frame,
            beat: now.beat,
        };
        session.clone().dispatch(&command).is_ok()
    };
    // 通るところは、ひと続き。いまの場所は、差し替えたあとの音では、通らないことがある。
    let start = std::iter::once(now.frame).chain((0..=1_000).map(|part| frames * part / 1_000));
    let start = start.into_iter().find(|frame| passes(*frame))?;
    let (mut low, mut below) = (start, None);
    while low > below.map_or(0, |below| below + 1) {
        let middle = u64::midpoint(below.map_or(0, |below| below + 1), low);
        if passes(middle) {
            low = middle;
        } else {
            below = Some(middle);
        }
    }
    let (mut high, mut above) = (start, frames + 1);
    while high + 1 < above {
        let middle = u64::midpoint(high, above);
        if passes(middle) {
            high = middle;
        } else {
            above = middle;
        }
    }
    Some([low, high])
}

/// マーカーの場所 (ファイルの長さに対する割合) と、書くなら、その拍。
type Place = (f64, Option<f64>);
/// ファイルの長さとレート、マーカーと、もとのテンポ、あとで差し替える音のレート。
type Map<'a> = (u64, u32, &'a [Place], f64, Option<u32>);

/// マーカーを動かせる範囲の、答え合わせの表。
fn warp_rooms() -> String {
    let maps: [Map; 10] = [
        (
            48_000,
            48_000,
            &[(0.0, None), (0.5, None), (1.0, None)],
            120.0,
            None,
        ),
        (
            200_000,
            44_100,
            &[(0.1, None), (0.4, None), (0.8, None)],
            97.3,
            None,
        ),
        // 隣との範囲より先に、テンポの上限と下限に当たる。
        (
            9_600_000,
            96_000,
            &[(0.0, None), (0.5, None), (1.0, None)],
            990.0,
            None,
        ),
        (
            9_600_000,
            96_000,
            &[(0.0, None), (0.5, None), (1.0, None)],
            21.0,
            None,
        ),
        (
            96_000,
            8_000,
            &[(0.2, None), (0.3, None), (0.9, None)],
            21.0,
            None,
        ),
        (
            400_000,
            192_000,
            &[(0.0, None), (0.01, None), (1.0, None)],
            990.0,
            None,
        ),
        (1_000, 48_000, &[(0.0, None), (1.0, None)], 400.0, None),
        // 差し替えたら、終わり (はじめ、両方) の区間が、テンポの範囲の外になった。
        (
            192_000,
            48_000,
            &[(0.0, None), (0.5, Some(7.0)), (1.0, None)],
            120.0,
            Some(24_000),
        ),
        (
            192_000,
            48_000,
            &[
                (0.0, None),
                (0.25, Some(0.5)),
                (0.5, Some(5.0)),
                (1.0, None),
            ],
            120.0,
            Some(24_000),
        ),
        (
            192_000,
            48_000,
            &[(0.0, None), (0.5, None), (1.0, None)],
            30.0,
            Some(24_000),
        ),
    ];
    let mut rows = Vec::new();
    for (frames, rate, places, bpm, replaced) in maps {
        let mut session = Session::demo();
        let track = session.project().tracks.len() + 1;
        let (track_ref, scene) = (track.into(), 1.into());
        let sound = |rate| {
            Box::new(AssetSource {
                content: Identity::from_digest(1 << 30, [1; 32]),
                ..source(frames, rate)
            })
        };
        let ends =
            [places.first(), places.last()].map(|place| at(frames, place.expect("places").0));
        let commands = [
            Command::AudioTrackAdd {
                name: "Loops".to_owned(),
            },
            Command::AssetAdd {
                source: sound(rate),
            },
            Command::ClipSetAudio {
                track: track_ref,
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            },
            Command::ClipSetRegion {
                track: track_ref,
                scene,
                start: ends[0],
                end: ends[1],
            },
            Command::ClipSetWarpTempo {
                track: track_ref,
                scene,
                bpm,
            },
        ];
        let inner = places.iter().skip(1).take(places.len() - 2);
        let adds = inner.map(|(place, beat)| Command::WarpMarkerAdd {
            track: track_ref,
            scene,
            frame: at(frames, *place),
            beat: *beat,
        });
        let replace = replaced.map(|rate| Command::AssetReplace {
            asset: 1.into(),
            source: sound(rate),
        });
        for command in commands.into_iter().chain(adds).chain(replace) {
            session
                .dispatch(&command)
                .unwrap_or_else(|error| panic!("{command:?}: {error}"));
        }
        let clip = session.project().tracks[track - 1].clips[0].as_ref();
        let markers = clip
            .and_then(|clip| clip.audio()?.warp.clone())
            .expect("warp")
            .markers;
        for (index, marker) in markers.iter().enumerate() {
            let found = room(&session, track, index + 1, *marker, frames);
            let rate = replaced.unwrap_or(rate);
            rows.push(format!(
                "  {{ frames: {frames}, rate: {rate}, markers: {}, index: {index}, room: {} }},\n",
                json!(*markers),
                json!(found)
            ));
        }
    }
    format!(
        "{}import type {{ WarpMarker }} from \"./WarpMarker\";\n\n\
         /**\n * ワープのマーカー `index` (0 始まり) を、拍を変えずに動かせる、いちばん手前と奥のフレーム `room`。コマンド `warp-marker-move` が通るかどうかで\n \
         * 確かめた。どこへも動かせなければ null。画面の式 (src/logic/warpRoom.ts) を突き合わせるためのもので、アプリには入らない。\n */\n\
         export const WARP_ROOMS: ReadonlyArray<{{\n  readonly frames: number;\n  readonly rate: number;\n  \
         readonly markers: readonly WarpMarker[];\n  readonly index: number;\n  readonly room: readonly [number, number] | null;\n}}> = [\n{}];\n",
        header(),
        rows.concat()
    )
}

/// 長さ `frames` の、割合 `place` のフレーム。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 から 1 の割合"
)]
fn at(frames: u64, place: f64) -> u64 {
    (frames as f64 * place).round() as u64
}

/// 曲の拍。値の飛ぶところ (周の頭と半分) は選ばない: 画面は、tick に丸めずに数える。
const LFO_BEATS: [f64; 9] = [0.0, 0.21, 0.9, 1.37, 2.2, 3.1, 5.3, 97.77, 4_001.23];
/// 同じ点で、再生を始めてから鳴らしたフレーム数 (48 kHz)。
const LFO_FRAMES: [u64; 9] = [
    0,
    172_801_234,
    4_321,
    1,
    96_000,
    777,
    23_456,
    48_000_000,
    60_000,
];

/// 先: `pan`、`volume_db`、`send`、デバイス 3 のパラメータの名前。
fn automated(name: &str) -> Automated {
    let target = match name {
        "pan" | "volume_db" => json!({ "type": "track_mix", "param": name }),
        "send" => json!({ "type": "send_level", "to": 7 }),
        param => json!({ "type": "device_param", "device": 3, "param": param }),
    };
    serde_json::from_value(target).expect("a target")
}

/// LFO 1 つ。`targets` は、先と量。
fn lfo(id: u32, shape: &str, beats: f64, (phase, seed): (f32, u32), pull: &[(&str, f32)]) -> Lfo {
    let targets: Vec<serde_json::Value> = pull
        .iter()
        .map(|(target, depth)| {
            let target = automated(target);
            json!({ "target": target, "depth": depth })
        })
        .collect();
    serde_json::from_value(json!({
        "id": id, "shape": shape, "rate": { "beats": beats },
        "phase": phase, "seed": seed, "targets": targets,
    }))
    .expect("an LFO")
}

/// 揺れを調べる 1 件: 先と、もとの値と、LFO。
fn swings() -> Vec<(String, &'static str, f32, Vec<Lfo>)> {
    const PAN: &str = "pan";
    const VOLUME: &str = "volume_db";
    const CUTOFF: &str = "cutoff_hz";
    let mut rows = Vec::new();
    for shape in [
        "sine",
        "triangle",
        "saw_up",
        "saw_down",
        "square",
        "sample_hold",
    ] {
        for (beats, phase, seed) in [(4.0, 0.0, 0), (2.0 / 3.0, 0.3, 7), (6.0, 1.0, u32::MAX)] {
            rows.push((
                format!("{shape} of {beats:.2} beats from {phase}"),
                PAN,
                0.1,
                vec![lfo(1, shape, beats, (phase, seed), &[(PAN, 0.4)])],
            ));
        }
        // 秒の速さ。
        for (hz, phase, seed) in [(0.3, 0.0, 0), (7.3, 0.3, 7), (0.01, 1.0, u32::MAX)] {
            let mut own = lfo(1, shape, 4.0, (phase, seed), &[(PAN, 0.4)]);
            own.rate = LfoRate::Hz(hz);
            let name = format!("{shape} of {hz} Hz from {phase}");
            rows.push((name, PAN, 0.1, vec![own]));
        }
    }
    let two = |target, one, other| {
        vec![
            lfo(1, "sine", 4.0, (0.0, 0), &[(target, one)]),
            lfo(
                2,
                "square",
                3.0,
                (0.1, 0),
                &[(VOLUME, 0.9), (target, other)],
            ),
        ]
    };
    for (name, target, base, one, other) in [
        ("two on a logarithmic knob", CUTOFF, 900.0, 0.2, -0.15),
        ("past the top", CUTOFF, 15_000.0, 0.5, 0.5),
        ("past the bottom", CUTOFF, 25.0, -0.5, 0.5),
        ("two that cancel out in part", PAN, 0.0, 0.6, -0.6),
        ("a send", "send", -12.0, 0.1, 0.3),
        ("a depth of nothing", PAN, 0.5, 0.0, 0.0),
    ] {
        rows.push((name.to_owned(), target, base, two(target, one, other)));
    }
    // オフ: 範囲の外なので、動かない。
    let cut = "crush_rate_hz";
    rows.push(("off stays off".to_owned(), cut, 0.0, two(cut, 0.5, 0.5)));
    // 四角は、量そのもの: 帯の端。
    for (target, base) in [(PAN, -0.8), (VOLUME, -6.0), (CUTOFF, 440.0)] {
        for depth in [-1.0, -0.3, 0.05, 1.0] {
            rows.push((
                format!("the edge {depth} of {target}"),
                target,
                base,
                vec![lfo(1, "square", 256.0, (0.0, 0), &[(target, depth)])],
            ));
        }
    }
    rows
}

fn lfo_swings() -> String {
    let rows: Vec<String> = swings()
        .into_iter()
        .map(|(name, target, base, lfos)| {
            let target = automated(target);
            let rate = SampleRate::new(48_000).expect("a rate");
            // 鳴らした長さは、拍とは別に進む (頭出しと折り返しがある)。
            let played = LFO_FRAMES.iter();
            let points: Vec<(f64, f64, f32)> = LFO_BEATS
                .iter()
                .zip(played)
                .map(|(beat, played)| {
                    let at = Beats::from_f64(*beat).expect("a beat");
                    (
                        *beat,
                        *played as f64 / f64::from(rate.hz()),
                        swung(&lfos, target, base, (at, *played), rate).expect("a moved value"),
                    )
                })
                .collect();
            let row = json!({
                "name": name, "target": target, "base": base, "lfos": lfos, "points": points,
            });
            format!("  {row},\n")
        })
        .collect();
    format!(
        "{}import type {{ Lfo }} from \"./Lfo\";\n\n\
         /**\n * もとの値が `base` のつまみ `target` を、`lfos` が揺らした値: `points` は `[曲の拍, 鳴らした秒, 値]`。エンジンの `lfo::swung` の答え。\n */\n\
         export const LFO_SWINGS: readonly {{ readonly name: string; readonly target: Lfo[\"targets\"][number][\"target\"]; \
         readonly base: number; readonly lfos: readonly Lfo[]; readonly points: readonly (readonly [number, number, number])[] }}[] = [\n{}];\n",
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
        ("SAMPLE_REGIONS.ts", sample_regions()),
        ("CLIP_REGIONS.ts", clip_regions()),
        ("LFO_SWINGS.ts", lfo_swings()),
        ("MACRO_REACHES.ts", macro_reaches::macro_reaches(header())),
        ("SAMPLE_JOIN.ts", sample_join()),
        ("CHAIN_PARTS.ts", chain_parts()),
        ("DEVICES.ts", device_names()),
        ("RACK_LIMITS.ts", rack_limits()),
        ("LIMITS.ts", limits::limits(header())),
        ("BOUNCE_LIMITS.ts", bounce_limits()),
        ("TABLE_CUT_LIMITS.ts", table_cut_limits()),
        ("PAD_LIMITS.ts", pad_limits()),
        ("IMPORT_LIMITS.ts", import_limits()),
        ("SCALES.ts", scales()),
        ("OUTLINE_LIMIT.ts", outline_limit()),
        ("WARP_JOIN.ts", warp_join()),
        ("WARP_TEMPOS.ts", warp_tempos()),
        ("QUANTIZE_GRIDS.ts", quantize_grids()),
        ("WARP_ROOMS.ts", warp_rooms()),
        ("SONG_CUTS.ts", song_cuts::song_cuts(header())),
        ("MIN_PLACEMENT.ts", song_cuts::min_placement(header())),
        ("BENDS.ts", bends::bends(header())),
        ("SONG_PLACES.ts", song_places::song_places(header())),
        ("SONG_LIMIT.ts", song_limit()),
        ("CLIP_LIMIT.ts", clip_limit()),
        ("WAVE_SHAPES.ts", wave_shapes::wave_shapes(header())),
    ];
    for (name, text) in &tables {
        digits::check(name, text);
    }
    digits::check_the_list(&tables);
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

/// 表の伸び縮みするループには、設定のとおり重ねるもの・短くなるもの・重ねずに下げるもの・そのままつなぐものが、どれも入っている。
#[test]
fn the_table_covers_every_way_to_join_a_stretched_loop() {
    let (mut whole, mut shorter, mut dipped, mut exact, mut plain) = (0, 0, 0, 0, 0);
    for ((frames, rate, audio, tempo), hits, output) in crossed() {
        let out = SampleRate::new(output).expect("a rate in range");
        let hz = SampleRate::new(rate).expect("a rate in range");
        let mut samples = vec![0.0; usize::try_from(frames).expect("small")];
        for hit in &hits {
            samples[usize::try_from(*hit).expect("small")] = 0.5;
        }
        let mut loader = Loader::new(frames, 1, hz).expect("a small sound");
        loader.push(&samples);
        let pcm = loader.finish().expect("complete");
        let mut shelf = Shelf::new(1 << 24);
        let room = shelf.reserve(pcm.bytes()).expect("room");
        let sample = shelf.insert(room, source(frames, rate).content, pcm);
        let sample = sample.expect("room");
        let mut found: Vec<u64> = sample.onsets().iter().map(|at| u64::from(*at)).collect();
        found.sort_unstable();
        let mut hits = hits;
        hits.sort_unstable();
        assert_eq!(found, hits, "the hits are where the row puts them");
        let speed = f64::from(audio.transpose / 12.0).exp2();
        let wanted = f64::from(audio.loop_fade_ms) / 1_000.0 * f64::from(output) / speed;
        match clip_lap(&audio, &sample, out, tempo).map(|lap| lap.join) {
            Some(Join::Cross(over)) if over as f64 >= wanted - 1.0 => whole += 1,
            Some(Join::Cross(_)) => shorter += 1,
            Some(Join::Dip) => dipped += 1,
            Some(Join::Exact) => exact += 1,
            None => plain += 1,
        }
    }
    for count in [whole, shorter, dipped, exact, plain] {
        assert!(count >= 5, "{whole} {shorter} {dipped} {exact} {plain}");
    }
}

/// 表には、丸めで空になる区間・そのままつなぐもの・下げてつなぐもの・重ねるもの (前向きと逆再生) が、どれも入っている。
#[test]
fn the_table_covers_every_way_to_join_a_loop() {
    let found: Vec<_> = cuts()
        .iter()
        .map(|(frames, rate, settings)| {
            let rate = SampleRate::new(*rate).expect("a rate in range");
            (settings.smp_reverse, Regions::of(settings, *frames, rate))
        })
        .collect();
    assert_eq!(found[0].1, None);
    for reverse in [BandSwitch::Disabled, BandSwitch::Enabled] {
        let joins = || {
            let same = found.iter().filter(move |(way, _)| *way == reverse);
            same.filter_map(|(_, regions)| Some(regions.as_ref()?.repeated?.join))
        };
        assert!(joins().any(|join| join == Join::Exact), "{reverse:?}");
        assert!(joins().any(|join| join == Join::Dip), "{reverse:?}");
        assert!(
            joins().any(|join| matches!(join, Join::Cross(_))),
            "{reverse:?}"
        );
    }
}
