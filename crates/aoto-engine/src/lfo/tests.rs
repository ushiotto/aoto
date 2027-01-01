//! フレーム n での値を、決まりをそのまま書いた、遅くて単純な計算 ([`expected`]) と比べる。
//!
//! 形・足す順・目盛り・デバイスの遅れ・種から値を作る式は、本体のものを借りず、ここに書く。曲の位置も、本体の時計を見ずに、
//! 1 フレームずつ足して数える。比べるのは、値が飛んでから落ち着いたあとのフレーム。飛んだところは、速さだけを見る
//! (つなぎ方そのものは、`envelope/tests.rs` が見ている)。

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use aoto_core::{
    Automated, Automation, Beats, Bpm, Command, DeviceKind, EnvelopeTargetRef, Generation,
    LaunchQuantize, Lfo, LfoRate, LfoShape, ParamValue, Project, Range, SampleFrame, SampleRate,
    Scaling, Session, Smoothing,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

use super::{sine, SongClock};
use crate::plan::RenderPlan;
use crate::timeline::Timeline;
use crate::Engine;

const SR: u32 = 48_000;
/// 編集のあと、遅れの移り替えも、つなぎも終わるまで。
const SETTLED: usize = 1_300;

struct Aim {
    to: &'static str,
    min: f64,
    max: f64,
    log: bool,
    /// つまみが端から端まで動く長さ。
    ramp: usize,
    /// クリップの音が、そこに着くまでの遅れ。
    late: usize,
}

const fn aim(to: &'static str, (min, max): (f64, f64), late: usize) -> Aim {
    Aim {
        to,
        min,
        max,
        log: false,
        ramp: 240,
        late,
    }
}

const AIMS: [Aim; 8] = [
    aim("device_param/2/comp_threshold_db", (-60.0, 0.0), 0),
    Aim {
        log: true,
        ..aim("device_param/5/cutoff_hz", (20.0, 20_000.0), 72)
    },
    aim("device_param/6/gain_db", (-70.0, 24.0), 72),
    aim("device_param/7/sat_drive_db", (0.0, 48.0), 91),
    Aim {
        ramp: 480,
        ..aim("device_param/8/eq_bell2_db", (-24.0, 24.0), 110)
    },
    aim("track_mix/volume_db", (-70.0, 6.0), 110),
    aim("track_mix/pan", (-1.0, 1.0), 110),
    aim("send_level/3", (-70.0, 6.0), 110),
];
/// エンベロープが動かすことのある先。
const LINED: usize = 5;

impl Aim {
    /// 目盛りの上の場所 (0 から 1)。
    fn place(&self, value: f64) -> f64 {
        if self.log {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }

    #[expect(clippy::cast_possible_truncation, reason = "テストの値")]
    fn value(&self, place: f64) -> f32 {
        let value = if self.log {
            self.min * (self.max / self.min).powf(place)
        } else {
            self.min + (self.max - self.min) * place
        };
        value.clamp(self.min, self.max) as f32
    }
}

fn target(text: &str) -> EnvelopeTargetRef {
    text.parse().expect("target")
}

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// 遅れのあるデバイスの並んだトラックに、1 拍のクリップ。`line` は、音量のエンベロープの、頭と終わりの場所。
fn stage(line: Option<(f64, f64)>) -> Session {
    let mut s = Session::default();
    let insert = |position, kind| Command::DeviceInsert {
        track: 1.into(),
        position,
        kind,
        chain: None,
    };
    let track = 1.into();
    let mut steps = vec![
        Command::TrackAdd { name: "a".into() },
        Command::TrackAdd { name: "b".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::SendSet {
            track,
            to: 3.into(),
            level_db: -6.0,
        },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        insert(2, DeviceKind::Compressor),
        insert(7, DeviceKind::Saturator),
        insert(8, DeviceKind::Eq),
        Command::SceneAdd { name: "s".into() },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "c".into(),
        },
        Command::ClipSetLength {
            track,
            scene: 1.into(),
            beats: 1.0,
        },
        Command::NoteAdd {
            track,
            scene: 1.into(),
            pitch: 50,
            start: 0.0,
            length: 0.5,
            velocity: 100,
        },
    ];
    if let Some((from, to)) = line {
        let own = &AIMS[LINED];
        steps.push(Command::EnvelopeSet {
            track: track.into(),
            scene: 1.into(),
            target: target(own.to).into(),
            points: vec![
                format!("0:{}", own.value(from)).parse().expect("point"),
                format!("1:{}", own.value(to)).parse().expect("point"),
            ],
        });
    }
    steps.push(Command::ClipLaunch {
        track,
        scene: 1.into(),
    });
    run(&mut s, &steps);
    s
}

fn plan(session: &Session) -> RenderPlan {
    let (project, runtime) = (session.project(), session.runtime());
    RenderPlan::new(Generation::FIRST, project, runtime, SR)
}

/// 曲の、あるフレームの頭。
#[derive(Debug, Clone, Copy)]
struct Now {
    /// 曲の位置 (拍)。
    beat: f64,
    /// 再生を始めてからのフレーム数。
    played: f64,
    /// クリップの頭からの拍 (頭出しをしたあとは、数えない)。
    clip: Option<f64>,
}

/// 何周めかと、周の中の位置。
fn turn(lfo: &Lfo, now: Now) -> (f64, f64) {
    let gone = match lfo.rate {
        LfoRate::Beats(beats) => now.beat / beats,
        LfoRate::Hz(hz) => now.played / f64::from(SR) * hz,
    };
    // 浮動小数点の丸めで、周の手前に落ちない。
    let gone = gone + f64::from(lfo.phase) + 1e-9;
    (gone.floor(), gone - gone.floor())
}

/// 形の決まり。
fn wave(lfo: &Lfo, now: Now) -> f64 {
    let (cycle, at) = turn(lfo, now);
    match lfo.shape {
        LfoShape::Sine => (TAU * at).sin(),
        LfoShape::Triangle if at < 0.25 => 4.0 * at,
        LfoShape::Triangle if at < 0.75 => 2.0 - 4.0 * at,
        LfoShape::Triangle => 4.0 * at - 4.0,
        LfoShape::SawUp => -1.0 + 2.0 * at,
        LfoShape::SawDown => 1.0 - 2.0 * at,
        LfoShape::Square if at < 0.5 => 1.0,
        LfoShape::Square => -1.0,
        LfoShape::SampleHold => {
            // splitmix64 の 1 歩。上の 32 bit を -1 から 1 に。
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "負にならない周の数"
            )]
            let state =
                u128::from(lfo.seed) * (1 << 32) + cycle as u128 + 11_400_714_819_323_198_485;
            let word = |x: u128| x % (1 << 64);
            let x = word(state);
            let x = word((x ^ (x / (1 << 30))) * 13_787_848_793_156_543_929);
            let x = word((x ^ (x / (1 << 27))) * 10_723_151_780_598_845_931);
            let x = (x ^ (x / (1 << 31))) / (1 << 32);
            #[expect(clippy::cast_precision_loss, reason = "32 bit の数")]
            let share = x as f64 / 4_294_967_295.0;
            share * 2.0 - 1.0
        }
    }
}

/// もとの値の場所 `base` を、LFO がすべて揺らしたあとの場所。
fn expected(project: &Project, aimed: Automated, base: f64, now: Now) -> f64 {
    let lfos = project.tracks[0].lfos.iter();
    let sum: f64 = lfos
        .flat_map(|lfo| {
            let own = lfo.targets.iter().filter(move |own| own.target == aimed);
            own.map(move |own| f64::from(own.depth) * wave(lfo, now))
        })
        .sum();
    (base + sum).clamp(0.0, 1.0)
}

/// `before` から `now` までに、`aimed` を揺らすどれかの形が飛んだか。
fn flew(project: &Project, aimed: Automated, before: Now, now: Now) -> bool {
    project.tracks[0].lfos.iter().any(|lfo| {
        let held = lfo.shape == LfoShape::SampleHold && turn(lfo, before).0 != turn(lfo, now).0;
        lfo.depth(aimed).is_some() && (held || (wave(lfo, before) - wave(lfo, now)).abs() > 0.02)
    })
}

/// エンジンの、いまの値。
fn heard(engine: &Engine, plan: &RenderPlan, aimed: Automated) -> f64 {
    let first = plan.tracks().iter().map(|track| track.id).min();
    let mut tracks = plan.tracks().iter();
    let at = tracks.position(|own| Some(own.id) == first).expect("track");
    let chain = &engine.chains[at];
    match aimed {
        Automated::DeviceParam { device, param } => chain.value(device, param).expect("value"),
        Automated::TrackMix { param } => engine.slots.strips[engine.slots.route[at]].value(param),
        Automated::SendLevel { to } => chain.route.send_level(to).expect("send"),
    }
}

#[derive(Debug, Clone)]
enum Deed {
    Add(LfoShape, LfoRate),
    Shape(usize, LfoShape),
    Rate(usize, LfoRate),
    Phase(usize, f32),
    Seed(usize, u32),
    Depth(usize, usize, f32),
    Clear(usize, usize),
    Remove(usize),
    Knob(usize, f64),
    Seek(f64),
    Tempo(f64),
    Loop(Option<(f64, f64)>),
    Stop,
    Start,
    Undo,
}

const SHAPES: [LfoShape; 6] = [
    LfoShape::Sine,
    LfoShape::Triangle,
    LfoShape::SawUp,
    LfoShape::SawDown,
    LfoShape::Square,
    LfoShape::SampleHold,
];

fn shape() -> impl Strategy<Value = LfoShape> {
    prop::sample::select(SHAPES.to_vec())
}

fn rate() -> impl Strategy<Value = LfoRate> {
    prop_oneof![
        prop::sample::select(vec![0.0625, 0.25, 1.0 / 3.0, 0.7, 1.0, 4.0]).prop_map(LfoRate::Beats),
        (0.5f64..20.0).prop_map(LfoRate::Hz),
    ]
}

fn deed() -> impl Strategy<Value = Deed> {
    let lfo = || 1usize..4;
    let depth = || prop_oneof![3 => -0.3f32..0.3, 1 => -1.0f32..1.0];
    let start = || (0u32..12).prop_map(|own| f64::from(own) / 8.0);
    prop_oneof![
        2 => (shape(), rate()).prop_map(|(a, b)| Deed::Add(a, b)),
        2 => (lfo(), shape()).prop_map(|(a, b)| Deed::Shape(a, b)),
        2 => (lfo(), rate()).prop_map(|(a, b)| Deed::Rate(a, b)),
        1 => (lfo(), 0.0f32..1.0).prop_map(|(a, b)| Deed::Phase(a, b)),
        1 => (lfo(), any::<u32>()).prop_map(|(a, b)| Deed::Seed(a, b)),
        4 => (lfo(), 0..AIMS.len(), depth()).prop_map(|(a, b, c)| Deed::Depth(a, b, c)),
        1 => (lfo(), 0..AIMS.len()).prop_map(|(a, b)| Deed::Clear(a, b)),
        1 => lfo().prop_map(Deed::Remove),
        3 => (0..AIMS.len(), 0.0f64..1.0).prop_map(|(a, b)| Deed::Knob(a, b)),
        2 => start().prop_map(Deed::Seek),
        2 => prop::sample::select(vec![70.0, 133.7, 300.0]).prop_map(Deed::Tempo),
        3 => prop::option::of((start(), 1u32..5))
            .prop_map(|own| Deed::Loop(own.map(|(a, n)| (a, a + f64::from(n) / 8.0)))),
        1 => Just(Deed::Stop),
        2 => Just(Deed::Start),
        1 => Just(Deed::Undo),
    ]
}

/// つまみを、目盛りの上の `place` にする。
fn knob(own: &Aim, place: f64) -> Command {
    let (track, value) = (1.into(), own.value(place));
    match target(own.to) {
        EnvelopeTargetRef::DeviceParam { device, param } => Command::DeviceSetParam {
            track: 1.into(),
            device: device.into(),
            param,
            value: ParamValue::Number(value),
        },
        EnvelopeTargetRef::TrackMix { param } => Command::TrackSetMix {
            track,
            param,
            value,
        },
        EnvelopeTargetRef::SendLevel { to } => Command::SendSet {
            track,
            to,
            level_db: value,
        },
    }
}

fn commands(deed: &Deed) -> Vec<Command> {
    let track = 1.into();
    let song = |beat: &f64| beat.to_string().parse().expect("position");
    vec![match deed {
        Deed::Add(shape, rate) => Command::LfoAdd {
            track,
            shape: *shape,
            rate: *rate,
        },
        Deed::Shape(lfo, shape) => Command::LfoSetShape {
            track,
            lfo: (*lfo).into(),
            shape: *shape,
        },
        Deed::Rate(lfo, rate) => Command::LfoSetRate {
            track,
            lfo: (*lfo).into(),
            rate: *rate,
        },
        Deed::Phase(lfo, phase) => Command::LfoSetPhase {
            track,
            lfo: (*lfo).into(),
            phase: *phase,
        },
        Deed::Seed(lfo, seed) => Command::LfoSetSeed {
            track,
            lfo: (*lfo).into(),
            seed: *seed,
        },
        Deed::Depth(lfo, to, depth) => Command::LfoSetDepth {
            track,
            lfo: (*lfo).into(),
            target: target(AIMS[*to].to),
            depth: *depth,
        },
        Deed::Clear(lfo, to) => Command::LfoClearTarget {
            track,
            lfo: (*lfo).into(),
            target: target(AIMS[*to].to),
        },
        Deed::Remove(lfo) => Command::LfoRemove {
            track,
            lfo: (*lfo).into(),
        },
        Deed::Knob(to, place) => knob(&AIMS[*to], *place),
        Deed::Seek(beat) => Command::TransportSeek {
            position: song(beat),
        },
        Deed::Tempo(bpm) => Command::TempoSet { bpm: *bpm },
        Deed::Loop(None) => Command::LoopSetEnabled { enabled: false },
        Deed::Loop(Some((start, end))) => {
            let range = Command::LoopSet {
                start: song(start),
                end: song(end),
            };
            return vec![range, Command::LoopSetEnabled { enabled: true }];
        }
        Deed::Stop => Command::TransportStop,
        Deed::Start => Command::TransportStart,
        Deed::Undo => Command::Undo,
    }]
}

/// 比べたフレームが、どこまで届いたか。
#[derive(Debug, Default)]
struct Reach {
    /// 比べた (値, フレーム) の数。
    compared: usize,
    seen: BTreeSet<String>,
}

impl Reach {
    /// `aimed` を動かす LFO の、形と時計を書き留める。返すのは、その数。
    fn see(&mut self, lfos: &[Lfo], aimed: Automated) -> usize {
        let pulling = lfos.iter().filter(|lfo| lfo.depth(aimed).is_some());
        pulling
            .map(|lfo| {
                let clock = match lfo.rate {
                    LfoRate::Beats(_) => "beats",
                    LfoRate::Hz(_) => "hz",
                };
                self.seen.insert(format!("{} {clock}", lfo.shape));
            })
            .count()
    }
}

type Start = (Option<(f64, f64)>, Vec<(usize, Deed)>);

/// はじめの 2 つの LFO と量のあと、`deeds` を書いたフレームでする。計画は、`swaps` フレームごとに、中身の同じものと取り替える。
fn compare((line, deeds): &Start, swaps: usize, reach: &mut Reach) -> Result<(), TestCaseError> {
    const FRAMES: usize = 16_000;
    let mut session = stage(*line);
    // 取り消すのは、`deeds` でしたことだけ。舞台のもの (線やデバイス) は、残っているものとして数える。
    let staged = session.undo_depth();
    let mut deeds = deeds.clone();
    deeds.sort_by_key(|(at, _)| *at);
    let mut deeds = deeds.iter().peekable();
    let mut engine = Engine::new(SR);
    let mut now = plan(&session);
    let (mut history, mut last): (Vec<Now>, [Option<f64>; AIMS.len()]) = (Vec::new(), [None; 8]);
    let mut at = Now {
        beat: 0.0,
        played: 0.0,
        clip: Some(0.0),
    };
    let (mut rolling, mut by_hand) = (true, false);
    // 値ごとの、最後に飛んだフレーム。
    let mut flown = [0; AIMS.len()];
    for frame in 0..FRAMES {
        let mut edited = false;
        while let Some((_, deed)) = deeds.next_if(|(at, _)| *at <= frame) {
            session.settle_launches(&engine.launches().report(), false);
            if matches!(deed, Deed::Undo) && session.undo_depth() <= staged {
                continue;
            }
            for command in commands(deed) {
                // 無い LFO は変えられない。
                if session.dispatch(&command).is_err() {
                    continue;
                }
                edited = true;
                match deed {
                    Deed::Seek(beat) => {
                        (at.beat, at.clip) = (*beat, None);
                    }
                    Deed::Stop if rolling => rolling = false,
                    // 止まっているときの停止は、曲の頭へ戻す。
                    Deed::Stop => (at.beat, at.clip) = (0.0, None),
                    Deed::Start if !rolling => {
                        // 止めたクリップの頭は、動かない。数え直さない。
                        (rolling, at.played, at.clip) = (true, 0.0, None);
                    }
                    Deed::Knob(LINED, _) if rolling => by_hand = true,
                    _ => {}
                }
                reach
                    .seen
                    .insert(format!("{deed:?}").split('(').next().expect("name").into());
            }
        }
        if edited || frame % swaps == 0 {
            now = plan(&session);
        }
        engine.render(&now, &mut [0.0; 2]);
        let project = session.project();
        let range = project.transport.loop_range.active();
        let range = range.map(|own| (own.start().to_f64(), own.end().to_f64()));
        if let Some((start, _)) = range.filter(|(_, end)| rolling && (at.beat - end).abs() < 1e-9) {
            // 範囲の終わりちょうどから鳴らすと、始まりに着く。
            at.beat = start;
        }
        history.push(at);
        let bpm = project.tempo_at_start();
        let mut wrapped = false;
        if rolling {
            let step = bpm / 60.0 / f64::from(SR);
            let next = at.beat + step;
            at = Now {
                beat: next,
                played: at.played + 1.0,
                clip: at.clip.map(|own| own + step),
            };
            if let Some((start, end)) = range {
                if at.beat >= end - 1e-9 && next - step < end - 1e-9 {
                    at.beat -= end - start;
                    wrapped = true;
                    reach.seen.insert("wrap".into());
                }
            }
        }
        for (to, own) in AIMS.iter().enumerate() {
            let aimed = project
                .envelope_target(1.into(), target(own.to))
                .expect("id");
            let stored = project.tracks[0].stored(aimed).and_then(ParamValue::number);
            let stored = own.place(stored.expect("number").into());
            let lined = to == LINED && line.is_some() && !by_hand;
            // 折り返したフレームは `history` の次に入るので、読むのは 1 フレームあと。
            let read = |back: usize| history[frame.saturating_sub(own.late + back)];
            let base = |now: Now| match line.filter(|_| lined) {
                None => Some(stored),
                Some((from, to)) => now.clip.map(|own| from + (to - from) * own.fract()),
            };
            let (is, was) = (read(0), read(1));
            let leaps = |a: Now, b: Now| (a.beat - b.beat).abs() > 2.0 * bpm / 60.0 / f64::from(SR);
            // 折り返す拍がフレームの途中に来ると、エンジンはそのフレームから、ここの数え方は次のフレームから、次の周になる。
            // 遅れて読む値では、次のフレームが、もう `history` にある。
            let soon = history.get((frame + 1).saturating_sub(own.late));
            let moves = leaps(is, was) || soon.is_some_and(|soon| leaps(*soon, is));
            // 線が折り返す拍を受け持つフレームは、もう次の周の値になる。
            let ahead = is
                .clip
                .map(|own| own.fract() + 2.0 * bpm / 60.0 / f64::from(SR));
            let relined = lined && ahead.is_none_or(|ahead| ahead >= 1.0);
            if edited
                || wrapped && own.late == 0
                || moves
                || relined
                || flew(project, aimed, was, is)
            {
                // 形が傾斜の半分までの速さで動いていても、追いつくまで。
                let settle = if edited { SETTLED } else { own.ramp * 2 + 2 };
                flown[to] = flown[to].max(frame + settle);
            }
            if !rolling {
                flown[to] = frame + SETTLED;
            }
            let heard = own.place(heard(&engine, &now, aimed));
            let before = last[to].replace(heard);
            let modulated = project.tracks[0]
                .lfos
                .iter()
                .any(|lfo| lfo.depth(aimed).is_some());
            let Some(base) = base(is) else { continue };
            let there = expected(project, aimed, base, is);
            let most = 1.0 / own.ramp as f64;
            if modulated && frame > SETTLED && flown[to] < frame + SETTLED - 1 {
                let step = before.map_or(0.0, |before| (heard - before).abs());
                prop_assert!(step <= most * 1.001 + 1e-6, "{frame} {}: {step}", own.to);
            }
            // 傾斜より急な形は、追いつけない。急でなくても、傾斜に近い速さで逃げる形には、飛んだあと、なかなか追いつかない。
            let steep = (there - expected(project, aimed, base, was)).abs() > most / 2.0;
            if steep {
                flown[to] = flown[to].max(frame + own.ramp * 2 + 2);
            }
            if frame < flown[to] || frame < SETTLED {
                continue;
            }
            prop_assert!(
                (heard - there).abs() < 1e-4,
                "frame {frame} {}: {heard} is not {there} at {is:?} (base {base})",
                own.to
            );
            reach.compared += 1;
            if !modulated {
                continue;
            }
            let pulls = reach.see(&project.tracks[0].lfos, aimed);
            let notes = [
                (pulls > 1, "two on one value"),
                (there <= 0.0, "the lower end"),
                (there >= 1.0, "the upper end"),
                (lined, "over a line"),
                (to == LINED && line.is_some() && by_hand, "over a hand"),
                (own.log, "a frequency"),
            ];
            let notes = notes.into_iter().filter(|(is, _)| *is);
            reach.seen.extend(notes.map(|(_, own)| own.into()));
        }
    }
    Ok(())
}

fn start() -> impl Strategy<Value = Start> {
    let depth = || prop_oneof![2 => -0.3f32..0.3, 1 => -1.0f32..1.0];
    let first = prop::collection::vec((shape(), rate()), 1..4);
    let depths = prop::collection::vec((1usize..4, 0..AIMS.len(), depth()), 2..8);
    let line = prop::option::of((0.0..1.0f64, 0.0..1.0f64));
    let rest = prop::collection::vec((1usize..14_000, deed()), 0..8);
    (line, first, depths, rest).prop_map(|(line, first, depths, rest)| {
        let first = first.into_iter().map(|(a, b)| (0, Deed::Add(a, b)));
        let depths = depths
            .into_iter()
            .map(|(a, b, c)| (0, Deed::Depth(a, b, c)));
        (line, first.chain(depths).chain(rest).collect())
    })
}

proptest! {
    #![proptest_config(ProptestConfig { max_shrink_iters: 300, ..aoto_cases::usual(16) })]

    /// 形・速さ・量・種・頭出し・ループ・テンポ・止めて始める・つまみ・線・計画の取り替えのどれをどの順にしても、決まりどおりの値。
    #[test]
    fn every_value_is_what_the_written_rules_say(start in start(), swaps in 1usize..3_000) {
        compare(&start, swaps, &mut Reach::default())?;
    }
}

/// 上の試しが、書いた場合のどれにも、本当に届くこと。
#[test]
fn the_generator_reaches_every_case_it_names() {
    let mut runner = TestRunner::deterministic();
    let mut reach = Reach::default();
    let drawn = (0..30).map(|_| start().new_tree(&mut runner).expect("tree").current());
    // くじでは当たりにくいもの: 線の上から、手が取る。動かすのをやめる。
    let hand = vec![
        (0, Deed::Add(LfoShape::Sine, LfoRate::Beats(1.0))),
        (0, Deed::Depth(1, LINED, 0.2)),
        (4_000, Deed::Knob(LINED, 0.5)),
        (9_000, Deed::Clear(1, LINED)),
    ];
    for own in std::iter::once((Some((0.2, 0.8)), hand)).chain(drawn) {
        compare(&own, 977, &mut reach).unwrap_or_else(|error| panic!("{own:?}: {error}"));
    }
    let names = [
        "Add",
        "Shape",
        "Rate",
        "Phase",
        "Seed",
        "Depth",
        "Clear",
        "Remove",
        "Knob",
        "Seek",
        "Tempo",
        "Loop",
        "Stop",
        "Start",
        "Undo",
        "wrap",
        "two on one value",
        "the lower end",
        "the upper end",
        "over a line",
        "over a hand",
        "a frequency",
    ];
    let shapes = SHAPES.iter();
    let shapes = shapes.flat_map(|own| ["beats", "hz"].map(|clock| format!("{own} {clock}")));
    let wanted = names.into_iter().map(String::from).chain(shapes);
    let missing: Vec<_> = wanted.filter(|own| !reach.seen.contains(own)).collect();
    assert!(missing.is_empty(), "{missing:?} of {:?}", reach.seen);
    assert!(reach.compared > 1_000_000, "{}", reach.compared);
}

#[test]
fn the_sine_is_a_sine() {
    for at in 0..100_000 {
        let phase = f64::from(at) / 100_000.0;
        assert!((sine(phase) - (TAU * phase).sin()).abs() < 1e-9, "{phase}");
    }
}

/// 秒の速さは、再生ごとに頭から数える。止めてすぐ始めて、間に 1 フレームも鳴らさなくても。
#[test]
fn a_stop_and_a_start_between_two_blocks_begin_the_seconds_again() {
    let mut clock = SongClock::new(0);
    let rate = SampleRate::new(48_000).expect("rate");
    let timeline = Timeline::new(rate, Bpm::new(120.0).expect("tempo"));
    let mut heard = |start: u64, stops: u64| {
        clock.record(
            Some(&timeline),
            (Beats::ZERO, stops),
            SampleFrame::new(start),
            64,
        );
        [0, 63].map(|at| clock.at(at, 0).map(|now| now.played))
    };
    assert_eq!(heard(0, 3), [Some(0), Some(63)]);
    assert_eq!(heard(64, 3), [Some(64), Some(127)]);
    assert_eq!(heard(128, 4), [Some(0), Some(63)]);
    assert_eq!(heard(192, 4), [Some(64), Some(127)]);
    // 別の文書になったら、止めた数が前の文書と同じでも、数え直す。前の履歴も読まない。
    clock.forget();
    assert_eq!(clock.at(0, 0), None);
    clock.record(Some(&timeline), (Beats::ZERO, 4), SampleFrame::new(0), 64);
    assert_eq!(clock.at(0, 0).map(|now| now.played), Some(0));
}

/// 曲を止めているあいだに量を変えても、止まったところの新しい値になる (曲の時計は動かない)。
#[test]
fn a_depth_changed_while_the_song_stands_still_takes_effect() {
    let mut session = stage(None);
    // 止めたあとも、残響が鳴りつづける。
    let reverb = Command::DeviceInsert {
        track: 1.into(),
        position: 9,
        kind: DeviceKind::Reverb,
        chain: None,
    };
    run(&mut session, &[reverb]);
    let mut engine = Engine::new(SR);
    let own = &AIMS[LINED];
    let mut depth = |engine: &mut Engine, deeds: &[Deed]| {
        for deed in deeds {
            run(&mut session, &commands(deed));
        }
        let now = plan(&session);
        engine.render(&now, &mut [0.0; 2 * SETTLED]);
        let aimed = session.project().envelope_target(1.into(), target(own.to));
        let aimed = aimed.expect("id");
        own.place(heard(engine, &now, aimed))
    };
    // 0 dB を中心にした四角の、前の半分 (いつも上の端)。
    let base = depth(&mut engine, &[]);
    let square = Deed::Add(LfoShape::Square, LfoRate::Beats(16.0));
    let first = depth(&mut engine, &[square, Deed::Depth(1, LINED, -0.1)]);
    assert!((first - (base - 0.1)).abs() < 1e-4, "{first} from {base}");
    let still = depth(&mut engine, &[Deed::Stop]);
    assert!((still - first).abs() < 1e-4, "{still}");
    let deeper = depth(&mut engine, &[Deed::Depth(1, LINED, -0.3)]);
    assert!((deeper - (base - 0.3)).abs() < 1e-4, "{deeper} from {base}");
}

/// LFO が動かせる、チェーンの値のすべて: デバイスの種類と、値の範囲。値を足せば、ここに勝手に入る。音源の値は、チェーンの外で動く
/// (`voices/moving.rs` のテスト)。
fn swayable() -> Vec<(Option<DeviceKind>, Aim)> {
    let of = |scaling, smoothing: Smoothing| {
        let log = scaling == Scaling::Logarithmic;
        // すぐに切り替わるつまみも、動かし続けるときは、つなぐ。
        let ms = if let Smoothing::Ramp { ms } = smoothing {
            ms
        } else {
            5
        };
        (log, usize::from(ms) * 48)
    };
    let mut all = Vec::new();
    for kind in DeviceKind::ALL
        .into_iter()
        .filter(|own| *own != DeviceKind::Instrument)
    {
        for param in kind.params() {
            let own = param.descriptor();
            let Range::Number { min, max, .. } = own.range else {
                continue;
            };
            if own.automation == Automation::Linear {
                let to = format!("device_param/2/{param}").leak();
                let (log, ramp) = of(own.scaling, own.smoothing);
                let range = (min.into(), max.into());
                all.push((
                    Some(kind),
                    Aim {
                        log,
                        ramp,
                        ..aim(to, range, 0)
                    },
                ));
            }
        }
    }
    all.extend(
        AIMS.into_iter()
            .filter(|own| !own.to.starts_with("device"))
            .map(|own| (None, own)),
    );
    all
}

/// 値の飛ぶところ (四角、LFO の付け外し、量の変更、エンベロープの段) では、LFO の動かせるどの値も、端から端までを、その値のつなぎの
/// 時間より速くは動かない。
#[test]
fn every_value_an_lfo_may_move_takes_its_time_over_a_jump() {
    let all = swayable();
    assert!(all.len() > 40, "{}", all.len());
    // 同じデバイスの値を、LFO の動かせる数ずつ、まとめて動かす。
    for same in all.chunk_by(|(a, _), (b, _)| a == b) {
        for group in same.chunks(aoto_core::MAX_LFO_TARGETS) {
            takes_its_time(group);
        }
    }
}

fn takes_its_time(group: &[(Option<DeviceKind>, Aim)]) {
    // いちばん遅い値 (50 ms) が、段の列のあと、落ち着くまで。
    const STAGE: usize = 6_000;
    let (track, lfo, scene) = (1.into(), 1.into(), 1.into());
    let each = |make: &dyn Fn(&Aim) -> Command| {
        let own = group.iter().map(|(_, own)| make(own));
        own.collect::<Vec<_>>()
    };
    let add = |rate| Command::LfoAdd {
        track,
        shape: LfoShape::Square,
        rate: LfoRate::Beats(rate),
    };
    let depth = |depth| {
        each(&|own| Command::LfoSetDepth {
            track,
            lfo,
            target: target(own.to),
            depth,
        })
    };
    let line = |own: &Aim| {
        let point = |(beat, place)| {
            let point = format!("{beat}:{}:hold", own.value(place));
            point.parse().expect("point")
        };
        Command::EnvelopeSet {
            track,
            scene: 1.into(),
            target: target(own.to).into(),
            points: [(0.0, 0.2), (0.04, 0.9), (0.08, 0.2)].map(point).into(),
        }
    };
    let clear = |own: &Aim| Command::EnvelopeClear {
        track,
        scene: 1.into(),
        target: target(own.to).into(),
    };
    let remove = || Command::LfoRemove { track, lfo };
    let mut session = stage(None);
    let insert = group[0].0.map(|kind| Command::DeviceInsert {
        track: 1.into(),
        position: 2,
        kind,
        chain: None,
    });
    run(&mut session, insert.as_slice());
    run(&mut session, &each(&|own| knob(own, 0.5)));
    let mut engine = Engine::new(SR);
    let mut last: Vec<Option<f64>> = vec![None; group.len()];
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene,
    };
    // 名前と、すること。4 拍の四角は、このあいだ、上に張り付いたまま。
    for (name, steps) in [
        ("nothing", vec![]),
        ("add", [vec![add(4.0)], depth(-0.3)].concat()),
        ("depth", depth(0.4)),
        ("remove", vec![remove()]),
        ("square", [vec![add(0.0625)], depth(1.0)].concat()),
        ("line", [vec![remove()], each(&line), vec![launch]].concat()),
        ("no line", each(&clear)),
    ] {
        run(&mut session, &steps);
        let now = plan(&session);
        let ids = group.iter().map(|(_, own)| {
            let id = session.project().envelope_target(1.into(), target(own.to));
            id.expect("id")
        });
        let ids: Vec<_> = ids.collect();
        let mut seen = vec![(0.0_f64, f64::MAX, f64::MIN); group.len()];
        for _ in 0..STAGE {
            engine.render(&now, &mut [0.0; 2]);
            for (at, (_, own)) in group.iter().enumerate() {
                let value = heard(&engine, &now, ids[at]);
                let (steepest, low, high) = &mut seen[at];
                let place = own.place(value);
                (*low, *high) = (low.min(place), high.max(place));
                if let Some(last) = last[at].replace(value) {
                    // 離した値は、つまみと同じく、単位の上をまっすぐ戻る。
                    let step = (place - own.place(last)).abs();
                    let straight = (value - last).abs() / (own.max - own.min);
                    *steepest = steepest.max(step.min(straight));
                }
            }
        }
        for ((_, own), (steepest, low, high)) in group.iter().zip(seen) {
            let most = 1.0 / f64::from(u32::try_from(own.ramp).expect("small"));
            let to = own.to;
            assert!(
                steepest <= most * 1.000_1,
                "{to} {name}: {steepest} > {most}"
            );
            assert_eq!(
                high - low > 0.15,
                name != "nothing",
                "{to} {name}: {low}..{high}"
            );
        }
    }
}

/// 分数 `up / 2^down` としての、有限の `x` (0 より大きい)。丸めない。
fn exactly(x: f64) -> (u128, u32) {
    let bits = x.to_bits();
    let exponent = u32::try_from(bits >> 52).expect("positive");
    let digits = u128::from(bits & ((1 << 52) - 1)) + (1 << 52);
    let down = 1_075 - exponent;
    let spare = digits.trailing_zeros().min(down);
    (digits >> spare, down - spare)
}

/// `top / bottom` 周に `offset` 周を足したところと、`place` が、どれだけ違うか (周)。
fn apart(place: super::Place, (top, bottom): (u128, u128), offset: f64) -> f64 {
    let cycle = i128::try_from(top / bottom).expect("small") - i128::from(place.cycle);
    let (cycle, rest) = (
        i32::try_from(cycle).expect("near"),
        u128_to_f64(top % bottom) / u128_to_f64(bottom),
    );
    (f64::from(cycle) + rest + offset - place.phase).abs()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "比べるのは、割った結果の上の桁だけ"
)]
fn u128_to_f64(x: u128) -> f64 {
    x as f64
}

/// 位相は、しまってある周期と速さから、そのつど決まる: 何時間鳴らしても、何万拍進んでも、ずれが溜まらない。整数だけで求めた周と比べる。
#[test]
fn a_phase_does_not_drift_over_hours() {
    let wave = |rate, phase| {
        let (track, shape) = (1.into(), LfoShape::SawUp);
        let mut session = stage(None);
        run(&mut session, &[Command::LfoAdd { track, shape, rate }]);
        let lfo = Lfo {
            phase,
            ..session.project().tracks[0].lfos[0].clone()
        };
        super::Wave::new(&lfo, SampleRate::new(SR).expect("rate"))
    };
    let mut worst = 0.0_f64;
    for phase in [0.0_f32, 0.375] {
        // 10 時間分の拍 (300 BPM) と、フレーム。
        for beats in [
            0.062_500_05,
            0.062_5,
            0.1,
            1.0 / 3.0,
            0.7,
            1.0,
            5.3,
            255.999_9,
        ] {
            let wave = wave(LfoRate::Beats(beats), phase);
            let (up, down) = exactly(beats);
            for beat in [0, 1, 40_000, 40_001, 179_999] {
                for tick in [0, 1, 4_801, aoto_core::TICKS_PER_BEAT / 2 + 7] {
                    let beat = beat * aoto_core::TICKS_PER_BEAT + tick;
                    let now = super::Instant {
                        beat,
                        played: 0,
                        step: 0,
                    };
                    let bottom = up * u128::from(aoto_core::TICKS_PER_BEAT);
                    let turns = (u128::from(beat) << down, bottom);
                    worst = worst.max(apart(wave.place(now), turns, phase.into()));
                }
            }
        }
        for hz in [0.01, 0.1, 1.0 / 3.0, 0.7, 2.0, 13.7, 19.999_9] {
            let wave = wave(LfoRate::Hz(hz), phase);
            let (up, down) = exactly(hz);
            for played in [0, 1, 47_999, 16_777_217, 700_000_001, 1_728_000_001] {
                let now = super::Instant {
                    beat: 0,
                    played,
                    step: 0,
                };
                let turns = (u128::from(played) * up, u128::from(SR) << down);
                worst = worst.max(apart(wave.place(now), turns, phase.into()));
            }
        }
    }
    // 20 Hz で 10 時間は 72 万周。1 周の 100 億分の 1 なら、値にも、飛ぶフレームにも出ない。
    assert!(worst < 1e-9, "{worst}");
}

/// 位相の 1 は、0 と同じところ: 形も、サンプルホールドの値も。
#[test]
fn a_phase_of_one_is_a_phase_of_nought() {
    for shape in SHAPES {
        for rate in [LfoRate::Beats(0.25), LfoRate::Hz(7.0)] {
            let heard = [0.0, 1.0].map(|phase| {
                let mut session = stage(None);
                let (track, lfo) = (1.into(), 1.into());
                let steps = [
                    Command::LfoAdd { track, shape, rate },
                    Command::LfoSetPhase { track, lfo, phase },
                    Command::LfoSetDepth {
                        track,
                        lfo,
                        target: target("track_mix/volume_db"),
                        depth: 0.2,
                    },
                ];
                run(&mut session, &steps);
                let mut out = vec![0.0; 2 * 14_000];
                Engine::new(SR).render(&plan(&session), &mut out);
                out.into_iter().map(f32::to_bits).collect::<Vec<_>>()
            });
            assert!(heard[0] == heard[1], "{shape} {rate}");
        }
    }
}

/// 折り返しがフレームの途中に来る並び (CI で見つかったもの)。
#[test]
fn a_wrap_in_the_middle_of_a_frame_is_allowed_for_late_targets() {
    let deeds = vec![
        (0, Deed::Add(LfoShape::Sine, LfoRate::Beats(0.0625))),
        (0, Deed::Depth(1, 1, -0.287_654_58)),
        (0, Deed::Depth(1, 0, 0.0)),
        (6, Deed::Tempo(300.0)),
        (1, Deed::Loop(Some((0.0, 0.25)))),
        (1, Deed::Rate(1, LfoRate::Beats(0.25))),
    ];
    compare(&(None, deeds), 1, &mut Reach::default()).expect("as written");
}

/// 止まっているときの停止は、曲の頭へ戻す (CI で見つかったもの)。
#[test]
fn a_second_stop_goes_back_to_the_start_of_the_song() {
    let deeds = vec![
        (0, Deed::Add(LfoShape::Sine, LfoRate::Beats(0.0625))),
        (0, Deed::Depth(1, 0, -0.298_472_9)),
        (0, Deed::Depth(1, 0, -0.083_118_36)),
        (1, Deed::Stop),
        (1, Deed::Stop),
        (1, Deed::Start),
    ];
    compare(&(None, deeds), 1, &mut Reach::default()).expect("as written");
}

/// 取り消しは、舞台の線までは戻さない (1 万件の試しで見つかったもの)。
#[test]
fn an_undo_does_not_take_back_the_stage() {
    let deeds = vec![
        (0, Deed::Add(LfoShape::Sine, LfoRate::Beats(0.0625))),
        (1, Deed::Undo),
        (1, Deed::Undo),
    ];
    compare(&(Some((0.0, 0.0)), deeds), 1, &mut Reach::default()).expect("as written");
}

/// ループの終わりちょうどへの頭出しは、始まりに着く (1 万件の試しで見つかったもの)。
#[test]
fn a_seek_onto_the_end_of_the_loop_arrives_at_its_start() {
    let deeds = vec![
        (0, Deed::Add(LfoShape::Sine, LfoRate::Beats(1.0 / 3.0))),
        (0, Deed::Depth(1, 0, 0.211_757_67)),
        (1, Deed::Loop(Some((0.125, 0.625)))),
        (1, Deed::Seek(0.625)),
    ];
    compare(&(None, deeds), 1, &mut Reach::default()).expect("as written");
}
