//! サンプラー (`aoto_engine::voices` の `sampler`) を、エンジンを通して確かめる。
//!
//! - 補間の雑音と折り返しは、サイン波を読んで測る (数値は docs/architecture.md の「サンプラー」と同じ)。
//! - つなぎめ (始まり・終わり・ループ・離す・横取り・停止) に、段差がない。
//! - 途中から鳴らしても、頭から鳴らし続けたのと同じ音になる。

#![cfg(test)]

mod sampler_support;

use aoto_core::{BandSwitch, Command, Instrument, ParamId, ParamValue, SampleFrame, SampleMode};
use aoto_engine::exchange::{exchange, Capacity};
use aoto_engine::plan::RenderPlan;
use aoto_engine::voices::EDGE_SECONDS;
use aoto_engine::Engine;
use aoto_pcm::SoundKey;
use proptest::prelude::*;
use sampler_support::*;

const ON: BandSwitch = BandSwitch::Enabled;
/// 端の立ち上げと消し込みの長さ (エンジンのフレーム)。
const EDGE: usize = 48;
/// 1 拍のフレーム数 (120 BPM)。
const BEAT: usize = 24_000;

/// 周波数 `cycles` (1 フレームに進む周期) のサイン波。
fn sine(cycles: f64, frames: usize) -> Vec<f64> {
    (0..frames)
        .map(|n| (std::f64::consts::TAU * cycles * n as f64).sin())
        .collect()
}

/// 次の `frames` フレーム (左右の組)。
fn render(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<[f32; 2]> {
    let mut out = vec![0.0_f32; frames * 2];
    engine.render(&plan.clone(), &mut out);
    out.as_chunks::<2>().0.to_vec()
}

/// はじめから `frames` フレーム。
fn play(studio: &Studio, frames: usize) -> Vec<[f32; 2]> {
    render(&mut Engine::new(SR), &studio.plan(), frames)
}

fn left(out: &[[f32; 2]]) -> Vec<f64> {
    out.iter().map(|[left, _]| f64::from(*left)).collect()
}

/// でたらめに見える、大きさ 0.5 までの音。
fn noise(seed: u64, frames: usize) -> Vec<f64> {
    let mut state = seed | 1;
    (0..frames)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 40) as f64 / f64::from(1 << 24) - 0.5
        })
        .collect()
}

/// 読み込んだ音が持つ値 (32-bit float)。
#[expect(
    clippy::cast_possible_truncation,
    reason = "桁を落とすのがこの関数の役目"
)]
fn stored(x: f64) -> f32 {
    x as f32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ここで使う値は、小さな正の数だけ"
)]
fn whole(x: f64) -> usize {
    x as usize
}

/// 端の例: 名前、設定、ノートの長さ (拍)。
type Edge = (&'static str, Vec<(ParamId, ParamValue)>, f64);

/// 隣り合うフレームの差の、いちばん大きいもの。
fn steepest(samples: &[f64]) -> f64 {
    let steps = samples.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    steps.fold(0.0, f64::max)
}

/// `samples` にいちばん近い、1 フレームに `cycles` 周期進むサイン波の振幅と、そこからの外れ (振幅で)。
fn fit(samples: &[f64], cycles: f64) -> (f64, f64) {
    let (mut ss, mut sc, mut cc, mut so, mut co) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let wave = |n: usize| (std::f64::consts::TAU * cycles * n as f64).sin_cos();
    for (n, x) in samples.iter().enumerate() {
        let (s, c) = wave(n);
        ss += s * s;
        sc += s * c;
        cc += c * c;
        so += s * x;
        co += c * x;
    }
    let scale = ss * cc - sc * sc;
    let sine = (so * cc - co * sc) / scale;
    let cosine = (co * ss - so * sc) / scale;
    let error = samples.iter().enumerate().map(|(n, x)| {
        let (s, c) = wave(n);
        (x - sine * s - cosine * c).powi(2)
    });
    let error: f64 = error.sum();
    (
        sine.hypot(cosine),
        (2.0 * error / samples.len() as f64).sqrt(),
    )
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

#[test]
fn the_original_key_plays_the_file_as_it_is() {
    let file = [noise(1, 3_000), noise(2, 3_000)];
    for stereo in [true, false] {
        for reverse in [false, true] {
            let channels = if stereo { &file[..] } else { &file[..1] };
            let mut studio = Studio::playing(sound(SR, channels), 4.0, &[(60, 0.0, 1.0, 127)]);
            if reverse {
                studio.set(ParamId::SmpReverse, ON);
            }
            let out = play(&studio, 3_100);
            let at =
                |channel: &Vec<f64>, n: usize| stored(channel[if reverse { 2_999 - n } else { n }]);
            for (n, [l, r]) in out.iter().enumerate().take(3_000 - EDGE) {
                let right = if stereo { &file[1] } else { &file[0] };
                assert_eq!(
                    [*l, *r],
                    [at(&file[0], n), at(right, n)],
                    "frame {n} reverse {reverse}"
                );
            }
            assert!(
                out[3_000..].iter().all(|frame| *frame == [0.0; 2]),
                "区間の先は無音"
            );
        }
    }
}

/// レート `file_rate` のファイルの `hz` のサイン波を、`semitones` 半音移して鳴らした、振幅 (dB。出力で表せない高さなら
/// 負の無限大) と、雑音・鏡像・折り返しの大きさ (dB)。
fn transposed(hz: f64, semitones: i16, file_rate: u32) -> (f64, f64) {
    let cycles = hz / f64::from(file_rate);
    let speed = (f64::from(semitones) / 12.0).exp2() * f64::from(file_rate) / f64::from(SR);
    let frames = 9_000.0 * speed;
    let file = sine(cycles, 2_000 + whole(frames.ceil()));
    let pitch = u8::try_from(60 + semitones).expect("pitch");
    let studio = Studio::playing(sound(file_rate, &[file]), 8.0, &[(pitch, 0.0, 8.0, 127)]);
    let out = left(&play(&studio, 8_000));
    let heard = cycles * speed;
    if heard < 0.5 {
        let (level, error) = fit(&out[1_000..], heard);
        (db(level), db(error))
    } else {
        let sum: f64 = out[1_000..].iter().map(|x| x * x).sum();
        (f64::NEG_INFINITY, db((2.0 * sum / 7_000.0).sqrt()))
    }
}

/// 移調したサイン波の、振幅の誤差と、雑音・折り返しの大きさ (dB)。
#[test]
fn transposing_keeps_noise_and_aliasing_down() {
    let highest = [1_000.0, 5_000.0, 10_000.0, 15_000.0, 18_000.0];
    for (rate, semitones) in [
        (48_000, -24),
        (48_000, -7),
        (48_000, 7),
        (48_000, 12),
        (48_000, 24),
        (44_100, 0),
        (96_000, 0),
    ] {
        for hz in highest {
            let (level, error) = transposed(hz, semitones, rate);
            println!("{rate} Hz file, {semitones:+} st, {hz} Hz: level {level:.2} dB, error {error:.0} dB");
            // ファイルの上限の周波数 (レートの半分) のすぐ下だけは、鏡像が残る (44.1 kHz の 18 kHz が、21.9 kHz に -51 dB)。
            let bound = if hz / f64::from(rate) < 0.4 {
                -78.0
            } else {
                -50.0
            };
            assert!(error < bound, "{rate} {semitones:+} {hz}: {error}");
            let heard = hz * (f64::from(semitones) / 12.0).exp2();
            if heard <= 15_000.0 {
                assert!(level.abs() < 0.2, "{rate} {semitones:+} {hz}: {level}");
            }
        }
    }
}

/// どの高さまで使えるか: ファイルと出力の、低いほうのレートの半分 (`edge`) に対する割合で、遷移帯も含めて掃引する。
/// docs/architecture.md の「使える帯域」の表は、ここが印字したもの。
#[test]
fn the_usable_band_is_what_the_documentation_says() {
    for (rate, semitones) in [
        (48_000, -24),
        (48_000, 12),
        (48_000, 24),
        (44_100, 0),
        (96_000, 0),
        (192_000, 24),
    ] {
        let speed = (f64::from(semitones) / 12.0).exp2() * f64::from(rate) / f64::from(SR);
        // ファイルの中の高さで: ファイルが表せる上限と、出力が表せる上限の、低いほう。
        let edge = f64::from(rate) / 2.0 / speed.max(1.0);
        let mut line = Vec::new();
        for part in [
            0.5, 0.75, 0.8, 0.85, 0.9, 0.95, 1.02, 1.05, 1.1, 1.15, 1.2, 1.25, 1.35,
        ] {
            let hz = edge * part;
            if hz >= f64::from(rate) / 2.0 {
                continue;
            }
            let (level, error) = transposed(hz, semitones, rate);
            line.push(format!("{part}: {level:.1}/{error:.0}"));
            if part <= 0.75 {
                assert!(
                    level.abs() < 0.2 && error < -78.0,
                    "{semitones} {part}: {level} {error}"
                );
            }
            if part >= 1.25 {
                assert!(error < -75.0, "{semitones} {part}: {error}");
            }
        }
        println!(
            "{rate} Hz, {semitones:+} st, edge {edge:.0} Hz (level/error dB): {}",
            line.join(" ")
        );
    }
}

/// 低いサイン波を、波の途中で切った区間で鳴らす。どのつなぎめでも、波そのものの傾き (と、消し込みの傾き) を超えない。
#[test]
fn no_seam_clicks() {
    // 振幅 1、100 Hz: 1 フレームの傾きは 0.0131 まで。1 ms の消し込みは、1 フレームに 1/48、
    // いちばん短い (5 ms) リリースのはじめは、ln(1000) / 240。
    let limit = 0.0131 + 1000.0_f64.ln() / 240.0 + 1e-3;
    let tone = || sound(SR, &[sine(100.0 / 48_000.0, 48_000)]);
    let start = 0.1 + 120.0 / 48_000.0; // 波の山
    let cases: [Edge; 6] = [
        (
            "区間の始まりと終わり",
            vec![(ParamId::SmpEnd, 0.3.into())],
            1.0,
        ),
        ("離す", vec![(ParamId::SmpReleaseMs, 5.0.into())], 0.25),
        (
            "逆再生",
            vec![
                (ParamId::SmpReverse, ON.into()),
                (ParamId::SmpEnd, 0.3.into()),
            ],
            1.0,
        ),
        (
            "ループ",
            vec![
                (ParamId::SmpLoop, ON.into()),
                (ParamId::SmpLoopStart, 0.2.into()),
                (ParamId::SmpLoopEnd, 0.2771.into()),
            ],
            1.0,
        ),
        (
            "つなぐ音が足りないループ",
            vec![
                (ParamId::SmpStart, 0.0.into()),
                (ParamId::SmpLoop, ON.into()),
                (ParamId::SmpLoopEnd, 0.1525.into()),
            ],
            1.0,
        ),
        (
            "短い包絡",
            vec![
                (ParamId::SmpDecayMs, 5.0.into()),
                (ParamId::SmpSustain, 0.2.into()),
            ],
            0.5,
        ),
    ];
    for (what, settings, length) in cases {
        let mut studio = Studio::playing(
            tone(),
            4.0,
            &[(60, 0.0, length, 127), (55, 1.0, length, 127)],
        );
        studio.set(ParamId::SmpStart, stored(start));
        for (param, value) in settings {
            studio.set(param, value);
        }
        let out = left(&play(&studio, 3 * BEAT));
        assert!(out.iter().any(|x| x.abs() > 0.15), "{what}: 鳴っていない");
        assert!(
            steepest(&out) < limit,
            "{what}: {} > {limit}",
            steepest(&out)
        );
    }
}

#[test]
fn stealing_and_stopping_fade() {
    let limit = 0.0131 + 1.0 / EDGE as f64 + 1e-3;
    let tone = sound(SR, &[sine(100.0 / 48_000.0, 96_000)]);
    // 音量の小さい 40 個を重ねる: 8 個が横取りされる。
    let notes: Vec<NoteSpec> = (0..40)
        .map(|n| (60, f64::from(n) * 0.01, 3.0, 127))
        .collect();
    let mut studio = Studio::playing(tone, 4.0, &notes);
    studio.set(ParamId::SmpMode, SampleMode::OneShot);
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), BEAT);
    assert_eq!(engine.census().stolen, 8);
    studio.run(&[Command::TrackStopNow { track: 1.into() }]);
    out.extend(render(&mut engine, &studio.plan(), BEAT));
    let out = left(&out);
    // 32 個が同時に止まるので、傾きも 32 倍まで。横取りは 1 つずつ。
    assert!(steepest(&out[..BEAT - 10]) < 33.0 * 0.0131 + limit);
    assert!(steepest(&out) < 33.0 * limit);
    assert!(
        out[BEAT + 600..].iter().all(|x| *x == 0.0),
        "ワンショットも、止めれば消える"
    );
    assert_eq!(engine.census().sounding, 0);
}

#[test]
fn a_single_cycle_loops_without_a_seam() {
    // 1 周 100 フレーム。0 ms のつなぎでも、足りない音の埋め合わせでも、周期の波のまま続く。
    for reverse in [false, true] {
        for fade in [0.0, 10.0] {
            let cycle = sine(0.01, 100);
            let mut studio = Studio::playing(sound(SR, &[cycle]), 4.0, &[(67, 0.0, 4.0, 127)]);
            studio.set(ParamId::SmpLoop, ON);
            studio.set(ParamId::SmpLoopFadeMs, fade);
            if reverse {
                studio.set(ParamId::SmpReverse, ON);
            }
            let out = left(&play(&studio, 40_000));
            let (level, error) = fit(&out[1_000..], 0.01 * (7.0_f64 / 12.0).exp2());
            assert!(
                (level - 1.0).abs() < 1e-3 && db(error) < -80.0,
                "{level} {}",
                db(error)
            );
        }
    }
}

#[test]
fn a_crossfaded_loop_of_a_steady_tone_is_the_steady_tone() {
    // 1 周 100 フレームの波を、3000 フレームのループで回す: つなぎの重みは、足して 1。
    let mut studio = Studio::playing(
        sound(SR, &[sine(0.01, 10_000)]),
        4.0,
        &[(48, 0.0, 4.0, 127)],
    );
    studio.set(ParamId::SmpLoop, ON);
    studio.set(ParamId::SmpLoopStart, 0.4);
    studio.set(ParamId::SmpLoopEnd, 0.7);
    studio.set(ParamId::SmpLoopFadeMs, 20.0);
    let out = left(&play(&studio, 60_000));
    let (level, error) = fit(&out[1_000..], 0.005);
    assert!(
        (level - 1.0).abs() < 1e-3 && db(error) < -90.0,
        "{level} {}",
        db(error)
    );
    // 続きのない波では、つなぎの真ん中で、前と後ろが半分ずつ混ざる。
    let ramp: Vec<f64> = (0..10_000).map(|n| f64::from(n) / 10_000.0).collect();
    let mut studio = Studio::playing(sound(SR, &[ramp]), 4.0, &[(60, 0.0, 4.0, 127)]);
    studio.set(ParamId::SmpLoop, ON);
    studio.set(ParamId::SmpLoopStart, 0.4);
    studio.set(ParamId::SmpLoopEnd, 0.7);
    studio.set(ParamId::SmpLoopFadeMs, 20.0);
    let out = left(&play(&studio, 20_000));
    assert!((out[6_000] - 0.6).abs() < 1e-3, "つなぎの前は、そのまま");
    assert!((out[7_000 - 480] - f64::midpoint(0.652, 0.352)).abs() < 1e-3);
    assert!(
        (out[7_000] - 0.4).abs() < 1e-3,
        "ちょうど、ループの頭へ続く"
    );
    assert!((out[10_100] - 0.41).abs() < 1e-3, "2 周め");
}

/// 逆再生でも、くり返すのは、ファイルの中の同じ区間 (0.3 から 0.6)。後ろの端から入り、前の端で後ろの端へ戻る。
#[test]
fn a_reversed_loop_repeats_the_same_part_of_the_file() {
    let ramp: Vec<f64> = (0..10_000).map(|n| f64::from(n) / 10_000.0).collect();
    let mut studio = Studio::playing(sound(SR, &[ramp]), 4.0, &[(60, 0.0, 4.0, 127)]);
    studio.set(ParamId::SmpReverse, ON);
    studio.set(ParamId::SmpLoop, ON);
    studio.set(ParamId::SmpLoopStart, 0.3);
    studio.set(ParamId::SmpLoopEnd, 0.6);
    studio.set(ParamId::SmpLoopFadeMs, 5.0);
    let out = left(&play(&studio, 20_000));
    for (frame, value) in [(3_000, 0.7), (6_000, 0.4), (7_000, 0.6), (10_100, 0.59)] {
        let heard = out[frame];
        assert!((heard - value).abs() < 1e-3, "{frame}: {heard} != {value}");
    }
}

#[test]
fn the_envelope_follows_its_times() {
    let flat = sound(SR, &[vec![1.0; 96_000]]);
    let mut studio = Studio::playing(flat, 4.0, &[(60, 0.0, 1.0, 127)]);
    for (param, value) in [
        (ParamId::SmpAttackMs, 100.0),
        (ParamId::SmpDecayMs, 200.0),
        (ParamId::SmpSustain, 0.25),
        (ParamId::SmpReleaseMs, 50.0),
        (ParamId::SmpGainDb, -6.0),
    ] {
        studio.set(param, value);
    }
    let gain = 10.0_f64.powf(-6.0 / 20.0);
    let out = left(&play(&studio, 2 * BEAT));
    let near = |frame: usize, level: f64| {
        assert!(
            (out[frame] - level * gain).abs() < 1e-4,
            "{frame}: {} {level}",
            out[frame]
        );
    };
    near(0, 0.0);
    near(2_400, 0.5);
    near(4_800, 1.0);
    // 指数の形: 真ん中では、残りが √0.001 (に、終わりをそろえる補正)。
    let middle = (0.001_f64.sqrt() - 0.001) / 0.999;
    near(4_800 + 4_800, 0.25 + 0.75 * middle);
    near(4_800 + 9_600, 0.25);
    near(BEAT, 0.25);
    near(BEAT + 1_200, 0.25 * middle);
    assert_eq!(out[BEAT + 2_400], 0.0);
    assert!(out[BEAT + 2_399] > 0.0);
}

#[test]
fn a_one_shot_rings_past_its_note_and_a_gate_does_not() {
    let flat = || sound(SR, &[vec![0.5; 30_000]]);
    let ends = |mode: SampleMode| {
        let mut studio = Studio::playing(flat(), 4.0, &[(60, 0.0, 0.25, 127)]);
        studio.set(ParamId::SmpMode, mode);
        // ワンショットは、ループしない。
        studio.set(ParamId::SmpLoop, ON);
        let out = left(&play(&studio, 40_000));
        out.iter().rposition(|x| *x != 0.0).expect("sound") + 1
    };
    assert_eq!(ends(SampleMode::OneShot), 30_000);
    assert_eq!(ends(SampleMode::Gated), BEAT / 4 + 480);
}

#[test]
fn a_replaced_clip_stops_its_one_shots_and_a_loop_turn_does_not() {
    let flat = sound(SR, &[vec![0.5; 200_000]]);
    let mut studio = Studio::playing(flat, 1.0, &[(60, 0.0, 0.25, 127)]);
    studio.set(ParamId::SmpMode, SampleMode::OneShot);
    let mut engine = Engine::new(SR);
    render(&mut engine, &studio.plan(), 3 * BEAT + 100);
    assert_eq!(
        engine.census().sounding,
        4,
        "クリップが頭に戻っても、鳴り続ける"
    );
    studio.run(&[
        Command::SceneAdd {
            name: "B".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 2.into(),
            name: "Empty".to_owned(),
        },
        Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        },
        Command::ClipLaunch {
            track: 1.into(),
            scene: 2.into(),
        },
    ]);
    let out = render(&mut engine, &studio.plan(), 2_000);
    assert_eq!(engine.census().sounding, 0);
    assert!(out[600..].iter().all(|frame| *frame == [0.0; 2]));
}

/// 起動や停止ではなく、鳴っているクリップそのものを消したときも、離したあとのワンショットは残らない。
#[test]
fn a_cleared_clip_stops_its_one_shots() {
    let flat = sound(SR, &[vec![0.5; 200_000]]);
    let mut studio = Studio::playing(flat, 4.0, &[(60, 0.0, 0.25, 127)]);
    studio.set(ParamId::SmpMode, SampleMode::OneShot);
    let mut engine = Engine::new(SR);
    render(&mut engine, &studio.plan(), BEAT);
    assert_eq!(engine.census().sounding, 1);
    studio.run(&[Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    }]);
    let out = render(&mut engine, &studio.plan(), 2_000);
    assert!(out[600..].iter().all(|frame| *frame == [0.0; 2]));
    assert_eq!(engine.census().sounding, 0);
}

/// 曲を止める、別の位置へ移す、のどちらでも、離したあとのワンショットは残らない。
#[test]
fn stopping_or_moving_the_song_stops_its_one_shots() {
    for command in [
        Command::TransportStop,
        Command::TransportSeek {
            position: aoto_core::SongPosition::from(2.0),
        },
    ] {
        let flat = sound(SR, &[vec![0.5; 200_000]]);
        let mut studio = Studio::playing(flat, 4.0, &[(60, 0.0, 0.25, 127)]);
        studio.set(ParamId::SmpMode, SampleMode::OneShot);
        let mut engine = Engine::new(SR);
        render(&mut engine, &studio.plan(), BEAT);
        assert_eq!(engine.census().sounding, 1);
        studio.run(&[command]);
        let out = render(&mut engine, &studio.plan(), 2_000);
        assert!(out[600..].iter().all(|frame| *frame == [0.0; 2]));
        assert_eq!(engine.census().sounding, 0);
    }
}

/// 消えていく発音の置き場がふさがって、新しいノートを鳴らせないとき、横取りされるはずだった発音は鳴り続ける。
#[test]
fn a_note_that_finds_no_room_leaves_the_sounding_ones_alone() {
    let flat = sound(SR, &[vec![0.5; 96_000]]);
    // 1 フレームに 1 つずつ、100 個。消し込み (48 フレーム) のあいだに、32 個より多く横取りしようとする。
    let notes: Vec<NoteSpec> = (0..100)
        .map(|n| (60, f64::from(n) / BEAT as f64, 3.0, 127))
        .collect();
    let studio = Studio::playing(flat, 4.0, &notes);
    let mut engine = Engine::new(SR);
    let out = left(&render(&mut engine, &studio.plan(), 1_000));
    assert!(engine.census().rejected > 0);
    assert_eq!(out[500], 32.0 * 0.5);
}

#[test]
fn fine_tuning_moves_the_pitch_by_cents() {
    for cents in [-100.0, -35.0, 50.0] {
        let mut studio = Studio::playing(
            sound(SR, &[sine(0.01, 20_000)]),
            4.0,
            &[(60, 0.0, 1.0, 127)],
        );
        studio.set(ParamId::SmpFine, cents);
        let out = left(&play(&studio, 9_000));
        let speed = (f64::from(cents) / 1_200.0).exp2();
        let (level, error) = fit(&out[1_000..], 0.01 * speed);
        assert!((level - 1.0).abs() < 1e-3 && error < 1e-4, "{cents}");
    }
}

#[test]
fn a_change_reaches_the_next_note_only() {
    let notes = [(60, 0.0, 1.0, 127), (60, 2.0, 1.0, 127)];
    let mut studio = Studio::playing(sound(SR, &[vec![0.5; 96_000]]), 4.0, &notes);
    let other = studio.add(sound(SR, &[vec![-0.25; 96_000]]));
    let mut engine = Engine::new(SR);
    render(&mut engine, &studio.plan(), 1_000);
    // 鳴っている途中で、サンプルと区間と音量を変える。
    studio.set(ParamId::SmpStart, 0.5);
    studio.set(ParamId::SmpGainDb, 6.0);
    studio.run(&[Command::TrackSetSample {
        track: 1.into(),
        asset: other.into(),
    }]);
    let out = left(&render(&mut engine, &studio.plan(), 3 * BEAT - 1_000));
    assert!(
        out[..BEAT - 1_000].iter().all(|x| *x == 0.5),
        "鳴っている音は変わらない"
    );
    let second = out[2 * BEAT - 1_000 + 100];
    assert!(
        (second + 0.25 * 10.0_f64.powf(0.3)).abs() < 1e-6,
        "{second}"
    );
    // 取り消せば、もとの音に戻る。
    studio.run(&[Command::Undo, Command::Undo, Command::Undo]);
    let out = left(&play(&studio, 1_000));
    assert_eq!(out[500], 0.5);
}

#[test]
fn a_missing_sound_is_silent_until_the_next_note() {
    let pcm = sound(SR, &[vec![0.5; 96_000]]);
    let mut studio = Studio::new(4.0, &[(60, 0.0, 1.0, 127), (60, 2.0, 1.0, 127)]);
    studio.set(ParamId::Instrument, Instrument::Sampler);
    studio.run(&[LAUNCH]);
    let mut engine = Engine::new(SR);
    let silent = |out: &[[f32; 2]]| out.iter().all(|frame| *frame == [0.0; 2]);
    assert!(
        silent(&render(&mut engine, &studio.plan(), 100)),
        "選んでいない"
    );
    let (asset, content) = studio.declare(&pcm);
    studio.run(&[Command::TrackSetSample {
        track: 1.into(),
        asset: asset.into(),
    }]);
    assert!(
        silent(&render(&mut engine, &studio.plan(), 100)),
        "まだ読めていない"
    );
    studio.put(content, pcm);
    let plan = studio.plan();
    assert!(
        silent(&render(&mut engine, &plan, BEAT)),
        "鳴りかけのノートは、鳴らし直さない"
    );
    assert!(!silent(&render(&mut engine, &plan, 2 * BEAT)));
    // 外せば、次のノートから鳴らない。
    studio.run(&[Command::TrackClearSample { track: 1.into() }]);
    assert!(silent(&play(&studio, 3 * BEAT)));
}

#[test]
fn odd_regions_and_tiny_files_end() {
    let settle = |channels: &[Vec<f64>], settings: &[(ParamId, ParamValue)], pitch: u8| {
        let mut studio = Studio::playing(sound(SR, channels), 4.0, &[(pitch, 0.0, 0.5, 127)]);
        for (param, value) in settings {
            studio.set(*param, *value);
        }
        let mut engine = Engine::new(SR);
        let out = render(&mut engine, &studio.plan(), BEAT);
        assert!(out.iter().flatten().all(|x| x.is_finite()));
        assert_eq!(engine.census().sounding, 0, "{settings:?} {pitch}");
        out.iter().filter(|frame| **frame != [0.0; 2]).count()
    };
    let one = vec![vec![0.5]];
    assert_eq!(settle(&one, &[], 60), 1, "1 フレームのファイル");
    assert!(settle(&one, &[], 0) >= 31, "ゆっくり読めば、長く残る");
    assert!(settle(&one, &[], 127) <= 1);
    let looped = [(ParamId::SmpLoop, ON.into())];
    assert!(
        settle(&one, &looped, 60) > 10_000,
        "1 フレームのループは、同じ値のまま続く"
    );
    assert!(settle(&[noise(3, 7)], &looped, 127) > 10_000);
    let empty = [
        (ParamId::SmpStart, 0.6.into()),
        (ParamId::SmpEnd, 0.4.into()),
    ];
    assert_eq!(
        settle(&[noise(3, 100)], &empty, 60),
        0,
        "空の区間は鳴らない"
    );
    let backwards = [
        (ParamId::SmpLoop, ON.into()),
        (ParamId::SmpLoopStart, 0.6.into()),
        (ParamId::SmpLoopEnd, 0.4.into()),
    ];
    assert_eq!(
        settle(&[vec![0.5; 100]], &backwards, 60),
        100,
        "空のループは、ループしない"
    );
}

#[test]
fn a_tempo_change_moves_the_note_off_and_not_the_sound() {
    let file = noise(9, 96_000);
    let mut studio = Studio::playing(
        sound(SR, std::slice::from_ref(&file)),
        4.0,
        &[(60, 0.0, 1.0, 127)],
    );
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), BEAT / 2);
    studio.run(&[Command::TempoSet { bpm: 240.0 }]);
    out.extend(render(&mut engine, &studio.plan(), BEAT));
    for (n, x) in left(&out).iter().enumerate().take(BEAT / 2 + BEAT / 4) {
        assert_eq!(
            *x,
            f64::from(stored(file[n])),
            "読む速さは、テンポによらない ({n})"
        );
    }
    assert_eq!(
        out[BEAT * 3 / 4 + 480],
        [0.0; 2],
        "消音は、新しいテンポの拍で"
    );
}

#[test]
fn a_note_keeps_reading_when_the_song_loops() {
    // 曲のループ (2 拍) は、4 拍のクリップの途中で折り返す: クリップの時計は続くので、音も続く。
    let file = noise(9, 96_000);
    let mut studio = Studio::playing(
        sound(SR, std::slice::from_ref(&file)),
        4.0,
        &[(60, 0.0, 4.0, 127)],
    );
    studio.run(&[
        Command::LoopSet {
            start: "0".parse().expect("beat"),
            end: "2".parse().expect("beat"),
        },
        Command::LoopSetEnabled { enabled: true },
    ]);
    let out = left(&play(&studio, 3 * BEAT));
    for (n, x) in out.iter().enumerate() {
        assert_eq!(*x, f64::from(stored(file[n])), "{n}");
    }
}

#[test]
fn a_sounding_voice_outlives_its_plan_its_track_and_its_asset() {
    let pcm = sound(SR, &[vec![0.5; 96_000]]);
    let mut studio = Studio::playing(pcm, 4.0, &[(60, 0.0, 4.0, 127)]);
    let bytes = studio.shelf.bytes();
    let mut engine = Engine::new(SR);
    render(&mut engine, &studio.plan(), 100);
    // サンプルを外して、アセットも消す。計画はもうない。発音だけが読んでいる。
    studio.run(&[
        Command::TrackClearSample { track: 1.into() },
        Command::AssetRemove { asset: 1.into() },
    ]);
    let plan = studio.plan();
    let out = render(&mut engine, &plan, 100);
    assert!(out.iter().all(|frame| *frame == [0.5; 2]));
    let limit = studio.shelf.limit();
    assert!(
        studio.shelf.make_room(limit).is_err(),
        "鳴っている音は、手放せない"
    );
    assert_eq!(studio.shelf.bytes(), bytes);
    // 止めて、余韻が終われば、手放せる。
    studio.run(&[Command::TrackStopNow { track: 1.into() }]);
    render(&mut engine, &studio.plan(), 1_000);
    studio.shelf.make_room(limit).expect("no one reads it");
    assert_eq!(studio.shelf.bytes(), 0);
    // 出力を開き直す (エンジンを捨てる) 前後でも同じ。
    let mut studio = Studio::playing(sound(SR, &[vec![0.5; 96_000]]), 4.0, &[(60, 0.0, 4.0, 127)]);
    let mut engine = Engine::new(SR);
    render(&mut engine, &studio.plan(), 100);
    assert!(studio.shelf.make_room(limit).is_err());
    drop(engine);
    studio.shelf.make_room(limit).expect("the engine is gone");
}

/// サンプラーの設定。
fn settings() -> impl Strategy<Value = Vec<(ParamId, ParamValue)>> {
    let switch = || prop::sample::select(vec![BandSwitch::Disabled, ON]);
    (
        (0.0_f32..0.5, 0.3_f32..1.0, switch(), switch()),
        (
            0.0_f32..0.6,
            0.2_f32..1.0,
            prop::sample::select(vec![0.0_f32, 0.3, 5.0, 50.0]),
        ),
        (
            prop::sample::select(vec![0.0_f32, 1.0, 30.0]),
            5.0_f32..200.0,
            0.0_f32..1.0,
            5.0_f32..100.0,
        ),
        prop::sample::select(SampleMode::ALL.to_vec()),
        -100.0_f32..100.0,
    )
        .prop_map(
            |((start, end, reverse, looped), (from, to, fade), (a, d, s, r), mode, fine)| {
                vec![
                    (ParamId::SmpStart, start.into()),
                    (ParamId::SmpEnd, end.into()),
                    (ParamId::SmpReverse, reverse.into()),
                    (ParamId::SmpLoop, looped.into()),
                    (ParamId::SmpLoopStart, from.into()),
                    (ParamId::SmpLoopEnd, to.into()),
                    (ParamId::SmpLoopFadeMs, fade.into()),
                    (ParamId::SmpAttackMs, a.into()),
                    (ParamId::SmpDecayMs, d.into()),
                    (ParamId::SmpSustain, s.into()),
                    (ParamId::SmpReleaseMs, r.into()),
                    (ParamId::SmpMode, mode.into()),
                    (ParamId::SmpFine, fine.into()),
                ]
            },
        )
}

fn configured(
    file: usize,
    stereo: bool,
    settings: &[(ParamId, ParamValue)],
    notes: &[NoteSpec],
) -> Studio {
    let channels = [noise(5, file), noise(6, file)];
    let pcm = sound(44_100, if stereo { &channels } else { &channels[..1] });
    let mut studio = Studio::playing(pcm, 1.0, notes);
    for (param, value) in settings {
        studio.set(*param, *value);
    }
    studio
}

fn notes() -> impl Strategy<Value = Vec<NoteSpec>> {
    prop::collection::vec((36_u8..90, 0.0_f64..0.9, 0.02_f64..0.9, 1_u8..=127), 1..8)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// ブロックをどう切っても、中身の同じ計画に取り替え続けても、1 ビットも変わらない。
    #[test]
    fn blocks_and_equal_plans_change_nothing(
        file in 1_usize..6_000,
        stereo in any::<bool>(),
        settings in settings(),
        notes in notes(),
        sizes in prop::collection::vec(1_usize..700, 1..12),
    ) {
        let studio = configured(file, stereo, &settings, &notes);
        let total = 30_000;
        let whole = play(&studio, total);
        let mut engine = Engine::new(SR);
        let mut pieces = Vec::new();
        for size in sizes.iter().cycle() {
            let size = (*size).min(total - pieces.len());
            pieces.extend(render(&mut engine, &studio.plan(), size));
            if pieces.len() == total {
                break;
            }
        }
        prop_assert!(whole == pieces);
    }

    /// クリップの途中から入っても、頭から鳴らし続けたのと同じ音が続く (1 つのノートで。丸めの違いだけ)。
    #[test]
    fn a_note_entered_midway_sounds_as_if_played_through(
        file in 200_usize..60_000,
        stereo in any::<bool>(),
        settings in settings(),
        pitch in 40_u8..80,
        entry in 1_usize..20_000,
    ) {
        let studio = configured(file, stereo, &settings, &[(pitch, 0.0, 0.95, 127)]);
        let plan = studio.plan();
        let through = play(&studio, 23_000);
        let mut engine = Engine::new(SR);
        engine.locate(SampleFrame::new(entry as u64));
        let entered = render(&mut engine, &plan, 22_000 - entry);
        for (n, (a, b)) in through[entry..].iter().zip(&entered).enumerate() {
            let close = (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) < 1e-6;
            prop_assert!(close, "frame {} + {}: {:?} {:?}", entry, n, a, b);
        }
    }

    /// どんな設定でも、ノートが終わって余韻が過ぎれば、発音は残らない。数はいつも合う。
    #[test]
    fn every_voice_ends(
        file in 1_usize..20_000,
        settings in settings(),
        notes in notes(),
        ran in 1_usize..30_000,
    ) {
        let mut studio = configured(file, false, &settings, &notes);
        let mut engine = Engine::new(SR);
        render(&mut engine, &studio.plan(), ran);
        studio.run(&[Command::TrackStopNow { track: 1.into() }]);
        let out = render(&mut engine, &studio.plan(), 6_000);
        let census = engine.census();
        prop_assert_eq!(census.sounding + census.fading, 0);
        prop_assert_eq!(census.started, census.finished + census.stolen + census.cut);
        prop_assert_eq!(out[5_999], [0.0; 2]);
    }
}

#[test]
fn a_retuned_note_keeps_its_place() {
    let mut studio = Studio::playing(
        sound(SR, &[sine(0.002, 96_000)]),
        4.0,
        &[(60, 0.0, 4.0, 127)],
    );
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), 1_111);
    let clip = studio.session.project().tracks[0].clips[0].as_ref();
    let note = clip.expect("clip").notes()[0].id;
    studio.run(&[Command::NoteMove {
        track: 1.into(),
        scene: 1.into(),
        note: note.into(),
        pitch: 72,
        start: 0.0,
    }]);
    out.extend(render(&mut engine, &studio.plan(), 4_000));
    let out = left(&out);
    assert!(steepest(&out) < 0.002 * 2.0 * std::f64::consts::TAU * 1.01);
    let (level, error) = fit(&out[1_200..], 0.004);
    assert!((level - 1.0).abs() < 1e-3 && error < 1e-4);
    assert_eq!(EDGE as f64, EDGE_SECONDS * f64::from(SR));
}

/// 選んだ区間の外に大きな音があっても、1 つも混ざらない: 外を無音にしたファイルと、同じ音がする。
/// 補間のタップも、ループのつなぎも、逆再生も。
#[test]
fn nothing_outside_the_chosen_region_is_ever_heard() {
    let inside = 12_000..24_000;
    let quiet = noise(5, 36_000);
    let file = |outside: f64| {
        let frames = quiet.iter().enumerate();
        let of = |(n, x): (usize, &f64)| if inside.contains(&n) { *x } else { outside };
        sound(SR, &[frames.map(of).collect()])
    };
    let third = 1.0 / 3.0;
    let loops: [Option<(f64, f64, f32)>; 7] = [
        // 頭のすぐ手前までしかつながず、広い窓のタップは区間の頭をまたぐ。
        Some((third + 0.002, 2.0 * third, 10.0)),
        None,
        Some((0.0, 1.0, 10.0)),
        Some((third, 2.0 * third, 10.0)),
        Some((third + 0.001, 2.0 * third, 10.0)),
        Some((0.4, 2.0 * third, 500.0)),
        Some((third, third + 0.002, 0.0)),
    ];
    for reverse in [false, true] {
        for pitch in [48, 60, 67, 84, 108] {
            for cycle in loops {
                let [loud, silent] = [0.8, 0.0].map(|outside| {
                    let notes = [(pitch, 0.0, 3.0, 127)];
                    let mut studio = Studio::playing(file(outside), 4.0, &notes);
                    studio.set(ParamId::SmpStart, stored(third));
                    studio.set(ParamId::SmpEnd, stored(2.0 * third));
                    if reverse {
                        studio.set(ParamId::SmpReverse, ON);
                    }
                    if let Some((from, to, fade)) = cycle {
                        studio.set(ParamId::SmpLoop, ON);
                        studio.set(ParamId::SmpLoopStart, stored(from));
                        studio.set(ParamId::SmpLoopEnd, stored(to));
                        studio.set(ParamId::SmpLoopFadeMs, fade);
                    }
                    play(&studio, BEAT * 5 / 4)
                });
                let differs = loud.iter().zip(&silent).position(|(a, b)| a != b);
                assert_eq!(differs, None, "{reverse} {pitch} {cycle:?}");
                assert!(silent.iter().any(|frame| frame[0].abs() > 0.02));
            }
        }
    }
}

/// 端が 0 でない音の全域を回しても、折り返しの前後のどちらにも段差がない。周の長さは変わらない。
#[test]
fn a_loop_of_a_sound_that_does_not_end_at_zero_has_no_step() {
    for (reverse, pitch) in [(false, 60), (true, 60), (false, 67), (true, 53)] {
        // ファイルの全域でも、鳴り続ける音の真ん中を切り出した区間でも。
        for cut in [false, true] {
            let flat = sound(SR, &[vec![0.8; if cut { 19_200 } else { 4_800 }]]);
            let mut studio = Studio::playing(flat, 4.0, &[(pitch, 0.0, 4.0, 127)]);
            studio.set(ParamId::SmpLoop, ON);
            if cut {
                studio.set(ParamId::SmpStart, 0.25);
                studio.set(ParamId::SmpEnd, 0.5);
                studio.set(ParamId::SmpLoopStart, 0.25);
                studio.set(ParamId::SmpLoopEnd, 0.5);
            }
            if reverse {
                studio.set(ParamId::SmpReverse, ON);
            }
            let out = left(&play(&studio, 40_000));
            // 1 ms の直線で、0 と 0.8 のあいだを動く。
            // 区間の端では、補間の波打ちも少し乗る。
            let limit = 2.0 * 0.8 / EDGE as f64;
            // 鳴り始めは、録音されたアタックのまま (0.8 から始まる)。見るのは、そのあと。
            let step = steepest(&out[100..]);
            assert!(step < limit, "{pitch}: {step}");
            let around = whole((4_800.0 / ((f64::from(pitch) - 60.0) / 12.0).exp2()).round());
            let low = (1..=4).map(|n| out[(around * n).saturating_sub(2)..][..4].to_vec());
            for turn in low {
                assert!(turn.iter().any(|x| x.abs() < 0.04), "{pitch}: {turn:?}");
            }
            assert!((out[around + around / 2] - 0.8).abs() < 1e-3);
        }
    }
}

/// 長く鳴らし続けたあとに途中から入っても、曲の位置を何分ぶんも飛ばしても、読むところはずれない。
#[test]
fn a_note_entered_after_minutes_reads_the_right_frame() {
    let cycle = 48.0;
    let tone = sound(SR, &[sine(1.0 / cycle, 4_800)]);
    let mut studio = Studio::playing(tone, 1024.0, &[(60, 0.0, 1024.0, 127)]);
    studio.set(ParamId::SmpLoop, ON);
    studio.set(ParamId::SmpLoopFadeMs, 0.0);
    // 350 拍 = 8,400,000 フレームめから。
    studio.run(&[Command::TransportSeek {
        position: aoto_core::SongPosition::from(350.0),
    }]);
    let out = left(&play(&studio, 8_000));
    for (n, x) in out.iter().enumerate().skip(500) {
        let expected = (std::f64::consts::TAU * (n as f64) / cycle).sin();
        assert!((x - expected).abs() < 1e-4, "{n}: {x} {expected}");
    }
}

/// いちばん速い読み方と、いちばん遅いテンポのいちばん長いノートの奥からでも、位置の計算はあふれない。鳴りきった音は鳴らない。
#[test]
fn a_position_at_the_limits_never_overflows() {
    for (rate, key, looped) in [(8_000, 127, false), (8_000, 127, true), (192_000, 0, true)] {
        let mut studio = Studio::playing(
            sound(192_000, &[vec![0.5; 4_000]]),
            1_024.0,
            &[(key, 0.0, 1_024.0, 127)],
        );
        studio.set(ParamId::SmpRoot, if key == 0 { 127.0 } else { 0.0 });
        if looped {
            studio.set(ParamId::SmpLoop, ON);
        }
        studio.run(&[Command::TempoSet { bpm: 20.0 }]);
        let mut engine = Engine::new(rate);
        let mut out = render(&mut engine, &studio.plan_at(rate), 1_000);
        studio.run(&[Command::TransportSeek {
            position: aoto_core::SongPosition::from(1_023.0),
        }]);
        out.extend(render(&mut engine, &studio.plan_at(rate), 1_000));
        let peak = out.iter().map(|frame| frame[0].abs()).fold(0.0, f32::max);
        // 頭出しで、前の音の消え際 (0.5) と新しい音 (0.5) が重なる。
        assert!(peak < 1.1, "{rate} {key} {looped}: {peak}");
        assert_eq!(engine.census().sounding > 0, looped, "{rate} {key}");
    }
}

/// 秒単位のリリースも、決めた長さで、指数の形のまま消える。
#[test]
fn a_release_of_seconds_lasts_as_long_as_it_says() {
    let flat = sound(SR, &[vec![1.0; 480_000]]);
    let mut studio = Studio::playing(flat, 32.0, &[(60, 0.0, 1.0, 127)]);
    studio.set(ParamId::SmpReleaseMs, 4_000.0);
    let out = left(&play(&studio, BEAT + 192_100));
    let shape = |part: f64| (0.001_f64.powf(part) - 0.001) / 0.999;
    for part in [0.01, 0.1, 0.25, 0.5, 0.9] {
        let x = out[BEAT + whole(192_000.0 * part)];
        assert!((x - shape(part)).abs() < 1e-3, "{part}: {x}");
    }
    assert!(out[BEAT + 191_999] > 0.0);
    assert!(out[BEAT + 192_000..].iter().all(|x| *x == 0.0));
}

/// 前の音を読んでいるのが発音の余韻だけで、あいだの計画が一度も使われずに飛ばされても: 余韻のあいだは前の音を手放さず、
/// 余韻が終われば手放せる。解放するのは、どれも制御側。
#[test]
fn a_tail_keeps_its_old_sound_while_plans_are_skipped() {
    let flat = |level: f64| sound(SR, &[vec![level; 96_000]]);
    let mut studio = Studio::playing(flat(0.5), 4.0, &[(60, 0.0, 4.0, 127)]);
    studio.set(ParamId::SmpReleaseMs, 100.0);
    let keys = |studio: &Studio| -> Vec<SoundKey> {
        let assets = &studio.session.project().assets;
        assets.iter().map(|it| SoundKey::from(&it.source)).collect()
    };
    let (mut sender, mut receiver) = exchange::<RenderPlan>(Capacity::of::<8>());
    let mut engine = Engine::new(SR);
    let mut out = vec![0.0; 2_000];
    sender.send(studio.plan());
    engine.render(receiver.latest().expect("a plan"), &mut out);
    // 止めて、音を 2 度替える。1 度めの計画は、音声側が見ないまま飛ばされる。
    studio.run(&[Command::TrackStopNow { track: 1.into() }]);
    for level in [0.25, 0.125] {
        let asset = studio.add(flat(level));
        studio.run(&[Command::TrackSetSample {
            track: 1.into(),
            asset: asset.into(),
        }]);
        sender.send(studio.plan());
    }
    let [first, skipped, last] = keys(&studio)[..] else {
        panic!("three sounds");
    };
    engine.render(receiver.latest().expect("the last plan"), &mut out);
    assert!(out[1_998] > 0.0, "余韻が鳴っている");
    sender.reclaim();
    studio.shelf.trim(0);
    let there = |studio: &Studio| [first, skipped, last].map(|it| studio.shelf.get(&it).is_some());
    assert_eq!(there(&studio), [true, false, true]);
    let before = out[1_998];
    engine.render(receiver.latest().expect("the last plan"), &mut out);
    assert!(out[0] > 0.0 && out[0] <= before, "余韻は続いている");
    engine.render(
        receiver.latest().expect("the last plan"),
        &mut vec![0.0; 20_000],
    );
    assert_eq!(engine.census().sounding, 0);
    studio.shelf.trim(0);
    assert_eq!(there(&studio), [false, false, true]);
}
