//! バウンス (`Request::Bounce`): 新しいトラックが、もとのトラックと同じ音を出すこと、1 段で戻ること、断り方、何も残さないこと。

#![cfg(test)]

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{gather, App, BounceError, Error, Stopped, Work, Worker, SAMPLE_BUDGET_BYTES};
use aoto_core::{
    Command, CommandError, DeviceKind, EnvelopePoint, EnvelopeTarget, Instrument, Launch,
    LaunchQuantize, LfoRate, LfoShape, MixParam, ParamId, ParamValue, PointShape, Project, Runtime,
    Session, TrackRef,
};
use aoto_engine::{render_extent, Export, Extent, Piece, Play};
use aoto_ipc::{BounceOrder, BounceReport, BounceWhat, Expected, Request, View};

const SR: u32 = 48_000;
const KICK: usize = 1;
const SOURCE: usize = 2;
const RETURN: usize = 3;
const GROUP: usize = 4;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-bounces-{}-{own}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }

    fn app(&self, session: Session) -> App {
        App::with_recovery(session, &self.0.join("recovery"), |_| {})
    }

    /// 音声ファイルと、書きかけの数。
    fn sounds(&self) -> usize {
        let folders = std::fs::read_dir(self.0.join("recovery")).expect("list");
        let folders = folders.flatten();
        let folders = folders.filter(|own| own.path().extension() == Some("assets".as_ref()));
        let inside = folders.flat_map(|own| std::fs::read_dir(own.path()).expect("list").flatten());
        inside
            .filter(|own| own.file_name().to_string_lossy().contains(".wav"))
            .count()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(session: &mut Session, commands: impl IntoIterator<Item = Command>) {
    for command in commands {
        let done = session.dispatch(&command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn mix(track: usize, param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param,
        value,
    }
}

fn arrange(track: usize, start: f64, length: f64) -> Command {
    Command::ArrangeAdd {
        track: track.into(),
        scene: 1.into(),
        start: start.into(),
        length: Some(length),
    }
}

fn insert(track: usize, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track: track.into(),
        position,
        kind,
        chain: None,
    }
}

/// キックと、それを鍵にして下がるベース。ベースには、先を読むリミッターと長い残響があり、デバイスのあるグループの中にいて、残響のリターンへ送り、
/// パンを LFO が揺らす。曲では、ベースは 2 拍めから 9 拍めまで、キックは頭から 16 拍。
fn band() -> Session {
    let mut session = Session::default();
    let named = str::to_owned;
    let source = SOURCE.into();
    run(
        &mut session,
        [
            Command::TempoSet { bpm: 137.0 },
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
                name: named("Group"),
            },
            Command::TrackSetOutput {
                track: source,
                group: Some(GROUP.into()),
            },
            Command::SendSet {
                track: source,
                to: RETURN.into(),
                level_db: -7.0,
            },
            mix(SOURCE, MixParam::VolumeDb, -4.5),
            mix(SOURCE, MixParam::Pan, 0.3),
        ],
    );
    for (track, length, beats) in [(KICK, 0.2, 1.0), (SOURCE, 1.3, 2.0)] {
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
                    length,
                    velocity: 110,
                },
            ],
        );
    }
    let next = session.project().tracks[SOURCE - 1].devices.len() + 1;
    run(
        &mut session,
        [
            insert(SOURCE, next, DeviceKind::Reverb),
            insert(SOURCE, next + 1, DeviceKind::Compressor),
            insert(SOURCE, next + 2, DeviceKind::Limiter),
            insert(RETURN, 1, DeviceKind::Reverb),
            insert(GROUP, 1, DeviceKind::Saturator),
            Command::DeviceSetParam {
                track: SOURCE.into(),
                device: (next + 1).into(),
                param: ParamId::CompThresholdDb,
                value: ParamValue::Number(-40.0),
            },
            Command::DeviceSetKey {
                track: SOURCE.into(),
                device: (next + 1).into(),
                source: Some(KICK.into()),
            },
            Command::LfoAdd {
                track: source,
                shape: LfoShape::Triangle,
                rate: LfoRate::Beats(3.0),
            },
            Command::LfoSetPhase {
                track: source,
                lfo: 1.into(),
                phase: 0.2,
            },
            Command::LfoSetDepth {
                track: source,
                lfo: 1.into(),
                target: EnvelopeTarget::TrackMix {
                    param: MixParam::Pan,
                },
                depth: 0.25,
            },
            arrange(KICK, 0.0, 16.0),
            arrange(SOURCE, 2.0, 7.0),
        ],
    );
    session
}

fn order(what: BounceWhat) -> BounceOrder {
    BounceOrder {
        track: SOURCE.into(),
        what,
        replace: false,
        sample_rate: Some(SR),
    }
}

const fn asked(order: BounceOrder) -> Request {
    Request::Bounce {
        order,
        expected: Expected::NOTHING,
    }
}

fn turns(turns: u16, settled: bool) -> BounceWhat {
    BounceWhat::Clip {
        scene: 1.into(),
        turns,
        settled,
    }
}

fn bounce(app: &mut App, order: BounceOrder) -> (View, BounceReport) {
    let view = app.execute(&asked(order));
    let view = view.unwrap_or_else(|error| panic!("{order:?}: {error}"));
    let report = view.bounced.clone().expect("a report");
    (view, *report)
}

fn refused(session: Session, order: BounceOrder) -> Error {
    let folder = Folder::new();
    let mut app = folder.app(session);
    let before = app.view().project;
    let Err(error) = app.execute(&asked(order)) else {
        panic!("{order:?} went through")
    };
    assert_eq!(app.view().project, before, "{order:?}");
    assert_eq!(folder.sounds(), 0, "{order:?}");
    error
}

/// 比べる音。
struct Sound {
    mix: Vec<f32>,
    /// 頼んだトラックの、チェーンを出た音 (0 の符号は見ない)。
    chain: Vec<f32>,
}

/// いまのプロジェクトの音。`scene` があれば、それを頭から起動したもの。なければ、曲。`track` は番号。
fn heard(app: &App, track: usize, scene: Option<usize>, frames: usize) -> Sound {
    let view = app.view();
    let project = &view.project;
    let folder = view.asset_folder.as_deref().map(Path::new);
    let sounds = gather(project, folder, SAMPLE_BUDGET_BYTES);
    let export = Export {
        samples: sounds.samples(),
        play: scene.map_or(Play::Song, |_| Play::Launched),
        stems: true,
        ..Export::PLAIN
    };
    // `track` の番号の音 (`None` なら、ミックス)。
    let render = |project: &Project, wanted: Option<usize>| {
        let runtime = scene.map_or_else(Runtime::default, |scene| {
            Runtime::launching(project, &[Launch::Scene(scene.into())]).expect("the scene")
        });
        let mut own = Vec::with_capacity(frames * 2);
        let extent = Extent::whole(frames);
        let Ok(_) = render_extent(project, &runtime, SR, extent, export, |piece| {
            match piece {
                Piece::Heard(samples) if wanted.is_none() => own.extend_from_slice(samples),
                Piece::Stem { index, samples } if wanted == Some(index) => {
                    own.extend(samples.iter().map(|x| x + 0.0));
                }
                _ => {}
            }
            Ok::<_, Infallible>(())
        });
        own
    };
    let id = project.tracks[track - 1].id;
    let alone = project.up_to_chain(id);
    let at = alone.tracks.iter().position(|own| own.id == id);
    Sound {
        mix: render(project, None),
        chain: render(&alone, at),
    }
}

/// `after` の、足したトラックのチェーンを出た音は、もとのトラックのものと 1 ビットも違わない。ミックスも、丸めのほかは違わない: エンジンの中は f64 で、
/// 書いた音は f32 なので、最後の桁が動く。足す順も、トラックの並びで変わる。
fn assert_same(name: &str, before: &Sound, after: &Sound) {
    let bits = |own: &Sound| own.chain.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    let (one, other) = (bits(before), bits(after));
    let first = one.iter().zip(&other).position(|(a, b)| a != b);
    assert_eq!(
        (first.map(|at| at / 2), one.len()),
        (None, other.len()),
        "{name}"
    );
    let (gap, at) = worst(&before.mix, &after.mix);
    assert!(gap < 5e-7, "{name}: {gap} at {at}");
    assert!(before.chain.iter().any(|x| x.abs() > 0.05), "{name}");
}

/// いちばん大きい違いと、そのフレーム。
fn worst(one: &[f32], other: &[f32]) -> (f32, usize) {
    assert_eq!(one.len(), other.len());
    let gaps = one.iter().zip(other).map(|(a, b)| (a - b).abs()).zip(0..);
    let (gap, at) = gaps.fold(
        (0.0, 0),
        |most, own| if own.0 > most.0 { own } else { most },
    );
    (gap, at / 2)
}

fn frames(beats: f64) -> usize {
    (beats * 60.0 / 137.0 * f64::from(SR)) as usize
}

#[test]
fn the_song_with_the_bounce_sounds_like_the_song_with_the_track() {
    for replace in [false, true] {
        let folder = Folder::new();
        let mut app = folder.app(band());
        let length = frames(40.0);
        let before = heard(&app, SOURCE, None, length);
        let (view, report) = bounce(
            &mut app,
            BounceOrder {
                replace,
                ..order(BounceWhat::Song)
            },
        );
        assert_eq!(view.project.tracks.len(), if replace { 4 } else { 5 });
        let own = view.project.tracks.len();
        assert_eq!(view.project.tracks[own - 1].id, report.track);
        let after = heard(&app, own, None, length);
        assert_same(&format!("replace: {replace}"), &before, &after);
    }
}

/// スロットのクリップ。1 周めは、無音から鳴らした 1 周め。`settled` は、余韻の重なった周。
#[test]
fn a_bounced_clip_sounds_like_its_turns() {
    // 線は、終わりをまたいで下がる。センドの線は、途中から始まる。
    let mut session = band();
    let line = |target, points: &[(f64, f32)]| Command::EnvelopeSet {
        track: SOURCE.into(),
        scene: 1.into(),
        target,
        points: points
            .iter()
            .map(|&(beat, value)| EnvelopePoint {
                beat,
                value: ParamValue::Number(value),
                shape: PointShape::Linear,
            })
            .collect(),
    };
    let volume = EnvelopeTarget::TrackMix {
        param: MixParam::VolumeDb,
    };
    let send = EnvelopeTarget::SendLevel { to: RETURN.into() };
    run(
        &mut session,
        [
            line(volume, &[(0.0, 0.0), (0.5, -3.0), (3.0, -20.0)]),
            line(send, &[(0.5, -30.0), (1.5, 0.0)]),
        ],
    );
    let folder = Folder::new();
    let mut app = folder.app(session);
    let three = frames(6.0);
    let before = heard(&app, SOURCE, Some(1), three);
    let (view, report) = bounce(&mut app, order(turns(3, false)));
    assert_eq!(report.scene, Some(view.project.scenes[0].id));
    let own = view.project.tracks.len();
    let clip = view.project.tracks[own - 1].clips[0]
        .as_ref()
        .expect("clip");
    assert_eq!((clip.length_beats, clip.envelopes.len()), (6.0, 2));
    assert_same("3 turns", &before, &heard(&app, own, Some(1), three));

    // 3 周めだけ。前の 2 周の余韻が入っているので、1 周めとは違う。
    app.execute(&Request::from(Command::Undo)).expect("undo");
    let (_, settled) = bounce(&mut app, order(turns(3, true)));
    assert_eq!(settled.frames, frames(2.0) as u64 + u64::from(SR / 100));
    let lap = frames(2.0);
    let after = heard(&app, own, Some(1), lap);
    let from = frames(4.0);
    // 3 周めの頭は、フレームの途中。1 フレームまでのずれを許す。
    let near = |shift: usize| {
        let there = &before.chain[(from + shift) * 2..][..(lap - 2) * 2];
        worst(there, &after.chain[..(lap - 2) * 2]).0
    };
    assert!(near(0).min(near(1)) < 1e-6, "{} {}", near(0), near(1));
    assert!(worst(&before.chain[..lap * 2], &after.chain).0 > 0.001);
}
