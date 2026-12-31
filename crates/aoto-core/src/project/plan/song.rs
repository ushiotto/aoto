//! 曲に置いたクリップの編集。

use crate::change::Change;
use crate::command::family::{SeveralPlacements, Song};
use crate::command::CommandError;
use crate::ids::IdAllocator;
use crate::placements::Shift;
use crate::project::Project;
use crate::time::Beats;
use crate::time_edit::TimeEdit;
use crate::value_error::ValueError;

impl Project {
    pub(super) fn plan_several_placements(
        &self,
        command: SeveralPlacements<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            SeveralPlacements::PlacementsMove {
                placements,
                beats,
                tracks,
            } => {
                let (beats, tracks) = (*beats, *tracks);
                self.placements_moved(placements, Shift { beats, tracks }, ids)
            }
            SeveralPlacements::PlacementsCopy {
                placements,
                beats,
                tracks,
            } => {
                let (beats, tracks) = (*beats, *tracks);
                self.placements_copied(placements, Shift { beats, tracks }, ids)
            }
            SeveralPlacements::PlacementsRemove { placements } => {
                self.placements_removed(placements)
            }
        }
    }

    pub(super) fn plan_song(
        &self,
        command: Song<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Song::ArrangeAdd {
                track,
                scene,
                start,
                length,
            } => {
                let (own, clip) = self.slot_clip(*track, *scene)?;
                let length = length.map(beats_in_the_song).transpose()?;
                Self::arrange_add(own, clip, (self.beats_of(*start)?, length), ids)
            }
            Song::ArrangeRemove { track, placement } => self.arrange_remove(*track, *placement),
            Song::ArrangeMove {
                track,
                placement,
                start,
                to_track,
            } => self.arrange_move((*track, *placement), self.beats_of(*start)?, *to_track, ids),
            Song::ArrangeTrim {
                track,
                placement,
                start,
                end,
            } => {
                let span = (self.beats_of(*start)?, self.beats_of(*end)?);
                self.arrange_trim((*track, *placement), span, ids)
            }
            Song::ArrangeSplit {
                track,
                placement,
                at,
            } => self.arrange_split((*track, *placement), self.beats_of(*at)?, ids),
            Song::ArrangeDuplicate {
                track,
                placement,
                at,
            } => {
                let at = at.map(|at| self.beats_of(at)).transpose()?;
                self.arrange_duplicate((*track, *placement), at, ids)
            }
            Song::ArrangeOffset {
                track,
                placement,
                beats,
            } => self.arrange_offset(*track, *placement, beats_in_the_song(*beats)?, ids),
            Song::ArrangeFade {
                track,
                placement,
                fade_in,
                fade_out,
            } => {
                let rise = fade_in.map(beats_in_the_song).transpose()?;
                let fall = fade_out.map(beats_in_the_song).transpose()?;
                self.arrange_fade((*track, *placement), (rise, fall), ids)
            }
            Song::ArrangeInsertTime { at, length } => {
                let edit = TimeEdit::insert(self.beats_of(*at)?, beats_in_the_song(*length)?)?;
                self.retimed(edit, ids)
            }
            Song::ArrangeDeleteTime { start, end } => {
                let edit = TimeEdit::delete(self.beats_of(*start)?, self.beats_of(*end)?)?;
                self.retimed(edit, ids)
            }
            Song::ArrangeScene {
                scene,
                start,
                length,
                rests,
            } => {
                let scene = self.scene_index(*scene)?;
                let length = length.map(beats_in_the_song).transpose()?;
                self.arrange_scene(scene, (self.beats_of(*start)?, length), *rests, ids)
            }
        }
    }
}

/// 曲の長さと `offset` に書かれた拍を、時計の tick に直す。
fn beats_in_the_song(beats: f64) -> Result<Beats, CommandError> {
    Beats::from_f64(beats).map_err(|error| ValueError::from(error).into())
}
