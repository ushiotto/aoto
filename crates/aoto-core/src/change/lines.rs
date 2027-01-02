//! エンベロープと、曲の線の変更。

use crate::change::bit;
use crate::change::family::Lines;
use crate::change::find::{broken, track_by_id};
use crate::change::places::{placed_clip, Places};
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::envelope::{check_envelopes, line_to, put_line, Envelope, EnvelopeError};
use crate::ids::{ClipId, Host, TrackId};
use crate::points::PointsEdit;
use crate::project::Project;
use crate::target::LineTarget;
use crate::transport::MAX_SONG_BEATS;
use std::sync::Arc;

impl Lines<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        places: &mut Places,
        direction: Direction,
    ) -> Result<(), CommandError> {
        match (self, direction) {
            (
                Self::Envelope {
                    clip_id,
                    target,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                let own = (*clip_id, *target);
                put_envelope(project, places, own, from.as_ref(), to.as_ref())
            }
            (
                Self::SongLine {
                    track_id,
                    target,
                    edit,
                },
                _,
            ) => put_song_line(project, (*track_id, *target), edit, direction),
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::Envelope { before, after, .. } => before == after,
            Self::SongLine { edit, .. } => edit.changes_nothing(),
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            // 作る・消すのは、値の書き換えではない。
            Self::Envelope { before, after, .. } => {
                let (before, after) = (before.as_ref()?, after.as_ref()?);
                Some(bit(before != after, 0))
            }
            Self::SongLine { edit, .. } => edit
                .keeps_the_line()
                .then(|| bit(!edit.changes_nothing(), 0)),
        }
    }

    /// [`Change::followed_by`]
    pub(super) fn followed_by(self, next: Self) -> Option<Change> {
        match (self, next) {
            (
                Self::Envelope {
                    clip_id,
                    target,
                    before,
                    after,
                },
                Self::Envelope {
                    clip_id: same_clip,
                    target: same_target,
                    before: joint,
                    after: newer,
                },
            ) if (clip_id, target) == (same_clip, same_target) && after == joint => {
                Some(Change::Envelope {
                    clip_id: *clip_id,
                    target: *target,
                    before: before.clone(),
                    after: newer.clone(),
                })
            }
            // 離れた点の書き換えは、違うノートの書き換えと同じで、別の段になる。
            (
                Self::SongLine {
                    track_id,
                    target,
                    edit,
                },
                Self::SongLine {
                    track_id: same_track,
                    target: same_target,
                    edit: newer,
                },
            ) if (track_id, target) == (same_track, same_target) => Some(Change::SongLine {
                track_id: *track_id,
                target: *target,
                edit: edit.followed_by(newer)?,
            }),
            _ => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::Envelope { before, after, .. } => [before, after]
                .into_iter()
                .flatten()
                .map(Envelope::heap_bytes)
                .sum(),
            Self::SongLine { edit, .. } => edit.heap_bytes(),
        }
    }
}

/// `track_id` の、`target` を動かす曲の線を `before` から `after` にする変更。
pub(crate) fn line_change(
    track_id: Host<TrackId>,
    target: LineTarget,
    before: Option<&Envelope>,
    after: Option<&Envelope>,
) -> Change {
    let before = before.map_or(&[][..], |own| own.points.as_slice());
    let after = after.map_or(&[][..], |own| own.points.as_slice());
    Change::SongLine {
        track_id,
        target,
        edit: PointsEdit::new(before, after),
    }
}

/// `host` の、`target` を動かす曲の線に、`edit` を当てる。
fn put_song_line(
    project: &mut Project,
    (host, target): (Host<TrackId>, LineTarget),
    edit: &PointsEdit,
    direction: Direction,
) -> Result<(), CommandError> {
    let known = project.line_value(host, target).is_some();
    let lines = match host {
        Host::Master => &mut project.master.lines,
        Host::Track(track_id) => &mut track_by_id(project, track_id)?.lines,
    };
    if !known {
        return Err(broken(EnvelopeError::NoSuchTarget { target }.to_string()));
    }
    let before = line_to(lines, target).map(|own| Arc::clone(&own.points));
    let before = before.unwrap_or_default();
    let after = edit.applied(&before, direction).ok_or_else(|| {
        broken(format!(
            "the envelope of {} for {target} along the song is not the one that was recorded",
            host.named()
        ))
    })?;
    let line = (!after.is_empty()).then(|| Envelope {
        target,
        points: Arc::new(after),
    });
    let own = lines.clone();
    put_line(lines, target, line);
    let checked = check_envelopes(MAX_SONG_BEATS, lines);
    if checked.is_err() {
        *lines = own;
    }
    checked
}

fn put_envelope(
    project: &mut Project,
    places: &mut Places,
    (clip_id, target): (ClipId, LineTarget),
    from: Option<&Envelope>,
    to: Option<&Envelope>,
) -> Result<(), CommandError> {
    let missing = || broken(format!("there is no clip {clip_id}"));
    let (track, at) = places.of(project, clip_id).ok_or_else(missing)?;
    let track = project.tracks.get_mut(track).ok_or_else(missing)?;
    // 新しく指すようになるのは、入れる線の先だけ。ほかのクリップは変わらないので、見直さない。
    if to.is_some_and(|own| track.line_value(own.target).is_none()) {
        return Err(broken(EnvelopeError::NoSuchTarget { target }.to_string()));
    }
    let clip = placed_clip(track, at).ok_or_else(missing)?;
    let of = |own: Option<&Envelope>| own.is_none_or(|own| own.target == target);
    if clip.envelope(target) != from || !of(from) || !of(to) {
        return Err(broken(format!(
            "the envelope of clip {clip_id} for {target} is not the one that was recorded"
        )));
    }
    let before = clip.envelopes.clone();
    clip.put_envelope(target, to.cloned());
    let checked = check_envelopes(clip.content.most_beats(), &clip.envelopes);
    if checked.is_err() {
        clip.envelopes = before;
    }
    checked
}
