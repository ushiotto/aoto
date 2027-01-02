//! バウンス (`Request::Bounce`): 新しいトラックが、もとのトラックと同じ音を出すこと、1 段で戻ること、断り方、何も残さないこと。

#![cfg(test)]

use std::convert::Infallible;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};

use aoto_app::{gather, App, BounceError, Error, Stopped, Work, SAMPLE_BUDGET_BYTES};
use aoto_core::{
    AssetSource, ClipContent, ClipId, ClipRef, Command, DeviceKind, EnvelopePoint, EnvelopeTarget,
    EnvelopeTargetRef, FollowDeed, FollowUnit, Host, Identity, Instrument, Launch, LaunchMode,
    LaunchQuantize, LfoRate, LfoShape, LineHomeRef, MixParam, ParamId, ParamValue, PointShape,
    Project, Runtime, Session, MAX_TRACKS,
};
use aoto_engine::{render_extent, Export, Extent, Piece, Play};
use aoto_ipc::{BounceKept, BounceOrder, BounceReport, BounceWhat, Expected, Request, View};
use proptest::prelude::*;

const SR: u32 = 48_000;
const KICK: usize = 1;
const SOURCE: usize = 2;
const RETURN: usize = 3;
const GROUP: usize = 4;

struct Folder(aoto_cases::Folder);

impl Folder {
    fn new() -> Self {
        let dir = aoto_cases::Folder::new("bounces");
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
                track: Host::Track(source),
                shape: LfoShape::Triangle,
                rate: LfoRate::Beats(3.0),
            },
            Command::LfoSetPhase {
                track: Host::Track(source),
                lfo: 1.into(),
                phase: 0.2,
            },
            Command::LfoSetDepth {
                track: Host::Track(source),
                lfo: 1.into(),
                target: EnvelopeTarget::TrackMix {
                    param: MixParam::Pan,
                },
                depth: 0.25,
            },
            Command::LfoSetDepth {
                track: Host::Track(source),
                lfo: 1.into(),
                target: EnvelopeTarget::DeviceParam {
                    device: (next + 1).into(),
                    param: ParamId::CompRatio,
                },
                depth: -0.3,
            },
            arrange(KICK, 0.0, 16.0),
            arrange(SOURCE, 2.0, 7.0),
            // 曲の線は、チェーンのものは音に入り、ストリップのものは、新しいトラックへ移る。
            song_line(
                EnvelopeTarget::DeviceParam {
                    device: (next + 1).into(),
                    param: ParamId::CompThresholdDb,
                },
                &[(3.0, -40.0), (6.0, -10.0)],
            ),
            song_line(
                EnvelopeTarget::TrackMix {
                    param: MixParam::VolumeDb,
                },
                &[(1.0, -4.5), (5.0, -15.0), (12.0, 0.0)],
            ),
            song_line(
                EnvelopeTarget::SendLevel { to: RETURN.into() },
                &[(2.0, -7.0), (8.0, 2.0)],
            ),
        ],
    );
    session
}

fn points(points: &[(f64, f32)]) -> Vec<EnvelopePoint> {
    let points = points.iter().map(|&(beat, value)| EnvelopePoint {
        beat,
        value: ParamValue::Number(value),
        shape: PointShape::LINEAR,
    });
    points.collect()
}

fn song_line(target: EnvelopeTargetRef, line: &[(f64, f32)]) -> Command {
    Command::EnvelopeSet {
        track: SOURCE.into(),
        scene: LineHomeRef::Song,
        target: target.into(),
        points: points(line),
    }
}

/// 同じ線を、マスターに引くもの。
fn on_master(mut line: Command) -> Command {
    if let Command::EnvelopeSet { track, .. } = &mut line {
        *track = Host::Master;
    }
    line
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
/// 書いた音は f32 なので、最後の桁が動く。足す順も、トラックの並びで変わる。周をまたぐ線は、終わりの 1 tick 手前で切ってある。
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
    assert!(gap < 2e-6, "{name}: {gap} at {at}");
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

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "テストの短い長さなので、あふれず、負にもならない"
)]
fn frames(beats: f64) -> usize {
    (beats * 60.0 / 137.0 * f64::from(SR)) as usize
}

#[test]
fn the_song_with_the_bounce_sounds_like_the_song_with_the_track() {
    for replace in [false, true] {
        let folder = Folder::new();
        let length = frames(40.0);
        // マスターの線は、バウンスした音には入らず、あとのミックスには 1 度だけ効く。
        let mut session = band();
        let still = heard(&folder.app(session.clone()), SOURCE, None, length);
        let fade = song_line(
            EnvelopeTarget::TrackMix {
                param: MixParam::VolumeDb,
            },
            &[(0.0, 0.0), (9.0, -12.0)],
        );
        run(&mut session, [on_master(fade)]);
        let mut app = folder.app(session);
        let before = heard(&app, SOURCE, None, length);
        assert_eq!(before.chain, still.chain);
        assert!(worst(&before.mix, &still.mix).0 > 0.1);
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
        assert_eq!(view.project.master.lines.len(), 1);
        let after = heard(&app, own, None, length);
        // 余韻は、書き出しと同じところで「鳴り終わった」とする。そのあとに残るのは、聞こえない大きさのものだけ。
        let written =
            (usize::try_from(report.frames).expect("frames") - SR as usize / 100).min(length) * 2;
        let rest = before.chain[written..]
            .iter()
            .chain(&after.chain[written..]);
        assert!(rest.fold(0.0_f32, |most, x| most.max(x.abs())) < 1e-8);
        let until = |mut own: Sound| {
            own.chain.truncate(written);
            own
        };
        assert_same(
            &format!("replace: {replace}"),
            &until(before),
            &until(after),
        );
    }
}

fn placed_line(placed: ClipId, target: EnvelopeTargetRef, line: &[(f64, f32)]) -> Command {
    Command::EnvelopeSet {
        track: SOURCE.into(),
        scene: ClipRef::from(placed).into(),
        target: target.into(),
        points: points(line),
    }
}

/// 曲の配置の線が、音量・パン・センドを動かす。鳴っているあいだだけ、曲の線かつまみより先に効くのも、途中から始まるのも、同じ。
#[test]
fn lines_of_the_placed_clips_become_lines_along_the_song() {
    let mut session = band();
    let placed = session.project().tracks[SOURCE - 1].song[0].clip.id;
    let mixed = |param| EnvelopeTarget::TrackMix { param };
    run(
        &mut session,
        [
            // 曲の線が下にある音量とセンド、つまみだけのパン。音量の線は、周の終わりをまたぐ。
            placed_line(
                placed,
                mixed(MixParam::VolumeDb),
                &[(0.0, 0.0), (0.5, -3.0), (3.0, -20.0)],
            ),
            placed_line(placed, mixed(MixParam::Pan), &[(0.5, -0.8), (1.5, 0.8)]),
            Command::ArrangeTrim {
                track: SOURCE.into(),
                placement: placed.into(),
                start: 3.0.into(),
                end: 8.5.into(),
            },
            // 線のない配置と、また線のある配置。
            arrange(SOURCE, 10.0, 2.0),
            Command::ArrangeDuplicate {
                track: SOURCE.into(),
                placement: placed.into(),
                at: Some(13.0.into()),
            },
        ],
    );
    let folder = Folder::new();
    let mut app = folder.app(session);
    let length = frames(24.0);
    let before = heard(&app, SOURCE, None, length);
    let (view, _) = bounce(&mut app, order(BounceWhat::Song));
    let own = view.project.tracks.len();
    let after = heard(&app, own, None, length);
    assert_same("song", &before, &after);
    let lines = &view.project.tracks[own - 1].lines;
    assert_eq!(lines.len(), 3);
}

/// もとのトラックは、すき間で鳴りやむと休み、次の配置の音を、そのときの値から始める。書いた音は休まないので、線の飛びを、手前の無音の中で済ませて
/// おく。回っている途中の無音では、もとも休まない: 残響のない音で、曲も、周を書き並べたクリップも、同じに鳴る。
#[test]
fn a_sound_after_a_silence_begins_at_its_own_value() {
    let mut session = band();
    let track = SOURCE.into();
    let devices = session.project().tracks[SOURCE - 1].devices.iter().skip(1);
    let devices: Vec<_> = devices.map(|own| own.id).collect();
    for device in devices {
        run(
            &mut session,
            [Command::DeviceRemove {
                track: SOURCE.into(),
                device: device.into(),
            }],
        );
    }
    let volume = EnvelopeTarget::TrackMix {
        param: MixParam::VolumeDb,
    };
    let send = EnvelopeTarget::SendLevel { to: RETURN.into() };
    let line = [(0.0, -20.0), (1.0, -20.0), (1.4, 0.0)];
    let placed = session.project().tracks[SOURCE - 1].song[0].clip.id;
    run(
        &mut session,
        [
            placed_line(placed, volume, &line),
            placed_line(placed, send, &line),
            Command::ArrangeDuplicate {
                track,
                placement: placed.into(),
                at: Some(11.0.into()),
            },
            Command::EnvelopeSet {
                track: SOURCE.into(),
                scene: 1.into(),
                target: volume.into(),
                points: points(&line),
            },
            // LFO は、起動した時刻から回る。周を比べるのに、要らない。
            Command::LfoRemove {
                track: Host::Track(track),
                lfo: 1.into(),
            },
        ],
    );
    let folder = Folder::new();
    let mut app = folder.app(session);
    let length = frames(20.0);
    let before = heard(&app, SOURCE, None, length);
    let (view, _) = bounce(&mut app, order(BounceWhat::Song));
    let own = view.project.tracks.len();
    assert_same("song", &before, &heard(&app, own, None, length));

    app.execute(&Request::dispatch(Command::Undo))
        .expect("undo");
    // 書いた周のぶんだけを比べる: その先のくり返しは、フレームの途中から始まる周が、同じ音のくり返しになる。
    for count in [3, 1] {
        let length = frames(2.0 * f64::from(count));
        let before = heard(&app, SOURCE, Some(1), length);
        bounce(&mut app, order(turns(count, false)));
        let after = heard(&app, own, Some(1), length);
        assert_same(&format!("{count} turns"), &before, &after);
        app.execute(&Request::dispatch(Command::Undo))
            .expect("undo");
    }
}

/// スロットのクリップ。1 周めは、無音から鳴らした 1 周め。`settled` は、余韻の重なった周。
#[test]
fn a_song_over_a_change_of_tempo_sounds_the_same_after_its_bounce() {
    let changing = |changes: &[(f64, f64)]| {
        let mut session = band();
        let set = |(at, bpm): &(f64, f64)| Command::TempoChangeSet {
            at: (*at).into(),
            bpm: *bpm,
        };
        run(&mut session, changes.iter().map(set));
        session
    };
    let warped = |view: &View| {
        let placed = &view.project.tracks.last().expect("a track").song;
        let all = placed.iter().map(|own| match &own.clip.content {
            ClipContent::Audio(audio) => audio.warp.is_some(),
            ClipContent::Notes(_) => panic!("a sound"),
        });
        all.collect::<Vec<_>>()
    };
    // 曲の中で 3 度変わる。2 つめは、フレームの途中。
    let changes = [(2.0, 90.0), (5.3, 200.0), (7.5, 61.7)];
    let song = changing(&changes);
    let folder = Folder::new();
    let mut app = folder.app(song);
    let length = SR as usize * 12;
    let before = heard(&app, SOURCE, None, length);
    let (view, report) = bounce(&mut app, order(BounceWhat::Song));
    // 変化ごとのマーカーが入り、どの区間ももとの速さなので、書いた音がそのまま鳴る。
    assert_eq!((warped(&view), report.tempo), (vec![true], None));
    assert!(report.follows_tempo);
    let after = heard(&app, view.project.tracks.len(), None, length);
    let (gap, at) = worst(&before.chain, &after.chain);
    // 余韻の終わりのほかは、1 ビットも違わない。
    assert!(gap < 1e-8, "{gap} at {at}");
    assert!(before.chain.iter().any(|x| x.abs() > 0.05));
    let (gap, at) = worst(&before.mix, &after.mix);
    assert!(gap < 2e-6, "{gap} at {at}");

    // 鳴らしたところより後ろで変わるだけなら、いままでどおりワープが入る。
    let later = changing(&[(400.0, 90.0)]);
    let folder = Folder::new();
    let mut app = folder.app(later);
    let (view, report) = bounce(&mut app, order(BounceWhat::Song));
    assert_eq!((warped(&view), report.tempo), (vec![true], Some(137.0)));

    // クリップは曲に置かれていない: 途中の変化によらず、曲の頭のテンポの音。
    let bounced = |song: Session| {
        let folder = Folder::new();
        let mut app = folder.app(song);
        let (view, report) = bounce(&mut app, order(turns(3, false)));
        let sound = view.project.assets.last().expect("a sound").source.clone();
        assert_eq!(report.tempo, Some(137.0));
        (sound, report.frames)
    };
    assert_eq!(bounced(changing(&changes)), bounced(band()));
}

#[test]
fn a_bounced_clip_sounds_like_its_turns() {
    // 線は、終わりをまたいで下がる。センドの線は、途中から始まる。
    let mut session = band();
    let line = |target, line: &[(f64, f32)]| Command::EnvelopeSet {
        track: SOURCE.into(),
        scene: 1.into(),
        target,
        points: points(line),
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
            Command::ClipSetLaunchMode {
                track: SOURCE.into(),
                scene: 1.into(),
                mode: LaunchMode::Toggle,
            },
            Command::ClipSetLaunchQuantize {
                track: SOURCE.into(),
                scene: 1.into(),
                quantize: Some(LaunchQuantize::None),
            },
        ],
    );
    let folder = Folder::new();
    let mut app = folder.app(session);
    let three = frames(6.0);
    let before = heard(&app, SOURCE, Some(1), three);
    // 曲のループも、フォローアクションも、音には関わらない。
    let looping = |enabled| Request::dispatch(Command::LoopSetEnabled { enabled });
    let clear = Command::ClipClearFollow {
        track: SOURCE.into(),
        scene: 1.into(),
    };
    for own in [
        Request::dispatch(Command::LoopSet {
            start: 0.0.into(),
            end: 1.0.into(),
        }),
        looping(true),
        Request::dispatch(Command::ClipSetFollow {
            track: SOURCE.into(),
            scene: 1.into(),
            count: 1,
            unit: FollowUnit::Loops,
            a: FollowDeed::Stop,
            chance_a: 100,
            b: FollowDeed::Nothing,
            chance_b: 0,
        }),
    ] {
        app.execute(&own).expect("an edit");
    }
    let (_, report) = bounce(&mut app, order(turns(3, false)));
    app.execute(&looping(false)).expect("an edit");
    let view = app.execute(&Request::dispatch(clear)).expect("an edit");
    assert_eq!(report.scene, Some(view.project.scenes[0].id));
    let own = view.project.tracks.len();
    let clip = view.project.tracks[own - 1].clips[0]
        .as_ref()
        .expect("clip");
    assert_eq!((clip.length_beats, clip.envelopes.len()), (6.0, 2));
    assert_eq!(
        (clip.launch.mode, clip.launch.quantize, clip.launch.follow),
        (LaunchMode::Toggle, Some(LaunchQuantize::None), None)
    );
    // 1 周で止まるものは、3 周を 1 つにしたクリップには移せない。そう言う。
    assert!(report.follow_left);
    assert_same("3 turns", &before, &heard(&app, own, Some(1), three));

    // 3 周めだけ。前の 2 周の余韻が入っているので、1 周めとは違う。
    for _ in 0..3 {
        app.execute(&Request::dispatch(Command::Undo))
            .expect("undo");
    }
    let (kept, settled) = bounce(&mut app, order(turns(3, true)));
    let clip = kept.project.tracks[own - 1].clips[0]
        .as_ref()
        .expect("clip");
    let follow = clip.launch.follow.expect("it is one lap again");
    assert_eq!((follow.count, follow.a), (1, FollowDeed::Stop));
    assert!(!settled.follow_left);
    let clear = Command::ClipClearFollow {
        track: own.into(),
        scene: 1.into(),
    };
    app.execute(&Request::dispatch(clear)).expect("an edit");
    app.execute(&looping(false)).expect("an edit");
    // 周の頭も終わりも、フレームの途中。
    let whole = frames(2.0) as u64 + u64::from(SR / 100);
    assert!((whole..=whole + 1).contains(&settled.frames));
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

/// くじで引いた曲。拍はどれも 1/4 拍の目に乗る。
#[derive(Debug, Clone)]
struct Drawn {
    /// 残響とコンプレッサーとリミッターを残すか。なければ、ノートのあいだは、ちょうど 0。
    rings: bool,
    /// 傾きのある線と、パンを回す LFO があるか。なければ、値は飛ぶだけ。
    glides: bool,
    /// ノートの始まりと長さ (1/4 拍)。クリップは 2 拍。
    notes: Vec<(u8, u8)>,
    /// 前の配置からのすき間と、長さと、頭の offset (1/4 拍)。
    placed: Vec<(u8, u8, u8)>,
    /// 先 (音量・パン・センド) ごとの、クリップの線と曲の線。
    lines: Vec<(Line, Line)>,
    replace: bool,
}

/// 拍 (1/4 拍)、値 (0〜1)、保つか。空なら、線はない。
type Line = Vec<(u8, f32, bool)>;

fn line(beats: u8, glides: bool) -> impl Strategy<Value = Line> {
    let point = (0..beats * 4, 0_u8..=4, any::<bool>());
    prop::collection::vec(point, 0..5).prop_map(move |mut own| {
        own.sort_by_key(|own| own.0);
        own.dedup_by_key(|own| own.0);
        let own = own.into_iter();
        own.map(|(beat, value, holds)| (beat, f32::from(value) / 4.0, holds || !glides))
            .collect()
    })
}

fn drawn() -> impl Strategy<Value = Drawn> {
    any::<bool>().prop_flat_map(|glides| {
        let notes = prop::collection::vec((0_u8..8, 1_u8..4), 1..4);
        let placed = prop::collection::vec((0_u8..5, 1_u8..12, 0_u8..8), 1..4);
        let lines = prop::collection::vec((line(3, glides), line(12, glides)), 3);
        (any::<bool>(), notes, placed, lines, any::<bool>()).prop_map(
            move |(rings, notes, placed, lines, replace)| Drawn {
                rings,
                glides,
                notes,
                placed,
                lines,
                replace,
            },
        )
    })
}

/// `own` を、[`band`] のベースの曲にする。
fn song_of(own: &Drawn) -> Session {
    let mut session = band();
    let track = SOURCE.into();
    let source = &session.project().tracks[SOURCE - 1];
    let mut clear = vec![Command::ArrangeRemove {
        track,
        placement: 1.into(),
    }];
    let lines = source.lines.iter().map(|own| Command::EnvelopeClear {
        track: track.into(),
        scene: LineHomeRef::Song,
        target: own.target.into(),
    });
    clear.extend(lines);
    if !own.glides {
        clear.push(Command::LfoRemove {
            track: Host::Track(track),
            lfo: 1.into(),
        });
    }
    if !own.rings {
        let effects = source.devices.iter().skip(1);
        clear.extend(effects.map(|own| Command::DeviceRemove {
            track: SOURCE.into(),
            device: own.id.into(),
        }));
    }
    clear.push(Command::NoteRemove {
        track,
        scene: 1.into(),
        note: 1.into(),
    });
    run(&mut session, clear);
    let quarter = |own: u8| f64::from(own) / 4.0;
    let notes = own.notes.iter().zip(30_u8..);
    let notes = notes.map(|(&(start, length), pitch)| Command::NoteAdd {
        track,
        scene: 1.into(),
        pitch,
        start: quarter(start),
        length: quarter(length),
        velocity: 100,
    });
    run(&mut session, notes);
    let targets: [(EnvelopeTargetRef, f32, f32); 3] = [
        (
            EnvelopeTarget::TrackMix {
                param: MixParam::VolumeDb,
            },
            -30.0,
            30.0,
        ),
        (
            EnvelopeTarget::TrackMix {
                param: MixParam::Pan,
            },
            -1.0,
            2.0,
        ),
        (EnvelopeTarget::SendLevel { to: RETURN.into() }, -30.0, 30.0),
    ];
    let set = |scene, (target, from, span): (EnvelopeTargetRef, f32, f32), line: &Line| {
        let points = line.iter().map(|&(beat, value, holds)| EnvelopePoint {
            beat: quarter(beat),
            value: ParamValue::Number(from + value * span),
            shape: if holds {
                PointShape::Hold
            } else {
                PointShape::LINEAR
            },
        });
        (!line.is_empty()).then(|| Command::EnvelopeSet {
            track: SOURCE.into(),
            scene,
            target: target.into(),
            points: points.collect(),
        })
    };
    let all = targets.into_iter().zip(&own.lines);
    let commands = all.flat_map(|(target, (clip, song))| {
        [
            set(1.into(), target, clip),
            set(LineHomeRef::Song, target, song),
        ]
    });
    let commands: Vec<Command> = commands.flatten().collect();
    run(&mut session, commands);
    let mut end = 0.0;
    for &(gap, length, offset) in &own.placed {
        let start = end + quarter(gap);
        end = start + quarter(length);
        // 途中から始めるには、長く置いて、頭を切る。スロットの線は、置いても写らない。
        let whole = quarter(length) + quarter(offset);
        run(&mut session, [arrange(SOURCE, start + 100.0, whole)]);
        let song = &session.project().tracks[SOURCE - 1].song;
        let id = song[song.len() - 1].clip.id;
        run(
            &mut session,
            [
                Command::ArrangeTrim {
                    track,
                    placement: id.into(),
                    start: (start + 100.0 + quarter(offset)).into(),
                    end: (start + 100.0 + whole).into(),
                },
                Command::ArrangeMove {
                    track,
                    placement: id.into(),
                    start: start.into(),
                    to_track: None,
                },
            ],
        );
    }
    session
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..aoto_cases::usual(8) })]

    /// どんな線と配置でも、余韻のある音でも、ノートのあいだがちょうど 0 の音でも、バウンスした曲は、もとと同じに鳴る。
    ///
    /// 引くのは、CI でも手元でも 8 曲 (1 曲に 3 度鳴らすので、合わせて数秒)。線の写し方を変えたら、`AOTO_CASES_TIMES=50` で回す (数分)。
    #[test]
    fn any_song_sounds_the_same_when_bounced(own in drawn()) {
        let folder = Folder::new();
        let mut app = folder.app(song_of(&own));
        let end: u8 = own.placed.iter().map(|(gap, length, _)| gap + length).sum();
        let length = frames(f64::from(end) / 4.0 + 1.0);
        let before = heard(&app, SOURCE, None, length);
        let asked = asked(BounceOrder { replace: own.replace, ..order(BounceWhat::Song) });
        let view = match app.execute(&asked) {
            // どの配置にも、ノートが入らなかった。
            Err(Error::Bounce(BounceError::Silent)) => return Ok(()),
            done => done.unwrap_or_else(|error| panic!("{error}")),
        };
        let after = heard(&app, view.project.tracks.len(), None, length);
        let (gap, at) = worst(&before.chain, &after.chain);
        prop_assert!(gap < 1e-6, "the chain: {} at {}", gap, at);
        let (gap, at) = worst(&before.mix, &after.mix);
        let energy = |own: &[f32]| own.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        let rest: Vec<f32> = before.mix.iter().zip(&after.mix).map(|(a, b)| a - b).collect();
        let share = (energy(&rest) / energy(&before.mix)).sqrt();
        // 値が飛ぶだけなら、丸めの違いまで同じ。傾きは、つながった継ぎ目で、もとだけが 5 ミリ秒かけて追い直す。
        let (most, share_most) = if own.glides { (2e-2, 5e-3) } else { (2e-6, 1e-6) };
        prop_assert!(gap < most, "the mix: {} at {}", gap, at);
        prop_assert!(share < share_most, "the mix: {} of its level", share);
    }
}

/// 仕事を手で進めるアプリ。
fn by_hand(folder: &Folder, session: Session) -> (App, Receiver<Work>) {
    let (queue, works) = channel();
    (folder.app(session).with_worker(queue), works)
}

/// 足したトラックは、ストリップ・行き先・センドと、それを動かすものを受け継ぐ。もとはミュートになり、Undo 1 回で、全部もとに戻る。ファイルは残る。
#[test]
fn the_new_track_takes_over_the_strip_in_one_step() {
    let mut session = band();
    let volume = EnvelopeTarget::TrackMix {
        param: MixParam::VolumeDb,
    };
    let point = |beat, value| EnvelopePoint {
        beat,
        value: ParamValue::Number(value),
        shape: PointShape::LINEAR,
    };
    run(
        &mut session,
        [
            Command::SendSetPre {
                track: SOURCE.into(),
                to: RETURN.into(),
                pre: true,
            },
            Command::LfoSetSeed {
                track: SOURCE.into(),
                lfo: 1.into(),
                seed: 77,
            },
            Command::EnvelopeSet {
                track: SOURCE.into(),
                scene: LineHomeRef::Song,
                target: volume,
                points: vec![point(0.0, -9.0), point(8.0, 0.0)],
            },
        ],
    );
    let folder = Folder::new();
    let mut app = folder.app(session);
    let before = app.view().project;
    let (view, report) = bounce(&mut app, order(BounceWhat::Song));
    assert_eq!((report.sample_rate, report.scene), (SR, None));
    let tracks = &view.project.tracks;
    let (source, own) = (&tracks[SOURCE - 1], &tracks[tracks.len() - 1]);
    let old = &before.tracks[SOURCE - 1];
    assert_eq!(report.kept, Some(BounceKept::Off));
    assert_eq!((source.strip.off, own.strip.off), (true, false));
    assert_eq!((source.strip.muted, own.strip.muted), (false, false));
    assert_eq!((own.strip.volume_db, own.strip.pan), (-4.5, 0.3));
    assert_eq!((own.output, &own.sends), (old.output, &old.sends));
    // 曲の線は、ストリップのものだけ (コンプレッサーの線は、音に入った)。
    assert_eq!((own.lines.len(), old.lines.len()), (2, 3));
    assert!(own.lines.iter().all(|line| old.lines.contains(line)));
    assert_eq!(own.lfos[0].targets, old.lfos[0].targets[1..]);
    assert_eq!(
        (own.lfos[0].phase, own.lfos[0].rate, own.lfos[0].seed),
        (0.2, old.lfos[0].rate, 77)
    );
    assert_eq!((own.clips.iter().flatten().count(), own.song.len()), (0, 1));
    // オフなら、前からのセンドも黙る: もとは、そのまま。
    assert_eq!((source.sends[0].pre, own.sends[0].pre), (true, true));
    assert_eq!(folder.sounds(), 1);

    let view = app
        .execute(&Request::dispatch(Command::Undo))
        .expect("undo");
    assert_eq!(view.project, before);
    assert_eq!(folder.sounds(), 1, "取り込みと同じ: ファイルは残る");
}

/// ほかのトラックの鍵になっているもとは、ミュートして残す: 鍵は効き続け、前からのセンドも 2 重に鳴らず、曲は同じに聞こえる。
#[test]
fn a_key_is_kept_muted_and_goes_on_ducking() {
    let mut session = band();
    let (track, to) = (KICK.into(), RETURN.into());
    let send = Command::SendSet {
        track,
        to,
        level_db: -6.0,
    };
    let pre = |pre| Command::SendSetPre { track, to, pre };
    run(&mut session, [send, pre(true)]);
    let folder = Folder::new();
    let length = frames(40.0);
    let mut app = folder.app(session);
    let before = heard(&app, KICK, None, length);
    let kick = BounceOrder {
        track,
        ..order(BounceWhat::Song)
    };
    let (view, report) = bounce(&mut app, kick);
    assert_eq!(report.kept, Some(BounceKept::Muted));
    let own = view.project.tracks.len();
    let (source, new) = (
        &view.project.tracks[KICK - 1],
        &view.project.tracks[own - 1],
    );
    assert_eq!((source.strip.muted, source.strip.off), (true, false));
    assert_eq!((source.sends[0].pre, new.sends[0].pre), (false, true));
    let after = heard(&app, own, None, length);
    let (far, at) = worst(&before.mix, &after.mix);
    assert!(far < 1e-5, "{far} at {at}");
}

/// パッドは、もとのトラックのもの: 新しいトラックには移さない。音のないパッドだけなら、無音だと言って断る。
#[test]
fn the_pads_stay_with_the_track_that_was_bounced() {
    let mut session = band();
    let pad = Command::PadAdd {
        track: SOURCE.into(),
        note: 36,
        asset: None,
        low: None,
        high: None,
        name: None,
    };
    run(&mut session, [pad]);
    for what in [BounceWhat::Song, turns(1, false)] {
        let error = refused(session.clone(), order(what));
        assert!(
            matches!(error, Error::Bounce(BounceError::Silent)),
            "{error}"
        );
    }
    let saw = Command::tune(SOURCE, ParamId::Instrument, Instrument::Saw);
    run(&mut session, [saw]);
    let folder = Folder::new();
    let mut app = folder.app(session);
    let (view, _) = bounce(&mut app, order(BounceWhat::Song));
    let tracks = &view.project.tracks;
    let own = tracks.last().expect("the new track");
    assert_eq!((tracks[SOURCE - 1].pads.len(), own.pads.len()), (1, 0));
}

#[test]
fn what_cannot_be_bounced_is_refused_before_a_sound_is_made() {
    let song = BounceWhat::Song;
    let of = |track: usize, what| BounceOrder {
        track: track.into(),
        ..order(what)
    };
    for track in [RETURN, GROUP] {
        let error = refused(band(), of(track, song));
        assert!(
            matches!(error, Error::Bounce(BounceError::NoClips { .. })),
            "{error}"
        );
    }
    let mut empty = band();
    run(
        &mut empty,
        [
            Command::TrackAdd {
                name: "Empty".to_owned(),
            },
            Command::ClipSet {
                track: 5.into(),
                scene: 1.into(),
                name: "No notes".to_owned(),
            },
        ],
    );
    let error = refused(empty.clone(), of(5, song));
    assert!(
        matches!(error, Error::Bounce(BounceError::EmptySong)),
        "{error}"
    );
    let error = refused(empty, of(5, turns(1, false)));
    assert!(
        matches!(error, Error::Bounce(BounceError::Silent)),
        "{error}"
    );
    for wrong in [0, 65] {
        let error = refused(band(), order(turns(wrong, false)));
        assert!(
            matches!(error, Error::Bounce(BounceError::Turns { .. })),
            "{error}"
        );
    }
    let mut long = band();
    let stretch = Command::ClipSetLength {
        track: SOURCE.into(),
        scene: 1.into(),
        beats: 1_024.0,
    };
    run(&mut long, [stretch]);
    let error = refused(long, order(turns(17, false)));
    assert!(
        matches!(error, Error::Bounce(BounceError::TooLong { .. })),
        "{error}"
    );
    let key = BounceOrder {
        replace: true,
        ..of(KICK, song)
    };
    let error = refused(band(), key).to_string();
    assert!(error.contains("on Bass."), "{error}");
    let slow = BounceOrder {
        sample_rate: Some(1),
        ..order(song)
    };
    let error = refused(band(), slow);
    assert!(
        matches!(error, Error::Bounce(BounceError::SampleRate)),
        "{error}"
    );

    // シーンのない曲 (コマンドでは作れないが、ファイルにはありうる)。
    let mut json = serde_json::to_value(band()).expect("json");
    json["project"]["scenes"] = serde_json::json!([]);
    for track in json["project"]["tracks"].as_array_mut().expect("tracks") {
        track["clips"] = serde_json::json!([]);
    }
    let bare = serde_json::from_value(json).expect("a session");
    let error = refused(bare, order(song));
    assert!(
        matches!(error, Error::Bounce(BounceError::NoScene)),
        "{error}"
    );

    // 読み込める音の合計を超えるなら、鳴らす前に断る (20 BPM の 200 拍は 10 分)。
    let mut huge = band();
    run(
        &mut huge,
        [
            Command::TempoSet { bpm: 20.0 },
            arrange(SOURCE, 100.0, 100.0),
        ],
    );
    let fine = BounceOrder {
        sample_rate: Some(192_000),
        ..order(song)
    };
    let error = refused(huge, fine);
    assert!(
        matches!(error, Error::Bounce(BounceError::NoMemory)),
        "{error}"
    );

    // 書き並べると点の多すぎる線。
    let mut busy = band();
    let placed = busy.project().tracks[SOURCE - 1].song[0].clip.id;
    let line: Vec<(f64, f32)> = (0..1_500_u16)
        .map(|at| (f64::from(at) / 960.0, 0.0))
        .collect();
    let pan = EnvelopeTarget::TrackMix {
        param: MixParam::Pan,
    };
    run(&mut busy, [placed_line(placed, pan, &line)]);
    let error = refused(busy, order(song));
    assert!(
        matches!(error, Error::Bounce(BounceError::LongLine { .. })),
        "{error}"
    );
}

/// トラックが上限の数あっても、もとを消すなら、数は増えないので通る。Undo と Redo で、ID まで同じところを行き来する。
#[test]
fn a_full_project_can_be_bounced_only_by_replacing_the_track() {
    let mut session = band();
    let missing = MAX_TRACKS - session.project().tracks.len();
    let more = (0..missing).map(|at| Command::TrackAdd {
        name: format!("More {at}"),
    });
    run(&mut session, more);
    let ids = |project: &Project| project.tracks.iter().map(|it| it.id).collect::<Vec<_>>();
    for what in [BounceWhat::Song, turns(2, true)] {
        // 残すなら、置くところがない: 鳴らす仕事を始める前に断る。
        let folder = Folder::new();
        let (mut app, works) = by_hand(&folder, session.clone());
        let error = app.execute(&asked(order(what))).expect_err("full");
        assert!(error.to_string().contains("at most 64 tracks"), "{error}");
        assert!(works.try_recv().is_err(), "鳴らす仕事が始まっている");
        assert_eq!(*app.view().project, *session.project());

        let folder = Folder::new();
        let mut app = folder.app(session.clone());
        let before = app.view().project;
        let replace = BounceOrder {
            replace: true,
            ..order(what)
        };
        let (view, report) = bounce(&mut app, replace);
        let mut expected = ids(&before);
        expected.remove(SOURCE - 1);
        expected.push(report.track);
        assert_eq!(ids(&view.project), expected);
        let old = &before.tracks[SOURCE - 1];
        let own = &view.project.tracks[MAX_TRACKS - 1];
        assert_eq!(own.strip.volume_db, old.strip.volume_db);
        assert_eq!((own.output, &own.sends), (old.output, &old.sends));
        let undone = app.execute(&Request::dispatch(Command::Undo));
        assert_eq!(undone.expect("undo").project, before);
        let redone = app.execute(&Request::dispatch(Command::Redo));
        assert_eq!(redone.expect("redo").project, view.project);
    }
}

/// やめても、確定できなくなっても、何も残さない。鳴らしているあいだの編集は、残る。
#[test]
fn a_bounce_that_ends_early_leaves_nothing() {
    let replace = BounceOrder {
        replace: true,
        ..order(BounceWhat::Song)
    };
    let remove = |track: usize| Command::TrackRemove {
        track: track.into(),
    };
    let shift = |track: usize| Command::TrackMove {
        track: track.into(),
        position: 4,
    };
    let cases = [
        (
            order(BounceWhat::Song),
            remove(SOURCE),
            Some(Stopped::TrackLost),
        ),
        (
            replace,
            mix(SOURCE, MixParam::Pan, 0.0),
            Some(Stopped::SourceEdited),
        ),
        (replace, mix(KICK, MixParam::Pan, 0.1), None),
        (
            order(BounceWhat::Song),
            mix(SOURCE, MixParam::Pan, 0.0),
            None,
        ),
        // トラックを動かしても (#369)、もとは同じもの。
        (order(BounceWhat::Song), shift(SOURCE), None),
        (replace, shift(SOURCE), None),
        (replace, shift(KICK), None),
        // シーンの並びが変わっても、もとを消さないなら、同じシーンへ入る。消すシーンなら、入れる先がない。
        (
            order(turns(1, false)),
            Command::SceneInsert {
                position: 1,
                name: "S".to_owned(),
            },
            None,
        ),
        (
            order(turns(1, false)),
            Command::SceneRemove { scene: 1.into() },
            Some(Stopped::SceneLost),
        ),
        // センドの先が消えても、いまのトラックを写すので、確定できる。
        (order(BounceWhat::Song), remove(RETURN), None),
    ];
    for (order, edit, stopped) in cases {
        let folder = Folder::new();
        let (mut app, works) = by_hand(&folder, band());
        app.execute(&asked(order)).expect("begun");
        let work = works.recv().expect("the work");
        let edited = app.execute(&Request::dispatch(edit)).expect("the edit");
        let finished = work.run();
        let ended = app.execute(finished);
        assert_eq!(folder.sounds(), usize::from(stopped.is_none()), "{order:?}");
        if stopped.is_some() {
            let Err(Error::Job(why)) = ended else {
                panic!("{order:?} went through")
            };
            assert!(
                matches!(&*why, Error::Cancelled { why } if Some(*why) == stopped),
                "{order:?}: {why:?}"
            );
            assert_eq!(app.view().project, edited.project);
        } else {
            let view = ended.expect("the bounce");
            let own = &view.project.tracks[view.project.tracks.len() - 1];
            assert_eq!(view.bounced.expect("a report").track, own.id);
        }
    }

    // クリップを置くシーンが、足す前まで戻された。
    let mut young = Session::default();
    run(
        &mut young,
        [
            Command::TrackAdd {
                name: "T".to_owned(),
            },
            Command::SceneAdd {
                name: "S".to_owned(),
            },
            Command::ClipSet {
                track: 1.into(),
                scene: 1.into(),
                name: "C".to_owned(),
            },
            Command::NoteAdd {
                track: 1.into(),
                scene: 1.into(),
                pitch: 36,
                start: 0.0,
                length: 1.0,
                velocity: 110,
            },
        ],
    );
    let folder = Folder::new();
    let (mut app, works) = by_hand(&folder, young);
    let clip = BounceOrder {
        track: 1.into(),
        ..order(turns(1, false))
    };
    app.execute(&asked(clip)).expect("begun");
    let work = works.recv().expect("the work");
    for _ in 0..3 {
        app.execute(&Request::dispatch(Command::Undo))
            .expect("undo");
    }
    let Err(Error::Job(why)) = app.execute(work.run()) else {
        panic!("went through")
    };
    assert!(
        matches!(&*why, Error::Cancelled { why } if *why == Stopped::SceneLost),
        "{why:?}"
    );
    assert_eq!(folder.sounds(), 0);

    let folder = Folder::new();
    let (mut app, works) = by_hand(&folder, band());
    app.execute(&asked(order(BounceWhat::Song))).expect("begun");
    app.execute(&Request::JobCancel { job: None })
        .expect("cancel");
    let finished = works.recv().expect("the work").run();
    assert!(app.execute(finished).is_err());
    assert_eq!((app.view().project.tracks.len(), folder.sounds()), (4, 0));
}

/// ノートのクリップの上限 (1,024 拍) より長い音も、配置 1 つになる。分けても、右は同じアセットの続きを、つなぎめなく鳴らす。レートを省けば、48,000。
#[test]
fn a_long_song_becomes_one_placement_that_can_be_split_anywhere() {
    let mut session = band();
    run(
        &mut session,
        [
            Command::TempoSet { bpm: 960.0 },
            // 分けるところ (1,024 拍) を、ノートの真ん中がまたぐ。
            arrange(SOURCE, 1_021.0, 9.0),
        ],
    );
    let folder = Folder::new();
    let mut app = folder.app(session);
    let length = 1_040 * 3_000;
    let before = heard(&app, SOURCE, None, length);
    let wanted = BounceOrder {
        sample_rate: None,
        ..order(BounceWhat::Song)
    };
    let (view, report) = bounce(&mut app, wanted);
    assert_eq!(report.sample_rate, 48_000);
    let own = view.project.tracks.len();
    let song = &view.project.tracks[own - 1].song;
    let starts: Vec<f64> = song.iter().map(|own| own.start.to_f64()).collect();
    assert_eq!((starts, view.project.assets.len()), (vec![0.0], 1));
    let after = heard(&app, own, None, length);
    let (gap, at) = worst(&before.chain, &after.chain);
    assert!(gap < 1e-6, "{gap} at {at}");
    app.execute(&Request::dispatch(Command::ArrangeSplit {
        track: own.into(),
        placement: 1.into(),
        at: aoto_core::SongPosition::Beats(1_024.0),
    }))
    .expect("split");
    let after = heard(&app, own, None, length);
    let (gap, at) = worst(&before.chain, &after.chain);
    assert!(gap < 1e-6, "{gap} at {at}");
    // つなぎめで音が下がらない: 替わるあいだ、同じ音の同じところどうしを混ぜている。
    let join = |own: &[f32]| own[(1_024 * 3_000 - 100) * 2..][..1_000].to_vec();
    let (one, other) = (join(&before.mix), join(&after.mix));
    assert!(one.iter().any(|x| x.abs() > 0.05), "a sustained sound");
    let (gap, at) = worst(&one, &other);
    assert!(gap < 1e-6, "{gap} at {at}");
    assert!(before.chain[1_024 * 3_000 * 2..]
        .iter()
        .any(|x| x.abs() > 0.05));
}

/// 鍵のほうが長く鳴っても、そのあいだの無音は書かない。配置は、もとの終わりまで。
#[test]
fn the_silence_after_the_sound_is_not_written() {
    let mut session = band();
    let source = &session.project().tracks[SOURCE - 1];
    let reverb = source
        .devices
        .iter()
        .find(|own| own.settings.kind() == DeviceKind::Reverb);
    let device = reverb.expect("the reverb").id.into();
    let track = SOURCE.into();
    run(&mut session, [Command::DeviceRemove { track, device }]);
    let folder = Folder::new();
    let (view, report) = bounce(&mut folder.app(session), order(BounceWhat::Song));
    assert!(report.frames < frames(10.0) as u64, "{}", report.frames);
    let own = &view.project.tracks[view.project.tracks.len() - 1];
    assert!(own.song[0].end.to_f64() >= 9.0);
}

/// 使う音が読めなければ、無音を焼き込まずに、名前を挙げて断る。
#[test]
fn a_sound_that_cannot_be_read_is_not_bounced_as_silence() {
    let mut session = band();
    let lost = AssetSource {
        name: "lost.wav".to_owned(),
        content: Identity::from_digest(1_044, [7; 32]),
        channels: 1,
        sample_rate: SR,
        frames: 500,
    };
    run(
        &mut session,
        [
            Command::AssetAdd {
                source: Box::new(lost),
            },
            Command::TrackSetSample {
                track: SOURCE.into(),
                asset: 1.into(),
            },
        ],
    );
    let error = refused(session.clone(), order(BounceWhat::Song)).to_string();
    assert!(error.contains("lost.wav"), "{error}");
    // ドラムのパッドの音も、使う音。
    let pad = Command::PadAdd {
        track: SOURCE.into(),
        note: 36,
        asset: Some(1.into()),
        low: None,
        high: None,
        name: None,
    };
    let sample = Command::TrackClearSample {
        track: SOURCE.into(),
    };
    run(&mut session, [sample, pad]);
    let error = refused(session, order(BounceWhat::Song)).to_string();
    assert!(error.contains("lost.wav"), "{error}");
}
