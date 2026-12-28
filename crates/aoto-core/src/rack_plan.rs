//! 番号で書いたラック: ID のないところ (プリセットのファイル) での、ラックの表。
//!
//! 中のデバイスは、チェーンの中の位置 (1 始まり) で指す。決まりは [`check_racks`] のもので、ここには写しを書かない:
//! [`check_plan`] は、位置をそのまま ID にした表を作って、尋ねるだけ。

use crate::devices::{Device, DeviceSettings};
use crate::ids::{DeviceId, RackChainId, RackId, Raw};
use crate::racks::{check_racks, Rack, RackChain, RackError};

/// ラック 1 つ。マクロは持てないので、マクロのあるラックを書き出すところは、先に断る ([`RackError::MacrosInChainPreset`])。
#[derive(Debug, Clone, PartialEq)]
pub struct RackPlan {
    pub chains: Vec<RackLane>,
}

/// ラックの、並列のチェーン 1 本。
#[derive(Debug, Clone, PartialEq)]
pub struct RackLane {
    pub name: String,
    pub gain_db: f32,
    pub muted: bool,
    /// 入っているデバイスの、チェーンの中の位置 (1 始まり)。
    pub devices: Vec<usize>,
}

impl RackPlan {
    /// チェーン `devices` のラック `racks` を、番号で書いたもの。
    #[must_use]
    pub fn of(devices: &[Device], racks: &[Rack]) -> Vec<Self> {
        let place = |id: &DeviceId| devices.iter().position(|own| own.id == *id);
        let lane = |own: &RackChain| RackLane {
            name: own.name.clone(),
            gain_db: own.gain_db,
            muted: own.muted,
            devices: own
                .devices
                .iter()
                .filter_map(place)
                .map(|at| at + 1)
                .collect(),
        };
        let racks = racks.iter();
        racks
            .map(|own| Self {
                chains: own.chains.iter().map(lane).collect(),
            })
            .collect()
    }
}

/// 番号で書いた `plans` が、`devices` の並びで [`check_racks`] を通るか。
///
/// # Errors
///
/// 通らないとき。理由の中の ID は、数えた番号 (1 始まり) そのもの: デバイスはチェーンの中の位置、ラックは前から、ラックのチェーンは、
/// ラックをまたいで前から。
pub fn check_plan(devices: &[DeviceSettings], plans: &[RackPlan]) -> Result<(), RackError> {
    fn numbered<Id: Raw>(place: usize) -> Id {
        Id::from_raw(u64::try_from(place).unwrap_or(u64::MAX))
    }
    let own = (1..).zip(devices).map(|(place, settings)| Device {
        id: numbered(place),
        bypassed: false,
        settings: *settings,
    });
    let own: Vec<Device> = own.collect();
    let mut chains = 1..;
    let racks = (1..).zip(plans).map(|(rack, plan)| Rack {
        macros: Vec::new(),
        id: numbered::<RackId>(rack),
        chains: (plan.chains.iter().zip(chains.by_ref()))
            .map(|(lane, chain)| RackChain {
                id: numbered::<RackChainId>(chain),
                name: lane.name.clone(),
                gain_db: lane.gain_db,
                muted: lane.muted,
                devices: lane.devices.iter().map(|place| numbered(*place)).collect(),
            })
            .collect(),
    });
    check_racks(&own, &racks.collect::<Vec<_>>())
}
