//! プロジェクトのラックの表から、エンジンの表 ([`LayoutPlan`]) を作る。
//!
//! 表は、どの ID のデバイスが、どのラックの何本めの道にあるかだけを言う。位置は、ここで 1 度だけ数える: 音の加工だけを数え、
//! ノートの加工と音源は数えない (エンジンのチェーンには、音の加工しかない)。
//!
//! 正しい表かどうかを決めるのは、プロジェクトの側。ここに来てはいけない表は、そのラックだけを外して 1 列で鳴らす:
//! 音声スレッドの手前で落ちるより、よい。

use aoto_core::{ChainPart, Device, DeviceId, Project};

use super::super::MAX_EFFECTS;
use super::{LanePlan, LayoutPlan, RackPlan};

/// プロジェクトの、ラックの道 1 本。まだ、プロジェクトにはない (#40)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LaneInput {
    /// 入っているデバイス (チェーンの順)。
    pub(crate) devices: Vec<DeviceId>,
    pub(crate) gain_db: f32,
    pub(crate) muted: bool,
}

/// プロジェクトの、ラック 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RackInput {
    pub(crate) lanes: Vec<LaneInput>,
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

/// プロジェクトのチェーンすべての、並列のところ。遅れを決める [`crate::route::compile`] と、計画 ([`crate::plan`]) が、同じものを読む。
#[derive(Debug, Clone)]
pub(crate) struct Layouts {
    /// トラックの、プロジェクトの順。
    pub(crate) tracks: Vec<LayoutPlan>,
    pub(crate) master: LayoutPlan,
}

impl Layouts {
    /// `project` のもの。プロジェクトには、まだラックがないので、どれも 1 列 (#40)。確保する (制御側で呼ぶ)。
    pub(crate) fn of(project: &Project) -> Self {
        let tracks = project.tracks.iter();
        Self {
            tracks: tracks
                .map(|track| LayoutPlan::of(&track.devices, &[]))
                .collect(),
            master: LayoutPlan::of(&project.master.devices, &[]),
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
    use aoto_core::{Command, DeviceKind, Session};

    use super::*;

    /// アルペジエーター、音源、エフェクト 4 つ (はじめの並び)、いちばん後ろに鍵つきのコンプレッサー。
    fn chain() -> Vec<Device> {
        let mut session = Session::default();
        let insert = |position, kind| Command::DeviceInsert {
            track: 1.into(),
            position,
            kind,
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
        let lane = |devices, gain| LanePlan { devices, gain };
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
            let late = super::super::super::latency(kind, rate).get();
            assert!(late == 0 || kind.part() == ChainPart::Audio, "{kind:?}");
        }
    }
}
