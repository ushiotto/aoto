//! チェーンのテストと、ほかのファイルのテストも使う [`Rig`]。

use aoto_core::{
    DeviceId, DeviceKind, DeviceSettings, Distortion, Filter, Host, ParamId, ParamValue,
    SampleRate, TrackId,
};
use proptest::prelude::*;

use super::{
    latency, Around, Chain, DevicePlan, DeviceSlot, Frame, LayoutPlan, Smoothed, Tables, Tanks,
    MAX_EFFECTS,
};
use crate::broken::Broken;

/// エンジンがするように、並びが変わったら置き場を替えながら、音を通すもの。
pub(super) struct Rig {
    pub(super) chain: Chain,
    effects: Vec<DevicePlan>,
    /// 次からの計画の、並列のところ。
    pub(super) layout: LayoutPlan,
    /// いまの計画の、並列のところ。
    laid: LayoutPlan,
    tables: Tables,
    pub(super) broken: Broken,
    tanks: Tanks,
    rate: SampleRate,
}

/// ID は `aoto-core` の外では作れないので、ファイルと同じ入口 (JSON) から読む。
pub(super) fn id<T: serde::de::DeserializeOwned>(id: u64) -> T {
    serde_json::from_value(id.into()).expect("id")
}

/// 鍵のトラックのないところ。
const fn silent<'a>(tables: &'a Tables, broken: &'a Broken) -> Around<'a> {
    Around {
        tables,
        broken,
        cues: &[],
        at: 0,
        drive: None,
        sides: None,
    }
}

impl Rig {
    pub(super) fn new(rate: u32) -> Self {
        let rate = SampleRate::clamped(rate);
        Self {
            chain: Chain::new(
                Host::Track(id::<TrackId>(1)),
                (&[], &LayoutPlan::SERIAL),
                &[],
                &[],
                &mut Tanks::default(),
                rate,
            ),
            effects: Vec::new(),
            layout: LayoutPlan::SERIAL,
            laid: LayoutPlan::SERIAL,
            tables: Tables::new(),
            broken: Broken::default(),
            tanks: Tanks::default(),
            rate,
        }
    }

    /// 計画が、並列のところ `layout` のある、`effects` のチェーンになった。
    pub(super) fn arrange(&mut self, layout: LayoutPlan, effects: &[DevicePlan]) {
        self.layout = layout;
        self.settle(effects);
    }

    /// 計画が `effects` のチェーンになった。
    pub(super) fn settle(&mut self, effects: &[DevicePlan]) {
        if self.chain.live && self.effects == effects && self.laid == self.layout {
            return;
        }
        (self.effects, self.laid) = (effects.to_vec(), self.layout.clone());
        // テストの計画は、遅れを書かない: 計画を作る側と同じに、種類とレートから決める。
        let effects: Vec<DevicePlan> = effects
            .iter()
            .map(|plan| DevicePlan {
                delay: plan.delay.max(latency(&plan.settings, self.rate).get()),
                ..*plan
            })
            .collect();
        let host = self.chain.host();
        let mut next = Chain::new(
            host,
            (&effects, &self.layout),
            &[],
            &[],
            &mut self.tanks,
            self.rate,
        );
        next.follow(&mut self.chain, |_| None, |_| None);
        // 余韻の途中に計画が届いても、エンジンは起こさない。
        if next.rung.is_none() {
            next.wake(0);
        }
        self.chain = next;
    }

    pub(super) fn process(&mut self, buf: &mut [Frame]) {
        self.chain.process(silent(&self.tables, &self.broken), buf);
    }

    /// 余韻だけになったところへ、無音 `buf` を通す。返すのは、通したフレーム数 ([`Chain::ring`])。
    pub(super) fn ring(&mut self, buf: &mut [Frame]) -> usize {
        let bound = super::TailBound::at(self.rate);
        self.chain
            .ring(silent(&self.tables, &self.broken), bound, buf)
    }

    /// マスターのチェーンとして、短いブロックで通す ([`Chain::master`])。
    pub(super) fn master(&mut self, sound: &mut [[f32; 2]]) {
        self.master_cut(sound, &[16]);
    }

    /// `sizes` を繰り返して切ったブロックで通す。
    fn master_cut(&mut self, mut sound: &mut [[f32; 2]], sizes: &[usize]) {
        let bound = super::TailBound::at(self.rate);
        for size in sizes.iter().cycle() {
            if sound.is_empty() {
                return;
            }
            let (block, rest) = sound.split_at_mut((*size).min(sound.len()));
            sound = rest;
            let (fed, mut wet) = ((block.len(), true), vec![[0.0; 2]; block.len()]);
            self.chain.master(
                silent(&self.tables, &self.broken),
                bound,
                fed,
                block,
                &mut wet,
            );
        }
    }

    /// これから先、無音だけを入れたときに、出口から出うる、いちばん大きな音。
    pub(super) fn reach(&self) -> f64 {
        let slots = self.chain.slots.iter();
        slots.fold(0.0, |input, slot| slot.unit.reach(slot.is_shut(), input))
    }
}

mod broken;
mod legacy;

/// 版 4 までのトラックの値。範囲の端と、オフの値 (0) を多めに。
fn legacy_track() -> impl Strategy<Value = legacy::Track> {
    let edges = |min: f32, max: f32| prop_oneof![Just(min), Just(max), min..=max];
    (
        (
            edges(-70.0, 24.0),
            prop_oneof![Just(0.0f32), edges(0.0, 48.0)],
        ),
        prop::sample::select(vec![Distortion::Fold, Distortion::Clip]),
        (0u8..=16, prop_oneof![Just(0.0f32), edges(50.0, 48_000.0)]),
        prop::sample::select(vec![
            Filter::Off,
            Filter::Lowpass,
            Filter::Highpass,
            Filter::Bandpass,
        ]),
        (edges(20.0, 20_000.0), edges(0.0, 1.0)),
    )
        .prop_map(|(levels, distortion, crush, filter, shape)| legacy::Track {
            gain_db: levels.0,
            drive_db: levels.1,
            distortion,
            crush_bits: crush.0,
            crush_rate_hz: crush.1,
            filter,
            cutoff_hz: shape.0,
            resonance: shape.1,
        })
}

/// 版 4 → 5 の手順が作るチェーン (音源のあと): 歪み、クラッシャー、フィルター、音量。
fn chain_of(track: &legacy::Track) -> [DevicePlan; 4] {
    let device = |number: u64, settings| DevicePlan {
        arrived: 0,
        beat: 24_000.0,
        delay: 0,
        cue: None,
        id: id::<DeviceId>(number),
        bypassed: false,
        settings,
    };
    [
        device(
            1,
            DeviceSettings::Drive {
                drive_db: track.drive_db,
                distortion: track.distortion,
            },
        ),
        device(
            2,
            DeviceSettings::Crush {
                crush_bits: track.crush_bits,
                crush_rate_hz: track.crush_rate_hz,
            },
        ),
        device(
            3,
            DeviceSettings::Filter {
                filter: track.filter,
                cutoff_hz: track.cutoff_hz,
                resonance: track.resonance,
            },
        ),
        device(
            4,
            DeviceSettings::Gain {
                gain_db: track.gain_db,
            },
        ),
    ]
}

/// モノラルの音を、左右に写す (エンジンが、チェーンの入口ですること)。
pub(super) fn both(mono: &[f64]) -> Vec<Frame> {
    mono.iter().map(|x| [*x; 2]).collect()
}

/// 決まった乱数の音 (-1.5 から 1.5。歪みが折り返す大きさを含む)。
pub(super) fn noise(seed: u64, frames: usize) -> Vec<f64> {
    let mut state = seed | 1;
    (0..frames)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((state >> 11) as f64 / (1u64 << 53) as f64) * 3.0 - 1.5
        })
        .collect()
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// 版 4 までのトラックと同じ並びのチェーンは、前のエンジンの加工と 1 ビットも違わない。
    /// どの値でも、どのサンプルレートでも、ブロックをどう切っても。
    #[test]
    fn the_chain_of_a_track_from_before_devices_is_bit_identical_to_the_old_effects(
        track in legacy_track(),
        rate in prop::sample::select(vec![44_100u32, 48_000, 96_000]),
        seed in any::<u64>(),
        sizes in prop::collection::vec(1usize..700, 1..8),
    ) {
        let sample_rate = f64::from(rate);
        let dry = noise(seed, sizes.iter().sum());

        let plan = legacy::TrackPlan::new(&track, sample_rate);
        let mut state = legacy::TrackState::CLEAN;
        let mut expected = vec![0.0f32; dry.len() * 2];
        plan.shape(&mut state, &dry, &mut expected);

        let effects = chain_of(&track);
        let mut chain = Rig::new(rate);
        let mut actual = Vec::with_capacity(expected.len());
        let mut rest = dry.as_slice();
        for size in sizes {
            let (block, after) = rest.split_at(size);
            rest = after;
            let mut wet = both(block);
            chain.settle(&effects);
            chain.process(&mut wet);
            let mut chunk = vec![0.0f32; size * 2];
            crate::mix(&wet, &mut chunk);
            actual.extend(chunk);
        }
        // 前のエンジンが 32-bit float の非正規化数 (1.2e-38 より小さい値) を出していたところだけは、いまは 0 を出す
        // (`crate::to_sample`)。違ってよいのは、そこだけ。
        for sample in &mut expected {
            if sample.is_subnormal() {
                *sample = 0.0;
            }
        }
        let bits = |samples: &[f32]| samples.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        prop_assert_eq!(bits(&actual), bits(&expected), "{:?}", track);
    }
}

#[test]
fn a_ramp_arrives_exactly_on_the_target_after_its_frames() {
    let mut value = Smoothed::IDLE;
    value.snap(-12.0);
    value.aim(0.1, 240);
    let mut previous = value.current();
    for frame in 1..=240 {
        value.advance();
        assert!(value.current() > previous, "frame {frame}");
        previous = value.current();
    }
    assert_eq!(value.current().to_bits(), f64::from(0.1f32).to_bits());
    value.advance();
    assert_eq!(value.current().to_bits(), f64::from(0.1f32).to_bits());
    // 同じ目標値をもう一度言っても、向かい直さない。
    value.aim(0.1, 240);
    assert_eq!(value.left(), 0);
}

/// 音量のデバイス 1 つ。
fn gain(number: u64, gain_db: f32) -> DevicePlan {
    DevicePlan {
        arrived: 0,
        beat: 24_000.0,
        delay: 0,
        cue: None,
        id: id(number),
        bypassed: false,
        settings: DeviceSettings::Gain { gain_db },
    }
}

/// 1.0 が並んだ音を `effects` に通す。出てくるのは、かかった音量そのもの。`sizes` は、ブロックの切り方。
fn gains(chain: &mut Rig, effects: &[DevicePlan], sizes: &[usize]) -> Vec<f64> {
    let mut heard = Vec::new();
    for size in sizes {
        let mut block = both(&vec![1.0; *size]);
        chain.settle(effects);
        chain.process(&mut block);
        assert!(block.iter().all(|[left, right]| left == right));
        heard.extend(block.iter().map(|[left, _]| *left));
    }
    heard
}

/// `heard` が、`from` dB から 1 フレームに `step` dB ずつ進んだ音量であること (最初のフレームで、もう 1 つ進んでいる)。
#[track_caller]
fn assert_line(heard: &[f64], from: f64, step: f64) {
    for (frame, gain) in heard.iter().enumerate() {
        let db = from + step * (frame + 1) as f64;
        let expected = 10f64.powf(db / 20.0);
        assert!(
            (gain - expected).abs() < 1e-12,
            "frame {frame}: {gain} (期待は {db} dB = {expected})"
        );
    }
}

// 独立レビュー (#85): 向かっている途中の値を、数で決めておく。48 kHz では 240 フレームで着く。
// 向かっている途中で目標が変わったら (つまみを動かし続ける、途中で Undo する)、いまの値から、あらためて 240 フレームかけて向かう。
#[test]
fn a_ramp_is_a_straight_line_in_decibels_and_a_new_target_starts_from_the_value_it_has_reached() {
    let bits = |gains: &[f64]| gains.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    // (向かっている途中で言う目標, その 1 フレームの進み, 着いたときの音量)。0 → -18 dB の 100 フレームめは -7.5 dB。
    let retarget = (-6.0, (-6.0 - -7.5) / 240.0, 10f64.powf(-6.0 / 20.0));
    let undo = (0.0, 7.5 / 240.0, 1.0);
    for (target, step, arrived) in [retarget, undo] {
        let run = |sizes: [&[usize]; 3]| {
            let mut chain = Rig::new(48_000);
            let before = gains(&mut chain, &[gain(7, 0.0)], sizes[0]);
            let first = gains(&mut chain, &[gain(7, -18.0)], sizes[1]);
            let second = gains(&mut chain, &[gain(7, target)], sizes[2]);
            (before, first, second)
        };
        let (before, first, second) = run([&[50], &[100], &[300]]);
        // はじめて会ったデバイスの値は、向かう途中なしで、その値。
        assert_eq!(bits(&before), bits(&[1.0; 50]));
        assert_line(&first, 0.0, -18.0 / 240.0);
        assert!(
            (first[0] - 0.991_402_48).abs() < 1e-7,
            "-0.075 dB: {}",
            first[0]
        );
        assert!(
            (first[99] - 0.421_696_50).abs() < 1e-7,
            "-7.5 dB: {}",
            first[99]
        );
        assert_line(&second[..239], -7.5, step);
        // 240 フレームめに、目標ちょうどに着く。そのあとは動かない。
        assert_eq!(bits(&second[239..]), bits(&[arrived; 61]), "{target} dB");
        // ブロックをどう切っても、同じビット。
        let cut = run([&[1, 49], &[33, 1, 66], &[7, 200, 32, 1, 60]]);
        assert_eq!(bits(&cut.0), bits(&before));
        assert_eq!(bits(&cut.1), bits(&first));
        assert_eq!(bits(&cut.2), bits(&second), "{target} dB");
    }
}

// 変わらないプロジェクトを鳴らす (書き出し) あいだは、どの値も向かう途中にならない: はじめて会ったデバイスの値は、
// その値から始まる。同じ並びを何度合わせても、向かい直さない。
#[test]
fn a_chain_that_never_changes_never_ramps() {
    let track = legacy::Track {
        gain_db: -18.0,
        drive_db: 12.0,
        distortion: Distortion::Fold,
        crush_bits: 6,
        crush_rate_hz: 9_000.0,
        filter: Filter::Lowpass,
        cutoff_hz: 700.0,
        resonance: 0.9,
    };
    let effects = chain_of(&track);
    let mut chain = Rig::new(48_000);
    for _ in 0..3 {
        chain.settle(&effects);
        assert!(chain.chain.slots.iter().all(|slot| !slot.ramping()));
        chain.process(&mut [[0.5; 2]; 64]);
    }
    // 比べる意味があること: 値を変えれば、向かう途中になる。
    let quieter = chain_of(&legacy::Track {
        gain_db: -3.0,
        ..track
    });
    chain.settle(&quieter);
    assert!(chain.chain.slots.iter().any(DeviceSlot::ramping));
}

// 入力が止まったフィルターの積分器は、非正規化数 (denormal) を通らずに、ちょうど 0 になる。
// 0 になったあとは、0 の入力を何フレーム通しても 0 のまま。
#[test]
fn a_filter_left_in_silence_comes_to_rest_at_exact_zero() {
    let track = legacy::Track {
        gain_db: 0.0,
        drive_db: 0.0,
        distortion: Distortion::Fold,
        crush_bits: 0,
        crush_rate_hz: 0.0,
        filter: Filter::Bandpass,
        cutoff_hz: 2_000.0,
        resonance: 1.0,
    };
    let effects = chain_of(&track);
    let mut chain = Rig::new(48_000);
    chain.settle(&effects);
    let state = |chain: &Rig| -> Vec<f64> {
        chain
            .chain
            .slots
            .iter()
            .filter_map(|slot| slot.unit.filter().map(super::filter::Filter::state))
            .flatten()
            .collect()
    };
    let mut ring = vec![[0.0; 2]; 480];
    ring[0] = [1.0; 2];
    chain.process(&mut ring);
    assert!(
        state(&chain).iter().all(|x| x.abs() > 1e-6),
        "鳴っていません"
    );
    // -1200 dB まで減るのに、Q = 25・2 kHz では 0.6 秒ほど。
    let mut least = f64::INFINITY;
    for _ in 0..200 {
        let mut silence = vec![[0.0; 2]; 480];
        chain.process(&mut silence);
        for x in state(&chain) {
            assert!(x == 0.0 || x.is_normal(), "非正規化数です: {x:e}");
            if x != 0.0 {
                least = least.min(x.abs());
            }
        }
    }
    assert_eq!(state(&chain), [0.0; 4]);
    assert!(least < 1e-50, "0 にしたのが早すぎます ({least:e})");
    assert!(least >= crate::QUIET);
}

// 置き場は、1 トラックのエフェクトの上限 (`aoto_core::MAX_EFFECTS_PER_TRACK`) と同じ数。上限いっぱいのエフェクトが、すべて効く。
#[test]
fn every_effect_of_a_full_chain_is_processed() {
    assert_eq!(MAX_EFFECTS, aoto_core::MAX_DEVICES_PER_TRACK - 1);
    let effects: Vec<DevicePlan> = (1..=MAX_EFFECTS as u64).map(|id| gain(id, -1.0)).collect();
    let mut chain = Rig::new(48_000);
    let heard = gains(&mut chain, &effects, &[8]);
    assert_eq!(chain.chain.slots.len(), effects.len());
    let all = 10f64.powf(-(MAX_EFFECTS as f64) / 20.0);
    assert!(
        heard.iter().all(|gain| (gain - all).abs() < 1e-12),
        "{heard:?} (期待は {all})"
    );
    // 並びを逆にしても、置き場は足りる (空けてから割り当てる)。
    let reversed: Vec<DevicePlan> = effects.iter().rev().copied().collect();
    let heard = gains(&mut chain, &reversed, &[8]);
    assert!(
        heard.iter().all(|gain| (gain - all).abs() < 1e-12),
        "{heard:?}"
    );
}

/// 左右に別々の音を通した結果は、それぞれの側だけを通した結果と同じビット: どのデバイスも、片方の音をもう片方に漏らさず、
/// 状態も分け合わない。
#[test]
fn independent_sides_do_not_leak_into_each_other_through_any_device() {
    let track = legacy::Track {
        gain_db: -3.0,
        drive_db: 9.0,
        distortion: Distortion::Fold,
        crush_bits: 5,
        crush_rate_hz: 7_000.0,
        filter: Filter::Lowpass,
        cutoff_hz: 900.0,
        resonance: 0.8,
    };
    let bits = |side: Vec<f64>| side.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    let run = |effects: &[DevicePlan], input: &[Frame]| {
        let mut chain = Rig::new(48_000);
        let mut out = input.to_vec();
        for block in out.chunks_mut(77) {
            chain.settle(effects);
            chain.process(block);
        }
        let side = |index: usize| bits(out.iter().map(|frame| frame[index]).collect());
        (side(0), side(1))
    };
    let whole = chain_of(&track);
    let clipped = chain_of(&legacy::Track {
        distortion: Distortion::Clip,
        filter: Filter::Highpass,
        ..track
    });
    let mut eq = DeviceSettings::default_of(DeviceKind::Eq);
    for (param, value) in [
        (ParamId::EqLowShelfDb, 9.0),
        (ParamId::EqBell1Db, -12.0),
        (ParamId::EqHighShelfDb, 6.0),
    ] {
        eq.set(param, ParamValue::Number(value)).expect("in range");
    }
    let mut saturator = DeviceSettings::default_of(DeviceKind::Saturator);
    for (param, value) in [(ParamId::SatDriveDb, 20.0), (ParamId::SatMix, 0.6)] {
        saturator
            .set(param, ParamValue::Number(value))
            .expect("in range");
    }
    let added = [(6, eq), (7, saturator)].map(|(number, settings)| DevicePlan {
        arrived: 0,
        beat: 24_000.0,
        delay: 0,
        cue: None,
        id: id(number),
        bypassed: false,
        settings,
    });
    let cases = whole.iter().chain(&clipped).chain(&added);
    let cases = cases.map(std::slice::from_ref);
    for effects in cases.chain([&whole[..], &clipped, &added]) {
        // 左だけのインパルスは、右を (ちょうど) 無音のままにする。逆も同じ。
        let mut impulse = vec![[0.0; 2]; 600];
        impulse[0] = [1.0, 0.0];
        let (left, right) = run(effects, &impulse);
        assert!(left.iter().any(|x| *x != 0), "{effects:?}");
        assert!(right.iter().all(|x| *x == 0), "{effects:?}");
        impulse[0] = [0.0, 1.0];
        let (left, right) = run(effects, &impulse);
        assert!(left.iter().all(|x| *x == 0), "{effects:?}");
        assert!(right.iter().any(|x| *x != 0), "{effects:?}");
        // 別々の雑音。
        let (a, b) = (noise(3, 600), noise(99, 600));
        let pair: Vec<Frame> = a.iter().zip(&b).map(|(a, b)| [*a, *b]).collect();
        let (left, right) = run(effects, &pair);
        assert_eq!(left, run(effects, &both(&a)).0, "{effects:?}");
        assert_eq!(right, run(effects, &both(&b)).1, "{effects:?}");
    }
}

/// 台形積分のフィルターの、`v1` と `v2` のインパルス応答の絶対値の和が、`ring_reach` の書いた上界を超えない
/// (入力がその大きさまでなら、出力はこの倍まで)。係数の範囲は、レートとカットオフ・Q・ゲインの端から端まで。
#[test]
fn the_gain_of_a_band_never_exceeds_its_bound() {
    for g in [
        0.003f64, 0.01, 0.05, 0.2, 0.5, 1.0, 2.0, 5.0, 12.0, 32.0, 130.0,
    ] {
        for k in [0.0125, 0.04, 0.1, 0.3, 0.7, 1.0, 1.5, 2.0, 3.0, 10.0, 40.0] {
            let a1 = 1.0 / (1.0 + g * (g + k));
            let (mut ic1, mut ic2, mut x) = (0.0f64, 0.0f64, 1.0);
            let (mut first, mut second) = (0.0, 0.0);
            for _ in 0..200_000 {
                let v1 = a1 * ic1 + g * a1 * (x - ic2);
                let v2 = ic2 + g * v1;
                (ic1, ic2, x) = (2.0 * v1 - ic1, 2.0 * v2 - ic2, 0.0);
                first += v1.abs();
                second += v2.abs();
                if ic1.hypot(ic2) < 1e-9 {
                    break;
                }
            }
            let still = [0.0; 2];
            let bound = |mix| super::svf::ring_reach(k, mix, &still, &still, 1.0);
            assert!(first <= bound([0.0, 1.0, 0.0]), "g {g} k {k}: {first}");
            assert!(second <= bound([0.0, 0.0, 1.0]), "g {g} k {k}: {second}");
        }
    }
}

/// 無音しか入らない音量は、うしろのフィルターがまだ鳴っていて、その値が動いている途中でも休む。自分の値が動いていても、
/// 休んだところで目標値になる。
#[test]
fn a_device_in_front_rests_while_the_ones_behind_still_ring_and_move() {
    let set = |plan: &DevicePlan, param, value: f32| {
        let mut plan = *plan;
        plan.settings
            .set(param, ParamValue::Number(value))
            .expect("in range");
        plan
    };
    let gain = device(1, DeviceKind::Gain, &[0.5]);
    let mut filter = device(2, DeviceKind::Filter, &[0.5]);
    filter
        .settings
        .set(ParamId::Filter, Filter::Lowpass.into())
        .expect("a choice");
    let filter = set(&filter, ParamId::Resonance, 1.0);
    let mut rig = Rig::new(48_000);
    rig.settle(&[gain, filter]);
    rig.process(&mut both(&noise(7, 2_000)));
    rig.settle(&[
        set(&gain, ParamId::GainDb, 24.0),
        set(&filter, ParamId::CutoffHz, 90.0),
    ]);
    let bound = super::TailBound::at(rig.rate);
    let mut out = [[0.0; 2]; 10];
    assert_eq!(
        rig.chain
            .ring(silent(&rig.tables, &rig.broken), bound, &mut out),
        10
    );
    let [gain, filter] = rig.chain.slots.as_slice() else {
        panic!("two devices");
    };
    assert!(gain.resting && !gain.ramping(), "音量が休んでいません");
    assert!(!filter.resting && filter.ramping(), "前提: まだ動いている");
    assert!(out.iter().any(|frame| super::peak(frame) > 1e-3));
}

/// 休ませる判定は、続けて 2 度しても 1 度と同じ: ブロックの終わりと次の頭で 2 度呼ばれても、余韻の終わりは変わらない。
#[test]
fn settling_twice_is_the_same_as_settling_once() {
    let lowpass = |number, hz: f32| {
        let mut plan = device(number, DeviceKind::Filter, &[0.0]);
        for (param, value) in [
            (ParamId::Filter, Filter::Lowpass.into()),
            (ParamId::CutoffHz, ParamValue::Number(hz)),
            (ParamId::Resonance, ParamValue::Number(0.5)),
        ] {
            plan.settings.set(param, value).expect("in range");
        }
        plan
    };
    let effects = [lowpass(1, 300.0), lowpass(2, 310.0), lowpass(3, 320.0)];
    for wait in (0..6_000).step_by(20) {
        let mut rig = Rig::new(48_000);
        rig.settle(&effects);
        rig.process(&mut both(&noise(7, 300)));
        rig.process(&mut vec![[0.0; 2]; wait]);
        let resting = |rig: &mut Rig| {
            let done = rig.chain.settle();
            let slots = rig.chain.slots.iter();
            (done, slots.filter(|slot| slot.resting).count())
        };
        let once = resting(&mut rig);
        assert_eq!(once, resting(&mut rig), "{wait} フレーム待ったとき");
    }
}

/// いまは聞こえない余韻も、うしろの音量が上がっていく途中なら、待つ: 着いたところでは聞こえる。
#[test]
fn a_faint_tail_waits_while_the_gain_behind_it_is_rising() {
    let gain = |db: f32| {
        let mut plan = device(2, DeviceKind::Gain, &[0.5]);
        plan.settings
            .set(ParamId::GainDb, ParamValue::Number(db))
            .expect("in range");
        plan
    };
    let mut filter = device(1, DeviceKind::Filter, &[0.0]);
    for (param, value) in [
        (ParamId::Filter, Filter::Lowpass.into()),
        (ParamId::CutoffHz, ParamValue::Number(110.0)),
        (ParamId::Resonance, ParamValue::Number(1.0)),
    ] {
        filter.settings.set(param, value).expect("in range");
    }
    let mut rig = Rig::new(48_000);
    rig.settle(&[filter, gain(-48.0)]);
    let faint: Vec<f64> = noise(7, 2_000).iter().map(|x| x * 1e-5).collect();
    rig.process(&mut both(&faint));
    assert!(rig.reach() < super::INAUDIBLE, "前提: いまは聞こえない");
    rig.settle(&[filter, gain(24.0)]);
    let bound = super::TailBound::at(rig.rate);
    let mut out = vec![[0.0; 2]; 1_000];
    assert_eq!(
        rig.chain
            .ring(silent(&rig.tables, &rig.broken), bound, &mut out),
        1_000
    );
    let loudest = out.iter().map(super::peak).fold(0.0, f64::max);
    assert!(loudest > super::INAUDIBLE, "{loudest:e}");
}

/// どの種類のデバイスも、どの設定でも値が入るように、範囲の中の割合で決めた設定。
fn device(number: u64, kind: DeviceKind, picks: &[f32]) -> DevicePlan {
    let mut settings = DeviceSettings::default_of(kind);
    for (param, pick) in kind.params().iter().zip(picks.iter().cycle()) {
        let value = match param.descriptor().range {
            aoto_core::Range::Number {
                min, max, integer, ..
            } => {
                let value = min + (max - min) * pick;
                ParamValue::Number(if integer { value.round() } else { value })
            }
            aoto_core::Range::Choice { choices } => {
                let share = 1.0 / choices.len() as f32;
                let mut ends = choices.iter().zip(1u8..);
                let chosen = ends.find(|(_, n)| *pick < share * f32::from(*n));
                chosen.map_or(choices[0], |(choice, _)| *choice)
            }
        };
        settings.set(*param, value).expect("in range");
    }
    DevicePlan {
        arrived: 0,
        beat: 24_000.0,
        delay: 0,
        cue: None,
        id: id(number),
        bypassed: false,
        settings,
    }
}

/// 性質テストが見つけた値 (#121): 折り返しは 1 を足してから引くので、とても小さな音は、1 の刻みに丸まって、
/// 入った大きさより大きくなる。上界は、その丸めを含む。
#[test]
fn the_reach_of_a_fold_includes_its_rounding() {
    let mut drive = device(1, DeviceKind::Drive, &[0.0]);
    let one = ParamValue::Number(1e-6);
    drive.settings.set(ParamId::DriveDb, one).expect("in range");
    let mut rig = Rig::new(48_000);
    rig.settle(&[drive]);
    for input in [2.187e-16, -2.187e-16, 1.2e-16, 3e-17, 1e-9, 0.3] {
        let reach = rig.chain.slots[0].reach(f64::abs(input));
        let mut out = [[input; 2]];
        rig.process(&mut out);
        assert!(
            super::peak(&out[0]) <= reach,
            "{input:e}: {out:?} > {reach:e}"
        );
    }
    assert_eq!(
        rig.chain.slots[0].reach(0.0).to_bits(),
        0,
        "無音は無音のまま"
    );
}

/// 有限でない値は、混ぜる前に、入った側だけが 0 になる: もう片側も、あとのやまびこと響きも、その値がなかったときと同じ。
/// 0 dB を大きく超えても、有限なら、そのまま通る。
#[test]
fn a_broken_sample_is_silence_and_a_loud_one_is_kept() {
    let played = |kind, mix: f32, first: Frame| {
        let mut plan = device(1, kind, &[0.4; 19]);
        for param in [ParamId::DelayMix, ParamId::ReverbMix, ParamId::ChorusMix] {
            let _ = plan.settings.set(param, mix.into());
        }
        let mut rig = Rig::new(48_000);
        rig.settle(&[plan]);
        let mut buf = vec![[0.0; 2]; 30_000];
        buf[..3].copy_from_slice(&[first, [0.25, -0.5], first]);
        rig.process(&mut buf);
        buf
    };
    for kind in [DeviceKind::Delay, DeviceKind::Reverb, DeviceKind::Chorus] {
        for mix in [0.0, 0.5, 1.0] {
            for broken in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
                let clean = played(kind, mix, [0.75, 0.0]);
                assert_eq!(
                    played(kind, mix, [0.75, broken]),
                    clean,
                    "{kind:?} {broken}"
                );
                let clean = played(kind, mix, [0.0, 0.0]);
                assert_eq!(played(kind, mix, [broken; 2]), clean, "{kind:?} {broken}");
            }
            let loud = played(kind, mix, [100.0; 2]);
            assert!(loud.iter().map(super::peak).fold(0.0, f64::max) > 2.0);
        }
    }
}

/// 音を加工するデバイスの種類。
fn kind_of_effect() -> impl Strategy<Value = DeviceKind> {
    let mut kinds = DeviceKind::ALL.to_vec();
    kinds.retain(|kind| kind.part() == aoto_core::ChainPart::Audio);
    prop::sample::select(kinds)
}

proptest! {
    #![proptest_config(aoto_cases::usual(200))]

    /// 「これから先に出うる、いちばん大きな音」([`super::Unit::reach`]) は、いつも本当に上界: どの種類のデバイスをどう並べても、
    /// 無音を入れ続けて出てくる音は、それを超えない。これが破れると、余韻が聞こえるうちに切れる。
    #[test]
    fn a_chain_left_in_silence_never_exceeds_what_it_says_it_can_still_reach(
        effects in prop::collection::vec(
            (kind_of_effect(), prop::collection::vec(0.0f32..1.0, 19), prop::bool::weighted(0.1)),
            1..5,
        ),
        seed in any::<u64>(),
        // 8 kHz なら、いちばん長いやまびこ (2 秒) も、測るあいだに 1 度は鳴る。
        rate in prop::sample::select(&[8_000, 48_000][..]),
        loudness in prop::sample::select(&[1.0, 1e-3, 1e-6][..]),
        heard in 1usize..1_500,
        waits in prop::collection::vec(1usize..700, 1..5),
    ) {
        let effects: Vec<DevicePlan> = effects
            .iter()
            .zip(1..)
            .map(|((kind, picks, bypassed), number)| DevicePlan {
                beat: 24_000.0,
                delay: 0,
                cue: None,
                bypassed: *bypassed,
                ..device(number, *kind, picks)
            })
            .collect();
        let mut rig = Rig::new(rate);
        rig.settle(&effects);
        let quiet: Vec<f64> = noise(seed, heard).iter().map(|x| x * loudness).collect();
        rig.process(&mut both(&quiet));
        for wait in waits {
            let reach = rig.reach();
            let mut out = vec![[0.0; 2]; wait];
            rig.process(&mut out);
            let loudest = out.iter().map(super::peak).fold(0.0, f64::max);
            prop_assert!(loudest <= reach, "{loudest:e} > {reach:e}: {effects:?}");
        }
        let reach = rig.reach();
        let mut rest = vec![[0.0; 2]; 17_000];
        rig.process(&mut rest);
        let loudest = rest.iter().map(super::peak).fold(0.0, f64::max);
        prop_assert!(loudest <= reach, "{loudest:e} > {reach:e}: {effects:?}");
    }

    /// 休ませてよいと言ったデバイス ([`Chain::settle`]) を休ませても、うしろのデバイスがまだ鳴っていても、出口の音は、
    /// 聞こえるほど変わらない。段に丸めるクラッシャーは除く: 境をまたぐフレームが 1 つ動くだけで、段 1 つぶん変わる。
    #[test]
    fn putting_quiet_devices_to_rest_is_inaudible_behind_the_whole_chain(
        effects in prop::collection::vec(
            (kind_of_effect(), prop::collection::vec(0.0f32..1.0, 19)),
            2..6,
        ),
        seed in any::<u64>(),
        loudness in prop::sample::select(&[1.0, 1e-3, 1e-6][..]),
        heard in 1usize..1_500,
        wait in 0usize..3_000,
    ) {
        let effects: Vec<DevicePlan> = effects
            .iter()
            .zip(1..)
            .map(|((kind, picks), number)| {
                let mut plan = device(number, *kind, picks);
                let _ = plan.settings.set(ParamId::CrushBits, ParamValue::Number(0.0));
                plan
            })
            .collect();
        let input: Vec<f64> = noise(seed, heard).iter().map(|x| x * loudness).collect();
        let (mut settled, mut kept) = (Rig::new(48_000), Rig::new(48_000));
        for rig in [&mut settled, &mut kept] {
            rig.settle(&effects);
            rig.process(&mut both(&input));
            rig.process(&mut vec![[0.0; 2]; wait]);
        }
        settled.chain.settle();
        let (mut a, mut b) = (vec![[0.0; 2]; 3_000], vec![[0.0; 2]; 3_000]);
        settled.process(&mut a);
        kept.process(&mut b);
        for (a, b) in a.as_flattened().iter().zip(b.as_flattened()) {
            // 大きな音との和では、丸めのぶんだけ違う。
            let limit = super::INAUDIBLE + 1e-9 * b.abs();
            prop_assert!((a - b).abs() <= limit, "{a:e} / {b:e}: {effects:?}");
        }
    }
}

/// 32-bit float の端に多く当たる値: 非正規化数、いちばん小さい正規化数、上限 (1e36) のあたり、-0.0。
fn edge() -> impl Strategy<Value = f32> {
    let size = prop_oneof![
        3 => (1u32..0x0080_0000).prop_map(f32::from_bits),
        2 => (0x0080_0000u32..0x0080_0010).prop_map(f32::from_bits),
        2 => 9e35f32..1.1e38,
        1 => Just(0.0f32),
        2 => 0.0f32..2.0,
    ];
    (size, any::<bool>()).prop_map(|(size, minus)| if minus { -size } else { size })
}

proptest! {
    #![proptest_config(aoto_cases::usual(128))]

    /// マスターからデバイスを抜いたあとの音は、消えきるところがブロックのどこに来ても同じ。空になったあとも、丸め方は同じ (#288)。
    #[test]
    fn the_sum_leaves_the_master_the_same_however_the_blocks_are_cut(
        kinds in prop::collection::vec(
            prop::sample::select(vec![DeviceKind::Gain, DeviceKind::Filter, DeviceKind::Eq]), 1..3,
        ),
        sound in prop::collection::vec([edge(), edge()], 600..1_200),
        removed in 1usize..500,
        sizes in prop::collection::vec(1usize..700, 1..6),
    ) {
        let effects: Vec<_> = (1u64..).zip(&kinds)
            .map(|(n, kind)| device(n, *kind, &[0.5]))
            .collect();
        let heard = |sizes: &[usize]| {
            let mut rig = Rig::new(48_000);
            let mut sound = sound.clone();
            let (before, after) = sound.split_at_mut(removed);
            rig.settle(&effects);
            rig.master_cut(before, sizes);
            rig.settle(&[]);
            rig.master_cut(after, sizes);
            sound.as_flattened().iter().map(|x| x.to_bits()).collect::<Vec<u32>>()
        };
        let whole = heard(&[usize::MAX]);
        prop_assert!(whole.iter().all(|x| !f32::from_bits(*x).is_subnormal()));
        prop_assert!(whole == heard(&sizes));
    }
}
