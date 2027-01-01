//! 弾いた鍵の印 (`aoto_engine::jot`): 名指したトラックで鳴った鍵が、鳴った拍で、1 つも欠けずに出ること。ブロックの切り方によらないこと。

#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::{
    Beats, Bpm, Command, Generation, Grid, LaunchQuantize, MidiMessage, PunchWindow, Session,
    SongPosition, TakeEnd, Tempo, TempoChange, TempoMap,
};
use aoto_engine::jot::{Jot, JotOrder, Jotted, MAX_JOTS};
use aoto_engine::live::{LiveDeed, LiveEvent, LiveSource};
use aoto_engine::plan::RenderPlan;
use aoto_engine::record::RecordOrder;
use aoto_engine::Engine;
use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use proptest::prelude::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SR: u32 = 48_000;
/// 120 BPM、48 kHz での 1 拍。
const BEAT: usize = 24_000;
/// 50 ms。
const EARLY: usize = 2_400;

#[derive(Debug, Clone)]
enum Step {
    /// 編集か再生のコマンド。計画が届く。
    Do(Command),
    /// トラック 1 で書き取る。`into` は、重ねるシーン。
    Jot {
        into: Option<usize>,
        start: Grid,
    },
    Finish,
    Open,
    Play(LiveDeed),
}

const START: Step = Step::Do(Command::TransportStart);
const NEW: Step = Step::Jot {
    into: None,
    start: Grid::None,
};
const WAIT: Step = Step::Jot {
    into: None,
    start: Grid::Quarter,
};
const OVER: Step = Step::Jot {
    into: Some(1),
    start: Grid::None,
};

const fn midi(message: MidiMessage) -> Step {
    Step::Play(LiveDeed::Message {
        source: LiveSource(1),
        message,
    })
}

const fn on(key: u8) -> Step {
    midi(MidiMessage::NoteOn {
        channel: 0,
        key,
        velocity: key,
    })
}

const fn off(key: u8) -> Step {
    midi(MidiMessage::NoteOff { channel: 0, key })
}

const fn pedal(value: u8) -> Step {
    midi(MidiMessage::Control {
        channel: 0,
        controller: 64,
        value,
    })
}

fn arm(track: usize, armed: bool) -> Step {
    Step::Do(Command::TrackSetArm {
        track: track.into(),
        armed,
    })
}

fn launch(scene: usize) -> Step {
    Step::Do(Command::ClipLaunch {
        track: 1.into(),
        scene: scene.into(),
    })
}

fn long(beats: f64) -> Step {
    Step::Do(Command::ClipSetLength {
        track: 1.into(),
        scene: 1.into(),
        beats,
    })
}

fn at(beats: f64) -> SongPosition {
    SongPosition::Beats(beats)
}

fn looped(from: f64, to: f64) -> [Command; 2] {
    [
        Command::LoopSet {
            start: at(from),
            end: at(to),
        },
        Command::LoopSetEnabled { enabled: true },
    ]
}

/// トラックが 2 本で、1 本めをアームしてある。シーン 1 と 2 に、1 本めの空のクリップ (2 拍)。境界は 1 拍。
fn band(more: &[Command]) -> Session {
    let mut session = Session::default();
    let quantize = LaunchQuantize::Quarter;
    let mut all = vec![Command::LaunchSetQuantize { quantize }];
    for name in ["A", "B"] {
        all.push(Command::SceneAdd { name: name.into() });
        all.push(Command::TrackAdd { name: name.into() });
    }
    for scene in 1..=2 {
        let track = 1.into();
        all.push(Command::ClipSet {
            track,
            scene: scene.into(),
            name: "clip".into(),
        });
        all.push(Command::ClipSetLength {
            track,
            scene: scene.into(),
            beats: 2.0,
        });
    }
    all.push(Command::TrackSetArm {
        track: 1.into(),
        armed: true,
    });
    for command in all.iter().chain(more) {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
    session
}

/// `steps` を、それぞれのフレームで起こしながら鳴らす。返すのは、出た印と音。`jots` が偽なら、頼まない。
fn play(
    session: &Session,
    steps: &[(usize, Step)],
    frames: usize,
    sizes: &[usize],
    jots: bool,
) -> (Vec<Jot>, Vec<u32>) {
    play_over(None, session, steps, frames, sizes, jots)
}

/// [`play`] と同じだが、`tempo` があれば、曲は途中でテンポの変わるそれで進む。
fn play_over(
    tempo: Option<&Tempo>,
    session: &Session,
    steps: &[(usize, Step)],
    frames: usize,
    sizes: &[usize],
    jots: bool,
) -> (Vec<Jot>, Vec<u32>) {
    let mut session = session.clone();
    let mut generation = Generation::FIRST;
    let mut engine = Engine::new(SR);
    let plan_of = |session: &Session, generation| {
        let (project, runtime) = (session.project(), session.runtime());
        tempo.map_or_else(
            || RenderPlan::new(generation, project, runtime, SR),
            |tempo| {
                let heard = (runtime, &aoto_pcm::Samples::NONE);
                RenderPlan::with_tempo(tempo.clone(), generation, project, heard, SR)
            },
        )
    };
    let mut plan = plan_of(&session, generation);
    let is_key = |step: &Step| matches!(step, Step::Play(_));
    let mut keys = steps.iter().filter(|(_, step)| is_key(step)).peekable();
    let mut steps = steps.iter().filter(|(_, step)| !is_key(step)).peekable();
    let mut sizes = sizes.iter().cycle();
    let (mut found, mut sound) = (Vec::new(), Vec::new());
    let mut done = 0;
    while done < frames {
        while let Some((_, step)) = steps.next_if(|(frame, _)| *frame <= done) {
            match step {
                Step::Do(command) => {
                    // でたらめに選んだものは、断られてよい。
                    let _ = session.dispatch(command);
                    plan = plan_of(&session, generation);
                }
                Step::Jot { into, start } if jots => {
                    let project = session.project();
                    let track = &project.tracks[0];
                    let clip = |scene: usize| track.clips[scene - 1].as_ref().map(|own| own.id);
                    let transport = session.runtime().transport();
                    engine.jot_down(JotOrder {
                        when: RecordOrder {
                            document: generation,
                            starts: transport.starts(),
                            seeks: transport.seeks(),
                            stops: transport.stops(),
                            start: *start,
                            stop: Grid::Quarter,
                            punch: PunchWindow::of(&project.transport).map(PunchWindow::range),
                        },
                        track: track.id,
                        into: into.and_then(clip),
                    });
                }
                Step::Finish => engine.stop_jotting(),
                Step::Open => {
                    generation = generation.next();
                    plan = plan_of(&session, generation);
                }
                Step::Jot { .. } | Step::Play(_) => {}
            }
        }
        let until = steps.peek().map_or(frames, |(frame, _)| *frame);
        let len = (*sizes.next().expect("a size")).min(until - done);
        let mut events = Vec::new();
        while let Some((frame, step)) = keys.next_if(|(frame, _)| *frame < done + len) {
            if let Step::Play(deed) = step {
                let offset = frame.saturating_sub(done);
                events.push(LiveEvent {
                    offset,
                    deed: *deed,
                });
            }
        }
        let mut out = vec![0.0; len * 2];
        assert_no_alloc(|| engine.render_live(&plan, &events, &mut out));
        found.extend_from_slice(engine.jots());
        sound.extend(out.into_iter().map(f32::to_bits));
        done += len;
    }
    (found, sound)
}

/// 印を短く書いたもの: フレーム、拍、起きたこと。鍵は、高さで。
type Seen = (usize, f64, String);

fn short(jots: &[Jot]) -> Vec<Seen> {
    let mut keys = BTreeMap::new();
    let mut what = |jot: &Jot| match jot.what {
        Jotted::Opened { lap: None } => "opened".to_owned(),
        Jotted::Opened { lap: Some(lap) } => format!("opened, {} long", lap.to_f64()),
        Jotted::Turned { closed, lap: None } => format!("turned at {}", closed.to_f64()),
        Jotted::Turned {
            closed,
            lap: Some(lap),
        } => format!("turned at {}, {} long", closed.to_f64(), lap.to_f64()),
        Jotted::Closed { whole } => format!("closed{}", if whole { " whole" } else { "" }),
        Jotted::Struck {
            key,
            pitch,
            velocity,
        } => {
            keys.insert(key, pitch);
            format!("{pitch} down at {velocity}")
        }
        Jotted::Let { key } => format!("{} up", keys[&key]),
        Jotted::Early { pitch, length, .. } => format!("{pitch} early for {}", length.to_f64()),
        Jotted::Bent => "bent".to_owned(),
        Jotted::Ended(why) => format!("ended: {}", why.name()),
    };
    let one = |jot: &Jot| {
        let frame = usize::try_from(jot.frame.get()).expect("small");
        (frame, jot.at.to_f64(), what(jot))
    };
    jots.iter().map(one).collect()
}

/// どのブロックの切り方でも同じ印が出て、音は、頼まないときと 1 ビットも違わない。
#[track_caller]
fn expect(
    session: &Session,
    steps: &[(usize, Step)],
    frames: usize,
    expected: &[(usize, f64, &str)],
) {
    let mut steps = steps.to_vec();
    steps.sort_by_key(|(frame, _)| *frame);
    let (jots, sound) = play(session, &steps, frames, &[512], true);
    for sizes in [&[4_096, 3, 77][..], &[1_000]] {
        let other = play(session, &steps, frames, sizes, true);
        assert_eq!(jots, other.0, "{sizes:?}");
        assert!(sound == other.1, "{sizes:?}");
    }
    let plain = play(session, &steps, frames, &[512], false).1;
    assert!(sound == plain, "印を頼むと、音が変わる");
    let found = short(&jots);
    let found: Vec<_> = found
        .iter()
        .map(|(f, at, what)| (*f, *at, what.as_str()))
        .collect();
    assert_eq!(found, expected);
}

const HALF: usize = BEAT / 2;

#[test]
fn a_key_is_told_at_the_beat_it_sounds_and_the_end_waits_for_the_boundary() {
    let steps = [
        (0, START),
        (0, NEW),
        (HALF, on(60)),
        (BEAT, on(64)),
        (BEAT + HALF, off(60)),
        (BEAT + HALF + 1, Step::Finish),
        // 終わったフレームで押したものは、入らない。
        (2 * BEAT, on(67)),
    ];
    expect(
        &band(&[]),
        &steps,
        3 * BEAT,
        &[
            (0, 0.0, "opened"),
            (HALF, 0.5, "60 down at 60"),
            (BEAT, 1.0, "64 down at 64"),
            (BEAT + HALF, 1.5, "60 up"),
            (2 * BEAT, 2.0, "closed"),
            (2 * BEAT, 2.0, "ended: asked"),
        ],
    );
}

/// カウントインで押して、1 拍めまで押さえていた鍵は、頭から。すぐ前に押して離した鍵も、鳴った長さのまま頭から。もっと前に離した鍵は、入らない。
#[test]
fn keys_of_the_count_in_begin_at_the_first_beat() {
    let first = 4 * BEAT;
    let steps = [
        (0, START),
        (0, NEW),
        (BEAT, on(50)),
        (2 * BEAT, on(51)),
        (2 * BEAT + 100, off(51)),
        (first - EARLY - 1, on(52)),
        (first - EARLY + 1_000, off(52)),
        (first - EARLY, on(53)),
        (first - EARLY + 1_200, off(53)),
        (first - 240, on(54)),
        // 動き出すフレームで離しても、すぐ前に押したもの。
        (first, off(54)),
        (first + HALF, off(50)),
        (first + HALF, Step::Do(Command::TransportStop)),
    ];
    expect(
        &band(&[Command::CountInSet { bars: 1 }]),
        &steps,
        first + BEAT,
        &[
            (first, 0.0, "opened"),
            (first, 0.0, "53 early for 0.05"),
            (first, 0.0, "54 early for 0.01"),
            (first, 0.0, "50 down at 50"),
            (first + HALF, 0.5, "closed"),
            (first + HALF, 0.5, "ended: transport_stopped"),
        ],
    );
}

/// 始まりのすぐあとでテンポが変わるなら、すぐ前に押して離した鍵の長さは、鳴っていた時間を、変化をまたいで数えたもの。
#[test]
fn a_key_before_the_start_is_as_long_as_it_sounded_over_a_change() {
    let first = 4 * BEAT;
    // 0.025 拍 (600 フレーム) で 120 から 240 BPM、0.05 拍 (900 フレーム) で 60 BPM。
    let bpm = |own| Bpm::new(own).expect("a tempo");
    let change = |beat, own| TempoChange {
        at: Beats::from_f64(beat).expect("a beat"),
        bpm: bpm(own),
    };
    let map = TempoMap::new(bpm(120.0), vec![change(0.025, 240.0), change(0.05, 60.0)]);
    let tempo = Tempo::changing(map.expect("in order"));
    let session = band(&[Command::CountInSet { bars: 1 }]);
    let mut steps = vec![(0, START), (0, NEW)];
    // 240 フレームは 120 の中、840 は 240 まで、2,340 は 60 まで。
    for (key, frames) in [(50, 240), (51, 840), (52, 2_340)] {
        steps.extend([(first - 2_400, on(key)), (first - 2_400 + frames, off(key))]);
    }
    steps.sort_by_key(|(frame, _)| *frame);
    let want = [
        (50, 240.0 / 24_000.0),
        (51, 0.025 + 240.0 / 12_000.0),
        (52, 0.05 + 1_440.0 / 48_000.0),
    ];
    for sizes in [&[512][..], &[4_096, 3, 77]] {
        let (jots, _) = play_over(Some(&tempo), &session, &steps, first + BEAT, sizes, true);
        let early = jots.iter().filter_map(|jot| match jot.what {
            Jotted::Early { pitch, length, .. } => Some((pitch, length.to_f64())),
            _ => None,
        });
        let early: Vec<_> = early.collect();
        assert_eq!(early.len(), want.len(), "{early:?}");
        for (own, want) in early.iter().zip(want) {
            assert_eq!(own.0, want.0);
            // 1 tick は 1000 万分の 1 拍ほど。
            assert!((own.1 - want.1).abs() < 3e-7, "{own:?} {want:?}");
        }
    }
}

/// 押したフレームのうちに離した鍵も、弾き直した鍵も、鳴ったぶんは残らず出る。
#[test]
fn a_key_let_go_in_the_frame_it_was_struck_is_told_too() {
    let steps = [
        (0, START),
        (HALF, on(60)),
        (HALF, off(60)),
        (HALF, on(60)),
        (BEAT - 10, on(61)),
        (BEAT - 10, off(61)),
        // 境界の前に頼むので、始まるのは 1 拍め。
        (10, WAIT),
        (3 * HALF, on(62)),
        (3 * HALF, off(62)),
        (2 * BEAT, off(60)),
        (2 * BEAT, on(63)),
        (2 * BEAT, off(63)),
        (5 * HALF, Step::Do(Command::TransportStop)),
    ];
    expect(
        &band(&[]),
        &steps,
        3 * BEAT,
        &[
            (BEAT, 1.0, "opened"),
            (BEAT, 1.0, "61 early for 0"),
            (BEAT, 1.0, "60 down at 60"),
            (3 * HALF, 1.5, "62 down at 62"),
            (3 * HALF, 1.5, "62 up"),
            (2 * BEAT, 2.0, "60 up"),
            (2 * BEAT, 2.0, "63 down at 63"),
            (2 * BEAT, 2.0, "63 up"),
            (5 * HALF, 2.5, "closed"),
            (5 * HALF, 2.5, "ended: transport_stopped"),
        ],
    );
}

/// 境界がフレームの途中にあるテンポでも、押さえていた鍵は、境界ちょうどの拍から始まる。フレームの頭の拍 (境界の手前) ではない。
#[test]
fn a_held_key_begins_on_the_boundary_even_between_two_frames() {
    let session = band(&[Command::TempoSet { bpm: 133.7 }]);
    let steps = [(0, START), (10, WAIT), (100, on(60))];
    // 1 拍は 21,540.76 フレーム。
    expect(
        &session,
        &steps,
        BEAT,
        &[(21_540, 1.0, "opened"), (21_540, 1.0, "60 down at 60")],
    );
}

#[test]
fn a_loop_turns_and_a_held_key_goes_on() {
    let steps = [
        (0, START),
        (0, NEW),
        (3 * HALF, on(60)),
        (2 * BEAT, on(62)),
        (5 * HALF, off(60)),
        (3 * BEAT, off(62)),
        (3 * BEAT + 10, Step::Finish),
    ];
    expect(
        &band(&looped(0.0, 2.0)),
        &steps,
        5 * BEAT,
        &[
            (0, 0.0, "opened"),
            (3 * HALF, 1.5, "60 down at 60"),
            (2 * BEAT, 0.0, "turned at 2"),
            (2 * BEAT, 0.0, "62 down at 62"),
            (5 * HALF, 0.5, "60 up"),
            (3 * BEAT, 1.0, "62 up"),
            (4 * BEAT, 2.0, "closed whole"),
            (4 * BEAT, 2.0, "ended: asked"),
        ],
    );
}

#[test]
fn a_punch_cuts_a_held_key_and_takes_it_up_again() {
    let mut more = looped(0.0, 3.0).to_vec();
    more.push(Command::PunchSet {
        start: at(1.0),
        end: at(2.0),
    });
    more.push(Command::PunchSetEnabled { enabled: true });
    let steps = [
        (0, START),
        (0, NEW),
        (HALF, on(60)),
        (9 * HALF, off(60)),
        (9 * HALF, Step::Do(Command::TransportStop)),
    ];
    expect(
        &band(&more),
        &steps,
        5 * BEAT,
        &[
            (BEAT, 1.0, "opened"),
            (BEAT, 1.0, "60 down at 60"),
            (2 * BEAT, 2.0, "closed whole"),
            (4 * BEAT, 1.0, "opened"),
            (4 * BEAT, 1.0, "60 down at 60"),
            (9 * HALF, 1.5, "closed"),
            (9 * HALF, 1.5, "ended: transport_stopped"),
        ],
    );
}

/// ペダルで伸びた鍵は、ペダルが離すまで。アームを外したら、そこで離れ、あとの鍵は鳴らないので入らない。ベンドは 1 度だけ言う。
#[test]
fn a_key_lasts_as_long_as_it_sounds() {
    let bend = |value| midi(MidiMessage::Bend { channel: 0, value });
    let steps = [
        (0, START),
        (0, NEW),
        (100, pedal(127)),
        (HALF, on(60)),
        (HALF + 10, off(60)),
        (BEAT, bend(100)),
        (BEAT + 1, bend(200)),
        (3 * HALF, pedal(0)),
        (2 * BEAT, on(61)),
        (5 * HALF, arm(1, false)),
        (5 * HALF, on(62)),
        (3 * BEAT, Step::Open),
    ];
    expect(
        &band(&[]),
        &steps,
        4 * BEAT,
        &[
            (0, 0.0, "opened"),
            (HALF, 0.5, "60 down at 60"),
            (BEAT, 1.0, "bent"),
            (3 * HALF, 1.5, "60 up"),
            (2 * BEAT, 2.0, "61 down at 61"),
            (5 * HALF, 2.5, "61 up"),
            (3 * BEAT, 3.0, "closed"),
            (3 * BEAT, 3.0, "ended: document_replaced"),
        ],
    );
}

/// 重ねるときの拍は、クリップの頭から。曲のループでは戻らず、長さが変わる・頭からやり直すと、周が替わる。頼めば、すぐに終わる。
#[test]
fn an_overdub_counts_from_the_head_of_its_clip() {
    let steps = [
        (0, launch(1)),
        (HALF, OVER),
        (3 * HALF, on(60)),
        (7 * HALF, off(60)),
        (4 * BEAT, long(3.0)),
        (9 * HALF, launch(1)),
        (9 * HALF, on(61)),
        (11 * HALF, Step::Finish),
    ];
    expect(
        &band(&looped(0.0, 3.0)),
        &steps,
        6 * BEAT,
        &[
            (HALF, 0.5, "opened, 2 long"),
            (3 * HALF, 1.5, "60 down at 60"),
            (7 * HALF, 3.5, "60 up"),
            (4 * BEAT, 4.0, "turned at 4, 3 long"),
            (9 * HALF, 4.5, "61 down at 61"),
            (5 * BEAT, 0.0, "turned at 5, 3 long"),
            (11 * HALF, 0.5, "closed"),
            (11 * HALF, 0.5, "ended: asked"),
        ],
    );
}

/// 重ねるのは、そのクリップが鳴り始めてから、鳴りやむまで。ほかのクリップが鳴っているあいだは、待つ。
#[test]
fn an_overdub_waits_for_its_clip_and_leaves_with_it() {
    let steps = [
        (0, launch(2)),
        (0, OVER),
        (100, on(60)),
        (100, launch(1)),
        (BEAT + 100, launch(2)),
        (5 * HALF, on(62)),
    ];
    expect(
        &band(&[]),
        &steps,
        3 * BEAT,
        &[
            (BEAT, 0.0, "opened, 2 long"),
            (BEAT, 0.0, "60 down at 60"),
            (2 * BEAT, 1.0, "closed"),
            (2 * BEAT, 1.0, "ended: clip_left"),
        ],
    );
}

/// 曲が止まったまま終えたら、何も始まっていない。
#[test]
fn a_recording_that_never_began_ends_at_once() {
    for jot in [NEW, OVER] {
        let steps = [(0, jot), (10, on(60)), (1_000, Step::Finish)];
        expect(&band(&[]), &steps, 2_000, &[(1_000, 0.0, "ended: asked")]);
    }
}

/// 置き場が足りなくなったら、最後の 1 つは終わりの印。黙って落とさない。
#[test]
fn more_than_fits_ends_with_a_word() {
    let session = band(&[]);
    let mut steps = vec![(0, START), (0, NEW)];
    for at in 0..MAX_JOTS {
        steps.push((at * 2, on(60)));
        steps.push((at * 2 + 1, off(60)));
    }
    let (jots, _) = play(&session, &steps, MAX_JOTS * 2, &[MAX_JOTS * 2], true);
    assert_eq!(jots.len(), MAX_JOTS);
    let last = jots.last().map(|jot| jot.what);
    assert_eq!(last, Some(Jotted::Ended(TakeEnd::Crowded)));
}

/// 半分は、境界や、ほかのものと同じフレームに重なる。
fn any_frame() -> impl Strategy<Value = usize> {
    prop_oneof![0..4 * BEAT, (0..16_usize).prop_map(|at| at * BEAT / 4)]
}

fn any_step() -> impl Strategy<Value = Step> {
    let key = 60..64_u8;
    prop_oneof![
        8 => key.clone().prop_map(on),
        8 => key.prop_map(off),
        1 => any::<bool>().prop_map(|down| pedal(if down { 127 } else { 0 })),
        1 => Just(Step::Play(LiveDeed::ReleaseAll)),
        1 => (1..3_usize, any::<bool>()).prop_map(|(track, armed)| arm(track, armed)),
        2 => (1..3_usize).prop_map(launch),
        1 => Just(START),
        1 => Just(Step::Do(Command::TransportStop)),
        1 => (0..6_u32).prop_map(|to| Step::Do(Command::TransportSeek { position: at(f64::from(to) / 2.0) })),
        1 => (1..7_u32).prop_map(|beats| long(f64::from(beats) / 2.0)),
        1 => (60..400_u32).prop_map(|bpm| Step::Do(Command::TempoSet { bpm: f64::from(bpm) })),
        1 => any::<bool>().prop_map(|enabled| Step::Do(Command::LoopSetEnabled { enabled })),
        1 => any::<bool>().prop_map(|enabled| Step::Do(Command::PunchSetEnabled { enabled })),
        2 => (any::<bool>(), any::<bool>()).prop_map(|(over, waits)| Step::Jot {
            into: over.then_some(1),
            start: if waits { Grid::Quarter } else { Grid::None },
        }),
        1 => Just(Step::Finish),
        1 => Just(Step::Open),
    ]
}

/// 印だけを読んで、つじつまを確かめる。頼み直したら、前の頼みは印なしで忘れられるので、始まりからやり直す。
#[derive(Default)]
struct Told {
    open: bool,
    ended: bool,
    held: BTreeMap<u64, u8>,
    last: Option<(u64, f64)>,
}

impl Told {
    fn hear(&mut self, jot: &Jot) {
        assert!(!self.ended, "終わりのあとに {jot:?}");
        let now = (jot.frame.get(), jot.at.to_f64());
        if let Some(last) = self.last {
            assert!(last.0 <= now.0, "{jot:?}");
            let on = matches!(jot.what, Jotted::Opened { .. } | Jotted::Turned { .. });
            assert!(
                on || !self.open || last.1 <= now.1,
                "{last:?} のあとに {jot:?}"
            );
        }
        self.last = Some(now);
        match jot.what {
            Jotted::Opened { .. } => {
                assert!(!std::mem::replace(&mut self.open, true), "{jot:?}");
            }
            Jotted::Closed { .. } => {
                assert!(std::mem::take(&mut self.open), "{jot:?}");
                self.held.clear();
            }
            Jotted::Struck { key, pitch, .. } => {
                assert!(
                    self.open && self.held.insert(key, pitch).is_none(),
                    "{jot:?}"
                );
            }
            Jotted::Let { key } => assert!(self.held.remove(&key).is_some(), "{jot:?}"),
            Jotted::Turned { .. } | Jotted::Early { .. } | Jotted::Bent => {
                assert!(self.open, "{jot:?}");
            }
            Jotted::Ended(_) => self.ended = true,
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// どんな順の鍵と操作でも、印は、ブロックの切り方によらず、つじつまが合い、音を変えない。
    #[test]
    fn the_marks_do_not_depend_on_the_blocks(
        steps in prop::collection::vec((any_frame(), any_step()), 1..40),
        sizes in prop::collection::vec(1..5_000_usize, 1..5),
    ) {
        let mut more = looped(0.5, 2.0).to_vec();
        more.push(Command::PunchSet { start: at(1.0), end: at(1.5) });
        let session = band(&more);
        let mut steps = steps;
        steps.extend([(0, START), (0, NEW)]);
        steps.sort_by_key(|(frame, _)| *frame);
        // 頼みは 1 度だけにする: はじめのものを残す。
        let mut asked = false;
        steps.retain(|(_, step)| !matches!(step, Step::Jot { .. }) || !std::mem::replace(&mut asked, true));
        let frames = 4 * BEAT + 1_000;
        let (jots, sound) = play(&session, &steps, frames, &[512], true);
        let other = play(&session, &steps, frames, &sizes, true);
        prop_assert_eq!(&jots, &other.0);
        prop_assert!(sound == other.1);
        prop_assert!(sound == play(&session, &steps, frames, &sizes, false).1);
        let mut told = Told::default();
        for jot in &jots {
            told.hear(jot);
        }
    }

    /// トラックがオフでも、途中で切り替えても、弾いた音は同じに録れる。
    #[test]
    fn a_track_that_is_off_is_recorded_all_the_same(
        keys in prop::collection::vec((any_frame(), 60..64_u8, any::<bool>()), 1..20),
        switches in prop::collection::vec(any_frame(), 0..6),
        first in any::<bool>(),
    ) {
        let set = |off| Command::TrackSetOff { track: 1.into(), off };
        let mut steps = vec![(0, START), (0, NEW)];
        steps.extend(keys.iter().map(|(frame, key, down)| (*frame, if *down { on(*key) } else { off(*key) })));
        steps.sort_by_key(|(frame, _)| *frame);
        let frames = 4 * BEAT + 1_000;
        let session = band(&[]);
        let whole = play(&session, &steps, frames, &[512], true).0;
        let mut switches = switches;
        switches.sort_unstable();
        steps.extend(switches.into_iter().zip([!first, first].into_iter().cycle()).map(|(frame, off)| (frame, Step::Do(set(off)))));
        steps.sort_by_key(|(frame, _)| *frame);
        let base = band(&[set(first)]);
        prop_assert_eq!(play(&base, &steps, frames, &[512], true).0, whole);
    }
}
