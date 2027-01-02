//! 区間ごとに、もとの速さで鳴らすか伸び縮みさせるかを決めても、読んでいるところが、マーカーの言うところから離れないこと
//! ([`super::super::section`])。

use aoto_core::{AssetSource, Command, Identity, Session, WarpMarker, WarpMarkers, WarpMode};
use proptest::prelude::*;

use super::*;
use crate::voices::guide::tests::sample;
use crate::voices::section::MISS;

const RATE: u32 = 48_000;
/// 120 BPM で、1 フレームに進む拍。
const PACE: f64 = 1.0 / 24_000.0;
/// 混ぜ終わるより長い。
const LONG: usize = 1_000;

/// マーカーのあいだの長さ (フレーム) と、120 BPM で鳴らしたときに、そこで足りない・余るフレーム数。
type Gap = (u64, f64);

fn patch(gaps: &[Gap], transpose: f32, looped: Option<(u64, u64)>) -> (Patch, Lender) {
    let (mut frame, mut beat) = (0, 0.0);
    let mut markers = vec![WarpMarker { frame, beat }];
    for (long, miss) in gaps {
        frame += long;
        beat += (*long as f64 + miss) * PACE;
        markers.push(WarpMarker { frame, beat });
    }
    let samples: Vec<f64> = (0..frame).map(|n| (n as f64 * 0.05).sin() * 0.5).collect();
    let source = AssetSource {
        name: "x.wav".to_owned(),
        content: Identity::from_digest(1 << 24, [1; 32]),
        channels: 1,
        sample_rate: RATE,
        frames: frame,
    };
    let mut session = Session::default();
    let add = Command::AssetAdd {
        source: Box::new(source.clone()),
    };
    session.dispatch(&add).expect("asset");
    let mut audio = AudioClip {
        transpose,
        warp: Some(Warp {
            enabled: true,
            mode: WarpMode::Beats,
            markers: WarpMarkers::new(markers).expect("markers"),
        }),
        ..AudioClip::whole(session.project().assets[0].id, &source)
    };
    if let Some((start, end)) = looped {
        audio.loop_span.start = start;
        audio.loop_span.end = end;
        audio.looping = true;
    }
    let mut lender = Lender::default();
    let sound = Sound::Whole(sample(&samples, None));
    let rate = SampleRate::new(RATE).expect("rate");
    let patch = Patch::of_clip(&audio, &sound, rate, |warp| Some(lender.lend(warp)));
    (patch.expect("patch"), lender)
}

/// 鳴らしている発音と、曲の本当の位置 (クリップの頭からの拍)。
struct Song {
    reel: Reel,
    tuning: Tuning,
    beat: f64,
    /// 伸び縮みさせずに鳴らしているのを、見た回数。
    plain: usize,
}

impl Song {
    fn from(patch: &Patch, bpm: f64, beat: f64) -> Self {
        let mut tuning = Tuning::new(SampleRate::new(RATE).expect("rate"));
        tuning.set_tempo(bpm);
        let mut reel = Reel::default();
        let whole = age(beat, tuning.pace());
        let spare = beat - frames(whole) * tuning.pace();
        reel.turn_to(patch, (whole, spare), &tuning);
        Self {
            reel,
            tuning,
            beat,
            plain: 0,
        }
    }

    fn play(&mut self, count: usize) {
        let mut out = vec![[0.0; 2]; count];
        self.reel.render(&mut out, None, None);
        self.beat += count as f64 * self.tuning.pace();
    }

    /// 1 フレームの `part` のところで、テンポが `bpm` に変わる。
    fn change(&mut self, bpm: f64, part: f64) {
        let before = self.tuning.pace();
        self.play(1);
        self.tuning.set_tempo(bpm);
        self.beat += (1.0 - part) * (self.tuning.pace() - before);
        self.reel.keep_time(self.beat, &self.tuning);
    }

    /// 移っている途中でなければ、読み方が区間のとおりで、読んでいるところが、マーカーから 1 フレームに満たない。
    fn check(&mut self) -> Result<(), TestCaseError> {
        let Self { reel, tuning, .. } = self;
        // 混ぜ終わるのを待っているか、マーカーのところで、まだ見ていない: 区間は半フレーム手前から次のもので、見るのは 1 フレームあと。
        // 終わりまで読んだ音は、そこに止まっている。
        let ended = reel.now.as_ref().is_some_and(Deck::done);
        let waits = ended || reel.want.is_some() || reel.section.is_some_and(|left| left <= 2);
        let (Some(deck), Some(patch), false) = (&reel.now, &reel.played, waits) else {
            return Ok(());
        };
        let Some(spot) = Deck::spot(patch, tuning.pace(), self.beat) else {
            return Ok(());
        };
        prop_assert_eq!(deck.is_warped(), spot.stretches(), "{:?}", spot);
        if let Deck::Plain(voice, _) = deck {
            self.plain += 1;
            let miss = spot.miss(voice.place());
            prop_assert!(miss.abs() < MISS + 1e-6, "{miss}: {spot:?}");
        }
        Ok(())
    }
}

/// たいていは 120 BPM にほとんど合い、ときどき、はっきり違う区間。
fn gaps() -> impl Strategy<Value = Vec<Gap>> {
    let near = prop_oneof![
        prop::collection::vec((300..4_000_u64, -1.3..1.3), 1..40),
        prop::collection::vec((300..2_000_u64, 0.0..0.999), 20..60),
        prop::collection::vec((300..2_000_u64, -0.999..0.0), 20..60),
    ];
    let far = prop::collection::vec((any::<prop::sample::Index>(), -250.0..400.0), 0..4);
    (near, far).prop_map(|(mut gaps, far)| {
        for (at, miss) in far {
            let at = at.index(gaps.len());
            gaps[at].1 = miss;
        }
        gaps
    })
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// どのマーカーでも、どこから鳴らし始めても、ループを折り返しても、テンポが変わっても、読んでいるところは、マーカーの言うところから
    /// 1 フレームに満たない。同じところを、いま鳴らし始めても、読み方は同じ。
    #[test]
    fn the_place_read_is_never_a_frame_from_where_the_markers_say(
        gaps in gaps(),
        transpose in prop_oneof![Just(0.0_f32), Just(7.0), Just(-5.0)],
        looped in prop::option::of((0.0..0.6, 0.1..0.4)),
        from in 0.0..0.9,
        steps in prop::collection::vec((1..3_000_usize, prop::option::weighted(0.1, (0..4_usize, 0.0..1.0))), 1..60),
    ) {
        let total: u64 = gaps.iter().map(|gap| gap.0).sum();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "音の長さの中の、正の数"
        )]
        let part = |own: f64| (total as f64 * own) as u64;
        // 波形の 1 周として鳴るほど短いループは、ワープしない。
        let looped = looped.map(|(start, long)| (part(start), part(start) + part(long).max(2_500)));
        let looped = looped.filter(|(_, end)| *end <= total);
        let (patch, _lender) = patch(&gaps, transpose, looped);
        let mut song = Song::from(&patch, 120.0, total as f64 * from * PACE);
        for (count, change) in steps {
            song.play(count);
            song.check()?;
            if let Some((bpm, part)) = change {
                song.change([120.0, 120.01, 90.0, 171.3][bpm], part);
                song.check()?;
            }
            let mut fresh = Song::from(&patch, 120.0, song.beat);
            if song.tuning.pace().to_bits() == fresh.tuning.pace().to_bits() {
                fresh.play(1);
                fresh.check()?;
            }
        }
    }
}

/// 同じ向きの小さいずれが、1,000 の区間で続いても、溜まらない。溜まるままなら、900 フレームになる。
#[test]
fn a_thousand_small_misses_of_one_sign_do_not_add_up() {
    for miss in [0.9, -0.9] {
        let (patch, _lender) = patch(&[(960, miss); 1_000], 0.0, None);
        let mut song = Song::from(&patch, 120.0, 0.0);
        for _ in 0..1_800 {
            song.play(533);
            song.check().expect("within a frame");
        }
        assert!(song.plain > 1_000, "{}", song.plain);
    }
}

/// 1 つの区間だけが違うなら、ほかの区間は、録った音の値がそのまま鳴る (ずれても、整数のフレームだけ)。
#[test]
fn the_sections_beside_a_stretched_one_play_the_recorded_values() {
    let gaps = [(20_000, 0.0), (20_000, 5_000.0), (20_000, 0.0)];
    let (patch, _lender) = patch(&gaps, 0.0, None);
    let mut song = Song::from(&patch, 120.0, 0.0);
    for (frames, warped) in [(19_000, false), (5_000, true), (21_000 + LONG, false)] {
        song.play(frames);
        song.check().expect("within a frame");
        let deck = song.reel.now.as_ref().expect("a voice");
        assert_eq!(deck.is_warped(), warped);
        if let Deck::Plain(voice, _) = deck {
            assert_eq!(voice.place() % super::super::sampler::ONE, 0, "補間した");
        }
    }
}

/// もとの速さの区間から伸び縮みさせる区間へ移るときは、手前のつなぎをたどらない (はじめのフレームで、自分のつなぎを 1 度探すのはよい): たどれば、1 つの音で数十 µs かかり、
/// 全トラックが同じブロックで境を何度も越えると、締め切りに間に合わない (#551)。
#[test]
fn no_join_is_followed_where_a_plain_section_ends() {
    let gaps = [(4_000, 0.0), (4_000, 2_000.0)].repeat(20);
    let (patch, _lender) = patch(&gaps, 0.0, None);
    let mut song = Song::from(&patch, 120.0, 0.0);
    let (mut before, mut borders) = (false, 0);
    for _ in 0..20 * 10_000 - 100 {
        song.play(1);
        let now = song.reel.now.as_ref();
        let searched = now.and_then(|deck| match deck {
            Deck::Warped(voice) => Some(voice.searched()),
            _ => None,
        });
        if let Some(searched) = searched.filter(|_| !before) {
            assert!(searched <= 1, "{borders}: {searched}");
            borders += 1;
        }
        before = searched.is_some();
    }
    assert_eq!(borders, 20);
}
