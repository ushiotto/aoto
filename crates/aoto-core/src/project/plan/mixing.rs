//! ミキサーのつまみと、トラックのサンプルの編集。

use crate::assets::AssetSlot;
use crate::change::Change;
use crate::choices::{Instrument, WaveTable};
use crate::command::family::{Mixing, TrackSamples};
use crate::command::CommandError;
use crate::ids::{AssetId, Host, TrackRef};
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
                let asset = self.asset_position(*asset)?.1.id;
                self.place_asset(*track, AssetSlot::Sample, Some(asset))
            }
            TrackSamples::TrackClearSample { track } => {
                self.place_asset(*track, AssetSlot::Sample, None)
            }
            TrackSamples::TrackSetTable { track, asset } => {
                let asset = self.asset_position(*asset)?.1;
                AssetSlot::Table.takes(&asset.source)?;
                self.place_asset(*track, AssetSlot::Table, Some(asset.id))
            }
            TrackSamples::TrackClearTable { track } => {
                self.place_asset(*track, AssetSlot::Table, None)
            }
        }
    }

    /// トラックの音源の `slot` を `asset` にする。選ぶときは、それが鳴る音源 (と表) にする。
    fn place_asset(
        &self,
        track: TrackRef,
        slot: AssetSlot,
        asset: Option<AssetId>,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_id, device) = self.instrument_of(track)?;
        let host = Host::Track(track_id);
        let heard: &[(ParamId, ParamValue)] = match slot {
            AssetSlot::Sample => &[(
                ParamId::Instrument,
                ParamValue::Instrument(Instrument::Sampler),
            )],
            AssetSlot::Table => &[
                (
                    ParamId::Instrument,
                    ParamValue::Instrument(Instrument::Wavetable),
                ),
                (ParamId::WtTable, ParamValue::WaveTable(WaveTable::Own)),
            ],
        };
        let heard = heard.iter().filter(|_| asset.is_some());
        let mut changes: Vec<Change> = heard
            .filter_map(|(param, after)| {
                Some(Change::Param {
                    track_id: host,
                    device_id: device.id,
                    param: *param,
                    before: device.settings.get(*param)?,
                    after: *after,
                })
            })
            .collect();
        changes.push(slot.change((host, device.id), device.settings.asset(slot), asset));
        Ok(changes)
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
