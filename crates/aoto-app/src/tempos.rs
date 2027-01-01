//! 推定したテンポを、答えの形にする。

use aoto_core::Bpm;
use aoto_ipc::{NoTempo, TempoEstimate};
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
