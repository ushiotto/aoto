//! クリップの場所を、続けて当てる変更のあいだ覚えておく。

use crate::change::find::{broken, position, track_at};
use crate::command::CommandError;
use crate::ids::ClipId;
use crate::project::{Clip, Project, Track};
use crate::song::ClipAt;
use std::collections::BTreeMap;

#[cfg(doc)]
use crate::change::Change;

pub(super) fn slot_at(
    project: &mut Project,
    track: usize,
    scene: usize,
) -> Result<&mut Option<Clip>, CommandError> {
    let scene_index = position(scene, project.scenes.len(), "scene")?;
    track_at(project, track)?
        .clips
        .get_mut(scene_index)
        .ok_or_else(|| broken(format!("track {track} has no slot {scene}")))
}

pub(super) fn clip_at<'a>(
    project: &'a mut Project,
    places: &mut Places,
    track: usize,
    at: ClipAt,
) -> Result<&'a mut Clip, CommandError> {
    let missing = || broken(format!("there is no clip at track {track} / {at}"));
    let found = match at {
        ClipAt::Scene(scene) => slot_at(project, track, scene)?.as_mut(),
        ClipAt::Clip(id) => {
            let (own, place) = places.of(project, id).ok_or_else(missing)?;
            let index = position(track, project.tracks.len(), "track")?;
            let track = track_at(project, track)?;
            // 曲の上のものだけ。スロットのクリップは、シーンで指す。
            let here = own == index && place >= track.clips.len();
            here.then(|| placed_clip(track, place)).flatten()
        }
    };
    found.ok_or_else(missing)
}

/// クリップのある場所: トラックの位置と、[`Track::every_clip`] の順の位置 (どちらも 0 始まり)。
pub(crate) type Place = (usize, usize);

/// クリップの ID から、その場所。続けて当てる変更で、1 つごとに全部のクリップを探さないために、覚えておく。
///
/// 1 度めは探すだけで、2 度めに表を作る: 1 つだけの編集は、何も作らない。クリップの場所を変える変更のあとは、忘れる
/// ([`Change::moves_clips`])。忘れ損ねても、間違ったクリップは返さない: 表の場所にいるクリップの ID を確かめ、違えば探す。
#[derive(Debug, Default)]
pub(crate) enum Places {
    #[default]
    New,
    Asked,
    Known(BTreeMap<ClipId, Place>),
}

/// すべてのクリップと、その場所。
pub(crate) fn places_of(project: &Project) -> impl Iterator<Item = (ClipId, Place)> + '_ {
    let tracks = project.tracks.iter().enumerate();
    tracks.flat_map(|(track, own)| {
        let slots = own.clips.iter().enumerate();
        let slots = slots.filter_map(|(at, slot)| Some((at, slot.as_ref()?)));
        let song = (own.clips.len()..).zip(own.song.iter().map(|own| &own.clip));
        let clips = slots.chain(song);
        clips.map(move |(at, clip)| (clip.id, (track, at)))
    })
}

impl Places {
    pub(crate) fn of(&mut self, project: &mut Project, clip: ClipId) -> Option<Place> {
        *self = match std::mem::take(self) {
            Self::New => Self::Asked,
            Self::Asked => Self::Known(places_of(project).collect()),
            known @ Self::Known(_) => known,
        };
        if let Self::Known(places) = self {
            if let Some((track, at)) = places.get(&clip).copied() {
                let own = project.tracks.get_mut(track);
                let own = own.and_then(|own| placed_clip(own, at));
                if own.is_some_and(|own| own.id == clip) {
                    return Some((track, at));
                }
            }
        }
        let mut all = places_of(project);
        all.find(|(id, _)| *id == clip).map(|(_, place)| place)
    }
}

/// [`Places`] の場所にあるクリップ。
pub(super) fn placed_clip(track: &mut Track, at: usize) -> Option<&mut Clip> {
    match at.checked_sub(track.clips.len()) {
        None => track.clips.get_mut(at)?.as_mut(),
        Some(at) => track.song.get_mut(at).map(|own| &mut own.clip),
    }
}
