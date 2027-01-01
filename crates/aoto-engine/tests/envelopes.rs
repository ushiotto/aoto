//! クリップのエンベロープを、エンジンの外から聴いた決まり。
//!
//! フレームごとの値そのものは、`src/envelope/tests.rs` が、単純な実装と比べる。ここで見るのは音:
//! - ブロックの切り方でも、中身が同じ計画への取り替えでも、書き出しでも、出力は 1 ビットも変わらない。
//! - どれだけ遅れるデバイスがどこにあっても、値は、書いた拍の音に効く。
//! - 同じ拍のノートは、新しい値で鳴り始める。
//! - 端から端まで 1 フレームごとに振っても、有限で、大きくなりすぎない。

#![cfg(test)]

use aoto_core::{
    Automation, Command, DeviceKind, EnvelopePoint, Generation, HostRef, Instrument,
    LaunchQuantize, LfoShape, LineHome, MixParam, ParamId, ParamValue, PointShape, Range, Session,
    SongPosition,
};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::{render_blocks, Engine, Export, Play};
use proptest::prelude::*;

const SR: u32 = 48_000;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn points(text: &str) -> Vec<EnvelopePoint> {
    let words = text.split_whitespace();
    words.map(|own| own.parse().unwrap()).collect()
}

fn set(track: usize, scene: usize, to: &str, at: &str) -> Command {
    Command::EnvelopeSet {
        track: track.into(),
        scene: scene.into(),
        target: to.parse().unwrap(),
        points: points(at),
    }
}

fn insert(track: impl Into<HostRef>, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

/// トラック 2 つ (どちらにもクリップが 2 つ) と、そこから送るリターン。トラック 1 のクリップが、値をあちこち動かす。
fn band() -> Session {
    let mut s = Session::default();
    let mut steps = vec![
        Command::TempoSet { bpm: 174.0 },
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        Command::SceneAdd { name: "a".into() },
        Command::SceneAdd { name: "b".into() },
        Command::TrackAdd { name: "1".into() },
        Command::TrackAdd { name: "2".into() },
        Command::ReturnAdd { name: "r".into() },
        insert(3, 1, DeviceKind::Delay),
        Command::SendSet {
            track: 1.into(),
            to: 3.into(),
            level_db: -12.0,
        },
        Command::SendSet {
            track: 2.into(),
            to: 3.into(),
            level_db: -9.0,
        },
        insert(1, 6, DeviceKind::Eq),
        Command::GroupAdd { name: "g".into() },
        insert(1, 7, DeviceKind::Limiter),
        Command::tune(2, ParamId::Instrument, Instrument::Fm),
    ];
    for (track, scene, beats) in [
        (1usize, 1usize, 1.0),
        (1, 2, 0.5),
        (2, 1, 0.75),
        (2, 2, 0.5),
    ] {
        let track = track.into();
        steps.push(Command::ClipSet {
            track,
            scene: scene.into(),
            name: "c".into(),
        });
        steps.push(Command::ClipSetLength {
            track,
            scene: scene.into(),
            beats,
        });
        for (pitch, start) in [(45, 0.0), (57, 0.25)] {
            steps.push(Command::NoteAdd {
                track,
                scene: scene.into(),
                pitch,
                start,
                length: 0.2,
                velocity: 100,
            });
        }
    }
    steps.extend([
        set(
            1,
            1,
            "device_param/4/cutoff_hz",
            "0:200 0.5:9000 0.5001:300 1:200",
        ),
        set(
            1,
            1,
            "device_param/4/filter",
            "0:lowpass:hold 0.6:highpass:hold",
        ),
        set(1, 1, "device_param/6/eq_bell1_db", "0:-18 0.3:18"),
        set(
            1,
            1,
            "device_param/6/eq_bell1",
            "0:enabled:hold 0.7:disabled:hold",
        ),
        set(
            1,
            1,
            "device_param/7/lim_ceiling_db",
            "0:-3:hold 0.2:-20 0.6:-9",
        ),
        set(1, 1, "track_mix/volume_db", "0:0:hold 0.25:-9 0.75:-3"),
        set(1, 1, "track_mix/pan", "0:-1 1:1"),
        set(1, 1, "send_level/3", "0.1:-40 0.9:0"),
        set(1, 2, "device_param/3/crush_bits", "0:16:hold 0.3:3:hold"),
        set(1, 2, "track_mix/pan", "0:1"),
        set(
            2,
            1,
            "device_param/1/fm_index",
            "0:1 0.4:40 0.4001:0.5:hold 0.6:9",
        ),
        set(2, 2, "device_param/1/fm_ratio", "0:1:hold 0.2:7:hold"),
        launch(1, 1),
        launch(2, 1),
    ]);
    run(&mut s, &steps);
    s
}

/// [`band`] の同じ値と、書いていない値を、LFO でも揺らしたもの: 拍のものと Hz のもの、跳ぶ形とつながる形、リターンとグループも。
fn swaying_band() -> Session {
    type Own = (
        usize,
        LfoShape,
        &'static str,
        &'static [(&'static str, f32)],
    );
    let mut s = band();
    let lfos: [Own; 6] = [
        (
            1,
            LfoShape::Triangle,
            "0.5",
            &[
                ("device_param/4/cutoff_hz", 0.3),
                ("track_mix/volume_db", -0.1),
                ("send_level/3", 0.2),
            ],
        ),
        (
            1,
            LfoShape::SampleHold,
            "7hz",
            &[
                ("device_param/7/lim_ceiling_db", 0.2),
                ("track_mix/pan", 0.6),
                ("device_param/2/drive_db", 0.4),
            ],
        ),
        (
            2,
            LfoShape::Square,
            "0.25",
            &[("device_param/4/cutoff_hz", -0.3), ("track_mix/pan", 1.0)],
        ),
        (
            2,
            LfoShape::Sine,
            "11hz",
            &[
                ("track_mix/volume_db", 0.05),
                ("device_param/2/drive_db", 0.3),
                ("device_param/1/fm_index", 0.2),
                ("device_param/1/fm_fine", 0.4),
            ],
        ),
        (
            3,
            LfoShape::SawDown,
            "0.375",
            &[
                ("track_mix/volume_db", -0.1),
                ("device_param/1/delay_feedback", 0.2),
            ],
        ),
        (4, LfoShape::SawUp, "3hz", &[("track_mix/pan", 0.5)]),
    ];
    let mut counts = [0usize; 5];
    for (track, shape, rate, targets) in lfos {
        counts[track] += 1;
        let rate = rate.parse().unwrap();
        let lfo = counts[track].into();
        let track = track.into();
        run(&mut s, &[Command::LfoAdd { track, shape, rate }]);
        for (target, depth) in targets {
            let (target, depth) = (target.parse().unwrap(), *depth);
            run(
                &mut s,
                &[Command::LfoSetDepth {
                    track,
                    lfo,
                    target,
                    depth,
                }],
            );
        }
    }
    s
}

/// `s` を曲に並べ、曲の時間の線を、トラックとリターンとグループに足して、曲を鳴らすもの。線の一部は、配置の線と同じ先を動かす。
fn on_the_song(mut s: Session) -> Session {
    let master = HostRef::Master;
    let add = |track: usize, scene: usize, start: f64, length: f64| Command::ArrangeAdd {
        track: track.into(),
        scene: scene.into(),
        start: at(start),
        length: Some(length),
    };
    run(
        &mut s,
        &[
            add(1, 1, 0.0, 0.3),
            add(1, 2, 0.45, 0.3),
            add(2, 1, 0.1, 0.6),
            along(1, "track_mix/volume_db", "0:-20 0.4:0 0.6:-30:hold 0.8:-3"),
            along(1, "device_param/4/cutoff_hz", "0:9000 0.35:400 0.7:5000"),
            along(1, "send_level/3", "0.2:-30 0.5:0"),
            along(1, "device_param/3/crush_bits", "0:9:hold 0.31:4:hold"),
            along(2, "track_mix/pan", "0:-1 0.5:1"),
            along(2, "device_param/1/fm_fine", "0:-90 0.3:90 0.31:0"),
            along(2, "device_param/1/fm_index", "0.05:30:hold 0.4:2 0.7:80"),
            along(3, "track_mix/volume_db", "0:-12 0.5:0"),
            along(3, "device_param/1/delay_feedback", "0:0.1 0.6:0.7"),
            along(4, "track_mix/pan", "0:1:hold 0.33:-1:hold"),
            insert(master, 1, DeviceKind::Limiter),
            insert(master, 2, DeviceKind::Gain),
            along(master, "track_mix/volume_db", "0:-9 0.2:0 0.5:-30:hold"),
            along(
                master,
                "device_param/2/gain_db",
                "0.1:-6 0.4:3:hold 0.45:-3",
            ),
            back(),
        ],
    );
    s
}

/// 曲の時間の線。
fn along(track: impl Into<HostRef>, to: &str, at: &str) -> Command {
    Command::EnvelopeSet {
        track: track.into(),
        scene: LineHome::Song,
        target: to.parse().unwrap(),
        points: points(at),
    }
}

/// すべてのトラックを、すぐに曲へ戻す。
const fn back() -> Command {
    Command::ArrangeReturn {
        track: None,
        now: true,
    }
}

fn plan_at(session: &Session, rate: u32) -> RenderPlan {
    let (project, runtime) = (session.project(), session.runtime());
    RenderPlan::new(Generation::FIRST, project, runtime, rate)
}

fn plan(session: &Session) -> RenderPlan {
    plan_at(session, SR)
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|own| own.to_bits()).collect()
}

fn play(session: &Session, frames: usize) -> Vec<f32> {
    play_with(Play::Launched, session, frames)
}

fn play_with(play: Play, session: &Session, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    Engine::playing(SR, play).render(&plan(session), &mut out);
    out
}

fn at(beat: f64) -> SongPosition {
    beat.to_string().parse().unwrap()
}

/// 鳴っているあいだの編集と再生。
fn deed() -> impl Strategy<Value = Command> {
    let track = 1usize..3;
    let device = 2usize..7;
    prop_oneof![
        3 => (track.clone(), 1usize..3).prop_map(|(track, scene)| launch(track, scene)),
        1 => track.clone().prop_map(|track| Command::TrackStop { track: track.into() }),
        2 => Just(back()),
        1 => prop_oneof![Just(Command::TransportStop), Just(Command::TransportStart)],
        2 => (1usize..5, 0.0f64..1.0, -20.0f32..6.0).prop_map(|(track, beat, value)| Command::EnvelopeSetPoint {
            track: track.into(),
            scene: LineHome::Song,
            target: "track_mix/volume_db".parse().unwrap(),
            point: EnvelopePoint { beat, value: ParamValue::Number(value), shape: PointShape::LINEAR },
        }),
        1 => (0u32..16).prop_map(|own| Command::TransportSeek { position: at(f64::from(own) / 8.0) }),
        1 => prop_oneof![Just(90.0), Just(251.3)].prop_map(|bpm| Command::TempoSet { bpm }),
        2 => (device.clone(), 2usize..7).prop_map(|(device, to)| Command::DeviceMove {
            track: 1.into(),
            device: device.into(),
            position: to, chain: None }),
        2 => (device.clone(), any::<bool>()).prop_map(|(device, bypassed)| Command::DeviceSetBypass {
            track: 1.into(),
            device: device.into(),
            bypassed,
        }),
        2 => prop_oneof![
            (0.1f32..60.0).prop_map(|value| Command::tune(2, ParamId::FmIndex, value)),
            (0.2f32..9.0).prop_map(|value| Command::tune(2, ParamId::FmRatio, value)),
            prop_oneof![Just(Instrument::Saw), Just(Instrument::Fm)]
                .prop_map(|own| Command::tune(2, ParamId::Instrument, own)),
        ],
        1 => device.prop_map(|device| Command::DeviceRemove { track: 1.into(), device: device.into() }),
        2 => (
            1usize..3,
            2usize..7,
            prop_oneof![
                Just(DeviceKind::Saturator),
                Just(DeviceKind::Limiter),
                Just(DeviceKind::Compressor),
                Just(DeviceKind::Reverb),
                Just(DeviceKind::Chorus),
            ],
        )
            .prop_map(|(track, position, kind)| insert(track, position, kind)),
        2 => (-30.0f32..6.0).prop_map(|value| Command::TrackSetMix {
            track: 1.into(),
            param: MixParam::VolumeDb,
            value,
        }),
        2 => (-30.0f32..6.0, 1usize..3).prop_map(|(level_db, track)| Command::SendSet {
            track: track.into(),
            to: 3.into(),
            level_db,
        }),
        1 => any::<bool>().prop_map(|pre| Command::SendSetPre { track: 1.into(), to: 3.into(), pre }),
        1 => (1usize..3, any::<bool>())
            .prop_map(|(track, muted)| Command::TrackSetMute { track: track.into(), muted }),
        2 => (0.0f64..1.0, -20.0f32..6.0).prop_map(|(beat, value)| Command::EnvelopeSetPoint {
            track: 1.into(),
            scene: 1.into(),
            target: "track_mix/volume_db".parse().unwrap(),
            point: EnvelopePoint {
                beat,
                value: ParamValue::Number(value),
                shape: PointShape::LINEAR,
            },
        }),
        1 => Just(Command::EnvelopeClear {
            track: 1.into(),
            scene: 1.into(),
            target: "send_level/3".parse().unwrap(),
        }),
        1 => Just(Command::Undo),
        2 => (1usize..3, 1usize..3, prop_oneof![Just("0.25"), Just("1"), Just("0.7hz"), Just("20hz")])
            .prop_map(|(track, lfo, rate)| Command::LfoSetRate { track: track.into(), lfo: lfo.into(), rate: rate.parse().unwrap() }),
        2 => (1usize..3, 1usize..3, -1.0f32..1.0).prop_map(|(track, lfo, depth)| Command::LfoSetDepth {
            track: track.into(),
            lfo: lfo.into(),
            target: "device_param/4/cutoff_hz".parse().unwrap(),
            depth,
        }),
        1 => (1usize..3).prop_map(|track| Command::LfoRemove { track: track.into(), lfo: 1.into() }),
        // 鍵の出どころが替わると、コンプレッサーの待つ長さが変わる。
        2 => (2usize..7, any::<bool>()).prop_map(|(device, on)| Command::DeviceSetKey {
            track: 1.into(),
            device: device.into(),
            source: on.then(|| 2.into()),
        }),
        1 => any::<bool>().prop_map(|on| Command::TrackSetOutput {
            track: 1.into(),
            group: on.then(|| 4.into()),
        }),
        1 => (1usize..3, 0.3f64..1.0).prop_map(|(scene, beats)| Command::ClipSetLength {
            track: 1.into(),
            scene: scene.into(),
            beats,
        }),
        1 => (1usize..3).prop_map(|scene| Command::ClipSetFollow {
            track: 1.into(),
            scene: scene.into(),
            count: 1,
            unit: aoto_core::FollowUnit::Loops,
            a: aoto_core::FollowDeed::Next,
            chance_a: 100,
            b: aoto_core::FollowDeed::Nothing,
            chance_b: 0,
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { max_shrink_iters: 200, ..aoto_cases::usual(60) })]

    /// 鳴っているあいだに何をしても、ブロックの切り方と、中身が同じ計画への取り替えでは、1 ビットも変わらない。
    #[test]
    fn the_output_does_not_depend_on_blocks_or_on_equal_plans(
        sways: bool,
        sings: bool,
        deeds in prop::collection::vec((0usize..12_000, deed()), 0..10),
        cuts in prop::collection::vec(1usize..700, 1..30),
    ) {
        const FRAMES: usize = 14_000;
        let mut deeds = deeds;
        deeds.sort_by_key(|(at, _)| *at);
        let session = if sways { swaying_band() } else { band() };
        let mut session = if sings { on_the_song(session) } else { session };
        let mut script = vec![(0, session.clone())];
        for (at, deed) in &deeds {
            // 並びが変わって当たらなくなったものは、飛ばす。
            if session.dispatch(deed).is_ok() {
                script.push((*at, session.clone()));
            }
        }
        let play = if sings { Play::Song } else { Play::Launched };
        let render = |cuts: &[usize], swaps: bool| {
            let mut engine = Engine::playing(SR, play);
            let mut out = vec![0.0; FRAMES * 2];
            let mut cuts = cuts.iter().cycle();
            let ends = script.iter().skip(1).map(|own| own.0).chain([FRAMES]);
            for ((from, session), end) in script.iter().zip(ends) {
                let mut now = plan(session);
                let mut from = *from;
                engine.render(&now, &mut []);
                while from < end {
                    let to = end.min(from + cuts.next().unwrap());
                    if swaps {
                        now = plan(session);
                    }
                    engine.render(&now, &mut out[from * 2..to * 2]);
                    from = to;
                }
            }
            out
        };
        let whole = render(&[FRAMES], false);
        prop_assert!(whole.iter().all(|x| x.is_finite()));
        prop_assert!(bits(&whole) == bits(&render(&cuts, false)), "blocks");
        prop_assert!(bits(&whole) == bits(&render(&cuts, true)), "equal plans");
        prop_assert!(bits(&whole) == bits(&render(&[1], false)), "one frame at a time");
    }

    /// 遅れるだけのデバイス (バイパスしたサチュレーター) をどこに足しても、出力は、全体の遅れのぶん後ろへずれるだけ:
    /// どの値も、書いた拍の音に効く。
    #[test]
    fn values_act_on_the_sound_of_their_beat_on_every_path(
        sways: bool,
        late in prop::collection::vec((1usize..4, 0usize..5), 1..6),
    ) {
        const FRAMES: usize = 20_000;
        let plain = if sways { swaying_band() } else { band() };
        let mut delayed = plain.clone();
        for (track, at) in late {
            let first = if track == 3 { 1 } else { 2 };
            // 並びの番号がずれないように、うしろから見て、元のデバイスのあいだに挿す。
            let devices = delayed.project().tracks[track - 1].devices.len();
            let position = (first + at).min(devices + 1);
            run(
                &mut delayed,
                &[
                    insert(track, position, DeviceKind::Saturator),
                    Command::DeviceSetBypass {
                        track: track.into(),
                        device: position.into(),
                        bypassed: true,
                    },
                ],
            );
        }
        let shift = (plan(&delayed).latency_frames() - plan(&plain).latency_frames()) as usize;
        // トラック 1 のリミッターより短い遅れをトラック 2 に足しても、全体の遅れは変わらない (0 もある)。
        let (plain, delayed) = (play(&plain, FRAMES), play(&delayed, FRAMES));
        prop_assert!(delayed[..shift * 2].iter().all(|x| *x == 0.0));
        for (at, (a, b)) in plain.iter().zip(&delayed[shift * 2..]).enumerate() {
            prop_assert!((a - b).abs() < 1e-5, "frame {}: {a} {b} (shift {shift})", at / 2);
        }
    }
}

/// リターンとグループのデバイスの値も、入ってくる音の拍のもの: 前のトラックが遅れても、1 ビットも変わらない。
#[test]
fn an_lfo_behind_other_tracks_reads_the_beat_of_the_sound_that_arrives() {
    let mut plain = swaying_band();
    let track = 4.into();
    run(
        &mut plain,
        &[
            insert(4, 1, DeviceKind::Drive),
            Command::TrackSetOutput {
                track: 1.into(),
                group: Some(4.into()),
            },
            Command::LfoSetDepth {
                track,
                lfo: 1.into(),
                target: "device_param/1/drive_db".parse().unwrap(),
                depth: 0.5,
            },
        ],
    );
    let mut delayed = plain.clone();
    run(
        &mut delayed,
        &[
            insert(1, 2, DeviceKind::Saturator),
            Command::DeviceSetBypass {
                track: 1.into(),
                device: 2.into(),
                bypassed: true,
            },
        ],
    );
    let shift = (plan(&delayed).latency_frames() - plan(&plain).latency_frames()) as usize;
    assert!(shift > 0);
    let (plain, delayed) = (play(&plain, 24_000), play(&delayed, 24_000));
    let heard = &plain[..(24_000 - shift) * 2];
    let same = bits(heard) == bits(&delayed[shift * 2..]);
    assert!(same, "shift {shift}");
}

/// 鳴っている途中でリターンに挿したデバイスも、鳴っている途中に音の来はじめた、空だったリターンとグループのデバイスも、はじめから、入ってくる音の
/// 拍を読む。
#[test]
fn a_bus_that_begins_to_sound_midway_reads_the_beat_of_the_sound_at_once() {
    let sways = |track: usize| Command::LfoSetDepth {
        track: track.into(),
        lfo: 1.into(),
        target: "device_param/1/drive_db".parse().unwrap(),
        depth: 0.5,
    };
    let mut plain = swaying_band();
    for (track, bus) in [
        (5usize, Command::ReturnAdd { name: "q".into() }),
        (6, Command::GroupAdd { name: "h".into() }),
    ] {
        let lfo = Command::LfoAdd {
            track: track.into(),
            shape: LfoShape::Triangle,
            rate: "0.0625".parse().unwrap(),
        };
        let device = insert(track, 1, DeviceKind::Drive);
        run(&mut plain, &[bus, device, lfo, sways(track)]);
    }
    let mut delayed = plain.clone();
    run(
        &mut delayed,
        &[
            insert(1, 2, DeviceKind::Saturator),
            Command::DeviceSetBypass {
                track: 1.into(),
                device: 2.into(),
                bypassed: true,
            },
        ],
    );
    let shift = (plan(&delayed).latency_frames() - plan(&plain).latency_frames()) as usize;
    assert!(shift > 0);
    let inserted = [insert(3, 1, DeviceKind::Drive), sways(3)];
    let opened = [Command::SendSet {
        track: 1.into(),
        to: 5.into(),
        level_db: 0.0,
    }];
    let routed = [Command::TrackSetOutput {
        track: 1.into(),
        group: Some(6.into()),
    }];
    for midway in [&inserted[..], &opened[..], &routed[..]] {
        let heard = |s: &Session, before: usize| {
            let mut s = s.clone();
            let mut engine = Engine::new(SR);
            let mut out = vec![0.0; before * 2 + 24_000];
            let (first, rest) = out.split_at_mut(before * 2);
            engine.render(&plan(&s), first);
            run(&mut s, midway);
            engine.render(&plan(&s), rest);
            out
        };
        let (plain, delayed) = (heard(&plain, 9_000), heard(&delayed, 9_000 + shift));
        let pairs = plain.iter().zip(&delayed[shift * 2..]);
        let worst = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        // 道をつなぎ替えると、混ぜる順の丸めだけが違う (LFO がなくても)。
        assert!(worst < 5e-9, "{midway:?}: {worst} (shift {shift})");
    }
}

/// 並べ替えの途中で、最後のリミッターの天井が動き出しても、ブロックの切り方で音は変わらない。
#[test]
fn a_ceiling_that_starts_to_move_while_the_chain_is_reordered_does_not_depend_on_blocks() {
    let mut s = band();
    // 0.1 拍はフレーム 2,400。リミッターは 72 フレーム先まで読むので、天井は 2,472 フレームから動く。
    let ceiling = "0:0:hold 0.1:-20:hold 0.5:0:hold";
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 120.0 },
            Command::tune(1, ParamId::GainDb, 20.0),
            set(1, 1, "device_param/7/lim_ceiling_db", ceiling),
        ],
    );
    let mut moved = s.clone();
    let reorder = Command::DeviceMove {
        track: 1.into(),
        device: 3.into(),
        position: 4,
        chain: None,
    };
    run(&mut moved, &[reorder]);
    let play = |block: usize| {
        let mut engine = Engine::new(SR);
        let mut out = vec![0.0; 8_000];
        let (first, then) = out.split_at_mut(2_420 * 2);
        for (own, out) in [(&s, first), (&moved, then)] {
            let now = plan(own);
            for block in out.chunks_mut(block * 2) {
                engine.render(&now, block);
            }
        }
        bits(&out)
    };
    let whole = play(4_000);
    for block in [1, 7, 64] {
        assert!(play(block) == whole, "{block}");
    }
}

/// 鳴っているあいだに足したセンドは、初めからあったセンドと同じ音を送る: 途中から読み始めたフェーダーも、届いた音の拍の値を使う。
#[test]
fn a_send_added_while_sounding_sends_what_an_old_one_does() {
    let mut old = band();
    run(&mut old, &[set(1, 1, "track_mix/volume_db", "0:-24 1:0")]);
    let clear = Command::EnvelopeClear {
        track: 1.into(),
        scene: 1.into(),
        target: "send_level/3".parse().unwrap(),
    };
    run(
        &mut old,
        &[
            clear,
            Command::DeviceRemove {
                track: 3.into(),
                device: 1.into(),
            },
        ],
    );
    // トラック 1 のフェーダーまでを、つなぎの時間よりずっと長く遅らせる。
    run(&mut old, &vec![insert(1, 6, DeviceKind::Limiter); 8]);
    let mut new = old.clone();
    let to = 3.into();
    let track = 1.into();
    run(&mut new, &[Command::SendRemove { track, to }]);
    let added = {
        let mut own = new.clone();
        run(
            &mut own,
            &[Command::SendSet {
                track,
                to,
                level_db: -12.0,
            }],
        );
        own
    };
    let play = |before: &Session, after: &Session| {
        let mut engine = Engine::new(SR);
        let mut out = vec![0.0; 6_000];
        let (first, then) = out.split_at_mut(4_000);
        engine.render(&plan(before), first);
        engine.render(&plan(after), then);
        out
    };
    let (old, added) = (play(&old, &old), play(&new, &added));
    // 足したセンドが、遅れ (リミッター 9 つ) のぶんの音が溜まるのを待って、開ききってから。
    for (at, (a, b)) in old
        .iter()
        .zip(&added)
        .enumerate()
        .skip(4_000 + 2 * (648 + 240))
    {
        assert!((a - b).abs() < 1e-6, "frame {}: {a} {b}", at / 2);
    }
    assert!(old[5_000..].iter().any(|x| x.abs() > 1e-3));
}

/// 変わっていないクリップの線は使い回すが、点が同じでも、テンポか長さが変われば引き直す: まっさらから作った計画と同じ音がする。
#[test]
fn a_planner_draws_the_lines_again_when_the_tempo_or_the_length_changes() {
    let length = Command::ClipSetLength {
        track: 1.into(),
        scene: 1.into(),
        beats: 0.5,
    };
    for (lane, edit) in [
        // 120 BPM では、つまみのつなぎ (5 ms) より遅い線。4 倍の速さでは、急すぎて段になる。
        ("0:-1 0.012:1", Command::TempoSet { bpm: 480.0 }),
        // 短くすると、鳴る範囲に点がなくなる。
        ("0.7:1", length),
    ] {
        let mut s = band();
        let tempo = Command::TempoSet { bpm: 120.0 };
        run(&mut s, &[tempo, set(1, 1, "track_mix/pan", lane)]);
        let mut edited = s.clone();
        run(&mut edited, &[edit]);
        let mut planner = Planner::new(SR);
        let mut heard = Vec::new();
        for kept in [true, false] {
            let mut engine = Engine::new(SR);
            let mut out = vec![0.0; 24_000];
            for (own, out) in [&s, &edited].into_iter().zip(out.chunks_mut(12_000)) {
                let now = if kept {
                    let (project, runtime) = (own.project(), own.runtime());
                    planner.plan(Generation::FIRST, project, runtime).unwrap()
                } else {
                    plan(own)
                };
                engine.render(&now, out);
            }
            heard.push(bits(&out));
        }
        assert!(heard[0] == heard[1], "{lane}");
    }
}

#[test]
fn an_export_is_what_is_heard() {
    exports_what_is_heard(Play::Launched, &band());
    exports_what_is_heard(Play::Song, &on_the_song(band()));
}

fn exports_what_is_heard(play: Play, session: &Session) {
    let (project, runtime) = (session.project(), session.runtime());
    let mut export = Vec::new();
    let how = Export {
        play,
        ..Export::PLAIN
    };
    render_blocks(project, runtime, SR, 30_000, how, |block| {
        export.extend_from_slice(block);
        Ok::<_, std::convert::Infallible>(())
    })
    .unwrap();
    // 書き出しは、全体の遅れ (リミッター) のぶんの無音を、頭から取る。
    let late = plan(session).latency_frames() as usize;
    let heard = play_with(play, session, 30_000 + late);
    assert_eq!(bits(&export), bits(&heard[late * 2..]));
}

/// 同じ拍なら、値が先でノートがあと: ノートの最初のフレームから、新しい値で鳴る。
#[test]
fn a_note_on_the_beat_of_a_step_starts_with_the_new_value() {
    // 1 フレームの長さが半端なテンポで、拍がフレームの頭にも、途中にも、終わり近くにも来る。
    for (bpm, beat) in [
        (120.0, 1.0),
        (120.0, 1.000_02),
        (120.0, 1.000_04),
        (133.7, 0.7),
        (133.7, 1.1),
        (251.3, 0.333),
    ] {
        steps_with_its_note(bpm, beat);
    }
}

fn steps_with_its_note(bpm: f64, beat: f64) {
    let mut s = Session::default();
    let track = 1.into();
    run(
        &mut s,
        &[
            Command::TempoSet { bpm },
            Command::SceneAdd { name: "a".into() },
            Command::TrackAdd { name: "1".into() },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "c".into(),
            },
            Command::ClipSetLength {
                track,
                scene: 1.into(),
                beats: 2.0,
            },
            Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: 40,
                start: beat,
                length: 0.5,
                velocity: 127,
            },
            launch(1, 1),
        ],
    );
    let mut stepped = s.clone();
    let steps = format!("0:16:hold {beat}:3:hold");
    run(
        &mut stepped,
        &[set(1, 1, "device_param/3/crush_bits", &steps)],
    );
    run(&mut s, &[Command::tune(1, ParamId::CrushBits, 3)]);
    let (knob, envelope) = (play(&s, 36_000), play(&stepped, 36_000));
    assert!(knob.iter().any(|x| *x != 0.0));
    assert!(bits(&knob) == bits(&envelope), "{bpm} {beat}");
}

/// 動かせるパラメータすべてを、端から端まで、1 フレームごとに振る。
#[test]
fn every_parameter_swung_between_its_limits_stays_finite_and_bounded() {
    for rate in [44_100, 192_000] {
        for param in ParamId::all() {
            let descriptor = param.descriptor();
            if descriptor.automation == Automation::Never {
                continue;
            }
            let ends: Vec<ParamValue> = match descriptor.range {
                Range::Number { min, max, .. } => vec![min.into(), max.into()],
                Range::Choice { choices } => choices.to_vec(),
            };
            let shapes = [PointShape::Hold, PointShape::LINEAR];
            let line = descriptor.automation == Automation::Linear
                && !ends.iter().any(|own| param.is_off(*own));
            for shape in shapes.into_iter().take(if line { 2 } else { 1 }) {
                let peak = swing(rate, param, &ends, shape);
                // いちばん大きいのは、コンプレッサーの持ち上げ (+24 dB) で 9.3。
                assert!(peak < 12.0, "{param:?} {shape:?} at {rate}: {peak}");
            }
        }
    }
}

/// `param` を `ends` のあいだで振ったときのピーク。
fn swing(rate: u32, param: ParamId, ends: &[ParamValue], shape: PointShape) -> f32 {
    let mut s = Session::default();
    let track = 1.into();
    let bpm = 120.0;
    run(
        &mut s,
        &[
            Command::TempoSet { bpm },
            Command::SceneAdd { name: "a".into() },
            Command::TrackAdd { name: "1".into() },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "c".into(),
            },
            Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: 40,
                start: 0.0,
                length: 3.0,
                velocity: 127,
            },
        ],
    );
    if param.name().starts_with("fm_") {
        run(
            &mut s,
            &[Command::tune(1, ParamId::Instrument, Instrument::Fm)],
        );
    }
    let devices = &s.project().tracks[0].devices;
    let own = devices.iter().position(|own| own.kind() == param.device());
    let device = own.map_or(6, |at| at + 1);
    if own.is_none() {
        run(&mut s, &[insert(1, 6, param.device())]);
    }
    let frame = bpm / 60.0 / f64::from(rate);
    let at = |index: usize| EnvelopePoint {
        beat: index as f64 * frame,
        value: ends[index % ends.len()],
        shape,
    };
    let target = format!("device_param/{device}/{param}");
    run(
        &mut s,
        &[
            Command::EnvelopeSet {
                track: track.into(),
                scene: 1.into(),
                target: target.parse().unwrap(),
                points: (0..4_000).map(at).collect(),
            },
            launch(1, 1),
        ],
    );
    let mut out = vec![0.0; 16_000];
    Engine::new(rate).render(&plan_at(&s, rate), &mut out);
    assert!(out.iter().all(|x| x.is_finite()), "{param:?} {shape:?}");
    out.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// 遅れを数え終えた、曲の線だけで動くトラック・リターン・グループの音量: 線を書いた拍の音に効き、配置のないところでも動き続け、止めた曲の
/// 余韻は、止まった拍の値のまま小さくなる。
#[test]
fn lines_along_the_song_move_every_strip_and_hold_when_the_song_stops() {
    let loudness = |lines: &[Command]| {
        let mut s = band();
        // 止めたあとも長く鳴るように、リターンのディレイを深くする。
        let feedback = Command::DeviceSetParam {
            track: 3.into(),
            device: 1.into(),
            param: ParamId::DelayFeedback,
            value: ParamValue::Number(0.9),
        };
        run(&mut s, &[feedback, back()]);
        let mut place = vec![Command::ArrangeAdd {
            track: 2.into(),
            scene: 1.into(),
            start: at(0.0),
            length: Some(0.5),
        }];
        place.extend(lines.iter().cloned());
        run(&mut s, &place);
        let mut engine = Engine::playing(SR, Play::Song);
        let mut out = vec![0.0; 24_000];
        engine.render(&plan(&s), &mut out);
        run(&mut s, &[Command::TransportStop]);
        let mut rest = vec![0.0; 24_000];
        engine.render(&plan(&s), &mut rest);
        let sum = |own: &[f32]| own.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        (sum(&out), sum(&rest))
    };
    let (played, rested) = loudness(&[]);
    assert!(played > 1.0 && rested > 1e-6, "{played} {rested}");
    for track in [2, 3] {
        let down = along(track, "track_mix/volume_db", "0:-70:hold");
        let (quiet, _) = loudness(&[down]);
        assert!(quiet < played, "{track}: {quiet} {played}");
    }
    // 頭では聞こえ、止める前に下がりきる: 余韻は、つまみの 0 dB へ戻らない。
    let fade = along(3, "track_mix/volume_db", "0:0 0.5:-70");
    let (fading, after) = loudness(&[fade]);
    assert!(fading > 1.0, "{fading}");
    assert!(after < rested * 1e-4, "{after} {rested}");
}

/// 曲の線が閉じているリターンも、手で上げれば聞こえ、すべてを曲に戻せば、また閉じる。止まっているあいだに触っても同じ。
#[test]
fn a_hand_on_a_return_is_heard_until_everything_goes_back_to_the_song() {
    for stopped_first in [false, true] {
        let mut s = band();
        let volume = |track: usize, value: f32| Command::TrackSetMix {
            track: track.into(),
            param: MixParam::VolumeDb,
            value,
        };
        let place = Command::ArrangeAdd {
            track: 2.into(),
            scene: 1.into(),
            start: at(0.0),
            length: Some(64.0),
        };
        run(
            &mut s,
            &[back(), place, along(3, "track_mix/volume_db", "0:-70:hold")],
        );
        let mut engine = Engine::playing(SR, Play::Song);
        let mut part = |s: &Session| {
            let mut out = vec![0.0f32; 24_000];
            // つなぎと余韻のぶんを、読み捨てる。
            engine.render(&plan(s), &mut out);
            engine.render(&plan(s), &mut out);
            out
        };
        // 送る側の音は変わらないので、リターンが開いたぶんだけ大きくなる。
        let level = |own: &[f32]| own.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        if stopped_first {
            run(
                &mut s,
                &[
                    Command::TransportStop,
                    volume(3, 6.0),
                    Command::TransportStart,
                ],
            );
        }
        let first = level(&part(&s));
        run(&mut s, &[volume(3, 6.0)]);
        let by_hand = level(&part(&s));
        run(&mut s, &[back()]);
        let again = level(&part(&s));
        assert!(by_hand > again * 1.05, "{by_hand} {again}");
        assert_eq!(first > again * 1.05, stopped_first, "{first} {again}");
    }
}
