//! 値の割り当ての先が、プロジェクトのどこを指し、いまどんな値か。

use super::{MapTarget, Mapping};
use crate::ids::{Host, MacroRef, TrackId};
use crate::mixer::MixParam;
use crate::parameters::ParamValue;
use crate::project::Project;
use crate::target::LineTarget;

impl Mapping {
    /// 先の、いまの値。操作の割り当てか、先がなければ `None`。
    #[must_use]
    pub fn current(&self, project: &Project) -> Option<ParamValue> {
        let track = |id: TrackId| project.tracks.iter().find(|track| track.id == id);
        match self.target {
            MapTarget::DeviceParam {
                track: on,
                device,
                param,
            } => {
                let chain = match on {
                    Host::Master => &project.master.devices,
                    Host::Track(on) => &track(on)?.devices,
                };
                let found = chain.iter().find(|own| own.id == device)?;
                found.settings.get(param)
            }
            MapTarget::TrackMix { track: on, param } => {
                Some(ParamValue::Number(track(on)?.strip.get(param)))
            }
            MapTarget::SendLevel { track: on, to } => {
                Some(ParamValue::Number(track(on)?.send_to(to)?.level_db))
            }
            MapTarget::MasterVolume => Some(ParamValue::Number(project.master.volume_db)),
            MapTarget::Macro {
                track: on,
                r#macro: id,
            } => {
                let found = project.find_macro(on.into(), MacroRef::Id { id }).ok()?;
                Some(ParamValue::Number(found.value))
            }
            _ => None,
        }
    }

    /// 先を、線の先として。操作の割り当てなら `None`。
    #[must_use]
    pub fn line_target(&self) -> Option<(Host<TrackId>, LineTarget)> {
        Some(match self.target {
            MapTarget::DeviceParam {
                track,
                device,
                param,
            } => (track, LineTarget::DeviceParam { device, param }),
            MapTarget::TrackMix { track, param } => {
                (Host::Track(track), LineTarget::TrackMix { param })
            }
            MapTarget::SendLevel { track, to } => {
                (Host::Track(track), LineTarget::SendLevel { to })
            }
            MapTarget::MasterVolume => {
                let param = MixParam::VolumeDb;
                (Host::Master, LineTarget::TrackMix { param })
            }
            MapTarget::Macro { track, r#macro } => (track, LineTarget::Macro { r#macro }),
            _ => return None,
        })
    }
}
