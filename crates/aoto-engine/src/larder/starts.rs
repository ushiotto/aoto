//! 少しずつ読む音 ([`super`]) が、鳴り始めうるところ: 頼まれてから読んだのでは間に合わない塊。
//!
//! 鳴らしている発音は、先の塊を自分で頼む。間に合わないのは、前もって頼む発音がいないところだけ:
//!
//! - **スロットのクリップの頭。** どれも、いつ起動されるか分からない。起動していなくても数える。
//! - **クリップの中のループの頭** (つなぎに読む、その手前から)。短いループは、すぐに折り返す。
//! - **もうすぐ始まる曲の配置。** 再生位置から [`AHEAD_SECONDS`] 秒のうちに始まるもの。途中から入るなら、そこで読んでいるはずのところ。
//!   クリップより長ければ、くり返すクリップの頭も。曲には何千も置けるので、すべては持たない: 読む側が、曲が進むのに合わせて聞き直す。
//! - **曲のループの頭と、再生位置。** そこに配置があれば、その途中。ループの頭からも、同じ秒数のうちに始まるもの。
//!
//! それぞれ、読み始める塊と、その次。次まで鳴らすあいだに、残りは頼まれて届く。ここにないところへ跳べば (鳴らしながらの頭出しなど)、届くまで
//! 無音になる。

use std::collections::BTreeSet;

use aoto_core::{
    AudioClip, Beats, Clip, Placement, Project, Runtime, SampleRate, SongTime, MAX_BPM,
};
use aoto_pcm::Samples;

use super::Place;
use crate::course::Course;
use crate::song;
use crate::timeline::{Playback, Timeline};
use crate::voices::{Patch, Sound};
use crate::Play;

/// 再生位置から何秒のうちに始まる配置の塊を、先に貸すか。読む側は、これよりずっと短い間で、[`starts`] を聞き直すこと。
pub const AHEAD_SECONDS: u32 = 8;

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

/// スロットのクリップが鳴り始めうるところの塊。いつ起動されても間に合うように、いつも貸しておく ([`super::Stay::Kept`])。
#[must_use]
pub fn openings(project: &Project, samples: &Samples, rate: SampleRate) -> BTreeSet<Place> {
    let mut places = BTreeSet::new();
    let slots = project.tracks.iter().flat_map(|track| &track.clips);
    for clip in slots.flatten() {
        if let Some((_, patch)) = streamed(clip, project, samples, rate) {
            patch.openings(0, &mut places);
        }
    }
    places
}

/// `project` を `samples` で、`rate` のエンジンで鳴らすときに、先に貸しておく塊 ([`super::Stay::Kept`])。`playhead` は、
/// 曲が止まっている (か、いまいる) 位置。そこから [`AHEAD_SECONDS`] 秒のうちに始まる配置までなので、鳴らしているあいだは、聞き直す。
#[must_use]
pub fn starts(
    project: &Project,
    samples: &Samples,
    rate: SampleRate,
    playhead: Beats,
) -> BTreeSet<Place> {
    let mut places = openings(project, samples, rate);
    let time = SongTime::of(project);
    let range = project.transport.loop_range;
    let again = Beats::from_f64(range.start).ok().filter(|_| range.enabled);
    let jumps = [Some(playhead), again].into_iter().flatten();
    let frame = |at| Timeline::along(rate, time.tempo(), at).frame_at(at).get();
    let ahead = u64::from(AHEAD_SECONDS) * u64::from(rate.hz());
    // いちばん速いテンポでも届かないところは、時計を作るまでもない。
    let far = Beats::from_f64(f64::from(AHEAD_SECONDS) * MAX_BPM / 60.0).unwrap_or(Beats::ZERO);
    let windows: Vec<_> = (jumps.clone())
        .map(|at| (at, at.saturating_add(far), frame(at).saturating_add(ahead)))
        .collect();
    for own in project.tracks.iter().flat_map(|track| &track.song) {
        let soon = windows
            .iter()
            .any(|(at, far, until)| (*at..*far).contains(&own.start) && frame(own.start) < *until);
        let inside = jumps.clone().filter(|at| (own.start..own.end).contains(at));
        let mut from = inside.chain(soon.then_some(own.start)).peekable();
        if from.peek().is_none() {
            continue;
        }
        if let Some((_, patch)) = streamed(&own.clip, project, samples, rate) {
            turns(own, &patch, (rate, &time), from, &mut places);
        }
    }
    places
}

/// 曲が `playhead` から鳴るとき、その場で要る塊 ([`starts`] のうち、いちばん急ぐもの): そこにある配置の、途中。
#[must_use]
pub fn underfoot(
    project: &Project,
    samples: &Samples,
    rate: SampleRate,
    playhead: Beats,
) -> BTreeSet<Place> {
    let mut places = BTreeSet::new();
    let time = SongTime::of(project);
    let song = project.tracks.iter().flat_map(|track| &track.song);
    for own in song.filter(|own| (own.start..own.end).contains(&playhead)) {
        if let Some((_, patch)) = streamed(&own.clip, project, samples, rate) {
            let here = std::iter::once(playhead);
            turns(own, &patch, (rate, &time), here, &mut places);
        }
    }
    places
}

/// 配置 `own` を、`from` のそれぞれの拍から鳴らすときに要る塊と、くり返すときに戻るクリップの頭。
fn turns(
    own: &Placement,
    patch: &Patch,
    (rate, time): (SampleRate, &SongTime),
    from: impl Iterator<Item = Beats>,
    places: &mut BTreeSet<Place>,
) {
    let lap = Playback::looping(&own.clip).loop_length().ticks().max(1);
    // 次の周に入るなら、そこでまた、クリップの頭から鳴り始める。
    let begun = song::origin(own).elapsed(own.start).ticks() % lap;
    if begun + own.end.ticks() > lap + own.start.ticks() {
        patch.openings(0, places);
    }
    for at in from {
        // クリップの、この周の頭。
        let since = song::origin(own).elapsed(at).ticks() % lap;
        let since = at.ticks().cast_signed() - since.cast_signed();
        let clock = Timeline::along(rate, time.tempo(), at);
        let onset = Course::of(&clock, time.tempo()).onset(since, clock.frame_at(at));
        let age = onset.age.unwrap_or(0);
        // エンジンの時計は、別のところから数えているので、1 フレームずれうる。塊の境なら、手前の塊も要る。
        for age in [age.saturating_sub(2), age] {
            patch.openings(age, places);
        }
    }
}

/// 書き出しで、`from` フレームめから `until` フレームめの手前までの、どこかで要るかもしれない塊。頼んでから読んだのでは間に合わない。
#[derive(Debug)]
pub(crate) struct Stretch {
    pub(crate) from: u64,
    pub(crate) until: u64,
    pub(crate) places: BTreeSet<Place>,
}

/// 曲の頭から書き出すときに要る塊を、始まる順に。曲なら配置ごと: 何千あっても、同時に要るのは、そのとき鳴っているものだけ。
/// 起動したクリップなら、それと、フォローアクションで移りうるもの。
pub(crate) fn stretches(
    project: &Project,
    runtime: &Runtime,
    samples: &Samples,
    (rate, play): (SampleRate, Play),
) -> Vec<Stretch> {
    let mut all = Vec::new();
    match play {
        Play::Launched => {
            let wander = project.scenes.iter().any(|scene| scene.follow.is_some());
            let mut places = BTreeSet::new();
            for track in &project.tracks {
                let playing = runtime.clip_of(track.id);
                let slots = || track.clips.iter().flatten();
                let leaves = slots().any(|clip| clip.launch.follow.is_some());
                let heard = |clip: &&Clip| wander || leaves || playing == Some(clip.id);
                for clip in slots().filter(heard) {
                    if let Some((_, patch)) = streamed(clip, project, samples, rate) {
                        patch.openings(0, &mut places);
                    }
                }
            }
            all.push(Stretch {
                from: 0,
                until: u64::MAX,
                places,
            });
        }
        Play::Song => {
            let time = SongTime::of(project);
            let frame = |at| Timeline::along(rate, time.tempo(), at).frame_at(at).get();
            for own in project.tracks.iter().flat_map(|track| &track.song) {
                if let Some((_, patch)) = streamed(&own.clip, project, samples, rate) {
                    let mut places = BTreeSet::new();
                    let from = std::iter::once(own.start);
                    turns(own, &patch, (rate, &time), from, &mut places);
                    all.push(Stretch {
                        from: frame(own.start),
                        until: frame(own.end),
                        places,
                    });
                }
            }
            all.sort_by_key(|own| own.from);
        }
    }
    all
}
