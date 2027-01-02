//! 折り返しの手前の、最後の打音。つなぎ直しも、ループの頭の重なりも、打音の頭 (3 ms) にはかからない (#616)。

use super::*;

/// 打音の頭。つなぎは、ここを過ぎてから。
const HEAD: usize = 144;
const END: usize = 30_000;
const LOOP_START: usize = 6_000;

/// すぐに消える雑音の打音の、`n` フレームめ。
fn burst(seed: u64, n: usize) -> f64 {
    let mut x = (seed.wrapping_add(n as u64 + 1)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    let white = (x % 2_001) as f64 / 1_000.0 - 1.0;
    let white = if n == 0 { 0.9 } else { white };
    white * (-(n as f64) / 160.0).exp()
}

/// テンポ `bpm` の曲を、アプリは何 BPM で鳴らすか。テンポは 100 万分の 1 BPM の刻みで持つので、打音の来るフレームは、そちらから決まる (#630)。
fn kept(bpm: f64) -> f64 {
    aoto_core::Bpm::new(bpm).expect("a tempo").get()
}

/// 高さ `pitch` 半音、もとの `faster` 倍の速さの曲で、ループの終わりの `before` フレーム手前にある打音の、鳴りはじめ。
fn heard(before: usize, seed: u64, fade: f32, (pitch, faster): (f32, f64)) -> Vec<f64> {
    let hit = END - before;
    let mut samples = vec![0.0; END + 9_000];
    for (n, x) in samples.iter_mut().skip(hit).take(900).enumerate() {
        *x = burst(seed, n);
    }
    let mut studio = with_clip(mono(samples), 1_000.0);
    studio.run(&[
        source_tempo(SONG),
        sound_of(ClipParam::Transpose, pitch),
        sound_of(ClipParam::LoopFadeMs, fade),
        tempo(SONG * faster),
        Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        },
    ]);
    studio.run(&around(LOOP_START as u64, END as u64));
    studio.run(&[launch(1)]);
    let from = whole(hit as f64 * SONG / kept(SONG * faster));
    let out = left(&play(&studio, from + HEAD));
    out[from..].to_vec()
}

/// 違いの、もとの音に対する大きさ (dB)。
fn apart(found: &[f64], wanted: &[f64]) -> f64 {
    let energy = |own: &mut dyn Iterator<Item = f64>| own.map(|x| x * x).sum::<f64>();
    let gap = energy(&mut found.iter().zip(wanted).map(|(a, b)| a - b));
    let whole = energy(&mut wanted.iter().copied());
    assert!(whole > 0.1, "the hit sounds: {whole}");
    10.0 * (gap / whole).max(1e-20).log10()
}

/// 折り返すまで `rest` フレームの打音は、終わりの何フレーム手前にあって、頭が、遠くの打音とどれだけ違うか (dB)。
fn changed(rest: usize, seed: u64, fade: f32, (pitch, faster): (f32, f64)) -> (usize, f64) {
    // 打音の頭が鳴りきるだけの、折り返すまでの時間と、読める音は、どちらもある。
    let fastest = faster.max(f64::from(pitch / 12.0).exp2());
    let before = whole((rest as f64 * fastest).ceil()).min(16_000);
    let far = heard(20_000, seed, 0.0, (pitch, faster));
    let near = heard(before, seed, fade, (pitch, faster));
    (before, apart(&near, &far))
}

/// 打音が、フレームとフレームのほとんど真ん中に来る曲 (#630)。頼んだテンポでは 56554.4997、鳴らすテンポでは 56554.5001 フレーム。
#[test]
fn a_hit_near_the_middle_of_two_frames_is_looked_for_where_the_tempo_in_use_puts_it() {
    let faster = 0.522_239_612_080_251_8;
    let asked = (END - 465) as f64 / faster;
    let used = (END - 465) as f64 * SONG / kept(SONG * faster);
    assert_eq!((whole(asked), whole(used)), (56_554, 56_555));
    let (before, gap) = changed(889, 0, 40.0, (-24.0, faster));
    assert_eq!(before, 465);
    assert!(gap < -100.0, "{gap} dB");
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// 最後の打音の頭は、ループの終わりから遠い打音と、同じに鳴る。高さ・テンポ・重なりの長さ・終わりまでの長さによらない。
    #[test]
    fn the_last_hit_before_a_fold_keeps_its_head(
        rest in 220usize..4_000,
        seed in any::<u64>(),
        fade in prop_oneof![1 => Just(40.0f32), 2 => 0.0f32..60.0],
        pitch in prop_oneof![1 => Just(0.0f32), 1 => Just(-24.0f32), 4 => -48.0f32..24.0],
        faster in prop_oneof![1 => Just(1.0f64), 3 => 0.4f64..3.0],
    ) {
        // 曲と同じ速さで読む音は、伸び縮みさせず、ループの重なりも設定のとおり (打音にもかかる)。
        prop_assume!((f64::from(pitch / 12.0).exp2() / faster - 1.0).abs() > 0.05);
        let (before, gap) = changed(rest, seed, fade, (pitch, faster));
        prop_assert!(gap < -100.0, "{before} before the end: {gap} dB");
    }
}
