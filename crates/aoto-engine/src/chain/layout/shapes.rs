//! 鳴らしながら形を変えたときの、つなぎの試験。

use aoto_core::{DeviceKind, ParamId};
use proptest::prelude::*;

use super::super::tests::{both, noise, Rig};
use super::super::{DevicePlan, Footing, Frame, INAUDIBLE};
use super::tests::{bits, device, effects, idle, late, lowpass, rack, split, RATE};
use super::LayoutPlan;
use crate::envelope::Reading;

/// つなぐ長さ (5 ms)。
const SWITCH: usize = 240;

/// ラックが 1 つあるチェーン: 前のデバイス、道 (デバイスと音量)、うしろのデバイス。
#[derive(Debug, Clone, Default)]
struct Shape {
    before: Vec<DevicePlan>,
    lanes: Vec<(Vec<DevicePlan>, f32)>,
    after: Vec<DevicePlan>,
}

#[derive(Debug, Clone, Copy)]
enum Deed {
    /// `usize` 番めの場所 (前、道の順、うしろ) に挿す。
    Insert(usize, usize, DeviceKind),
    Remove(usize),
    Move(usize, usize, usize),
    /// いちばん遅い道を、中身ごと消す。
    RemoveSlowest,
    AddLane(usize, f32),
    RemoveLane(usize),
    Gain(usize, f32),
    /// 道を 1 本ずつほどいて、うしろへ並べる。
    Ungroup,
}

impl Shape {
    fn places(&mut self) -> Vec<&mut Vec<DevicePlan>> {
        let lanes = self.lanes.iter_mut().map(|(devices, _)| devices);
        let mut places = vec![&mut self.before];
        places.extend(lanes);
        places.push(&mut self.after);
        places
    }

    fn put(&mut self, place: usize, at: usize, device: DevicePlan) {
        let mut places = self.places();
        let count = places.len();
        let place = &mut *places[place % count];
        place.insert(at % (place.len() + 1), device);
    }

    fn take(&mut self, index: usize) -> Option<DevicePlan> {
        let count = self.places().iter().map(|place| place.len()).sum::<usize>();
        let mut index = index % count.max(1);
        for place in self.places() {
            if index < place.len() {
                return Some(place.remove(index));
            }
            index -= place.len();
        }
        None
    }

    fn apply(&mut self, deed: Deed, next: &mut u64) {
        let count = self.lanes.len();
        match deed {
            Deed::Insert(place, at, kind) => {
                if self.effects().len() < 12 {
                    self.put(place, at, idle(*next, kind));
                    *next += 1;
                }
            }
            Deed::Remove(index) => drop(self.take(index)),
            Deed::Move(from, place, at) => {
                if let Some(device) = self.take(from) {
                    self.put(place, at, device);
                }
            }
            Deed::RemoveSlowest => {
                let slow = |(devices, _): &(Vec<DevicePlan>, f32)| -> u32 {
                    let kinds = devices.iter().map(|plan| late(plan.settings.kind()));
                    kinds.sum()
                };
                if let Some(slowest) = (0..count).max_by_key(|at| slow(&self.lanes[*at])) {
                    self.lanes.remove(slowest);
                }
            }
            Deed::AddLane(at, gain) if count < 4 => {
                self.lanes.insert(at % (count + 1), (Vec::new(), gain));
            }
            Deed::RemoveLane(at) if count > 0 => drop(self.lanes.remove(at % count)),
            Deed::Gain(at, gain) if count > 0 => self.lanes[at % count].1 = gain,
            Deed::Ungroup => {
                let lanes = std::mem::take(&mut self.lanes);
                let devices = lanes.into_iter().flat_map(|(devices, _)| devices);
                self.after.splice(0..0, devices);
            }
            Deed::AddLane(..) | Deed::RemoveLane(_) | Deed::Gain(..) => {}
        }
    }

    fn effects(&self) -> Vec<DevicePlan> {
        let lanes = self.lanes.iter().flat_map(|(devices, _)| devices);
        let all = self.before.iter().chain(lanes).chain(&self.after);
        all.copied().collect()
    }

    fn layout(&self) -> LayoutPlan {
        if self.lanes.is_empty() {
            return LayoutPlan::SERIAL;
        }
        let lanes = self.lanes.iter();
        let lanes: Vec<_> = lanes.map(|(own, gain)| (own.len(), *gain)).collect();
        LayoutPlan::rack(self.before.len(), &lanes)
    }

    fn arrange(&self, rig: &mut Rig) {
        rig.arrange(self.layout(), &self.effects());
    }
}

fn deed() -> impl Strategy<Value = Deed> {
    let kinds = [
        DeviceKind::Saturator,
        DeviceKind::Limiter,
        DeviceKind::Gain,
        DeviceKind::Eq,
    ];
    let gain = || prop::sample::select(vec![0.0f32, 0.3, 0.5, 1.0]);
    prop_oneof![
        4 => (0usize..6, 0usize..4, prop::sample::select(kinds.to_vec()))
            .prop_map(|(place, at, kind)| Deed::Insert(place, at, kind)),
        2 => (0usize..12).prop_map(Deed::Remove),
        3 => (0usize..12, 0usize..6, 0usize..4).prop_map(|(a, b, c)| Deed::Move(a, b, c)),
        1 => Just(Deed::RemoveSlowest),
        3 => (0usize..5, gain()).prop_map(|(at, gain)| Deed::AddLane(at, gain)),
        1 => (0usize..4).prop_map(Deed::RemoveLane),
        2 => (0usize..4, gain()).prop_map(|(at, gain)| Deed::Gain(at, gain)),
        1 => Just(Deed::Ungroup),
    ]
}

/// なだらかな音 (110 Hz)。隣どうしのフレームの差は 0.0144 まで。
fn hum(frames: usize) -> Vec<Frame> {
    let frame = |at: usize| (at as f64 * std::f64::consts::TAU * 110.0 / f64::from(RATE)).sin();
    both(&(0..frames).map(frame).collect::<Vec<_>>())
}

/// 音に触らないデバイスだけを、でたらめに出し入れして、飛びを探す。`plans` は、変えることと、そのあと鳴らすフレーム数。最後は、
/// 初めからその形だったチェーンと同じ音に着く。
fn goes_without_a_step(plans: &[(Vec<Deed>, usize)]) -> Result<(), TestCaseError> {
    let mut shape = Shape {
        before: Vec::new(),
        lanes: vec![
            (vec![idle(1, DeviceKind::Saturator)], 1.0),
            (vec![idle(2, DeviceKind::Gain)], 0.5),
        ],
        after: vec![idle(3, DeviceKind::Limiter)],
    };
    let mut next = 4;
    let mut rig = Rig::new(RATE);
    // 遅れは、どの形でも 12 × 72 まで。待つのも、つなぐのも、余裕を見て。
    let settles = 2_000;
    let frames = plans.iter().map(|(_, frames)| frames).sum::<usize>();
    let sound = hum(2_000 + frames + settles);
    let mut heard = sound.clone();
    shape.arrange(&mut rig);
    let (now, mut rest) = heard.split_at_mut(2_000);
    rig.process(now);
    for (index, (deeds, frames)) in plans.iter().enumerate() {
        for deed in deeds {
            shape.apply(*deed, &mut next);
        }
        shape.arrange(&mut rig);
        let last = index + 1 == plans.len();
        let frames = if last { rest.len() } else { *frames };
        let (now, later) = rest.split_at_mut(frames);
        for block in now.chunks_mut(128) {
            rig.process(block);
        }
        rest = later;
    }
    // 音量の和は 4 まで: 音の傾きと、和どうしのつなぎと、道の音量の動きを合わせた大きさ。
    // つなぎは、いくつも重なる (`MAX_LAYERS` と、いまの並び)。
    let steepest = 4.0 * 0.0144 + 5.0 * 4.0 / SWITCH as f64 + 4.0 / SWITCH as f64;
    // 傾きは急でも、続いている: 飛びは、その前後の傾きから、1 フレームだけ外れる。
    let slope = |at: usize| heard[at + 1][0] - heard[at][0];
    for at in 1_000..heard.len() - 2 {
        let kink = (slope(at) - slope(at - 1))
            .abs()
            .min((slope(at) - slope(at + 1)).abs());
        prop_assert!(
            slope(at).abs() < steepest && kink < 0.04,
            "{} ({}) at {}",
            slope(at),
            kink,
            at
        );
    }
    let mut plain = sound[sound.len() - 1_500..].to_vec();
    let mut fresh = Rig::new(RATE);
    shape.arrange(&mut fresh);
    fresh.process(&mut plain);
    let ends = heard[heard.len() - 500..].iter().zip(&plain[1_000..]);
    for (heard, plain) in ends {
        prop_assert!(
            (heard[0] - plain[0]).abs() < 1e-9,
            "{:?} / {:?}",
            heard,
            plain
        );
    }
    Ok(())
}

/// 音の出る変え方を、間合いを選んで。
#[test]
fn every_kind_of_change_goes_without_a_step() {
    let slow = |place, at| Deed::Insert(place, at, DeviceKind::Limiter);
    let scripts = [
        vec![slow(1, 0)],
        vec![slow(2, 0), slow(2, 0)],
        vec![Deed::Move(0, 2, 0)],
        vec![Deed::Move(2, 1, 0)],
        vec![Deed::RemoveSlowest],
        vec![Deed::RemoveLane(1)],
        vec![Deed::AddLane(0, 1.0)],
        vec![Deed::Ungroup],
        vec![Deed::Ungroup, Deed::AddLane(0, 0.5), Deed::AddLane(1, 1.0)],
    ];
    for script in &scripts {
        for gap in [1, 40, 73, 180, 300] {
            // すぐに戻す変え方も、待つあいだの 2 度めも。
            let back = [(script.clone(), gap), (vec![Deed::RemoveSlowest], gap)];
            goes_without_a_step(&back[..1]).expect("no step");
            goes_without_a_step(&back).expect("no step");
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// デバイスも道も、どう出し入れしても、続けて変えても、待っているあいだに変えても、音は飛ばない。
    #[test]
    fn no_change_of_the_shape_steps(
        plans in prop::collection::vec(
            (prop::collection::vec(deed(), 1..4), prop_oneof![1usize..64, 64usize..500]), 1..12),
    ) {
        goes_without_a_step(&plans)?;
    }

    /// 音の出るデバイスでも: 新しい並びが音で満ちるまでは、変えなかったときと 1 ビットも違わない。
    #[test]
    fn the_old_shape_sounds_on_until_the_new_one_is_full(
        old in effects(),
        new in effects(),
        cuts in prop::collection::vec(0usize..8, 6..8),
        gains in prop::collection::vec(0.0f32..2.0, 8),
        kept in 0usize..4,
        seed in any::<u64>(),
    ) {
        let shape = |effects: &[DevicePlan], cuts: &[usize], gains: &[f32]| {
            (split(effects.len(), cuts, gains), effects.to_vec())
        };
        // はじめのいくつかは、続けているデバイス。残りは、別のもの。
        let new: Vec<_> = (0..).zip(new).map(|(at, own)| match old.get(at) {
            Some(old) if at < kept => *old,
            _ => DevicePlan { id: super::super::tests::id(100 + at as u64), ..own },
        }).collect();
        let (first, second) = (shape(&old, &cuts[..3], &gains[..4]), shape(&new, &cuts[3..], &gains[4..]));
        prop_assume!(second.0 != LayoutPlan::SERIAL && first.1 != second.1);
        let sound = both(&noise(seed, 3_000));
        let render = |changes: bool| {
            let mut rig = Rig::new(RATE);
            let mut heard = sound.clone();
            let (before, after) = heard.split_at_mut(1_000);
            rig.arrange(first.0.clone(), &first.1);
            rig.process(before);
            if changes {
                rig.arrange(second.0.clone(), &second.1);
            }
            rig.process(after);
            heard
        };
        // 本体の足し算 (`arrivals`) は使わない。
        let mut own = new.iter().map(|own| late(own.settings.kind()) as usize);
        let rack = &second.0.racks[0];
        let before: usize = own.by_ref().take(rack.at).sum();
        let lanes = rack.lanes.iter().map(|lane| own.by_ref().take(lane.devices).sum::<usize>());
        let slowest = lanes.max().expect("a lane");
        let leaves = before + slowest + own.sum::<usize>();
        // 新しい末尾にいるリミッターは、前の並びの音にも、天井を効かせ始める。
        let tail = second.0.racks[0].end();
        let holds = new[tail..].iter().any(|own| own.settings.kind() == DeviceKind::Limiter);
        prop_assume!(!holds);
        let (changed, still) = (render(true), render(false));
        prop_assert_eq!(bits(&changed[..1_000 + leaves]), bits(&still[..1_000 + leaves]));
    }

    /// 響いているチェーンの形を変えても、余韻は、聞こえる音を残して終わらない。
    #[test]
    fn a_tail_goes_on_through_a_change_of_the_shape(
        effects in effects(),
        cuts in prop::collection::vec(0usize..8, 6..8),
        gains in prop::collection::vec(0.0f32..2.0, 8),
        frames in 1usize..900,
        rung in 0usize..300,
        size in 1usize..200,
        seed in any::<u64>(),
    ) {
        let played = |ring: bool| {
            let mut rig = Rig::new(RATE);
            rig.arrange(split(effects.len(), &cuts[..3], &gains[..4]), &effects);
            rig.process(&mut both(&noise(seed, frames)));
            let mut heard = vec![[0.0; 2]; rung];
            if ring {
                let lived = rig.ring(&mut heard);
                prop_assume!(lived == rung);
            } else {
                rig.process(&mut heard);
            }
            rig.arrange(split(effects.len(), &cuts[3..], &gains[4..]), &effects);
            Ok(rig)
        };
        let mut whole = vec![[0.0; 2]; 12_000];
        played(false)?.process(&mut whole);
        let mut heard = vec![[0.0; 2]; 12_000];
        let mut rig = played(true)?;
        let mut lived = 0;
        for block in heard.chunks_mut(size) {
            // 計画が届くと、エンジンは `wake` しない。
            let frames = rig.ring(block);
            lived += frames;
            if frames < block.len() {
                break;
            }
        }
        for (at, (heard, whole)) in heard.iter().zip(&whole).enumerate() {
            prop_assert!((heard[0] - whole[0]).abs() < 4.0 * INAUDIBLE, "frame {}: {:?} / {:?}", at, heard, whole);
        }
        prop_assert!(lived <= heard.len());
    }
}

/// どの種類のデバイスも、鳴らしたまま道に入れて出しても、状態は続く: 動かさなかったのと同じ音になる。
#[test]
fn a_device_goes_on_sounding_in_and_out_of_a_lane() {
    for (kind, param, value) in [
        (DeviceKind::Drive, ParamId::DriveDb, 12.0),
        (DeviceKind::Crush, ParamId::CrushRateHz, 5_000.0),
        (DeviceKind::Filter, ParamId::CutoffHz, 300.0),
        (DeviceKind::Gain, ParamId::GainDb, -3.0),
        (DeviceKind::Eq, ParamId::EqBell1Db, 12.0),
        (DeviceKind::Saturator, ParamId::SatDriveDb, 12.0),
        (DeviceKind::Delay, ParamId::DelayMix, 0.5),
        (DeviceKind::Reverb, ParamId::ReverbMix, 0.5),
        (DeviceKind::Chorus, ParamId::ChorusMix, 0.5),
        (DeviceKind::Compressor, ParamId::CompThresholdDb, -30.0),
        (DeviceKind::Limiter, ParamId::LimCeilingDb, -12.0),
    ] {
        let own = [device(1, kind, &[(param, value)])];
        let render = |changes: bool| {
            let mut rig = Rig::new(RATE);
            let mut heard = both(&noise(3, 24_000));
            heard[16_000..].fill([0.0; 2]);
            let racked = LayoutPlan::rack(0, &[(0, 0.0), (1, 1.0)]);
            for (at, part) in heard.chunks_mut(6_000).enumerate() {
                let layout = if changes && at % 2 == 1 {
                    racked.clone()
                } else {
                    LayoutPlan::SERIAL
                };
                rig.arrange(layout, &own);
                rig.process(part);
            }
            heard
        };
        let (moved, still) = (render(true), render(false));
        for (at, (moved, still)) in moved.iter().zip(&still).enumerate() {
            assert!(
                (moved[0] - still[0]).abs() < 1e-9,
                "{kind:?} at {at}: {moved:?} / {still:?}"
            );
        }
    }
}

/// 道の中のリミッターが収めるのは、自分の道だけ: つなぎのあいだも、前の並びの音を絞らない。最後の合流より後ろなら、絞る。
#[test]
fn only_a_limiter_after_the_last_join_holds_the_old_sound() {
    let limiter = device(1, DeviceKind::Limiter, &[(ParamId::LimCeilingDb, -20.0)]);
    let loudest = |lanes: &[(usize, f32)]| {
        let mut rig = Rig::new(RATE);
        rig.settle(&[]);
        rig.process(&mut vec![[1.0; 2]; 500]);
        rig.arrange(LayoutPlan::rack(0, lanes), &[limiter]);
        // 72 フレーム待って、5 ms つなぐ。リミッターは、どちらでも 5 ms かけて効き始める。
        let mut heard = vec![[1.0; 2]; 72 + SWITCH];
        rig.process(&mut heard);
        let waits = heard[..72].iter().map(|x| x[0]).fold(1.0, f64::min);
        (
            waits,
            heard[SWITCH + 1..].iter().map(|x| x[0]).fold(0.0, f64::max),
        )
    };
    let (waits, _) = loudest(&[(1, 1.0), (0, 1.0)]);
    assert!(waits >= 1.0, "{waits}");
    let (waits, held) = loudest(&[(0, 0.5), (0, 0.5)]);
    assert!(waits < 0.9 && held <= 0.1 + 1e-12, "{waits} {held}");
}

/// 並びも、道の遅れも同じまま、デバイスが隣の道へ移っても、つなぐ。
#[test]
fn a_device_that_crosses_to_the_next_lane_is_a_new_shape() {
    let own = [device(1, DeviceKind::Gain, &[(ParamId::GainDb, -20.0)])];
    let mut rig = Rig::new(RATE);
    rig.arrange(LayoutPlan::rack(0, &[(1, 1.0), (0, 0.5)]), &own);
    let mut heard = vec![[1.0; 2]; 1_000];
    let (before, after) = heard.split_at_mut(500);
    rig.process(before);
    rig.arrange(LayoutPlan::rack(0, &[(0, 1.0), (1, 0.5)]), &own);
    rig.process(after);
    let (from, to) = (0.1 + 0.5, 1.0 + 0.05);
    let ends = |frame: Frame, sum: f64| (frame[0] - sum).abs() < 1e-9;
    assert!(ends(heard[499], from) && ends(heard[999], to));
    for (at, pair) in heard.windows(2).enumerate() {
        let step = (pair[1][0] - pair[0][0]).abs();
        assert!(step < 1.01 * (to - from) / SWITCH as f64, "{step} at {at}");
    }
}

/// 前の並びがまだ鳴っているあいだは、いまの並びが空でも、休んでいることにしない。
#[test]
fn a_chain_is_not_at_rest_while_the_old_shape_still_sounds() {
    let mut rig = Rig::new(RATE);
    let own = [idle(1, DeviceKind::Saturator)];
    rig.arrange(LayoutPlan::rack(0, &[(1, 1.0), (0, 1.0)]), &own);
    rig.process(&mut [[1.0; 2]; 64]);
    rig.arrange(LayoutPlan::SERIAL, &[]);
    assert!(!rig.chain.is_at_rest());
    rig.process(&mut [[0.0; 2]; 2 * SWITCH]);
    assert!(rig.chain.is_at_rest());
}

/// 音の大きさも遅れも変えない変更。相手は、いちばん遅い道 (触らない) のほかの道。
#[derive(Debug, Clone, Copy)]
enum Quiet {
    Insert(usize, usize, DeviceKind),
    Remove(usize, usize),
    Move(usize, usize, usize, usize),
    /// ミュートした空の道を足す・ミュートした道を中身ごと消す。
    AddLane(usize),
    RemoveLane(usize),
}

fn quiet() -> impl Strategy<Value = Quiet> {
    let kinds = [DeviceKind::Saturator, DeviceKind::Limiter, DeviceKind::Gain];
    prop_oneof![
        3 => (0usize..3, 0usize..4, prop::sample::select(kinds.to_vec()))
            .prop_map(|(lane, at, kind)| Quiet::Insert(lane, at, kind)),
        1 => (0usize..3, 0usize..4).prop_map(|(lane, at)| Quiet::Remove(lane, at)),
        2 => (0usize..3, 0usize..4, 0usize..3, 0usize..4)
            .prop_map(|(from, at, to, place)| Quiet::Move(from, at, to, place)),
        2 => (0usize..4).prop_map(Quiet::AddLane),
        1 => (0usize..3).prop_map(Quiet::RemoveLane),
    ]
}

/// 遅れの違う道が 1 つあれば、ほかの道に何を出し入れしても、`sound` は、変えなかったときと同じに出る。`own` は、触らない道の次の道に
/// 初めからいるデバイス。
fn stays_the_same(
    sound: &[Frame],
    own: &[DevicePlan],
    after: DevicePlan,
    plans: &[(Vec<Quiet>, usize)],
) -> Result<(), TestCaseError> {
    let slowest = (1..4).map(|number| idle(number, DeviceKind::Limiter));
    let mut shape = Shape {
        before: Vec::new(),
        lanes: vec![(slowest.collect(), 0.25), (own.to_vec(), 0.75)],
        after: vec![after],
    };
    let mut next = 100;
    let (mut rig, mut still) = (Rig::new(RATE), Rig::new(RATE));
    let (mut heard, mut expected) = (sound.to_vec(), sound.to_vec());
    shape.arrange(&mut still);
    still.process(&mut expected);
    shape.arrange(&mut rig);
    let (now, mut rest) = heard.split_at_mut(4_000);
    rig.process(now);
    for (deeds, frames) in plans {
        for deed in deeds {
            // いちばん遅い道 (3 × 72) を、追い越さない。
            let count = shape.lanes.len();
            let free = |shape: &Shape, lane: usize| shape.lanes[lane].0.len() < 3;
            let lane = |lane: usize| 1 + lane % (count - 1);
            match *deed {
                Quiet::Insert(to, at, kind) if free(&shape, lane(to)) => {
                    let place = &mut shape.lanes[lane(to)].0;
                    place.insert(at % (place.len() + 1), idle(next, kind));
                    next += 1;
                }
                Quiet::Remove(from, at) => {
                    let place = &mut shape.lanes[lane(from)].0;
                    let at = at % place.len().max(1);
                    if place.get(at).is_some_and(|own| own.bypassed) {
                        place.remove(at);
                    }
                }
                Quiet::Move(from, at, to, place) if free(&shape, lane(to)) => {
                    let own = &mut shape.lanes[lane(from)].0;
                    let at = at % own.len().max(1);
                    if at < own.len() {
                        let own = own.remove(at);
                        let to = &mut shape.lanes[lane(to)].0;
                        to.insert(place % (to.len() + 1), own);
                    }
                }
                Quiet::AddLane(at) if count < 4 => {
                    shape.lanes.insert(2 + at % (count - 1), (Vec::new(), 0.0));
                }
                Quiet::RemoveLane(at) if count > 2 => {
                    let at = 2 + at % (count - 2);
                    if shape.lanes[at].0.iter().all(|own| own.bypassed) {
                        shape.lanes.remove(at);
                    }
                }
                _ => {}
            }
        }
        shape.arrange(&mut rig);
        let (now, later) = rest.split_at_mut((*frames).min(rest.len()));
        rig.process(now);
        rest = later;
    }
    rig.process(rest);
    for (at, (heard, expected)) in heard.iter().zip(&expected).enumerate() {
        prop_assert!(
            (heard[0] - expected[0]).abs() < 1e-9,
            "{}: {:?} / {:?}",
            at,
            heard,
            expected
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    /// 遅れも大きさも変えない変更は、聞こえない: どのサンプルも、もとの場所に 1 度だけ、もとの大きさで着く。
    #[test]
    fn a_change_that_adds_nothing_is_not_heard(
        plans in prop::collection::vec((prop::collection::vec(quiet(), 1..4), 64usize..500), 1..7),
        seed in any::<u64>(),
    ) {
        stays_the_same(&both(&noise(seed, 8_000)), &[], idle(50, DeviceKind::Gain), &plans)?;
    }

    /// 覚えのあるデバイスが道から道へ移っても、鳴っている音の途中で、なかった無音を聞かない。どれだけ続けて変えても。
    #[test]
    fn a_device_that_remembers_hears_no_gap(
        plans in prop::collection::vec(
            (prop::collection::vec(quiet(), 1..4), prop_oneof![1usize..64, 64usize..500]), 1..12),
    ) {
        let own = [lowpass(51, 50.0), idle(52, DeviceKind::Saturator)];
        let sound = vec![[0.5; 2]; 8_000];
        stays_the_same(&sound, &own, lowpass(50, 50.0), &plans)?;
    }
}

/// 覚えていられる並びの数より多く、続けて変えても、まだ聞こえている並びを切り落とさない。並列でも、1 列でも。
#[test]
fn an_order_that_is_heard_is_never_cut_off() {
    let quiet = idle(1, DeviceKind::Gain);
    let loud = device(1, DeviceKind::Drive, &[(ParamId::DriveDb, 12.0)]);
    let soft = device(2, DeviceKind::Gain, &[(ParamId::GainDb, -12.0)]);
    let lanes = |lanes| LayoutPlan::rack(0, lanes);
    let serial = LayoutPlan::SERIAL;
    for gap in [1, 8, 32, 63] {
        for (first, others) in [
            (
                (lanes(&[(1, 1.0), (0, 0.0)]), vec![quiet]),
                [
                    (lanes(&[(0, 0.0), (1, 0.0)]), vec![quiet]),
                    (lanes(&[(1, 0.0), (0, 0.0)]), vec![quiet]),
                ],
            ),
            (
                (serial.clone(), vec![loud, soft]),
                [
                    (serial.clone(), vec![soft, loud]),
                    (serial.clone(), vec![loud, soft]),
                ],
            ),
        ] {
            let mut rig = Rig::new(RATE);
            let mut heard = vec![[1.0; 2]; 3_000];
            let (before, after) = heard.split_at_mut(500);
            rig.arrange(first.0, &first.1);
            rig.process(before);
            for at in 0..12 {
                let (layout, effects) = &others[at % 2];
                rig.arrange(layout.clone(), effects);
                rig.process(&mut after[at * gap..(at + 1) * gap]);
            }
            rig.process(&mut after[12 * gap..]);
            // 置き場が空くのを待っても、2 度つなぐあいだには終わる。
            let settled = heard[500 + 12 * gap + 2 * SWITCH + 5..].windows(2);
            assert!(settled.into_iter().all(|pair| pair[0] == pair[1]), "{gap}");
            for (at, pair) in heard.windows(2).enumerate() {
                let step = (pair[1][0] - pair[0][0]).abs();
                assert!(step < 0.03, "{step} at {at}, every {gap} frames");
            }
        }
    }
}

/// 道の音量は、1 本だけの道が 1 倍から離れるときも、待たずに動く。
#[test]
fn a_single_lane_at_unity_closes_like_any_other() {
    let mut rig = Rig::new(RATE);
    let own = [idle(1, DeviceKind::Limiter)];
    rig.arrange(LayoutPlan::rack(0, &[(1, 1.0)]), &own);
    rig.process(&mut [[1.0; 2]; 500]);
    rig.arrange(LayoutPlan::rack(0, &[(1, 0.0)]), &own);
    let mut heard = [[1.0; 2]; SWITCH];
    rig.process(&mut heard);
    assert!(heard[SWITCH / 2][0] > 0.4);
    assert_eq!(heard[SWITCH - 1], [0.0; 2]);
}

/// 前にもあとにもない大きさを、途中で出さない: 打ち消し合う 2 つのデバイスを、いちどに挿す。
#[test]
fn devices_that_cancel_come_in_together() {
    let gain = |number, db| device(number, DeviceKind::Gain, &[(ParamId::GainDb, db)]);
    let own = idle(1, DeviceKind::Gain);
    let mut rig = Rig::new(RATE);
    rig.arrange(LayoutPlan::rack(0, &[(1, 1.0), (0, 0.0)]), &[own]);
    rig.process(&mut [[0.5; 2]; 500]);
    let both = [own, gain(2, 20.0), gain(3, -20.0)];
    rig.arrange(LayoutPlan::rack(0, &[(3, 1.0), (0, 0.0)]), &both);
    let mut heard = [[0.5; 2]; 500];
    rig.process(&mut heard);
    for (at, heard) in heard.iter().enumerate() {
        assert!((heard[0] - 0.5).abs() < 1e-6, "{heard:?} at {at}");
    }
}

/// いくつ重なっても、末尾のリミッターの天井を超えない。
#[test]
fn many_orders_at_once_stay_under_the_ceiling() {
    let loud = device(1, DeviceKind::Drive, &[(ParamId::DriveDb, 12.0)]);
    let soft = device(2, DeviceKind::Gain, &[(ParamId::GainDb, -12.0)]);
    let last = device(3, DeviceKind::Limiter, &[(ParamId::LimCeilingDb, -15.0)]);
    let most = 10f64.powf(-15.0 / 20.0) + 1e-9;
    for gap in [1, 5, 8, 20, 32, 63] {
        let mut rig = Rig::new(RATE);
        let mut heard = both(&noise(gap as u64, 4_000));
        rig.settle(&[loud, soft, last]);
        for (at, part) in heard.chunks_mut(gap).enumerate() {
            if at * gap > 1_000 {
                let swapped = [[soft, loud, last], [loud, soft, last]];
                rig.settle(&swapped[at % 2]);
            }
            rig.process(part);
        }
        for (at, heard) in heard.iter().enumerate() {
            assert!(heard[0].abs() <= most, "{heard:?} at {at}, every {gap}");
        }
    }
}

/// 音と同じ拍子で変え続けても、どの並びの音よりも大きくならない。
#[test]
fn changes_in_time_with_the_sound_do_not_add_up() {
    let own = [idle(1, DeviceKind::Gain)];
    let open = LayoutPlan::rack(0, &[(1, 1.0), (0, 0.0)]);
    let shut = LayoutPlan::rack(0, &[(0, 0.0), (1, 0.0)]);
    for gap in [4, 8, 16] {
        let mut rig = Rig::new(RATE);
        rig.arrange(open.clone(), &own);
        rig.process(&mut [[0.0; 2]; 1_000]);
        for change in 1..=48 {
            let next = if change % 2 == 0 { &open } else { &shut };
            rig.arrange(next.clone(), &own);
            let wave = |at: usize| (std::f64::consts::PI * at as f64 / gap as f64).cos();
            let start = (change - 1) * gap;
            let mut heard: Vec<_> = (0..gap).map(|at| [0.5 * wave(start + at); 2]).collect();
            rig.process(&mut heard);
            assert!(
                heard.iter().all(|heard| heard[0].abs() <= 0.5),
                "{change}, {gap}"
            );
        }
        let mut tail = [[0.0; 2]; 500];
        rig.ring(&mut tail);
        assert!(tail.iter().all(|tail| tail[0] == 0.0));
    }
}

/// 線を写すのは、入口に来る音が前と同じときだけ。写せなければ、溜まるまでは何も知らない。
#[test]
fn a_line_is_copied_only_behind_the_same_sound() {
    let [front, slow, other, new] = [1, 2, 3, 4].map(|number| idle(number, DeviceKind::Limiter));
    let two = |at, lanes: &[(usize, f32)]| {
        LayoutPlan::new(vec![rack(at, lanes), rack(at + 1, &[(1, 1.0), (0, 1.0)])])
    };
    let (plain, muted) = ([(1, 1.0), (0, 1.0)], [(1, 1.0), (0, 1.0), (0, 0.0)]);
    for (layout, effects, copied) in [
        (two(1, &muted), vec![front, slow, other], [true, false]),
        (two(1, &plain), vec![new, slow, other], [false, false]),
        (two(0, &plain), vec![slow, other], [false, false]),
        (two(1, &plain), vec![front, other, slow], [true, false]),
        (two(1, &plain), vec![front, slow, new], [true, true]),
    ] {
        let mut rig = Rig::new(RATE);
        rig.arrange(two(1, &plain), &[front, slow, other]);
        rig.process(&mut [[1.0; 2]; 500]);
        rig.arrange(layout, &effects);
        let racks = rig.chain.layout.racks.iter();
        let known: Vec<_> = racks.map(|rack| rack.unknown().is_none()).collect();
        assert_eq!(known, copied, "{effects:?}");
    }
}

/// 並びごと入ったデバイスを、履歴が溜まる前に抜いても、待つ長さを延ばしても、溜まっていないところは聞かない (聞けば、デバッグの検査が
/// 止める)。
#[test]
fn a_device_that_came_with_an_order_is_not_heard_before_it_is_full() {
    let [first, second] = [1, 2].map(|number| idle(number, DeviceKind::Gain));
    let slow = device(3, DeviceKind::Limiter, &[(ParamId::LimCeilingDb, -20.0)]);
    let slower = DevicePlan { delay: 200, ..slow };
    for next in [vec![second, first], vec![second, first, slower]] {
        let mut rig = Rig::new(RATE);
        rig.arrange(LayoutPlan::rack(0, &[(1, 1.0), (0, 0.0)]), &[second, first]);
        rig.process(&mut [[0.5; 2]; 500]);
        rig.arrange(LayoutPlan::SERIAL, &[second, first, slow]);
        rig.process(&mut [[0.5; 2]; 1]);
        rig.settle(&next);
        let mut heard = [[0.5; 2]; 1_000];
        rig.process(&mut heard);
        assert!(heard
            .windows(2)
            .all(|pair| (pair[1][0] - pair[0][0]).abs() < 0.01));
    }
}

/// 並びごとつなぐとき、新しい並びのデバイスは、入りきって、値も新しい遅れのところで読み始める。天井をそろえているリミッターだけは、
/// 聞こえている前の並びのまま動く。
#[test]
fn a_new_order_starts_complete() {
    let gain = |number| idle(number, DeviceKind::Gain);
    let slow = idle(3, DeviceKind::Limiter);
    let last = device(4, DeviceKind::Limiter, &[]);
    let mut rig = Rig::new(RATE);
    rig.settle(&[gain(1), gain(2), last]);
    rig.process(&mut [[0.5; 2]; 1_000]);
    // デバイスごとに入る途中で、並びが変わる。
    rig.settle(&[gain(1), gain(2), slow, last]);
    rig.process(&mut [[0.5; 2]; 100]);
    let split = LayoutPlan::rack(1, &[(1, 1.0), (1, 0.0)]);
    rig.arrange(split, &[slow, gain(2), gain(1), last]);
    let late = late(DeviceKind::Limiter);
    for slot in &rig.chain.slots {
        assert_eq!(slot.presence.current(), 1.0);
        let placed = slot.readings[0] == Reading::at(slot.late);
        assert_eq!(placed, !slot.grip.is_kept());
    }
    for slot in &rig.chain.slots[1..3] {
        assert_eq!(
            (slot.readings[0].now(), slot.footing),
            (late, Footing::Placed)
        );
    }
    assert!(rig.chain.slots[3].grip.is_kept());
}

/// ブロックの切り方で、変えているあいだの音も変わらない。
#[test]
fn the_blocks_do_not_matter_while_a_line_fills() {
    // うしろの遅れのぶん、つなぎ始めるのは、線が溜まったあと。
    let own = [1, 2, 3].map(|number| idle(number, DeviceKind::Limiter));
    let own = [lowpass(4, 50.0), own[0], own[1], own[2]];
    let render = |block: usize| {
        let mut rig = Rig::new(RATE);
        let mut heard = both(&noise(3, 1_000));
        rig.arrange(LayoutPlan::SERIAL, &own);
        rig.process(&mut heard[..500]);
        rig.arrange(LayoutPlan::rack(0, &[(1, 1.0), (1, 0.5)]), &own);
        for part in heard[500..].chunks_mut(block) {
            rig.process(part);
        }
        bits(&heard)
    };
    assert!(render(1) == render(500) && render(7) == render(500));
}

/// 置き場が埋まって待たされている並びを置き換えても、覚える音は飛ばない: やまびこにも、響きにも、揺れる声にも、あとから
/// 段が出ない。
#[test]
fn a_replaced_order_leaves_no_step_in_what_is_remembered() {
    let delay = |feedback| {
        let values = [(ParamId::DelayMix, 1.0), (ParamId::DelayFeedback, feedback)];
        DevicePlan {
            beat: 4_800.0,
            ..device(9, DeviceKind::Delay, &values)
        }
    };
    let reverb = device(9, DeviceKind::Reverb, &[(ParamId::ReverbMix, 1.0)]);
    let quiet = device(2, DeviceKind::Gain, &[(ParamId::GainDb, -24.0)]);
    // ゲインを、音の通る道と、ミュートした道のあいだで動かす。
    let [soft, open] = [[(1, 1.0), (0, 0.0)], [(0, 1.0), (1, 0.0)]];
    let orders = [soft, open].map(|lanes| LayoutPlan::rack(0, &lanes));
    // 5 回めの並びだけは、間に遅れ (288 フレーム) がある: 置き場が空いても、まだ待っている。
    let slow = [3, 4, 5, 6].map(|number| idle(number, DeviceKind::Limiter));
    let worst = |echo: DevicePlan, changes: &[usize], late: bool| {
        let mut rig = Rig::new(RATE);
        let mut heard = vec![[0.5; 2]; 60_000];
        rig.arrange(orders[0].clone(), &[quiet, echo]);
        let mut done = 0;
        for (index, at) in changes.iter().enumerate() {
            rig.process(&mut heard[done..40_000 + at]);
            done = 40_000 + at;
            let mut own = vec![quiet, echo];
            if late && index == 4 {
                own.splice(1..1, slow);
            }
            rig.arrange(orders[(index + 1) % 2].clone(), &own);
        }
        rig.process(&mut heard[done..]);
        let steps = heard[39_999..].windows(2);
        let steps = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
        steps.fold(0.0, f64::max)
    };
    let often: Vec<_> = (0..41).map(|at| at * 50).collect();
    for (echo, most) in [
        (delay(0.0), 0.005),
        (delay(0.6), 0.005),
        (reverb, 0.002),
        (chorus(9), 0.005),
    ] {
        let found = [
            worst(echo, &[0, 4, 8, 12, 16], false),
            worst(echo, &[0, 4, 8, 12, 16, 235], false),
            worst(echo, &[0, 4, 8, 12, 16, 300], true),
            worst(echo, &often, false),
        ];
        assert!(found.iter().all(|found| *found < most), "{found:?}");
    }
}

/// 声だけを出すコーラス。
fn chorus(number: u64) -> DevicePlan {
    let wet = [(ParamId::ChorusMix, 1.0), (ParamId::ChorusDryBelowHz, 0.0)];
    device(number, DeviceKind::Chorus, &wet)
}

/// `sound` を、`changes` (フレームと、そこからの形) のとおりに鳴らす。
fn play(sound: &[Frame], changes: &[(usize, LayoutPlan, Vec<DevicePlan>)]) -> Vec<Frame> {
    let mut rig = Rig::new(RATE);
    let mut heard = sound.to_vec();
    let ends = changes.iter().skip(1).map(|(at, ..)| *at);
    for ((at, layout, own), end) in changes.iter().zip(ends.chain([sound.len()])) {
        rig.arrange(layout.clone(), own);
        rig.process(&mut heard[*at..end]);
    }
    heard
}

/// コーラスは、聞こえないところ (ミュートした道、待たされている並び) でも音を聞いている: 元の音に戻って溜め直したりせず、ずっと聞こえていた
/// ときと同じ声になる。
#[test]
fn a_chorus_has_heard_what_passed_while_it_was_not_heard() {
    let sound = both(&noise(5, 20_000));
    let lanes = |lanes: &[(usize, f32)]| LayoutPlan::rack(0, lanes);
    let same = |a: &[Frame], b: &[Frame]| {
        let far = a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).abs());
        far.fold(0.0, f64::max) < 1e-9
    };
    let own = vec![chorus(9)];
    let still = play(&sound, &[(0, LayoutPlan::SERIAL, own.clone())]);

    // ミュートした道から。
    let shapes = [[(1, 0.0), (0, 1.0)], [(1, 1.0), (0, 0.0)]].map(|own| lanes(&own));
    let opened = [
        (0, shapes[0].clone(), own.clone()),
        (5_000, shapes[1].clone(), own.clone()),
    ];
    let opened = play(&sound, &opened);
    assert!(same(&opened[..5_000], &sound[..5_000]));
    assert!(same(&opened[5_000 + SWITCH..], &still[5_000 + SWITCH..]));

    // 道の中とラックの後ろで、形だけを続けて変える。置き場が埋まっても、いつも同じ声。
    let quiet = idle(2, DeviceKind::Gain);
    let inside = [lanes(&[(1, 1.0), (0, 0.0)]), lanes(&[(0, 0.0), (1, 1.0)])];
    let behind = inside.clone();
    for gap in [1, 4, 50, 500] {
        for (shapes, own) in [
            (&inside, vec![chorus(9)]),
            (&behind, vec![quiet, chorus(9)]),
        ] {
            let mut changes = vec![(0, LayoutPlan::SERIAL, own.clone())];
            changes.extend((0..20).map(|at| {
                let layout = shapes[at % 2].clone();
                (5_000 + at * gap, layout, own.clone())
            }));
            assert!(same(&play(&sound, &changes), &still), "every {gap} frames");
        }
    }

    // 並びと一緒に挿したものは、聞こえる前に並びが置き換わっても、挿したときから聞いている。
    let slow = idle(3, DeviceKind::Limiter);
    let once = [
        (0, lanes(&[(1, 1.0), (0, 0.0)]), vec![slow]),
        (5_000, lanes(&[(1, 1.0), (0, 0.0)]), vec![slow, chorus(9)]),
    ];
    let twice = [
        once[0].clone(),
        once[1].clone(),
        (5_040, lanes(&[(0, 0.0), (1, 1.0)]), vec![slow, chorus(9)]),
    ];
    let (once, twice) = (play(&sound, &once), play(&sound, &twice));
    // 溜まるまでは元の音で、溜まったら声。
    assert!(same(&once[5_600..6_000], &sound[5_600 - 72..6_000 - 72]));
    assert!(same(&once[7_000..], &twice[7_000..]));
    assert!(!same(&once[7_000..8_000], &sound[7_000 - 72..8_000 - 72]));
}

/// 道の線が溜まるまでは、来る音の時刻が違う。溜まって時刻が合うところの飛びを、並びと一緒に挿したコーラスの声は聞かせない。
#[test]
fn a_new_chorus_does_not_repeat_the_jump_of_a_filling_line() {
    let sound = hum(12_000);
    for count in [1, 4, 8] {
        let slow = (20..20 + count as u64).map(|number| idle(number, DeviceKind::Limiter));
        let own = slow.chain([chorus(9)]).collect();
        let racked = LayoutPlan::rack(0, &[(count, 0.0), (1, 1.0)]);
        let changes = [(0, LayoutPlan::SERIAL, vec![]), (8_000, racked, own)];
        let heard = play(&sound, &changes);
        let steps = heard.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs());
        let most = steps.fold(0.0, f64::max);
        assert!(most < 0.03, "{count}: {most}");
    }
}

/// 並びが聞こえ始めるのを待つあいだに、鍵を待つ長さが延びても (#252)、一緒に挿したコーラスは飛びをくり返さない: 延びた遅れは、
/// 飛ばずにつながって、コーラスに届く。
#[test]
fn a_delay_that_grows_under_a_new_chorus_is_not_repeated_as_a_jump() {
    let sound = hum(16_000);
    let racked = LayoutPlan::rack(0, &[(1, 0.0), (1, 1.0)]);
    for (gap, delay) in [(1, 900), (40, 900), (40, 300), (70, 600)] {
        let slow = |delay| DevicePlan {
            delay,
            ..idle(20, DeviceKind::Compressor)
        };
        let changes = [
            (0, LayoutPlan::SERIAL, vec![]),
            (8_000, racked.clone(), vec![slow(100), chorus(9)]),
            (8_000 + gap, racked.clone(), vec![slow(delay), chorus(9)]),
        ];
        let heard = play(&sound, &changes);
        let steps = heard.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs());
        let most = steps.fold(0.0, f64::max);
        assert!(most < 0.03, "{delay} after {gap}: {most}");
    }
}

/// 余韻の途中に、並びと一緒に挿したコーラスには、無音しか来ていない: 次の音の頭を、元の音のまま出さない。1 列に挿したときと同じ。
#[test]
fn a_chorus_that_came_in_during_a_tail_does_not_start_dry() {
    let echo = DevicePlan {
        beat: 4_800.0,
        ..device(1, DeviceKind::Delay, &[(ParamId::DelayMix, 1.0)])
    };
    let render = |layout: LayoutPlan| {
        let mut rig = Rig::new(RATE);
        rig.settle(&[echo]);
        rig.process(&mut both(&noise(8, 2_000)));
        assert_eq!(rig.ring(&mut [[0.0; 2]; 500]), 500);
        rig.arrange(layout, &[chorus(9), echo]);
        assert_eq!(rig.ring(&mut [[0.0; 2]; 500]), 500);
        rig.chain.wake(0);
        let mut heard = both(&noise(9, 8_000));
        rig.process(&mut heard);
        heard
    };
    let racked = render(LayoutPlan::rack(0, &[(1, 1.0), (0, 0.0)]));
    for (at, (racked, serial)) in racked.iter().zip(render(LayoutPlan::SERIAL)).enumerate() {
        assert!(
            (racked[0] - serial[0]).abs() < 1e-9,
            "{at}: {racked:?} / {serial:?}"
        );
    }
}
