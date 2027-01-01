//! 推定したテンポを、答えの形にする。

use aoto_core::{whole_beats, AudioClip, Bpm, Clip, FrameSpan, Project};
use aoto_ipc::{NoTempo, TempoEstimate, TempoMatch, TempoOffer, TempoSource};
use aoto_pcm::{Beat, NoBeat};

/// 推定したテンポは、どれも [`Bpm`] の範囲に入る ([`aoto_pcm::BEAT_TEMPOS`] の半分と倍でも)。
pub(crate) fn estimate(beat: Result<Beat, NoBeat>) -> TempoEstimate {
    let bpm = Bpm::clamped;
    match beat {
        Ok(beat) => TempoEstimate::Known {
            bpm: bpm(beat.bpm),
            half: bpm(beat.bpm / 2.0),
            double: bpm(beat.bpm * 2.0),
            first_frame: beat.first,
            steady: beat.steady,
        },
        Err(why) => TempoEstimate::Unknown {
            why: match why {
                NoBeat::TooShort => NoTempo::TooShort,
                NoBeat::NoPulse => NoTempo::NoPulse,
                NoBeat::Soft => NoTempo::Soft,
                NoBeat::Torn { one, other } => NoTempo::Torn {
                    one: bpm(one),
                    other: bpm(other),
                },
                NoBeat::Wandering => NoTempo::Wandering,
            },
        },
    }
}

/// クリップの、人が決めたもの。テンポを使っても、これは失わせない。
#[derive(Clone)]
pub(crate) struct Hand {
    /// 拍を、2 つより多いマーカーで決めてある。
    marked: bool,
    /// くり返す範囲の終わり。その先から鳴らし始めると、くり返さなくなる。
    loop_end: Option<u64>,
    /// いまの鳴らし始め。
    start: u64,
    /// 長さもループも、置いたときのまま。
    as_placed: bool,
}

impl Hand {
    pub(crate) fn of(project: &Project, clip: &Clip, audio: &AudioClip) -> Self {
        let warp = audio.warp.as_ref();
        Self {
            marked: warp.is_some_and(|warp| warp.markers.len() > 2),
            loop_end: audio.looping.then_some(audio.loop_span.end),
            start: audio.start,
            as_placed: project.is_as_placed(clip),
        }
    }

    /// テンポの使い方。名前のテンポ `named` が推定と同じなら、推定だけ: 1 拍めと同じ測り方のもの。
    pub(crate) fn offers(
        &self,
        (named, beside): (Option<Bpm>, Option<TempoMatch>),
        estimate: &TempoEstimate,
        (span, rate): (FrameSpan, u32),
    ) -> Vec<TempoOffer> {
        if self.marked {
            return Vec::new();
        }
        let (found, first) = match estimate {
            TempoEstimate::Known {
                bpm, first_frame, ..
            } => (Some(*bpm), *first_frame),
            TempoEstimate::Unknown { .. } => (None, None),
        };
        let first = first.filter(|first| self.loop_end.is_none_or(|end| *first < end));
        let named = named.filter(|_| beside != Some(TempoMatch::Same));
        let named = named.map(|bpm| (TempoSource::Name, bpm));
        let found = found.map(|bpm| (TempoSource::Estimate, bpm));
        let from = first.unwrap_or(self.start).max(span.start);
        #[expect(
            clippy::cast_precision_loss,
            reason = "アセットのフレーム数は 2^53 よりずっと小さい"
        )]
        let seconds = span.end.saturating_sub(from) as f64 / f64::from(rate);
        let offers = named.into_iter().chain(found);
        offers
            .map(|(from, bpm)| TempoOffer {
                from,
                bpm,
                first_frame: first,
                length_beats: (self.as_placed).then(|| whole_beats(seconds * bpm.get() / 60.0)),
            })
            .collect()
    }
}
