//! フレーム n での値を、線の索引も時計の履歴も使わない、遅くて単純な実装 ([`Model`]) と比べる。
//!
//! 目盛り・デバイスの遅れ・つなぐ速さは、本体のもの (`Scale`・`Acts`・`Pace`・`Reading`) を借りず、ここに数で書く。本体から借りるのは、
//! ノートと同じ時計だけ: どのクリップがどこから鳴っているかと、フレームの受け持つ拍 ([`crate::timeline`] のテストが守る)。

mod drawn;
mod lanes;
mod macros;
mod no_alloc;
mod runs;

use std::collections::BTreeMap;

use aoto_core::{
    Automated, BandSwitch, BeatPosition, Beats, Bend, Bpm, Command, DelayMode, DeviceKind,
    Envelope, EnvelopePoint, EnvelopeTargetRef, Generation, Host, LaunchQuantize, LineHome,
    LineHomeRef, ParamId, ParamValue, PointShape, Project, ResumeScope, SampleFrame, Session,
    SongPosition, Tempo, TempoChange, TempoMap, TICKS_PER_BEAT,
};
use proptest::prelude::*;

use drawn::{breaks, seen, tick};

use super::{Lanes, TrackLanes};
use crate::chain::{LayoutPlan, Layouts};
use crate::names::Names;
use crate::plan::RenderPlan;
use crate::Engine;

const SR: u32 = 48_000;
/// つまみが端から端まで動く長さ (EQ のほか) と、音をつなぐ長さ。どちらも 5 ms。
const RAMP: u32 = 240;
/// 無作為の並びの数。
const CASES: u32 = 48;
/// サチュレーターと、先読みするデバイス (コンプレッサー・リミッター) の遅れ。
const SATURATOR: usize = 38;
const LOOKAHEAD: usize = 72;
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

/// シーン `scene` のクリップ。0 は、曲の時間。
fn home(scene: usize) -> LineHomeRef {
    if scene == 0 {
        LineHome::Song
    } else {
        scene.into()
    }
}

fn set(scene: usize, to: &str, at: &str) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: home(scene),
        target: target(to).into(),
        points: points(at),
    }
}

/// トラック 1 に、長さの違う 3 つのクリップと、遅れのあるデバイスのあるチェーン。トラック 2 は、リミッターだけの、鍵の出どころ。
/// トラック 3 はリターン。
fn stage() -> Session {
    let mut s = Session::default();
    let insert = |track: usize, position, kind| Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    };
    let mut steps = vec![
        Command::TrackAdd { name: "a".into() },
        Command::TrackAdd { name: "k".into() },
        Command::ReturnAdd { name: "r".into() },
        Command::SendSet {
            track: 1.into(),
            to: 3.into(),
            level_db: -6.0,
        },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        insert(1, 2, DeviceKind::Compressor),
        insert(1, 7, DeviceKind::Saturator),
        insert(1, 8, DeviceKind::Eq),
        insert(1, 9, DeviceKind::Limiter),
        insert(2, 6, DeviceKind::Limiter),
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

/// クリップ 2・1・3 を、線ごと曲に並べる: 1200 フレームめから 2、続けて 4800 から 1、7200 から 8400 まで何もなく、そこから 3
/// (120 BPM のとき)。
fn arrange(session: &mut Session) {
    let add = |scene: usize, start: f64, length: f64| Command::ArrangeAdd {
        track: 1.into(),
        scene: scene.into(),
        start: at(start),
        length: Some(length),
    };
    run(
        session,
        &[add(2, 0.05, 0.15), add(1, 0.2, 0.1), add(3, 0.35, 0.5)],
    );
}

/// 動かす先と、値の範囲と、書ける形と、クリップの音がそこに着くまでの遅れ (鍵を待っていないとき)。
struct Aim {
    to: &'static str,
    min: f64,
    max: f64,
    /// 線を引けるか (整数は引けない)。
    line: bool,
    /// 目盛りが対数か。
    log: bool,
    /// つまみが端から端まで動く長さ。
    ramp: u32,
    late: usize,
}

const fn aim(to: &'static str, (min, max): (f64, f64), late: usize) -> Aim {
    Aim {
        to,
        min,
        max,
        line: true,
        log: false,
        ramp: RAMP,
        late,
    }
}

const SATURATED: usize = LOOKAHEAD + SATURATOR;
const TARGETS: [Aim; 14] = [
    aim("device_param/2/comp_threshold_db", (-60.0, 0.0), 0),
    aim("device_param/2/comp_makeup_db", (0.0, 36.0), LOOKAHEAD),
    Aim {
        line: false,
        ..aim("device_param/4/crush_bits", (1.0, 16.0), LOOKAHEAD)
    },
    Aim {
        log: true,
        ..aim("device_param/5/cutoff_hz", (20.0, 20_000.0), LOOKAHEAD)
    },
    aim("device_param/6/gain_db", (-70.0, 24.0), LOOKAHEAD),
    // 歪ませるところは、前後の補間フィルターの真ん中。
    aim(
        "device_param/7/sat_drive_db",
        (0.0, 48.0),
        LOOKAHEAD + SATURATOR / 2,
    ),
    aim("device_param/7/sat_output_db", (-48.0, 24.0), SATURATED),
    // EQ のつまみだけは、10 ms かける。
    Aim {
        ramp: 480,
        ..aim("device_param/8/eq_bell2_db", (-24.0, 24.0), SATURATED)
    },
    aim(
        "device_param/9/lim_ceiling_db",
        (-36.0, 0.0),
        SATURATED + LOOKAHEAD,
    ),
    aim("track_mix/volume_db", (-70.0, 6.0), SATURATED + LOOKAHEAD),
    aim("track_mix/pan", (-1.0, 1.0), SATURATED + LOOKAHEAD),
    aim("send_level/3", (-70.0, 6.0), SATURATED + LOOKAHEAD),
    // 上のゲインと同じバンドの、残りの値。
    Aim {
        log: true,
        ramp: 480,
        ..aim("device_param/8/eq_bell2_hz", (20.0, 20_000.0), SATURATED)
    },
    Aim {
        log: true,
        ramp: 480,
        ..aim("device_param/8/eq_bell2_q", (0.1, 20.0), SATURATED)
    },
];

impl Aim {
    /// 目盛りの上の場所 (0 から 1)。
    fn place(&self, value: f64) -> f64 {
        if self.log {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }

    fn value(&self, place: f64) -> f64 {
        if self.log {
            self.min * (self.max / self.min).powf(place)
        } else {
            self.min + (self.max - self.min) * place
        }
    }
}

/// クリップか曲の中の位置 (tick) と、続けて鳴っているかを見るためのもの。曲は、周のない 1 つの長いクリップ。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    home: LineHome<aoto_core::ClipId>,
    /// 起動の世代。
    launch: u64,
    origin: i64,
    length: u64,
    /// フレームの頭と、受け持つ最後の tick。
    elapsed: u64,
    end: u64,
}

/// 値 1 つの、単純な実装。値は、目盛りの上の場所 (0 から 1) で持つ。
struct Model {
    aim: &'static Aim,
    target: Automated,
    /// 時計を読むところ、移る先、移るまでに待つフレーム数、移り終えるまでのフレーム数。
    late: (usize, usize, usize, u32),
    current: f64,
    left: u32,
    /// つまみへ戻る途中なら、その値と、1 フレームの歩幅 (つまみの単位)。
    home: Option<(f64, f64)>,
    stored: f64,
    /// 前のフレームに読んだところと値。
    before: Option<(Place, f64)>,
    /// 前のフレームで、曲が 1 フレームに進んだ tick。
    ticks: f64,
    fresh: bool,
}

fn envelope(
    project: &Project,
    home: LineHome<aoto_core::ClipId>,
    target: Automated,
) -> Option<&Envelope> {
    let track = &project.tracks[0];
    let lines = match home {
        LineHome::Song => &track.lines,
        LineHome::Clip(clip) => &track.every_clip().find(|own| own.id == clip)?.envelopes,
    };
    lines.iter().find(|own| own.target == target.into())
}

/// 曲の長さ (tick): どの点よりも先。
const ENDLESS: u64 = 1 << 40;

/// いまのクリップの長さ (tick)。
fn looped(project: &Project, home: LineHome<aoto_core::ClipId>) -> Option<f64> {
    let LineHome::Clip(clip) = home else {
        return Some(ENDLESS as f64);
    };
    let mut clips = project.tracks[0].every_clip();
    let clip = clips.find(|own| own.id == clip)?;
    Some((clip.length_beats * TICKS_PER_BEAT as f64).round())
}

impl Model {
    fn new(aim: &'static Aim, target: Automated, late: usize, stored: f64) -> Self {
        Self {
            aim,
            target,
            late: (late, late, 0, 0),
            current: aim.place(stored),
            left: 0,
            home: None,
            stored,
            before: None,
            ticks: 0.0,
            fresh: true,
        }
    }

    /// 音の遅れが `late` になった。長くなったぶんだけ待ってから移り、移り終えるまでは、次へ移らない。このフレームで移ったら真。
    fn shift(&mut self, late: usize) -> bool {
        let (now, target, waited, busy) = &mut self.late;
        *target = late;
        *busy = busy.saturating_sub(1);
        if late == *now {
            *waited = 0;
        }
        if *busy > 0 || late == *now {
            return false;
        }
        if *waited < late.saturating_sub(*now) {
            *waited += 1;
            return false;
        }
        (*now, *waited, *busy) = (late, 0, RAMP);
        true
    }

    /// 1 フレーム。`history` は、いままでの時計 (最後が、いまのフレーム): 鳴っているクリップと、鳴らしている曲。
    fn step(
        &mut self,
        (project, earlier, launches): (&Project, &Project, &[u64]),
        history: &[[Option<Place>; 2]],
        (frame, late): (f64, usize),
        stored: f64,
    ) {
        let moved = self.shift(late);
        let at = history.len() - 1 - self.late.0.min(history.len() - 1);
        let own = |project: &Project, place: Place| {
            let clock = (frame, looped(project, place.home)?);
            let envelope = envelope(project, place.home, self.target)?;
            seen(envelope, self.aim, clock, place)
        };
        // 手、クリップの線、曲の線、つまみの順。手が上書きしている起動のあいだは、線がないのと同じ。
        let places = history[at].iter().flatten();
        let mut places = places.filter(|place| !launches.contains(&place.launch));
        let read = places.find_map(|place| Some((*place, own(project, *place)?)));
        let fresh = std::mem::take(&mut self.fresh);
        let Some((place, value)) = read else {
            self.rest(stored);
            return;
        };
        let jumps = self.before.is_none_or(|(old, before)| {
            let runs_on = old.home == place.home
                // 長さが変わっても、どちらの長さでもまだ 1 周めなら、同じところを鳴らしている。
                && (old.length == place.length || place.elapsed < old.length.min(place.length))
                && place.elapsed >= old.elapsed
                && place.elapsed - old.elapsed <= FASTEST;
            // 計画が替わって、前のフレームの値が違うものになった。
            let edited = own(project, old).is_none_or(|now| (now - before).abs() > 1e-6);
            let edited = edited && (self.ticks != frame || !std::ptr::eq(project, earlier));
            let envelope = envelope(project, place.home, self.target).expect("envelope");
            let clock = (frame, looped(project, place.home).expect("clip"));
            let range = (old.end as f64, place.end as f64);
            let length = place.length as f64;
            !runs_on || edited || breaks(envelope, self.aim, clock, length, range)
        });
        if jumps || moved {
            self.left = self.aim.ramp;
        }
        self.ticks = frame;
        (self.before, self.home, self.stored) = (Some((place, value)), None, stored);
        let most = 1.0 / f64::from(self.aim.ramp);
        let step = (value - self.current) / f64::from(self.left.max(1));
        // 整数は、つながない。
        if fresh || !self.aim.line || (self.left <= 1 && step.abs() <= most) {
            (self.current, self.left) = (value, 0);
        } else {
            self.current += step.clamp(-most, most);
            self.left = self.left.max(2) - 1;
        }
    }

    /// エンベロープのないフレーム: つまみの値へ、つまみの単位の上をまっすぐ。
    fn rest(&mut self, stored: f64) {
        if self.before.take().is_some() || self.stored != stored {
            let from = self.aim.value(self.current);
            self.home = Some((from, (stored - from) / f64::from(self.aim.ramp)));
            self.left = self.aim.ramp;
        }
        self.stored = stored;
        if !self.aim.line {
            (self.current, self.home, self.left) = (self.aim.place(stored), None, 0);
        }
        let Some((from, step)) = &mut self.home else {
            return;
        };
        *from += *step;
        self.left -= 1;
        self.current = self.aim.place(*from);
        if self.left == 0 {
            (self.current, self.home) = (self.aim.place(stored), None);
        }
    }
}

/// エンジンの、いまの値。
fn heard(engine: &Engine, plan: &RenderPlan, target: Automated) -> f64 {
    let at = first(plan);
    let chain = &engine.chains[at];
    match target {
        Automated::DeviceParam { device, param } => chain.value(device, param).expect("value"),
        Automated::TrackMix { param } => engine.slots.strips[engine.slots.route[at]].value(param),
        Automated::SendLevel { to } => chain.route.send_level(to).expect("send"),
    }
}

/// トラック 1 の、計画の中の場所 (鍵の出どころが先に並ぶので、いつも頭とはかぎらない)。
fn first(plan: &RenderPlan) -> usize {
    let first = plan.tracks().iter().min_by_key(|track| track.id);
    let first = first.expect("track").id;
    let mut tracks = plan.tracks().iter();
    tracks.position(|own| own.id == first).expect("track")
}

fn stored(project: &Project, target: Automated) -> f64 {
    let value = project.tracks[0].stored(target).expect("target");
    f64::from(value.number().expect("number"))
}

#[derive(Debug, Clone)]
enum Deed {
    Launch(usize),
    Seek(f64),
    Stop,
    /// トラックを曲に戻す。
    Return,
    /// 曲を止める (進める)。
    Halt(bool),
    Tempo(f64),
    Loop(Option<(f64, f64)>),
    Envelope(usize, usize, Vec<(u32, f64, Option<f64>)>),
    Clear(usize, usize),
    Knob(usize, f64),
    Key(bool),
    Follow(usize),
    Length(usize, f64),
    Undo,
    /// 上書きを、エンベロープに戻す。先を言わなければ、すべて。
    Resume(Option<usize>),
}

/// まっすぐな線。
const LINE: Option<f64> = Some(0.0);

/// 段 (`None`) か、線の曲がり。
fn bend() -> impl Strategy<Value = Option<f64>> {
    prop_oneof![
        3 => Just(None),
        3 => Just(Some(0.0)),
        4 => (-1.0..=1.0f64).prop_map(Some),
        1 => prop::sample::select(vec![Some(-1.0), Some(1.0)]),
    ]
}

fn lane() -> impl Strategy<Value = Vec<(u32, f64, Option<f64>)>> {
    // 点の間隔は、広いものと、つなぎの時間より短いものと、1 フレームより短いものがある。単位は 1/40000 拍。
    let gap = prop_oneof![4 => 0u32..20_000, 2 => 1u32..400, 1 => 1u32..3];
    prop::collection::vec((gap, 0.0..1.0f64, bend()), 1..9).prop_map(|mut own| {
        let mut at = 0;
        for point in &mut own {
            at += point.0;
            point.0 = at;
        }
        own
    })
}

fn deed() -> impl Strategy<Value = Deed> {
    prop_oneof![
        4 => (1usize..4).prop_map(Deed::Launch),
        2 => (0u32..64).prop_map(|at| Deed::Seek(f64::from(at) / 16.0)),
        1 => Just(Deed::Stop),
        4 => Just(Deed::Return),
        2 => any::<bool>().prop_map(Deed::Halt),
        2 => prop_oneof![Just(70.0), Just(133.7), Just(300.0)].prop_map(Deed::Tempo),
        2 => prop::option::of((0u32..8, 4u32..9))
            .prop_map(|own| Deed::Loop(own.map(|(a, n)| (f64::from(a) / 8.0, f64::from(a + n) / 8.0)))),
        4 => (0usize..4, 0..TARGETS.len(), lane()).prop_map(|(a, b, c)| Deed::Envelope(a, b, c)),
        2 => (0usize..4, 0..TARGETS.len()).prop_map(|(a, b)| Deed::Clear(a, b)),
        4 => (0..TARGETS.len(), 0.0..1.0f64).prop_map(|(a, b)| Deed::Knob(a, b)),
        2 => any::<bool>().prop_map(Deed::Key),
        1 => (1usize..4).prop_map(Deed::Follow),
        2 => (1usize..4, 0.2..1.1f64).prop_map(|(a, b)| Deed::Length(a, b)),
        1 => Just(Deed::Undo),
        1 => prop::option::of(0..TARGETS.len()).prop_map(Deed::Resume),
    ]
}

fn at(beat: f64) -> SongPosition {
    beat.to_string().parse().expect("position")
}

fn commands(deed: &Deed) -> Vec<Command> {
    let value = |target: usize, share: f64| {
        let aim = &TARGETS[target];
        let value = aim.min + (aim.max - aim.min) * share;
        #[expect(clippy::cast_possible_truncation, reason = "テストの値")]
        let value = if aim.line { value } else { value.round() } as f32;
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
        Deed::Return => vec![Command::ArrangeReturn {
            track: Some(1.into()),
            now: true,
        }],
        Deed::Halt(true) => vec![Command::TransportStop],
        Deed::Halt(false) => vec![Command::TransportStart],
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
                .map(|(at, v, bend)| (*at, (*v, *bend)))
                .collect();
            let points = own.iter().map(|(at, (v, bend))| {
                let bend = bend.filter(|_| TARGETS[*to].line);
                EnvelopePoint {
                    beat: f64::from(*at) / 40_000.0,
                    value: value(*to, *v).into(),
                    shape: bend.map_or(PointShape::Hold, |own| {
                        PointShape::Line(Bend::new(own).expect("a bend"))
                    }),
                }
            });
            vec![Command::EnvelopeSet {
                track: 1.into(),
                scene: home(*scene),
                target: target(TARGETS[*to].to).into(),
                points: points.collect(),
            }]
        }
        Deed::Clear(scene, to) => vec![Command::EnvelopeClear {
            track: 1.into(),
            scene: home(*scene),
            target: target(TARGETS[*to].to).into(),
        }],
        Deed::Key(on) => vec![Command::DeviceSetKey {
            track: 1.into(),
            device: 2.into(),
            source: on.then(|| 2.into()),
        }],
        Deed::Follow(scene) => vec![Command::ClipSetFollow {
            track: 1.into(),
            scene: (*scene).into(),
            count: 1,
            unit: aoto_core::FollowUnit::Loops,
            a: aoto_core::FollowDeed::Next,
            chance_a: 100,
            b: aoto_core::FollowDeed::Nothing,
            chance_b: 0,
        }],
        Deed::Length(scene, beats) => vec![Command::ClipSetLength {
            track: 1.into(),
            scene: (*scene).into(),
            beats: *beats,
        }],
        Deed::Undo => vec![Command::Undo],
        Deed::Resume(to) => vec![Command::EnvelopeResume {
            scope: match to {
                None => ResumeScope::Track { track: 1.into() },
                Some(to) => ResumeScope::Value {
                    track: 1.into(),
                    target: target(TARGETS[*to].to).into(),
                },
            },
        }],
        Deed::Knob(to, share) => vec![match target(TARGETS[*to].to) {
            EnvelopeTargetRef::DeviceParam { device, param } => Command::DeviceSetParam {
                track: 1.into(),
                device: device.into(),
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

/// 曲の途中のテンポの変化 (1/40000 拍、BPM)。
type Changes = [(u32, f64)];

/// [`plan`] と同じだが、途中でテンポが変わる。曲の頭は、プロジェクトのテンポ。
fn winding(session: &Session, changes: &Changes) -> RenderPlan {
    if changes.is_empty() {
        return plan(session);
    }
    let (project, runtime) = (session.project(), session.runtime());
    let changes = changes.iter().map(|(at, bpm)| TempoChange {
        at: Beats::from_f64(f64::from(*at) / 40_000.0).expect("a beat"),
        bpm: Bpm::new(*bpm).expect("a tempo"),
    });
    let first = project.time().tempo().at(Beats::ZERO);
    let map = TempoMap::new(first, changes.collect()).expect("in order");
    let heard = (runtime, &aoto_pcm::Samples::NONE);
    RenderPlan::with_tempo(Tempo::changing(map), Generation::FIRST, project, heard, SR)
}

/// [`plan`] と同じだが、トラック 1 のエフェクトに、並列のところ `layout` がある。
fn racked(session: &Session, layout: &LayoutPlan) -> RenderPlan {
    let (project, runtime) = (session.project(), session.runtime());
    let mut layouts = Layouts::of(project);
    layouts.tracks[0] = layout.clone();
    RenderPlan::laid_out(project, runtime, &layouts, SR)
}

/// いまのフレームで鳴らしている曲の位置。曲が止まっていれば、止まっているところ。
fn beat(engine: &Engine, plan: &RenderPlan, frame: u64) -> Option<Place> {
    let lane = engine.slots.lanes.get(engine.slots.route[first(plan)])?;
    let crate::launch::Source::Song { launch } = lane.source else {
        return None;
    };
    let (elapsed, end) = if let Some(timeline) = engine.transport.timeline() {
        let next = timeline.beats_at(aoto_core::SampleFrame::new(frame + 1));
        let own = timeline.beats_at(aoto_core::SampleFrame::new(frame));
        (own.ticks(), next.ticks() - 1)
    } else {
        let held = engine
            .transport
            .position_at(aoto_core::SampleFrame::new(frame));
        let held = held.map_or(0, |own| own.beats().ticks());
        (held, held)
    };
    Some(Place {
        home: LineHome::Song,
        launch,
        origin: 0,
        length: ENDLESS,
        elapsed,
        end,
    })
}

/// いまのフレームで鳴っているクリップの位置。
fn place(engine: &Engine, plan: &RenderPlan, frame: u64) -> Option<Place> {
    let timeline = engine.transport.timeline()?;
    let song = timeline.beats_at(aoto_core::SampleFrame::new(frame));
    let next = timeline.beats_at(aoto_core::SampleFrame::new(frame + 1));
    let lane = engine.slots.lanes.get(engine.slots.route[first(plan)])?;
    let (clip, origin) = lane.sounding(&plan.tracks()[first(plan)])?;
    let launch = lane.source.launch();
    let since = |at: u64| u64::try_from(at.cast_signed() - origin.ticks()).unwrap_or(0);
    Some(Place {
        home: LineHome::Clip(clip.id()),
        launch,
        origin: origin.ticks(),
        length: clip.loop_length().ticks(),
        elapsed: since(song.ticks()),
        end: since(next.ticks() - 1),
    })
}

/// 手が上書きした先 ([`TARGETS`] の番号) と、どの起動のあいだか。
type Hands = Vec<(usize, u64)>;

/// `deed` をしたあとの上書き。`playing` は、その直前のフレームで鳴っていたところ。
fn by_hand(hands: &mut Hands, deed: &Deed, project: &Project, playing: Option<Place>) {
    let of = |to: usize| project.envelope_target(1.into(), target(TARGETS[to].to));
    if let (Deed::Knob(to, _), Some(own)) = (deed, playing) {
        let lane = envelope(project, own.home, of(*to).expect("target"));
        let length = looped(project, own.home);
        if lane
            .zip(length)
            .is_some_and(|(lane, length)| tick(&lane.points[0]) < length)
        {
            hands.push((*to, own.launch));
        }
    }
    if let Deed::Resume(to) = deed {
        hands.retain(|(own, _)| to.is_some_and(|to| to != *own));
    }
    // 動かす線が 1 つもなくなった先に、上書きはない。
    hands.retain(|(to, _)| {
        let mut clips = project.tracks[0].every_clip();
        clips.any(|clip| {
            let home = LineHome::Clip(clip.id);
            envelope(project, home, of(*to).expect("target")).is_some()
        })
    });
}

/// `deed` の先の番号 (0 から 2) を、`focus` のものに読み替える: 少ない先に、線も手も重ねる。
fn focused(deed: Deed, focus: [usize; 3]) -> Deed {
    let of = |to: usize| focus[to % 3];
    match deed {
        Deed::Envelope(scene, to, lane) => Deed::Envelope(scene, of(to), lane),
        Deed::Clear(scene, to) => Deed::Clear(scene, of(to)),
        Deed::Knob(to, value) => Deed::Knob(of(to), value),
        Deed::Resume(to) => Deed::Resume(to.map(of)),
        other => other,
    }
}

/// 鳴らし始めるもの: 1 つめのクリップか、曲。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Start {
    Clip,
    Song,
}

impl Start {
    fn command(self) -> Command {
        let track = 1.into();
        match self {
            Self::Clip => Command::ClipLaunch {
                track,
                scene: 1.into(),
            },
            Self::Song => Command::TransportStart,
        }
    }

    /// 曲を鳴らすエンジンと、起動したものだけを鳴らすエンジン。
    fn engine(self) -> Engine {
        Engine::playing(
            SR,
            match self {
                Self::Clip => crate::Play::Launched,
                Self::Song => crate::Play::Song,
            },
        )
    }
}

/// `session` が、エンジンに渡す上書き。
fn given(session: &Session) -> Hands {
    let of = |to: &Aim| session.project().envelope_target(1.into(), target(to.to));
    let own = |target| TARGETS.iter().position(|to| of(to).ok() == Some(target));
    let hands = session.runtime().hands();
    hands
        .filter_map(|hand| Some((own(hand.target)?, hand.launch)))
        .collect()
}

/// 線の書き方: シーン (0 は曲)、[`TARGETS`] の番号、点 (1/40000 拍、つまみのどこか、段か)。
type Drawn = (usize, usize, Vec<(u32, f64, Option<f64>)>);

/// `lanes` を書いたクリップか曲を鳴らし、`deeds` を、書いたフレームでする。曲のテンポは `changes` で変わる。すべてのフレームの、すべての値を、単純な実装と比べる。
fn compare(
    start: Start,
    lanes: &[Drawn],
    mut deeds: Vec<(usize, Deed)>,
    changes: &Changes,
) -> Result<usize, TestCaseError> {
    let mut session = stage();
    for (scene, to, lane) in lanes {
        run(
            &mut session,
            &commands(&Deed::Envelope(*scene, *to, lane.clone())),
        );
    }
    arrange(&mut session);
    run(&mut session, &[start.command()]);
    let project = session.project();
    let make = |project: &Project, late: usize| -> Vec<Model> {
        TARGETS
            .iter()
            .map(|aim| {
                let id = project
                    .envelope_target(1.into(), target(aim.to))
                    .expect("id");
                Model::new(aim, id, aim.late + late, stored(project, id))
            })
            .collect()
    };
    let mut models = Vec::new();
    let mut now = winding(&session, changes);
    deeds.sort_by_key(|(at, _)| *at);
    let mut deeds = deeds.iter().peekable();
    let mut engine = start.engine();
    // 比べた値のうち、曲の線が動かしていたもの。
    let mut sung = 0;
    let mut history = Vec::new();
    let mut known = project.clone();
    // 余韻のあいだに休んだデバイスは、まっさらから始まる。どれが休んだかは真似しないので、トラックが鳴り終わるまで比べない。
    let mut lost = false;
    let mut hands = Hands::new();
    for frame in 0..10_000u64 {
        let mut fresh = None;
        while let Some((_, deed)) = deeds.next_if(|(at, _)| *at as u64 <= frame) {
            let playing = frame.checked_sub(1);
            let playing = playing.and_then(|frame| place(&engine, &now, frame));
            session.settle_launches(&engine.launches().report(), false);
            for command in commands(deed) {
                // 無いエンベロープは消せない。隠れるノートのある短さにも、できない。
                drop(session.dispatch(&command));
            }
            if start == Start::Clip {
                by_hand(&mut hands, deed, session.project(), playing);
            } else {
                // 曲で何が手のものになるかは、コアの決まりで、コアのテストが見る。ここで見るのは、それを受け取ったエンジン。
                hands = given(&session);
            }
            fresh = Some(session.project().clone());
        }
        if fresh.is_some() {
            now = winding(&session, changes);
        }
        let mut out = [0.0; 2];
        engine.render(&now, &mut out);
        let project = fresh.as_ref().unwrap_or(&known);
        // 鍵の音は、リミッター 1 つぶん遅れて届く: コンプレッサーから先が、どれもそれを待つ。
        let keyed = project.tracks[0].devices[1].settings.key().is_some();
        let keyed = if keyed { LOOKAHEAD } else { 0 };
        if engine.chains[first(&now)].is_live() {
            lost |= engine.chains[first(&now)].is_quiet();
        } else {
            // 何も聞こえていない (鳴らすのは、このトラックだけ。余韻の終わりでも -120 dB より下)。鳴り始めるフレームで、そのときの
            // つまみと鍵から作る: 同じフレームで回したつまみは、つなぐ前の値を、だれも聞いていない。
            let heard = out.iter().any(|own| own.abs() > 1e-6);
            prop_assert!(!heard, "frame {frame}: {out:?}");
            lost = false;
            history.clear();
            models.clear();
        }
        if models.is_empty() && engine.chains[first(&now)].is_live() {
            models = make(project, keyed);
        }
        if engine.chains[first(&now)].is_live() && !lost {
            // 線の 1 つもないトラックは、時計を残さない: 初めての線は、足したときに鳴り始める拍から効く。
            // クリップの線と、曲の線は、別々に。
            let track = &project.tracks[0];
            let clips = track.every_clip().any(|clip| !clip.envelopes.is_empty());
            history.push([place(&engine, &now, frame), beat(&engine, &now, frame)]);
            for (at, kept) in [clips, !track.lines.is_empty()].into_iter().enumerate() {
                if !kept {
                    for own in &mut history {
                        own[at] = None;
                    }
                }
            }
            let there = engine.transport.position_at(SampleFrame::new(frame));
            let there = there.map_or(Beats::ZERO, BeatPosition::beats);
            let ticks =
                now.time().tempo().at(there).get() / 60.0 * TICKS_PER_BEAT as f64 / f64::from(SR);
            for (to, model) in models.iter_mut().enumerate() {
                let own = hands.iter().filter(|(own, _)| *own == to);
                let own: Vec<u64> = own.map(|(_, launch)| *launch).collect();
                let stored = stored(project, model.target);
                let late = model.aim.late + keyed;
                model.step((project, &known, &own), &history, (ticks, late), stored);
                let place = model.before.map(|(place, _)| place.home);
                sung += usize::from(place == Some(LineHome::Song));
                let heard = heard(&engine, &now, model.target);
                let there = model.aim.value(model.current);
                let slack = (model.aim.max - model.aim.min) * 2e-5;
                prop_assert!(
                    (heard - there).abs() <= slack,
                    "frame {frame} {}: {heard} is not {there} (left {}, late {:?}, place {:?})",
                    model.aim.to,
                    model.left,
                    model.late,
                    history.last()
                );
            }
        }
        if let Some(fresh) = fresh {
            known = fresh;
        }
    }
    Ok(sung)
}

proptest! {
    #![proptest_config(ProptestConfig { max_shrink_iters: 400, ..aoto_cases::usual(CASES) })]

    /// 起動・停止・頭出し・テンポ・ループ・線とつまみの編集のどれをどの順にしても、どのフレームの、どの値も、単純な実装と同じ。
    #[test]
    fn every_value_is_what_a_frame_at_a_time_reference_says(
        lanes in prop::collection::vec((0usize..4, 0..TARGETS.len(), lane()), 1..12),
        deeds in prop::collection::vec((0usize..9_000, deed()), 0..12),
    ) {
        compare(Start::Clip, &lanes, deeds, &[])?;
    }

    /// 曲を鳴らしながら、曲の線・配置の線・手を、少ない先に重ねても同じ。
    #[test]
    fn every_value_on_the_song_is_what_a_frame_at_a_time_reference_says(
        focus in prop::array::uniform3(0..TARGETS.len()),
        lanes in prop::collection::vec((prop_oneof![3 => Just(0usize), 2 => 1usize..4], 0usize..3, lane()), 1..8),
        deeds in prop::collection::vec((0usize..9_000, deed()), 0..12),
    ) {
        let lanes = lanes.into_iter().map(|(scene, to, lane)| (scene, focus[to], lane));
        let deeds = deeds.into_iter().map(|(at, deed)| (at, focused(deed, focus)));
        compare(Start::Song, &lanes.collect::<Vec<_>>(), deeds.collect(), &[])?;
    }

    /// 曲の途中でテンポが変わっても同じ: 急かどうかは、いまのテンポで決まる。起動したクリップの線は、曲の、いまいるところのテンポで。
    #[test]
    fn every_value_over_changes_of_tempo_is_what_the_reference_says(
        start in prop_oneof![Just(Start::Clip), Just(Start::Song)],
        focus in prop::array::uniform3(0..TARGETS.len()),
        lanes in prop::collection::vec((0usize..3, 0usize..3, lane()), 1..8),
        deeds in prop::collection::vec((0usize..9_000, deed()), 0..8),
        changes in prop::collection::btree_map(1u32..20_000, 20.0..300.0f64, 1..8),
    ) {
        let lanes = lanes.into_iter().map(|(scene, to, lane)| (scene, focus[to], lane));
        let deeds = deeds.into_iter().map(|(at, deed)| (at, focused(deed, focus)));
        let changes: Vec<_> = changes.into_iter().collect();
        compare(start, &lanes.collect::<Vec<_>>(), deeds.collect(), &changes)?;
    }
}

/// もう過ぎた線が、テンポが替わって急になり、頭での飛びになっても、いま鳴っている線は飛ばない。
#[test]
fn a_line_already_passed_that_grows_steep_at_a_new_tempo_is_no_jump_here() {
    // 1 つめの線は、120 BPM で 420 フレーム、300 BPM で 168 フレーム。つなぎは、短くても 192 フレーム。
    let points = vec![(0, 0.1, LINE), (700, 0.9, LINE), (12_000, 0.2, None)];
    for to in 0..TARGETS.len() {
        let deeds = vec![(3_571, Deed::Tempo(300.0))];
        compare(Start::Clip, &[(1, to, points.clone())], deeds, &[]).expect("no jump");
        // 曲に書いた変化でも。
        let (drawn, changes) = ([(1, to, points.clone())], [(5_952, 300.0)]);
        compare(Start::Clip, &drawn, vec![], &changes).expect("no jump");
    }
}

/// 名前と、[`compare`] に渡すもの。
type Corner = (Start, &'static str, Vec<Drawn>, Vec<(usize, Deed)>);

/// 曲の線の、めったに来ないところ。曲の並びは [`arrange`]。1 拍は 24,000 フレーム。
fn on_the_song() -> Vec<Corner> {
    let named = |to: &str| TARGETS.iter().position(|own| own.to == to).expect("target");
    // どれも、音が遅れて届く先。
    let (pan, gain) = (named("track_mix/pan"), named("device_param/6/gain_db"));
    let rising = vec![(0, 0.1, LINE), (20_000, 0.9, LINE)];
    let falling = vec![(0, 0.9, LINE), (20_000, 0.2, LINE)];
    let steps = vec![(0, 0.2, None), (4_000, 0.8, None), (9_000, 0.4, None)];
    let song = |name, lanes, deeds| (Start::Song, name, lanes, deeds);
    vec![
        song(
            "a line of the song under the lines of the placements",
            vec![
                (0, pan, rising.clone()),
                (2, pan, falling.clone()),
                (0, gain, steps.clone()),
                (2, gain, rising.clone()),
            ],
            vec![],
        ),
        song(
            "a seek back and forth, and a loop of the song",
            vec![(0, pan, rising.clone()), (0, gain, steps.clone())],
            vec![
                (1_000, Deed::Seek(0.4)),
                (2_000, Deed::Seek(0.0)),
                (3_000, Deed::Loop(Some((0.1, 0.225)))),
            ],
        ),
        song(
            "a song that stops, is put elsewhere and goes on",
            vec![(0, pan, rising.clone()), (0, gain, rising.clone())],
            vec![
                (6_000, Deed::Halt(true)),
                (6_400, Deed::Seek(0.05)),
                (6_800, Deed::Halt(false)),
            ],
        ),
        song(
            "a track that leaves the song and comes back",
            vec![
                (0, pan, rising.clone()),
                (0, gain, falling),
                (1, gain, rising.clone()),
            ],
            vec![
                (2_000, Deed::Launch(1)),
                (5_000, Deed::Return),
                (6_000, Deed::Stop),
                (6_500, Deed::Return),
            ],
        ),
        song(
            // 配置の線があるあいだに触れば、手のもの。曲の線も、そのあいだは動かさない。
            "a hand over the line of a placement and the line of the song",
            vec![(0, pan, rising.clone()), (2, pan, steps.clone())],
            vec![(4_000, Deed::Knob(pan, 0.95)), (8_000, Deed::Resume(None))],
        ),
        song(
            "lines that are cleared, drawn again and undone while they sound",
            vec![(0, pan, rising), (0, gain, steps.clone())],
            vec![
                (1_000, Deed::Clear(0, pan)),
                (2_000, Deed::Envelope(0, pan, steps)),
                (3_000, Deed::Clear(0, gain)),
                (4_000, Deed::Undo),
                (5_000, Deed::Clear(0, pan)),
            ],
        ),
        song(
            // 曲の最初の音は、1200 フレームめから。
            "a knob and a key that move at the frame the first note starts",
            vec![
                (0, pan, vec![(1, 0.0, LINE), (2_001, 0.6, LINE)]),
                (0, gain, vec![(1, 0.0, LINE), (2_001, 0.6, LINE)]),
            ],
            vec![(1_200, Deed::Knob(gain, 0.1)), (1_200, Deed::Key(true))],
        ),
    ]
}

/// 起動したクリップの隅の場面 1 つ: 名前、線、することと、そのブロック。
type OnClips = (&'static str, Vec<Drawn>, Vec<(usize, Deed)>);

/// 無作為の並びでは、めったに来ないところ。
#[test]
fn the_corners_that_random_deeds_rarely_reach() {
    let named = |to: &str| TARGETS.iter().position(|own| own.to == to).expect("target");
    let makeup = named("device_param/2/comp_makeup_db");
    let cutoff = named("device_param/5/cutoff_hz");
    let (pan, send) = (named("track_mix/pan"), named("send_level/3"));
    let rising = vec![(0, 0.0, LINE), (40_000, 1.0, LINE)];
    let there_and_back = vec![(0, 0.0, LINE), (5_000, 1.0, LINE), (10_000, 0.0, LINE)];
    let on_clips: Vec<OnClips> = vec![
        (
            // 0.22 拍は 4738.97 フレーム: 最後の点 (4738.4) は、折り返すフレームの中にある。
            "a line that falls back within the frame that wraps",
            vec![(
                1,
                makeup,
                vec![(0, 0.0, LINE), (8_798, 1.0, None), (8_799, 0.0, None)],
            )],
            vec![(0, Deed::Tempo(133.7)), (0, Deed::Length(1, 0.22))],
        ),
        (
            "a frequency that is caught up with while it runs away",
            vec![(
                1,
                cutoff,
                vec![(0, 0.9, None), (400, 0.0, LINE), (840, 0.9, None)],
            )],
            vec![],
        ),
        (
            "a second change of the key while the sound still moves",
            vec![
                (1, makeup, rising.clone()),
                (1, pan, rising.clone()),
                (1, send, rising.clone()),
            ],
            vec![(1_000, Deed::Key(true)), (1_172, Deed::Key(false))],
        ),
        (
            "a first line while the sound waits for a new key",
            vec![],
            vec![
                (1_000, Deed::Key(true)),
                (1_040, Deed::Envelope(1, makeup, rising.clone())),
                (1_040, Deed::Envelope(1, pan, rising.clone())),
                (1_040, Deed::Envelope(1, send, rising.clone())),
            ],
        ),
        (
            "the next launch while the plan still says the last one is by hand",
            vec![(1, pan, rising.clone()), (2, pan, rising.clone())],
            vec![
                (2_000, Deed::Knob(pan, 0.9)),
                (4_000, Deed::Launch(2)),
                (6_000, Deed::Knob(pan, 0.1)),
                (8_000, Deed::Launch(2)),
            ],
        ),
        (
            // リミッターは 182 フレーム遅れて読むので、置き換えられた起動の音がまだ来る。そのあいだは、手のもの。
            "a hand in the very frame of a launch that does not wait",
            vec![(
                1,
                named("device_param/9/lim_ceiling_db"),
                vec![(0, 0.0, LINE)],
            )],
            vec![
                (0, Deed::Tempo(70.0)),
                (656, Deed::Launch(1)),
                (
                    656,
                    Deed::Knob(
                        named("device_param/9/lim_ceiling_db"),
                        0.233_459_723_468_902_9,
                    ),
                ),
            ],
        ),
        (
            // フェーダーは 182 フレーム遅れて読む: 上書きの終わった起動の音が、まだ来る。
            "the last sound of a launch that was by hand",
            vec![(1, pan, vec![(0, 0.0, LINE)])],
            vec![
                (1, Deed::Knob(pan, 0.034_335_190_506_833_21)),
                (2_762, Deed::Stop),
                (2_763, Deed::Launch(1)),
                (2_800, Deed::Knob(pan, 0.5)),
                (4_000, Deed::Launch(1)),
                (4_050, Deed::Tempo(133.7)),
                (4_100, Deed::Resume(None)),
            ],
        ),
        (
            // 遅れ (72 フレーム) より短いあいだに、2 度起動する: 手が触った起動の音が、まだ来る。
            "two launches within the delay after a hand",
            vec![(1, named("device_param/6/gain_db"), vec![(0, 0.0, LINE)])],
            vec![
                (
                    1,
                    Deed::Knob(named("device_param/6/gain_db"), 0.526_297_385_296_975_6),
                ),
                (8_334, Deed::Launch(1)),
                (8_263, Deed::Launch(1)),
            ],
        ),
        (
            "a line that starts over within a frame",
            vec![(1, pan, vec![(0, 0.0, LINE), (8_799, 1.0, LINE)])],
            vec![(0, Deed::Tempo(133.7)), (0, Deed::Length(1, 0.22))],
        ),
        (
            "a step within the first frame of a loop that ends where it starts",
            vec![(
                1,
                pan,
                vec![(0, 0.0, None), (1, 0.25, None), (9_000, 0.0, None)],
            )],
            vec![(0, Deed::Length(1, 0.3))],
        ),
        (
            "a steep line cut by the end of the clip",
            vec![(
                1,
                pan,
                vec![(0, 0.5, None), (11_960, 0.5, LINE), (12_040, 1.0, None)],
            )],
            vec![(0, Deed::Length(1, 0.3))],
        ),
        (
            "another length after the first loop",
            vec![(1, pan, rising)],
            vec![(0, Deed::Length(1, 0.3)), (8_000, Deed::Length(1, 0.25))],
        ),
        (
            "a song that loops while the clip goes on",
            vec![(1, pan, there_and_back)],
            vec![
                (0, Deed::Length(1, 0.25)),
                (0, Deed::Tempo(133.7)),
                (0, Deed::Loop(Some((0.0, 0.5)))),
            ],
        ),
    ];
    let on_clips = on_clips.into_iter();
    let on_clips = on_clips.map(|(name, lanes, deeds)| (Start::Clip, name, lanes, deeds));
    for (start, name, lanes, deeds) in on_clips.chain(on_the_song()) {
        let sung = compare(start, &lanes, deeds, &[]);
        let sung = sung.unwrap_or_else(|error| panic!("{name}: {error}"));
        // 曲の線が 1 つも動かさないまま、合ったことにしない。
        let enough = if start == Start::Song { 1_000 } else { 0 };
        assert!(sung >= enough, "{name}: {sung}");
    }
}

/// 線 1 つのクリップを、フレーム 0 から鳴らす。
struct Played {
    session: Session,
    engine: Engine,
    plan: RenderPlan,
    target: Automated,
}

impl Played {
    fn new(to: &str, at: &str) -> Self {
        let mut session = stage();
        let launch = Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        };
        run(&mut session, &[set(1, to, at), launch]);
        let target = session.project().envelope_target(1.into(), target(to));
        Self {
            plan: plan(&session),
            engine: Engine::new(SR),
            target: target.expect("target"),
            session,
        }
    }

    fn edit(&mut self, command: &Command) {
        run(&mut self.session, std::slice::from_ref(command));
        self.plan = plan(&self.session);
    }

    /// 次の `frames` フレームの値。
    fn hear(&mut self, frames: usize) -> Vec<f64> {
        let values = (0..frames).map(|_| {
            self.engine.render(&self.plan, &mut [0.0; 2]);
            heard(&self.engine, &self.plan, self.target)
        });
        values.collect()
    }
}

/// 段は、その拍のノートが鳴り始めるフレームから効く: 1 フレームの途中にある拍でも、同じフレームの 2 点でも、周回の境でも。
#[test]
fn a_step_acts_on_the_frame_that_holds_its_beat() {
    // 120 BPM では、フレーム 1 の頭は tick 403 (1 拍は 9,676,800 tick)。0.00002 拍は、フレーム 0 の中。
    let mut own = Played::new("device_param/4/crush_bits", "0:16:hold 0.00002:3:hold");
    // コンプレッサーのぶんだけ、音が遅れて届く。鳴り始めの前は、届いていない。
    assert_eq!(own.hear(LOOKAHEAD + 1), [3.0; LOOKAHEAD + 1]);
    let two = "0:16:hold 0.25:9:hold 0.25002:4:hold";
    let mut own = Played::new("device_param/4/crush_bits", two);
    let heard = own.hear(24_000 + 6_000 + 80);
    // 0.25 拍はフレーム 6,000 (頭の拍ちょうど)。1 周は 24,000 フレーム。
    assert_eq!(heard[LOOKAHEAD + 5_999..][..2], [16.0, 4.0]);
    assert_eq!(heard[LOOKAHEAD + 23_999..][..2], [4.0, 16.0]);
}

/// 鳴る範囲に点のない線は、何も動かさない。終わりちょうどの点は線の終わりにはなるが、それだけでは動かさない。終わりより後ろへ
/// 向かう線は、短くする前と同じ値を通る。
#[test]
fn hidden_points_drive_nothing_but_end_the_line_as_drawn() {
    let length = |beats| Command::ClipSetLength {
        track: 1.into(),
        scene: 1.into(),
        beats,
    };
    for (points, last) in [
        ("0.75:1", 0.0),
        ("0.5:1", 0.0),
        ("0:0 0.5:1", (11_999.0 - 182.0) / 12_000.0),
        ("0:0 1:1", (11_999.0 - 182.0) / 24_000.0),
    ] {
        let mut own = Played::new("track_mix/pan", points);
        own.edit(&length(0.5));
        let heard = own.hear(12_000);
        // 値は、書いた拍の音に効く: 音は、フェーダーまでに 182 フレーム遅れている。
        let found: f64 = heard[11_999];
        assert!((found - last).abs() < 1e-3, "{points}: {found}");
        let clip = own.session.project().tracks[0].clips[0].as_ref().unwrap();
        let shown = clip.envelopes[0].sounds_in(clip.length_beats);
        assert_eq!(shown, found > 0.1, "{points}");
    }
}

/// 鍵の出どころを替えて、コンプレッサーの待つ長さが変わっても、値は飛ばず、音と同じだけ待ってから、同じ長さで移る。
#[test]
fn a_value_moves_with_its_sound_when_the_key_changes() {
    let makeup = "device_param/2/comp_makeup_db";
    let line = |frame: f64| 36.0 * (frame / 288.0).clamp(0.0, 1.0);
    let mut own = Played::new(makeup, "0:0 0.012:36");
    let mut heard = own.hear(300);
    own.edit(&Command::DeviceSetKey {
        track: 1.into(),
        device: 2.into(),
        source: Some(2.into()),
    });
    heard.extend(own.hear(600));
    let steps = heard.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    let most = steps.fold(0.0, f64::max);
    assert!(most <= 36.0 / 240.0 * 1.001, "{most}");
    // 新しい位置の音が溜まるまでの 72 フレームは、前の位置の音がそのまま鳴っている。
    for (frame, heard) in heard.iter().enumerate().skip(300).take(LOOKAHEAD) {
        let expected = line(frame as f64 - LOOKAHEAD as f64);
        assert!((heard - expected).abs() < 1e-3, "{frame}");
    }
    assert_eq!(heard[899], 36.0);
}

/// リターンにリミッターを並べて、ほかの道をどれも遅らせる。
fn delay_the_rest(own: &mut Played) {
    let insert = Command::DeviceInsert {
        track: 3.into(),
        position: 1,
        kind: DeviceKind::Limiter,
        chain: None,
    };
    run(&mut own.session, &vec![insert; 14]);
    own.plan = plan(&own.session);
}

/// 遅れが大きく増えて、時計の履歴を長いものに移しても、これまで通りに読める。
#[test]
fn a_longer_history_keeps_what_was_written() {
    let mut own = Played::new("track_mix/pan", "0:-1 1:1");
    own.hear(1_000);
    delay_the_rest(&mut own);
    let late = SATURATED + LOOKAHEAD;
    for (frame, heard) in own.hear(100).into_iter().enumerate() {
        let expected = (1_000 + frame - late) as f64 / 12_000.0 - 1.0;
        assert!(
            (heard - expected).abs() < 1e-3,
            "{frame}: {heard} {expected}"
        );
    }
}

/// 線がまだ 1 つもないあいだに音の遅れが変わっても、読むところは、音と一緒に移っている途中にいる。
#[test]
fn a_reading_moves_with_the_sound_before_there_is_a_line() {
    let limiter = |track: usize, position| Command::DeviceInsert {
        track: track.into(),
        position,
        kind: DeviceKind::Limiter,
        chain: None,
    };
    // リターンが遅れると、ほかのトラックの出力がそれを待つ。トラック 2 が遅れると、同じリターンへ送るセンドがそれを待つ
    // (トラック 2 には、もうリミッターが 1 つある)。
    let late = SATURATED + LOOKAHEAD;
    for (to, line, others, waits) in [
        (
            "track_mix/pan",
            "0:1",
            vec![limiter(3, 1); 14],
            14 * LOOKAHEAD,
        ),
        (
            "send_level/3",
            "0:6",
            vec![limiter(2, 2); 9],
            10 * LOOKAHEAD - late,
        ),
    ] {
        let mut own = Played::new(to, line);
        run(
            &mut own.session,
            &[
                Command::EnvelopeClear {
                    track: 1.into(),
                    scene: 1.into(),
                    target: target(to).into(),
                },
                Command::SendSet {
                    track: 2.into(),
                    to: 3.into(),
                    level_db: -6.0,
                },
            ],
        );
        own.plan = plan(&own.session);
        let stored = own.hear(1_000)[999];
        run(&mut own.session, &others);
        own.plan = plan(&own.session);
        own.hear(100);
        own.edit(&set(1, to, line));
        let heard = own.hear(1_400);
        // 線は、前の遅れで届くとすぐに効き始める。音が移ると、線を足すより前の音に戻る。
        let first = heard.iter().position(|value| *value > stored);
        assert_eq!(first, Some(late), "{to}");
        let leaves = heard.windows(2).position(|pair| pair[1] < pair[0]);
        assert_eq!(leaves, Some(waits - 100 - 1), "{to}");
    }
}

/// 鳴っているあいだに挿したデバイスには、もう音が届いている: 線は、遅れて届いた音の拍から始まる。
#[test]
fn a_device_put_in_while_sounding_reads_the_beat_of_the_sound_that_is_there() {
    let mut own = Played::new("track_mix/pan", "0:-1 1:1");
    own.hear(1_000);
    let insert = Command::DeviceInsert {
        track: 1.into(),
        position: 10,
        kind: DeviceKind::Gain,
        chain: None,
    };
    let to = "device_param/10/gain_db";
    run(&mut own.session, &[insert, set(1, to, "0:-24 1:0")]);
    own.plan = plan(&own.session);
    let gain = own.session.project().envelope_target(1.into(), target(to));
    own.target = gain.expect("target");
    let late = SATURATED + LOOKAHEAD;
    for (frame, heard) in own.hear(100).into_iter().enumerate() {
        let expected = (1_000 + frame - late) as f64 / 1_000.0 - 24.0;
        assert!(
            (heard - expected).abs() < 1e-3,
            "{frame}: {heard} {expected}"
        );
    }
}

/// 段のすぐあとに線が続いても、つまみより速くは動かない。つまみより遅い線だけなら、遅れずに線の上にいる。
#[test]
fn a_value_never_moves_faster_than_its_knob_and_a_slow_line_never_lags() {
    let mut own = Played::new("track_mix/pan", "0:1:hold 0.01:-1 0.021:1");
    let heard = own.hear(3_000);
    let steps = heard.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    let most = steps.fold(0.0, f64::max);
    assert!(most <= 2.0 / 240.0 * 1.001, "{most}");
    assert_eq!(heard[2_999], 1.0);
    // 0.0105 拍は 252 フレーム: 端から端まで 240 フレームのつまみより、わずかに遅い。
    let late = SATURATED + LOOKAHEAD;
    let mut own = Played::new("track_mix/pan", "0:-1 0.0105:1 0.021:-1");
    let heard = own.hear(late + 504);
    for (frame, found) in heard.iter().enumerate().skip(late) {
        let at = (frame - late) as f64;
        let expected = 1.0 - (at - 252.0).abs() / 126.0;
        assert!(
            (found - expected).abs() < 1e-3,
            "{frame}: {found} {expected}"
        );
    }
}

/// 書いた数だけを見る: 周波数の線の真ん中は積の平方根、dB とパンの線の真ん中は平均。
#[test]
fn a_line_is_straight_on_the_scale_of_its_knob() {
    for (to, text, late, middle) in [
        (
            "device_param/5/cutoff_hz",
            "0:100 0.5:10000",
            LOOKAHEAD,
            1_000.0,
        ),
        ("device_param/6/gain_db", "0:-20 0.5:10", LOOKAHEAD, -5.0),
        ("track_mix/pan", "0:-1 0.5:1", SATURATED + LOOKAHEAD, 0.0),
    ] {
        let heard = Played::new(to, text).hear(late + 6_001);
        let found = heard[late + 6_000];
        assert!((found - middle).abs() < 1e-2, "{to}: {found}");
    }
}

/// 同じ tick に落ちる 2 点は、あとの 1 点になる: 書かれていない飛びを数えない。
#[test]
fn points_on_one_tick_are_the_later_one() {
    let mut session = stage();
    run(
        &mut session,
        &[set(
            1,
            "track_mix/pan",
            "0.5:-1:hold 0.5000000000001:1:hold",
        )],
    );
    let rate = aoto_core::SampleRate::new(SR).expect("rate");
    let track = &session.project().tracks[0];
    let lanes = TrackLanes::of(track, &Names::default(), std::iter::empty(), None, |clip| {
        Lanes::new(clip, &[], rate).into()
    });
    let lane = &lanes.clips[0].1 .0[0];
    assert_eq!(lane.last(403.2), (1, 0));
    assert!(!lane.leaps((0, 0), (1, 0), 403.2));
    let [first, _] = lane.parts(0, 403.2);
    assert_eq!(first.expect("a segment").value.number(), Some(1.0));
}

/// 上書きは、同じ先でも、トラックごと。
#[test]
fn a_hand_belongs_to_its_own_track() {
    let session = stage();
    let target = Automated::TrackMix {
        param: aoto_core::MixParam::Pan,
    };
    let tracks = &session.project().tracks;
    let hand = |track: usize, launch| aoto_core::Override {
        track: Host::Track(tracks[track].id),
        target,
        launch,
    };
    let by_hand = [hand(0, 7), hand(1, 8)];
    let of = |track: usize, by_hand: &[aoto_core::Override]| {
        let rate = aoto_core::SampleRate::new(SR).expect("rate");
        let lanes = |clip: &aoto_core::Clip| Lanes::new(clip, &[], rate).into();
        TrackLanes::of(
            &tracks[track],
            &Names::default(),
            by_hand.iter(),
            None,
            lanes,
        )
        .hands_on(target)
    };
    assert_eq!(of(0, &by_hand), [Some(7), None]);
    assert_eq!(of(1, &by_hand), [Some(8), None]);
    assert_eq!(of(1, &by_hand[..1]), [None, None]);
    // 続いているものと、終わったもの。
    let both = [hand(0, 7), hand(1, 9), hand(1, 8)];
    assert_eq!(of(1, &both), [Some(9), Some(8)]);
}

/// 途中の値を持つ選択肢 (EQ のバンドの入切、ディレイの行き来) を、線の段で切り替えても、同じフレームで手で変えたのと、1 ビットも違わない:
/// 切り替わる途中で、また切り替えても、線を消しても (#250)。
#[test]
fn a_switch_moved_by_a_line_sounds_like_one_moved_by_hand() {
    // 120 BPM では、0.005 拍が 120 フレーム: どちらのつなぎよりも短い。
    let steps = [(0.0, 0), (0.5, 1), (0.505, 0), (0.6, 1), (0.8, 0)];
    let drawn_steps = &steps[..4];
    for (kind, param, [off, on], set_up) in [
        (
            DeviceKind::Eq,
            ParamId::EqBell1,
            [BandSwitch::Disabled, BandSwitch::Enabled].map(ParamValue::from),
            (ParamId::EqBell1Db, 18.0),
        ),
        (
            DeviceKind::Delay,
            ParamId::DelayMode,
            [DelayMode::Stereo, DelayMode::PingPong].map(ParamValue::from),
            (ParamId::DelayMix, 1.0),
        ),
    ] {
        let mut hand = Session::default();
        let by_hand = |value: ParamValue| Command::DeviceSetParam {
            track: 1.into(),
            device: 2.into(),
            param,
            value,
        };
        let (set_param, set_value) = set_up;
        run(
            &mut hand,
            &[
                Command::TrackAdd { name: "a".into() },
                Command::SceneAdd { name: "s".into() },
                Command::LaunchSetQuantize {
                    quantize: LaunchQuantize::None,
                },
                Command::ClipSet {
                    track: 1.into(),
                    scene: 1.into(),
                    name: "c".into(),
                },
                Command::ClipSetLength {
                    track: 1.into(),
                    scene: 1.into(),
                    beats: 1.0,
                },
                Command::NoteAdd {
                    track: 1.into(),
                    scene: 1.into(),
                    pitch: 50,
                    start: 0.0,
                    length: 0.9,
                    velocity: 100,
                },
                Command::DeviceInsert {
                    track: 1.into(),
                    position: 2,
                    kind,
                    chain: None,
                },
                by_hand(off),
                Command::DeviceSetParam {
                    track: 1.into(),
                    device: 2.into(),
                    param: set_param,
                    value: ParamValue::Number(set_value),
                },
                Command::TrackSetMix {
                    track: 1.into(),
                    param: aoto_core::MixParam::Pan,
                    value: -0.5,
                },
                Command::ClipLaunch {
                    track: 1.into(),
                    scene: 1.into(),
                },
            ],
        );
        let id = hand.project().tracks[0].devices[1].id;
        let mut drawn = hand.clone();
        let points = drawn_steps.iter();
        let points = points.map(|(beat, to)| format!("{beat}:{}:hold", [off, on][*to]));
        let points: Vec<_> = points.collect();
        let to = format!("device_param/{id}/{}", param.name());
        run(&mut drawn, &[set(1, &to, &points.join(" "))]);

        for size in [1, 64, 512] {
            let mut lined = vec![0.0; 2 * 23_000];
            let (mut engine, mut drawn) = (Engine::new(SR), drawn.clone());
            // 最後は、段ではなく、線を消して、つまみの値へ放す。
            let (now, later) = lined.split_at_mut(2 * 19_200);
            for part in [now, later] {
                let plan = plan(&drawn);
                for block in part.chunks_mut(2 * size) {
                    engine.render(&plan, block);
                }
                let clear = Command::EnvelopeClear {
                    track: 1.into(),
                    scene: 1.into(),
                    target: target(&to).into(),
                };
                if drawn.dispatch(&clear).is_err() {
                    break;
                }
            }
            let (mut engine, mut hand) = (Engine::new(SR), hand.clone());
            let mut moved = vec![0.0; 2 * 23_000];
            let mut rest = moved.as_mut_slice();
            let ends = [12_000, 120, 2_280, 4_800, 3_800];
            for ((_, to), frames) in steps.into_iter().zip(ends) {
                run(&mut hand, &[by_hand([off, on][to])]);
                let plan = plan(&hand);
                let (now, later) = rest.split_at_mut(2 * frames);
                for block in now.chunks_mut(2 * size) {
                    engine.render(&plan, block);
                }
                rest = later;
            }
            let differs = (lined.iter().zip(&moved)).position(|(a, b)| a.to_bits() != b.to_bits());
            assert_eq!(differs.map(|at| at / 2), None, "{kind:?}, {size}");
            assert!(moved.iter().any(|x| x.abs() > 0.01), "鳴っていません");
        }
    }
}
