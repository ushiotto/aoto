//! クリップと曲の線 (オートメーション)の編集。

use crate::command::family::Envelopes;
use crate::command::CommandError;
use crate::envelope::{with_point, without_point, EnvelopeError, EnvelopePoint};
use crate::history::Change;
use crate::project::Project;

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
}
