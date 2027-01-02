//! クリップと曲の線 (オートメーション)の編集。

use crate::change::{line_change, Change};
use crate::command::family::Envelopes;
use crate::command::CommandError;
use crate::envelope::{
    line_to, with_point, without_point, Envelope, EnvelopeError, EnvelopePoint,
    MAX_ENVELOPES_PER_CLIP,
};
use crate::ids::{HostRef, LineHome, LineHomeRef};
use crate::project::Project;
use crate::target::{LineTarget, LineTargetRef};
use crate::transport::MAX_SONG_BEATS;

impl Project {
    pub(super) fn plan_envelopes(
        &self,
        command: Envelopes<'_>,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Envelopes::EnvelopeSet {
                track,
                scene,
                target,
                points,
            } => self.reshape((*track, *scene), *target, |_, _| Ok(Some(points.clone()))),
            Envelopes::EnvelopeClear {
                track,
                scene,
                target,
            } => self.reshape((*track, *scene), *target, |target, before| {
                before.ok_or(EnvelopeError::NoEnvelope { target })?;
                Ok(None)
            }),
            Envelopes::EnvelopeSetPoint {
                track,
                scene,
                target,
                point,
            } => self.reshape((*track, *scene), *target, |_, before| {
                Ok(Some(with_point(before.unwrap_or_default(), *point)))
            }),
            Envelopes::EnvelopeMovePoint {
                track,
                scene,
                target,
                point,
                beat,
                value,
            } => self.reshape((*track, *scene), *target, |named, before| {
                let (rest, own) = without_point(named, before, *point)?;
                if let Some(taken) = rest.iter().find(|own| own.beat == *beat) {
                    let found = taken.beat;
                    return Err(EnvelopeError::OutOfOrder {
                        found,
                        after: found,
                    }
                    .into());
                }
                let moved = EnvelopePoint {
                    beat: *beat,
                    value: *value,
                    ..own
                };
                Ok(Some(with_point(&rest, moved)))
            }),
            Envelopes::EnvelopeRemovePoint {
                track,
                scene,
                target,
                point,
            } => self.reshape((*track, *scene), *target, |named, before| {
                Ok(Some(without_point(named, before, *point)?.0))
            }),
        }
    }

    /// エンベロープ 1 つを、`edit` で書き換える変更。`edit` は、先といまの点の並びを受け取り (なければ `None`)、あとの点の並びを返す
    /// (`None` なら、エンベロープを消す)。
    fn reshape(
        &self,
        (track, home): (HostRef, LineHomeRef),
        target: LineTargetRef,
        edit: impl FnOnce(
            LineTarget,
            Option<&[EnvelopePoint]>,
        ) -> Result<Option<Vec<EnvelopePoint>>, CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let own = self.chain(track)?.id;
        let (last, clip) = match home {
            LineHome::Song => (MAX_SONG_BEATS, None),
            LineHome::Clip(clip) => {
                let track = track.track().ok_or(EnvelopeError::OnMaster)?;
                let clip = self.clip_position(track, clip)?.2;
                (clip.content.most_beats(), Some(clip))
            }
        };
        let lines = clip.map(|clip| clip.envelopes.as_slice());
        let lines = lines.or_else(|| self.lines_of(own)).unwrap_or_default();
        let target = self.line_place(track, target)?;
        let before = line_to(lines, target);
        let points = edit(target, before.map(|own| own.points.as_slice()))?;
        if before.is_none() && points.is_some() && lines.len() >= MAX_ENVELOPES_PER_CLIP {
            let found = lines.len() + 1;
            return Err(EnvelopeError::TooManyEnvelopes { found }.into());
        }
        let after = points.map(|points| Envelope::of(last, target, &points));
        let after = after.transpose()?;
        Ok(match clip {
            Some(clip) => vec![Change::Envelope {
                clip_id: clip.id,
                target,
                before: before.cloned(),
                after,
            }],
            None => vec![line_change(own, target, before, after.as_ref())],
        })
    }
}
