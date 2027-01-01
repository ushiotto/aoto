//! 演奏を曲に録っているあいだのつまみの動きが、曲の時間の線になる (#51)。

use aoto_core::{
    Beats, Host, HostRef, LaunchQuantize, LineHome, ResumeScope, SongPosition, TrackId,
};
use aoto_ipc::{KnobLeftOutReason, SongRecorded};

use super::rig::*;

const START: Request = Request::SongRecordStart {
    expected: Expected::NOTHING,
};
const STOP: Request = Request::SongRecordStop {
    turn: None,
    expected: Expected::NOTHING,
};
/// 1 ブロックと、時刻の丸め。
const SLACK: u64 = BLOCK_MS + 1;
/// 1 拍の長さ (120 BPM)。
pub const BEAT_MS: u64 = 500;

pub fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

fn mix(track: usize, param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param,
        value,
    }
}

pub const fn resume() -> Command {
    Command::EnvelopeResume {
        scope: ResumeScope::All,
    }
}

/// `拍:値` の、段の並び。
fn steps_of(points: &[&str]) -> Vec<aoto_core::EnvelopePoint> {
    let point = |own: &&str| aoto_core::EnvelopePoint {
        shape: PointShape::Hold,
        ..own.parse().expect("a point")
    };
    points.iter().map(point).collect()
}

fn song_line(track: HostRef, param: MixParam, points: &[&str]) -> Command {
    Command::EnvelopeSet {
        track,
        scene: LineHome::Song,
        target: EnvelopeTarget::TrackMix { param },
        points: steps_of(points),
    }
}

fn clip_line(scene: usize, points: &[&str]) -> Command {
    Command::EnvelopeSet {
        track: 1.into(),
        scene: scene.into(),
        target: EnvelopeTarget::TrackMix {
            param: MixParam::Pan,
        },
        points: steps_of(points),
    }
}

fn around(start: f64, end: f64) -> [Command; 2] {
    let [start, end] = [start, end].map(SongPosition::Beats);
    [
        Command::LoopSet { start, end },
        Command::LoopSetEnabled { enabled: true },
    ]
}

/// `before` を済ませてから、曲の頭で録り始める。拍の境界で起動する。
pub fn performing(before: impl IntoIterator<Item = Command>) -> Rig {
    let mut rig = Rig::new(4.0);
    rig.run(Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    });
    for command in before {
        rig.run(command);
    }
    rig.app.execute(&START).expect("recording");
    rig.run(Command::TransportStart);
    rig
}

pub fn finish(rig: &mut Rig) -> SongRecorded {
    let view = rig.app.execute(&STOP).expect("stopped");
    rig.project().validate().expect("valid");
    *view.song_recorded.expect("a result")
}

/// 曲の線の、`beat` での値。
fn heard(project: &Project, host: Host<TrackId>, param: MixParam, beat: f64) -> Option<f64> {
    let target = EnvelopeTarget::TrackMix { param };
    let line = project
        .lines_of(host)?
        .iter()
        .find(|own| own.target == target)?;
    let after = line.points.partition_point(|own| own.beat <= beat);
    let from = &line.points[after.saturating_sub(1)];
    assert!(matches!(from.shape, PointShape::Hold), "離れた動きは、段");
    from.value.number().map(f64::from)
}

fn first(rig: &Rig) -> Host<TrackId> {
    Host::Track(rig.project().tracks[0].id)
}

fn pan(rig: &Rig, beat: f64) -> Option<f64> {
    heard(&rig.project(), first(rig), MixParam::Pan, beat)
}

/// 曲だけを、頭から `frames` フレーム鳴らした音。演奏と同じに、同じ長さのブロックごとに計画を渡す。
pub fn song(rig: &Rig, frames: usize) -> Vec<f32> {
    let mut session = Session::default();
    session.dispatch(&Command::TransportStart).expect("start");
    let mut engine = Engine::playing(RATE, Play::Song);
    let mut out = vec![0.0; frames * 2];
    let project = rig.project();
    let block = usize::try_from(BLOCK).expect("small");
    for block in out.chunks_mut(block * 2) {
        engine.render_project(Generation::FIRST, &project, session.runtime(), block);
    }
    out
}

/// 線のなかった値: 触る前は前の値、触ってからはその値で、放したあとも最後の値のまま。Undo 1 回で、つまみも配置も線も戻る。
#[test]
fn a_new_line_keeps_the_value_before_and_the_last_one_after() {
    let mut rig = performing([]);
    rig.run(launch(1, 1));
    let before = rig.project();
    rig.play(2 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.play(2 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, -0.25));
    rig.play(BEAT_MS);
    let result = finish(&mut rig);
    assert_eq!((result.placed, result.knobs, result.changed), (1, 1, true));
    assert_eq!(result.knobs_left_out, []);
    for (beat, value) in [
        (0.0, 0.0),
        (1.9, 0.0),
        (2.1, 0.5),
        (3.9, 0.5),
        (4.1, -0.25),
        (90.0, -0.25),
    ] {
        assert_eq!(pan(&rig, beat), Some(value), "at {beat}");
    }
    let points = &rig.project().tracks[0].lines[0].points;
    assert_eq!(points.len(), 3, "{points:?}");
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before);
}

/// 終わった瞬間に動かしても、そのあとは、その値。動きだけで起動がなくても、並ぶ。
#[test]
fn movements_alone_are_laid_also_when_the_performance_ends_there() {
    let mut rig = performing([]);
    rig.play(2 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.run(Command::MasterSetVolume { volume_db: -6.0 });
    rig.play(BLOCK_MS);
    let result = finish(&mut rig);
    assert_eq!((result.placed, result.knobs, result.changed), (0, 2, true));
    assert_eq!((pan(&rig, 1.9), pan(&rig, 2.1)), (Some(0.0), Some(0.5)));
    let master = |beat| heard(&rig.project(), Host::Master, MixParam::VolumeDb, beat);
    assert_eq!((master(1.9), master(2.1)), (Some(0.0), Some(-6.0)));
    assert!(rig.by_hand().contains(&Host::Master), "まだ、手のもの");
}

/// もうある線は、手が持っていたあいだだけ替わる。線に戻したところ、曲に戻したところから、前のまま。
#[test]
fn an_old_line_changes_only_while_the_hand_held_the_value() {
    let lines = [
        song_line(1.into(), MixParam::Pan, &["0:-1", "3:-0.5", "7:-0.75"]),
        song_line(Host::Master, MixParam::VolumeDb, &["0:-1", "3:-2"]),
    ];
    let mut rig = performing(lines);
    rig.play(BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.run(Command::MasterSetVolume { volume_db: -9.0 });
    rig.play(BEAT_MS);
    rig.run(resume());
    rig.play(2 * BEAT_MS);
    // 4 拍め: 起動したクリップの上で動かし、7 拍で曲に戻す。
    rig.run(launch(1, 1));
    rig.play(BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.25));
    rig.play(BEAT_MS + 200);
    rig.run(Command::ArrangeReturn {
        track: Some(1.into()),
        now: false,
    });
    rig.play(2 * BEAT_MS);
    let result = finish(&mut rig);
    assert_eq!((result.placed, result.knobs), (1, 2));
    for (beat, value) in [
        (0.9, -1.0),
        (1.1, 0.5),
        (1.9, 0.5),
        (2.1, -1.0),
        (3.1, -0.5),
        (4.9, -0.5),
        (5.1, 0.25),
        (6.99, 0.25),
        (7.0, -0.75),
        (50.0, -0.75),
    ] {
        assert_eq!(pan(&rig, beat), Some(value), "at {beat}");
    }
    let master = |beat| heard(&rig.project(), Host::Master, MixParam::VolumeDb, beat);
    let found = [0.9, 1.1, 1.9, 2.1, 3.1].map(master);
    assert_eq!(found, [-1.0, -9.0, -9.0, -1.0, -2.0].map(Some));
}

/// 自分の線を持つクリップの上で動かしたら、曲の線は鳴らないので、書かずに名前と、どうすればよいかを言う。ほかのところのぶんは書く。
#[test]
fn a_clip_with_a_line_of_its_own_keeps_it_and_the_value_is_named() {
    let mut rig = performing([clip_line(1, &["0:0.9"])]);
    rig.run(launch(1, 1));
    rig.play(2 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.play(BEAT_MS);
    let result = finish(&mut rig);
    assert_eq!((result.placed, result.knobs), (1, 0));
    let left = &result.knobs_left_out[..];
    let [own] = left else { panic!("{left:?}") };
    assert_eq!(own.target, LineTarget::from(PAN));
    assert_eq!(own.reason, KnobLeftOutReason::ClipLine);
    assert!(own.message.contains("\"T1\"") && own.message.contains("track_mix/pan"));
    assert!(own.message.contains("envelope-arm true"), "{}", own.message);
    assert_eq!(rig.project().tracks[0].lines, []);

    let mut rig = performing([clip_line(1, &["0:0.9"])]);
    rig.run(launch(1, 1));
    rig.play(2 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.play(BEAT_MS);
    rig.run(launch(1, 2));
    rig.play(BEAT_MS);
    rig.run(mix(1, MixParam::Pan, -0.5));
    rig.play(BEAT_MS);
    let result = finish(&mut rig);
    assert_eq!((result.knobs, result.knobs_left_out.len()), (1, 1));
    // 次のクリップは、はじめから、手の置いた値で鳴っていた。
    let found = [3.05, 3.9, 4.1, 9.0].map(|beat| pan(&rig, beat));
    assert_eq!(found, [0.5, 0.5, -0.5, -0.5].map(Some));
}

/// クリップに書くことにしてあれば、鳴っているクリップへ (並ぶクリップが持っていく)。クリップのないところは、曲へ。両方には書かない。
#[test]
fn writing_decides_where_a_movement_goes() {
    let mut rig = performing([Command::EnvelopeArm { armed: true }]);
    rig.run(launch(1, 1));
    rig.play(2 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.run(Command::MasterSetVolume { volume_db: -6.0 });
    rig.play(BEAT_MS);
    rig.run(mix(2, MixParam::Pan, -0.5));
    rig.play(BEAT_MS);
    assert_eq!(rig.refusals(), []);
    let result = finish(&mut rig);
    assert_eq!((result.knobs, result.knobs_left_out.len()), (2, 0));
    let project = rig.project();
    assert_eq!(project.tracks[0].lines, []);
    assert!(project.tracks[0].song[0]
        .clip
        .envelope(PAN.into())
        .is_some());
    assert_eq!(project.tracks[1].lines.len(), 1);
    assert_eq!(project.master.lines.len(), 1);
}

/// 同じつまみを、あいだにほかの人 (CLI) が変えていたら、クリップの線を書くときと同じ: 聞こえたので線になり、Undo 1 回で一緒に戻る。
/// Undo で戻した値も、聞こえたとおり。
#[test]
fn an_edit_of_the_same_knob_by_somebody_else_is_heard_and_goes_back_with_the_performance() {
    let mut rig = performing([]);
    let before = rig.project();
    rig.play(BEAT_MS);
    rig.turn_now("hand", 0.5);
    rig.play(BEAT_MS);
    rig.run(mix(1, MixParam::Pan, -0.5));
    rig.play(BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.75));
    rig.play(BEAT_MS);
    rig.run(Command::Undo);
    rig.play(BEAT_MS);
    assert_eq!(finish(&mut rig).knobs, 1);
    let found = [0.9, 1.1, 2.1, 3.1, 4.1].map(|beat| pan(&rig, beat));
    assert_eq!(found, [0.0, 0.5, -0.5, 0.75, -0.5].map(Some));
    rig.run(Command::Undo);
    assert_eq!(rig.project(), before);
}

/// 捨てたら、曲は変わらず、つまみは手の置いたところ。ふつうの編集なので、1 つずつ戻せる。
#[test]
fn a_dropped_performance_leaves_the_knobs_where_the_hand_put_them() {
    let mut rig = performing([]);
    rig.play(BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.play(BEAT_MS);
    rig.app
        .execute(&Request::SongRecordCancel {
            turn: None,
            expected: Expected::NOTHING,
        })
        .expect("dropped");
    let track = &rig.project().tracks[0];
    assert!(track.lines.is_empty() && close(Some(track.strip.get(MixParam::Pan).into()), 0.5));
    rig.run(Command::Undo);
    let track = &rig.project().tracks[0];
    assert!(close(Some(track.strip.get(MixParam::Pan).into()), 0.0));
}

/// 時間で動かせない値と、なくなったデバイスの値は、名前を言う。
#[test]
fn values_that_can_have_no_line_are_named() {
    let filter = Command::DeviceInsert {
        track: Host::Track(1.into()),
        position: 2,
        kind: aoto_core::DeviceKind::Filter,
        chain: None,
    };
    let mut rig = performing([filter]);
    let set = |device: usize, param, value| Command::DeviceSetParam {
        track: Host::Track(1.into()),
        device: aoto_core::ParamHome::Device(device.into()),
        param,
        value: ParamValue::Number(value),
    };
    rig.play(BEAT_MS);
    rig.run(set(1, aoto_core::ParamId::SmpSustain, 0.5));
    rig.run(set(2, aoto_core::ParamId::CutoffHz, 500.0));
    rig.play(BEAT_MS);
    rig.run(Command::DeviceRemove {
        track: Host::Track(1.into()),
        device: 2.into(),
    });
    rig.play(BEAT_MS);
    let result = finish(&mut rig);
    let reasons: Vec<_> = result.knobs_left_out.iter().map(|own| own.reason).collect();
    let expected = [KnobLeftOutReason::NotAutomatable, KnobLeftOutReason::Gone];
    assert_eq!((result.knobs, result.changed), (0, false));
    assert_eq!(reasons, expected);
}

/// サチュレーター 11 個と、その値の曲の線を `count` 本 (32 本まで)。どれも `points` 個の点。
pub fn filled(track: usize, count: usize, points: usize) -> Vec<Command> {
    let saturator = |_| Command::DeviceInsert {
        track: track.into(),
        position: 2,
        kind: aoto_core::DeviceKind::Saturator,
        chain: None,
    };
    let line = |at: usize| {
        let param = ["sat_drive_db", "sat_output_db", "sat_mix"][at % 3];
        let target = format!("device_param/{}/{param}", 2 + at / 3);
        let points = (0..points).map(|at| aoto_core::EnvelopePoint {
            beat: at as f64 / 4.0,
            value: ParamValue::Number(0.0),
            shape: PointShape::Hold,
        });
        Command::EnvelopeSet {
            track: track.into(),
            scene: LineHome::Song,
            target: target.parse().expect("a target"),
            points: points.collect(),
        }
    };
    (0..11).map(saturator).chain((0..count).map(line)).collect()
}

fn left_out(result: &SongRecorded) -> Vec<KnobLeftOutReason> {
    result.knobs_left_out.iter().map(|own| own.reason).collect()
}

/// トラックの線は 32 本まで。もうある線なら、替えられる。
#[test]
fn a_track_that_has_all_its_lines_takes_no_new_one() {
    let mut rig = performing(filled(1, 32, 1));
    rig.run(launch(1, 1));
    rig.play(2 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.run(Command::DeviceSetParam {
        track: 1.into(),
        device: aoto_core::ParamHome::Device(2.into()),
        param: aoto_core::ParamId::SatDriveDb,
        value: ParamValue::Number(6.0),
    });
    rig.play(BEAT_MS);
    let result = finish(&mut rig);
    assert_eq!((result.placed, result.knobs), (1, 1));
    assert_eq!(left_out(&result), [KnobLeftOutReason::TooManyLines]);
    assert_eq!(rig.project().tracks[0].lines.len(), 32);
}

/// 文書がいっぱいでも、配置は並ぶ。入らなかった線は、名前を言う。
#[test]
fn in_a_full_document_the_placements_are_laid_and_the_line_is_named() {
    let mut session = Session::default();
    let mut add = |command: &Command| session.dispatch(command);
    let add_track = |at: usize| Command::TrackAdd {
        name: format!("T{at}"),
    };
    add(&Command::SceneAdd { name: "A".into() }).expect("a scene");
    for track in 1..=4 {
        add(&add_track(track)).expect("a track");
        let lines = if track == 4 { 1 } else { 32 };
        for command in filled(track, lines, aoto_core::MAX_ENVELOPE_POINTS) {
            add(&command).expect("room");
        }
    }
    let clip = Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: "c".into(),
    };
    add(&clip).expect("a clip");
    // 残りを埋めて、点 1 つぶんだけ空ける (新しい線には、触る前の値と触った値の 2 つが要る)。
    let last = |points: usize| filled(4, 2, points).pop().expect("a line");
    let mut most = (1..aoto_core::MAX_ENVELOPE_POINTS).rev();
    let full = most.find(|points| add(&last(*points)).is_ok());
    add(&last(full.expect("room") - 1)).expect("less");
    let mut rig = Rig::of(session);
    rig.app.execute(&START).expect("recording");
    rig.run(Command::TransportStart);
    rig.run(launch(1, 1));
    rig.play(100);
    rig.run(mix(4, MixParam::Pan, 0.5));
    rig.play(100);
    let result = finish(&mut rig);
    assert_eq!((result.placed, result.knobs), (1, 0));
    assert_eq!(result.problem, None);
    assert_eq!(left_out(&result), [KnobLeftOutReason::DocumentFull]);
}

/// 曲が動き出す前に触って、線のなかった値も、あとで変わったら、動き出したところから書く。変わらなければ、線は要らない。
#[test]
fn a_value_touched_before_the_song_moves_is_written_once_it_changes() {
    let early = || {
        let mut rig = Rig::new(4.0);
        rig.app.execute(&START).expect("recording");
        rig.run(mix(1, MixParam::Pan, 0.5));
        rig.run(Command::TransportStart);
        rig.play(2 * BEAT_MS);
        rig
    };
    let mut rig = early();
    assert_eq!(finish(&mut rig).knobs, 0);
    assert_eq!(rig.project().tracks[0].lines, []);

    let mut rig = early();
    rig.run(Command::Undo);
    rig.play(2 * BEAT_MS);
    let result = finish(&mut rig);
    assert_eq!((result.knobs, left_out(&result)), (1, vec![]));
    let found = [0.1, 1.9, 2.1, 9.0].map(|beat| pan(&rig, beat));
    assert_eq!(found, [0.5, 0.5, 0.0, 0.0].map(Some));

    // もう 1 度触ったら、はじめの値は、線の始まりになる。
    let mut rig = early();
    rig.run(mix(1, MixParam::Pan, -0.5));
    rig.play(2 * BEAT_MS);
    assert_eq!(finish(&mut rig).knobs, 1);
    let found = [0.1, 1.9, 2.1, 9.0].map(|beat| pan(&rig, beat));
    assert_eq!(found, [0.5, 0.5, -0.5, -0.5].map(Some));
}

/// 起動していないトラックを曲に戻したとき、線が取り返すのは、起動の境界の拍ちょうど。アプリがいつ見ても、印が報告より遅れて届いても。
#[test]
fn a_track_given_back_while_on_the_song_returns_on_its_very_beat() {
    for (first, slow) in (0..10).flat_map(|first| [(first, false), (first, true)]) {
        let line = song_line(1.into(), MixParam::Pan, &["0:0", "3.1:1", "6.1:-1"]);
        let mut rig = performing([line]);
        rig.deck.0.lock().expect("stage").behind = slow.then(Vec::new);
        rig.play((280 + first) * BLOCK_MS);
        rig.run(Command::ArrangeReturn {
            track: Some(1.into()),
            now: false,
        });
        rig.run(mix(1, MixParam::Pan, 0.5));
        rig.play(40 * BLOCK_MS);
        let _ = finish(&mut rig);
        let found = [5.95, 5.999, 6.0, 6.05, 6.1].map(|beat| pan(&rig, beat));
        assert_eq!(
            found,
            [0.5, 0.5, 1.0, 1.0, -1.0].map(Some),
            "{first} {slow}"
        );
    }
}

/// 曲に戻してから、次に見るまでのあいだに、また触ったら、そこからまた手のもの。
#[test]
fn a_value_touched_again_right_after_the_return_is_held_again() {
    let line = song_line(1.into(), MixParam::Pan, &["0:0", "3.1:1"]);
    let mut rig = performing([line]);
    rig.play(5 * BEAT_MS);
    rig.run(mix(1, MixParam::Pan, 0.5));
    rig.play(BEAT_MS / 2);
    rig.run(Command::ArrangeReturn {
        track: Some(1.into()),
        now: false,
    });
    rig.play(BEAT_MS / 2 + 3 * BLOCK_MS);
    rig.run(mix(1, MixParam::Pan, -0.5));
    rig.play(BEAT_MS);
    let _ = finish(&mut rig);
    let found = [5.1, 5.99, 6.0, 6.03, 6.1, 7.0].map(|beat| pan(&rig, beat));
    assert_eq!(found, [0.5, 0.5, 1.0, 1.0, -0.5, -0.5].map(Some));
}

/// 1 度に届いた動きが、取り返した拍をまたいでいたら、前のものは拍まで、後のものは動いたときから、手のもの。
#[test]
fn moves_told_together_across_the_return_are_held_on_both_sides_of_it() {
    let line = song_line(1.into(), MixParam::Pan, &["0:0", "3.1:1"]);
    let mut rig = performing([line]);
    rig.play(5 * BEAT_MS);
    rig.turn_now("hand", 0.5);
    rig.play(BEAT_MS / 2);
    rig.run(Command::ArrangeReturn {
        track: Some(1.into()),
        now: false,
    });
    rig.play(BEAT_MS / 2 + 3 * BLOCK_MS);
    let now = rig.now();
    let moves = [(now - 60, 0.25), (now - 10, -0.5)];
    rig.hand("hand", HandGrip::Held, MixParam::Pan, &moves);
    rig.play(BEAT_MS);
    let _ = finish(&mut rig);
    let found = [5.1, 5.9, 5.96, 6.0, 6.01, 6.07, 7.0].map(|beat| pan(&rig, beat));
    let expected = [0.5, 0.5, 0.25, 1.0, 1.0, -0.5, -0.5];
    assert_eq!(found, expected.map(Some));
}

/// 取り返した拍ちょうどに触った手は、取り返したあとに触ったのなら、そこからまた持ち、前に触ったのなら、そこで取り返される。
#[test]
fn a_touch_on_the_very_beat_of_the_return_counts_by_which_came_first() {
    let given_back = |touched: bool| {
        let line = song_line(1.into(), MixParam::Pan, &["0:0", "3.1:1"]);
        let mut rig = performing([line]);
        rig.play(5 * BEAT_MS);
        if touched {
            rig.turn_now("hand", 0.5);
        }
        rig.play(BEAT_MS / 2);
        rig.run(Command::ArrangeReturn {
            track: Some(1.into()),
            now: false,
        });
        rig.play(BEAT_MS / 2);
        rig
    };
    let beats = [5.1, 5.99, 6.0, 6.03, 6.5, 6.97, 7.03];
    let heard = |rig: &Rig| beats.map(|beat| pan(rig, beat).expect("a line"));

    // 取り返したあとで届いた、ちょうどその拍の動き。1 拍あとで線に戻す。
    let mut rig = given_back(true);
    rig.play(3 * BLOCK_MS);
    let at = rig.now() - 3 * BLOCK_MS;
    rig.hand("hand", HandGrip::Held, MixParam::Pan, &[(at, -0.5)]);
    rig.play(BEAT_MS - 3 * BLOCK_MS);
    rig.run(resume());
    rig.play(BEAT_MS);
    let _ = finish(&mut rig);
    assert_eq!(heard(&rig), [0.5, 0.5, -0.5, -0.5, -0.5, -0.5, 1.0]);

    // 次に書くブロックの頭が、その拍: 触ってから、取り返す。はじめて触ったのなら、鳴らなかった。
    for touched in [true, false] {
        let mut rig = given_back(touched);
        rig.run(mix(1, MixParam::Pan, -0.5));
        rig.play(2 * BEAT_MS);
        let _ = finish(&mut rig);
        let before = if touched { 0.5 } else { 1.0 };
        let after = [1.0; 5];
        assert_eq!(heard(&rig)[..2], [before; 2], "{touched}");
        assert_eq!(heard(&rig)[2..], after, "{touched}");
    }
}

/// 手が値を持っているトラックが、消えて、元に戻されたら、戻したところから、線のもの: 手の持ったことは、トラックと一緒に消えている。
/// 曲に戻すのを待っていても、消えてすぐに戻しても、消えるより前にもう曲に戻していても。
#[test]
fn a_track_that_was_gone_comes_back_with_its_line() {
    let back = || Command::ArrangeReturn {
        track: Some(1.into()),
        now: false,
    };
    for (asked, returned, gap) in [
        (false, false, BEAT_MS),
        (false, false, 0),
        (true, false, BEAT_MS),
        (true, false, 0),
        (false, true, BEAT_MS),
        (false, true, 0),
    ] {
        let line = song_line(1.into(), MixParam::Pan, &["0:0", "3.1:1"]);
        let mut rig = performing([line]);
        if returned {
            rig.run(back());
        }
        rig.play(4 * BEAT_MS);
        rig.run(mix(1, MixParam::Pan, 0.5));
        rig.play(BEAT_MS / 2);
        if asked {
            rig.run(back());
        }
        rig.run(Command::TrackRemove { track: 1.into() });
        rig.play(gap);
        rig.run(Command::Undo);
        rig.play(2 * BEAT_MS);
        let _ = finish(&mut rig);
        let taken = 4.5 + gap as f64 / BEAT_MS as f64;
        let found = [3.9, 4.1, 4.4, taken + 0.03, taken + 1.0].map(|beat| pan(&rig, beat));
        let expected = [1.0, 0.5, 0.5, 1.0, 1.0];
        assert_eq!(found, expected.map(Some), "{asked} {returned} {gap}");
    }
}

/// 時間で動かせない値は、動き出す前に触ったものでも、あとで変わったら、名前を言う。
#[test]
fn a_value_that_can_have_no_line_is_named_when_it_was_touched_before_the_start() {
    for undone in [false, true] {
        let mut rig = Rig::new(4.0);
        rig.app.execute(&START).expect("recording");
        rig.run(Command::DeviceSetParam {
            track: Host::Track(1.into()),
            device: aoto_core::ParamHome::Device(1.into()),
            param: aoto_core::ParamId::SmpSustain,
            value: ParamValue::Number(0.5),
        });
        rig.run(Command::TransportStart);
        rig.play(BEAT_MS);
        if undone {
            rig.run(Command::Undo);
        }
        rig.play(BEAT_MS);
        let result = finish(&mut rig);
        let named = undone.then_some(KnobLeftOutReason::NotAutomatable);
        assert_eq!(left_out(&result), Vec::from_iter(named));
        assert_eq!(result.knobs, 0);
    }
}

#[derive(Debug, Clone)]
enum Step {
    Launch(usize, usize),
    Stop(usize),
    Return(usize),
    Turn(usize, MixParam, i8),
    Master(i8),
    Resume,
    Play(u64),
}

fn step() -> impl Strategy<Value = Step> {
    let param = prop_oneof![Just(MixParam::Pan), Just(MixParam::VolumeDb)];
    prop_oneof![
        4 => (1..3_usize, 1..3_usize).prop_map(|(track, scene)| Step::Launch(track, scene)),
        1 => (1..3_usize).prop_map(Step::Stop),
        1 => (1..3_usize).prop_map(Step::Return),
        5 => (1..3_usize, param, -8..=0_i8).prop_map(|(track, param, to)| Step::Turn(track, param, to)),
        2 => (-8..=0_i8).prop_map(Step::Master),
        1 => Just(Step::Resume),
        8 => (3..80_u64).prop_map(Step::Play),
    ]
}

fn value(param: MixParam, to: i8) -> f32 {
    let to = f32::from(to);
    if param == MixParam::Pan {
        to / 8.0
    } else {
        to
    }
}

/// `step` をする。返すのは、値が動いたか。
fn take(rig: &mut Rig, step: &Step) -> bool {
    let command = match *step {
        Step::Launch(track, scene) => launch(track, scene),
        Step::Stop(track) => Command::TrackStop {
            track: track.into(),
        },
        Step::Return(track) => Command::ArrangeReturn {
            track: Some(track.into()),
            now: false,
        },
        Step::Turn(track, param, to) => mix(track, param, value(param, to)),
        Step::Master(to) => Command::MasterSetVolume {
            volume_db: value(MixParam::VolumeDb, to),
        },
        Step::Resume => resume(),
        Step::Play(blocks) => {
            rig.play(blocks * BLOCK_MS);
            return false;
        }
    };
    let turns = matches!(step, Step::Turn(..) | Step::Master(_) | Step::Resume);
    rig.run(command);
    turns
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 録った曲は、演奏と 1 ビットも違わない。違ってよいのは、手が動かした前後だけ: 線は、聞こえた時刻の、多くて 1 ブロック前にあり、つまみは
    /// 飛ばずにつながる。
    #[test]
    fn the_song_sounds_like_the_performance_with_its_knobs(
        steps in prop::collection::vec(step(), 4..40),
        master in any::<bool>(),
    ) {
        // 飛ぶのは、起動の境 (拍) ではないところ: 無音のときに起動か停止があると、マスターは、線の飛びをつながずに新しい値を取る。何も
        // 鳴らしていないトラックの停止は、曲には残らない。
        let line = song_line(Host::Master, MixParam::VolumeDb, &["0:-1", "3.1:-3", "6.1:-2"]);
        let mut rig = performing(master.then_some(line));
        let mut turned = Vec::new();
        for step in &steps {
            let at = rig.deck.0.lock().expect("stage").frames;
            if take(&mut rig, step) {
                turned.push(at);
            }
        }
        rig.play(100);
        let result = finish(&mut rig);
        prop_assert_eq!(&result.problem, &None);
        prop_assert_eq!(result.knobs_left_out, []);
        let mut played = rig.deck.0.lock().expect("stage").out.clone();
        // 終わりぎわに起動して、1/16 拍も鳴らなかったクリップは、置けない。
        let blip = usize::from(result.left_out > 0) * 1_500 * 2;
        played.truncate(played.len() - blip);
        let song = song(&rig, played.len() / 2);
        let pairs = played.chunks(2).zip(song.chunks(2)).zip(0_u64..);
        for ((played, song), frame) in pairs {
            let near = |at: &u64| (at.saturating_sub(2 * BLOCK)..at + 5 * BLOCK).contains(&frame);
            let same = played.iter().zip(song).all(|(a, b)| a.to_bits() == b.to_bits());
            prop_assert!(same || turned.iter().any(near), "frame {frame}: {played:?} is not {song:?}, turned at {turned:?}");
        }
    }

    /// ループで回り、どの拍でも、最後に通ったときに聞こえた値が、線になる。動かさずに持っていただけの周も。
    #[test]
    fn around_a_loop_every_beat_keeps_the_value_heard_there_last(
        from in 0..3_u8,
        long in 1..5_u8,
        steps in prop::collection::vec((3..90_u64, -8..=8_i8), 1..12),
        rest in 1..200_u64,
        stalls in any::<bool>(),
    ) {
        let (from, to) = (f64::from(from), f64::from(from + long));
        let mut rig = performing(around(from, to));
        // ブロックごとの、頭の拍と、そこで鳴っていた値。動かした直後の 1 ブロックは、どちらでもよい。
        let mut last: std::collections::BTreeMap<u64, (f64, bool)> = std::collections::BTreeMap::new();
        let mut now = 0.0_f64;
        rig.block();
        let mut play = |rig: &mut Rig, blocks: u64, now: f64, turned: bool| {
            for block in 0..blocks {
                let at = rig.deck.playhead(rig.app.document()).expect("rolling").position;
                // 折り返すブロックを書くまで、報告は範囲の終わりを言う。
                let at = if at.to_f64() >= to { Beats::from_f64(from).expect("beats") } else { at };
                last.insert(at.ticks(), (now, turned && block * BLOCK_MS < SLACK));
                rig.block();
                if block % 5 == 4 {
                    rig.app.tend_performance();
                }
            }
        };
        for (blocks, to) in steps {
            rig.run(mix(1, MixParam::Pan, f32::from(to) / 8.0));
            let to = f64::from(to) / 8.0;
            let turned = to.to_bits() != now.to_bits();
            now = to;
            if stalls {
                rig.deck.0.lock().expect("stage").late = 4;
            }
            play(&mut rig, blocks, now, turned);
        }
        play(&mut rig, rest, now, false);
        let result = finish(&mut rig);
        prop_assert!(result.problem.is_none());
        if result.knobs == 0 {
            return Ok(());
        }
        let block = BLOCK_MS as f64 / BEAT_MS as f64;
        let all: Vec<(f64, (f64, bool))> = last.iter().map(|(at, own)| (Beats::from_ticks(*at).to_f64(), *own)).collect();
        for (index, (beat, (value, loose))) in all.iter().enumerate() {
            // 隣のブロックが違う値なら、境は 1 ブロックまでずれてよい。
            let edges = all[index.saturating_sub(2)..(index + 3).min(all.len())].iter();
            let edge = *loose || edges.clone().any(|own| own.1.0.to_bits() != value.to_bits());
            let found = pan(&rig, beat + block / 2.0).expect("a line");
            prop_assert!(edge || (found - value).abs() < 1e-6, "beat {beat}: {found} is not {value}\n{:?}", rig.project().tracks[0].lines);
        }
    }
}
