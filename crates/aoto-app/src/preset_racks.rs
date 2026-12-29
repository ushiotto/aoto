//! プリセットのラックを、いつもの編集で組み立てる ([`crate::presets`] の「当てるのは、いつもの編集」)。
//!
//! デバイスを前から挿していき、ラックの最初の 1 つが入ったところで、それだけをくくってチェーンをそろえる。残りは、行き先の
//! チェーンを名指しして挿す。プリセットより前にあるデバイスとラックの数 ([`Base`]) は、組み立てるあいだ変わらないので、ラックもチェーンも
//! 番号で指せる。

use aoto_core::{ChainPlace, Command, HostRef, RackChainRef, RackLane, RackPlan, RackRef};

/// プリセットの前に、もうあるものの数。プリセットの中の番号に足すと、チェーンの中の番号になる。
#[derive(Clone, Copy, Default)]
pub(crate) struct Base {
    pub(crate) devices: usize,
    pub(crate) racks: usize,
}

/// 並びの中の 1 つが入るところ。
#[derive(Clone, Copy)]
pub(crate) struct Seat<'a> {
    rack: RackRef,
    chain: RackChainRef,
    plan: &'a RackPlan,
    /// ラックの、最初のデバイスか。まだラックがない。
    first: bool,
}

/// プリセットの中の `position` のデバイスの入るところ。ラックの外なら `None`。
pub(crate) fn seat(racks: &[RackPlan], base: Base, position: usize) -> Option<Seat<'_>> {
    (base.racks + 1..).zip(racks).find_map(|(rack, plan)| {
        let mut chains = (1_usize..).zip(&plan.chains);
        let (chain, _) = chains.find(|(_, own)| own.devices.contains(&position))?;
        let mut devices = plan.chains.iter().flat_map(|own| &own.devices);
        Some(Seat {
            rack: RackRef::Position(rack),
            chain: RackChainRef::Position(chain),
            plan,
            first: devices.next() == Some(&position),
        })
    })
}

impl Seat<'_> {
    /// `device-insert` に書く行き先。最初の 1 つは、外に挿してからくくる。
    pub(crate) const fn into(self) -> Option<ChainPlace> {
        let Self {
            rack, chain, first, ..
        } = self;
        if first {
            None
        } else {
            Some(ChainPlace::Within { rack, chain })
        }
    }

    /// 最初の 1 つが `position` に入ったあと、ラックを作って、チェーンをそろえる。ほかのものなら、何もしない。
    pub(crate) fn raise(self, edits: &mut Vec<Command>, track: HostRef, position: usize) {
        let Self {
            rack,
            chain,
            plan,
            first,
        } = self;
        if !first {
            return;
        }
        edits.push(Command::RackGroup {
            track,
            first: position.into(),
            last: position.into(),
        });
        edits.extend(plan.chains.iter().skip(1).map(|_| Command::RackChainAdd {
            track,
            rack,
            name: None,
        }));
        if chain != RackChainRef::Position(1) {
            edits.push(Command::DeviceMove {
                track,
                device: position.into(),
                position,
                chain: Some(ChainPlace::Within { rack, chain }),
            });
        }
        for (place, lane) in (1..).zip(&plan.chains) {
            edits.extend(mix(track, rack, RackChainRef::Position(place), lane));
        }
    }
}

/// できたばかりのチェーンを `lane` にする。
fn mix(track: HostRef, rack: RackRef, chain: RackChainRef, lane: &RackLane) -> [Command; 3] {
    [
        Command::RackChainRename {
            track,
            rack,
            chain,
            name: lane.name.clone(),
        },
        Command::RackChainSetGain {
            track,
            rack,
            chain,
            gain_db: lane.gain_db,
        },
        Command::RackChainSetMute {
            track,
            rack,
            chain,
            muted: lane.muted,
        },
    ]
}
