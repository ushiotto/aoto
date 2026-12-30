use aoto_core::{DeviceKind, DeviceSettings, ParamId};

use super::super::tests::{both, id, noise, Rig};
use super::super::{peak, DevicePlan, Frame};
use super::{scatter, IN, LINES, OUT};

const RATE: u32 = 48_000;

fn reverb(values: &[(ParamId, f32)]) -> DevicePlan {
    let mut settings = DeviceSettings::default_of(DeviceKind::Reverb);
    let base = [
        (ParamId::ReverbPreDelayMs, 0.0),
        (ParamId::ReverbDamping, 0.0),
        (ParamId::ReverbMix, 1.0),
    ];
    for (param, value) in base.iter().chain(values) {
        settings.set(*param, (*value).into()).expect("in range");
    }
    DevicePlan {
        id: id(1),
        arrived: 0,
        bypassed: false,
        settings,
        beat: 24_000.0,
        delay: 0,
        cue: None,
    }
}

fn heard(plan: DevicePlan, input: &[Frame], frames: usize) -> Vec<Frame> {
    heard_at(RATE, plan, input, frames)
}

fn heard_at(rate: u32, plan: DevicePlan, input: &[Frame], frames: usize) -> Vec<Frame> {
    let mut rig = Rig::new(rate);
    rig.settle(&[plan]);
    let mut out = input.to_vec();
    out.resize(frames, [0.0; 2]);
    rig.process(&mut out);
    out
}

fn left(out: &[Frame]) -> Vec<f64> {
    out.iter().map(|[left, _]| *left).collect()
}

fn energy(samples: &[f64]) -> f64 {
    samples.iter().map(|x| x * x).sum()
}

/// `hz` のまわりだけを残す。となりの、もっと長く残る音が混ざらないように、3 度通す。
fn around(samples: &[f64], hz: f64, rate: u32) -> Vec<f64> {
    (0..3).fold(samples.to_vec(), |samples, _| resonate(&samples, hz, rate))
}

fn resonate(samples: &[f64], hz: f64, rate: u32) -> Vec<f64> {
    let w = std::f64::consts::TAU * hz / f64::from(rate);
    let alpha = w.sin() / 10.0;
    let (a0, a1, a2) = (1.0 + alpha, -2.0 * w.cos(), 1.0 - alpha);
    let (mut x, mut y) = ([0.0; 2], [0.0; 2]);
    let each = samples.iter().map(|now| {
        let out = (alpha * now - alpha * x[1] - a1 * y[0] - a2 * y[1]) / a0;
        (x, y) = ([*now, x[0]], [out, y[0]]);
        out
    });
    each.collect()
}

/// 残響時間 (秒): これから先のエネルギーが -5 dB から -35 dB まで減る時間の 2 倍。
fn decay_time(samples: &[f64], rate: u32) -> f64 {
    let mut left = energy(samples);
    let whole = left;
    let mut ends = [None; 2];
    for (frame, x) in samples.iter().enumerate() {
        left -= x * x;
        for (end, db) in ends.iter_mut().zip([-5.0, -35.0]) {
            if end.is_none() && left < whole * 10f64.powf(db / 10.0) {
                *end = Some(frame as f64);
            }
        }
    }
    let [from, to] = ends.map(|end| end.expect("the tail decays"));
    2.0 * (to - from) / f64::from(rate)
}

#[test]
fn the_vectors_have_length_one_and_the_mixing_keeps_it() {
    for [a, b] in [IN, OUT] {
        assert!((super::dot(&a, &a) - 1.0).abs() < 1e-12);
        assert!(super::dot(&a, &b).abs() < 1e-12);
    }
    let mut x: [f64; LINES] = std::array::from_fn(|n| noise(5, 16)[n]);
    let before = energy(&x);
    scatter(&mut x);
    assert!((energy(&x) - before).abs() < 1e-12 * before);
}

/// 残響時間は、どのレートでも、どの大きさでも (いちばん長い線より短くても)、頼んだ秒数。高い音は、damping のぶん早く消える。
#[test]
fn the_tail_decays_in_the_time_asked_for() {
    let settings = [(0.1, 0.0), (0.5, 0.0), (2.0, 0.0), (2.0, 0.5), (4.0, 1.0)];
    // ほかのレートでは、違いが出るもの (長さと係数の換算) だけを見る。
    for (rate, sizes, settings) in [
        (48_000, &[0.0, 0.5, 1.0][..], &settings[..]),
        (44_100, &[0.5][..], &settings[3..4]),
        (96_000, &[0.5][..], &settings[3..4]),
        (192_000, &[1.0][..], &settings[..1]),
        (192_000, &[0.5][..], &settings[3..4]),
    ] {
        for size in sizes.iter().copied() {
            for (decay, damping) in settings.iter().copied() {
                let plan = reverb(&[
                    (ParamId::ReverbSize, size),
                    (ParamId::ReverbDecayS, decay),
                    (ParamId::ReverbDamping, damping),
                ]);
                let frames = super::frames_of(f64::from(decay) * 1_500.0 + 200.0, rate.into());
                let out = left(&heard_at(rate, plan, &[[1.0; 2]], frames));
                let short = decay < 0.2;
                // 測るフィルターの余韻 (250 Hz で 0.05 秒ほど) より短い響きは、フィルターを通さずに測る。
                let near = |hz| {
                    if short {
                        out.clone()
                    } else {
                        around(&out, hz, rate)
                    }
                };
                let [low, high] = [250.0, 8_000.0].map(|hz| decay_time(&near(hz), rate));
                let bright = f64::from(decay) / 10f64.powf(damping.into());
                println!("{rate} Hz size {size} decay {decay} damping {damping}: 250 Hz {low:.3} s, 8 kHz {high:.3} s (期待 {bright:.3})");
                // 線が数本しか通らないうちに消える響きは、なめらかには減らない。
                let loose = if short { 0.25 } else { 0.2 };
                assert!((low / f64::from(decay) - 1.0).abs() < loose, "{low}");
                assert!((high / bright - 1.0).abs() < loose, "{high}");
            }
        }
    }
}

/// どの設定の隅でも、鳴っている途中でどの隅へ動かしても: 上界は有限で、実際の音より小さくならず、響きは直流にならずに
/// 消えきって休む。
#[test]
fn every_corner_of_the_settings_dies_away_under_a_finite_bound() {
    let corners: Vec<DevicePlan> = (0..16u8)
        .map(|bits| {
            let pick = |bit: u8, ends: [f32; 2]| ends[usize::from(bits >> bit & 1)];
            reverb(&[
                (ParamId::ReverbSize, pick(0, [0.0, 1.0])),
                (ParamId::ReverbDecayS, pick(1, [0.1, 20.0])),
                (ParamId::ReverbDamping, pick(2, [0.0, 1.0])),
                (ParamId::ReverbPreDelayMs, pick(3, [0.0, 250.0])),
            ])
        })
        .collect();
    for rate in [44_100u32, 48_000, 96_000, 192_000] {
        // 大きい部屋の、短くて暗い響き (5) が、線のローパスの境のいちばん低いところ。
        let some = [(5, 5), (3, 5), (5, 3)];
        let all = (0..16).map(|from| (from, 15 - from));
        for (from, to) in all.filter(|_| rate == 48_000).chain(some) {
            let mut rig = Rig::new(rate);
            rig.settle(&corners[from..=from]);
            rig.process(&mut vec![[1.0, 0.3]; 5_500]);
            rig.settle(&corners[to..=to]);
            let mut frames = 0;
            while !rig.chain.is_at_rest() {
                if to & 2 != 0 && frames == rate as usize {
                    // 20 秒の響きは、消えるまで待たず、1 秒たったところで短くする。
                    rig.settle(&corners[to & !2..=to & !2]);
                }
                let reach = rig.reach();
                let mut out = vec![[0.0; 2]; rate as usize / 20];
                // 読みどころをつなぎ終えるまでは、上界を尋ねない ([`super::super::Chain::at_rest`])。
                let gliding = rig.chain.ramping();
                rig.process(&mut out);
                let loudest = out.iter().map(peak).fold(0.0, f64::max);
                assert!(reach.is_finite());
                assert!(gliding || loudest <= reach, "{loudest} > {reach}");
                frames += out.len();
                // -300 dB まで減って、0 になる。
                assert!(
                    frames < 40 * rate as usize,
                    "{rate} Hz: {from} → {to} が消えません ({loudest:e})"
                );
            }
            assert!(rig.reach().abs() <= 0.0);
        }
    }
}

/// 混ぜる割合と広がりを動かしているあいだは、線の係数も長さも計算し直さない。
#[test]
fn a_ramp_of_the_mix_or_the_width_does_not_shape_the_lines_again() {
    let mut rig = Rig::new(RATE);
    rig.settle(&[reverb(&[])]);
    rig.process(&mut vec![[0.1; 2]; 100]);
    let shapes = super::lines::SHAPES.get();
    rig.settle(&[reverb(&[
        (ParamId::ReverbMix, 0.2),
        (ParamId::ReverbWidth, 0.0),
    ])]);
    // 新しい計画の置き場は、受け取る前に 1 度だけ自分の係数を作る。
    let handed = super::lines::SHAPES.get();
    assert!(handed <= shapes + 2);
    rig.process(&mut vec![[0.1; 2]; 100]);
    assert_eq!(super::lines::SHAPES.get(), handed);
}

/// 残響時間を動かしても、係数を作るのは、つなぎの区切りごとに 1 度だけ。着いたら、ちょうどその値の係数になり、大きさと
/// 間 (読みどころ) が同時に動いても同じ。出る音は、ブロックの切り方によらない。
#[test]
fn a_ramp_of_the_decay_shapes_the_lines_a_few_times_and_lands_on_its_value() {
    let goal = [(ParamId::ReverbDecayS, 9.0), (ParamId::ReverbDamping, 0.1)];
    for with_size in [false, true] {
        let mut goal = goal.to_vec();
        if with_size {
            goal.push((ParamId::ReverbSize, 0.9));
        }
        let run = |sizes: &[usize]| {
            let mut rig = Rig::new(RATE);
            rig.settle(&[reverb(&[])]);
            rig.process(&mut vec![[0.1; 2]; 3_000]);
            let shapes = super::lines::SHAPES.get();
            rig.settle(&[reverb(&goal)]);
            let input = both(&noise(5, 2_400));
            let mut out = Vec::new();
            for size in sizes.iter().cycle() {
                let rest = &input[out.len()..];
                let mut part = rest[..rest.len().min(*size)].to_vec();
                if part.is_empty() {
                    break;
                }
                rig.process(&mut part);
                out.extend(part);
            }
            (rig, out, super::lines::SHAPES.get() - shapes)
        };
        let (mut rig, whole, shapes) = run(&[2_400]);
        println!("size {with_size}: {shapes} 度");
        assert!((1..=9).contains(&shapes), "{shapes}");
        for sizes in [&[1][..], &[7, 64, 1, 130], &[128]] {
            assert_eq!(run(sizes).1, whole, "{sizes:?}");
        }
        let unit = rig.chain.slots[0].unit.reverb().expect("a reverb");
        assert!(!unit.decaying() && !unit.taps.gliding());
        let exact = unit.shape_at(unit.decay);
        assert_eq!(unit.decay[0], 9.0 * f64::from(RATE));
        assert_eq!(format!("{:?}", unit.shape), format!("{exact:?}"));
    }
}

/// 響きの中に、いつまでも残る音程がない: 減り方を打ち消した響きのスペクトルの、いちばん高い山と平均の比を、同じ長さの雑音と比べる。
#[test]
fn the_tail_has_no_metallic_ringing() {
    const N: usize = 16_384;
    let crest = |samples: &[f64]| {
        let bins = (100..1_400).map(|bin| {
            // 200〜4100 Hz。ゲルツェルのアルゴリズム。
            let w = std::f64::consts::TAU * f64::from(bin) / N as f64;
            let (mut a, mut b) = (0.0, 0.0);
            for (n, x) in samples.iter().enumerate() {
                let window = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / N as f64).cos();
                (a, b) = (x * window + 2.0 * w.cos() * a - b, a);
            }
            a * a + b * b - 2.0 * w.cos() * a * b
        });
        let powers: Vec<f64> = bins.collect();
        let mean = powers.iter().sum::<f64>() / powers.len() as f64;
        10.0 * (powers.iter().fold(0.0f64, |most, x| most.max(*x)) / mean).log10()
    };
    let even = (1..5)
        .map(|seed| crest(&noise(seed, N)))
        .fold(0.0, f64::max);
    for (size, decay) in [
        (0.0, 0.8),
        (0.0, 2.0),
        (0.5, 1.0),
        (0.5, 2.5),
        (0.5, 6.0),
        (1.0, 2.5),
        (1.0, 8.0),
    ] {
        let plan = reverb(&[(ParamId::ReverbSize, size), (ParamId::ReverbDecayS, decay)]);
        let from = 12_000;
        let out = left(&heard(plan, &[[1.0, 0.0]], from + N));
        let flat = out[from..].iter().zip(0u32..);
        let flat: Vec<f64> = flat
            .map(|(x, n)| x * 10f64.powf(3.0 * f64::from(n) / f64::from(decay) / f64::from(RATE)))
            .collect();
        let rms = (energy(&flat) / N as f64).sqrt();
        let fourth = flat.iter().map(|x| (x / rms).powi(4)).sum::<f64>() / N as f64;
        println!(
            "size {size} decay {decay}: 山 {:.1} dB (雑音 {even:.1} dB)、4 次 {fourth:.2} (雑音 3)",
            crest(&flat)
        );
        assert!(crest(&flat) < even + 4.0);
        assert!(fourth < 4.0, "響きがまばらです");
    }
}

/// 残響時間と大きさを変えても、雑音を入れ続けたときの響きの大きさは、元の音と 3 dB も違わない。
#[test]
fn the_level_does_not_depend_on_the_decay() {
    for (size, decay) in [(0.0, 0.3), (0.5, 0.3), (0.5, 2.5), (1.0, 1.0), (1.0, 10.0)] {
        let plan = reverb(&[(ParamId::ReverbSize, size), (ParamId::ReverbDecayS, decay)]);
        let frames = 720_000;
        let (a, b) = (noise(3, frames), noise(4, frames));
        let input: Vec<Frame> = a.iter().zip(&b).map(|(a, b)| [*a, *b]).collect();
        let out = left(&heard(plan, &input, frames));
        let db = 10.0 * (energy(&out[480_000..]) / energy(&a[480_000..])).log10();
        println!("size {size} decay {decay}: {db:+.2} dB");
        assert!(db.abs() < 3.0);
    }
}

#[test]
fn the_width_goes_from_mono_to_unrelated_sides() {
    let sides = |width: f32| {
        let plan = reverb(&[(ParamId::ReverbWidth, width)]);
        let out = heard(plan, &both(&noise(9, 48_000)), 96_000);
        let [a, b] = [0, 1].map(|side| out.iter().map(|x| x[side]).collect::<Vec<_>>());
        let together: f64 = a.iter().zip(&b).map(|(a, b)| a * b).sum();
        together / (energy(&a) * energy(&b)).sqrt()
    };
    assert!((sides(0.0) - 1.0).abs() < 1e-12);
    let (half, full) = (sides(0.5), sides(1.0));
    println!("0.5: {half:.2}, 1: {full:.2}");
    assert!(full.abs() < 0.2 && half > full + 0.2 && half < 0.9);
}

/// 響き始めるのは、いちばん短い線のあと。どのレートでも、間のミリ秒のぶんだけ、ちょうど遅れる。
#[test]
fn the_pre_delay_moves_the_whole_tail_by_exactly_its_length() {
    for rate in [44_100u32, 48_000, 96_000, 192_000] {
        let second = rate as usize;
        let (quarter, first) = (second / 4, second / 100);
        let at = |ms: f32| {
            let plan = reverb(&[(ParamId::ReverbPreDelayMs, ms)]);
            heard_at(rate, plan, &[[1.0; 2]], second / 2)
        };
        let (now, later) = (at(0.0), at(250.0));
        let loudest = |out: &[Frame]| out.iter().map(peak).fold(0.0, f64::max);
        assert_eq!(loudest(&now[..first]), 0.0);
        assert!(loudest(&now) > 1e-2 * (48_000.0 / f64::from(rate)).sqrt());
        assert_eq!(loudest(&later[..quarter + first]), 0.0);
        assert_eq!(later[quarter..], now[..now.len() - quarter]);
    }
}

/// 大きさを動かし続けても、響きは増えていかない。動かした瞬間にも飛ばない。
#[test]
fn sweeping_the_size_neither_builds_up_nor_steps() {
    let plan = |size: f32| {
        reverb(&[
            (ParamId::ReverbSize, size),
            (ParamId::ReverbDecayS, 20.0),
            (ParamId::ReverbPreDelayMs, 100.0 * size),
        ])
    };
    let tone: Vec<Frame> = (0..48_000)
        .map(|n| [(f64::from(n) * 0.02).sin(); 2])
        .collect();
    let still = heard(plan(0.5), &tone, 240_000);
    let most = still.iter().map(peak).fold(0.0, f64::max);
    let step = |out: &[Frame]| {
        out.windows(2)
            .map(|x| (x[1][0] - x[0][0]).abs())
            .fold(0.0, f64::max)
    };
    for every in [100usize, 960, 1_111, 5_000] {
        let mut rig = Rig::new(RATE);
        rig.settle(&[plan(0.5)]);
        let mut out = tone.clone();
        out.resize(240_000, [0.0; 2]);
        for (block, size) in out
            .chunks_mut(every)
            .zip([0.0, 1.0, 0.3, 0.7].iter().cycle())
        {
            rig.settle(&[plan(*size)]);
            rig.process(block);
        }
        let moved = out.iter().map(peak).fold(0.0, f64::max);
        println!(
            "{every}: {moved:.2} (動かさなければ {most:.2})、段差 {:.4} / {:.4}",
            step(&out),
            step(&still)
        );
        assert!(moved < 2.0 * most, "{moved} / {most}");
        assert!(step(&out) < 3.0 * step(&still));
    }
}

/// 一定の値 (直流) は、響きに溜まらない: 鳴り始めの響きが消えたら、何も出ない。
#[test]
fn a_constant_does_not_ring() {
    let plan = reverb(&[(ParamId::ReverbDecayS, 0.5)]);
    let out = heard(plan, &vec![[1.0, 0.5]; 144_000], 144_000);
    let loudest = |out: &[Frame]| out.iter().map(peak).fold(0.0, f64::max);
    assert!(loudest(&out[..24_000]) > 0.05);
    assert!(
        loudest(&out[96_000..]) < 1e-4,
        "{}",
        loudest(&out[96_000..])
    );
}

/// どこも曲げず、止めない: 8 倍の音を入れれば、8 倍の響き。
#[test]
fn a_loud_sound_rings_as_loudly_as_it_is() {
    let plan = reverb(&[]);
    let input = noise(2, 4_800);
    let loud: Vec<f64> = input.iter().map(|x| x * 8.0).collect();
    let (a, b) = (
        heard(plan, &both(&input), 48_000),
        heard(plan, &both(&loud), 48_000),
    );
    assert!(b.iter().map(peak).fold(0.0, f64::max) > 2.0);
    for (a, b) in a.as_flattened().iter().zip(b.as_flattened()) {
        assert!((a * 8.0 - b).abs() < 1e-5);
    }
}

/// 長さが 2 の累乗の、スペクトルの大きさ (2 乗)。
fn spectrum(samples: &[f64]) -> Vec<f64> {
    let n = samples.len();
    let bits = n.trailing_zeros();
    let mut all = vec![[0.0f64; 2]; n];
    for (index, x) in samples.iter().enumerate() {
        let window = 0.5 - 0.5 * (std::f64::consts::TAU * index as f64 / n as f64).cos();
        all[index.reverse_bits() >> (usize::BITS - bits)] = [x * window, 0.0];
    }
    let mut half = 1;
    while half < n {
        let turns: Vec<Frame> = (0..half)
            .map(|k| -std::f64::consts::PI * k as f64 / half as f64)
            .map(|angle| [angle.cos(), angle.sin()])
            .collect();
        for block in all.chunks_exact_mut(2 * half) {
            let (low, high) = block.split_at_mut(half);
            for ((a, b), [cos, sin]) in low.iter_mut().zip(high).zip(&turns) {
                let [x, y] = [b[0] * cos - b[1] * sin, b[0] * sin + b[1] * cos];
                (*a, *b) = ([a[0] + x, a[1] + y], [a[0] - x, a[1] - y]);
            }
        }
        half *= 2;
    }
    let half = all.iter().take(n / 2);
    half.map(|[a, b]| a * a + b * b).collect()
}

/// 耳が 1 つにまとめて聞く幅 (臨界帯域、およそ 100 Hz か、周波数の 1/6) ごとに、いちばん強い細い山 (0.7 Hz) が持つ割合。返すのは、周波数と割合。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "正の、小さな番号"
)]
fn loudest_peaks(powers: &[f64], hz_per_bin: f64) -> Vec<(f64, f64)> {
    let mut found = Vec::new();
    let mut low = 100.0;
    while low < 8_000.0 {
        let high = low + f64::max(100.0, low / 6.0);
        let [from, to] = [low, high].map(|hz| (hz / hz_per_bin) as usize);
        let band = &powers[from..to];
        let near = ((0.7 / hz_per_bin).ceil() as usize).max(3);
        let peaks = band.windows(near).map(|x| x.iter().sum::<f64>());
        let (at, most) = peaks.enumerate().fold(
            (0, 0.0),
            |best, (at, x)| if x > best.1 { (at, x) } else { best },
        );
        found.push((
            low + (at + near / 2) as f64 * hz_per_bin,
            most / band.iter().sum::<f64>(),
        ));
        low = high;
    }
    found
}

/// 長い窓 (5.5 秒) で見て、響きのうしろのほうに、細く残る音程がない: 帯域ごとに、いちばん強い 1 つの共鳴の持つ割合が、
/// 1 秒めからと 5 秒めからで変わらない (どの共鳴も、同じ速さで消える)。
///
/// 割合の上限は、Size を 0 から 1 まで 41 とおり、入れる側を 3 とおり測って決めた: まん中は 0.21 で、同じ密さのでたらめな共鳴と同じ。
/// いちばん大きいのは、共鳴がいちばんまばらな (1 Hz に 0.3 本) Size 0.025 の 0.45 (でたらめなら、400 組のうちの最大が 0.39)。
#[test]
fn no_resonance_outlasts_the_others_in_the_late_tail() {
    let decay = 20.0;
    for (rate, size, input) in [
        (44_100, 0.0, [1.0, 0.0]),
        (48_000, 0.0, [0.0, 1.0]),
        (48_000, 0.025, [0.0, 1.0]),
        (96_000, 0.0, [1.0, 0.0]),
        (192_000, 0.0, [1.0, 0.0]),
    ] {
        let plan = reverb(&[
            (ParamId::ReverbSize, size),
            (ParamId::ReverbDecayS, decay),
            (ParamId::ReverbDamping, 0.05),
        ]);
        let second = rate as usize;
        let frames = (1usize << 18) * (second / 44_100).next_power_of_two();
        let out = left(&heard_at(rate, plan, &[input], 5 * second + frames));
        let [early, late] = [1, 5].map(|start| {
            let part = out[start * second..].iter().take(frames).zip(0u32..);
            // 減り方を打ち消す。
            let back = 3.0 / f64::from(decay) / f64::from(rate);
            let flat: Vec<f64> = part
                .map(|(x, n)| x * 10f64.powf(back * f64::from(n)))
                .collect();
            loudest_peaks(&spectrum(&flat), f64::from(rate) / frames as f64)
        });
        for ((hz, early), (_, late)) in early.iter().zip(&late) {
            let own = format!("{rate} Hz size {size}: {hz:.0} Hz {early:.3} -> {late:.3}");
            assert!(early.max(*late) < 0.5, "{own}");
            // 正しければ 9 % まで。1 本だけ消えない線があると 15 % から。(2 kHz より上は、共鳴の幅と窓の違いで、正しくてもばらつく。)
            assert!(*hz > 2_000.0 || (late / early).ln().abs() < 0.12, "{own}");
        }
    }
}
