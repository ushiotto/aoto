//! LFOの編集。

use crate::change::Change;
use crate::command::family::Lfos;
use crate::command::CommandError;
use crate::ids::{Host, HostRef, IdAllocator, LfoId, LfoRef, TrackId};
use crate::lfo::{Lfo, LfoError, LfoStart, MAX_LFOS_PER_TRACK};
use crate::project::find::position_of;
use crate::project::Project;

impl Project {
    pub(super) fn plan_lfos(
        &self,
        command: Lfos<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Lfos::LfoAdd { track, shape, rate } => {
                let (host, lfos) = self.swaying(*track)?;
                let found = lfos.len() + 1;
                if found > MAX_LFOS_PER_TRACK {
                    return Err(LfoError::TooMany { found }.into());
                }
                let id: LfoId = ids.allocate()?;
                let value = Lfo {
                    id,
                    shape: *shape,
                    rate: *rate,
                    start: LfoStart::Track,
                    phase: 0.0,
                    // 足すたびに違う、でたらめでない種。
                    seed: u32::try_from(id.get() & u64::from(u32::MAX)).unwrap_or(0),
                    targets: Vec::new(),
                };
                value.check()?;
                Ok(vec![Change::Lfo {
                    track_id: host,
                    lfo: found,
                    before: None,
                    after: Some(Box::new(value)),
                }])
            }
            Lfos::LfoRemove { track, lfo } => {
                let (host, index, value) = self.lfo_position(*track, *lfo)?;
                Ok(vec![Change::Lfo {
                    track_id: host,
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
            Lfos::LfoSetStart { track, lfo, start } => {
                if *track == Host::Master && *start == LfoStart::Note {
                    self.lfo_position(*track, *lfo)?;
                    return Err(LfoError::NoNotes.into());
                }
                self.retune(*track, *lfo, |own| {
                    own.start = *start;
                    Ok(())
                })
            }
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
                let target = self.line_target(*track, *target)?;
                own.aim(target, Some(depth + 0.0));
                Ok(())
            }),
            Lfos::LfoClearTarget { track, lfo, target } => self.retune(*track, *lfo, |own| {
                let target = self.line_target(*track, *target)?;
                own.depth(target).ok_or(LfoError::NoTarget { target })?;
                own.aim(target, None);
                Ok(())
            }),
        }
    }

    /// `track` の LFO `lfo` を `edit` で書き換える変更。
    fn retune(
        &self,
        track: HostRef,
        lfo: LfoRef,
        edit: impl FnOnce(&mut Lfo) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (host, index, before) = self.lfo_position(track, lfo)?;
        let mut after = before.clone();
        edit(&mut after)?;
        after.check()?;
        Ok(vec![Change::Lfo {
            track_id: host,
            lfo: index + 1,
            before: Some(Box::new(before.clone())),
            after: Some(Box::new(after)),
        }])
    }

    /// `track` と、その LFO。
    fn swaying(&self, track: HostRef) -> Result<(Host<TrackId>, &[Lfo]), CommandError> {
        Ok(match track {
            Host::Master => (Host::Master, &self.master.lfos),
            Host::Track(track) => {
                let own = self.track(track)?;
                (Host::Track(own.id), &own.lfos)
            }
        })
    }

    /// `track` の LFO `lfo` の持ち主と、並びの中の位置 (0 始まり)、その LFO。
    fn lfo_position(
        &self,
        track: HostRef,
        lfo: LfoRef,
    ) -> Result<(Host<TrackId>, usize, &Lfo), CommandError> {
        let (host, lfos) = self.swaying(track)?;
        position_of(lfos, lfo)
            .and_then(|index| Some((host, index, lfos.get(index)?)))
            .ok_or(CommandError::NoSuchLfo { track, lfo })
    }
}
