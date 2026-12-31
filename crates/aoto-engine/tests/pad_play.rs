//! ドラムのパッドを聞く ([`LiveDeed::Pad`]。`aoto --live pad-play`)。
//!
//! 正解は、同じパッドを鍵で弾いた音: アームしたトラックで、そのパッドのノートを押し、250 ms で離したもの。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう道具で、ここでは使わないものがある"
)]
mod sampler_support;

use aoto_core::{
    BandSwitch, Command, DeviceKind, Generation, Grid, MidiMessage, PadId, ParamHome, ParamId,
    ParamValue, SampleMode, SongPosition, TrackId,
};
use aoto_engine::jot::{JotOrder, Jotted};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::marks::{Marked, PlayedMark};
use aoto_engine::plan::RenderPlan;
use aoto_engine::record::{AskedAt, RecordOrder};
use aoto_engine::{Engine, Play};
use aoto_pcm::SoundKey;
use sampler_support::*;

/// 250 ms (48 kHz)。
const HOLD: usize = 12_000;
const KEYS: LiveSource = LiveSource(1);

fn turn(pad: usize, param: ParamId, value: impl Into<ParamValue>) -> Command {
    Command::DeviceSetParam {
        track: 1.into(),
        device: ParamHome::Pad { pad: pad.into() },
        param,
        value: value.into(),
    }
}

/// パッド 2 枚 (ノート 42 と 46)。1 枚めは押さえているあいだだけ鳴り、2 枚めはワンショット。クリップは起動していない。
fn kit(notes: &[NoteSpec]) -> Studio {
    let mut studio = Studio::new(4.0, notes);
    for note in [42, 46] {
        let frames: Vec<f64> = (0..90_000_u32)
            .map(|n| (f64::from(n) * 0.0013 * f64::from(note)).sin() * 0.4)
            .collect();
        let asset = studio.add(sound(SR, &[frames.clone(), frames]));
        studio.run(&[Command::PadAdd {
            track: 1.into(),
            note,
            asset: Some(asset.into()),
            low: None,
            high: None,
            name: None,
        }]);
    }
    studio.run(&[turn(1, ParamId::SmpMode, SampleMode::Gated)]);
    studio
}

fn names(studio: &Studio) -> (TrackId, Vec<PadId>) {
    let track = &studio.session.project().tracks[0];
    (track.id, track.pads.iter().map(|pad| pad.id).collect())
}

fn press(studio: &Studio, offset: usize, pad: usize) -> LiveEvent {
    let (track, pads) = names(studio);
    let deed = LiveDeed::Pad {
        track,
        pad: pads[pad],
        velocity: 100,
    };
    LiveEvent { offset, deed }
}

fn message(offset: usize, message: MidiMessage) -> LiveEvent {
    let deed = LiveDeed::Message {
        source: KEYS,
        message,
    };
    LiveEvent { offset, deed }
}

/// `events` を、`size` フレームずつ書いた `frames` フレーム。
fn heard(studio: &Studio, events: &[LiveEvent], frames: usize, size: usize) -> Vec<u32> {
    let (plan, mut engine) = (studio.plan(), Engine::new(SR));
    let mut out = vec![0.0_f32; frames * 2];
    for (at, block) in out.chunks_mut(size * 2).enumerate() {
        let inside = events.iter().filter(|event| event.offset / size == at);
        let events: Vec<LiveEvent> = inside
            .map(|event| LiveEvent {
                offset: event.offset % size,
                ..*event
            })
            .collect();
        engine.render_live(&plan, &events, block);
    }
    out.iter().map(|sample| sample.to_bits()).collect()
}

fn is_silent(out: &[u32]) -> bool {
    out.iter().all(|sample| f32::from_bits(*sample) == 0.0)
}

/// アームしていない、止まっている曲で、鍵を 250 ms 押したのと同じ音。どんなブロックの切り方でも。
#[test]
fn a_pressed_pad_is_a_key_held_for_250_ms() {
    for (pad, key) in [(0, 42), (1, 46)] {
        let studio = kit(&[]);
        let mut armed = kit(&[]);
        let (track, on) = (1.into(), true);
        armed.run(&[Command::TrackSetArm { track, armed: on }]);
        let at = 777;
        let keys = [
            message(
                at,
                MidiMessage::NoteOn {
                    channel: 0,
                    key,
                    velocity: 100,
                },
            ),
            message(at + HOLD, MidiMessage::NoteOff { channel: 0, key }),
        ];
        let expected = heard(&armed, &keys, 40_000, 40_000);
        assert!(!is_silent(&expected));
        for size in [40_000, 64, 1_013] {
            let own = heard(&studio, &[press(&studio, at, pad)], 40_000, size);
            assert!(own == expected, "パッド {pad}、{size} フレームずつ");
        }
    }
}

/// ノートのデバイスは通らない: コードやアルペジエーターがあっても、押したパッドだけが、そのまま鳴る。
#[test]
fn note_devices_do_not_touch_a_pressed_pad() {
    let plain = kit(&[]);
    let expected = heard(&plain, &[press(&plain, 100, 0)], 30_000, 512);
    for kind in [DeviceKind::Chord, DeviceKind::Arpeggiator] {
        let mut studio = kit(&[]);
        studio.run(&[Command::DeviceInsert {
            track: 1.into(),
            position: 1,
            kind,
            chain: None,
        }]);
        let own = heard(&studio, &[press(&studio, 100, 0)], 30_000, 512);
        assert!(own == expected, "{kind:?}");
    }
}

/// 鍵盤のペダル・ベンド・チャンネルごとの「止める」・外した入力は、聞いているパッドに触らない。「すべて止める」では、ワンショットも止まる。
#[test]
fn a_pressed_pad_is_no_key_of_any_keyboard() {
    let studio = kit(&[]);
    let control = |channel, controller, value| MidiMessage::Control {
        channel,
        controller,
        value,
    };
    for pad in [0, 1] {
        let alone = [press(&studio, 0, pad)];
        let expected = heard(&studio, &alone, 48_000, 48_000);
        let mut busy = alone.to_vec();
        // 押さえているあいだと、離したあと (ワンショットは、まだ鳴っている)。
        for at in [500, HOLD + 500] {
            for channel in 0..16 {
                busy.extend([
                    message(at, control(channel, 64, 127)),
                    message(
                        at,
                        MidiMessage::Bend {
                            channel,
                            value: 8_000,
                        },
                    ),
                    message(at, control(channel, 120, 0)),
                    message(at, control(channel, 123, 0)),
                ]);
            }
            busy.extend([0, 1].map(|source| LiveEvent {
                offset: at + 100,
                deed: LiveDeed::Release(LiveSource(source)),
            }));
        }
        assert!(heard(&studio, &busy, 48_000, 48_000) == expected, "{pad}");
        let mut stopped = alone.to_vec();
        stopped.push(LiveEvent {
            offset: 1_000,
            deed: LiveDeed::ReleaseAll,
        });
        // 既定のリリース (10 ms) のあとは、無音。
        let own = heard(&studio, &stopped, 48_000, 48_000);
        assert!(is_silent(&own[(1_000 + 490) * 2..]), "{pad}");
    }
}

/// 鳴らないパッドと、もうないパッドは、何も鳴らさない。ほかのトラックも鳴らない。
#[test]
fn a_pad_that_cannot_sound_stays_silent() {
    let studio = kit(&[]);
    let (track, pads) = names(&studio);
    let mut muted = kit(&[]);
    muted.run(&[turn(1, ParamId::PadMute, BandSwitch::Enabled)]);
    assert!(is_silent(&heard(
        &muted,
        &[press(&muted, 0, 0)],
        4_000,
        512
    )));
    let mut gone = kit(&[]);
    gone.run(&[Command::PadRemove {
        track: 1.into(),
        pad: 1.into(),
    }]);
    let velocity = 100;
    let first = pads[0];
    let deed = LiveDeed::Pad {
        track,
        pad: first,
        velocity,
    };
    assert!(is_silent(&heard(
        &gone,
        &[LiveEvent { offset: 0, deed }],
        4_000,
        512
    )));
    let mut saw = kit(&[]);
    saw.run(&[Command::tune(
        1,
        ParamId::Instrument,
        aoto_core::Instrument::Saw,
    )]);
    assert!(is_silent(&heard(
        &saw,
        &[LiveEvent { offset: 0, deed }],
        4_000,
        512
    )));
}

/// クリップの音と、1 つのキットとして止めあう: 押したパッドは、クリップで鳴っている同じパッドの音に替わる。
#[test]
fn a_pressed_pad_chokes_the_clip_like_any_hit() {
    let mut studio = kit(&[(46, 0.0, 1.0, 100)]);
    let alone = heard(&studio, &[press(&studio, 5_000, 1)], 20_000, 512);
    studio.run(&[LAUNCH]);
    for size in [512, 20_000] {
        let both = heard(&studio, &[press(&studio, 5_000, 1)], 20_000, size);
        let clip = heard(&studio, &[], 20_000, size);
        assert!(both[..5_000 * 2] == clip[..5_000 * 2], "押す前 ({size})");
        assert!(
            both[5_240 * 2..] == alone[5_240 * 2..],
            "消えたあと ({size})"
        );
    }
}

/// 続けていくつ押しても、どれも離れる: 最後のひと押しの 250 ms とリリースのあとは、無音。
#[test]
fn every_pressed_pad_is_let_go() {
    let mut studio = kit(&[]);
    studio.run(&[turn(1, ParamId::SmpLoop, BandSwitch::Enabled)]);
    let presses: Vec<LiveEvent> = (0..60).map(|n| press(&studio, n * 150, 0)).collect();
    let last = 59 * 150;
    let out = heard(&studio, &presses, 48_000, 512);
    assert!(!is_silent(&out[(last + HOLD - 100) * 2..(last + HOLD) * 2]));
    assert!(is_silent(&out[(last + HOLD + 490) * 2..]));
}

/// 離すのを待てる数 (16) を超えて押すと、いちばん古いものを、別のトラックのものでも、先に離す。鳴りっぱなしにはならない。
#[test]
fn a_press_that_finds_no_room_lets_go_of_the_oldest_on_any_track() {
    let mut studio = kit(&[]);
    studio.run(&[
        turn(1, ParamId::SmpLoop, BandSwitch::Enabled),
        Command::TrackAdd { name: "2".into() },
        Command::PadAdd {
            track: 2.into(),
            note: 60,
            asset: Some(1.into()),
            low: None,
            high: None,
            name: None,
        },
    ]);
    let other = &studio.session.project().tracks[1];
    let deed = LiveDeed::Pad {
        track: other.id,
        pad: other.pads[0].id,
        velocity: 100,
    };
    let own = press(&studio, 0, 0);
    let others = |count: usize| {
        (1..=count).map(move |n| LiveEvent {
            offset: n * 100,
            deed,
        })
    };
    let with =
        |count: usize| -> Vec<LiveEvent> { std::iter::once(own).chain(others(count)).collect() };
    let hear = |events: &[LiveEvent]| heard(&studio, events, 30_000, 512);
    // 15 個までは、どちらも 250 ms。
    assert_ne!(hear(&with(15)), hear(&others(15).collect::<Vec<_>>()));
    // 16 個めは、最初のものを、そのフレームで離す: そのあとは、ほかのトラックの音だけ。
    let alone: Vec<LiveEvent> = others(16).collect();
    let (both, alone) = (hear(&with(16)), hear(&alone));
    assert_ne!(both[..1_600 * 2], alone[..1_600 * 2]);
    assert_eq!(both[(1_600 + 490) * 2..], alone[(1_600 + 490) * 2..]);
}

/// 聞いただけのパッドは、演奏ではない: 演奏の印 ([`aoto_engine::marks`]) は、いくつ押しても、押さないときと同じ。
/// 押すところと離すところでもブロックは切れるので、起動・折り返し・停止のちょうどそのフレームに重ねる。
#[test]
fn a_pressed_pad_leaves_no_mark_of_the_performance() {
    const BEAT: usize = 24_000;
    const BLOCK: usize = 1_000;
    let beats = SongPosition::Beats;
    let mut studio = kit(&[(42, 0.0, 0.5, 100)]);
    studio.run(&[
        Command::TempoSet { bpm: 120.0 },
        Command::LoopSet {
            start: beats(0.0),
            end: beats(4.0),
        },
        Command::LoopSetEnabled { enabled: true },
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
    ]);
    let mut stopped = studio.session.clone();
    let stop = Command::TrackStop { track: 1.into() };
    stopped.dispatch(&stop).expect("stop");
    let transport = studio.session.runtime().transport();
    let asked = AskedAt {
        document: Generation::FIRST,
        starts: transport.starts(),
        seeks: transport.seeks(),
        stops: transport.stops(),
    };
    let (track, pads) = names(&studio);
    let play = |hits: &[usize]| {
        // 計画は、音を書く場所をエンジンに渡す: 鳴らすたびに作る。
        let before = studio.plan();
        let (project, runtime) = (stopped.project(), stopped.runtime());
        let assets = project.assets.iter();
        let sounds = studio
            .shelf
            .lend(assets.map(|asset| SoundKey::from(&asset.source)));
        let after = RenderPlan::with_samples(Generation::FIRST, project, runtime, &sounds, SR);
        let mut engine = Engine::playing(SR, Play::Song);
        engine.mark_played(asked);
        let (mut marks, mut sound) = (Vec::<PlayedMark>::new(), Vec::new());
        for at in (0..9 * BEAT).step_by(BLOCK) {
            // 5 拍めの途中で、止めるよう頼む。止まるのは、次の小節の頭。
            let plan = if at < 5 * BEAT { &before } else { &after };
            let inside = hits.iter().filter(|hit| (at..at + BLOCK).contains(*hit));
            let events: Vec<LiveEvent> = inside
                .map(|hit| LiveEvent {
                    offset: hit - at,
                    deed: LiveDeed::Pad {
                        track,
                        pad: pads[0],
                        velocity: 100,
                    },
                })
                .collect();
            let mut out = vec![0.0_f32; BLOCK * 2];
            engine.render_live(plan, &events, &mut out);
            marks.extend_from_slice(engine.played_marks());
            sound.extend(out.iter().map(|sample| sample.to_bits()));
        }
        (marks, sound)
    };
    let edges = [0, 4 * BEAT, 8 * BEAT];
    let hits: Vec<usize> = (0..9 * BEAT)
        .filter(|at| {
            edges.iter().any(|edge| {
                *at == *edge || at + 1 == *edge || at + HOLD == *edge || *at == edge + 777
            })
        })
        .collect();
    assert_eq!(hits.len(), 10);
    let (alone, quiet) = play(&[]);
    let (pressed, loud) = play(&hits);
    assert_ne!(quiet, loud);
    assert_eq!(pressed, alone);
    let wraps = |mark: &&PlayedMark| matches!(mark.what, Marked::Wrapped { .. });
    let sources = |mark: &&PlayedMark| matches!(mark.what, Marked::Source { .. });
    assert_eq!(alone.iter().filter(wraps).count(), 2);
    assert_eq!(alone.iter().filter(sources).count(), 2, "{alone:?}");
}

/// 弾いた鍵の印では、パッドは、そのノートを 250 ms 押したものになる。アームしていなくても鳴るので、出る。
#[test]
fn a_pad_is_jotted_down_as_its_note() {
    let mut studio = kit(&[]);
    studio.run(&[Command::TransportStart]);
    let (plan, mut engine) = (studio.plan(), Engine::new(SR));
    let (track, _) = names(&studio);
    let transport = studio.session.runtime().transport();
    engine.jot_down(JotOrder {
        when: RecordOrder {
            document: Generation::FIRST,
            starts: transport.starts(),
            seeks: transport.seeks(),
            stops: transport.stops(),
            start: Grid::None,
            stop: Grid::None,
            punch: None,
        },
        track,
        into: None,
    });
    let events = [press(&studio, 100, 0), press(&studio, 200, 1)];
    let mut out = vec![0.0; 2 * HOLD * 2];
    engine.render_live(&plan, &events, &mut out);
    let found: Vec<(u64, Jotted)> = engine
        .jots()
        .iter()
        .map(|jot| (jot.frame.get(), jot.what))
        .collect();
    let [(0, Jotted::Opened { lap: None }), (
        100,
        Jotted::Struck {
            key: first,
            pitch: 42,
            velocity: 100,
        },
    ), (
        200,
        Jotted::Struck {
            key: second,
            pitch: 46,
            velocity: 100,
        },
    ), (12_100, Jotted::Let { key: up }), (12_200, Jotted::Let { key: last })] = found[..]
    else {
        panic!("{found:?}");
    };
    assert_eq!((first, second), (up, last));
}
