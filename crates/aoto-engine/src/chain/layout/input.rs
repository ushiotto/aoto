//! プロジェクトのラックの表から、エンジンの表 ([`LayoutPlan`]) を作る。
//!
//! 表は、どの ID のデバイスが、どのラックの何本めの道にあるかだけを言う。位置は、ここで 1 度だけ数える: 音の加工だけを数え、
//! ノートの加工と音源は数えない (エンジンのチェーンには、音の加工しかない)。
//!
//! 正しい表かどうかを決めるのは、プロジェクトの側。ここに来てはいけない表は、そのラックだけを外して 1 列で鳴らす:
//! 音声スレッドの手前で落ちるより、よい。

use aoto_core::{
    rack_behind_the_source, ChainPart, Device, DeviceId, Pad, Project, Rack, RackChainId, Track,
};

use super::super::MAX_EFFECTS;
use super::{LanePlan, LayoutPlan, RackPlan};

/// プロジェクトの、ラックの道 1 本 (`aoto_core::RackChain`)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LaneInput {
    /// 入っているデバイス (チェーンの順)。
    pub(crate) devices: Vec<DeviceId>,
    pub(crate) gain_db: f32,
    pub(crate) muted: bool,
    pub(crate) chain: Option<RackChainId>,
}

/// プロジェクトの、ラック 1 つ (`aoto_core::Rack`)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RackInput {
    pub(crate) lanes: Vec<LaneInput>,
}

impl From<&Rack> for RackInput {
    /// バイパスしたラックは、1 本めだけが、入った音をそのまま出す (中のデバイスは、どれも素通し: [`is_passed`])。遅れは、デバイスの種類だけで
    /// 決まるので、変わらない。
    ///
    /// 道の ID は書かない: パッドが名指ししたチェーンへ向かう音は、鳴っている途中のものも、いつもの入口に入って、そのまま出る。発音は名指しを
    /// 覚えたままなので、戻せば、自分のチェーンに戻る。
    fn from(rack: &Rack) -> Self {
        let lanes = (0..).zip(&rack.chains).map(|(at, own)| LaneInput {
            devices: own.devices.clone(),
            gain_db: if rack.bypassed { 0.0 } else { own.gain_db },
            muted: if rack.bypassed { at > 0 } else { own.muted },
            chain: (!rack.bypassed).then_some(own.id),
        });
        Self {
            lanes: lanes.collect(),
        }
    }
}

/// `device` が、自分のバイパスか、いるラックのバイパスで、素通しになっているか。
pub(crate) fn is_passed(racks: &[Rack], device: &Device) -> bool {
    let mut off = racks.iter().filter(|own| own.bypassed);
    device.bypassed || off.any(|own| own.devices().any(|id| id == device.id))
}

/// チェーン `devices` のうち、エンジンの置き場に入るもの: 音の加工。
pub(crate) fn effects_of(devices: &[Device]) -> impl Iterator<Item = &Device> {
    let effects = devices
        .iter()
        .filter(|device| device.kind().part() == ChainPart::Audio);
    effects.take(MAX_EFFECTS)
}

impl LanePlan {
    fn of(lane: &LaneInput) -> Self {
        let gain = if lane.muted {
            0.0
        } else {
            // 0 dB なら、ちょうど 1。
            10f32.powf(lane.gain_db / 20.0)
        };
        Self {
            devices: lane.devices.len(),
            gain,
            chain: lane.chain,
            shared: true,
        }
    }
}

impl RackPlan {
    /// `rack` の、`effects` の中の場所。デバイスが、道の順のまま隙間なく並んでいて、どれにも鍵がないときだけ。
    ///
    /// 道の中で鍵を待つと、その道の入口で待つ長さまで変わり、着く時刻が決まらない。
    fn of(rack: &RackInput, effects: &[&Device]) -> Option<Self> {
        let mut wanted = rack.lanes.iter().flat_map(|lane| &lane.devices);
        let first = wanted.clone().next()?;
        let at = effects.iter().position(|device| device.id == *first)?;
        let mut own = effects.iter().skip(at);
        let fits = wanted.all(|id| {
            let own = own.next();
            own.is_some_and(|own| own.id == *id && own.settings.key().is_none())
        });
        fits.then(|| Self {
            at,
            lanes: rack.lanes.iter().map(LanePlan::of).collect(),
        })
    }
}

impl LayoutPlan {
    /// チェーン `devices` に、ラック `racks` があるときの表。確保する (制御側で呼ぶ)。
    pub(crate) fn of(devices: &[Device], racks: &[RackInput]) -> Self {
        let (plan, refused) = Self::fitting(devices, racks);
        debug_assert!(
            refused == 0,
            "{refused} 個のラックが、チェーンと合いません。プロジェクトの検査が通してはいけない表です: {racks:?}"
        );
        plan
    }

    /// パッドが `named` を名指ししている。2 本め以降なら、その道は、名指ししたパッドだけを聞く。音源のすぐうしろのラックでなければ、
    /// だれも名指しできない。
    fn name(&mut self, named: impl Iterator<Item = RackChainId>) {
        let named: Vec<_> = named.collect();
        for rack in &mut self.racks {
            let behind = rack.at == 0;
            for (at, lane) in rack.lanes.iter_mut().enumerate() {
                lane.chain = lane.chain.filter(|_| behind);
                let taken = lane.chain.is_some_and(|own| named.contains(&own));
                lane.shared = at == 0 || !taken;
            }
        }
    }

    /// 置けるラックだけの表と、置けなかったラックの数。
    fn fitting(devices: &[Device], racks: &[RackInput]) -> (Self, usize) {
        if racks.is_empty() {
            return (Self::SERIAL, 0);
        }
        let effects: Vec<&Device> = effects_of(devices).collect();
        let placed = racks.iter().filter_map(|rack| RackPlan::of(rack, &effects));
        let mut placed: Vec<RackPlan> = placed.collect();
        placed.sort_by_key(|rack| rack.at);
        // 1 つのデバイスは、1 つのラックにだけ入る。
        let mut end = 0;
        placed.retain(|rack| {
            let free = rack.at >= end;
            if free {
                end = rack.end();
            }
            free
        });
        let refused = racks.len() - placed.len();
        (Self::new(placed), refused)
    }
}

/// `pad` の、いま効いている名指し ([`Track::named_chains`])。
pub(crate) fn exit_of(track: &Track, pad: &Pad) -> Option<RackChainId> {
    let rack = rack_behind_the_source(&track.devices, &track.racks)?;
    let mut chains = rack.chains.iter();
    pad.chain.filter(|chain| chains.any(|own| own.id == *chain))
}

/// プロジェクトのチェーンすべての、並列のところ。遅れを決める [`crate::route::compile`] と、計画 ([`crate::plan`]) が、同じものを読む。
#[derive(Debug, Clone)]
pub(crate) struct Layouts {
    /// トラックの、プロジェクトの順。
    pub(crate) tracks: Vec<LayoutPlan>,
    pub(crate) master: LayoutPlan,
}

impl Layouts {
    /// `project` のもの。プロジェクトのラックの表 (`Track::racks`・`Master::racks`) を読むのは、ここだけ。確保する (制御側で呼ぶ)。
    pub(crate) fn of(project: &Project) -> Self {
        let layout = |devices: &[Device], racks: &[Rack]| {
            let racks: Vec<RackInput> = racks.iter().map(RackInput::from).collect();
            LayoutPlan::of(devices, &racks)
        };
        let shared = |track: &Track, mut layout: LayoutPlan| {
            layout.name(track.named_chains());
            layout
        };
        let tracks = project.tracks.iter();
        Self {
            tracks: tracks
                .map(|track| shared(track, layout(&track.devices, &track.racks)))
                .collect(),
            master: layout(&project.master.devices, &project.master.racks),
        }
    }

    /// プロジェクトの `track` 番めのトラックのもの。
    pub(crate) fn track(&self, track: usize) -> &LayoutPlan {
        const SERIAL: &LayoutPlan = &LayoutPlan::SERIAL;
        self.tracks.get(track).unwrap_or(SERIAL)
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::strategies::{rack_turn, RackSeed};
    use aoto_core::{Command, DeviceKind, DeviceSettings, Session};
    use proptest::prelude::*;
    use serde_json::{json, Value};

    use super::*;

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 見張り: プロジェクトの検査が認めたラックを、エンジンは 1 つも外さない。どちらかの決まりだけが変わると、落ちる。
        #[test]
        fn every_rack_that_a_project_can_hold_has_a_place(
            turns in prop::collection::vec(rack_turn(), 1..40),
        ) {
            let mut session = Session::demo();
            let seed = RackSeed::of(0, 0, &[1, 0, 2]).turned(&[3, 1]);
            seed.place(&mut session).expect("a rack");
            for turn in &turns {
                let _ = turn.take(&mut session);
                let project = session.project();
                prop_assert!(project.validate().is_ok());
                for ((_, devices), (_, racks)) in project.chains().zip(project.racks()) {
                    let racks: Vec<RackInput> = racks.iter().map(RackInput::from).collect();
                    let (plan, refused) = LayoutPlan::fitting(devices, &racks);
                    prop_assert_eq!(refused, 0, "{:?}", racks);
                    prop_assert_eq!(plan.racks.len(), racks.len());
                }
            }
        }
    }

    /// アルペジエーター、音源、エフェクト 4 つ (はじめの並び)、いちばん後ろに鍵つきのコンプレッサー。
    fn chain() -> Vec<Device> {
        let mut session = Session::default();
        let insert = |position, kind| Command::DeviceInsert {
            track: 1.into(),
            position,
            kind,
            chain: None,
        };
        let name = || "x".to_owned();
        for command in [
            Command::TrackAdd { name: name() },
            Command::TrackAdd { name: name() },
            insert(1, DeviceKind::Arpeggiator),
            insert(7, DeviceKind::Compressor),
            Command::DeviceSetKey {
                track: 1.into(),
                device: 7.into(),
                source: Some(2.into()),
            },
        ] {
            session.dispatch(&command).expect("edit");
        }
        session.project().tracks[0].devices.clone()
    }

    /// `lanes` は、チェーンの番号 (0 始まり) の並び。
    fn rack(devices: &[Device], lanes: &[&[usize]]) -> RackInput {
        let lane = |own: &&[usize]| LaneInput {
            devices: own.iter().map(|at| devices[*at].id).collect(),
            gain_db: 0.0,
            muted: false,
            chain: None,
        };
        RackInput {
            lanes: lanes.iter().map(lane).collect(),
        }
    }

    #[test]
    fn places_count_effects_only_and_a_muted_lane_has_no_gain() {
        let devices = chain();
        let mut later = rack(&devices, &[&[], &[4], &[5]]);
        later.lanes[1].gain_db = -20.0;
        later.lanes[2].muted = true;
        let first = rack(&devices, &[&[2, 3]]);
        // 表の順は、チェーンの順でなくてよい。
        let plan = LayoutPlan::of(&devices, &[later, first]);
        let lane = LanePlan::plain;
        let wanted = [
            RackPlan {
                at: 0,
                lanes: vec![lane(2, 1.0)],
            },
            RackPlan {
                at: 2,
                lanes: vec![lane(0, 1.0), lane(1, 0.1), lane(1, 0.0)],
            },
        ];
        assert_eq!(plan, LayoutPlan::new(wanted.to_vec()));
    }

    /// 見張りのもう半分: 小さい表を、合わないものも含めてすべて作る。プロジェクトの検査が認めるなら、エンジンも外さない。
    /// コマンドの列だけでは、検査がゆるんでも、合わない表は現れない。
    #[test]
    fn whatever_the_project_check_accepts_has_a_place() {
        let devices = chain();
        let stranger = Session::demo().project().tracks[1].devices[0].id;
        let mut ids: Vec<DeviceId> = devices.iter().map(|own| own.id).collect();
        assert!(!ids.contains(&stranger));
        ids.push(stranger);
        let mut members = vec![Vec::new()];
        let mut longest = members.clone();
        for _ in 0..3 {
            let longer = longest.iter().flat_map(|own: &Vec<DeviceId>| {
                let more = |id: &DeviceId| own.iter().copied().chain([*id]).collect();
                ids.iter().map(more)
            });
            longest = longer.collect::<Vec<Vec<DeviceId>>>();
            members.extend(longest.iter().cloned());
        }
        // ID は、この検査の中では見ない。
        let table = |lanes: &[&[DeviceId]]| -> Rack {
            let lane = |own: &&[DeviceId]| json!({ "id": 1, "name": "", "gain_db": 0.0, "muted": false, "devices": own });
            let chains: Vec<Value> = lanes.iter().map(lane).collect();
            serde_json::from_value(json!({ "id": 1, "chains": chains })).expect("a rack")
        };
        let first = table(&[&ids[3..4]]);
        let mut accepted = 0;
        for own in &members {
            for split in 0..=own.len() {
                let rack = table(&[&own[..split], &own[split..]]);
                for racks in [vec![rack.clone()], vec![first.clone(), rack.clone()]] {
                    if aoto_core::check_racks(&devices, &racks).is_err() {
                        continue;
                    }
                    accepted += 1;
                    let racks: Vec<RackInput> = racks.iter().map(RackInput::from).collect();
                    let (_, refused) = LayoutPlan::fitting(&devices, &racks);
                    assert_eq!(refused, 0, "{racks:?}");
                }
            }
        }
        assert!(accepted > 20, "{accepted}");
    }

    /// 合わないラックだけが外れ、合うものは残る。
    #[test]
    fn a_rack_that_does_not_fit_leaves_the_others_and_plays_in_series() {
        let devices = chain();
        let good = rack(&devices, &[&[4], &[5]]);
        let refused = |bad: RackInput, why: &str| {
            let (plan, refused) = LayoutPlan::fitting(&devices, &[good.clone(), bad]);
            assert_eq!(refused, 1, "{why}");
            let alone = LayoutPlan::fitting(&devices, std::slice::from_ref(&good));
            assert_eq!((plan, 0), alone, "{why}");
        };
        refused(rack(&devices, &[&[2, 4]]), "あいだが空いている");
        refused(rack(&devices, &[&[3], &[2]]), "順が違う");
        refused(rack(&devices, &[&[5]]), "ほかのラックと重なる");
        refused(rack(&devices, &[&[2, 2]]), "2 度入っている");
        refused(rack(&devices, &[&[1, 2]]), "音源");
        refused(rack(&devices, &[&[0]]), "ノートの加工");
        refused(rack(&devices, &[&[6]]), "鍵がある");
        refused(rack(&devices, &[&[], &[]]), "デバイスがない");
        let mut elsewhere = rack(&devices, &[&[2]]);
        let mut session = Session::default();
        for name in ["a", "b", "c"].map(str::to_owned) {
            let added = session.dispatch(&Command::TrackAdd { name });
            added.expect("a track");
        }
        let other = session.project().tracks[2].devices.last();
        elsewhere.lanes[0].devices.push(other.expect("a device").id);
        refused(elsewhere, "このチェーンにないデバイス");
    }

    /// 遅れを数えるのは音の加工だけでよい。
    #[test]
    fn nothing_before_the_effects_is_late() {
        let rate = aoto_core::SampleRate::clamped(48_000);
        for kind in DeviceKind::ALL {
            let late = super::super::super::latency(&DeviceSettings::default_of(kind), rate).get();
            assert!(late == 0 || kind.part() == ChainPart::Audio, "{kind:?}");
        }
    }
}
