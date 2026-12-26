//! フレーム n での値を、線の索引も時計の履歴も使わない、遅くて単純な実装 ([`Model`]) と比べる。

use std::collections::BTreeMap;

use aoto_core::{
    Automated, Command, DeviceKind, Envelope, EnvelopePoint, EnvelopeTargetRef, Generation,
    LaunchQuantize, PointShape, Project, Session, SongPosition, TICKS_PER_BEAT,
};
use proptest::prelude::*;

use super::Scale;
use crate::chain::Acts;
use crate::plan::RenderPlan;
use crate::Engine;

const SR: u32 = 48_000;
/// 続けて鳴っているあいだに、1 フレームで進む tick の上限 (この試しでいちばん速い 300 BPM の 2 フレームぶん)。
const FASTEST: u64 = 2 * TICKS_PER_BEAT * 5 / SR as u64 + 2;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn target(text: &str) -> EnvelopeTargetRef {
    text.parse().expect("target")
}

fn points(text: &str) -> Vec<EnvelopePoint> {
    let words = text.split_whitespace();
    words.map(|own| own.parse().expect("point")).collect()
}

fn set(scene: usize, to: &str, at: &str) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: scene.into(),
        target: target(to),
        points: points(at),
    }
}

/// トラック 1 に、長さの違う 3 つのクリップと、遅れのあるデバイスのあるチェーン。リターンが 1 つ。
fn stage() -> Session {
    let mut s = Session::default();
    let mut steps = vec![
        Command::TrackAdd { name: "a".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::SendSet {
            track: 1.into(),
            to: 2.into(),
            level_db: -6.0,
        },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        Command::DeviceInsert {
            track: 1.into(),
            position: 6,
            kind: DeviceKind::Saturator,
        },
        Command::DeviceInsert {
            track: 1.into(),
            position: 7,
            kind: DeviceKind::Eq,
        },
        Command::DeviceInsert {
            track: 1.into(),
            position: 8,
            kind: DeviceKind::Limiter,
        },
    ];
    for (scene, beats) in [(1usize, 1.0), (2, 0.25), (3, 0.37)] {
        let track = 1.into();
        steps.extend([
            Command::SceneAdd { name: "s".into() },
            Command::ClipSet {
                track,
                scene: scene.into(),
                name: "c".into(),
            },
            Command::ClipSetLength {
                track,
                scene: scene.into(),
                beats,
            },
            Command::NoteAdd {
                track,
                scene: scene.into(),
                pitch: 50,
                start: 0.0,
                length: 0.2,
                velocity: 100,
            },
        ]);
    }
    run(&mut s, &steps);
    s
}

/// 動かす先と、値の範囲。線を引けないもの (整数) は `false`。
const TARGETS: [(&str, f64, f64, bool); 9] = [
    ("device_param/4/cutoff_hz", 20.0, 20_000.0, true),
    ("device_param/3/crush_bits", 1.0, 16.0, false),
    ("device_param/5/gain_db", -60.0, 24.0, true),
    ("device_param/6/sat_drive_db", 0.0, 36.0, true),
    ("device_param/7/eq_bell2_db", -18.0, 18.0, true),
    ("device_param/8/lim_ceiling_db", -24.0, 0.0, true),
    ("track_mix/volume_db", -60.0, 6.0, true),
    ("track_mix/pan", -1.0, 1.0, true),
    ("send_level/2", -60.0, 6.0, true),
];

/// クリップの中の位置 (tick) と、続けて鳴っているかを見るためのもの。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    clip: aoto_core::ClipId,
    origin: i64,
    length: u64,
    elapsed: u64,
}

/// 値 1 つの、単純な実装。
struct Model {
    target: Automated,
    scale: Scale,
    late: usize,
    current: f64,
    left: u32,
    aim: f64,
    /// 前のフレームに読んだところと値。
    before: Option<(Place, f64)>,
}

fn envelope(project: &Project, clip: aoto_core::ClipId, target: Automated) -> Option<&Envelope> {
    let mut clips = project.tracks[0].clips.iter().flatten();
    let clip = clips.find(|own| own.id == clip)?;
    clip.envelopes.iter().find(|own| own.target == target)
}

fn tick(point: &EnvelopePoint) -> f64 {
    (point.beat * TICKS_PER_BEAT as f64).round()
}

/// 線の定義そのもの: `at` tick での値と、`(from, at]` に飛ぶところがあるか (急すぎる線は、頭での飛び)。
fn line(envelope: &Envelope, scale: &Scale, frame: f64, at: f64) -> f64 {
    let number = |point: &EnvelopePoint| f64::from(point.value.number().expect("number"));
    let points = &envelope.points;
    let Some(last) = points.iter().rposition(|point| tick(point) <= at) else {
        return number(&points[0]);
    };
    let own = &points[last];
    let Some(next) = points
        .get(last + 1)
        .filter(|_| own.shape == PointShape::Linear)
    else {
        return number(own);
    };
    let (a, b) = (number(own), number(next));
    let ticks = tick(next) - tick(own);
    let share = if scale.log {
        ((b / a).ln() / (scale.max / scale.min).ln()).abs()
    } else {
        ((b - a) / (scale.max - scale.min)).abs()
    };
    if share * f64::from(scale.ramp) > ticks / frame {
        return b;
    }
    let part = (at - tick(own)) / ticks;
    if scale.log {
        a * (b / a).powf(part)
    } else {
        a + (b - a) * part
    }
}

/// `(from, to]` のどこかの点で、値が飛ぶか。
fn breaks(envelope: &Envelope, scale: &Scale, frame: f64, from: f64, to: f64) -> bool {
    let mut points = envelope.points.iter().map(tick);
    points.any(|at| {
        let (left, right) = (
            line(envelope, scale, frame, at - 1.0),
            line(envelope, scale, frame, at),
        );
        let slack = (scale.max - scale.min) * 1e-4;
        from < at && at <= to && (left - right).abs() > slack
    })
}

impl Model {
    fn new(target: Automated, late: usize, stored: f64) -> Self {
        let rate = aoto_core::SampleRate::new(SR).expect("rate");
        Self {
            target,
            scale: Scale::of(target, rate).expect("number"),
            late,
            current: stored,
            left: 0,
            aim: stored,
            before: None,
        }
    }

    /// 1 フレーム。`history` は、いままでの時計 (最後が、いまのフレーム)。
    fn step(
        &mut self,
        (project, earlier): (&Project, &Project),
        history: &[Option<Place>],
        frame: f64,
        stored: f64,
    ) {
        let fresh = history.len() == 1;
        let at = history.len() - 1 - self.late.min(history.len() - 1);
        let place = history[at];
        let own = |project: &Project, place: Place| {
            let envelope = envelope(project, place.clip, self.target)?;
            let at = (place.elapsed % place.length) as f64;
            Some(line(envelope, &self.scale, frame, at))
        };
        let read = place.and_then(|place| Some((place, own(project, place)?)));
        let Some((place, value)) = read else {
            if self.before.take().is_some() || self.aim != stored {
                self.left = self.scale.ramp;
            }
            self.aim = stored;
            self.go(stored);
            return;
        };
        let jumps = self.before.is_none_or(|(old, before)| {
            let slack = (self.scale.max - self.scale.min) * 1e-6;
            let runs_on = old.clip == place.clip
                && old.length == place.length
                && place.elapsed >= old.elapsed
                && place.elapsed - old.elapsed <= FASTEST;
            // 計画が替わって、前のフレームの値が違うものになった。
            let edited = own(project, old).is_none_or(|now| (now - before).abs() > slack);
            let edited = edited && !std::ptr::eq(project, earlier);
            if !runs_on || edited {
                return true;
            }
            let envelope = envelope(project, place.clip, self.target).expect("envelope");
            let length = place.length;
            let (from, to) = (old.elapsed % length, place.elapsed % length);
            if old.elapsed / length == place.elapsed / length {
                return breaks(envelope, &self.scale, frame, from as f64, to as f64);
            }
            let last = length as f64 - 1.0;
            let ends =
                line(envelope, &self.scale, frame, last) - line(envelope, &self.scale, frame, 0.0);
            breaks(envelope, &self.scale, frame, from as f64, last)
                || breaks(envelope, &self.scale, frame, 0.0, to as f64)
                || ends.abs() > (self.scale.max - self.scale.min) * 1e-4
        });
        if jumps {
            self.left = self.scale.ramp;
        }
        if fresh {
            self.left = 0;
        }
        self.before = Some((place, value));
        self.aim = value;
        self.go(value);
    }

    fn go(&mut self, to: f64) {
        if self.left <= 1 {
            (self.current, self.left) = (to, 0);
        } else {
            self.current += (to - self.current) / f64::from(self.left);
            self.left -= 1;
        }
    }
}

/// エンジンの、いまの値。
fn heard(engine: &Engine, target: Automated) -> f64 {
    let chain = &engine.chains[0];
    match target {
        Automated::DeviceParam { device, param } => chain.value(device, param).expect("value"),
        Automated::TrackMix { param } => engine.slots.strips[engine.slots.route[0]].value(param),
        Automated::SendLevel { to } => chain.route.send_level(to).expect("send"),
    }
}

fn stored(project: &Project, target: Automated) -> f64 {
    let value = project.tracks[0].stored(target).expect("target");
    f64::from(value.number().expect("number"))
}

/// 決まった先の、値を使うところまでの遅れ。
fn late(plan: &RenderPlan, target: Automated) -> usize {
    let track = &plan.tracks()[0];
    let rate = plan.sample_rate();
    let late = match target {
        Automated::DeviceParam { device, param } => {
            let before = track.effects.iter().take_while(|own| own.id != device);
            let own = track.effects.iter().find(|own| own.id == device);
            let own = own.expect("device");
            before.map(|own| own.delay).sum::<u32>()
                + Acts::of(param).late(own.settings.kind(), own.delay, rate)
        }
        Automated::TrackMix { .. } => track.edges.last().expect("out").late,
        Automated::SendLevel { to } => {
            let mut edges = track.edges.iter();
            let edge = edges.find(|edge| {
                edge.target == Some(to) && matches!(edge.port, crate::route::Port::Send)
            });
            edge.expect("send").late
        }
    };
    late as usize
}

#[derive(Debug, Clone)]
enum Deed {
    Launch(usize),
    Seek(f64),
    Stop,
    Tempo(f64),
    Loop(Option<(f64, f64)>),
    Envelope(usize, usize, Vec<(u32, f64, bool)>),
    Clear(usize, usize),
    Knob(usize, f64),
}

fn lane() -> impl Strategy<Value = Vec<(u32, f64, bool)>> {
    prop::collection::vec((0u32..480, 0.0..1.0f64, any::<bool>()), 1..9)
}

fn deed() -> impl Strategy<Value = Deed> {
    prop_oneof![
        4 => (1usize..4).prop_map(Deed::Launch),
        2 => (0u32..64).prop_map(|at| Deed::Seek(f64::from(at) / 16.0)),
        1 => Just(Deed::Stop),
        2 => prop_oneof![Just(70.0), Just(133.7), Just(300.0)].prop_map(Deed::Tempo),
        2 => prop::option::of((0u32..8, 4u32..9))
            .prop_map(|own| Deed::Loop(own.map(|(a, n)| (f64::from(a) / 8.0, f64::from(a + n) / 8.0)))),
        3 => (1usize..4, 0..TARGETS.len(), lane()).prop_map(|(a, b, c)| Deed::Envelope(a, b, c)),
        1 => (1usize..4, 0..TARGETS.len()).prop_map(|(a, b)| Deed::Clear(a, b)),
        2 => (0..TARGETS.len(), 0.0..1.0f64).prop_map(|(a, b)| Deed::Knob(a, b)),
    ]
}

fn at(beat: f64) -> SongPosition {
    beat.to_string().parse().expect("position")
}

fn commands(deed: &Deed) -> Vec<Command> {
    let value = |target: usize, share: f64| {
        let (_, min, max, line) = TARGETS[target];
        let value = min + (max - min) * share;
        #[expect(clippy::cast_possible_truncation, reason = "テストの値")]
        let value = if line { value } else { value.round() } as f32;
        value
    };
    match deed {
        Deed::Launch(scene) => vec![Command::ClipLaunch {
            track: 1.into(),
            scene: (*scene).into(),
        }],
        Deed::Seek(beat) => vec![Command::TransportSeek {
            position: at(*beat),
        }],
        Deed::Stop => vec![Command::TrackStop { track: 1.into() }],
        Deed::Tempo(bpm) => vec![Command::TempoSet { bpm: *bpm }],
        Deed::Loop(None) => vec![Command::LoopSetEnabled { enabled: false }],
        Deed::Loop(Some((start, end))) => vec![
            Command::LoopSet {
                start: at(*start),
                end: at(*end),
            },
            Command::LoopSetEnabled { enabled: true },
        ],
        Deed::Envelope(scene, to, lane) => {
            let own: BTreeMap<u32, _> = lane
                .iter()
                .map(|(at, v, hold)| (*at, (*v, *hold)))
                .collect();
            let words = own.iter().map(|(at, (v, hold))| {
                let hold = *hold || !TARGETS[*to].3;
                let shape = if hold { ":hold" } else { "" };
                format!("{}:{}{shape}", f64::from(*at) / 400.0, value(*to, *v))
            });
            let words: Vec<_> = words.collect();
            vec![set(*scene, TARGETS[*to].0, &words.join(" "))]
        }
        Deed::Clear(scene, to) => vec![Command::EnvelopeClear {
            track: 1.into(),
            scene: (*scene).into(),
            target: target(TARGETS[*to].0),
        }],
        Deed::Knob(to, share) => vec![match target(TARGETS[*to].0) {
            EnvelopeTargetRef::DeviceParam { device, param } => Command::DeviceSetParam {
                track: 1.into(),
                device,
                param,
                value: aoto_core::ParamValue::Number(value(*to, *share)),
            },
            EnvelopeTargetRef::TrackMix { param } => Command::TrackSetMix {
                track: 1.into(),
                param,
                value: value(*to, *share),
            },
            EnvelopeTargetRef::SendLevel { to: other } => Command::SendSet {
                track: 1.into(),
                to: other,
                level_db: value(*to, *share),
            },
        }],
    }
}

fn plan(session: &Session) -> RenderPlan {
    let (project, runtime) = (session.project(), session.runtime());
    RenderPlan::new(Generation::FIRST, project, runtime, SR)
}

/// いまのフレームで鳴っているクリップの位置。
fn place(engine: &Engine, plan: &RenderPlan, frame: u64) -> Option<Place> {
    let timeline = engine.transport.timeline()?;
    let song = timeline.beats_at(aoto_core::SampleFrame::new(frame));
    let lane = engine.slots.lanes.get(engine.slots.route[0])?;
    let (clip, origin) = lane.sounding(&plan.tracks()[0])?;
    Some(Place {
        clip: clip.id(),
        origin: origin.ticks(),
        length: clip.loop_length().ticks(),
        elapsed: u64::try_from(song.ticks().cast_signed() - origin.ticks()).unwrap_or(0),
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, max_shrink_iters: 400, ..ProptestConfig::default() })]

    /// 起動・停止・頭出し・テンポ・ループ・線とつまみの編集のどれをどの順にしても、どのフレームの、どの値も、単純な実装と同じ。
    #[test]
    fn every_value_is_what_a_frame_at_a_time_reference_says(
        lanes in prop::collection::vec((1usize..4, 0..TARGETS.len(), lane()), 1..9),
        deeds in prop::collection::vec((0usize..9_000, deed()), 0..12),
    ) {
        let mut session = stage();
        for (scene, to, lane) in lanes {
            run(&mut session, &commands(&Deed::Envelope(scene, to, lane)));
        }
        run(&mut session, &[Command::ClipLaunch { track: 1.into(), scene: 1.into() }]);
        let project = session.project();
        let ids: Vec<Automated> = TARGETS
            .iter()
            .map(|own| project.envelope_target(1.into(), target(own.0)).expect("id"))
            .collect();
        let mut now = plan(&session);
        let mut models: Vec<Model> = ids
            .iter()
            .map(|id| Model::new(*id, late(&now, *id), stored(project, *id)))
            .collect();
        let mut deeds = deeds;
        deeds.sort_by_key(|(at, _)| *at);
        let mut deeds = deeds.iter().peekable();
        let mut engine = Engine::new(SR);
        let mut history = Vec::new();
        let mut known = project.clone();
        for frame in 0..10_000u64 {
            let mut fresh = None;
            while let Some((_, deed)) = deeds.next_if(|(at, _)| *at as u64 <= frame) {
                for command in commands(deed) {
                    // 無いエンベロープは消せない。
                    drop(session.dispatch(&command));
                }
                fresh = Some(session.project().clone());
            }
            if fresh.is_some() {
                now = plan(&session);
            }
            engine.render(&now, &mut [0.0; 2]);
            if engine.chains[0].is_quiet() {
                // 余韻が終わったか休んでいるデバイスは、まっさらから始まる。そこから先は、外から聴くテストで見る。
                break;
            }
            history.push(place(&engine, &now, frame));
            let project = fresh.as_ref().unwrap_or(&known);
            let ticks = now.bpm().get() / 60.0 * TICKS_PER_BEAT as f64 / f64::from(SR);
            for model in &mut models {
                let stored = stored(project, model.target);
                model.step((project, &known), &history, ticks, stored);
                let heard = heard(&engine, model.target);
                let slack = (model.scale.max - model.scale.min) * 2e-5;
                prop_assert!(
                    (heard - model.current).abs() <= slack,
                    "frame {frame} {:?}: {heard} is not {} (left {}, place {:?})",
                    model.target, model.current, model.left, history.last()
                );
            }
            if let Some(fresh) = fresh {
                known = fresh;
            }
        }
    }
}
