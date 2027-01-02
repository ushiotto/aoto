//! フィルターの種類を、線が数 ms ごとに替えるとき (#265)。エンジンの外から聴いた決まり。
//!
//! つなぐ計算そのものは、`src/chain/filter/tests.rs` が模型と比べる。ここで見るのは、線・LFO・マクロの道の全部を通った音:
//! 段差は、替えないときの動きに、混ぜるぶんを足した大きさまで。ブロックの切り方では変わらない。

#![cfg(test)]

use aoto_core::{
    ClipRef, Command, Filter, Generation, Instrument, LaunchQuantize, LfoShape, MacroRef, ParamId,
    Ref, Session,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use proptest::prelude::*;

/// 種類が替わるブロックでも、確保も解放もしない。
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: u32 = 48_000;

/// 5 ms。
const FADE: f64 = 240.0;

/// 120 BPM で、1 拍は 24,000 フレーム。
const BEAT: f64 = 24_000.0;

const TYPES: [Filter; 4] = [
    Filter::Lowpass,
    Filter::Off,
    Filter::Highpass,
    Filter::Bandpass,
];

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

const MACRO: MacroRef = MacroRef::Within {
    rack: Ref::Position(1),
    r#macro: Ref::Position(1),
};

/// 110 Hz の正弦波が鳴り続けるクリップ。LFO がカットオフを揺らし、マクロの線がレゾナンスを動かす。`line` は、種類の線。
fn humming(kind: Filter, line: Option<String>) -> Session {
    let mut s = Session::default();
    let (track, scene) = (1.into(), ClipRef::from(1));
    let line_on = |target: &str, points: &str| Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: target.parse().unwrap(),
        points: points
            .split_whitespace()
            .map(|own| own.parse().unwrap())
            .collect(),
    };
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 120.0 },
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            },
            Command::SceneAdd { name: "a".into() },
            Command::TrackAdd { name: "1".into() },
            // 変調のない FM は、ただの正弦波。
            Command::tune(1, ParamId::Instrument, Instrument::Fm),
            Command::tune(1, ParamId::FmIndex, 0.0),
            Command::tune(1, ParamId::Filter, kind),
            Command::tune(1, ParamId::CutoffHz, 400.0),
            Command::RackGroup {
                track: 1.into(),
                first: 4.into(),
                last: 4.into(),
            },
            Command::MacroAdd {
                track: 1.into(),
                rack: 1.into(),
                name: None,
            },
            Command::MacroMap {
                track: 1.into(),
                r#macro: MACRO,
                device: 4.into(),
                param: ParamId::Resonance,
                from: Some(0.0),
                to: Some(0.8),
            },
            Command::LfoAdd {
                track: 1.into(),
                shape: LfoShape::Sine,
                rate: "1".parse().unwrap(),
            },
            Command::LfoSetDepth {
                track: 1.into(),
                lfo: 1.into(),
                target: "device_param/4/cutoff_hz".parse().unwrap(),
                depth: 0.3,
            },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "c".into(),
            },
            Command::ClipSetLength {
                track,
                scene,
                beats: 1.0,
            },
            Command::NoteAdd {
                track,
                scene,
                pitch: 45,
                start: 0.0,
                length: 1.0,
                velocity: 100,
            },
            line_on("macro/1.1", "0:0.2 0.5:1 1:0.2"),
        ],
    );
    if let Some(points) = line {
        run(&mut s, &[line_on("device_param/4/filter", &points)]);
    }
    run(&mut s, &[Command::ClipLaunch { track, scene }]);
    s
}

/// `gaps` フレームごとに、種類を 1 つ先へ替える線。1 拍で終わる。
fn hopping(gaps: &[u32]) -> String {
    let mut at = 0;
    let words = gaps.iter().cycle().zip(TYPES.iter().cycle());
    let words = words.map(|(gap, kind)| {
        let word = format!("{}:{}:hold", f64::from(at) / BEAT, name(*kind));
        at += gap;
        (at, word)
    });
    let words = words.take_while(|(at, _)| *at < 24_000);
    let words: Vec<String> = words.map(|(_, word)| word).take(250).collect();
    words.join(" ")
}

const fn name(kind: Filter) -> &'static str {
    match kind {
        Filter::Off => "off",
        Filter::Lowpass => "lowpass",
        Filter::Highpass => "highpass",
        Filter::Bandpass => "bandpass",
    }
}

const FRAMES: usize = 20_000;

fn play(session: &Session, cuts: &[usize]) -> Vec<f32> {
    let (project, runtime) = (session.project(), session.runtime());
    let plan = RenderPlan::new(Generation::FIRST, project, runtime, SR);
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0; FRAMES * 2];
    let mut rest = out.as_mut_slice();
    for cut in cuts.iter().cycle() {
        if rest.is_empty() {
            break;
        }
        let (block, later) = rest.split_at_mut((cut * 2).min(rest.len()));
        assert_no_alloc(|| engine.render(&plan, block));
        rest = later;
    }
    out
}

/// 左の音の、いちばん大きな段差と、いちばん大きな値。
fn steps(out: &[f32]) -> (f64, f64) {
    let left: Vec<f64> = out.iter().step_by(2).map(|x| f64::from(*x)).collect();
    let step = left.windows(2).map(|own| (own[1] - own[0]).abs());
    let peak = left.iter().map(|x| x.abs());
    (step.fold(0.0, f64::max), peak.fold(0.0, f64::max))
}

/// 替えないときの、どの種類でもいちばん大きな段差と値。
fn still() -> (f64, f64) {
    TYPES.iter().fold((0.0, 0.0), |(step, peak), kind| {
        let own = steps(&play(&humming(*kind, None), &[512]));
        (f64::max(step, own.0), f64::max(peak, own.1))
    })
}

/// 1 ms から 20 ms ごとに替え続けても、段にならない。
#[test]
fn a_line_that_changes_the_type_every_few_milliseconds_never_steps() {
    let (own, loudest) = still();
    assert!(own > 1e-3, "前提: 鳴っている");
    for gap in [48, 96, 144, 240, 241, 480, 960] {
        let out = play(&humming(Filter::Off, Some(hopping(&[gap]))), &[128]);
        let (step, peak) = steps(&out);
        // 混ざる 2 つの音の開きは、いちばん大きな値の 2 倍まで。
        let most = own + 2.0 * loudest.max(peak) / FADE;
        println!("{gap} フレームごと: 段差 {step:.5} (上限 {most:.5}、替えないとき {own:.5})");
        assert!(step <= most, "{gap} フレームごと: {step} (上限 {most})");
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(24))]

    /// 線が種類をどう替えても、ブロックの切り方で音は変わらない。
    #[test]
    fn a_line_of_types_does_not_depend_on_blocks(
        gaps in prop::collection::vec(24u32..1_500, 1..8),
        cuts in prop::collection::vec(1usize..700, 1..6),
    ) {
        let session = humming(Filter::Off, Some(hopping(&gaps)));
        let (whole, cut) = (play(&session, &[FRAMES]), play(&session, &cuts));
        prop_assert!(whole.iter().zip(&cut).all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}
