//! 推定したテンポを、答えの形にする。

use std::ops::Range;
use std::sync::Arc;

use aoto_core::{
    whole_beats, AssetId, AssetSource, AudioClip, Bpm, Clip, FrameSpan, Identity, Project,
};
use aoto_file::{Progress, Unloaded};
use aoto_ipc::{
    ClipTempo, NoTempo, TempoEstimate, TempoMatch, TempoOffer, TempoSource, MOST_HEARD_SECONDS,
};
use aoto_pcm::{Beat, NoBeat, Streamed};

use crate::jobs::Disk;
use crate::{Error, SoundFiles};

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

/// テンポを聞くクリップの、頼まれたときの姿。
#[derive(Clone)]
pub(crate) struct About {
    pub(crate) named: (AssetId, Identity),
    pub(crate) named_bpm: Option<Bpm>,
    /// 鳴らす区間。音の中にある。
    pub(crate) span: FrameSpan,
    pub(crate) rate: u32,
    pub(crate) hand: Hand,
}

impl About {
    /// 聞くところの終わり。
    fn until(&self) -> u64 {
        let most = MOST_HEARD_SECONDS.saturating_mul(u64::from(self.rate));
        self.span.end.min(self.span.start.saturating_add(most))
    }

    /// 聞くフレーム。
    pub(crate) fn heard(&self) -> Range<usize> {
        let at = |frame: u64| usize::try_from(frame).unwrap_or(usize::MAX);
        at(self.span.start)..at(self.until())
    }

    /// [`About::heard`] を聞いた結果 `beat` を、答えにする。`streamed` は、少しずつ読む音か。
    pub(crate) fn told(self, mut beat: Result<Beat, NoBeat>, streamed: bool) -> ClipTempo {
        let until = self.until();
        let Self {
            named: (asset, content),
            named_bpm,
            span,
            rate,
            hand,
        } = self;
        if let Ok(beat) = &mut beat {
            // 範囲の頭からではなく、ファイルの頭から。
            beat.first = beat.first.map(|first| first.saturating_add(span.start));
        }
        let estimate = estimate(beat);
        let beside_name = TempoMatch::beside(named_bpm, &estimate);
        let offers = if streamed {
            Vec::new()
        } else {
            hand.offers((named_bpm, beside_name), &estimate, (span, rate))
        };
        ClipTempo {
            asset,
            content,
            span,
            heard_until: (until < span.end).then_some(until),
            sample_rate: rate,
            named_bpm,
            estimate,
            beside_name,
            offers,
            streamed,
        }
    }
}

/// 少しずつ読む音の、テンポを聞く仕事の中身。音は、塊ごとに、確かめたときの中身かを見ながら読む。
pub(crate) struct LongListening {
    pub(crate) about: About,
    pub(crate) from: SoundFiles,
    pub(crate) source: AssetSource,
    pub(crate) record: Streamed,
}

impl LongListening {
    pub(crate) fn listen(self, files: &Disk, progress: &Arc<Progress>) -> Result<ClipTempo, Error> {
        let folder = self.from.place.find(files);
        let part = self.about.heard();
        let beat = folder
            .map_err(|_| Unloaded::Missing)
            .and_then(|folder| folder.beat(files, &self.source, (&self.record, &part), progress))
            .map_err(|why| Error::SoundNotHeard {
                name: self.source.name.clone(),
                why,
            })?;
        Ok(self.about.told(beat, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 聞くのは、区間の頭から 4 時間まで。それより短ければ、終わりまで聞いたことになり、何も言わない。
    #[test]
    fn at_most_four_hours_are_heard_and_the_answer_says_how_far() {
        let rate = 8_000;
        let most = 4 * 60 * 60 * 8_000;
        let about = |length| About {
            named: (
                serde_json::from_str("1").expect("an id"),
                Identity::from_digest(1, [0; 32]),
            ),
            named_bpm: None,
            span: FrameSpan {
                start: 500,
                end: 500 + length,
            },
            rate,
            hand: Hand {
                marked: false,
                loop_end: None,
                start: 500,
                as_placed: false,
            },
        };
        let heard = Ok(Beat {
            bpm: 120.0,
            first: Some(7),
            steady: true,
        });
        for (length, until) in [
            (1_000, None),
            (most, None),
            (most + 1, Some(500 + most)),
            (18 * 60 * 60 * 8_000, Some(500 + most)),
        ] {
            let about = about(length);
            let expected = 500..usize::try_from(500 + length.min(most)).expect("small");
            assert_eq!(about.heard(), expected);
            let told = about.told(heard, true);
            assert_eq!((told.heard_until, told.span.end), (until, 500 + length));
            let TempoEstimate::Known { first_frame, .. } = told.estimate else {
                panic!("{told:?}");
            };
            assert_eq!(first_frame, Some(507), "ファイルの頭から数える");
        }
    }
}
