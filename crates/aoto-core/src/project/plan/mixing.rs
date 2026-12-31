//! ミキサーのつまみと、トラックのサンプルの編集。

use crate::assets::AssetSlot;
use crate::change::Change;
use crate::choices::Instrument;
use crate::command::family::{Mixing, TrackSamples};
use crate::command::CommandError;
use crate::ids::{Host, TrackRef};
use crate::mixer::{MixParam, Switch};
use crate::parameters::{ParamId, ParamValue};
use crate::project::Project;
use crate::routing::TrackRole;

impl Project {
    pub(super) fn plan_mixing(&self, command: Mixing<'_>) -> Result<Vec<Change>, CommandError> {
        match command {
            Mixing::TrackSetMix {
                track,
                param,
                value,
            } => {
                let target = self.track(*track)?;
                Ok(vec![Change::StripValue {
                    track_id: target.id,
                    param: *param,
                    before: target.strip.get(*param),
                    after: param.accept(*value)?,
                }])
            }
            Mixing::TrackSetMute { track, muted } => self.switch(*track, Switch::Muted, *muted),
            Mixing::TrackSetSolo { track, soloed } => self.switch(*track, Switch::Soloed, *soloed),
            Mixing::TrackSetOff { track, off } => self.switch(*track, Switch::Off, *off),
            Mixing::TrackSetArm { track, armed } => {
                self.clip_track(*track)?;
                self.switch(*track, Switch::Armed, *armed)
            }
            Mixing::TrackSetMonitor { track, monitor } => {
                let target = self.clip_track(*track)?;
                if target.role != TrackRole::Audio {
                    return Err(CommandError::NothingToMonitor { track: *track });
                }
                Ok(vec![Change::StripMonitor {
                    track_id: target.id,
                    before: target.strip.monitor,
                    after: *monitor,
                }])
            }
            Mixing::MasterSetVolume { volume_db } => Ok(vec![Change::MasterVolume {
                before: self.master.volume_db,
                after: MixParam::VolumeDb.accept(*volume_db)?,
            }]),
        }
    }

    pub(super) fn plan_track_samples(
        &self,
        command: TrackSamples<'_>,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            TrackSamples::TrackSetSample { track, asset } => {
                let sample = Some(self.asset_position(*asset)?.1.id);
                let (track_id, device) = self.instrument_of(*track)?;
                let track_id = Host::Track(track_id);
                let chosen = |instrument| ParamValue::Instrument(instrument);
                Ok(vec![
                    Change::Param {
                        track_id,
                        device_id: device.id,
                        param: ParamId::Instrument,
                        before: chosen(self.track(*track)?.instrument()),
                        after: chosen(Instrument::Sampler),
                    },
                    Change::Sample {
                        track_id,
                        device_id: device.id,
                        before: device.settings.asset(AssetSlot::Sample),
                        after: sample,
                    },
                ])
            }
            TrackSamples::TrackClearSample { track } => {
                let (track_id, device) = self.instrument_of(*track)?;
                Ok(vec![Change::Sample {
                    track_id: Host::Track(track_id),
                    device_id: device.id,
                    before: device.settings.asset(AssetSlot::Sample),
                    after: None,
                }])
            }
        }
    }

    /// ストリップの切り替え 1 つを `after` にする変更。
    fn switch(
        &self,
        track: TrackRef,
        switch: Switch,
        after: bool,
    ) -> Result<Vec<Change>, CommandError> {
        let target = self.track(track)?;
        Ok(vec![Change::StripSwitch {
            track_id: target.id,
            switch,
            before: target.strip.switch(switch),
            after,
        }])
    }
}
