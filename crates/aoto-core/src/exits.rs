//! パッドが名指しするチェーンの決まりと、編集のあとで変わったこと。
//!
//! 名指しされたチェーン (2 本め以降) は、名指ししたパッドだけを聞く。だれも名指ししなければ、名指しのないパッドをすべて聞く。だから、はじめの
//! 1 枚が名指ししたときと、最後の 1 枚がやめたときに、触っていないパッドの音が、そのチェーンから消えたり、入ったりする。それを答えで言う。

use serde::{Deserialize, Serialize};

use crate::choices::Instrument;
use crate::ids::{PadId, RackChainId, RackId, TrackId};
use crate::pads::PadCount;
use crate::project::{Project, Track};
use crate::racks::rack_behind_the_source;

impl Track {
    /// パッドが名指ししていて、いま効いているチェーン (音源のすぐうしろのラックのもの)。音のないパッドも、ミュートしたパッドも数える。
    /// ほかの音源のうしろに隠れているパッドは、何も名指ししない。
    pub fn named_chains(&self) -> impl Iterator<Item = RackChainId> + '_ {
        let rack = rack_behind_the_source(&self.devices, &self.racks);
        let rack = rack.filter(|_| self.instrument() == Instrument::Drums);
        let has =
            move |chain| rack.is_some_and(|rack| rack.chains.iter().any(|own| own.id == chain));
        let named = self.pads.iter().filter_map(|pad| pad.chain);
        named.filter(move |chain| has(*chain))
    }

    /// `chain` が、名指ししたパッドだけを聞くなら、その枚数。名指しのないパッドも聞くなら 0。
    fn own_pads(&self, chain: RackChainId) -> usize {
        let mut firsts = self.racks.iter().filter_map(|rack| rack.chains.first());
        if firsts.any(|own| own.id == chain) {
            return 0;
        }
        self.named_chains().filter(|own| *own == chain).count()
    }
}

/// 聞くパッドの変わったチェーン。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ChainHearing {
    pub track: TrackId,
    pub rack: RackId,
    pub chain: RackChainId,
    /// このチェーンだけに出るパッドの枚数。0 なら、名指しのないパッドをすべて聞くようになった。0 でなければ、それだけを聞くようになった。
    pub pads: usize,
}

/// 編集の前の、ドラムのトラック 1 本。
struct Kit {
    track: TrackId,
    named: Vec<(PadId, RackChainId)>,
    /// 名指ししたパッドだけを聞いていたチェーン。
    closed: Vec<RackChainId>,
    /// あったチェーン。
    chains: Vec<RackChainId>,
}

/// 編集のまとまりの、前の姿。まとまりの途中 (キットの入れ替えは、消してから足す) は見ない。
pub(crate) struct Exits(Vec<Kit>);

impl Exits {
    pub(crate) fn of(project: &Project) -> Self {
        let kits = project.tracks.iter();
        let kits = kits.filter(|own| own.instrument() == Instrument::Drums);
        let kits = kits.map(|own| {
            let chains = own.racks.iter().flat_map(|rack| &rack.chains);
            let chains: Vec<_> = chains.map(|chain| chain.id).collect();
            let closed = chains.iter().filter(|chain| own.own_pads(**chain) > 0);
            let named = own.pads.iter();
            Kit {
                track: own.id,
                named: named.filter_map(|pad| Some((pad.id, pad.chain?))).collect(),
                closed: closed.copied().collect(),
                chains,
            }
        });
        Self(kits.collect())
    }

    /// 編集のあとの `project` で、チェーンごとなくなって名指しなしに戻ったパッドの数と、聞くパッドの変わったチェーン。
    pub(crate) fn changed(&self, project: &Project) -> (Vec<PadCount>, Vec<ChainHearing>) {
        let (mut lost, mut heard) = (Vec::new(), Vec::new());
        for kit in &self.0 {
            let own = project.tracks.iter().find(|own| own.id == kit.track);
            let Some(own) = own.filter(|own| own.instrument() == Instrument::Drums) else {
                continue;
            };
            let there = |chain| {
                let mut chains = own.racks.iter().flat_map(|rack| &rack.chains);
                chains.any(|own| own.id == chain)
            };
            let released = kit.named.iter().filter(|(pad, chain)| {
                let mut pads = own.pads.iter();
                !there(*chain) && pads.any(|own| own.id == *pad && own.chain.is_none())
            });
            let pads = released.count();
            if pads > 0 {
                lost.push(PadCount {
                    track: own.id,
                    pads,
                });
            }
            for rack in &own.racks {
                let known = rack.chains.iter();
                let known = known.filter(|chain| kit.chains.contains(&chain.id));
                heard.extend(known.filter_map(|chain| {
                    let pads = own.own_pads(chain.id);
                    let was = kit.closed.contains(&chain.id);
                    (was != (pads > 0)).then_some(ChainHearing {
                        track: own.id,
                        rack: rack.id,
                        chain: chain.id,
                        pads,
                    })
                }));
            }
        }
        (lost, heard)
    }
}
