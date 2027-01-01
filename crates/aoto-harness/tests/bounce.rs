//! チェーンを出た音の取り出し (`aoto_core::Project::up_to_chain`) と、それを置き直した曲。

#![cfg(test)]

use std::convert::Infallible;

use aoto_core::{
    Command, DeviceKind, DeviceRef, EnvelopePoint, EnvelopeTarget, EnvelopeTargetRef, Instrument,
    LaunchQuantize, LfoRate, LfoShape, MixParam, ParamId, ParamValue, PointShape, Project, Runtime,
    Session, TrackId,
};
use aoto_engine::{render_extent, Export, Extent, Piece};
use aoto_harness::{projects, sounds};

const SR: u32 = 48_000;
const FRAMES: usize = 40_000;

/// `track` のステム。
fn stem(project: &Project, runtime: &Runtime, track: TrackId) -> Vec<f32> {
    let at = project.tracks.iter().position(|it| it.id == track);
    let mut own = Vec::new();
    let emit = |piece: Piece<'_>| {
        if let Piece::Stem { index, samples } = piece {
            if Some(index) == at {
                own.extend_from_slice(samples);
            }
        }
        Ok::<_, Infallible>(())
    };
    let export = Export {
        samples: sounds::samples(),
        stems: true,
        ..Export::PLAIN
    };
    let Ok(_) = render_extent(project, runtime, SR, Extent::whole(FRAMES), export, emit);
    own
}

fn assert_same(name: &str, own: &[f32], expected: &[f32]) {
    assert_eq!(own.len(), expected.len(), "{name}");
    let differs = |(a, b): (&f32, &f32)| a.to_bits() != b.to_bits();
    let first = own.iter().zip(expected).position(differs);
    assert_eq!(first.map(|at| at / 2), None, "{name}: ここから違う");
}

fn differ(one: &[f32], other: &[f32]) -> bool {
    one.iter()
        .zip(other)
        .any(|(a, b)| a.to_bits() != b.to_bits())
}

fn run(session: &mut Session, commands: impl IntoIterator<Item = Command>) {
    for command in commands {
        let done = session.dispatch(&command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// 番号 `track` の、チェーンを出た音。写しを使わずに求める: もとのプロジェクトに、何もしないリターンを足し、ストリップの前から 0 dB で送る。
fn before_the_strip(session: &Session, track: usize) -> Vec<f32> {
    let mut whole = session.clone();
    let tracks = whole.project().tracks.len();
    let unsolo = (1..=tracks).map(|own| Command::TrackSetSolo {
        track: own.into(),
        soloed: false,
    });
    run(&mut whole, unsolo);
    let (from, to) = (track.into(), (tracks + 1).into());
    let tap = [
        Command::ReturnAdd {
            name: "Tap".to_owned(),
        },
        Command::SendSet {
            track: from,
            to,
            level_db: 0.0,
        },
        Command::SendSetPre {
            track: from,
            to,
            pre: true,
        },
    ];
    run(&mut whole, tap);
    let id = whole.project().tracks[tracks].id;
    stem(whole.project(), whole.runtime(), id)
}

/// 写しから取り出した音。もとのプロジェクトで、ストリップの前から取り出した音と、同じでなければ落ちる。
fn chain(name: &str, session: &Session, track: usize) -> Vec<f32> {
    let project = session.project();
    let id = project.tracks[track - 1].id;
    let copy = project.up_to_chain(id);
    // 写しのトラックは、写しにないものを指さない。
    let is_here = |to: TrackId| copy.tracks.iter().any(|it| it.id == to);
    for it in &copy.tracks {
        assert!(it.output.is_none_or(is_here), "{name}");
        assert!(it.sends.iter().all(|send| is_here(send.to)), "{name}");
    }
    let own = stem(&copy, session.runtime(), id);
    // 道によって、0 に足して -0 が 0 になるところと、ならないところがある。ほかの値は、1 ビットも違わない。
    let unsigned = |all: &[f32]| all.iter().map(|x| x + 0.0).collect::<Vec<_>>();
    let expected = before_the_strip(session, track);
    assert_same(name, &unsigned(&own), &unsigned(&expected));
    own
}

/// 音の指紋のプロジェクトの、どのトラックでも。リターンの数の上限に達していて、比べる音を取り出せないものは、ない。
#[test]
fn the_copy_sounds_like_the_chain_in_the_whole_project() {
    let mut heard = 0;
    for (name, session) in projects::golden().expect("the golden projects") {
        let tracks = session.project().tracks.iter().zip(1..);
        for (own, track) in tracks.filter(|(own, _)| own.role.has_clips()) {
            let own = chain(&format!("{name}: {}", own.name), &session, track);
            heard += usize::from(own.iter().any(|x| *x != 0.0));
        }
    }
    assert!(heard > 20, "{heard}");
}

/// 鍵がどこから来るか。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Key {
    None,
    Track,
    MutedTrack,
    SoloedTrack,
    Return,
    Group,
    /// 中身がミュートのグループ: 鍵は、鳴らない。
    MutedInside,
    /// オフのトラックか、オフのグループの中のトラック: どちらも、鳴らない。
    OffTrack,
    OffAround,
}

const KICK: usize = 1;
const SOURCE: usize = 2;
const RETURN: usize = 3;
const OUTER: usize = 4;
const KEYS: usize = 5;

fn volume(track: usize, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param: MixParam::VolumeDb,
        value,
    }
}

/// キックと、鳴り続ける音源 (`SOURCE`)。`SOURCE` は、デバイスのあるグループの中にいて、リターンへも送る。
fn band(key: Key) -> Session {
    let mut session = Session::default();
    let named = str::to_owned;
    run(
        &mut session,
        [
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            },
            Command::SceneAdd { name: named("S") },
            Command::TrackAdd {
                name: named("Kick"),
            },
            Command::DeviceSetParam {
                track: KICK.into(),
                device: 1.into(),
                param: ParamId::Instrument,
                value: ParamValue::Instrument(Instrument::Kick),
            },
            Command::TrackAdd {
                name: named("Bass"),
            },
            Command::ReturnAdd {
                name: named("Return"),
            },
            Command::GroupAdd {
                name: named("Outer"),
            },
            Command::GroupAdd {
                name: named("Keys"),
            },
            Command::TrackSetOutput {
                track: SOURCE.into(),
                group: Some(OUTER.into()),
            },
            Command::DeviceInsert {
                track: OUTER.into(),
                position: 1,
                kind: DeviceKind::Saturator,
                chain: None,
            },
        ],
    );
    for (track, length, beats) in [(KICK, 0.2, 0.5), (SOURCE, 0.9, 1.0)] {
        run(
            &mut session,
            [
                Command::ClipSet {
                    track: track.into(),
                    scene: 1.into(),
                    name: named("C"),
                },
                Command::ClipSetLength {
                    track: track.into(),
                    scene: 1.into(),
                    beats,
                },
                Command::NoteAdd {
                    track: track.into(),
                    scene: 1.into(),
                    pitch: 36,
                    start: 0.0,
                    length: length * beats,
                    velocity: 110,
                },
                Command::ClipLaunch {
                    track: track.into(),
                    scene: 1.into(),
                },
            ],
        );
    }
    let position = session.project().tracks[SOURCE - 1].devices.len() + 1;
    let device: DeviceRef = position.into();
    run(
        &mut session,
        [
            Command::DeviceInsert {
                track: SOURCE.into(),
                position,
                kind: DeviceKind::Compressor,
                chain: None,
            },
            Command::DeviceSetParam {
                track: SOURCE.into(),
                device: device.into(),
                param: ParamId::CompThresholdDb,
                value: ParamValue::Number(-50.0),
            },
        ],
    );
    let from = match key {
        Key::None => return session,
        Key::Track | Key::MutedTrack | Key::SoloedTrack | Key::OffTrack | Key::OffAround => KICK,
        Key::Return => RETURN,
        Key::Group | Key::MutedInside => KEYS,
    };
    let to_group = matches!(key, Key::Group | Key::MutedInside | Key::OffAround);
    run(
        &mut session,
        [
            Command::DeviceSetKey {
                track: SOURCE.into(),
                device,
                source: Some(from.into()),
            },
            Command::TrackSetMute {
                track: KICK.into(),
                muted: matches!(key, Key::MutedTrack | Key::MutedInside),
            },
            Command::TrackSetSolo {
                track: KICK.into(),
                soloed: key == Key::SoloedTrack,
            },
            Command::TrackSetOutput {
                track: KICK.into(),
                group: to_group.then(|| KEYS.into()),
            },
            Command::TrackSetOff {
                track: KICK.into(),
                off: key == Key::OffTrack,
            },
            Command::TrackSetOff {
                track: KEYS.into(),
                off: key == Key::OffAround,
            },
            Command::SendSet {
                track: KICK.into(),
                to: RETURN.into(),
                level_db: 0.0,
            },
            // 鍵のストリップは、鍵に効かない。
            volume(from, -70.0),
        ],
    );
    if from != RETURN {
        // 自分の鍵へは送れない。
        run(
            &mut session,
            [Command::SendSet {
                track: SOURCE.into(),
                to: RETURN.into(),
                level_db: -3.0,
            }],
        );
    }
    session
}

/// 鍵で下がった音は、下がったまま入る: 鍵がミュートでも、ソロでも、リターンでもグループでも。オフの鍵は、オフのグループの中のものも、下げない。外のグループのデバイスは入らない。
#[test]
fn the_ducking_of_any_key_is_in_the_sound() {
    let plain = chain("no key", &band(Key::None), SOURCE);
    assert!(plain.iter().any(|x| *x != 0.0));
    let ducked = |key| chain(&format!("{key:?}"), &band(key), SOURCE);
    let track = ducked(Key::Track);
    assert!(differ(&track, &plain));
    assert_same("MutedTrack", &ducked(Key::MutedTrack), &track);
    assert_same("SoloedTrack", &ducked(Key::SoloedTrack), &track);
    assert!(differ(&ducked(Key::Return), &ducked(Key::MutedInside)));
    let silent = ducked(Key::MutedInside);
    assert!(differ(&ducked(Key::Group), &silent));
    assert_same("OffTrack", &ducked(Key::OffTrack), &silent);
    assert_same("OffAround", &ducked(Key::OffAround), &silent);
}

/// ストリップの値も、それを動かす線と LFO も、取り出した音には入らない。デバイスを動かすものは入る。
#[test]
fn what_moves_the_strip_is_not_in_the_sound() {
    let still = band(Key::Track);
    let expected = chain("still", &still, SOURCE);
    let mut moved = still;
    let line = |target, from, to| Command::EnvelopeSet {
        track: SOURCE.into(),
        scene: 1.into(),
        target,
        points: [(0.0, from), (0.5, to)]
            .map(|(beat, value)| EnvelopePoint {
                beat,
                value: ParamValue::Number(value),
                shape: PointShape::LINEAR,
            })
            .to_vec(),
    };
    let volume_db = EnvelopeTarget::TrackMix {
        param: MixParam::VolumeDb,
    };
    let pan = EnvelopeTarget::TrackMix {
        param: MixParam::Pan,
    };
    let send = EnvelopeTarget::SendLevel { to: RETURN.into() };
    run(&mut moved, [volume(SOURCE, -9.0)]);
    run(
        &mut moved,
        [line(volume_db, 0.0, -20.0), line(send, 0.0, -20.0)],
    );
    let add = Command::LfoAdd {
        track: SOURCE.into(),
        shape: LfoShape::Sine,
        rate: LfoRate::Hz(7.0),
    };
    run(&mut moved, [add]);
    let depth = |target: EnvelopeTargetRef| Command::LfoSetDepth {
        track: SOURCE.into(),
        lfo: 1.into(),
        target,
        depth: 0.4,
    };
    let strip = [pan, send].map(|own| own.straight().expect("not a macro"));
    run(&mut moved, strip.map(depth));
    assert_same("moved strip", &chain("moved", &moved, SOURCE), &expected);
    let device = EnvelopeTarget::DeviceParam {
        device: moved.project().tracks[SOURCE - 1].devices.len().into(),
        param: ParamId::CompThresholdDb,
    };
    run(&mut moved, [depth(device)]);
    assert!(differ(&chain("moved device", &moved, SOURCE), &expected));
}
