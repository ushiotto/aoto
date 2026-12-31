//! マスターを動かすもの (曲の時間の線と LFO) のテストの、舞台と鳴らし方。

#![cfg(test)]
#![allow(dead_code, reason = "使うテストごとに、使うものが違う")]

use aoto_core::{
    Command, DeviceKind, Generation, Host, HostRef, LineHome, ParamId, ParamValue, Ref, Session,
    SongPosition, MAX_LOOKAHEAD_MS,
};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::{Engine, Play};

pub const SR: u32 = 48_000;

pub fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// `host` の、曲の時間の線。
pub fn along(host: HostRef, to: &str, at: &str) -> Command {
    let points = at.split_whitespace();
    Command::EnvelopeSet {
        track: host,
        scene: LineHome::Song,
        target: to.parse().unwrap(),
        points: points.map(|own| own.parse().unwrap()).collect(),
    }
}

pub fn insert(track: HostRef, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    }
}

pub fn turn(track: HostRef, device: usize, param: ParamId, value: f32) -> Command {
    Command::DeviceSetParam {
        track,
        device: device.into(),
        param,
        value: ParamValue::Number(value),
    }
}

pub fn at(beat: f64) -> SongPosition {
    SongPosition::Beats(beat)
}

/// 曲の `places` (拍: 始まり、長さ) で鳴るトラック 2 つ。ノートは、クリップの `note` 拍め。どちらのチェーンも、マスターも、終わりはゲイン。
///
/// `late` なら、トラック 1 とマスターのゲインの前に、先読みするリミッターと、遅れるだけのデバイス。トラック 2 は遅れないので、待つ。
pub fn band(late: bool, note: f64, places: &[(f64, f64)]) -> Session {
    let mut s = Session::default();
    run(&mut s, &[Command::SceneAdd { name: "s".into() }]);
    for (track, pitch) in [(1, 40), (2, 52)] {
        let own = Host::Track(track.into());
        run(
            &mut s,
            &[
                Command::TrackAdd { name: "t".into() },
                Command::ClipSet {
                    track: track.into(),
                    scene: 1.into(),
                    name: "c".into(),
                },
                Command::NoteAdd {
                    track: track.into(),
                    scene: 1.into(),
                    pitch,
                    start: note,
                    length: 4.0 - note,
                    velocity: 100,
                },
                insert(own, 2, DeviceKind::Gain),
            ],
        );
        for (start, length) in places {
            let place = Command::ArrangeAdd {
                track: track.into(),
                scene: 1.into(),
                start: at(*start),
                length: Some(*length),
            };
            run(&mut s, &[place]);
        }
    }
    run(
        &mut s,
        &[
            insert(Host::Master, 1, DeviceKind::Gain),
            Command::TransportStart,
        ],
    );
    if late {
        for (host, position) in [(Host::Track(1.into()), 2), (Host::Master, 1)] {
            // 履歴の置き場の端数 (1,024 フレーム) に収まらない長さになるように、7 つ。先読みするだけで、下げない。
            let compressor = [
                insert(host, position, DeviceKind::Compressor),
                turn(host, position, ParamId::CompLookaheadMs, MAX_LOOKAHEAD_MS),
                turn(host, position, ParamId::CompRatio, 1.0),
            ];
            for _ in 0..7 {
                run(&mut s, &compressor);
            }
            run(
                &mut s,
                &[
                    insert(host, position, DeviceKind::Limiter),
                    insert(host, position, DeviceKind::Saturator),
                    Command::DeviceSetBypass {
                        track: host,
                        device: position.into(),
                        bypassed: true,
                    },
                ],
            );
        }
    }
    s
}

/// `host` のチェーンの、ゲインの位置 (1 始まり)。
pub fn place(session: &Session, host: HostRef) -> usize {
    let project = session.project();
    let chain = match host {
        Host::Track(Ref::Position(track)) => &project.tracks[track - 1].devices,
        _ => &project.master.devices,
    };
    let at = chain.iter().position(|own| own.kind() == DeviceKind::Gain);
    at.unwrap() + 1
}

/// そのゲインの値。
pub fn gain(session: &Session, host: HostRef) -> String {
    format!("device_param/{}/gain_db", place(session, host))
}

/// 線を引く先。
#[derive(Debug, Clone, Copy)]
pub enum To {
    Volume,
    Gain,
}

/// `hosts` のそれぞれに、同じ線を引く編集。
pub fn lines(session: &Session, hosts: &[HostRef], to: To, points: &str) -> Vec<Command> {
    let line = |host: &HostRef| {
        let target = match to {
            To::Volume => "track_mix/volume_db".to_owned(),
            To::Gain => gain(session, *host),
        };
        along(*host, &target, points)
    };
    hosts.iter().map(line).collect()
}

pub fn drawn(mut session: Session, hosts: &[HostRef], to: To, points: &str) -> Session {
    let lines = lines(&session, hosts, to, points);
    run(&mut session, &lines);
    session
}

pub fn tracks() -> [HostRef; 2] {
    [Host::Track(1.into()), Host::Track(2.into())]
}

/// `script` の編集を、そのフレームでしながら鳴らす。`block` フレームずつ書く。
pub fn play(mut session: Session, script: &[(usize, Vec<Command>)], block: usize) -> Vec<f32> {
    const FRAMES: usize = 72_000;
    let mut engine = Engine::playing(SR, Play::Song);
    let mut out = vec![0.0; 2 * FRAMES];
    let mut from = 0;
    let ends = script.iter().map(|own| own.0).chain([FRAMES]);
    let edits = [&[][..]].into_iter();
    let edits = edits.chain(script.iter().map(|own| own.1.as_slice()));
    for (edits, end) in edits.zip(ends) {
        run(&mut session, edits);
        let plan = RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR);
        for piece in out[2 * from..2 * end].chunks_mut(block * 2) {
            engine.render(&plan, piece);
        }
        from = end;
    }
    out
}

pub fn looped() -> Command {
    Command::LoopSet {
        start: at(0.0),
        end: at(1.25),
    }
}

pub fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|own| own.to_bits()).collect()
}

/// 音のいちばん大きな違い。
pub fn apart(one: &[f32], other: &[f32]) -> f32 {
    let pairs = one.iter().zip(other);
    pairs.fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

/// ブロックごとに渡す計画。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plans {
    /// 初めの 1 つのまま。
    One,
    /// 作り直す。長い履歴の置き場は、続くものどうしで分け合う (アプリの作り方)。
    Kept,
    /// 長い履歴の置き場も、毎回新しく作る。ディレイがあると、時間のほとんどがその確保になる。
    Fresh,
}

/// `session` を曲で `frames` フレーム鳴らす。`sizes` を順に使って切り、ブロックごとに `plans` の計画を渡す。
pub fn cut(session: &Session, frames: usize, sizes: &[usize], plans: Plans) -> Vec<f32> {
    let mut planner = Planner::new(SR);
    let mut plan = || {
        if plans == Plans::Fresh {
            planner = Planner::new(SR);
        }
        let plan = planner.plan(Generation::FIRST, session.project(), session.runtime());
        plan.expect("room for the histories")
    };
    let mut engine = Engine::playing(SR, Play::Song);
    let mut out = vec![0.0; frames * 2];
    let (mut rest, mut held) = (out.as_mut_slice(), plan());
    for size in sizes.iter().cycle() {
        if rest.is_empty() {
            break;
        }
        let (block, later) = rest.split_at_mut((size * 2).min(rest.len()));
        if plans != Plans::One {
            held = plan();
        }
        engine.render(&held, block);
        rest = later;
    }
    out
}

pub fn first_difference(one: &[f32], other: &[f32]) -> Option<usize> {
    let same = |(a, b): (&f32, &f32)| a.to_bits() != b.to_bits();
    one.iter().zip(other).position(same).map(|at| at / 2)
}
