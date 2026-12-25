//! ミキサー (ストリップとマスター) の、エンジン全体を通した決まり。
//!
//! - 誰が聞こえるかは、ミュートとソロのすべての組み合わせで、下の規則のとおり。
//! - 聞こえないトラックも、時計と発音は進む: 開いたら、閉じていなかったのと 1 ビットも違わない続きが鳴る。
//! - 値を動かした音は、ブロックをどう切っても同じ。
//! - 頭出し・停止・ループの折り返しをまたいでも、傾斜とメーターは途切れない。メトロノームは、マスターのあとで足し、測らない。
//! - マスターも 0 dB で止めない。メーターは、測るだけで音を変えない。
//!
//! パンの式と傾斜そのものは `src/strip.rs`、メーターの窓は `src/meters.rs` のテスト。

#![cfg(test)]

use aoto_core::{
    Command, Filter, Generation, MixParam, ParamId, SampleRate, Session, SongPosition,
};
use aoto_engine::meters::{Board, Reading};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use proptest::prelude::*;

const RATE: u32 = 48_000;

/// 音量が新しい値に着くまでのフレーム数 (パン・門・マスターも同じ)。
fn ramp() -> usize {
    let smoothing = MixParam::VolumeDb.descriptor().smoothing;
    let frames = smoothing.frames(aoto_core::SampleRate::clamped(RATE));
    usize::try_from(frames).expect("frames")
}
const TRACKS: usize = 3;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        session
            .dispatch(command)
            .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// `pitches` の数だけトラックがあり、どれも、短いノートと長いノートをフィルターに通して鳴らし続ける。
fn band(pitches: &[u8]) -> Session {
    let mut session = Session::default();
    run(
        &mut session,
        &[Command::SceneAdd {
            name: "A".to_owned(),
        }],
    );
    for (index, pitch) in pitches.iter().enumerate() {
        let track = index + 1;
        let note = |start, length, up| Command::NoteAdd {
            track: track.into(),
            scene: 1.into(),
            pitch: pitch + up,
            start,
            length,
            velocity: 110,
        };
        run(
            &mut session,
            &[
                Command::TrackAdd {
                    name: "Voice".to_owned(),
                },
                Command::ClipSet {
                    track: track.into(),
                    scene: 1.into(),
                    name: "Clip".to_owned(),
                },
                note(0.0, 0.1, 0),
                note(0.13, 3.0, 7),
                Command::tune(track, ParamId::Filter, Filter::Lowpass),
                Command::tune(track, ParamId::Resonance, 0.8),
            ],
        );
    }
    run(&mut session, &[Command::SceneLaunch { scene: 1.into() }]);
    session
}

fn mute(track: usize, muted: bool) -> Command {
    Command::TrackSetMute {
        track: track.into(),
        muted,
    }
}

fn solo(track: usize, soloed: bool) -> Command {
    Command::TrackSetSolo {
        track: track.into(),
        soloed,
    }
}

fn mix(track: usize, param: MixParam, value: f32) -> Command {
    Command::TrackSetMix {
        track: track.into(),
        param,
        value,
    }
}

fn with(session: &Session, commands: &[Command]) -> Session {
    let mut session = session.clone();
    run(&mut session, commands);
    session
}

fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(
        Generation::FIRST,
        session.project(),
        session.runtime(),
        RATE,
    )
}

fn play(engine: &mut Engine, session: &Session, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; frames * 2];
    engine.render(&plan(session), &mut out);
    out
}

fn once(session: &Session, frames: usize) -> Vec<f32> {
    play(&mut Engine::new(RATE), session, frames)
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

fn side(samples: &[f32], side: usize) -> Vec<f32> {
    samples.iter().skip(side).step_by(2).copied().collect()
}

fn reading(engine: &Engine) -> Reading {
    let board = Board::default();
    engine.publish_meters(&board);
    board.read().expect("a reading")
}

/// 3 トラックの、ミュートとソロの 64 通りすべて。聞こえるのは「ソロがあればソロのトラック、なければ全部」から、
/// ミュートしたものを除いたもの。音は、聞こえるトラックだけを足したものと 1 ビットも違わない。
#[test]
fn every_combination_of_solo_and_mute_for_three_tracks_follows_the_truth_table() {
    let band = band(&[40, 47, 55]);
    let alone: Vec<Vec<f32>> = (1..=TRACKS)
        .map(|heard| {
            let others: Vec<Command> = (1..=TRACKS)
                .filter(|track| *track != heard)
                .map(|track| Command::TrackStop {
                    track: track.into(),
                })
                .collect();
            once(&with(&band, &others), 600)
        })
        .collect();
    assert!(alone.iter().all(|out| out.iter().any(|x| *x != 0.0)));

    let on = |mask: usize, track: usize| mask >> (track - 1) & 1 == 1;
    let mut seen = std::collections::BTreeMap::new();
    for mutes in 0..8usize {
        for solos in 0..8usize {
            let commands: Vec<Command> = (1..=TRACKS)
                .flat_map(|track| [mute(track, on(mutes, track)), solo(track, on(solos, track))])
                .collect();
            let candidates = if solos == 0 { 0b111 } else { solos };
            let audible = candidates & !mutes;
            let mut expected = vec![0.0f32; 1200];
            for track in (1..=TRACKS).filter(|track| on(audible, *track)) {
                for (sum, x) in expected.iter_mut().zip(&alone[track - 1]) {
                    *sum += x;
                }
            }
            let heard = once(&with(&band, &commands), 600);
            // 閉じたトラックは 0.0 を足す: 符号だけの違い (-0.0) は、音ではない。
            assert!(
                heard.iter().zip(&expected).all(|(a, b)| a == b),
                "ミュート {mutes:03b}、ソロ {solos:03b}: 聞こえるはずなのは {audible:03b}"
            );
            seen.insert((mutes, solos), audible);
        }
    }
    // 規則の書き写しではない、手で決めた答え (右端の桁がトラック 1)。
    for (mutes, solos, audible) in [
        (0b000, 0b000, 0b111),
        (0b001, 0b000, 0b110),
        (0b000, 0b010, 0b010),
        (0b010, 0b010, 0b000),
        (0b001, 0b011, 0b010),
        (0b100, 0b001, 0b001),
        (0b111, 0b111, 0b000),
    ] {
        assert_eq!(seen[&(mutes, solos)], audible, "{mutes:03b} {solos:03b}");
    }
}

/// 閉じているあいだも、時計・発音・フィルターは進む: ミュートやソロを外すと、傾斜のあとは、
/// 1 度も閉じなかったときと 1 ビットも違わない (クリップが頭から鳴り直さない)。
#[test]
fn opening_a_silenced_track_continues_in_time_bit_for_bit() {
    let open = band(&[40, 47]);
    let ramp = ramp();
    for closed in [with(&open, &[mute(1, true)]), with(&open, &[solo(2, true)])] {
        let mut steady = Engine::new(RATE);
        let mut toggled = Engine::new(RATE);
        // 鳴っている途中で閉じる (短いノートの消音も、長いノートの発音も、閉じているあいだに起きる)。
        play(&mut steady, &open, 1_000);
        play(&mut toggled, &open, 1_000);
        let heard = play(&mut toggled, &closed, 9_000);
        let full = play(&mut steady, &open, 9_000);
        assert_ne!(bits(&heard[ramp * 2..]), bits(&full[ramp * 2..]));

        let returning = play(&mut toggled, &open, 4_000);
        let expected = play(&mut steady, &open, 4_000);
        assert_ne!(
            bits(&returning[..ramp * 2]),
            bits(&expected[..ramp * 2]),
            "開くのも、なめらかに"
        );
        assert_eq!(bits(&returning[ramp * 2..]), bits(&expected[ramp * 2..]));
    }
}

/// 音量・パン・門・マスターのどれも、表が決める時間 (5 ms) のあいだは途中の値を通り、そのあとは、最初からその値だったのと同じ。
#[test]
fn every_mixer_change_ramps_and_then_equals_the_final_value() {
    let before = band(&[40]);
    let ramp = ramp();
    for change in [
        mix(1, MixParam::VolumeDb, -12.0),
        mix(1, MixParam::Pan, 0.7),
        mute(1, true),
        Command::MasterSetVolume { volume_db: -9.0 },
    ] {
        let after = with(&before, std::slice::from_ref(&change));
        let mut engine = Engine::new(RATE);
        let mut settled = Engine::new(RATE);
        play(&mut engine, &before, 9_000);
        play(&mut settled, &after, 9_000);
        let moving = play(&mut engine, &after, 2_000);
        let target = play(&mut settled, &after, 2_000);
        let distance = |frames: std::ops::Range<usize>| -> f64 {
            let range = frames.start * 2..frames.end * 2;
            let pairs = moving[range.clone()].iter().zip(&target[range]);
            pairs.map(|(a, b)| f64::from((a - b).abs())).sum()
        };
        assert!(distance(0..ramp / 2) > 0.0, "{change:?}: 飛んだ");
        assert_eq!(distance(ramp..2_000), 0.0, "{change:?}: 着いていない");
    }
}

/// 止まっているあいだに動かした値は、次に鳴り始めるとき、最初のサンプルから効く (前の値から滑ってこない)。
#[test]
fn a_track_that_was_stopped_starts_at_its_current_value() {
    let stop = Command::TrackStop { track: 1.into() };
    let launch = Command::SceneLaunch { scene: 1.into() };
    for change in [
        mix(1, MixParam::VolumeDb, -30.0),
        mix(1, MixParam::Pan, 1.0),
        mute(1, true),
    ] {
        let mut early = with(&band(&[40]), std::slice::from_ref(&change));
        let mut late = band(&[40]);
        let (mut a, mut b) = (Engine::new(RATE), Engine::new(RATE));
        // 片方は最初から、もう片方は止まっているあいだに動かす。鳴り始めの位置は同じ。
        play(&mut a, &early, 5_000);
        play(&mut b, &late, 5_000);
        run(&mut early, std::slice::from_ref(&stop));
        run(&mut late, std::slice::from_ref(&stop));
        play(&mut a, &early, 5_000);
        play(&mut b, &late, 5_000);
        run(&mut early, std::slice::from_ref(&launch));
        run(&mut late, &[change.clone(), launch.clone()]);
        let expected = play(&mut a, &early, 2_000);
        let heard = play(&mut b, &late, 2_000);
        assert_eq!(bits(&heard), bits(&expected), "{change:?}");
    }
}

/// マスターも同じ: 何も鳴っていない (発音も余韻もない) ときに動かした値は、次の音の最初のサンプルから効く。
/// 止まっているときも、クリップが次のノートを待っているときも。起動と同じ計画で届いても、前の音量から滑ってこない。
#[test]
fn a_master_moved_in_silence_is_at_its_value_when_the_sound_starts() {
    let master = |volume_db| Command::MasterSetVolume { volume_db };
    let stop = Command::TrackStop { track: 1.into() };
    let launch = Command::SceneLaunch { scene: 1.into() };
    let hear = |changes: &[&[Command]], frames: &[usize], cut: usize| {
        let mut session = band(&[40]);
        let mut engine = Engine::new(RATE);
        let mut heard = Vec::new();
        for (commands, frames) in changes.iter().zip(frames) {
            run(&mut session, commands);
            let mut left = *frames;
            while left > 0 {
                heard.extend(play(&mut engine, &session, left.min(cut)));
                left -= left.min(cut);
            }
        }
        bits(&heard)
    };
    let quiet = master(-70.0);
    // 鳴らして止め、余韻が消えたあと、マスターと起動が同じ計画で届く。
    let launch_quiet = [quiet.clone(), launch.clone()];
    let late: [&[Command]; 3] = [
        std::slice::from_ref(&launch),
        std::slice::from_ref(&stop),
        &launch_quiet,
    ];
    // 止めているあいだに、先に動かしておいたもの。
    let stop_quiet = [stop.clone(), quiet.clone()];
    let frames = [5_000, 48_000, 2_000];
    for cut in [usize::MAX, 13] {
        let heard = hear(&late, &frames, cut);
        let early: [&[Command]; 4] = [
            std::slice::from_ref(&launch),
            std::slice::from_ref(&stop),
            std::slice::from_ref(&quiet),
            std::slice::from_ref(&launch),
        ];
        let expected = hear(&early, &[5_000, 24_000, 24_000, 2_000], cut);
        assert!(
            heard == expected,
            "{cut} フレームずつ: 前の音量から滑っています"
        );
        // 余韻が鳴っているあいだに動かしたら、滑る (音が跳ばない)。
        let sounding = hear(
            &[std::slice::from_ref(&launch), &stop_quiet],
            &[5_000, 300],
            cut,
        );
        let steady = hear(
            &[std::slice::from_ref(&launch), std::slice::from_ref(&stop)],
            &[5_000, 300],
            cut,
        );
        let first = 5_000 * 2;
        let (now, was) = (
            f32::from_bits(sounding[first]),
            f32::from_bits(steady[first]),
        );
        assert!(
            was != 0.0 && (now / was - 1.0).abs() < 0.05,
            "{was} → {now}"
        );
    }
}

/// クリップが次のノートを待っている (鳴っているものがない) あいだに動かしたマスターも、ノートの頭から効く。
#[test]
fn a_master_moved_while_a_clip_waits_is_at_its_value_when_the_note_starts() {
    let waiting = |volume_db: f32| {
        let mut session = Session::default();
        run(
            &mut session,
            &[
                Command::TrackAdd {
                    name: "Voice".to_owned(),
                },
                Command::SceneAdd {
                    name: "A".to_owned(),
                },
                Command::ClipSet {
                    track: 1.into(),
                    scene: 1.into(),
                    name: "Clip".to_owned(),
                },
                Command::NoteAdd {
                    track: 1.into(),
                    scene: 1.into(),
                    pitch: 40,
                    start: 0.1,
                    length: 1.0,
                    velocity: 110,
                },
                Command::TempoSet { bpm: 120.0 },
                Command::SceneLaunch { scene: 1.into() },
                Command::MasterSetVolume { volume_db },
            ],
        );
        session
    };
    let (before, after) = (waiting(0.0), waiting(-70.0));
    // ノートは 2,400 フレームめから。
    let mut engine = Engine::new(RATE);
    assert!(play(&mut engine, &before, 2_350).iter().all(|x| *x == 0.0));
    let heard = play(&mut engine, &after, 1_000);
    let mut settled = Engine::new(RATE);
    play(&mut settled, &after, 2_350);
    let expected = play(&mut settled, &after, 1_000);
    assert!(expected.iter().any(|x| *x != 0.0));
    assert!(bits(&heard) == bits(&expected), "前の音量から滑っています");
}

/// 端まで振ると、反対側はちょうど無音で、こちら側は中央のときと 1 ビットも違わない (大きくならない)。
#[test]
fn hard_pan_silences_one_side_and_leaves_the_other_untouched() {
    let centre = once(&band(&[40]), 3_000);
    assert_eq!(bits(&side(&centre, 0)), bits(&side(&centre, 1)));
    for (pan, near, far) in [(-1.0, 0, 1), (1.0, 1, 0)] {
        let panned = once(&with(&band(&[40]), &[mix(1, MixParam::Pan, pan)]), 3_000);
        assert_eq!(bits(&side(&panned, near)), bits(&side(&centre, near)));
        assert!(side(&panned, far).iter().all(|x| *x == 0.0), "{pan}");
    }
}

/// マスターを上げて 0 dB を超えた音は、そのまま出る: どのサンプルも、上げる前のちょうど同じ倍率。
#[test]
fn the_master_passes_what_is_over_0_db() {
    let loud = with(
        &band(&[40, 40]),
        &[1, 2].map(|track| Command::tune(track, ParamId::GainDb, 12.0)),
    );
    let before = once(&loud, 6_000);
    let after = once(
        &with(&loud, &[Command::MasterSetVolume { volume_db: 6.0 }]),
        6_000,
    );
    assert!(before.iter().any(|x| x.abs() > 1.0), "和が 0 dB を超える");
    let gain = 10f64.powf(6.0 / 20.0);
    for (a, b) in before.iter().zip(&after) {
        let expected = f64::from(*a) * gain;
        assert!((f64::from(*b) - expected).abs() <= expected.abs() * 1e-6);
    }
}

/// アームは印だけ: 音は 1 ビットも変わらない。
#[test]
fn arming_a_track_does_not_change_the_sound() {
    let band = band(&[40, 47]);
    let armed = with(
        &band,
        &[Command::TrackSetArm {
            track: 1.into(),
            armed: true,
        }],
    );
    assert_eq!(bits(&once(&armed, 3_000)), bits(&once(&band, 3_000)));
}

/// メーターの RMS は、書かれた音から直接計算したもの (ピークではない)。左右は別々。
#[test]
fn the_meter_rms_is_the_rms_of_the_samples_that_were_written() {
    let session = with(&band(&[40, 47]), &[mix(1, MixParam::Pan, -0.5)]);
    let mut engine = Engine::new(RATE);
    let out = play(&mut engine, &session, 4_000);
    let master = reading(&engine).master();
    for at in 0..2 {
        let samples = side(&out, at);
        let sum: f64 = samples.iter().map(|x| f64::from(*x).powi(2)).sum();
        let rms = (sum / samples.len() as f64).sqrt();
        assert!(rms > 0.0 && (f64::from(master.rms[at]) - rms).abs() < 1e-6);
        assert!(master.rms[at] < master.peak[at] * 0.9);
    }
    assert!(master.rms[0] > master.rms[1]);
}

/// ソロは、鳴っているかどうかによらない: 止まっているトラックのソロも、ほかのトラックを黙らせる。
#[test]
fn a_soloed_but_stopped_track_still_silences_the_others() {
    let stopped = with(&band(&[40, 47]), &[Command::TrackStop { track: 2.into() }]);
    assert!(once(&stopped, 3_000).iter().any(|x| *x != 0.0));
    let soloed = with(&stopped, &[solo(2, true)]);
    assert!(once(&soloed, 3_000).iter().all(|x| *x == 0.0));
}

/// 鳴るものがない区間 (クリップが次のノートを待っていて、余韻もない) は、チェーンにもストリップにも通さない。
/// 余韻のあるあいだと、鳴っているあいだは通す。
#[test]
fn a_track_waiting_for_its_next_note_is_not_mixed() {
    let mut session = band(&[40, 47]);
    run(
        &mut session,
        &[
            Command::ClipSetLength {
                track: 1.into(),
                scene: 1.into(),
                beats: 64.0,
            },
            Command::TrackStop { track: 2.into() },
        ],
    );
    let plan = plan(&session);
    let mut engine = Engine::new(RATE);
    let mut block = [0.0f32; 256];
    engine.render(&plan, &mut block);
    assert_eq!(engine.work().mixed_frames, 128, "鳴っている");
    for _ in 0..4_000 {
        engine.render(&plan, &mut block);
    }
    assert!(block.iter().all(|x| *x == 0.0));
    assert_eq!(engine.work().mixed_frames, 0, "次のノートを待っている");
}

/// メーターが出すのは、ストリップを出たあとのトラックと、最後の出力の大きさ。
#[test]
fn meters_report_the_track_after_its_strip_and_the_output_after_the_master() {
    let peak =
        |out: &[f32]| [0, 1].map(|at| side(out, at).iter().fold(0f32, |m, x| m.max(x.abs())));
    let quiet = with(
        &band(&[40, 47]),
        &[
            mix(1, MixParam::VolumeDb, -6.0),
            mix(1, MixParam::Pan, -1.0),
            mute(2, true),
        ],
    );
    let session = with(&quiet, &[Command::MasterSetVolume { volume_db: 6.0 }]);
    let ids: Vec<_> = session.project().tracks.iter().map(|t| t.id).collect();
    let mut engine = Engine::new(RATE);
    let out = play(&mut engine, &session, 4_000);
    let reading = reading(&engine);
    assert_eq!(reading.master().peak, peak(&out));
    // マスターの音量は、トラックのメーターには入らない。
    assert_eq!(reading.track(ids[0]).peak, peak(&once(&quiet, 4_000)));
    assert_eq!(reading.track(ids[0]).peak[1], 0.0);
    assert_eq!(reading.track(ids[1]).peak, [0.0; 2], "ミュートしたトラック");
    let over = out.iter().filter(|x| x.abs() > 1.0).count();
    assert_eq!(reading.master().over, u64::try_from(over).expect("count"));
}

/// 契約の境を、エンジンの外から: 読む直前 (フレーム 2399) に終わったピークは、2400 で読めて、そのあと
/// 0.4 秒 (19,200 フレーム) たつ手前まで残る。
#[test]
fn a_peak_just_before_a_read_survives_400_ms_of_silence() {
    // 2,399 フレームの無音のあと、1 フレームだけ (ノートの途中から) 鳴らし、トラックごと消す (余韻も残らない)。
    let session = band(&[40]);
    let silent = with(&session, &[Command::TrackStop { track: 1.into() }]);
    let mut engine = Engine::new(RATE);
    play(&mut engine, &silent, 2_399);
    engine.locate(aoto_core::SampleFrame::new(300));
    let heard = play(&mut engine, &session, 1);
    let peak = heard[0].abs();
    assert!(peak > 0.0);
    let nothing = with(&session, &[Command::TrackRemove { track: 1.into() }]);
    for (wait, expected) in [(0, peak), (16_800, peak), (2_399, peak), (1, 0.0)] {
        assert!(play(&mut engine, &nothing, wait).iter().all(|x| *x == 0.0));
        assert_eq!(reading(&engine).master().peak[0], expected, "+{wait}");
    }
}

fn at(beats: f64) -> SongPosition {
    SongPosition::Beats(beats)
}

/// `band` を、短い範囲 (1/4 拍 = 6,000 フレーム) で回す。
fn looping(pitches: &[u8]) -> Session {
    with(
        &band(pitches),
        &[
            Command::LoopSet {
                start: at(0.5),
                end: at(0.75),
            },
            Command::LoopSetEnabled { enabled: true },
        ],
    )
}

/// 値を動かしてから、折り返しか頭出しまでのフレーム数 (傾斜は 240 フレーム)。
const LEAD: usize = 100;

/// 傾斜の途中で折り返しても、頭出ししても、値は途切れず、やり直しにも飛ばしにもならない: 動かしてから何フレームめの
/// 音量かは、何も起きなかったときと同じ。音量・パン・ミュート・ほかのトラックのソロ・マスターのどれも。
#[test]
fn a_ramp_runs_on_across_a_loop_wrap_and_a_seek() {
    // 2 本めは鳴らないトラック (ソロにするためだけにある)。
    let base = with(&band(&[40, 47]), &[Command::TrackStop { track: 2.into() }]);
    let looped = with(
        &base,
        &[
            Command::LoopSet {
                start: at(0.5),
                end: at(0.75),
            },
            Command::LoopSetEnabled { enabled: true },
        ],
    );
    let seek = Command::TransportSeek { position: at(1.0) };
    // 動かしてからの、フレームごとの左の音量 (動かさなかった音との比。小さすぎて比べられないフレームは `None`)。
    let gains = |session: &Session, change: &Command, jump: Option<&Command>| {
        let hear = |changed: bool| {
            let mut session = session.clone();
            let mut engine = Engine::new(RATE);
            // 0.75 拍 (18,000 フレーム) の手前まで。
            play(&mut engine, &session, 18_000 - LEAD);
            if changed {
                run(&mut session, std::slice::from_ref(change));
            }
            let mut heard = play(&mut engine, &session, LEAD);
            run(&mut session, jump.map_or(&[], std::slice::from_ref));
            heard.extend(play(&mut engine, &session, 400));
            (side(&heard, 0), engine.work().jumps)
        };
        let ((moved, jumps), (still, _)) = (hear(true), hear(false));
        let gains: Vec<Option<f32>> = moved
            .iter()
            .zip(&still)
            .map(|(a, b)| (b.abs() > 1e-3).then(|| a / b))
            .collect();
        (gains, jumps)
    };
    for change in [
        mix(1, MixParam::VolumeDb, -24.0),
        mix(1, MixParam::Pan, 0.8),
        mute(1, true),
        solo(2, true),
        Command::MasterSetVolume { volume_db: -24.0 },
    ] {
        let (plain, none) = gains(&base, &change, None);
        assert_eq!(none, 0);
        let (wrapped, wraps) = gains(&looped, &change, None);
        assert_eq!(wraps, 1, "折り返しが、傾斜の途中にない");
        let (sought, _) = gains(&base, &change, Some(&seek));
        for (name, jumped) in [("折り返し", wrapped), ("頭出し", sought)] {
            let mut compared = 0;
            for (frame, (a, b)) in jumped.iter().zip(&plain).enumerate() {
                if let (Some(a), Some(b)) = (a, b) {
                    assert!(
                        (a - b).abs() < 1e-3,
                        "{change:?}, {name}, {frame} フレームめ: {a} と {b}"
                    );
                    compared += usize::from((LEAD..240).contains(&frame));
                }
            }
            assert!(compared > 70, "{change:?}, {name}: 比べた数 {compared}");
        }
    }
}

/// 閉じたトラックは、折り返しても頭出ししても閉じたまま。開くと、1 度も閉じなかったのと 1 ビットも違わない続きが鳴る。
#[test]
fn a_silenced_track_stays_silent_across_wraps_and_seeks_and_reopens_in_time() {
    let open = looping(&[40]);
    let ramp = usize::try_from(
        MixParam::VolumeDb
            .descriptor()
            .smoothing
            .frames(SampleRate::clamped(RATE)),
    )
    .expect("frames");
    let seek = [Command::TransportSeek { position: at(0.6) }];
    let (mut steady, mut toggled) = (Engine::new(RATE), Engine::new(RATE));
    let (mut open, mut closed) = (open.clone(), with(&open, &[mute(1, true)]));
    play(&mut steady, &open, 20_000);
    assert!(play(&mut toggled, &closed, 20_000)
        .iter()
        .all(|x| *x == 0.0));
    run(&mut open, &seek);
    run(&mut closed, &seek);
    play(&mut steady, &open, 20_000);
    assert!(play(&mut toggled, &closed, 20_000)
        .iter()
        .all(|x| *x == 0.0));
    let returning = play(&mut toggled, &open, 9_000);
    let expected = play(&mut steady, &open, 9_000);
    assert_eq!(bits(&returning[ramp * 2..]), bits(&expected[ramp * 2..]));
    assert!(expected.iter().any(|x| *x != 0.0));
}

/// 曲が止まっているあいだ (と、カウントインのあいだ) に動かした値は、動き出した最初のサンプルから効く。
#[test]
fn a_value_moved_while_the_transport_is_held_is_there_when_the_song_moves() {
    for change in [
        mix(1, MixParam::VolumeDb, -30.0),
        mute(1, true),
        Command::MasterSetVolume { volume_db: -30.0 },
    ] {
        for during_count_in in [false, true] {
            // `early` なら、鳴らす前から動かしておく。
            let hear = |early: bool| {
                let mut session = band(&[40]);
                let mut engine = Engine::new(RATE);
                let moved = std::slice::from_ref(&change);
                if early {
                    run(&mut session, moved);
                }
                run(&mut session, &[Command::CountInSet { bars: 1 }]);
                play(&mut engine, &session, 5_000);
                run(&mut session, &[Command::TransportStop]);
                play(&mut engine, &session, 48_000);
                if !early && !during_count_in {
                    run(&mut session, moved);
                }
                run(&mut session, &[Command::TransportStart]);
                play(&mut engine, &session, 5_000);
                assert!(engine.is_counting_in());
                if !early && during_count_in {
                    run(&mut session, moved);
                }
                // 1 小節 = 96,000 フレーム。数え終わるのは、計画が替わらないブロックの途中。
                bits(&play(&mut engine, &session, 95_000))
            };
            assert!(hear(false) == hear(true), "{change:?} {during_count_in}");
        }
    }
}

/// メトロノームは、マスターを通ったあとで足す: マスターにも、ミュートにもソロにもよらない。
#[test]
fn the_click_enters_after_the_master_and_no_mixer_value_reaches_it() {
    let clicking = |commands: &[Command]| {
        let mut session = with(
            &looping(&[40, 47]),
            &[Command::MetronomeSetEnabled { enabled: true }],
        );
        run(&mut session, commands);
        bits(&once(&session, 60_000))
    };
    let silence = [mute(1, true), mute(2, true)];
    let alone = clicking(&silence);
    assert!(alone.iter().any(|x| f32::from_bits(*x) != 0.0));
    for volume_db in [-70.0, 6.0] {
        let master = Command::MasterSetVolume { volume_db };
        let [first, second] = silence.clone();
        assert!(clicking(&[first, second, master]) == alone, "{volume_db}");
    }
}

/// メーターは、折り返しと頭出しをまたいで、書いた曲の音をそのまま測る。メトロノームは数えない: 入れても切っても、
/// トラックもマスターも、1 ビットも同じ値。
#[test]
fn meters_follow_the_song_across_wraps_and_seeks_and_never_count_the_click() {
    let peak =
        |out: &[f32]| [0, 1].map(|at| side(out, at).iter().fold(0f32, |m, x| m.max(x.abs())));
    let measure = |click: bool| {
        let mut session = with(
            &looping(&[40, 47]),
            &[
                Command::MasterSetVolume { volume_db: 6.0 },
                Command::MetronomeSetLevel { db: 6.0 },
                Command::MetronomeSetEnabled { enabled: click },
            ],
        );
        let ids: Vec<_> = session.project().tracks.iter().map(|t| t.id).collect();
        let mut engine = Engine::new(RATE);
        // 0.4 秒より短いので、窓には、書いた音がすべて入っている (折り返し 1 回と、頭出し)。
        let mut heard = play(&mut engine, &session, 16_000);
        run(
            &mut session,
            &[Command::TransportSeek { position: at(0.74) }],
        );
        heard.extend(play(&mut engine, &session, 3_000));
        assert!(engine.work().jumps > 0);
        let reading = reading(&engine);
        (
            heard,
            reading.master(),
            ids.iter().map(|id| reading.track(*id)).collect::<Vec<_>>(),
        )
    };
    let (plain, master, tracks) = measure(false);
    let (clicked, clicked_master, clicked_tracks) = measure(true);
    assert_eq!(master.peak, peak(&plain));
    let over = plain.iter().filter(|x| x.abs() > 1.0).count();
    assert_eq!(master.over, u64::try_from(over).expect("count"));
    assert!(tracks.iter().all(|level| level.peak[0] > 0.0));
    assert_ne!(bits(&plain), bits(&clicked), "メトロノームが鳴っていない");
    assert_eq!((master, tracks), (clicked_master, clicked_tracks));
}

/// ミキサーの編集と、再生の出入り (頭出し、停止、ループの折り返し、メトロノーム)。
fn mixer_edit() -> impl Strategy<Value = Command> {
    let track = 1usize..=TRACKS;
    prop_oneof![
        3 => (track.clone(), -70i8..=6).prop_map(|(t, db)| mix(t, MixParam::VolumeDb, f32::from(db))),
        3 => (track.clone(), -10i8..=10).prop_map(|(t, pan)| mix(t, MixParam::Pan, f32::from(pan) / 10.0)),
        2 => (track.clone(), any::<bool>()).prop_map(|(t, on)| mute(t, on)),
        2 => (track.clone(), any::<bool>()).prop_map(|(t, on)| solo(t, on)),
        2 => (-70i8..=6).prop_map(|db| Command::MasterSetVolume { volume_db: f32::from(db) }),
        1 => track.prop_map(|t| Command::TrackStop { track: t.into() }),
        1 => Just(Command::SceneLaunch { scene: 1.into() }),
        1 => Just(Command::Undo),
        1 => Just(Command::TransportStart),
        1 => Just(Command::TransportStop),
        1 => (0u8..4).prop_map(|to| Command::TransportSeek { position: at(f64::from(to) / 4.0) }),
        1 => any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        1 => any::<bool>().prop_map(|enabled| Command::MetronomeSetEnabled { enabled }),
    ]
}

proptest! {
    /// ミキサーを動かしながら鳴らした音は、ブロックをどう切っても、途中で何度メーターを読んでも同じ。
    /// メーターの値も、切り方によらない。
    #[test]
    fn mixer_edits_sound_the_same_however_the_blocks_are_cut_and_the_meters_are_read(
        steps in prop::collection::vec((mixer_edit(), 1usize..900), 1..24),
        cuts in prop::collection::vec(1usize..300, 1..8),
    ) {
        let mut session = looping(&[40, 47, 55]);
        let mut whole = Engine::new(RATE);
        let mut pieces = Engine::new(RATE);
        let board = Board::default();
        let mut cut = cuts.iter().cycle();
        for (command, frames) in steps {
            let _ = session.dispatch(&command);
            let plan = plan(&session);
            let same = plan.clone();
            let mut expected = vec![0.0f32; frames * 2];
            whole.render(&plan, &mut expected);

            let mut actual = Vec::with_capacity(expected.len());
            while actual.len() < expected.len() {
                let left = (expected.len() - actual.len()) / 2;
                let mut block = vec![0.0f32; left.min(*cut.next().expect("cycle")) * 2];
                pieces.render(&same, &mut block);
                pieces.publish_meters(&board);
                prop_assert!(board.read().is_ok());
                actual.extend(block);
            }
            prop_assert_eq!(bits(&actual), bits(&expected), "{:?} のあと", command);
            let (a, b) = (reading(&whole), reading(&pieces));
            prop_assert_eq!(a.master(), b.master());
            for track in &session.project().tracks {
                prop_assert_eq!(a.track(track.id), b.track(track.id));
            }
        }
    }
}
