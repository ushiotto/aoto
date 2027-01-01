use super::*;
use crate::{Loader, Pcm};
use proptest::prelude::*;

/// 本物の指紋の代わり: 番号と、左右の値のビットを混ぜたもの。
fn seal(piece: &Piece) -> Seal {
    let (left, right) = piece.padded();
    let mut mixed = [piece.index() as u64, 1, 2, 3];
    for (at, sample) in left.iter().chain(right.unwrap_or_default()).enumerate() {
        let lane = &mut mixed[at % 4];
        *lane = (*lane ^ u64::from(sample.to_bits())).wrapping_mul(0x0100_0000_01b3);
    }
    let bytes = mixed.map(u64::to_le_bytes);
    Seal(bytes.as_flattened().try_into().expect("32 bytes"))
}

fn noise(frames: usize, channels: u16, seed: u32) -> Vec<f64> {
    let mut noise = seed | 1;
    let samples = (0..frames * usize::from(channels)).map(|at| {
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        // ときどき急に大きくなり、フルスケールも超え、数でない値もある。
        let loud = (at % 9_001) as f64 / 7_000.0;
        match noise >> 20 {
            0 => f64::NAN,
            _ => (f64::from(noise >> 16) / 32_768.0 - 1.0) * loud,
        }
    });
    samples.collect()
}

fn rate() -> SampleRate {
    SampleRate::new(48_000).expect("rate")
}

fn survey(samples: &[f64], channels: u16, cut: usize) -> Survey {
    let step = usize::from(channels);
    let frames = samples.len() / step;
    let mut surveyor = Surveyor::new(frames as u64, channels, rate()).expect("room");
    for part in samples.chunks(cut * step) {
        surveyor.push(part, seal);
    }
    surveyor.finish(seal).expect("whole")
}

fn whole(samples: &[f64], channels: u16) -> Pcm {
    let frames = samples.len() / usize::from(channels);
    let mut loader = Loader::new(frames as u64, channels, rate()).expect("room");
    loader.push(samples);
    loader.finish().expect("whole")
}

/// 塊 `index` を、`samples` から `cut` フレームずつ渡して作る。
fn read(survey: &Survey, samples: &[f64], index: usize, cut: usize) -> Piece {
    let step = if survey.is_stereo() { 2 } else { 1 };
    let mut loader = survey.piece(index).expect("a piece");
    let frames = loader.frames();
    let at = |frame: u64| usize::try_from(frame).expect("small") * step;
    for part in samples[at(frames.start)..at(frames.end)].chunks(cut * step) {
        loader.push(part);
    }
    // 決めた長さより多いぶんは、捨てる。
    loader.push(&[0.5, 0.5]);
    loader.finish().expect("whole")
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

/// 塊の境の近くの長さ。前後のぶんより短い半端も、ちょうども。
fn lengths() -> impl Strategy<Value = usize> {
    let near = (0_usize..4, -400_isize..400);
    let near = near.prop_map(|(n, off)| (n * PIECE_FRAMES).saturating_add_signed(off).max(1));
    prop_oneof![near, 1_usize..3 * PIECE_FRAMES]
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// どう切って渡しても、塊は、まるごと読んだ音の同じところと 1 ビットも違わず、しるしも合う。打音の頭と全体の絵も同じ。
    #[test]
    fn every_piece_is_that_part_of_the_whole_sound(
        frames in lengths(),
        stereo: bool,
        seed: u32,
        cut in prop_oneof![1_usize..300, 1_usize..50_000],
    ) {
        let channels = if stereo { 2 } else { 1 };
        let samples = noise(frames, channels, seed);
        let (survey, pcm) = (survey(&samples, channels, cut), whole(&samples, channels));
        prop_assert_eq!(survey.frames(), pcm.frames());
        prop_assert_eq!(survey.rate(), pcm.rate());
        prop_assert_eq!(survey.broken_samples(), pcm.broken_samples());
        prop_assert_eq!(survey.onsets(), pcm.onsets());
        prop_assert_eq!(survey.outline(), pcm.outline());
        prop_assert_eq!(survey.pieces(), frames.div_ceil(PIECE_FRAMES));
        let (left, right) = pcm.padded();
        for index in 0..survey.pieces() {
            let piece = read(&survey, &samples, index, cut);
            prop_assert!(survey.knows(&piece, seal(&piece)), "{} of {}", index, survey.pieces());
            let from = index * PIECE_FRAMES;
            let to = frames.min(from + PIECE_FRAMES) + 2 * PAD_FRAMES;
            let (own_left, own_right) = piece.padded();
            prop_assert_eq!(bits(own_left), bits(&left[from..to]));
            prop_assert_eq!(own_right.map(bits), right.map(|right| bits(&right[from..to])));
        }
        prop_assert!(survey.piece(survey.pieces()).is_none());
    }

    /// 範囲の絵は、点の数も分け方も、まるごと読んだ音と同じ。それより狭くならず、刻み 1 つより遠くの音は入らない。
    #[test]
    fn a_picture_of_a_part_hides_nothing(
        frames in 1_usize..40_000,
        stereo: bool,
        seed: u32,
        from in 0_usize..45_000,
        length in 0_usize..45_000,
        points in 0_usize..300,
    ) {
        let channels = if stereo { 2 } else { 1 };
        let samples = noise(frames, channels, seed);
        let (survey, pcm) = (survey(&samples, channels, 1_000), whole(&samples, channels));
        let span = from..from + length;
        let (rough, exact) = (survey.outline_of(&span, points), pcm.outline_of(&span, points));
        prop_assert_eq!(rough.len(), exact.len());
        let parts = crate::even_parts(&span, frames, points);
        for ((rough, exact), part) in rough.iter().zip(&exact).zip(parts) {
            prop_assert!(rough[0] <= exact[0] && rough[1] >= exact[1]);
            let near = part.start.saturating_sub(GRAIN)..part.end + GRAIN;
            let near = pcm.outline_of(&near, 1)[0];
            prop_assert!(rough[0] >= near[0] && rough[1] <= near[1]);
        }
    }
}

/// 塊の数は、長さがちょうど塊の倍数でも、その隣でも、重なりの幅だけはみ出しても、多すぎず、足りなくもない。
#[test]
fn a_sound_that_ends_near_an_edge_has_exactly_its_pieces() {
    for base in [1, PIECE_FRAMES, 2 * PIECE_FRAMES] {
        for more in [
            0,
            1,
            PAD_FRAMES - 1,
            PAD_FRAMES,
            PAD_FRAMES + 1,
            PIECE_FRAMES - 1,
        ] {
            let frames = base + more;
            let samples = noise(frames, 1, 3);
            let survey = survey(&samples, 1, 8_192);
            assert_eq!(survey.pieces(), frames.div_ceil(PIECE_FRAMES), "{frames}");
            let last = survey.pieces() - 1;
            let piece = read(&survey, &samples, last, 8_192);
            assert!(survey.knows(&piece, seal(&piece)), "{frames}");
        }
    }
}

#[test]
fn a_piece_that_differs_anywhere_even_beside_its_own_frames_is_not_known() {
    let samples = noise(2 * PIECE_FRAMES + 5, 2, 7);
    let survey = survey(&samples, 2, 4_096);
    // 真ん中の塊: 手前の重なりの頭、自分の頭、自分の中、あとの重なりの終わり。
    let own = 2 * (PIECE_FRAMES - PAD_FRAMES);
    for at in [
        own,
        2 * PIECE_FRAMES,
        3 * PIECE_FRAMES + 1,
        samples.len() - 1,
    ] {
        let mut changed = samples.clone();
        changed[at] = 0.123;
        let piece = read(&survey, &changed, 1, 4_096);
        assert!(!survey.knows(&piece, seal(&piece)), "{at}");
    }
    let good = read(&survey, &samples, 1, 4_096);
    assert!(survey.knows(&good, seal(&good)));
    // ほかの塊のしるしでは、通らない。
    let other = read(&survey, &samples, 0, 4_096);
    assert!(!survey.knows(&good, seal(&other)));
}

#[test]
fn a_short_or_impossible_sound_has_no_survey() {
    let new = |frames, channels| Surveyor::new(frames, channels, rate());
    assert!(new(0, 1).is_none());
    assert!(new(5, 0).is_none() && new(5, 3).is_none());
    assert!(new(u64::MAX, 1).is_none() && new(1 << 62, 2).is_none());
    let mut short = new(3, 2).expect("room");
    short.push(&[0.5; 4], seal);
    assert!(short.finish(seal).is_none());
    let mut long = new(1, 2).expect("room");
    long.push(&[0.5; 9], seal);
    let long = long.finish(seal).expect("the rest is dropped");
    assert_eq!((long.frames(), long.pieces()), (1, 1));
    // 足りない塊も、できない。
    let mut loader = long.piece(0).expect("a piece");
    assert_eq!(loader.frames(), 0..1);
    loader.push(&[0.5]);
    assert!(loader.finish().is_none());
}
