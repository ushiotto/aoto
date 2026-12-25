//! いまの音源 (`Engine::render` の中の saw / kick / hat) と、状態を持つ移植 (`synth::legacy`) が
//! 同じ音を出すことを確かめる。
//!
//! 比べるのはテンポが変わらない再生。発音するフレームとノートの長さは、エンジンと同じ時計
//! (`aoto_engine::timeline` のイベント) から求めて移植に渡す。ノートはフレームちょうどで始まるので、端数は 0。
//!
//! - saw と kick は、どのノートでも 1 サンプルずつ一致する ([`TOLERANCE`] 以内)。
//! - hat も、1 サンプルずつ一致する ([`TOLERANCE`] 以内)。例外は、鳴っている hat の矩形波 (6 本のどれか) の段差が
//!   フレームの頭ちょうどに来たサンプルだけ ([`on_a_square_edge`]): 発音からの経過が、その矩形波の周期の整数倍か
//!   半整数倍になるフレーム。エンジンは位相を `経過時間 × 周波数` で求め、移植は 1 フレームずつ足し込むので、
//!   位相がちょうど 0 か 0.5 のところでは、丸めの向きで `位相 < 0.5` の答え (符号) が分かれる。
//!   ノートがフレームちょうどで始まるので、矩形波の周波数がサンプルレートと整数比になる高さ
//!   (ノート 60 とそのオクターブ) では、これが周期的に起きる。それ以外のサンプルの違いは、1 つでも落とす。
//!   エンジンを移植に切り替えると、その高さの hat の音の指紋は、段差ちょうどのサンプルのぶんだけ変わる (#26)。
//! - hat の音量は、ブロックごとに一致する ([`HAT_LEVEL_DB`] 以内)。
//!
//! 落ちたら: `synth::legacy` の定数や式が `lib.rs` とずれている。音を意図して変えたのなら、
//! 変えたほうに合わせてもう一方も直す。

#![cfg(test)]

use aoto_core::{
    Bpm, Command, FrameRange, Generation, Instrument, Launch, ParamId, Project, Runtime,
    SampleFrame, SampleRate, Session,
};
use aoto_engine::synth::legacy::{LegacyHat, LegacyKick, LegacySaw, HAT_PARTIALS, RELEASE_SECONDS};
use aoto_engine::synth::noise::white;
use aoto_engine::synth::{EventQueue, NoteKey, NoteOn, SynthEvent, Voice, VoicePool};
use aoto_engine::timeline::{EventBuffer, EventKind, Playback, Timeline};
use aoto_engine::Engine;

const SR: u32 = 48_000;

/// saw と kick の、1 サンプルあたりの差の上限。出力は 32-bit float (1 の近くで 6e-8 刻み) なので、
/// その数倍までを同じとみなす。
const TOLERANCE: f64 = 2e-6;
/// 位相 (周期の何倍か) が、0 か 0.5 からこれ以内なら「段差ちょうど」とみなす。足し込みの誤差
/// (数十万フレームで 1e-10 ほど) より大きく、段差でないフレームがたまたま入るには小さすぎる幅。
const EDGE_PHASE: f64 = 1e-9;
/// hat の、ブロック (2048 フレーム) ごとの RMS の差の上限 (dB)。
const HAT_LEVEL_DB: f64 = 0.5;

/// まだ ID のないノート (pitch、start、length、velocity)。ID はコマンドが振る。
type NoteSpec = (u8, f64, f64, u8);

fn project(instrument: Instrument, tempo: f64, length_beats: f64, notes: &[NoteSpec]) -> Project {
    let (track, scene) = (1.into(), 1.into());
    let mut commands = vec![
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::SceneAdd {
            name: "S".to_owned(),
        },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "C".to_owned(),
        },
        Command::ClipSetLength {
            track,
            scene,
            beats: length_beats,
        },
        Command::tune(track, ParamId::Instrument, instrument),
        Command::TempoSet { bpm: tempo },
    ];
    commands.extend(
        notes
            .iter()
            .map(|&(pitch, start, length, velocity)| Command::NoteAdd {
                track,
                scene,
                pitch,
                start,
                length,
                velocity,
            }),
    );
    let mut session = Session::default();
    for command in &commands {
        session
            .dispatch(command)
            .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    }
    session.project().clone()
}

fn stateless(project: &Project, frames: usize) -> Vec<f64> {
    let mut out = vec![0.0f32; frames * 2];
    let playing = Runtime::launching(project, &[Launch::Scene(1.into())]).expect("launch");
    Engine::new(SR).render_project(Generation::FIRST, project, &playing, &mut out);
    out.as_chunks::<2>()
        .0
        .iter()
        .map(|frame| f64::from(frame[0]))
        .collect()
}

/// エンジンと同じ時計 (`aoto_engine::timeline`) で、ノートが鳴り始めるフレームと長さを求める。
fn note_ons(project: &Project, frames: usize) -> Vec<(u64, SynthEvent)> {
    let clip = project.tracks[0].clips[0].as_ref().expect("clip");
    let timeline = Timeline::new(
        SampleRate::new(SR).expect("rate"),
        Bpm::new(project.tempo).expect("tempo"),
    );
    let playback = Playback::looping(clip);
    let mut buffer = EventBuffer::new();
    let mut events = Vec::new();
    let mut start = SampleFrame::ZERO;
    let end = SampleFrame::new(frames as u64);
    while start < end {
        let rest = FrameRange::new(start, end).expect("range");
        start = buffer.fill(&timeline, &playback, rest).end();
        for event in buffer.events() {
            let EventKind::On { until } = event.kind else {
                continue;
            };
            let note = &clip.notes[event.note];
            let key = NoteKey {
                channel: 0,
                id: u32::try_from(event.note).expect("index"),
            };
            let gate = until.frames_since(event.frame).expect("off after on");
            let note = NoteOn {
                pitch: f64::from(note.pitch),
                velocity: f64::from(note.velocity) / 127.0,
                seed: event.note as u64,
                sub_frame: 0.0,
                gate_seconds: Some(gate as f64 / f64::from(SR)),
            };
            events.push((event.frame.get(), SynthEvent::NoteOn { key, note }));
        }
    }
    events
}

fn stateful<V: Voice<Params = ()>>(
    project: &Project,
    frames: usize,
    make: impl FnMut() -> V,
) -> Vec<f64> {
    let events = note_ons(project, frames);
    let mut queue = EventQueue::new(events.len());
    for (frame, event) in events {
        queue.push(frame, event).expect("room");
    }
    let mut pool = VoicePool::new(64, make);
    let mut out = vec![0.0; frames];
    pool.process(&mut queue, &mut (), &mut out, |(), _, _| {});
    assert_eq!(
        pool.steals(),
        0,
        "the pool must be large enough for this clip"
    );
    out
}

/// 0 以上の値の整数部分。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "テストの中で、0 以上の小さい値 (フレーム数や bin の番号) にだけ使う"
)]
fn whole(x: f64) -> usize {
    x as usize
}

/// 差が [`TOLERANCE`] を超えたサンプルの数と、いちばん大きい差。
struct Difference {
    max: f64,
    over: usize,
    frames: usize,
}

fn block_rms(x: &[f64]) -> Vec<f64> {
    x.chunks(2048)
        .map(|b| (b.iter().map(|v| v * v).sum::<f64>() / b.len() as f64).sqrt())
        .collect()
}

/// 種から決まるノートの並び。`on_grid` なら 16 分音符の格子に乗せる。
fn random_notes(seed: u64, count: usize, length_beats: f64, on_grid: bool) -> Vec<NoteSpec> {
    let unit = |n: u64| f64::midpoint(white(n, seed), 1.0);
    let byte = |x: f64| u8::try_from(whole(x)).expect("0..=255");
    (0..count as u64)
        .map(|i| {
            let (start, length) = if on_grid {
                (
                    (unit(i * 4) * length_beats * 4.0).floor() / 4.0,
                    (unit(i * 4 + 1) * 8.0).ceil() / 4.0,
                )
            } else {
                (
                    unit(i * 4) * length_beats * 0.999,
                    0.02 + unit(i * 4 + 1) * 2.0,
                )
            };
            (
                24 + byte(unit(i * 4 + 2) * 84.0),
                start,
                length,
                1 + byte(unit(i * 4 + 3) * 126.0),
            )
        })
        .collect()
}

/// 174 は格子がフレームの境目に乗らないテンポ、120 は乗るテンポ、999 は上限 (ノートがとても短い)。
const TEMPOS: [f64; 4] = [174.0, 120.0, 97.3, 999.0];
const CLIP_BEATS: f64 = 4.0;

/// テンポごとに、24 個のノート (和音、5 ms より短いノート、クリップの終わりで切れるノートを含む) を
/// 2 周半鳴らして比べる。`check` には (プロジェクト, いまのエンジンの出力, 移植の出力) が渡る。
fn for_each_case<V: Voice<Params = ()>>(
    instrument: Instrument,
    on_grid: bool,
    make: impl Fn() -> V + Copy,
    mut check: impl FnMut(&Project, &[f64], &[f64]),
) {
    for (case, tempo) in TEMPOS.into_iter().enumerate() {
        let notes = random_notes(case as u64 + 1, 24, CLIP_BEATS, on_grid);
        let project = project(instrument, tempo, CLIP_BEATS, &notes);
        let frames = whole(CLIP_BEATS * 2.5 * 60.0 / tempo * f64::from(SR));
        let expected = stateless(&project, frames);
        let peak = expected.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        assert!(peak > 0.05, "{instrument:?} at {tempo} BPM is silent");
        check(&project, &expected, &stateful(&project, frames, make));
    }
}

fn difference<V: Voice<Params = ()>>(
    instrument: Instrument,
    on_grid: bool,
    make: impl Fn() -> V + Copy,
) -> Difference {
    let mut total = Difference {
        max: 0.0,
        over: 0,
        frames: 0,
    };
    for_each_case(instrument, on_grid, make, |_, expected, actual| {
        for (x, y) in expected.iter().zip(actual) {
            let diff = (x - y).abs();
            total.max = total.max.max(diff);
            total.over += usize::from(diff > TOLERANCE);
        }
        total.frames += expected.len();
    });
    total
}

#[test]
fn saw_matches_the_stateless_engine_sample_by_sample() {
    for on_grid in [false, true] {
        let d = difference(Instrument::Saw, on_grid, || LegacySaw::new(f64::from(SR)));
        println!("saw on_grid={on_grid}: max difference {:e}", d.max);
        assert!(
            d.max <= TOLERANCE,
            "LegacySaw differs from Engine::render by {:e} (on_grid={on_grid})",
            d.max
        );
    }
}

#[test]
fn kick_matches_the_stateless_engine_sample_by_sample() {
    for on_grid in [false, true] {
        let d = difference(Instrument::Kick, on_grid, || LegacyKick::new(f64::from(SR)));
        println!("kick on_grid={on_grid}: max difference {:e}", d.max);
        assert!(
            d.max <= TOLERANCE,
            "LegacyKick differs from Engine::render by {:e} (on_grid={on_grid})",
            d.max
        );
    }
}

/// `frame` が、そこで鳴っている hat のどれかの矩形波の段差ちょうどにあるか: 発音からの経過フレームが、
/// 6 本の矩形波のどれかの周期の整数倍か半整数倍 (位相が 0 か 0.5) になっている。
/// `sounding` は (発音のフレーム, 消音のフレーム, ノートの高さ)。
fn on_a_square_edge(sounding: &[(u64, u64, f64)], frame: u64) -> bool {
    sounding
        .iter()
        .filter(|(on, off, _)| (*on..*off).contains(&frame))
        .any(|(on, _, pitch)| {
            let scale = ((pitch - 60.0) / 12.0).exp2();
            let seconds = (frame - on) as f64 / f64::from(SR);
            HAT_PARTIALS.iter().any(|partial| {
                let half_periods = seconds * partial * scale * 2.0;
                (half_periods - half_periods.round()).abs() <= EDGE_PHASE * 2.0
            })
        })
}

#[test]
fn hat_matches_the_stateless_engine_except_exactly_on_square_edges() {
    for on_grid in [false, true] {
        let (mut edges, mut frames, mut max) = (0usize, 0usize, 0.0f64);
        for_each_case(
            Instrument::Hat,
            on_grid,
            || LegacyHat::new(f64::from(SR)),
            |project, expected, actual| {
                let sounding: Vec<(u64, u64, f64)> = note_ons(project, expected.len())
                    .into_iter()
                    .map(|(frame, event)| {
                        let SynthEvent::NoteOn { note, .. } = event else {
                            panic!("note_ons は発音だけを返す");
                        };
                        let gate = note.gate_seconds.expect("gate") * f64::from(SR);
                        (frame, frame + whole(gate.round()) as u64, note.pitch)
                    })
                    .collect();
                for (frame, (x, y)) in (0u64..).zip(expected.iter().zip(actual)) {
                    let diff = (x - y).abs();
                    if diff <= TOLERANCE {
                        continue;
                    }
                    assert!(
                        on_a_square_edge(&sounding, frame),
                        "LegacyHat differs from Engine::render by {diff:e} at frame {frame} \
                         ({} BPM, on_grid={on_grid}), which is not on a square-wave edge of any sounding note. \
                         Only frames where a partial's phase is exactly 0 or 0.5 may differ (the sign tie); \
                         fix synth::legacy or lib.rs so they agree again instead of widening this test",
                        project.tempo
                    );
                    edges += 1;
                    max = max.max(diff);
                }
                frames += expected.len();
            },
        );
        println!(
            "hat on_grid={on_grid}: {edges} of {frames} samples differ, all exactly on a square edge (max {max:e})"
        );
    }
}

#[test]
fn hat_keeps_its_level() {
    let mut worst = 0.0f64;
    for_each_case(
        Instrument::Hat,
        true,
        || LegacyHat::new(f64::from(SR)),
        |project, expected, actual| {
            let tempo = project.tempo;
            for (block, (x, y)) in block_rms(expected)
                .iter()
                .zip(block_rms(actual))
                .enumerate()
            {
                if *x < 1e-3 {
                    continue;
                }
                let db = (20.0 * (y / x).log10()).abs();
                worst = worst.max(db);
                assert!(
                    db <= HAT_LEVEL_DB,
                    "LegacyHat block {block} at {tempo} BPM is {db} dB away from Engine::render"
                );
            }
        },
    );
    println!("hat on grid: block RMS within {worst} dB");
}

/// 長さを渡さずに鳴らした発音は、離してから `RELEASE_SECONDS` で鳴り終わる。
fn fades_after_note_off<V: Voice<Params = ()>>(mut voice: V) {
    let release_frames = whole((RELEASE_SECONDS * f64::from(SR)).ceil());
    voice.note_on(&NoteOn::new(57.0, 1.0), None);
    let held: Vec<f64> = (0..4800).map(|_| voice.tick(&())).collect();
    assert!(voice.is_active());
    assert!(held.iter().any(|x| x.abs() > 0.01));
    voice.note_off();
    let tail: Vec<f64> = (0..=release_frames).map(|_| voice.tick(&())).collect();
    assert!(!voice.is_active(), "still sounding after the release time");
    assert!(tail[..release_frames / 2].iter().any(|x| *x != 0.0));
    assert_eq!(voice.tick(&()), 0.0);
}

#[test]
fn a_note_without_a_known_length_fades_out_after_note_off() {
    fades_after_note_off(LegacySaw::new(f64::from(SR)));
    fades_after_note_off(LegacyKick::new(f64::from(SR)));
    fades_after_note_off(LegacyHat::new(f64::from(SR)));
}
