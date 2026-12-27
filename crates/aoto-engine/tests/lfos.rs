//! トラックの LFO を、エンジンの外から聴いた決まり。
//!
//! フレームごとの値は `src/lfo/tests.rs` が単純な実装と比べ、ブロックの切り方・同じ計画への取り替え・遅れの補正は
//! `tests/envelopes.rs` の性質テストが (LFO も入れて) 見る。ここで見るのは、曲の位置が跳ぶところ、止まるところ、置ける場所。

#![cfg(test)]

use aoto_core::{Command, DeviceKind, Generation, LaunchQuantize, LfoShape, ParamId, Session};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

const SR: u32 = 48_000;
/// 120 BPM の 1 拍。
const BEAT: usize = 24_000;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR)
}

/// トラック 1 に、鳴りつづけるノートのクリップ。トラック 2 はそれを受けるリターン、3 はグループ。再生している。
fn drone() -> Session {
    let mut s = Session::default();
    let (track, scene) = (1.into(), aoto_core::ClipRef::from(1));
    run(
        &mut s,
        &[
            Command::TempoSet { bpm: 120.0 },
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            },
            Command::SceneAdd { name: "a".into() },
            Command::TrackAdd { name: "1".into() },
            Command::ReturnAdd { name: "r".into() },
            Command::GroupAdd { name: "g".into() },
            Command::TrackSetOutput {
                track,
                group: Some(3.into()),
            },
            Command::SendSet {
                track,
                to: 2.into(),
                level_db: -6.0,
            },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "c".into(),
            },
            Command::ClipSetLength {
                track,
                scene,
                beats: 64.0,
            },
            Command::NoteAdd {
                track,
                scene,
                pitch: 57,
                start: 0.0,
                length: 64.0,
                velocity: 100,
            },
            Command::ClipLaunch { track, scene },
        ],
    );
    s
}

/// `track` の `lfo` 番めとして足し、`target` を `depth` だけ動かす。
fn sway(
    s: &mut Session,
    track: usize,
    lfo: usize,
    how: (LfoShape, &str),
    target: &str,
    depth: f32,
) {
    let track = track.into();
    let (shape, rate) = (how.0, how.1.parse().unwrap());
    let target = target.parse().unwrap();
    let lfo = lfo.into();
    run(
        s,
        &[
            Command::LfoAdd { track, shape, rate },
            Command::LfoSetDepth {
                track,
                lfo,
                target,
                depth,
            },
        ],
    );
}

fn play(engine: &mut Engine, session: &Session, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    engine.render(&plan(session), &mut out);
    out
}

fn fresh(session: &Session, frames: usize) -> Vec<f32> {
    play(&mut Engine::new(SR), session, frames)
}

/// `with` を `without` で割った、フレームごとの利得。音が 0 に近いフレームは、ない (`None`)。
fn gains(with: &[f32], without: &[f32]) -> Vec<Option<f32>> {
    let pairs = with.chunks(2).zip(without.chunks(2));
    let gain = |(a, b): (&[f32], &[f32])| (b[0].abs() > 1e-3).then(|| a[0] / b[0]);
    pairs.map(gain).collect()
}

/// 続いて測れた 2 フレームの、利得の変わり方の最大。
fn steepest(gains: &[Option<f32>]) -> f32 {
    let steps = gains
        .windows(2)
        .filter_map(|own| Some((own[1]? - own[0]?).abs()));
    steps.fold(0.0, f32::max)
}

fn looped(beats: &str) -> Session {
    let mut s = drone();
    let (start, end) = ("0".parse().unwrap(), beats.parse().unwrap());
    run(
        &mut s,
        &[
            Command::LoopSet { start, end },
            Command::LoopSetEnabled { enabled: true },
        ],
    );
    s
}

/// 曲のループが周期より短いと、折り返しのたびに位相が跳ぶ。値は跳ばずに、つまみと同じ速さで移る。ループが周期の倍数なら、
/// 折り返しは、ほかの拍と区別がつかない。
#[test]
fn a_song_loop_shorter_than_the_period_makes_no_click() {
    let mut steps = Vec::new();
    for beats in ["1", "4"] {
        let plain = looped(beats);
        let mut swayed = plain.clone();
        // 4 拍で 1 周の三角波。1 拍めの終わりでは、いちばん上にいる。
        sway(
            &mut swayed,
            1,
            1,
            (LfoShape::Triangle, "4"),
            "track_mix/volume_db",
            -0.15,
        );
        let gains = gains(&fresh(&swayed, BEAT * 9), &fresh(&plain, BEAT * 9));
        assert!(gains.iter().flatten().count() > BEAT * 7);
        steps.push(steepest(&gains));
    }
    // 跳べば、1 フレームで 0.7 ほど変わる。
    assert!(steps[0] < 0.006, "{steps:?}");
    assert!(steps[0] > 0.001, "跳びを移っていない: {steps:?}");
    // 三角波そのものの傾き。
    assert!(steps[1] < 0.000_2, "{steps:?}");
}

/// 形の飛ぶところも、つまみを動かしたときと同じ時間でつなぐ。飛ぶ幅が狭くても、早くは済ませない。
#[test]
fn a_small_jump_of_a_shape_takes_as_long_as_a_knob() {
    let plain = drone();
    for shape in [LfoShape::SawUp, LfoShape::SawDown, LfoShape::Square] {
        for rate in ["1", "3hz"] {
            let mut swayed = plain.clone();
            // 上下に 3.8 dB。
            sway(
                &mut swayed,
                1,
                1,
                (shape, rate),
                "track_mix/volume_db",
                0.05,
            );
            let gains = gains(&fresh(&swayed, BEAT * 3), &fresh(&plain, BEAT * 3));
            let step = steepest(&gains[BEAT / 2..]);
            // 7.6 dB を 240 フレームで。つまみの速さの上限のままなら、この 10 倍。
            assert!((0.001..0.008).contains(&step), "{shape} {rate}: {step}");
        }
    }
}

/// 鳴っている途中で LFO を足しても、量を変えても、外しても、つまみを動かしたときと同じ時間で移る。
#[test]
fn an_lfo_that_comes_changes_or_goes_while_it_sounds_makes_no_click() {
    // 跳んだままの形: 四角の前半は、いつも上の端。
    let plain = drone();
    let volume = "track_mix/volume_db";
    let depth = |depth| Command::LfoSetDepth {
        track: 1.into(),
        lfo: 1.into(),
        target: volume.parse().unwrap(),
        depth,
    };
    let mut swayed = plain.clone();
    let (mut with, mut without) = (Engine::new(SR), Engine::new(SR));
    let (mut heard, mut bare) = (Vec::new(), Vec::new());
    let mut hear = |swayed: &Session| {
        heard.extend(play(&mut with, swayed, 2_000));
        bare.extend(play(&mut without, &plain, 2_000));
    };
    hear(&swayed);
    let square = (LfoShape::Square, "16");
    sway(&mut swayed, 1, 1, square, volume, -0.1);
    hear(&swayed);
    run(&mut swayed, &[depth(-0.2)]);
    hear(&swayed);
    let lfo = 1.into();
    run(
        &mut swayed,
        &[Command::LfoRemove {
            track: 1.into(),
            lfo,
        }],
    );
    hear(&swayed);
    let gains = gains(&heard, &bare);
    for (what, at) in [("added", 2_000), ("deeper", 4_000), ("removed", 6_000)] {
        let around = &gains[at - 500..at + 1_000];
        let step = steepest(around);
        assert!((0.000_1..0.012).contains(&step), "{what}: {step}");
        // 移り終えるのは、つまみと同じ 5 ms あたり。もっと早くない。
        let moved = around.windows(2).filter(|own| match (own[0], own[1]) {
            (Some(a), Some(b)) => (a - b).abs() > 1e-5,
            _ => false,
        });
        let moved = moved.count();
        assert!(moved > 150, "{what}: {moved}");
    }
}

/// 止めると、値はそこにとどまり、残りの音はそのまま消えていく。もう一度始めると、曲の位置の値になる。
#[test]
fn a_stop_holds_the_value_for_the_tail() {
    let mut plain = drone();
    run(
        &mut plain,
        &[Command::DeviceInsert {
            track: 2.into(),
            position: 1,
            kind: DeviceKind::Reverb,
        }],
    );
    run(
        &mut plain,
        &[Command::TrackSetMix {
            track: 3.into(),
            param: aoto_core::MixParam::VolumeDb,
            value: -70.0,
        }],
    );
    for rate in ["1", "2hz"] {
        let mut swayed = plain.clone();
        sway(
            &mut swayed,
            2,
            1,
            (LfoShape::SawUp, rate),
            "track_mix/volume_db",
            -0.2,
        );
        let mut still = plain.clone();
        let mut engines = [Engine::new(SR), Engine::new(SR)];
        let mut hear = |command: Option<&Command>, frames| {
            let [first, second] = &mut engines;
            for session in [&mut swayed, &mut still] {
                run(session, command.map_or(&[], std::slice::from_ref));
            }
            let (with, without) = (play(first, &swayed, frames), play(second, &still, frames));
            let gains = gains(&with, &without);
            gains.into_iter().flatten().collect::<Vec<_>>()
        };
        let moving = hear(None, BEAT + 5_000);
        assert!(
            (moving[moving.len() - 1] - moving[moving.len() / 2]).abs() > 0.05,
            "{rate}"
        );
        // 遅れて届くところと、つなぎのぶん。
        hear(Some(&Command::TransportStop), 500);
        let tail = hear(None, 6_000);
        assert!(tail.len() > 500, "{rate}: {}", tail.len());
        let (low, high) = tail
            .iter()
            .fold((f32::MAX, 0.0_f32), |(a, b), x| (a.min(*x), b.max(*x)));
        assert!(high - low < 0.002, "{rate}: {low} {high}");
    }
}

/// リターンもグループも揺れる。先が鳴らないもの (ミュート、バイパス) は、揺らしても鳴らない・変わらない。先のない LFO は、
/// 1 ビットも変えない。
#[test]
fn every_kind_of_strip_can_have_one_and_silence_stays_silence() {
    let plain = drone();
    let dry = fresh(&plain, BEAT);
    for track in 1..=3 {
        let mut swayed = plain.clone();
        sway(
            &mut swayed,
            track,
            1,
            (LfoShape::Sine, "0.5"),
            "track_mix/pan",
            0.8,
        );
        assert_ne!(fresh(&swayed, BEAT), dry, "{track}");
        let (track, muted) = (1.into(), true);
        run(&mut swayed, &[Command::TrackSetMute { track, muted }]);
        assert!(fresh(&swayed, BEAT).iter().all(|x| *x == 0.0));
    }
    let mut bypassed = plain.clone();
    let (track, device) = (1.into(), 4.into());
    run(
        &mut bypassed,
        &[Command::DeviceSetBypass {
            track,
            device,
            bypassed: true,
        }],
    );
    let still = fresh(&bypassed, BEAT);
    sway(
        &mut bypassed,
        1,
        1,
        (LfoShape::Square, "20hz"),
        "device_param/4/cutoff_hz",
        1.0,
    );
    assert_eq!(fresh(&bypassed, BEAT), still);
    let mut idle = plain.clone();
    let (shape, rate) = (LfoShape::Sine, aoto_core::LfoRate::Hz(3.0));
    run(
        &mut idle,
        &[Command::LfoAdd {
            track: 1.into(),
            shape,
            rate,
        }],
    );
    assert_eq!(fresh(&idle, BEAT), dry);
}

/// 「オフ」の値は、揺らしてもオフのまま: 1 ビットも変わらない。オンにすれば、揺れる。
#[test]
fn an_lfo_never_turns_on_a_value_that_is_off() {
    let set = |value: f32| Command::DeviceSetParam {
        track: 1.into(),
        device: 3.into(),
        param: ParamId::CrushRateHz,
        value: value.into(),
    };
    for (value, moves) in [(0.0, false), (6_000.0, true)] {
        let mut plain = drone();
        run(&mut plain, &[set(value)]);
        let mut swayed = plain.clone();
        let target = "device_param/3/crush_rate_hz";
        sway(&mut swayed, 1, 1, (LfoShape::Sine, "0.5"), target, 0.5);
        assert_eq!(
            fresh(&swayed, BEAT) != fresh(&plain, BEAT),
            moves,
            "{value}"
        );
    }
}

/// チェーンに挿せるだけのリミッターの、いちばん後ろの値も、書いた拍の音に効く: 曲の時刻の記録は、いちばん長い遅れに足りる。
/// 遅れるのがグループだけでも (前のトラックは、遅れずに読む)。
#[test]
fn the_longest_chain_of_delays_still_reads_its_own_time() {
    let mut chain = drone();
    let most = aoto_core::MAX_DEVICES_PER_TRACK;
    let first = most - chain.project().tracks[0].devices.len();
    // グループには音源がないので、1 つ少ない。
    for (on, position, room) in [(1, 2, first), (3, 1, most - 1)] {
        for lfo in [(LfoShape::SampleHold, "13hz"), (LfoShape::SawDown, "0.125")] {
            let mut plain = chain.clone();
            sway(&mut plain, on, 1, lfo, "track_mix/volume_db", -0.3);
            let mut late = plain.clone();
            for _ in 0..room {
                let steps = [
                    Command::DeviceInsert {
                        track: on.into(),
                        position,
                        kind: DeviceKind::Limiter,
                    },
                    Command::DeviceSetBypass {
                        track: on.into(),
                        device: position.into(),
                        bypassed: true,
                    },
                ];
                run(&mut late, &steps);
            }
            let shift = (plan(&late).latency_frames() - plan(&plain).latency_frames()) as usize;
            // 1 度に書く長さ (1,024) を超える: 記録の長さを 2 の累乗に切り上げた余りでは、足りない。
            assert!(on == 1 || shift > 1_024, "{shift}");
            let (plain, late) = (fresh(&plain, BEAT), fresh(&late, BEAT));
            let pairs = plain.iter().zip(&late[shift * 2..]);
            let worst = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-5, "{on} {lfo:?}: {worst} (shift {shift})");
        }
    }
    run(&mut chain, &[Command::TransportStop]);
}
