//! マスターの曲の時間の線 (`aoto_core::Master::lines`) を、エンジンの外から聴いた決まり。
//!
//! **時計**: 音は、いちばん遅い道のぶんだけ遅れてマスターに着く。マスターの値は、着いた音の拍の値でなければならない。どのトラックにも同じ線を
//! 引いたものと、マスターに 1 つだけ引いたものは、同じ音に同じ量をかけるので、1 フレームでもずれれば違う音になる。

#![cfg(test)]

use std::collections::BTreeMap;

use aoto_core::{
    Command, DeviceKind, Generation, Host, HostRef, LineHome, ParamId, ParamValue, Ref,
    ResumeScope, Session, SongPosition, MAX_LOOKAHEAD_MS,
};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::{Engine, Play};
use proptest::prelude::*;

const SR: u32 = 48_000;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// `host` の、曲の時間の線。
fn along(host: HostRef, to: &str, at: &str) -> Command {
    let points = at.split_whitespace();
    Command::EnvelopeSet {
        track: host,
        scene: LineHome::Song,
        target: to.parse().unwrap(),
        points: points.map(|own| own.parse().unwrap()).collect(),
    }
}

fn insert(track: HostRef, position: usize, kind: DeviceKind) -> Command {
    Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    }
}

fn turn(track: HostRef, device: usize, param: ParamId, value: f32) -> Command {
    Command::DeviceSetParam {
        track,
        device: device.into(),
        param,
        value: ParamValue::Number(value),
    }
}

fn at(beat: f64) -> SongPosition {
    SongPosition::Beats(beat)
}

/// 曲の `places` (拍: 始まり、長さ) で鳴るトラック 2 つ。ノートは、クリップの `note` 拍め。どちらのチェーンも、マスターも、終わりはゲイン。
///
/// `late` なら、トラック 1 とマスターのゲインの前に、先読みするリミッターと、遅れるだけのデバイス。トラック 2 は遅れないので、待つ。
fn band(late: bool, note: f64, places: &[(f64, f64)]) -> Session {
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

/// `host` の、終わりから見て初めのゲイン。
fn gain(session: &Session, host: HostRef) -> String {
    let project = session.project();
    let chain = match host {
        Host::Track(Ref::Position(track)) => &project.tracks[track - 1].devices,
        _ => &project.master.devices,
    };
    let at = chain.iter().position(|own| own.kind() == DeviceKind::Gain);
    format!("device_param/{}/gain_db", at.unwrap() + 1)
}

/// 線を引く先。
#[derive(Debug, Clone, Copy)]
enum To {
    Volume,
    Gain,
}

/// `hosts` のそれぞれに、同じ線を引く編集。
fn lines(session: &Session, hosts: &[HostRef], to: To, points: &str) -> Vec<Command> {
    let line = |host: &HostRef| {
        let target = match to {
            To::Volume => "track_mix/volume_db".to_owned(),
            To::Gain => gain(session, *host),
        };
        along(*host, &target, points)
    };
    hosts.iter().map(line).collect()
}

fn drawn(mut session: Session, hosts: &[HostRef], to: To, points: &str) -> Session {
    let lines = lines(&session, hosts, to, points);
    run(&mut session, &lines);
    session
}

fn tracks() -> [HostRef; 2] {
    [Host::Track(1.into()), Host::Track(2.into())]
}

/// `script` の編集を、そのフレームでしながら鳴らす。`block` フレームずつ書く。
fn play(mut session: Session, script: &[(usize, Vec<Command>)], block: usize) -> Vec<f32> {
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

fn looped() -> Command {
    Command::LoopSet {
        start: at(0.0),
        end: at(1.25),
    }
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|own| own.to_bits()).collect()
}

/// 音のいちばん大きな違い。
fn apart(one: &[f32], other: &[f32]) -> f32 {
    let pairs = one.iter().zip(other);
    pairs.fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

/// 同じ線を、どのトラックにも引いたものと、マスターに 1 つだけ引いたものが、同じ音か。`lines` は、鳴らす前に引く線と、途中 (フレーム) で引き直す線。
/// `next` は、頭の線を 1 フレームだけずらしたもので、違う音にならなければならない。
fn same_on_both(
    places: &[(f64, f64)],
    (first, next, later): (&str, &str, Option<(usize, &str)>),
    script: &[(usize, Vec<Command>)],
    looped: &[Command],
) {
    for late in [false, true] {
        let mut stage = band(late, 0.0, places);
        run(&mut stage, looped);
        for to in [To::Volume, To::Gain] {
            let render = |hosts: &[HostRef], points: &str, block: usize| {
                let own = drawn(stage.clone(), hosts, to, points);
                let redrawn = later.map(|(at, points)| (at, lines(&own, hosts, to, points)));
                let script: Vec<_> = script.iter().cloned().chain(redrawn).collect();
                play(own, &script, block)
            };
            let on_tracks = render(&tracks(), first, 512);
            let on_master = render(&[Host::Master], first, 512);
            let plain = play(stage.clone(), script, 512);
            assert!(apart(&on_master, &plain) > 0.05, "{late} {to:?}");
            let off = apart(&on_tracks, &on_master);
            assert!(off < 2e-6, "{late} {to:?}: {off}");
            // この比べ方は、1 フレームのずれを見分ける。
            let shifted = apart(&on_tracks, &render(&[Host::Master], next, 512));
            assert!(shifted > 1e-5, "{late} {to:?}: {shifted}");
            for block in [1, 64, 701, 4096] {
                let cut = render(&[Host::Master], first, block);
                assert!(bits(&cut) == bits(&on_master), "{late} {to:?} {block}");
            }
        }
    }
}

/// 段のある線は、トラックに引いてもマスターに引いても、同じフレームで効く: 先読みするデバイスがトラックにもマスターにもあって、折り返しても、
/// 頭出ししても、どのブロックの大きさでも。120 BPM では、1 フレームは 1/24000 拍。
#[test]
fn a_step_on_the_master_acts_on_the_same_sample_as_one_on_every_track() {
    let steps = "0:0:hold 0.5:-18:hold 0.9:-3:hold";
    let next = "0:0:hold 0.5000417:-18:hold 0.9000417:-3:hold";
    let seek = vec![Command::TransportSeek { position: at(0.4) }];
    let looped = [looped(), Command::LoopSetEnabled { enabled: true }];
    same_on_both(
        &[(0.0, 16.0)],
        (steps, next, None),
        &[(40_000, seek)],
        &looped,
    );
}

/// 曲を止めても、離した音は、止まった拍の値のまま消えていく。
#[test]
fn the_master_holds_its_value_when_the_song_stops() {
    let (slope, next) = (
        "0:0 1.25:-20 1.3:0",
        "0.0000417:0 1.2500417:-20 1.3000417:0",
    );
    let stop = [(30_000, vec![Command::TransportStop])];
    same_on_both(&[(0.0, 4.0)], (slope, next, None), &stop, &[]);
}

/// 鳴り始めの音も、その拍の値で通る: つまみの値から滑ってこない。
#[test]
fn the_first_sound_passes_the_master_at_the_value_of_its_beat() {
    let (slope, next) = ("0:-40 0.4:0", "0.0000417:-40 0.4000417:0");
    same_on_both(&[(0.0, 2.0)], (slope, next, None), &[], &[]);
    // すき間のあとの音も。すき間で引き直した線は、待たずに効く。
    let (flat, next) = ("0:0:hold 0.1:-6:hold", "0:0:hold 0.1000417:-6:hold");
    let later = Some((35_990, "0:-50 1.5:-50 2.5:0"));
    let places = [(0.0, 0.2), (1.5, 1.0)];
    same_on_both(&places, (flat, next, later), &[], &[]);
}

/// クリップが鳴っていても、まだ音がなければ、引き直したマスターの音量の線は、待たずに効く: はじめから引いてあったのと同じ音。
#[test]
fn a_line_drawn_before_the_first_note_is_there_at_once() {
    for late in [false, true] {
        let stage = band(late, 1.0, &[(0.0, 4.0)]);
        let volume = |points: &str| along(Host::Master, "track_mix/volume_db", points);
        let mut drawn = stage.clone();
        run(&mut drawn, &[volume("0:-50:hold")]);
        let mut open = stage.clone();
        run(&mut open, &[volume("0:0:hold")]);
        let expected = play(drawn, &[], 512);
        let script = [(23_990, vec![volume("0:-50:hold")])];
        assert!(bits(&play(open, &script, 512)) == bits(&expected), "{late}");
        assert!(apart(&expected, &play(stage, &[], 512)) > 0.05);
    }
}

/// 動かない線は、同じ値のつまみと 1 ビットも違わない (0 dB なら、線がないのとも)。つまみがどこにあっても。
#[test]
fn a_line_that_stays_is_the_knob_at_that_value_bit_for_bit() {
    let knob = |volume_db: f32| Command::MasterSetVolume { volume_db };
    for late in [false, true] {
        let stage = band(late, 0.0, &[(0.0, 4.0)]);
        let with = |commands: &[Command]| {
            let mut own = stage.clone();
            run(&mut own, commands);
            bits(&play(own, &[], 512))
        };
        let plain = with(&[]);
        for value in [0.0_f32, -6.0, -7.3, 5.1, -69.9, -70.0] {
            let expected = with(&[knob(value)]);
            assert_eq!(expected == plain, value == 0.0, "{value}");
            let line = along(Host::Master, "track_mix/volume_db", &format!("0:{value}"));
            for away in [0.0, -20.0] {
                let drawn = with(&[knob(away), line.clone()]);
                assert!(drawn == expected, "{late} {value} {away}");
            }
        }
    }
}

/// 手で触れば、鳴っているあいだも、次に作る計画から、マスターはつまみの値で鳴る: 線のないマスターで同じつまみを回したのと同じ値に落ち着く。
/// 線に戻せば、線の値に戻る。先読みするデバイスがあっても、音量でもデバイスでも。
#[test]
fn a_hand_on_the_master_sounds_like_the_knob_until_the_line_comes_back() {
    for late in [false, true] {
        let stage = band(late, 0.0, &[(0.0, 4.0)]);
        for to in [To::Volume, To::Gain] {
            let hand = |value: f32| match to {
                To::Volume => Command::MasterSetVolume { volume_db: value },
                To::Gain => {
                    let chain = &stage.project().master.devices;
                    let at = chain.iter().position(|own| own.kind() == DeviceKind::Gain);
                    turn(Host::Master, at.unwrap() + 1, ParamId::GainDb, value)
                }
            };
            let line = |points| drawn(stage.clone(), &[Host::Master], to, points);
            let resume = Command::EnvelopeResume {
                scope: ResumeScope::Track {
                    track: Host::Master,
                },
            };
            // 手 (0.5 秒) と、戻し (1 秒)。なめらかに移るあいだは、比べない。
            let script = [(24_000, vec![hand(-20.0)]), (48_000, vec![resume])];
            let found = play(line("0:-6:hold"), &script, 512);
            let on_line = play(line("0:-6:hold"), &[], 512);
            let by_hand = play(line("0:-20:hold"), &[], 512);
            let settled = 8_000;
            let part = |from: usize, end: usize| 2 * from..2 * end;
            let close = |other: &[f32], at: std::ops::Range<usize>| {
                let off = apart(&found[at.clone()], &other[at.clone()]);
                assert!(off < 2e-4, "{late} {to:?} {at:?}: {off}");
            };
            close(&on_line, part(0, 24_000));
            close(&by_hand, part(24_000 + settled, 48_000));
            close(&on_line, part(48_000 + settled, 72_000));
            assert!(apart(&on_line, &by_hand) > 0.05, "{late} {to:?}");
        }
    }
}

/// ブロックごとに渡す計画。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plans {
    /// 初めの 1 つのまま。
    One,
    /// 作り直す。長い履歴の置き場は、続くものどうしで分け合う (アプリの作り方)。
    Kept,
    /// 長い履歴の置き場も、毎回新しく作る。ディレイがあると、時間のほとんどがその確保になる。
    Fresh,
}

/// `session` を曲で `frames` フレーム鳴らす。`sizes` を順に使って切り、ブロックごとに `plans` の計画を渡す。
fn cut(session: &Session, frames: usize, sizes: &[usize], plans: Plans) -> Vec<f32> {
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

fn first_difference(one: &[f32], other: &[f32]) -> Option<usize> {
    let same = |(a, b): (&f32, &f32)| a.to_bits() != b.to_bits();
    one.iter().zip(other).position(same).map(|at| at / 2)
}

/// 鳴っているクリップの無音のところで、マスターの線が飛び、そこからノートが鳴る。飛んだフレームに中身が同じ計画が届いても、飛びのつなぎは、
/// 同じだけかかる (配置の頭なら、計画が届かなくても、つながずに新しい値から鳴る)。
#[test]
fn a_jump_of_the_master_in_silence_is_joined_the_same_when_equal_plans_arrive() {
    let quiet = band(false, 0.5, &[(0.0, 4.0)]);
    let stage = drawn(quiet, &[Host::Master], To::Volume, "0:-1:hold 0.5:-12:hold");
    let once = cut(&stage, 24_000, &[480], Plans::One);
    assert!(once[..2 * 12_000].iter().all(|own| *own == 0.0));
    assert!(once[2 * 12_000..].iter().any(|own| *own != 0.0));
    let again = cut(&stage, 24_000, &[480], Plans::Fresh);
    assert_eq!(first_difference(&once, &again), None);
}

/// 音が遅れてマスターに着くなら、無音のあいだに届いた計画も、線を遅れのぶん前で読むための時計を忘れない: 配置の頭で飛ぶ線が、その音より先に
/// 飛ばない。
#[test]
fn equal_plans_in_silence_keep_the_clock_that_a_late_master_reads() {
    for to in [To::Volume, To::Gain] {
        let stage = band(true, 0.0, &[(1.0, 0.5)]);
        let stage = drawn(stage, &[Host::Master], to, "0:-1:hold 1:0");
        for size in [60, 480, 1_000] {
            let once = cut(&stage, 40_000, &[size], Plans::One);
            assert!(once.iter().any(|own| *own != 0.0));
            let again = cut(&stage, 40_000, &[size], Plans::Fresh);
            assert_eq!(first_difference(&once, &again), None, "{to:?} {size}");
        }
    }
}

/// 無音のあと、マスターの線が飛ぶちょうどの拍から鳴る音は、着くのが遅れても、初めのフレームから新しい値で通る: 誰も聞いていない
/// 前の値から、滑ってこない。
#[test]
fn a_jump_of_the_master_where_sound_begins_is_not_heard_when_it_arrives_late() {
    for late in [false, true] {
        for to in [To::Volume, To::Gain] {
            let stage = || band(late, 0.0, &[(1.0, 0.5), (3.0, 0.5)]);
            let jumping = "0:-6:hold 1:0:hold 2:-9:hold 3:0";
            let jumping = drawn(stage(), &[Host::Master], to, jumping);
            let level = drawn(stage(), &[Host::Master], to, "0:0 3:0");
            for size in [60, 480, 1_733] {
                let level = cut(&level, 96_000, &[size], Plans::One);
                assert!(level.iter().any(|own| *own != 0.0));
                for plans in [Plans::One, Plans::Fresh] {
                    let own = cut(&jumping, 96_000, &[size], plans);
                    let differs = first_difference(&own, &level);
                    assert_eq!(differs, None, "{late} {to:?} {size} {plans:?}");
                }
            }
        }
    }
}

/// 止めて、鳴り終わってから、線が飛ぶちょうどの拍から鳴らし直しても同じ: 止めたところの値から、滑ってこない。
#[test]
fn a_song_started_again_where_the_line_of_the_master_jumps_sounds_with_the_new_value() {
    let script = [
        (12_000, vec![Command::TransportStop]),
        (
            48_000,
            vec![
                Command::TransportSeek { position: at(1.0) },
                Command::TransportStart,
            ],
        ),
    ];
    for late in [false, true] {
        for to in [To::Volume, To::Gain] {
            let stage = || band(late, 0.0, &[(0.0, 2.0)]);
            let jumping = drawn(stage(), &[Host::Master], to, "0:-6:hold 1:0");
            let level = drawn(stage(), &[Host::Master], to, "0:0 1:0");
            for block in [60, 480, 1_733] {
                let own = play(jumping.clone(), &script, block);
                let level = play(level.clone(), &script, block);
                let again = 2 * 48_000;
                assert!(level[again - 200..again].iter().all(|own| *own == 0.0));
                assert!(level[again..].iter().any(|own| *own != 0.0));
                let differs = first_difference(&own[again..], &level[again..]);
                assert_eq!(differs, None, "{late} {to:?} {block}");
            }
        }
    }
}

/// 半拍を単位にした、すき間と長さの並びから、配置 (拍: 始まり、長さ)。
fn spread(places: &[(u32, u32)]) -> Vec<(f64, f64)> {
    let mut from = 0;
    let place = |(gap, length): &(u32, u32)| {
        let start = from + gap;
        from = start + length;
        (f64::from(start) / 2.0, f64::from(*length) / 2.0)
    };
    places.iter().map(place).collect()
}

/// 1/4 拍ごとの点 (値と、段か) の線。
fn written(points: &BTreeMap<u32, (i32, bool)>) -> String {
    let point = |(at, (value, hold)): (&u32, &(i32, bool))| {
        let shape = if *hold { ":hold" } else { "" };
        format!("{}:{value}{shape}", f64::from(*at) / 4.0)
    };
    let points: Vec<_> = points.iter().map(point).collect();
    points.join(" ")
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// 中身が同じ計画に、ブロックごとに取り替えても、取り替えなかったときと 1 ビットも違わない。マスターの線 (音量か、ゲイン) があり、曲の
    /// ところどころが無音で、手が触っていても、線のないマスターでも同じ。
    #[test]
    fn equal_plans_change_nothing_along_a_line_of_the_master(
        late in any::<bool>(),
        on_volume in any::<bool>(),
        note in prop::sample::select(&[0.0, 0.25, 0.5, 1.75]),
        places in prop::collection::vec((0_u32..4, 1_u32..8), 1..4),
        points in prop::collection::btree_map(0_u32..16, (-24_i32..=6, any::<bool>()), 0..12),
        hand in prop::bool::weighted(0.25),
        // 拍に揃うブロックも: 計画が、線の飛ぶちょうどのフレームに届く。
        sizes in prop_oneof![
            prop::sample::select(&[60_usize, 480, 1_000]).prop_map(|size| vec![size]),
            prop::collection::vec(1_usize..2_000, 1..6),
        ],
    ) {
        let to = if on_volume { To::Volume } else { To::Gain };
        let mut stage = band(late, note, &spread(&places));
        if !points.is_empty() {
            stage = drawn(stage, &[Host::Master], to, &written(&points));
        }
        if hand {
            run(&mut stage, &[Command::MasterSetVolume { volume_db: -9.0 }]);
        }
        let once = cut(&stage, 150_000, &sizes, Plans::One);
        let again = cut(&stage, 150_000, &sizes, Plans::Fresh);
        prop_assert_eq!(first_difference(&once, &again), None);
    }

    /// グループとリターンの線でも同じ。鳴っていないあいだも、ディレイの余韻と遅らせた音だけになっても、計画の取り替えは音に出ない。
    #[test]
    fn equal_plans_change_nothing_along_a_line_of_a_group_and_a_return(
        late in any::<bool>(),
        on_volume in any::<bool>(),
        note in prop::sample::select(&[0.0, 0.25]),
        places in prop::collection::vec((0_u32..5, 1_u32..4), 1..4),
        points in prop::collection::btree_map(0_u32..16, (-24_i32..=6, any::<bool>()), 1..12),
        delay_ms in prop::sample::select(&[5.0_f32, 180.0]),
        size in prop::sample::select(&[60_usize, 480, 1_000, 1_733]),
        plans in prop_oneof![9 => Just(Plans::Kept), 1 => Just(Plans::Fresh)],
    ) {
        let mut stage = band(late, note, &spread(&places));
        let own = [Host::Track(3.into()), Host::Track(4.into())];
        run(&mut stage, &[
            Command::GroupAdd { name: "g".into() },
            Command::ReturnAdd { name: "r".into() },
            Command::TrackSetOutput { track: 1.into(), group: Some(3.into()) },
            Command::SendSet { track: 2.into(), to: 4.into(), level_db: 0.0 },
        ]);
        for host in own {
            run(&mut stage, &[
                insert(host, 1, DeviceKind::Delay),
                turn(host, 1, ParamId::DelayTimeMs, delay_ms),
                insert(host, 2, DeviceKind::Compressor),
                turn(host, 2, ParamId::CompLookaheadMs, MAX_LOOKAHEAD_MS),
                insert(host, 3, DeviceKind::Gain),
            ]);
        }
        let to = if on_volume { To::Volume } else { To::Gain };
        let stage = drawn(stage, &own, to, &written(&points));
        let once = cut(&stage, 150_000, &[size], Plans::One);
        prop_assert!(once.iter().any(|own| *own != 0.0));
        let again = cut(&stage, 150_000, &[size], plans);
        prop_assert_eq!(first_difference(&once, &again), None);
    }
}
