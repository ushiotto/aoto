//! LFOの編集。

use crate::command::family::Lfos;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{IdAllocator, LfoId};
use crate::lfo::{Lfo, LfoError, MAX_LFOS_PER_TRACK};
use crate::project::{lfo_position, Project};

impl Project {
    pub(super) fn plan_lfos(
        &self,
        command: Lfos<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Lfos::LfoAdd { track, shape, rate } => {
                let own = self.track(*track)?;
                let found = own.lfos.len() + 1;
                if found > MAX_LFOS_PER_TRACK {
                    return Err(LfoError::TooMany { found }.into());
                }
                let id: LfoId = ids.allocate()?;
                let value = Lfo {
                    id,
                    shape: *shape,
                    rate: *rate,
                    phase: 0.0,
                    // 足すたびに違う、でたらめでない種。
                    seed: u32::try_from(id.get() & u64::from(u32::MAX)).unwrap_or(0),
                    targets: Vec::new(),
                };
                value.check()?;
                Ok(vec![Change::Lfo {
                    track_id: own.id,
                    lfo: found,
                    before: None,
                    after: Some(Box::new(value)),
                }])
            }
            Lfos::LfoRemove { track, lfo } => {
                let own = self.track(*track)?;
                let (index, value) = lfo_position(own, *track, *lfo)?;
                Ok(vec![Change::Lfo {
                    track_id: own.id,
                    lfo: index + 1,
                    before: Some(Box::new(value.clone())),
                    after: None,
                }])
            }
            Lfos::LfoSetShape { track, lfo, shape } => self.retune(*track, *lfo, |own| {
                own.shape = *shape;
                Ok(())
            }),
            Lfos::LfoSetRate { track, lfo, rate } => self.retune(*track, *lfo, |own| {
                own.rate = *rate;
                Ok(())
            }),
            Lfos::LfoSetPhase { track, lfo, phase } => self.retune(*track, *lfo, |own| {
                // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
                own.phase = phase + 0.0;
                Ok(())
            }),
            Lfos::LfoSetSeed { track, lfo, seed } => self.retune(*track, *lfo, |own| {
                own.seed = *seed;
                Ok(())
            }),
            Lfos::LfoSetDepth {
                track,
                lfo,
                target,
                depth,
            } => self.retune(*track, *lfo, |own| {
                let target = self.envelope_target(*track, *target)?;
                own.aim(target, Some(depth + 0.0));
                Ok(())
            }),
            Lfos::LfoClearTarget { track, lfo, target } => self.retune(*track, *lfo, |own| {
                let target = self.envelope_target(*track, *target)?;
                own.depth(target).ok_or(LfoError::NoTarget { target })?;
                own.aim(target, None);
                Ok(())
            }),
        }
    }
}
