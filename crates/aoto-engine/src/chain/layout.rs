//! 並列: チェーンの途中で音を何本かの道に分け、それぞれを通して、また 1 つに足す ([`Layout`])。
//!
//! # 平らな並びの、横に置く表
//!
//! デバイスの置き場は、並列があっても 1 列のまま ([`super::Chain`])。どこからどこまでがどの道かだけを、この表が持つ。
//! 表が空なら、チェーンは今までと同じ 1 列で、この中は何も通らない。道が 1 本だけのラックも表に載る: 音は 1 列と同じでも、音量で
//! 形が変わってはいけない。
//!
//! # 時刻
//!
//! 道ごとに遅れが違うと、足したときに打ち消し合う。だから、**入口で**、いちばん遅い道との差だけ遅らせてから通す。線はラックに 1 本で、
//! 道ごとに違うところを読む。デバイスに音が着く時刻は [`LayoutPlan::arrivals`] が 1 度だけ決め、ほかでは足さない。
//! 音量を 0 にした道も数え、中のデバイスも働き続ける: 戻したフレームから、正しい音が出る。
//!
//! # 休むのは、全体で
//!
//! 並列のあるチェーンの余韻は、前のデバイスから順には休ませない。出口に出うる大きさを、道の分は足し合わせて見積もり
//! ([`Layout::reach`])、聞こえなくなったら全部を 1 度に終える。道ごとに見て捨てると、小さな音が何本か重なったものを消してしまう。
//!
//! # 形が変わったら、並びごとつなぐ
//!
//! 鳴らしながら形を変えると ([`Layout::is_like`])、道の遅れも、デバイスに入る音も、いちどに変わる。挿したところ・抜いたところだけでは
//! つなげないので、並べ替えと同じに、前の並びを線ごと残して ([`super::Layer`])、音が新しい並びを出きってからつなぐ。
//!
//! 待つあいだも、道の中のデバイスは、入ってくる音を覚えていく。だから、線を空から始めてはいけない: 覚えのあるデバイスが、鳴っている
//! 音の途中で、なかった無音を聞く。入口に来る音が前の並びと同じなら、線の中身を写して始める ([`Layout::branch_off`])。同じ入口が
//! なければ、読むところまで線に溜まるまでは、その道は遅らせずに読む。どちらも、つなぎ始めるまでに、正しい遅れになる。

mod input;

use std::ops::Range;

use aoto_core::{RackChainId, SampleRate};

pub(crate) use input::{effects_of, exit_of, is_passed, Layouts};
#[cfg(test)]
pub(crate) use input::{LaneInput, RackInput};

use super::{Around, DeviceSlot, Frame, Smoothed, PIECE};
use crate::route::{Line, SWITCH};

/// 道 1 本。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LanePlan {
    /// 続けて入るデバイスの数。
    pub(crate) devices: usize,
    /// 音量 (倍率)。ミュートなら 0。
    pub(crate) gain: f32,
    /// ドラムのパッドが名指しできるチェーンなら、その ID (音源のすぐうしろのラックだけ)。
    pub(crate) chain: Option<RackChainId>,
    /// いつもの入口の音 (名指しのないパッド) も聞くか。偽なら、名指ししたパッドだけを聞く。
    pub(crate) shared: bool,
}

impl LanePlan {
    /// だれにも名指しされない道。
    #[cfg(test)]
    pub(crate) const fn plain(devices: usize, gain: f32) -> Self {
        Self {
            devices,
            gain,
            chain: None,
            shared: true,
        }
    }
}

/// ラック 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RackPlan {
    /// はじめのデバイスの、エフェクトの中の位置 (0 始まり)。道は、ここから隙間なく続く。
    pub(crate) at: usize,
    pub(crate) lanes: Vec<LanePlan>,
}

impl RackPlan {
    /// 道ごとの、デバイスの範囲。
    fn ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut from = self.at;
        self.lanes.iter().map(move |lane| {
            let range = from..from + lane.devices;
            from = range.end;
            range
        })
    }

    /// 最後のデバイスの、次の位置。
    fn end(&self) -> usize {
        self.ranges().last().map_or(self.at, |range| range.end)
    }

    /// いちばん遅い道の遅れ。
    fn longest(&self, delays: &[u32]) -> u32 {
        let lanes = self.ranges().map(|range| sum(delays, range));
        lanes.max().unwrap_or(0)
    }
}

fn sum(delays: &[u32], range: Range<usize>) -> u32 {
    delays.get(range).unwrap_or_default().iter().sum()
}

/// チェーンの、並列のところ (前から順に、重ならない)。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LayoutPlan {
    racks: Vec<RackPlan>,
}

impl LayoutPlan {
    /// 並列のところのないチェーン。
    pub(crate) const SERIAL: Self = Self { racks: Vec::new() };

    pub(crate) const fn new(racks: Vec<RackPlan>) -> Self {
        Self { racks }
    }

    /// `at` から始まる、`(デバイスの数, 音量)` の道のラック 1 つ。
    #[cfg(test)]
    pub(crate) fn rack(at: usize, lanes: &[(usize, f32)]) -> Self {
        let lanes = lanes.iter();
        let lanes = lanes.map(|&(devices, gain)| LanePlan::plain(devices, gain));
        Self::new(vec![RackPlan {
            at,
            lanes: lanes.collect(),
        }])
    }

    /// `delays` (デバイスごとの遅れ) のチェーンに入った音が、それぞれのデバイスに着くまでの遅れ。最後の 1 つは、チェーンを出るまで。
    pub(crate) fn arrivals(&self, delays: &[u32]) -> Vec<u32> {
        let mut arrivals = Vec::with_capacity(delays.len() + 1);
        let mut walk = |range: Range<usize>, mut now: u32| {
            for delay in delays.get(range).unwrap_or_default() {
                arrivals.push(now);
                now += delay;
            }
            now
        };
        let (mut at, mut now) = (0, 0);
        for rack in &self.racks {
            now = walk(at..rack.at, now);
            let longest = rack.longest(delays);
            for range in rack.ranges() {
                let head = longest - sum(delays, range.clone());
                walk(range, now + head);
            }
            now += longest;
            at = rack.end();
        }
        let leaves = walk(at..delays.len(), now);
        arrivals.push(leaves);
        arrivals
    }

    /// `delays` のチェーンに入った音が、出るまでの遅れ ([`Self::arrivals`] の最後)。
    pub(crate) fn leaves(&self, delays: &[u32]) -> u32 {
        self.arrivals(delays).last().copied().unwrap_or(0)
    }
}

#[derive(Debug)]
struct Lane {
    devices: Range<usize>,
    /// 入口で遅らせるフレーム数。
    head: u32,
    gain: Smoothed,
    target: f32,
    chain: Option<RackChainId>,
    /// いつもの入口の音の倍率: 聞くなら 1、名指しされていれば 0。
    share: Smoothed,
    shared: bool,
    /// この道に入る音。どれも [`Rack::deepest`] まで読める: 形が変わったとき、ほかの道の続きにもなる。
    line: Line,
}

#[derive(Debug)]
struct Rack {
    devices: Range<usize>,
    lanes: Vec<Lane>,
    /// いちばん長く遅らせる道の、[`Lane::head`]。
    deepest: u32,
}

/// 計画が持ってくる、並列のところの置き場。
#[derive(Debug, Default)]
pub(super) struct Layout {
    racks: Vec<Rack>,
    /// チェーンに入った音が、出るまでの遅れ。
    leaves: u32,
}

/// `slots` の `range` を、順に通す。
fn run(
    slots: &mut [DeviceSlot],
    range: Range<usize>,
    around: Around<'_>,
    rate: SampleRate,
    buf: &mut [Frame],
) {
    for slot in slots.get_mut(range).unwrap_or_default() {
        slot.resting = false;
        slot.process(around, rate, buf);
    }
}

impl Layout {
    /// まっさらな置き場。`delays` は、デバイスごとの遅れ。確保する (制御側で呼ぶ)。
    pub(super) fn new(plan: &LayoutPlan, delays: &[u32]) -> Self {
        let racks = plan.racks.iter().map(|rack| {
            let longest = rack.longest(delays);
            let lanes = rack.lanes.iter().zip(rack.ranges());
            let heads = rack.ranges().map(|devices| longest - sum(delays, devices));
            let deepest = heads.max().unwrap_or(0);
            let lanes: Vec<Lane> = lanes
                .map(|(lane, devices)| Lane {
                    head: longest - sum(delays, devices.clone()),
                    devices,
                    gain: Smoothed::at(lane.gain),
                    target: lane.gain,
                    chain: lane.chain,
                    share: Smoothed::at(share(lane.shared)),
                    shared: lane.shared,
                    line: Line::new(deepest),
                })
                .collect();
            Rack {
                devices: rack.at..rack.end(),
                lanes,
                deepest,
            }
        });
        Self {
            racks: racks.collect(),
            leaves: plan.leaves(delays),
        }
    }

    /// チェーンに入った音が、出るまでの遅れ。
    pub(super) const fn leaves(&self) -> u32 {
        self.leaves
    }

    /// 最後のラックの、次の位置: ここからは、合わさった音が 1 列で通る。
    pub(super) fn tail(&self) -> usize {
        self.racks.last().map_or(0, |rack| rack.devices.end)
    }

    /// `old` と同じ形か: どの道にも同じ数のデバイスがあり、同じだけ遅れて読む。音量は数えない。
    ///
    /// 空の道の入れ替わりは、見分けなくてよい: 同じ音を通すので、音量だけが動いたのと変わらない。
    pub(super) fn is_like(&self, old: &Self) -> bool {
        self.racks.len() == old.racks.len()
            && self
                .racks
                .iter()
                .zip(&old.racks)
                .all(|(own, old)| own.is_like(old))
    }

    /// 形の違う前の計画の置き場 `old` が、まだ鳴り続ける。`same` は、はじめのいくつのデバイスが前と同じか。入口に来る音が前と
    /// 同じ線は、前のものを写す。確保も解放もしない。
    pub(super) fn branch_off(&mut self, old: &Self, same: usize) {
        let mut alike = true;
        for (at, rack) in self.racks.iter_mut().enumerate() {
            let start = rack.devices.start;
            let twin = old.racks.get(at);
            let twin = twin.filter(|old| alike && old.devices.start == start && start <= same);
            for (at, lane) in rack.lanes.iter_mut().enumerate() {
                // 足したばかりの道は、いつもの入口をいつも聞いている、1 本めの続きになる。
                let before = twin.and_then(|old| lane.twin(at, &old.lanes).or(old.lanes.first()));
                if let Some((before, old)) = before.zip(twin) {
                    lane.line.branch_off(&before.line, old.deepest);
                } else {
                    lane.line.start_unknown();
                }
            }
            // ここから出る音も同じなら、次の入口に来る音も同じ。
            alike = twin.is_some_and(|old| rack.is_like(old)) && rack.devices.end <= same;
        }
    }

    /// 並列のところがないか。
    pub(super) const fn is_serial(&self) -> bool {
        self.racks.is_empty()
    }

    /// 同じ形の ([`Self::is_like`])、前の計画の置き場 `old` の続きになる: 線を入れ替え、音量は、いまの値から向かう。確保も解放もしない。
    pub(super) fn follow(&mut self, old: &mut Self, rate: SampleRate) {
        for (rack, old) in self.racks.iter_mut().zip(&mut old.racks) {
            for (lane, old) in rack.lanes.iter_mut().zip(&mut old.lanes) {
                std::mem::swap(&mut lane.line, &mut old.line);
                lane.gain = old.gain;
                lane.gain.aim(lane.target, SWITCH.frames(rate));
                lane.share = old.share;
                lane.share.aim(share(lane.shared), SWITCH.frames(rate));
            }
        }
    }

    /// まっさらに戻す。確保も解放もしない。
    pub(super) fn clear(&mut self) {
        for rack in &mut self.racks {
            for lane in &mut rack.lanes {
                lane.line.clear();
                lane.gain.snap(lane.target);
                lane.share.snap(share(lane.shared));
            }
        }
    }

    /// 線に、これから出る音が残っていないか。
    pub(super) fn is_drained(&self) -> bool {
        self.racks.iter().all(|rack| {
            let mut lanes = rack.lanes.iter();
            lanes.all(|lane| lane.line.is_quiet_for(rack.deepest))
        })
    }

    /// 向かう途中の音量があるか。
    pub(super) fn ramping(&self) -> bool {
        let mut lanes = self.racks.iter().flat_map(|rack| &rack.lanes);
        lanes.any(|lane| lane.gain.ramping() || lane.share.ramping())
    }

    /// これから先、無音だけを入れたときに、出口から出うる、いちばん大きな音。値がもう動かないときのもの。
    pub(super) fn reach(&self, slots: &[DeviceSlot]) -> f64 {
        let through = |range: Range<usize>, input: f64| {
            let slots = slots.get(range).unwrap_or_default().iter();
            slots.fold(input, |input, slot| slot.reach(input))
        };
        let (mut at, mut reach) = (0, 0.0);
        for rack in &self.racks {
            let input = through(at..rack.devices.start, reach);
            let lanes = rack.lanes.iter();
            // 同じ向きに重なることがあるので、足す。
            reach = lanes
                .map(|lane| {
                    let input = input.max(lane.line.peak(rack.deepest));
                    lane.gain.current() * through(lane.devices.clone(), input)
                })
                .sum();
            at = rack.devices.end;
        }
        through(at..slots.len(), reach)
    }

    /// `chain` に向かう音の道があるか。
    pub(super) fn takes(&self, chain: RackChainId) -> bool {
        let mut lanes = self.racks.iter().flat_map(|rack| &rack.lanes);
        lanes.any(|lane| lane.chain == Some(chain))
    }

    /// `buf` を、`slots` に通す。
    pub(super) fn pass(
        &mut self,
        slots: &mut [DeviceSlot],
        around: Around<'_>,
        rate: SampleRate,
        buf: &mut [Frame],
    ) {
        let mut at = 0;
        for rack in &mut self.racks {
            run(slots, at..rack.devices.start, around, rate, buf);
            at = rack.devices.end;
            let mut done = 0;
            while let Some(rest) = buf.get_mut(done..).filter(|rest| !rest.is_empty()) {
                let run = rack.unknown().unwrap_or(PIECE).min(PIECE).min(rest.len());
                let (now, _) = rest.split_at_mut(run);
                rack.pass(slots, around.later(done), rate, now);
                done += run;
            }
        }
        run(slots, at..slots.len(), around, rate, buf);
    }
}

impl Rack {
    /// `old` と同じ形か ([`Layout::is_like`])。
    fn is_like(&self, old: &Self) -> bool {
        let shape = |lane: &Lane| (lane.devices.clone(), lane.head);
        let mut pairs = self.lanes.iter().zip(&old.lanes);
        self.lanes.iter().map(shape).eq(old.lanes.iter().map(shape))
            // 名指しされた道が別のチェーンに替わったら、続きではない。
            && pairs.all(|(own, old)| own.chain == old.chain || own.shared && old.shared)
    }

    /// 鳴っている途中で作った線に、どれかの道のぶんが溜まるまでの、残りのフレーム数。
    fn unknown(&self) -> Option<usize> {
        let missing = self.lanes.iter().map(|lane| lane.line.missing(lane.head));
        let next = missing.filter(|missing| *missing > 0).min()?;
        usize::try_from(next).ok()
    }

    /// `now` ([`PIECE`] フレームまで。[`Self::unknown`] の境をまたがない) を、道に分けて通し、足したものに替える。
    fn pass(
        &mut self,
        slots: &mut [DeviceSlot],
        around: Around<'_>,
        rate: SampleRate,
        now: &mut [Frame],
    ) {
        let (mut fed, mut wet, mut mixed) =
            ([[0.0; 2]; PIECE], [[0.0; 2]; PIECE], [[0.0; 2]; PIECE]);
        let (Some(fed), Some(wet), Some(mixed)) = (
            fed.get_mut(..now.len()),
            wet.get_mut(..now.len()),
            mixed.get_mut(..now.len()),
        ) else {
            return;
        };
        for lane in &mut self.lanes {
            // 知らないところは読まない: 無音ではない。
            let known = lane.line.missing(lane.head) == 0;
            let head = if known { lane.head } else { 0 };
            let own = lane.chain.and_then(|chain| around.to(chain));
            let input = lane.feed(now, own, fed);
            lane.line.read(input, head, wet);
            lane.line.push(input);
            run(slots, lane.devices.clone(), around, rate, wet);
            lane.add(wet, mixed);
        }
        now.copy_from_slice(mixed);
    }
}

/// [`Lane::share`] の向かう値。
const fn share(shared: bool) -> f32 {
    if shared {
        1.0
    } else {
        0.0
    }
}

impl Lane {
    /// 前の計画の `old` のうち、同じチェーンのもの。チェーンの分からないラックでは、同じ番号 `at` のもの。
    fn twin<'a>(&self, at: usize, old: &'a [Self]) -> Option<&'a Self> {
        match self.chain {
            Some(_) => old.iter().find(|old| old.chain == self.chain),
            None => old.get(at),
        }
    }

    /// この道に入る音: いつもの入口の音 `now` と、名指ししたパッドの音 `own`。`now` のままなら、写さない。
    fn feed<'a>(
        &mut self,
        now: &'a [Frame],
        own: Option<&[Frame]>,
        fed: &'a mut [Frame],
    ) -> &'a [Frame] {
        let settled = !self.share.ramping();
        if settled && self.shared && own.is_none() {
            return now;
        }
        if settled && self.shared {
            fed.copy_from_slice(now);
        } else if settled {
            fed.fill([0.0; 2]);
        } else {
            for (fed, now) in fed.iter_mut().zip(now) {
                self.share.advance();
                *fed = now.map(|x| x * self.share.current());
            }
        }
        for (fed, own) in fed.iter_mut().zip(own.unwrap_or_default()) {
            for (fed, own) in fed.iter_mut().zip(own) {
                *fed += own;
            }
        }
        fed
    }

    /// 道を出た音 `wet` を、音量を掛けて `mixed` に足す。
    fn add(&mut self, wet: &[Frame], mixed: &mut [Frame]) {
        if self.gain.ramping() {
            for (mixed, wet) in mixed.iter_mut().zip(wet) {
                self.gain.advance();
                let gain = self.gain.current();
                for (mixed, wet) in mixed.iter_mut().zip(wet) {
                    *mixed += gain * *wet;
                }
            }
            return;
        }
        let gain = self.gain.current();
        for (mixed, wet) in mixed.as_flattened_mut().iter_mut().zip(wet.as_flattened()) {
            *mixed += gain * *wet;
        }
    }
}

#[cfg(test)]
mod memory;
#[cfg(test)]
mod serial;
#[cfg(test)]
mod shapes;
#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings, ParamId, ParamValue, SampleRate};
    use proptest::prelude::*;

    use super::super::tests::{both, id, noise, Rig};
    use super::super::{latency, DevicePlan, Frame, INAUDIBLE};
    use super::{LanePlan, LayoutPlan, RackPlan};

    pub(super) const RATE: u32 = 48_000;

    pub(super) fn device(number: u64, kind: DeviceKind, sets: &[(ParamId, f32)]) -> DevicePlan {
        let mut settings = DeviceSettings::default_of(kind);
        for (param, value) in sets {
            let value = ParamValue::Number(*value);
            settings.set(*param, value).expect("in range");
        }
        DevicePlan {
            id: id(number),
            arrived: 0,
            settings,
            bypassed: false,
            delay: 0,
            cue: None,
            beat: 0.0,
        }
    }

    /// 遅れるだけで、音に触らないデバイス。
    pub(super) fn idle(number: u64, kind: DeviceKind) -> DevicePlan {
        DevicePlan {
            bypassed: true,
            ..device(number, kind, &[])
        }
    }

    pub(super) fn late(kind: DeviceKind) -> u32 {
        latency(&DeviceSettings::default_of(kind), SampleRate::clamped(RATE)).get()
    }

    /// `at` から始まる、`(デバイスの数, 音量)` の道。
    pub(super) fn rack(at: usize, lanes: &[(usize, f32)]) -> RackPlan {
        let lanes = lanes.iter();
        RackPlan {
            at,
            lanes: lanes
                .map(|&(devices, gain)| LanePlan::plain(devices, gain))
                .collect(),
        }
    }

    pub(super) fn layout(racks: &[RackPlan]) -> LayoutPlan {
        LayoutPlan::new(racks.to_vec())
    }

    pub(super) fn bits(sound: &[Frame]) -> Vec<u64> {
        sound.as_flattened().iter().map(|x| x.to_bits()).collect()
    }

    #[test]
    fn a_rack_of_one_lane_at_unity_sounds_like_no_rack() {
        let effects = [
            lowpass(1, 900.0),
            device(2, DeviceKind::Saturator, &[(ParamId::SatDriveDb, 12.0)]),
            device(3, DeviceKind::Limiter, &[(ParamId::LimCeilingDb, -6.0)]),
        ];
        let render = |changes: bool| {
            let mut rig = Rig::new(RATE);
            let mut sound = both(&noise(7, 3_000));
            for (at, part) in sound.chunks_mut(1_000).enumerate() {
                let racked = layout(&[rack(0, &[(3, 1.0)])]);
                let plan = if changes && at == 1 {
                    racked
                } else {
                    LayoutPlan::SERIAL
                };
                rig.arrange(plan, &effects);
                rig.process(part);
            }
            sound
        };
        // くくって、ほどいても。
        assert_eq!(render(true), render(false));
    }

    #[test]
    fn every_device_hears_the_sound_after_the_delays_before_it_on_its_own_way() {
        // 前に 1 つ、[5 | 30, 10 | 空]、あいだに 1 つ、[空 | 8]、うしろに 1 つ。
        let plan = layout(&[
            rack(1, &[(1, 1.0), (2, 0.0), (0, 1.0)]),
            rack(5, &[(0, 1.0), (1, 1.0)]),
        ]);
        let arrivals = plan.arrivals(&[7, 5, 30, 10, 2, 8, 4]);
        assert_eq!(arrivals, [0, 7 + 35, 7, 7 + 30, 47, 49, 57, 61]);
        assert_eq!(LayoutPlan::SERIAL.arrivals(&[7, 5]), [0, 7, 12]);
    }

    /// 遅れるだけのデバイスの、道ごとの並び。
    fn idle_lanes() -> impl Strategy<Value = Vec<Vec<DeviceKind>>> {
        let kinds = [
            DeviceKind::Saturator,
            DeviceKind::Limiter,
            DeviceKind::Eq,
            DeviceKind::Gain,
        ];
        let lane = prop::collection::vec(prop::sample::select(kinds.to_vec()), 0..4);
        prop::collection::vec(lane, 2..5)
    }

    /// 何もしない設定から始まるので、種類も選ぶ。
    pub(super) fn lowpass(number: u64, hz: f32) -> DevicePlan {
        let mut low = device(number, DeviceKind::Filter, &[(ParamId::CutoffHz, hz)]);
        let kind = aoto_core::Filter::Lowpass.into();
        low.settings.set(ParamId::Filter, kind).expect("a filter");
        low
    }

    /// 音の出るデバイスの並び。遅れも、履歴も、余韻もある。
    pub(super) fn effects() -> impl Strategy<Value = Vec<DevicePlan>> {
        let made = [
            (DeviceKind::Filter, ParamId::CutoffHz, 900.0),
            (DeviceKind::Eq, ParamId::EqBell1Db, 9.0),
            (DeviceKind::Saturator, ParamId::SatDriveDb, 12.0),
            (DeviceKind::Gain, ParamId::GainDb, 3.0),
            (DeviceKind::Compressor, ParamId::CompThresholdDb, -30.0),
            (DeviceKind::Limiter, ParamId::LimCeilingDb, -6.0),
            (DeviceKind::Delay, ParamId::DelayMix, 0.5),
            (DeviceKind::Reverb, ParamId::ReverbMix, 0.4),
            (DeviceKind::Chorus, ParamId::ChorusMix, 0.5),
        ];
        let one = prop::sample::select(made.to_vec());
        prop::collection::vec(one, 1..7).prop_map(|own| {
            let own = own.into_iter().zip(1..);
            let own = own.map(|((kind, param, value), number)| match kind {
                DeviceKind::Filter => lowpass(number, value),
                _ => device(number, kind, &[(param, value)]),
            });
            own.collect()
        })
    }

    /// `count` 個のデバイスを、`cuts` のところで道に分けたラック 1 つ。
    pub(super) fn split(count: usize, cuts: &[usize], gains: &[f32]) -> LayoutPlan {
        let mut cuts: Vec<usize> = cuts.iter().map(|cut| cut % (count + 1)).collect();
        cuts.sort_unstable();
        let first = cuts[0];
        let lanes = cuts.windows(2).map(|pair| pair[1] - pair[0]);
        let lanes: Vec<_> = lanes.zip(gains.iter().copied()).collect();
        layout(&[rack(first, &lanes)])
    }

    proptest! {
        // 1 件が長いので、少なめに。
        #![proptest_config(aoto_cases::usual(64))]

        /// 道の遅れが違っても、同じフレームに合わさる: 何も加工しない道の和は、いちばん遅い道だけ遅らせた入力の、道の数倍。
        #[test]
        fn lanes_of_different_delays_arrive_together(
            lanes in idle_lanes(),
            sizes in prop::collection::vec(1usize..200, 1..8),
            seed in any::<u64>(),
        ) {
            let devices = (1..).zip(lanes.iter().flatten());
            let devices: Vec<_> = devices.map(|(number, kind)| idle(number, *kind)).collect();
            let shape: Vec<_> = lanes.iter().map(|lane| (lane.len(), 1.0)).collect();
            let mut rig = Rig::new(RATE);
            rig.arrange(layout(&[rack(0, &shape)]), &devices);
            let slowest = lanes.iter().map(|lane| lane.iter().map(|kind| late(*kind)).sum::<u32>());
            let slowest = slowest.max().expect("a lane") as usize;
            let sound = both(&noise(seed, 1_200));
            let mut heard = sound.clone();
            let (mut rest, mut sizes) = (heard.as_mut_slice(), sizes.iter().cycle());
            while !rest.is_empty() {
                let size = (*sizes.next().expect("a size")).min(rest.len());
                let (now, later) = rest.split_at_mut(size);
                rig.process(now);
                rest = later;
            }
            let count = lanes.len() as f64;
            for (at, heard) in heard.iter().enumerate() {
                let input = at.checked_sub(slowest).map_or([0.0; 2], |at| sound[at]);
                for (heard, input) in heard.iter().zip(input) {
                    prop_assert!((heard - count * input).abs() < 1e-12, "frame {}", at);
                }
            }
        }

        /// ブロックをどう切っても、途中で道の音量を変えても、1 ビットも変わらない。
        #[test]
        fn the_cuts_of_the_blocks_do_not_change_a_rack(
            effects in effects(),
            cuts in prop::collection::vec(0usize..8, 3..5),
            gains in prop::collection::vec(0.0f32..2.0, 8),
            sizes in prop::collection::vec(1usize..150, 1..8),
            seed in any::<u64>(),
        ) {
            let render = |sizes: &[usize]| {
                let mut rig = Rig::new(RATE);
                let mut sound = both(&noise(seed, 1_600));
                let mut sizes = sizes.iter().cycle();
                for (part, gains) in sound.chunks_mut(800).zip(gains.chunks(4)) {
                    rig.arrange(split(effects.len(), &cuts, gains), &effects);
                    let mut rest = part;
                    while !rest.is_empty() {
                        let size = (*sizes.next().expect("a size")).min(rest.len());
                        let (now, later) = rest.split_at_mut(size);
                        rig.process(now);
                        rest = later;
                    }
                }
                sound
            };
            prop_assert_eq!(bits(&render(&sizes)), bits(&render(&[1])));
        }

        /// 休ませてよいかを決める見積もりは、そのあとに本当に出る音より、小さくならない。
        #[test]
        fn nothing_louder_than_the_reach_comes_out_later(
            effects in effects(),
            cuts in prop::collection::vec(0usize..8, 3..5),
            gains in prop::collection::vec(0.0f32..2.0, 4),
            frames in 1usize..900,
            seed in any::<u64>(),
        ) {
            let plan = split(effects.len(), &cuts, &gains);
            prop_assume!(plan != LayoutPlan::SERIAL);
            let mut rig = Rig::new(RATE);
            rig.arrange(plan, &effects);
            rig.process(&mut both(&noise(seed, frames)));
            let reach = rig.chain.layout.reach(&rig.chain.slots);
            let mut tail = vec![[0.0; 2]; 6_000];
            rig.process(&mut tail);
            let loudest = tail.as_flattened().iter().fold(0.0, |most: f64, x| x.abs().max(most));
            prop_assert!(loudest <= reach * (1.0 + 1e-9) + 1e-12, "{} > {}", loudest, reach);
        }

        /// 余韻は、聞こえる音を残して終わらない。終わるまでは、無音を通したのと 1 ビットも違わない。
        #[test]
        fn the_tail_of_a_rack_ends_only_when_nothing_is_heard(
            effects in effects(),
            cuts in prop::collection::vec(0usize..8, 3..5),
            gains in prop::collection::vec(0.0f32..2.0, 4),
            frames in 1usize..900,
            size in 1usize..200,
            seed in any::<u64>(),
        ) {
            let played = || {
                let mut rig = Rig::new(RATE);
                rig.arrange(split(effects.len(), &cuts, &gains), &effects);
                rig.process(&mut both(&noise(seed, frames)));
                rig
            };
            let mut whole = vec![[0.0; 2]; 12_000];
            played().process(&mut whole);
            let mut heard = vec![[0.0; 2]; 12_000];
            let mut rig = played();
            let mut lived = 0;
            for block in heard.chunks_mut(size) {
                let frames = rig.ring(block);
                lived += frames;
                if frames < block.len() {
                    break;
                }
            }
            prop_assert_eq!(bits(&heard[..lived]), bits(&whole[..lived]));
            if lived < heard.len() {
                // 終わったら、まっさら: 次の音は、はじめて鳴らしたときと同じ。
                let (mut again, mut fresh) = (both(&noise(!seed, 400)), both(&noise(!seed, 400)));
                rig.chain.wake(0);
                rig.process(&mut again);
                let mut first = Rig::new(RATE);
                first.arrange(split(effects.len(), &cuts, &gains), &effects);
                first.process(&mut fresh);
                prop_assert_eq!(bits(&again), bits(&fresh));
            }
            let dropped = whole[lived..].as_flattened().iter();
            let loudest = dropped.fold(0.0, |most: f64, x| x.abs().max(most));
            prop_assert!(loudest < INAUDIBLE, "{} after {}", loudest, lived);
        }
    }

    /// どの道も 1 本では聞こえない大きさでも、足して聞こえるなら捨てない。
    #[test]
    fn two_faint_lanes_that_add_up_are_not_dropped() {
        let tail = |share: f64| {
            let mut rig = Rig::new(RATE);
            let plan = layout(&[rack(0, &[(1, 1.0), (0, 1.0)])]);
            rig.arrange(plan, &[idle(1, DeviceKind::Saturator)]);
            rig.process(&mut [[share * INAUDIBLE; 2]; 64]);
            let mut silence = [[0.0; 2]; 64];
            let frames = rig.ring(&mut silence);
            (frames, silence)
        };
        let delay = late(DeviceKind::Saturator) as usize;
        let (_, heard) = tail(0.6);
        assert!(heard[..delay].iter().all(|x| x[0] > INAUDIBLE), "{heard:?}");
        // 足しても聞こえなければ、その場で終わる。
        assert_eq!(tail(0.4).0, 0);
    }

    /// ミュートした道のデバイスも働き続ける: 戻したフレームから、ずっと鳴らしていたのと同じ音になる。
    #[test]
    fn a_muted_lane_goes_on_working() {
        let effects = [
            device(1, DeviceKind::Delay, &[(ParamId::DelayMix, 1.0)]),
            device(2, DeviceKind::Saturator, &[]),
        ];
        let plan = |gain: f32| layout(&[rack(0, &[(1, gain), (1, 1.0)])]);
        let render = |first: f32| {
            let mut rig = Rig::new(RATE);
            let mut sound = both(&noise(5, 40_000));
            let (before, after) = sound.split_at_mut(30_000);
            rig.arrange(plan(first), &effects);
            rig.process(before);
            rig.arrange(plan(1.0), &effects);
            rig.process(after);
            sound
        };
        let (muted, open) = (render(0.0), render(1.0));
        assert_ne!(bits(&muted[..30_000]), bits(&open[..30_000]));
        // 5 ms で開ききったあと。
        assert_eq!(bits(&muted[30_240..]), bits(&open[30_240..]));
    }

    /// 音量は、いまの値から 5 ms かけてまっすぐ動く。
    #[test]
    fn the_gain_of_a_lane_moves_without_a_step() {
        let mut rig = Rig::new(RATE);
        let plan = |gain: f32| layout(&[rack(0, &[(1, 1.0), (0, gain)])]);
        let gains = [device(1, DeviceKind::Gain, &[])];
        rig.arrange(plan(0.0), &gains);
        rig.process(&mut [[1.0; 2]; 100]);
        let mut heard = vec![[1.0; 2]; 300];
        rig.arrange(plan(1.0), &gains);
        rig.process(&mut heard);
        for (at, heard) in (1..).zip(&heard) {
            let share = (f64::from(at) / 240.0).min(1.0);
            assert!(
                (heard[0] - 1.0 - share).abs() < 1e-9,
                "frame {at}: {heard:?}"
            );
        }
    }

    /// 線の、いちばん奥の 1 フレームも、これから出る音に数える。音量が上がっていく途中なら、いまの音量で決めない。
    #[test]
    fn the_last_frame_of_the_line_and_a_rising_gain_keep_the_tail_alive() {
        let delay = late(DeviceKind::Saturator) as usize;
        let plan = |gain: f32| layout(&[rack(0, &[(1, 0.0), (0, gain)])]);
        let effects = [idle(1, DeviceKind::Saturator)];
        let mut rig = Rig::new(RATE);
        rig.arrange(plan(1.0), &effects);
        let mut sound = vec![[0.0; 2]; delay];
        sound[0] = [1.0; 2];
        rig.process(&mut sound);
        assert!(rig.chain.layout.reach(&rig.chain.slots) >= 1.0);
        let mut last = [[0.0; 2]; 1];
        rig.process(&mut last);
        assert_eq!(last, [[1.0; 2]]);

        let mut rig = Rig::new(RATE);
        rig.arrange(plan(0.0), &effects);
        rig.process(&mut [[1.0; 2]; 64]);
        rig.arrange(plan(1.0), &effects);
        let mut tail = [[0.0; 2]; 64];
        assert_eq!(rig.ring(&mut tail), tail.len());
        assert!(tail[delay - 1][0] > 0.1, "{tail:?}");
    }
}
