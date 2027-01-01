//! 少しずつ読む音 ([`super`]) が、鳴り始めうるところ: 頼まれてから読んだのでは間に合わない塊。
//!
//! 鳴らしている発音は、先の塊を自分で頼む。間に合わないのは、前もって頼む発音がいないところだけ:
//!
//! - **スロットのクリップの頭。** どれも、いつ起動されるか分からない。起動していなくても数える。
//! - **クリップの中のループの頭** (つなぎに読む、その手前から)。短いループは、すぐに折り返す。
//! - **曲の配置の始まり。** 途中から入るなら、そこで読んでいるはずのところ。クリップより長ければ、くり返すクリップの頭も。
//! - **曲のループの頭と、再生位置。** そこに配置があれば、その途中。
//!
//! それぞれ、読み始める塊と、その次。次まで鳴らすあいだに、残りは頼まれて届く。ここにないところへ跳べば (鳴らしながらの頭出しなど)、届くまで
//! 無音になる。

use std::collections::BTreeSet;

use aoto_core::{AudioClip, Beats, Clip, Project, SampleRate, SongTime};
use aoto_pcm::Samples;

use super::Place;
use crate::course::Course;
use crate::song;
use crate::timeline::{Playback, Timeline};
use crate::voices::{Patch, Sound};

/// オーディオクリップ `clip` が鳴らす音。まるごと置いてあれば、それ。なければ、少しずつ読むもの (伸び縮みさせるには、まるごと要る)。
pub(crate) fn sound_of(clip: &Clip, project: &Project, samples: &Samples) -> Option<Sound> {
    let audio = clip.audio()?;
    let source = &project.asset(audio.asset.into()).ok()?.source;
    if let Some(whole) = samples.get(source) {
        return Some(Sound::Whole(whole.clone()));
    }
    let pieces = samples.streamed(source)?;
    let plain = audio.warped().is_none();
    plain.then(|| Sound::Pieces(pieces.clone()))
}

/// 少しずつ読むクリップの鳴らし方。まるごと置いてある音なら `None`。
fn streamed<'a>(
    clip: &'a Clip,
    project: &Project,
    samples: &Samples,
    rate: SampleRate,
) -> Option<(&'a AudioClip, Patch)> {
    let audio = clip.audio()?;
    let sound = sound_of(clip, project, samples)?;
    if let Sound::Whole(_) = sound {
        return None;
    }
    Some((audio, Patch::of_clip(audio, &sound, rate, |_| None)?))
}

/// `project` を `samples` で、`rate` のエンジンで鳴らすときに、先に貸しておく塊 ([`super::Stay::Kept`])。`playhead` は、
/// 曲が止まっている (か、いまいる) 位置。
#[must_use]
pub fn starts(
    project: &Project,
    samples: &Samples,
    rate: SampleRate,
    playhead: Beats,
) -> BTreeSet<Place> {
    let mut places = BTreeSet::new();
    let slots = project.tracks.iter().flat_map(|track| &track.clips);
    for clip in slots.flatten() {
        if let Some((_, patch)) = streamed(clip, project, samples, rate) {
            patch.openings(0, &mut places);
        }
    }
    let time = SongTime::of(project);
    let range = project.transport.loop_range;
    let again = Beats::from_f64(range.start).ok().filter(|_| range.enabled);
    let jumps = [Some(playhead), again].into_iter().flatten();
    for own in project.tracks.iter().flat_map(|track| &track.song) {
        let Some((_, patch)) = streamed(&own.clip, project, samples, rate) else {
            continue;
        };
        let lap = Playback::looping(&own.clip).loop_length().ticks().max(1);
        // 次の周に入るなら、そこでまた、クリップの頭から鳴り始める。
        let begun = song::origin(own).elapsed(own.start).ticks() % lap;
        if begun + own.end.ticks() > lap + own.start.ticks() {
            patch.openings(0, &mut places);
        }
        let inside = jumps.clone().filter(|at| (own.start..own.end).contains(at));
        for at in std::iter::once(own.start).chain(inside) {
            // クリップの、この周の頭。
            let since = song::origin(own).elapsed(at).ticks() % lap;
            let since = at.ticks().cast_signed() - since.cast_signed();
            let clock = Timeline::along(rate, time.tempo(), at);
            let onset = Course::of(&clock, time.tempo()).onset(since, clock.frame_at(at));
            let age = onset.age.unwrap_or(0);
            // エンジンの時計は、別のところから数えているので、1 フレームずれうる。塊の境なら、手前の塊も要る。
            for age in [age.saturating_sub(2), age] {
                patch.openings(age, &mut places);
            }
        }
    }
    places
}
