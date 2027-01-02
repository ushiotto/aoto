//! 伸び縮みの仕事の量と、折り返しの手前のつなぎが、前と変わらないところ。

use std::cell::Cell;

use aoto_core::{
    AssetSource, AudioClip, Command, Identity, Session, Warp, WarpMarker, WarpMarkers, WarpMode,
};
use proptest::prelude::*;

use super::*;
use crate::voices::guide::tests::sample;
use crate::voices::map::Lender;
use crate::voices::Sound;

thread_local! {
    static BY_THE_SOUND: Cell<bool> = const { Cell::new(false) };
}

/// 折り返しの手前のつなぎに使う長さを、#616 を直す前と同じく、読める音だけで決めるか。
pub(super) fn goes_by_the_sound_alone() -> bool {
    BY_THE_SOUND.get()
}

/// 高く読んで、次の頭までの音が短くても、探す回数は、決まった割合より増えない (仕事の量は、鳴らす音の中身によらない)。
#[test]
fn a_high_pitch_does_not_search_without_end() {
    let rate = SampleRate::new(48_000).expect("rate");
    let mut samples = vec![0.0; 96_000];
    for (n, x) in samples.iter_mut().enumerate() {
        *x = (n as f64 * 0.05).sin() * 0.5 * (-((n % 6_000) as f64) / 900.0).exp();
    }
    let sample = sample(&samples, None);
    let source = AssetSource {
        name: "x.wav".to_owned(),
        content: Identity::from_digest(1 << 20, [1; 32]),
        channels: 1,
        sample_rate: 48_000,
        frames: 96_000,
    };
    let mut session = Session::default();
    let add = Command::AssetAdd {
        source: Box::new(source.clone()),
    };
    session.dispatch(&add).expect("asset");
    for (transpose, most) in [(0.0, 18), (12.0, 34), (24.0, 68), (36.0, 124)] {
        let marker = |frame, beat| WarpMarker { frame, beat };
        let markers = vec![marker(0, 0.0), marker(96_000, 6.0)];
        let audio = AudioClip {
            transpose,
            warp: Some(Warp {
                enabled: true,
                mode: WarpMode::Beats,
                markers: WarpMarkers::new(markers).expect("markers"),
            }),
            ..AudioClip::whole(session.project().assets[0].id, &source)
        };
        let mut lender = Lender::default();
        let mut map = None;
        let patch = Patch::of_clip(&audio, &Sound::Whole(sample.clone()), rate, |warp| {
            map = Some(lender.lend(warp));
            map.clone()
        });
        let (patch, map) = (patch.expect("patch"), map.expect("map"));
        // 120 BPM: 1.5 倍に伸びる。
        let start = (rate, 1.0 / 24_000.0);
        let from = (0, 0.0, true);
        let voice = Stretcher::at(&patch, &map, Kernels::shared(), start, from, true);
        let mut voice = voice.expect("voice");
        let mut out = vec![[0.0; 2]; 48_000];
        // 打音 (6,000 フレームめ → 9,000) の直前では、頭へ移っていく切れ端も読む。仕事の量に数える。
        let (before, after) = out.split_at_mut(8_980);
        voice.render(before);
        assert!((1..=2).contains(&voice.joining()));
        voice.render(after);
        assert!(voice.searched <= most, "{transpose}: {}", voice.searched);
    }
}

/// `hits` に打音のある 1 秒の音を、`own` BPM のクリップとしてくり返し、`bpm` の曲で鳴らしたもの。
#[derive(Debug)]
struct Loop {
    hits: Vec<u32>,
    span: (u64, u64),
    fade: f32,
    transpose: f32,
    own: f64,
    bpm: f64,
}

impl Loop {
    fn play(&self, as_before: bool) -> Vec<[f64; 2]> {
        const FRAMES: u32 = 48_000;
        let rate = SampleRate::new(48_000).expect("rate");
        let mut samples: Vec<f64> = (0..FRAMES)
            .map(|n| (f64::from(n) * 0.02).sin() * 0.1)
            .collect();
        for hit in &self.hits {
            for (n, x) in samples.iter_mut().skip(*hit as usize).take(900).enumerate() {
                *x += (n as f64 * 0.7).cos() * 0.8 * (-(n as f64) / 120.0).exp();
            }
        }
        let source = AssetSource {
            name: "x.wav".to_owned(),
            content: Identity::from_digest(1 << 20, [1; 32]),
            channels: 1,
            sample_rate: 48_000,
            frames: FRAMES.into(),
        };
        let mut session = Session::default();
        let add = Command::AssetAdd {
            source: Box::new(source.clone()),
        };
        session.dispatch(&add).expect("asset");
        let marker = |frame, beat| WarpMarker { frame, beat };
        let markers = vec![marker(0, 0.0), marker(FRAMES.into(), self.own / 60.0)];
        let mut audio = AudioClip {
            transpose: self.transpose,
            looping: true,
            loop_fade_ms: self.fade,
            warp: Some(Warp {
                enabled: true,
                mode: WarpMode::Beats,
                markers: WarpMarkers::new(markers).expect("markers"),
            }),
            ..AudioClip::whole(session.project().assets[0].id, &source)
        };
        (audio.loop_span.start, audio.loop_span.end) = self.span;
        let sound = sample(&samples, None);
        for hit in &self.hits {
            assert!(sound.onsets().contains(hit), "{hit}: {:?}", sound.onsets());
        }
        let sound = Sound::Whole(sound);
        let mut lender = Lender::default();
        let patch = Patch::of_clip(&audio, &sound, rate, |warp| Some(lender.lend(warp)));
        let patch = patch.expect("patch");
        let map = patch.map.clone().expect("map");
        let start = (rate, self.bpm / 60.0 / 48_000.0);
        BY_THE_SOUND.set(as_before);
        let voice = Stretcher::at(&patch, &map, Kernels::shared(), start, (0, 0.0, true), true);
        // 2 度折り返す。
        let long = self.span.1 * 2 - self.span.0 + 4_000;
        let long = usize::try_from(round(long as f64 * self.own / self.bpm)).expect("small");
        let mut out = vec![[0.0; 2]; long];
        voice.expect("voice").render(&mut out);
        BY_THE_SOUND.set(false);
        out
    }

    /// 最後の打音のあとで、折り返すまでの時間の半分のほうが、読める音の 1/3 より、はっきり長いか。
    fn has_time(&self) -> bool {
        let last = self
            .hits
            .iter()
            .rev()
            .find(|hit| u64::from(**hit) < self.span.1);
        let from = last.map_or(0, |hit| u64::from(*hit)).max(self.span.0);
        let rest = (self.span.1 - from) as f64;
        let read = rest / f64::from(self.transpose / 12.0).exp2();
        read / 3.0 + 200.0 <= rest * self.own / self.bpm / 2.0
    }
}

fn a_loop() -> impl Strategy<Value = Loop> {
    (
        (3_000u32..26_000, 300u32..9_000),
        (1_000u64..9_000, 0.0f32..60.0),
        prop_oneof![1 => Just(0.0f32), 2 => 0.0f32..24.0, 2 => -24.0f32..0.0],
        (
            60.0f64..180.0,
            prop_oneof![1 => 0.4f64..1.0, 1 => 1.0f64..2.5],
        ),
    )
        .prop_map(
            |((first, before), (start, fade), transpose, (own, faster))| Loop {
                hits: vec![first, 40_000 - before],
                span: (start, 40_000),
                fade,
                transpose,
                own,
                bpm: own * faster,
            },
        )
}

/// 折り返すまでの時間が足りているループは、#616 を直す前と、1 ビットも違わない。もとの高さか高く、もとのテンポか遅く鳴らすループは、
/// 打音がどこにあっても、いつも足りている。
#[test]
fn a_loop_with_time_to_fold_sounds_as_it_did_to_the_bit() {
    let mut runner = proptest::test_runner::TestRunner::new(aoto_cases::usual(96));
    let (same, other) = (Cell::new(0), Cell::new(0));
    let run = runner.run(&a_loop(), |scene| {
        let bits = |as_before| -> Vec<u64> {
            let out = scene.play(as_before);
            out.iter().map(|[left, _]| left.to_bits()).collect()
        };
        let is_same = bits(false) == bits(true);
        if scene.has_time() || (scene.transpose >= 0.0 && scene.bpm <= scene.own) {
            prop_assert!(is_same);
            same.set(same.get() + 1);
        } else if !is_same {
            other.set(other.get() + 1);
        }
        Ok(())
    });
    run.unwrap_or_else(|error| panic!("{error}"));
    // 比べているのが、本当に違う 2 つの決め方であること。
    aoto_cases::met([
        ("時間が足りて、同じ", same.get(), 21),
        ("足りなくて、違う", other.get(), 6),
    ]);
}
