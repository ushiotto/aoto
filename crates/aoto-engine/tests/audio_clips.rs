//! オーディオクリップ (#45) を、エンジンを通して確かめる。
//!
//! 正解 ([`Reference`]) は、定義 (`aoto_core::audio_clip` の先頭) から書いたもの: どのフレームで、ファイルのどこを読むかを、
//! フレームごとに、頭から式で求める。エンジンのコードは 1 つも使わない。音のファイルはゆっくりしたサイン波なので、読む位置が
//! ずれれば、値に出る。

#![cfg(test)]

mod sampler_support;

use aoto_core::{
    ClipParam, ClipRef, Command, DeviceKind, FollowDeed, FollowUnit, Generation, LaunchQuantize,
    Monitor, ParamId, SongPosition,
};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::Engine;
use aoto_pcm::{Pcm, SoundKey};
use proptest::prelude::*;
use sampler_support::*;

/// オーディオトラックの番号 (1 は、[`Studio::new`] が作る、ノートのないトラック)。
const TRACK: usize = 2;
const STEREO: usize = 2;

fn at(scene: usize) -> ClipRef {
    ClipRef::from(scene)
}

fn launch(scene: usize) -> Command {
    Command::ClipLaunch {
        track: TRACK.into(),
        scene: at(scene),
    }
}

fn region(start: u64, end: u64) -> Command {
    Command::ClipSetRegion {
        track: TRACK.into(),
        scene: at(1),
        start,
        end,
    }
}

fn begin(frame: u64) -> Command {
    Command::ClipSetStart {
        track: TRACK.into(),
        scene: at(1),
        frame,
    }
}

fn around(start: u64, end: u64) -> [Command; 2] {
    let (track, scene) = (TRACK.into(), at(1));
    [
        Command::ClipSetLoop {
            track,
            scene,
            start,
            end,
        },
        Command::ClipSetLoopEnabled {
            track,
            scene,
            enabled: true,
        },
    ]
}

fn sound_of(param: ClipParam, value: f32) -> Command {
    Command::ClipSetSound {
        track: TRACK.into(),
        scene: at(1),
        param,
        value,
    }
}

fn length(beats: f64) -> Command {
    Command::ClipSetLength {
        track: TRACK.into(),
        scene: at(1),
        beats,
    }
}

fn seek(beats: f64) -> Command {
    Command::TransportSeek {
        position: SongPosition::Beats(beats),
    }
}

/// `pcm` のクリップを、オーディオトラックのシーン `scene` に置く。
fn place(studio: &mut Studio, pcm: Pcm, scene: usize) {
    let asset = studio.add(pcm);
    studio.run(&[Command::ClipSetAudio {
        track: TRACK.into(),
        scene: scene.into(),
        asset: asset.into(),
        name: None,
    }]);
}

/// 長さ `beats` のクリップ 1 つ。まだ起動していない。
fn with_clip(pcm: Pcm, beats: f64) -> Studio {
    let mut studio = Studio::new(4.0, &[]);
    studio.run(&[
        Command::AudioTrackAdd {
            name: "Loops".to_owned(),
        },
        Command::SceneAdd {
            name: "B".to_owned(),
        },
    ]);
    place(&mut studio, pcm, 1);
    studio.run(&[length(beats)]);
    studio
}

fn render(engine: &mut Engine, plan: &RenderPlan, frames: usize) -> Vec<[f32; 2]> {
    let mut out = vec![0.0_f32; frames * STEREO];
    engine.render(&plan.clone(), &mut out);
    out.as_chunks::<STEREO>().0.to_vec()
}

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

#[expect(
    clippy::cast_possible_truncation,
    reason = "読み込んだ音は 32-bit float"
)]
fn stored(x: f64) -> f32 {
    x as f32
}

fn mono(samples: Vec<f64>) -> Pcm {
    sound(SR, &[samples])
}

/// 1 フレームに `cycles` 周期進む波の、位置 `at` での値。
fn wave(cycles: f64, at: f64) -> f64 {
    0.5 * (std::f64::consts::TAU * cycles * at).sin()
}

/// 隣り合うフレームの差の、いちばん大きいもの。
fn steepest(samples: &[f64]) -> f64 {
    let steps = samples.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    steps.fold(0.0, f64::max)
}

/// 定義から書いた正解。
struct Reference {
    /// 1 フレームに進む、ファイルのフレーム数。
    speed: f64,
    region: (f64, f64),
    start: f64,
    repeated: Option<(f64, f64)>,
    /// クリップの 1 周の長さ (エンジンのフレーム)。
    lap: f64,
}

/// ある 1 フレームで聞こえるはずのもの。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Heard {
    /// ファイルのこの位置。
    At(f64),
    Silence,
    /// つなぎめの近く (形は、ほかのテストが見る)。
    Seam,
}

impl Reference {
    /// 起動から `frame` フレームめ。`margin` は、端とみなす幅、`overlap` は、ループの重なりの長さ (どちらもファイルのフレーム)。
    /// `tail` は、頭へ戻ったあとに前の周が残る長さ (エンジンのフレーム)。
    fn at(&self, frame: usize, margin: f64, overlap: f64, tail: f64) -> Heard {
        let frame = frame as f64;
        let lap = (((frame + 1.0) / self.lap).ceil() - 1.0).max(0.0);
        let head = (lap * self.lap).floor();
        let age = frame - head;
        if lap > 0.0 && age <= tail {
            return Heard::Seam;
        }
        let far = self.start + age * self.speed;
        let near = |edge: f64, at: f64| (at - edge).abs() <= margin;
        if near(self.start, far) {
            return Heard::Seam;
        }
        match self.repeated {
            Some((from, to)) if far + overlap >= to => {
                let at = from + (far - from).rem_euclid(to - from);
                if near(from, at) || at + overlap >= to {
                    Heard::Seam
                } else {
                    Heard::At(at)
                }
            }
            None if near(self.region.1, far) => Heard::Seam,
            None if far > self.region.1 => Heard::Silence,
            Some(_) | None => Heard::At(far),
        }
    }
}

#[derive(Debug, Clone)]
struct Case {
    rate: u32,
    file_rate: u32,
    stereo: bool,
    transpose: f32,
    fine: f32,
    region: (u64, u64),
    start: u64,
    repeated: Option<(u64, u64)>,
    tempo: f64,
    /// 1/8 拍を単位にした長さ。
    eighths: u32,
}

const FILE: u64 = 40_000;

fn case() -> impl Strategy<Value = Case> {
    let rates = vec![44_100, 48_000, 88_200, 96_000, 176_400, 192_000];
    let file_rates = vec![22_050, 44_100, 48_000, 96_000, 192_000];
    let spans = (0u64..10_000, 25_000u64..=FILE).prop_flat_map(|(from, to)| {
        let inside = from..to - 12_000;
        let repeated = (inside.clone(), 8_000u64..12_000).prop_map(|(a, long)| (a, a + long));
        (Just((from, to)), inside, prop::option::of(repeated))
    });
    (
        prop::sample::select(rates),
        prop::sample::select(file_rates),
        any::<bool>(),
        prop_oneof![
            2 => Just(0.0f32),
            1 => prop::sample::select(vec![-24.0f32, 24.0, 12.0, -7.0]),
            1 => -24.0f32..24.0,
        ],
        prop_oneof![Just(0.0f32), -100.0f32..100.0],
        spans,
        prop::sample::select(vec![60.0, 120.0, 128.0, 174.0]),
        1u32..24,
    )
        .prop_map(
            |(rate, file_rate, stereo, transpose, fine, spans, tempo, eighths)| Case {
                rate,
                file_rate,
                stereo,
                transpose,
                fine,
                region: spans.0,
                start: spans.1,
                repeated: spans.2,
                tempo,
                eighths,
            },
        )
}

fn studio_of(case: &Case) -> Studio {
    let waves = [0.002, 0.003].map(|cycles| (0..FILE).map(move |n| wave(cycles, n as f64)));
    let [first, second] = waves.map(Iterator::collect::<Vec<_>>);
    let channels = if case.stereo {
        vec![first, second]
    } else {
        vec![first]
    };
    let mut studio = with_clip(
        sound(case.file_rate, &channels),
        f64::from(case.eighths) / 8.0,
    );
    studio.run(&[
        Command::TempoSet { bpm: case.tempo },
        region(case.region.0, case.region.1),
        begin(case.start),
        sound_of(ClipParam::Transpose, case.transpose),
        sound_of(ClipParam::Fine, case.fine),
    ]);
    if let Some((from, to)) = case.repeated {
        studio.run(&around(from, to));
    }
    studio.run(&[launch(1)]);
    studio
}

proptest! {
    #![proptest_config(aoto_cases::usual(100))]

    /// どのフレームも、定義どおりの位置を読む: レート、ファイルのレート、高さ、区間、始まり、ループ、周の終わりの、どの組でも。
    #[test]
    fn every_frame_reads_the_place_the_definition_says(case in case()) {
        let studio = studio_of(&case);
        let mut engine = Engine::new(case.rate);
        let rate = f64::from(case.rate);
        let frames = case.rate as usize / 2;
        let out = render(&mut engine, &studio.plan_at(case.rate), frames);
        let semitones = f64::from(case.transpose) + f64::from(case.fine) / 100.0;
        let speed = f64::from(case.file_rate) / rate * (semitones / 12.0).exp2();
        let reference = Reference {
            speed,
            region: (case.region.0 as f64, case.region.1 as f64),
            start: case.start as f64,
            repeated: case.repeated
                .filter(|(_, to)| case.start < *to)
                .map(|(from, to)| (from as f64, to as f64)),
            lap: f64::from(case.eighths) / 8.0 * 60.0 / case.tempo * rate,
        };
        // 補間のタップが届くところ、端の 1 ms、ループの重なり (10 ms) と、消音のあとの 5 ms。
        let margin = 24.0 * speed.max(1.0) + 0.0011 * rate * speed;
        let overlap = margin + 0.0101 * f64::from(case.file_rate);
        let mut checked = 0;
        for (n, [l, r]) in out.iter().enumerate() {
            let (first, second) = match reference.at(n, margin, overlap, 0.0051 * rate) {
                Heard::Seam => continue,
                Heard::Silence => (0.0, 0.0),
                Heard::At(at) => (wave(0.002, at), wave(0.003, at)),
            };
            let second = if case.stereo { second } else { first };
            checked += 1;
            for (heard, expected) in [(l, first), (r, second)] {
                prop_assert!(
                    (f64::from(*heard) - expected).abs() < 2e-4,
                    "frame {n}: {heard} instead of {expected}"
                );
            }
        }
        // 短い周でないかぎり、見ていないフレームのほうが少ない。
        if case.eighths > 8 && speed * rate < 100_000.0 {
            prop_assert!(checked * 3 > frames, "{checked} of {frames}");
        }
    }
}

/// 同じレートで、高さを変えなければ、ファイルの値が 1 ビットも変わらずに出る。クリップの頭に戻るフレームも、ちょうど。
#[test]
fn an_unchanged_clip_plays_the_file_bit_for_bit_from_the_exact_frame() {
    let file = noise(1, 6_000);
    let mut studio = with_clip(mono(file.clone()), 1.0);
    studio.run(&[launch(1)]);
    let out = play(&studio, 60_000);
    for lap in 0..2 {
        for n in 0..5_900 {
            assert_eq!(out[lap * 24_000 + n], [stored(file[n]); 2], "lap {lap} {n}");
        }
        assert!(out[lap * 24_000 + 6_000..(lap + 1) * 24_000]
            .iter()
            .all(|frame| *frame == [0.0; 2]));
    }
}

/// 起動は、待っていた境界のフレームちょうど。
#[test]
fn a_quantized_launch_starts_on_the_exact_frame() {
    let file = noise(2, 30_000);
    let mut studio = with_clip(mono(file.clone()), 4.0);
    studio.run(&[
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::Quarter,
        },
        Command::TransportStart,
    ]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 10_000);
    studio.run(&[launch(1)]);
    let out = render(&mut engine, &studio.plan(), 40_000);
    assert!(out[..14_000].iter().all(|frame| *frame == [0.0; 2]));
    for (n, value) in file.iter().enumerate().take(25_000) {
        assert_eq!(out[14_000 + n], [stored(*value); 2], "frame {n}");
    }
}

/// 数フレームのループは、くり返しをほどいたファイルを読んだのと同じ音になる (補間が折り返しをまたいでも)。
#[test]
fn a_loop_of_a_few_frames_equals_the_unrolled_file() {
    let cell = noise(3, 9);
    for long in [1usize, 2, 3, 7] {
        for transpose in [0.0, 24.0, -24.0, 5.0] {
            let looped: Vec<f64> = cell.iter().copied().take(2 + long).collect();
            let mut own = with_clip(mono(cell.clone()), 4.0);
            own.run(&around(2, 2 + long as u64));
            let unrolled: Vec<f64> = (0..60_000)
                .map(|n| {
                    if n < 2 {
                        looped[n]
                    } else {
                        looped[2 + (n - 2) % long]
                    }
                })
                .collect();
            let mut flat = with_clip(mono(unrolled), 4.0);
            for studio in [&mut own, &mut flat] {
                studio.run(&[
                    sound_of(ClipParam::LoopFadeMs, 0.0),
                    sound_of(ClipParam::Transpose, transpose),
                    launch(1),
                ]);
            }
            let (own, flat) = (play(&own, 10_000), play(&flat, 10_000));
            // 補間のタップが、ループより手前 (ほどいたファイルでは 0 と 1 のフレーム) に届かなくなってから。
            for (n, (a, b)) in own.iter().zip(&flat).enumerate().skip(200) {
                assert!(
                    (a[0] - b[0]).abs() < 1e-6,
                    "loop {long} transpose {transpose} frame {n}: {a:?} {b:?}"
                );
            }
        }
    }
}

/// 長さの違う発音を、位置で突き合わせるための、定常な音のクリップ。
fn steady(beats: f64) -> Studio {
    let mut studio = with_clip(
        mono((0..96_000).map(|n| wave(0.002, f64::from(n))).collect()),
        beats,
    );
    studio.run(&[launch(1)]);
    studio
}

/// 端のどこにも段差がない: 周の終わりで切れるとき、止めたとき、別のクリップに替えたとき、区間の途中から始めるとき、
/// 長いループの折り返し、頭出し。
#[test]
fn no_seam_clicks() {
    // 0.002 周期 / フレームの波の、いちばん急な傾き。
    let slope = 0.5 * std::f64::consts::TAU * 0.002;
    // 1 ms で 0.5 から 0 まで動かす傾きと、1 度に 2 つの発音が動くぶん。
    let limit = 2.0 * slope + 2.0 * 0.5 / 48.0;
    let check = |name: &str, out: &[[f32; 2]]| {
        let steep = steepest(&left(out));
        assert!(steep < limit, "{name}: {steep}");
    };
    // 位置 0 と 60,125 (sin の山) から始まる、周の途中で切れるクリップ。
    let mut cut = steady(1.0);
    cut.run(&[begin(60_125)]);
    check("cut by the end of the clip", &play(&cut, 60_000));
    check("a start in the middle", &play(&cut, 2_000));

    let mut ended = steady(4.0);
    ended.run(&[region(125, 10_125)]);
    check("the edges of the region", &play(&ended, 20_000));

    let mut looped = steady(4.0);
    looped.run(&around(125, 10_250));
    check("a crossfaded loop without lead-in", &play(&looped, 40_000));
    looped.run(&around(1_125, 10_250));
    check("a crossfaded loop", &play(&looped, 40_000));

    let mut studio = steady(4.0);
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), 10_125);
    studio.run(&[seek(1.255)]);
    out.extend(render(&mut engine, &studio.plan(), 5_000));
    studio.run(&[Command::TrackStopNow {
        track: TRACK.into(),
    }]);
    out.extend(render(&mut engine, &studio.plan(), 5_000));
    check("a seek and a stop", &out);
    assert!(out[17_000..].iter().all(|frame| *frame == [0.0; 2]));
}

/// 交代の `n` フレームめ (長さ `over`) での、新しい音の重み。
fn share(n: usize, over: usize) -> f64 {
    let left = 1.0 - (n + 1) as f64 / (over + 1) as f64;
    if n < over {
        1.0 - left * left
    } else {
        1.0
    }
}

/// クリップを替えると、新しいクリップは境界のフレームちょうどから鳴る。はじめの 1 ms は、足して 1 になる重みで、前のクリップと混ざる。
#[test]
fn a_swap_mixes_the_two_clips_from_the_exact_frame() {
    let next = noise(4, 30_000);
    let mut studio = steady(4.0);
    place(&mut studio, mono(next.clone()), 2);
    studio.run(&[Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    }]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 20_000);
    studio.run(&[launch(2)]);
    let out = render(&mut engine, &studio.plan(), 20_000);
    for (n, frame) in out.iter().enumerate().take(4_048) {
        let old = wave(0.002, (20_000 + n) as f64);
        let expected = match n.checked_sub(4_000) {
            None => old,
            Some(n) => next[n] * share(n, 48) + old * (1.0 - share(n, 48)),
        };
        let heard = f64::from(frame[0]);
        assert!(
            (heard - expected).abs() < 1e-5,
            "frame {n}: {heard} {expected}"
        );
    }
    for n in 48..15_000 {
        assert_eq!(out[4_000 + n], [stored(next[n]); 2]);
    }
}

/// 境界ちょうどの打音: 前の音がなければ、録音のまま。前の音が鳴っていれば、大きいほうを超えずに混ざり、1 ms あとからは録音のまま。
/// 前の音がちょうど鳴り終わるループでは、周の頭の打音も録音のまま。
#[test]
fn a_hit_on_the_boundary_keeps_its_attack_when_nothing_else_sounds() {
    // 1 フレームめから最大の、減っていく打音。
    let hit = |frames: usize| -> Vec<f64> {
        (0..frames)
            .map(|n| 0.9 * (-(n as f64) / 2_000.0).exp())
            .collect()
    };
    let mut first = with_clip(mono(hit(24_000)), 1.0);
    first.run(&[launch(1)]);
    let out = play(&first, 60_000);
    for n in 0..20_000 {
        let expected = [stored(hit(24_000)[n]); 2];
        assert_eq!(out[n], expected, "first {n}");
        assert_eq!(out[24_000 + n], expected, "next lap {n}");
    }

    let mut studio = with_clip(mono(vec![-0.5; 96_000]), 4.0);
    place(&mut studio, mono(hit(24_000)), 2);
    let quantize = LaunchQuantize::Quarter;
    studio.run(&[Command::LaunchSetQuantize { quantize }, launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 23_990);
    studio.run(&[launch(2)]);
    let out = left(&render(&mut engine, &studio.plan(), 1_000));
    // 段差は、前の音から新しい音までの 1.4 を 1 ms で渡るときの、いちばん急なところ。
    let (step, peak) = (steepest(&out), out.iter().copied().fold(0.0, f64::max));
    assert!(step < 1.4 * 2.0 / 48.0, "{step}");
    assert!(peak > 0.85 && peak <= 0.9, "{peak}");
    let energy = |samples: &[f64]| samples.iter().map(|x| x * x).sum::<f64>();
    let weighted: Vec<f64> = (0..48).map(|n| hit(48)[n] * share(n, 48)).collect();
    let lost = 10.0 * (energy(&weighted) / energy(&hit(48))).log10();
    assert!(
        (-3.0..-2.0).contains(&lost),
        "はじめの 1 ms だけが {lost} dB"
    );
}

/// フォローアクションとシーンの起動でも、頭からちょうど鳴る。
#[test]
fn a_follow_action_and_a_scene_start_the_clip_at_its_head() {
    let next = noise(5, 30_000);
    let mut studio = steady(1.0);
    place(&mut studio, mono(next.clone()), 2);
    studio.run(&[Command::ClipSetFollow {
        track: TRACK.into(),
        scene: at(1),
        count: 1,
        unit: FollowUnit::Beats,
        a: FollowDeed::Next,
        chance_a: 100,
        b: FollowDeed::Nothing,
        chance_b: 0,
    }]);
    let out = play(&studio, 50_000);
    let scene = {
        studio.run(&[Command::SceneLaunch { scene: 2.into() }]);
        play(&studio, 20_000)
    };
    for n in 250..19_000 {
        assert_eq!(out[24_000 + n], [stored(next[n]); 2], "follow {n}");
        assert_eq!(scene[n], [stored(next[n]); 2], "scene {n}");
    }
}

/// 頭出しをすると、そこまで鳴らし続けたのと同じところから鳴る (はじめの 1 ms は立ち上げる)。
#[test]
fn a_seek_lands_where_playing_through_would_be() {
    let mut studio = steady(2.0);
    studio.run(&[sound_of(ClipParam::Transpose, 3.0), region(100, 90_000)]);
    let through = play(&studio, 80_000);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 1_000);
    studio.run(&[seek(2.5)]);
    let sought = render(&mut engine, &studio.plan(), 19_000);
    for n in 300..19_000 {
        let (a, b) = (sought[n][0], through[60_000 + n][0]);
        assert!((a - b).abs() < 1e-6, "frame {n}: {a} {b}");
    }
}

/// テンポを変えても、鳴っている音の高さも位置も変わらない。変わるのは、次に頭へ戻るフレームだけ。
#[test]
fn a_tempo_change_moves_the_grid_and_not_the_sound() {
    let mut studio = steady(2.0);
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), 24_000);
    studio.run(&[Command::TempoSet { bpm: 60.0 }]);
    out.extend(render(&mut engine, &studio.plan(), 80_000));
    // 1 拍めは 24,000 フレーム、2 拍めは 48,000 フレーム。
    for (n, frame) in out.iter().enumerate() {
        let at = if n < 72_000 { n } else { n - 72_000 };
        if n >= 72_000 && at < 250 {
            continue;
        }
        let expected = wave(0.002, at as f64);
        assert!((f64::from(frame[0]) - expected).abs() < 1e-5, "frame {n}");
    }
}

/// 鳴り終わった音は、テンポを変えても、計画を取り替えても、鳴らし方を変えても、その周ではもう鳴らない。
#[test]
fn an_ended_sound_stays_ended_until_the_next_lap() {
    let mut studio = with_clip(mono(noise(6, 12_000)), 2.0);
    studio.run(&[region(0, 6_000), launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 13_000);
    let [span, looped] = around(100, 11_500);
    let edits = [
        // まだ続きのある区間に延ばしても、ループを入れても。
        region(0, 12_000),
        span,
        looped,
        Command::TempoSet { bpm: 240.0 },
        region(10, 11_000),
        region(0, 12_000),
        sound_of(ClipParam::GainDb, 3.0),
        sound_of(ClipParam::Transpose, -12.0),
    ];
    for edit in edits {
        studio.run(&[edit]);
        let out = render(&mut engine, &studio.plan(), 500);
        assert!(out.iter().all(|frame| *frame == [0.0; 2]));
    }
    let next = render(&mut engine, &studio.plan(), 24_000);
    assert!(next.iter().any(|frame| *frame != [0.0; 2]), "次の周");
}

/// 鳴らし方を変えると、いまのフレームから、段差なしで効く。ファイルの同じところから続く。
#[test]
fn an_edit_is_heard_at_once_without_a_step() {
    let gain = 10f64.powf(-6.0 / 20.0);
    let cases: [(&str, Vec<Command>, f64, f64); 5] = [
        ("gain", vec![sound_of(ClipParam::GainDb, -6.0)], gain, 1.0),
        (
            "pitch",
            vec![sound_of(ClipParam::Transpose, 12.0)],
            1.0,
            2.0,
        ),
        // 波の周期 (500 フレーム) の倍数でないだけ動かす: 位置がずれれば、音もずれる。
        ("region", vec![region(3_110, 95_000)], 1.0, 1.0),
        ("start", vec![begin(50_000)], 1.0, 1.0),
        ("loop ahead", around(2_000, 90_000).to_vec(), 1.0, 1.0),
    ];
    for (name, edits, gain, speed) in cases {
        let mut studio = steady(4.0);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), 10_125);
        studio.run(&edits);
        out.extend(render(&mut engine, &studio.plan(), 10_000));
        for n in 60..10_000 {
            let expected = gain * wave(0.002, 10_125.0 + speed * n as f64);
            let heard = f64::from(out[10_125 + n][0]);
            assert!(
                (heard - expected).abs() < 1e-5,
                "{name} {n}: {heard} {expected}"
            );
        }
        assert!(steepest(&left(&out)) < 0.02, "{name}");
    }
}

/// 再生位置より手前にループの終わりを動かすと、折り返したところから続く。
#[test]
fn a_loop_moved_behind_the_playhead_catches_it() {
    let mut studio = steady(4.0);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 20_000);
    studio.run(&around(2_000, 12_000));
    let out = render(&mut engine, &studio.plan(), 1_000);
    for (n, frame) in out.iter().enumerate().skip(60) {
        let expected = wave(0.002, 10_000.0 + n as f64);
        assert!((f64::from(frame[0]) - expected).abs() < 1e-5, "frame {n}");
    }
}

/// 音があとから届いたら、鳴らし続けていたのと同じところから鳴る。別の音に差し替えたときも。
#[test]
fn a_sound_that_arrives_late_joins_in_place() {
    let file = noise(7, 48_000);
    let mut studio = with_clip(mono(noise(8, 48_000)), 2.0);
    let (asset, content) = studio.declare(&mono(file.clone()));
    let source = studio.session.project().assets[asset - 1].source.clone();
    studio.run(&[launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 5_000);
    studio.run(&[Command::AssetReplace {
        asset: 1.into(),
        source: Box::new(source),
    }]);
    let missing = render(&mut engine, &studio.plan(), 1_000);
    assert!(missing[250..].iter().all(|frame| *frame == [0.0; 2]));
    studio.put(content, mono(file.clone()));
    let out = render(&mut engine, &studio.plan(), 10_000);
    for n in 0..10_000 {
        let expected = file[6_000 + n] * share(n, 48);
        let heard = f64::from(out[n][0]);
        assert!(
            (heard - expected).abs() < 1e-7,
            "frame {n}: {heard} {expected}"
        );
    }
}

/// 前の計画の控えを使って作る計画も、音が届いたことに気づく。
#[test]
fn a_planner_that_keeps_its_work_notices_the_sound() {
    let mut studio = with_clip(mono(noise(11, 1_000)), 2.0);
    let sound = mono(noise(12, 48_000));
    let (asset, content) = studio.declare(&sound);
    studio.run(&[
        Command::ClipSetAudio {
            track: TRACK.into(),
            scene: 2.into(),
            asset: asset.into(),
            name: None,
        },
        launch(2),
    ]);
    let mut planner = Planner::new(SR);
    let mut generation = Generation::FIRST;
    let mut next = |studio: &Studio| {
        generation = generation.next();
        let assets = &studio.session.project().assets;
        let sounds = assets.iter().map(|asset| SoundKey::from(&asset.source));
        let (project, runtime) = (studio.session.project(), studio.session.runtime());
        let samples = studio.shelf.lend(sounds);
        let plan = planner.plan_with(generation, project, runtime, &samples);
        plan.expect("plan")
    };
    let missing = render(&mut Engine::new(SR), &next(&studio), 1_000);
    assert!(missing.iter().all(|frame| *frame == [0.0; 2]));
    studio.put(content, sound);
    let heard = render(&mut Engine::new(SR), &next(&studio), 1_000);
    assert_eq!(heard, play(&studio, 1_000));
    assert!(heard.iter().any(|frame| *frame != [0.0; 2]));
}

/// 鳴っている途中で別の音に差し替えると、頭から鳴らし続けていたのと同じところから、新しい音が鳴る。前の音が鳴り終わって
/// いても、折り返していても、レートが違っても。
#[test]
fn a_replaced_sound_plays_from_where_it_would_have_been() {
    let slow = sound(24_000, &[noise(14, 48_000)]);
    let long = noise(13, 90_000);
    for (name, setup, new) in [
        ("ended", vec![], mono(long.clone())),
        ("looping", around(0, 5_000).to_vec(), mono(long)),
        ("another rate", vec![], slow),
    ] {
        let mut studio = with_clip(mono(noise(15, 8_000)), 4.0);
        studio.run(&setup);
        studio.run(&[launch(1)]);
        let asset = studio.add(new);
        let source = studio.session.project().assets[asset - 1].source.clone();
        let mut engine = Engine::new(SR);
        let _ = render(&mut engine, &studio.plan(), 12_000);
        studio.run(&[Command::AssetReplace {
            asset: 1.into(),
            source: Box::new(source),
        }]);
        // 新しい音は、前の音より長い。区間も、そこまで延ばす。
        studio.run(&[region(0, 48_000)]);
        let out = render(&mut engine, &studio.plan(), 8_000);
        let whole = play(&studio, 20_000);
        // 前の音は 5 ms で消える。
        assert_eq!(out[250..], whole[12_250..], "{name}");
        assert!(out[250..].iter().any(|frame| *frame != [0.0; 2]), "{name}");
    }
}

/// まだ 1 フレームも鳴っていないあいだの変更は、はじめからその設定だったのと同じ (つながない)。
#[test]
fn an_edit_before_the_first_frame_is_as_if_it_had_always_been_so() {
    let mut studio = with_clip(mono(noise(16, 48_000)), 2.0);
    studio.run(&[launch(1)]);
    let mut engine = Engine::new(SR);
    for edit in [
        sound_of(ClipParam::GainDb, -6.0),
        sound_of(ClipParam::Transpose, 5.0),
        begin(700),
    ] {
        engine.render(&studio.plan(), &mut []);
        studio.run(&[edit]);
    }
    let out = render(&mut engine, &studio.plan(), 4_000);
    assert_eq!(out, play(&studio, 4_000));
}

/// 1 度折り返したあとは、鳴らし方を変えても、始まりのフェードがもう 1 度かかることはない。
#[test]
fn an_edit_after_the_loop_turned_does_not_fade_in_again() {
    let mut studio = steady(8.0);
    studio.run(&[sound_of(ClipParam::FadeInMs, 200.0)]);
    studio.run(&around(0, 20_000));
    let mut engine = Engine::new(SR);
    // 折り返して 1,000 フレームめ (フェードインの長さの中)。
    let _ = render(&mut engine, &studio.plan(), 21_000);
    studio.run(&[sound_of(ClipParam::GainDb, -6.0)]);
    let out = render(&mut engine, &studio.plan(), 2_000);
    let gain = 10f64.powf(-6.0 / 20.0);
    for (n, frame) in out.iter().enumerate().skip(60) {
        let expected = gain * wave(0.002, 1_000.0 + n as f64);
        assert!((f64::from(frame[0]) - expected).abs() < 1e-5, "frame {n}");
    }
}

/// フェードは、選んだ長さの直線。鳴り始めの途中で音量を変えても、フェードは続く。
#[test]
fn fades_are_as_long_as_they_say() {
    let mut studio = with_clip(mono(vec![0.5; 24_000]), 2.0);
    studio.run(&[
        sound_of(ClipParam::FadeInMs, 100.0),
        sound_of(ClipParam::FadeOutMs, 200.0),
        launch(1),
    ]);
    let mut engine = Engine::new(SR);
    let mut out = render(&mut engine, &studio.plan(), 2_400);
    studio.run(&[sound_of(ClipParam::GainDb, 6.0)]);
    out.extend(render(&mut engine, &studio.plan(), 22_600));
    let louder = 10f64.powf(6.0 / 20.0);
    for (n, frame) in out.iter().enumerate() {
        let rise = (n as f64 / 4_800.0).min(1.0);
        let fall = ((24_000.0 - n as f64) / 9_600.0).clamp(0.0, 1.0);
        // 端のすぐそばは、補間が区間の外の無音に触れる。
        if (2_400..2_450).contains(&n) || n < 30 || (23_970..24_001).contains(&n) {
            continue;
        }
        let gain = if n < 2_400 { 1.0 } else { louder };
        let expected = 0.5 * gain * rise * fall;
        assert!((f64::from(frame[0]) - expected).abs() < 1e-5, "frame {n}");
    }
}

/// 同じファイルを元の高さから動かして弾いたサンプラーと、1 ビットも違わない (補間は同じもの)。
#[test]
fn a_transposed_clip_is_the_sampler_playing_that_key() {
    let file = || sound(44_100, &[noise(16, 40_000), noise(17, 40_000)]);
    for semitones in [-24i8, -5, 0, 7, 24] {
        let key = u8::try_from(60 + semitones).expect("key");
        let mut keys = Studio::playing(file(), 4.0, &[(key, 0.0, 4.0, 127)]);
        keys.set(ParamId::SmpGainDb, -3.0);
        let mut clip = with_clip(file(), 4.0);
        clip.run(&[
            sound_of(ClipParam::Transpose, f32::from(semitones)),
            sound_of(ClipParam::GainDb, -3.0),
            launch(1),
        ]);
        assert_eq!(play(&clip, 9_000), play(&keys, 9_000), "{semitones}");
    }
}

/// 区間がファイルの外 (短いファイルに差し替えた) なら、何も鳴らない。
#[test]
fn a_region_outside_the_file_is_silent() {
    let mut studio = with_clip(mono(noise(9, 10_000)), 2.0);
    studio.run(&[region(5_000, 10_000), launch(1)]);
    let (asset, content) = studio.declare(&mono(noise(10, 5_000)));
    let source = studio.session.project().assets[asset - 1].source.clone();
    studio.put(content, mono(noise(10, 5_000)));
    studio.run(&[Command::AssetReplace {
        asset: 1.into(),
        source: Box::new(source),
    }]);
    assert!(play(&studio, 50_000).iter().all(|frame| *frame == [0.0; 2]));
}

/// 音が短くて残りが無音のあいだは、チェーンを通さない。止めたあとは、仕事がなくなる。
#[test]
fn silence_after_the_sound_and_after_a_stop_costs_nothing() {
    let mut studio = with_clip(mono(noise(11, 1_000)), 4.0);
    studio.run(&[launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 4_096);
    let _ = render(&mut engine, &studio.plan(), 512);
    let work = engine.work();
    // 512 フレームは、256 フレームずつ 2 回に分けて処理する。
    assert_eq!((work.mixed_frames, work.voice_visits), (0, 2));
    studio.run(&[Command::TrackStopNow {
        track: TRACK.into(),
    }]);
    let _ = render(&mut engine, &studio.plan(), 512);
    let _ = render(&mut engine, &studio.plan(), 512);
    assert_eq!(
        (engine.work().mixed_frames, engine.work().voice_visits),
        (0, 0)
    );
}

/// オーディオトラックのチェーンは、1 番めのデバイスから効く (音源がないので、飛ばすものがない)。
#[test]
fn the_first_device_of_the_chain_shapes_the_sound() {
    let mut studio = with_clip(mono(noise(18, 20_000)), 2.0);
    studio.run(&[launch(1)]);
    let dry = play(&studio, 10_000);
    studio.run(&[
        Command::DeviceInsert {
            track: TRACK.into(),
            position: 1,
            kind: aoto_core::DeviceKind::Gain,
            chain: None,
        },
        Command::DeviceSetParam {
            track: TRACK.into(),
            device: 1.into(),
            param: ParamId::GainDb,
            value: (-24.0).into(),
        },
    ]);
    let quiet = play(&studio, 10_000);
    let peak = |out: &[[f32; 2]]| left(out).into_iter().map(f64::abs).fold(0.0, f64::max);
    let ratio = peak(&quiet) / peak(&dry);
    assert!((ratio - 10f64.powf(-24.0 / 20.0)).abs() < 1e-3, "{ratio}");
}

/// ほかのトラックの遅れに合わせて、クリップの音も同じだけ遅れて出る。
#[test]
fn the_sound_waits_for_a_slower_track() {
    let file = noise(12, 20_000);
    let mut studio = with_clip(mono(file.clone()), 2.0);
    studio.run(&[
        launch(1),
        Command::DeviceInsert {
            track: 1.into(),
            position: 2,
            kind: aoto_core::DeviceKind::Limiter,
            chain: None,
        },
    ]);
    let plan = studio.plan();
    let late = plan.latency_frames() as usize;
    assert!(late > 0, "先読みのあるデバイス");
    let out = render(&mut Engine::new(SR), &plan, 20_000);
    assert!(out[..late].iter().all(|frame| *frame == [0.0; 2]));
    for n in 0..15_000 {
        assert_eq!(out[late + n], [stored(file[n]); 2]);
    }
}

/// どのフレームも同じ値 (0.5) の音。重みの和が 1 なら、混ぜても 0.5 のまま。
fn flat(frames: usize) -> Pcm {
    mono(vec![0.5; frames])
}

/// 頭出しで、ずっと前に鳴り終わったところへ行ってから区間を広げても、位置の計算があふれない。いちばん速く、いちばん長く、
/// いちばん遅いテンポでも。
#[test]
fn a_position_far_past_the_end_never_overflows() {
    let mut studio = with_clip(sound(192_000, &[noise(20, 96_000)]), 1_024.0);
    studio.run(&[
        Command::TempoSet { bpm: 60.0 },
        region(4_096, 96_000),
        sound_of(ClipParam::Transpose, 48.0),
        launch(1),
    ]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 1_000);
    studio.run(&[seek(33_554_424.0 / 48_000.0)]);
    let _ = render(&mut engine, &studio.plan(), 100);
    studio.run(&[region(0, 96_000)]);
    let out = render(&mut engine, &studio.plan(), 1_000);
    assert!(out.iter().all(|frame| *frame == [0.0; 2]));
}

/// ループの頭までより長いフェードインは、折り返しても続く。途中から鳴らしても、同じ大きさになる。
#[test]
fn a_fade_in_goes_on_through_the_turn_of_a_loop() {
    let mut studio = with_clip(flat(24_000), 4.0);
    // 区間 (1,000 フレーム) より長いフェード。
    studio.run(&[region(0, 1_000)]);
    studio.run(&around(500, 1_000));
    studio.run(&[sound_of(ClipParam::FadeInMs, 100.0), launch(1)]);
    let through = play(&studio, 8_000);
    for (n, frame) in through.iter().enumerate() {
        let expected = 0.5 * (n as f64 / 4_800.0).min(1.0);
        let heard = f64::from(frame[0]);
        assert!(
            (heard - expected).abs() < 1e-6,
            "frame {n}: {heard} {expected}"
        );
    }
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 100);
    studio.run(&[seek(3_000.0 / 24_000.0)]);
    let sought = render(&mut engine, &studio.plan(), 4_000);
    for n in 60..4_000 {
        let (a, b) = (sought[n][0], through[3_000 + n][0]);
        assert!((a - b).abs() < 1e-6, "frame {n}: {a} {b}");
    }
}

/// 同じ値の音どうしの交代は、大きさを変えない: 別のクリップ、同じクリップの起動し直し、周の終わり、頭出し、差し替え、編集。
#[test]
fn a_change_of_sound_keeps_the_level() {
    let level = |name: &str, out: &[[f32; 2]]| {
        for (n, frame) in out.iter().enumerate() {
            let heard = frame[0];
            assert!((heard - 0.5).abs() < 1e-6, "{name} {n}: {heard}");
        }
    };
    let quarter = Command::LaunchSetQuantize {
        quantize: LaunchQuantize::Quarter,
    };
    let start = |beats| {
        let mut studio = with_clip(flat(96_000), beats);
        place(&mut studio, flat(90_000), 2);
        studio.run(&[quarter.clone(), launch(1)]);
        let mut engine = Engine::new(SR);
        let out = render(&mut engine, &studio.plan(), 20_000);
        level("first", &out);
        (studio, engine)
    };
    let changes = [
        ("another clip", vec![launch(2)]),
        ("the same clip again", vec![launch(1)]),
        ("a seek", vec![seek(1.7)]),
        ("another region", vec![region(100, 95_000)]),
        ("a start in the middle", vec![begin(300), launch(1)]),
    ];
    for (name, commands) in changes {
        let (mut studio, mut engine) = start(4.0);
        studio.run(&commands);
        level(name, &render(&mut engine, &studio.plan(), 40_000));
    }
    let (studio, mut engine) = start(1.0);
    level("laps", &render(&mut engine, &studio.plan(), 100_000));
}

/// 小さくする編集を、1 ms より短い間隔で続けても、大きくなることはない。
#[test]
fn quieter_and_quieter_edits_never_get_louder() {
    for gap in [1usize, 7, 12, 24, 47, 48, 49] {
        let mut studio = with_clip(flat(96_000), 4.0);
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(SR);
        let mut out = render(&mut engine, &studio.plan(), 1_000);
        for step in 1..40u8 {
            studio.run(&[sound_of(ClipParam::GainDb, -0.01 * f32::from(step))]);
            out.extend(render(&mut engine, &studio.plan(), gap));
        }
        out.extend(render(&mut engine, &studio.plan(), 200));
        for (n, pair) in left(&out).windows(2).enumerate() {
            assert!(pair[1] <= pair[0] + 1e-7, "gap {gap} frame {n}: {pair:?}");
        }
        let last = 0.5 * 10f64.powf(-0.39 / 20.0);
        assert!(
            (left(&out)[out.len() - 1] - last).abs() < 1e-6,
            "最後の設定に着く"
        );
    }
}

/// 周がいくら短くても、1 本のトラックで計算するのは、新しい音と、消えていく音の 2 つまで。足し合わさって大きくもならない。
#[test]
fn laps_shorter_than_a_crossfade_never_pile_up() {
    for (bpm, transpose) in [(400.0, 0.0), (999.0, 48.0), (999.0, -48.0)] {
        let mut studio = with_clip(flat(96_000), 1.0 / 480.0);
        studio.run(&[
            Command::TempoSet { bpm },
            sound_of(ClipParam::Transpose, transpose),
            launch(1),
        ]);
        let mut engine = Engine::new(SR);
        let _ = render(&mut engine, &studio.plan(), 1_000);
        for _ in 0..500 {
            let frame = render(&mut engine, &studio.plan(), 1)[0];
            // ±48 半音では、ファイルの頭の近くの補間が、わずかに波打つ。
            assert!(frame[0] < 0.52, "{bpm} {transpose}: {frame:?}");
            if transpose == 0.0 {
                assert!((frame[0] - 0.5).abs() < 1e-6, "{frame:?}");
            }
            let visits = engine.work().voice_visits;
            assert!(visits <= 3, "{bpm} {transpose}: {visits}");
        }
        assert_eq!(engine.census().sounding, 1);
        assert_eq!(engine.census().fading, 0);
    }
}

/// フレーム `n` の値が `n` の音 (32-bit float で、ちょうど)。どのフレームを読んだかが、そのまま分かる。
fn numbered(frames: usize) -> Pcm {
    mono((0..frames).map(|n| n as f64).collect())
}

/// `out` の `from` フレームめから先が、ファイルの `first` フレームめから 1 つずつ進む。
fn counts_from(name: &str, out: &[[f32; 2]], from: usize, first: usize) {
    for (n, frame) in out.iter().enumerate().skip(from) {
        let expected = [stored((first + n) as f64); 2];
        assert_eq!(*frame, expected, "{name}: frame {n}");
    }
}

/// 起動し直し、止めて続きから、テンポを変えてからの頭出し、自分へのフォローアクションでも、読むフレームは定義どおり。
#[test]
fn every_way_back_into_a_clip_reads_the_right_frame() {
    let fresh = || {
        let mut studio = with_clip(numbered(96_000), 4.0);
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(SR);
        let out = render(&mut engine, &studio.plan(), 10_000);
        counts_from("first", &out, 0, 0);
        (studio, engine)
    };
    let (mut studio, mut engine) = fresh();
    studio.run(&[
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::Quarter,
        },
        launch(1),
    ]);
    let out = render(&mut engine, &studio.plan(), 30_000);
    counts_from("before the boundary", &out[..14_000], 0, 10_000);
    counts_from("again", &out[14_000..], 48, 0);

    let (mut studio, mut engine) = fresh();
    studio.run(&[Command::TransportStop]);
    let out = render(&mut engine, &studio.plan(), 1_000);
    assert!(out[250..].iter().all(|frame| *frame == [0.0; 2]));
    studio.run(&[Command::TransportStart]);
    let out = render(&mut engine, &studio.plan(), 5_000);
    let first = out[100][0];
    assert_eq!(first.fract(), 0.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "整数"
    )]
    let first = first as usize - 100;
    assert!(first == 0 || first == 10_000, "頭からか、続きから: {first}");
    counts_from("resumed", &out, 48, first);

    let (mut studio, mut engine) = fresh();
    studio.run(&[Command::TempoSet { bpm: 60.0 }, seek(1.25)]);
    let out = render(&mut engine, &studio.plan(), 5_000);
    counts_from("another tempo", &out, 48, 60_000);

    let mut studio = with_clip(numbered(96_000), 4.0);
    studio.run(&[
        Command::ClipSetFollow {
            track: TRACK.into(),
            scene: at(1),
            count: 1,
            unit: FollowUnit::Beats,
            a: FollowDeed::Again,
            chance_a: 100,
            b: FollowDeed::Nothing,
            chance_b: 0,
        },
        launch(1),
    ]);
    let out = play(&studio, 70_000);
    counts_from("follow", &out[24_000..48_000], 48, 0);
    counts_from("follow twice", &out[48_000..], 48, 0);
}

/// 境界の前に押して、境界のあとに届いたパッドは、境界から鳴っていたのと同じフレームを読む。
#[test]
fn a_late_press_reads_the_frame_it_would_have_reached() {
    let time = |frame: u64| 7_000_000_000 + frame * 1_000_000_000 / u64::from(SR);
    let mut studio = with_clip(numbered(96_000), 4.0);
    studio.run(&[
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::Quarter,
        },
        Command::TransportStart,
    ]);
    let mut engine = Engine::new(SR);
    let mut frame = 0;
    let mut hear = |studio: &Studio, frames: usize| {
        let mut out = vec![0.0; frames * STEREO];
        engine.hear_at(Some(time(frame)));
        engine.render_live(&studio.plan(), &[], &mut out);
        frame += frames as u64;
        out.as_chunks::<STEREO>().0.to_vec()
    };
    let _ = hear(&studio, 24_480);
    studio
        .session
        .press(&launch(1), time(23_760))
        .expect("press");
    counts_from("late", &hear(&studio, 5_000), 48, 480);
}

/// 高さの両端と、違うレートのファイル。まっすぐ増える音なら、補間しても、位置そのものが聞こえる。
#[test]
fn the_ends_of_the_pitch_read_the_right_places() {
    for file_rate in [8_000u32, 44_100, 48_000, 192_000] {
        for semitones in [-48.0f32, 48.0] {
            let slope = (0..400_000).map(|n| f64::from(n) / 1_000.0).collect();
            let mut studio = with_clip(sound(file_rate, &[slope]), 16.0);
            studio.run(&[sound_of(ClipParam::Transpose, semitones), launch(1)]);
            let speed = f64::from(file_rate) / f64::from(SR) * (f64::from(semitones) / 12.0).exp2();
            let out = play(&studio, 6_000);
            let mut checked = 0;
            for (n, frame) in out.iter().enumerate().skip(1_000) {
                let place = n as f64 * speed;
                if (2_000.0..390_000.0).contains(&place) || (speed < 1.0 && place > 40.0) {
                    let heard = f64::from(frame[0]) * 1_000.0;
                    let off = (heard - place).abs();
                    assert!(
                        off < 0.5 + place * 1e-3,
                        "{file_rate} {semitones} {n}: {off}"
                    );
                    checked += 1;
                }
            }
            assert!(checked > 300, "{file_rate} {semitones}: {checked}");
        }
    }
}

/// 数フレームのループを何周しても、つなぎめのクロスフェードの長さの設定にかかわらず、広げたファイルと同じ音。
#[test]
fn a_tiny_loop_keeps_turning_with_any_crossfade() {
    for (from, to) in [(100u64, 101u64), (100, 102), (100, 105)] {
        for fade in [0.0f32, 10.0, 50.0] {
            // ループを出たら、すぐに分かる。
            let level = |n: u64| if n < to { 0.5 } else { -0.5 };
            let mut studio = with_clip(mono((0..24_000).map(level).collect()), 4.0);
            studio.run(&around(from, to));
            studio.run(&[sound_of(ClipParam::LoopFadeMs, fade), launch(1)]);
            for (n, frame) in play(&studio, 20_000).iter().enumerate() {
                let off = (frame[0] - 0.5).abs();
                assert!(off < 1e-6, "{from}..{to} {fade} {n}: {}", frame[0]);
            }
        }
    }
}

/// 区間より長いフェードは、区間の長さまで。頭と終わりの両方が重なっても、式のとおり。
#[test]
fn fades_longer_than_a_region_are_cut_to_it() {
    let mut studio = with_clip(flat(24_000), 4.0);
    studio.run(&[
        region(1_000, 1_480),
        sound_of(ClipParam::FadeInMs, 100.0),
        sound_of(ClipParam::FadeOutMs, 100.0),
        launch(1),
    ]);
    let out = play(&studio, 1_000);
    for (n, frame) in out.iter().enumerate() {
        let part = n as f64 / 480.0;
        let expected = 0.5 * part * (1.0 - part).max(0.0);
        let heard = f64::from(frame[0]);
        assert!((heard - expected).abs() < 1.1e-3, "{n}: {heard} {expected}");
    }
}

/// 位置の計算の限界。
#[derive(Debug, Clone)]
struct Extreme {
    rate: u32,
    file_rate: u32,
    transpose: f32,
    bpm: f64,
    beats: f64,
    looped: bool,
    from: u64,
    long: u64,
    /// 頭出しの位置と、そのあとの編集。
    moves: Vec<(f64, u64, u64, f32)>,
}

fn extreme() -> impl Strategy<Value = Extreme> {
    let edge = |low: f64, high: f64| prop_oneof![Just(low), Just(high), low..=high];
    let pitch = || prop_oneof![Just(-48.0f32), Just(48.0f32), -48.0f32..48.0];
    let moves = (edge(0.0, 4_000_000.0), 0u64..4_000, 1u64..4_000, pitch());
    (
        prop::sample::select(vec![44_100u32, 48_000, 192_000]),
        prop::sample::select(vec![8_000u32, 48_000, 192_000]),
        pitch(),
        edge(20.0, 999.0),
        edge(1.0 / 480.0, 1_024.0),
        any::<bool>(),
        (0u64..4_000, 1u64..4_000),
        prop::collection::vec(moves, 1..5),
    )
        .prop_map(
            |(rate, file_rate, transpose, bpm, beats, looped, (from, long), moves)| Extreme {
                rate,
                file_rate,
                transpose,
                bpm,
                beats,
                looped,
                from,
                long,
                moves,
            },
        )
}

proptest! {
    #![proptest_config(aoto_cases::usual(200))]

    /// テンポ・長さ・高さ・レート・頭出しの限界でも、あふれず (デバッグビルドでは落ちる)、音の大きさも、計算する音の数も、決まった
    /// ところまで。
    #[test]
    fn nothing_overflows_at_the_limits(case in extreme()) {
        let mut studio = with_clip(sound(case.file_rate, &[noise(3, 8_000)]), case.beats);
        studio.run(&[
            Command::TempoSet { bpm: case.bpm },
            region(case.from, case.from + case.long),
            sound_of(ClipParam::Transpose, case.transpose),
        ]);
        if case.looped {
            studio.run(&around(case.from, case.from + case.long));
        }
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(case.rate);
        let mut out = render(&mut engine, &studio.plan_at(case.rate), 300);
        for (beats, from, long, transpose) in case.moves {
            // 頭出しの上限を超えるものは、断られる (何も変わらない)。
            let _ = studio.session.dispatch(&seek(beats));
            out.extend(render(&mut engine, &studio.plan_at(case.rate), 100));
            studio.run(&[region(from, from + long), sound_of(ClipParam::Transpose, transpose)]);
            out.extend(render(&mut engine, &studio.plan_at(case.rate), 100));
        }
        for frame in out {
            prop_assert!(frame[0].abs() < 1.5, "{frame:?}");
        }
        prop_assert!(engine.census().sounding + engine.census().fading <= 1);
    }
}

/// 混ぜている途中で始まった周は、混ぜ終わってから鳴っても、待たずに始まったのと同じフレームを読む。待っているあいだに編集しても。
#[test]
fn a_lap_that_waits_for_a_crossfade_keeps_its_place() {
    for edits in 1..=3 {
        let mut studio = with_clip(numbered(96_000), 1.0);
        studio.run(&[launch(1)]);
        let mut engine = Engine::new(SR);
        // 周の終わりの 10 フレーム手前と、周の頭から 10・20 フレームめに編集する。
        let _ = render(&mut engine, &studio.plan(), 23_990);
        for edit in 0..edits {
            studio.run(&[region(0, 95_000 + edit)]);
            let _ = render(&mut engine, &studio.plan(), 20);
        }
        let out = render(&mut engine, &studio.plan(), 1_000);
        let first = usize::try_from(edits).expect("small") * 20 - 10;
        counts_from("after the wait", &out, 100, first);
    }
}

/// 前の音があと少しで鳴り終わるなら、混ぜるのはそこまで。
#[test]
fn a_crossfade_is_no_longer_than_what_is_left_of_the_old_sound() {
    let file = noise(9, 24_020);
    let mut studio = with_clip(mono(file.clone()), 1.0);
    studio.run(&[launch(1)]);
    let out = play(&studio, 26_000);
    for n in 20..1_000 {
        assert_eq!(out[24_000 + n], [stored(file[n]); 2], "frame {n}");
    }
    assert_ne!(
        out[24_000],
        [stored(file[0]); 2],
        "はじめは、前の音と混ざる"
    );
}

/// 混ぜている途中で止めたら、待っていた音は鳴らない。
#[test]
fn a_stop_in_the_middle_of_a_crossfade_drops_what_was_waiting() {
    let mut studio = with_clip(mono(vec![0.0; 96_000]), 4.0);
    place(&mut studio, flat(96_000), 2);
    studio.run(&[launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 1_000);
    // 無音どうしで混ぜているあいだに、大きな音の起動を待たせてから、止める。
    studio.run(&[region(0, 95_000)]);
    let _ = render(&mut engine, &studio.plan(), 10);
    studio.run(&[
        Command::LaunchSetQuantize {
            quantize: LaunchQuantize::None,
        },
        launch(2),
    ]);
    let _ = render(&mut engine, &studio.plan(), 10);
    studio.run(&[Command::TrackStopNow {
        track: TRACK.into(),
    }]);
    let out = render(&mut engine, &studio.plan(), 1_000);
    assert!(out.iter().all(|frame| *frame == [0.0; 2]));
    assert_eq!(engine.census().sounding, 0);
}

/// 折り返したすぐあとに編集しても、補間は、ループの頭より手前ではなく、ループの終わりにつながったまま。
#[test]
fn an_edit_right_after_the_turn_still_reads_across_the_seam() {
    // 1 フレームに 1/16 フレーム: 編集の 1 ms のあとも、まだ頭から数フレームのところにいる。
    let mut studio = with_clip(mono(noise(13, 24_000)), 64.0);
    studio.run(&around(1_000, 2_000));
    studio.run(&[
        begin(1_990),
        sound_of(ClipParam::LoopFadeMs, 0.0),
        sound_of(ClipParam::Transpose, -48.0),
        launch(1),
    ]);
    let plain = play(&studio, 1_000);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 170);
    studio.run(&[region(0, 23_999)]);
    let edited = render(&mut engine, &studio.plan(), 800);
    for (n, (a, b)) in edited.iter().zip(&plain[170..]).enumerate() {
        assert!((a[0] - b[0]).abs() < 1e-6, "frame {n}: {a:?} {b:?}");
    }
}

/// 鳴らしている途中の操作。
fn deed() -> impl Strategy<Value = Command> {
    let frame = || 0u64..20_000;
    prop_oneof![
        3 => (1usize..3).prop_map(launch),
        1 => Just(Command::TrackStop { track: TRACK.into() }),
        1 => Just(Command::TransportStop),
        1 => Just(Command::TransportStart),
        2 => (0.0f64..8.0).prop_map(seek),
        2 => (30.0f64..400.0).prop_map(|bpm| Command::TempoSet { bpm }),
        1 => (0.02f64..3.0).prop_map(length),
        2 => (frame(), frame()).prop_map(|(a, b)| region(a.min(b), a.max(b) + 1)),
        1 => frame().prop_map(begin),
        2 => (frame(), 1u64..3_000).prop_map(|(a, long)| {
            let [span, _] = around(a.min(17_000), a.min(17_000) + long);
            span
        }),
        1 => any::<bool>().prop_map(|enabled| Command::ClipSetLoopEnabled {
            track: TRACK.into(),
            scene: at(1),
            enabled,
        }),
        3 => (prop::sample::select(&ClipParam::ALL[..]), 0.0f32..1.0).prop_map(|(param, x)| {
            let own = param.descriptor();
            sound_of(param, own.min + (own.max - own.min) * x)
        }),
        2 => Just(Command::Undo),
        1 => (0.0f64..4.0, 0.1f64..2.0).prop_map(|(start, long)| Command::LoopSet {
            start: SongPosition::Beats(start),
            end: SongPosition::Beats(start + long),
        }),
        1 => any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// ブロックの切り方でも、中身が同じ計画への取り替えでも、1 ビットも変わらない。発音は、いつも 1 つの周に 1 つで、止めれば必ず
    /// 静かになる。
    #[test]
    fn blocks_and_equal_plans_change_nothing(
        steps in prop::collection::vec((deed(), 1usize..6_000), 1..14),
        cuts in prop::collection::vec(1usize..700, 1..6),
    ) {
        let mut studio = with_clip(mono(noise(13, 20_000)), 1.0);
        place(&mut studio, sound(44_100, &[noise(14, 9_000), noise(15, 9_000)]), 2);
        studio.run(&[launch(1)]);
        let (mut whole, mut parts) = (Engine::new(SR), Engine::new(SR));
        let mut cuts = cuts.iter().copied().cycle();
        for (command, frames) in steps {
            // 通らない操作 (取り消すものがない、など) は、何も変えない。
            let _ = studio.session.dispatch(&command);
            let plan = studio.plan();
            let expected = render(&mut whole, &plan, frames);
            let mut heard = Vec::new();
            while heard.len() < frames {
                let run = cuts.next().unwrap_or(1).min(frames - heard.len());
                heard.extend(render(&mut parts, &studio.plan(), run));
            }
            prop_assert_eq!(&heard, &expected);
            prop_assert!(expected.iter().flatten().all(|x| x.is_finite()));
        }
        studio.run(&[Command::TransportStop]);
        let _ = render(&mut whole, &studio.plan(), 1_000);
        let rest = render(&mut whole, &studio.plan(), 1_000);
        prop_assert!(rest.iter().all(|frame| *frame == [0.0; 2]));
    }
}

/// 値がいつも 0.5 の入力を聞きながら 0.1 秒鳴らした、終わりの大きさ。
fn level_heard(engine: &mut Engine, plan: &RenderPlan) -> f32 {
    let mut out = vec![0.0; 9_600];
    engine.render_heard(plan, &[], &vec![[0.5; 2]; 4_800], &mut out);
    out[9_598]
}

/// `auto` は、このトラックのクリップが鳴り出したら、クリップだけにする。止めたら、また聞く。`in` は、足し続ける。
#[test]
fn auto_gives_way_to_a_clip_of_the_track_and_in_adds_to_it() {
    for monitor in [Monitor::Auto, Monitor::In] {
        let mut studio = Studio::new(4.0, &[]);
        studio.run(&[Command::AudioTrackAdd {
            name: "Mic".to_owned(),
        }]);
        let track = studio.session.project().tracks.len();
        let asset = studio.add(sound(SR, &[vec![0.25; SR as usize * 4]]));
        studio.run(&[
            Command::TrackSetArm {
                track: track.into(),
                armed: true,
            },
            Command::TrackSetMonitor {
                track: track.into(),
                monitor,
            },
        ]);
        let scene = studio.session.project().scenes.len();
        studio.run(&[Command::ClipSetAudio {
            track: track.into(),
            scene: scene.into(),
            asset: asset.into(),
            name: None,
        }]);
        let mut engine = Engine::new(SR);
        assert_eq!(level_heard(&mut engine, &studio.plan()), 0.5);
        studio.run(&[Command::ClipLaunch {
            track: track.into(),
            scene: scene.into(),
        }]);
        let playing = level_heard(&mut engine, &studio.plan());
        let wanted = if monitor == Monitor::Auto { 0.25 } else { 0.75 };
        assert!((playing - wanted).abs() < 1e-6, "{monitor}: {playing}");
        studio.run(&[Command::TransportStop]);
        let stopped = level_heard(&mut engine, &studio.plan());
        assert!((stopped - 0.5).abs() < 1e-6, "{monitor}: {stopped}");
    }
}

/// 曲を鳴らしているトラックでも同じ: 配置が鳴っているあいだは配置だけ、すき間では入力を聞く。
#[test]
fn auto_gives_way_to_a_placement_and_listens_in_the_gaps() {
    let mut studio = with_clip(sound(SR, &[vec![0.25; SR as usize * 4]]), 8.0);
    studio.run(&[
        Command::TempoSet { bpm: 120.0 },
        Command::TrackSetArm {
            track: TRACK.into(),
            armed: true,
        },
        Command::TrackSetMonitor {
            track: TRACK.into(),
            monitor: Monitor::Auto,
        },
    ]);
    let scene = studio.session.project().tracks[TRACK - 1]
        .clips
        .iter()
        .position(Option::is_some)
        .expect("a clip")
        + 1;
    // 0.5〜1 秒と、1.5〜2 秒。
    for start in [1.0, 3.0] {
        studio.run(&[Command::ArrangeAdd {
            track: TRACK.into(),
            scene: scene.into(),
            start: aoto_core::SongPosition::Beats(start),
            length: Some(1.0),
        }]);
    }
    studio.run(&[Command::TransportStart]);
    let plan = studio.plan();
    let mut engine = Engine::playing(SR, aoto_engine::Play::Song);
    // 0.1 秒ごとの、終わりの大きさ。
    let heard: Vec<f32> = (0..25).map(|_| level_heard(&mut engine, &plan)).collect();
    for (at, level) in heard.iter().enumerate() {
        let placed = [1, 3].contains(&(at / 5));
        let wanted = if placed { 0.25 } else { 0.5 };
        assert!((level - wanted).abs() < 1e-6, "{at}: {level}");
    }
}

/// `auto` が替わるのは、クリップが鳴り出す・止まる境界のフレームちょうどで、ブロックの切り方によらない: 起動を待つあいだ、
/// カウントインのあいだは聞こえ、ほかの録音待ちのトラックには響かない。録音のパンチはクリップを鳴らさないので、変わらない。
#[test]
fn auto_changes_exactly_on_the_boundaries_of_the_clip() {
    const BAR: usize = 2 * SR as usize;
    // 門が動ききるまで (5 ミリ秒)。
    const RAMP: usize = 240;
    let armed = |track: usize| {
        [
            Command::TrackSetArm {
                track: track.into(),
                armed: true,
            },
            Command::TrackSetMonitor {
                track: track.into(),
                monitor: Monitor::Auto,
            },
        ]
    };
    for count_in in [0, 1] {
        for block in [64, 480, 1_000] {
            let mut studio = with_clip(sound(SR, &[vec![0.125; SR as usize * 9]]), 16.0);
            studio.run(&armed(TRACK));
            studio.run(&[
                Command::AudioTrackAdd {
                    name: "Other".to_owned(),
                },
                Command::CountInSet { bars: count_in },
                Command::TempoSet { bpm: 120.0 },
            ]);
            studio.run(&armed(TRACK + 1));
            let mut engine = Engine::new(SR);
            let mut heard = Vec::new();
            let mut roll = |studio: &Studio, frames: usize| {
                let plan = studio.plan();
                for start in (0..frames).step_by(block) {
                    let frames = block.min(frames - start);
                    let mut out = vec![0.0; frames * STEREO];
                    engine.render_heard(&plan, &[], &vec![[0.25; 2]; frames], &mut out);
                    heard.extend(out.iter().step_by(STEREO).copied());
                }
            };
            studio.run(&[Command::TransportStart]);
            roll(&studio, 10_000);
            studio.run(&[launch(1)]);
            let lead = usize::from(count_in) * BAR;
            roll(&studio, lead + BAR + 20_000 - 10_000);
            studio.run(&[Command::TrackStop {
                track: TRACK.into(),
            }]);
            roll(&studio, 2 * BAR);
            // 起動の境界は、待っていた小節の頭 (カウントインのあいだに頼めば、その終わり)。聞こえる 0.25 が 2 本 → 1 本と
            // クリップの 0.125 → また 2 本。
            let edges = [BAR, lead + 2 * BAR];
            let levels = [
                // カウントインのクリックが鳴り終わったところから。
                (&heard[edges[0] - 2_000..edges[0]], 0.5),
                (&heard[edges[0] + RAMP..edges[1]], 0.375),
                (&heard[edges[1] + RAMP..], 0.5),
            ];
            for (heard, wanted) in levels {
                let steady = heard.iter().all(|it| (it - wanted).abs() < 1e-6);
                assert!(steady, "{count_in} {block}: {wanted}");
            }
            for edge in edges {
                assert!(heard[edge] != heard[edge - 1], "{count_in} {block}: {edge}");
            }
        }
    }
}

/// 入力を聞いているトラックでクリップを起動して、デバイスの時計が頭に戻っても、聞いている音は飛ばない。
#[test]
fn launching_a_clip_under_a_monitored_input_does_not_make_it_jump() {
    let input =
        |n: usize| [(n as f64 * 220.0 / f64::from(SR) * std::f64::consts::TAU).sin() * 0.5; 2];
    // 入力が `frames` フレームに動く、いちばん大きな差。
    let travel = |frames: f64| {
        let turn = 220.0 * frames / f64::from(SR) * std::f64::consts::PI;
        stored(turn.min(std::f64::consts::FRAC_PI_2).sin())
    };
    let chorus = vec![
        (ParamId::ChorusMix, 1.0),
        (ParamId::ChorusDepthMs, 10.0),
        (ParamId::ChorusVoices, 1.0),
    ];
    // コーラスは、読みどころの速さ (1.63 倍まで) と、つなぐぶん。クラッシャーは、取り込みの間隔 (44 フレームまで) に動くぶん。
    for (kind, values, most) in [
        (DeviceKind::Chorus, chorus, travel(1.0) * 2.0),
        (
            DeviceKind::Crush,
            vec![(ParamId::CrushRateHz, 1_100.0)],
            travel(44.0),
        ),
    ] {
        let mut studio = with_clip(sound(SR, &[vec![0.0; SR as usize * 9]]), 16.0);
        studio.run(&[
            Command::LaunchSetQuantize {
                quantize: LaunchQuantize::None,
            },
            Command::TrackSetMonitor {
                track: TRACK.into(),
                monitor: Monitor::In,
            },
            Command::DeviceInsert {
                track: TRACK.into(),
                position: 1,
                kind,
                chain: None,
            },
        ]);
        for (param, value) in values {
            studio.run(&[Command::DeviceSetParam {
                track: TRACK.into(),
                device: 1.into(),
                param,
                value: value.into(),
            }]);
        }
        // 計画は、鳴らしたエンジンが中身を使うので、鳴らすたびに 1 つ。
        let befores: Vec<usize> = (9_000..15_000).step_by(377).collect();
        let still = befores.iter().map(|_| [(); 3].map(|()| studio.plan()));
        let still: Vec<_> = still.collect();
        studio.run(&[launch(1)]);
        let mut changed = 0;
        for (before, [one, other, kept]) in befores.into_iter().zip(still) {
            let play = |first: &RenderPlan, then: &RenderPlan| {
                let mut engine = Engine::new(SR);
                let mut out = Vec::new();
                for (plan, frames) in [(first, 0..before), (then, before..before + 4_000)] {
                    let heard: Vec<_> = frames.map(input).collect();
                    let mut part = vec![0.0; heard.len() * STEREO];
                    engine.render_heard(plan, &[], &heard, &mut part);
                    out.extend(part);
                }
                out.split_off((before - 1) * STEREO)
            };
            let steepest = |sound: &[f32]| {
                let pairs = sound.iter().zip(&sound[STEREO..]);
                pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
            };
            let (held, moved) = (play(&one, &kept), play(&other, &studio.plan()));
            assert!(steepest(&held) > 0.0, "{kind:?} {before}");
            changed += usize::from(held != moved);
            let step = steepest(&moved);
            assert!(step <= most * 1.001, "{kind:?} {before}: {step} / {most}");
        }
        assert!(changed > 0, "{kind:?}: 時計が戻っていません");
    }
}

/// 音のクリップは、ノートのクリップの上限 (1,024 拍) を過ぎても、頭へ戻らずに音の続きを鳴らし、自分の長さで頭へ戻る。
#[test]
fn a_long_clip_goes_on_past_the_length_of_a_clip_of_notes() {
    let file = noise(21, 3_100_000);
    let mut studio = with_clip(sound(48_000, std::slice::from_ref(&file)), 1_032.0);
    // 1 拍は 3,000 フレーム。
    studio.run(&[Command::TempoSet { bpm: 960.0 }, launch(1)]);
    let mut engine = Engine::new(SR);
    let _ = render(&mut engine, &studio.plan(), 100);
    studio.run(&[seek(1_030.0)]);
    let out = render(&mut engine, &studio.plan(), 9_000);
    for n in 1_000..5_900 {
        assert_eq!(out[n], [stored(file[3_090_000 + n]); 2], "{n}");
    }
    for n in 7_000..9_000 {
        assert_eq!(out[n], [stored(file[n - 6_000]); 2], "{n}");
    }
}
