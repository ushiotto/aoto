//! オーディオクリップ (#45) を、エンジンを通して確かめる。
//!
//! 正解 ([`Reference`]) は、定義 (`aoto_core::audio_clip` の先頭) から書いたもの: どのフレームで、ファイルのどこを読むかを、
//! フレームごとに、頭から式で求める。エンジンのコードは 1 つも使わない。音のファイルはゆっくりしたサイン波なので、読む位置が
//! ずれれば、値に出る。

#![cfg(test)]

mod sampler_support;

use aoto_core::{
    ClipParam, ClipRef, Command, FollowDeed, FollowUnit, Generation, LaunchQuantize, ParamId,
    SongPosition,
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
    #![proptest_config(ProptestConfig::with_cases(100))]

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

/// クリップを替えると、新しいクリップは境界のフレームちょうどから鳴り、前のクリップは 5 ms で消える。
#[test]
fn a_swap_starts_the_new_clip_on_the_frame_and_fades_the_old_one() {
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
    for (n, frame) in out.iter().enumerate().take(4_000) {
        assert!((f64::from(frame[0]) - wave(0.002, (20_000 + n) as f64)).abs() < 1e-5);
    }
    let fading: Vec<f64> = (0..400)
        .map(|n| f64::from(out[4_000 + n][0]) - next[n])
        .collect();
    assert!(steepest(&fading) < 0.02, "{}", steepest(&fading));
    assert!(
        fading[241..].iter().all(|x| x.abs() < 1e-7),
        "5 ms で消える"
    );
    for n in 250..15_000 {
        assert_eq!(out[4_000 + n], [stored(next[n]); 2]);
    }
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
    assert_eq!(out[0], [0.0; 2], "立ち上げる");
    for n in 48..10_000 {
        assert_eq!(out[n], [stored(file[6_000 + n]); 2], "frame {n}");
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
    #![proptest_config(ProptestConfig::with_cases(96))]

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
