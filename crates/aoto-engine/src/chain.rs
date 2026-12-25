//! トラックのデバイスチェーン (音源のあとのエフェクト) の処理と、その状態の置き場。
//!
//! # 計画には目標値、状態はエンジン
//!
//! 計画 ([`crate::plan::RenderPlan`]) が持つのは、デバイスの並びと、その設定値 (目標値) だけ
//! ([`DevicePlan`])。係数も、持ち越す状態も入っていない。
//!
//! エンジンは、トラックごとに [`MAX_EFFECTS`] 個の置き場 ([`Chain`]) を [`crate::Engine::new`] で用意する
//! (制御側。音声スレッドでは確保も解放もしない)。置き場は `DeviceId` に結びつき、次の 2 つを持つ:
//!
//! - **デバイスの状態** (フィルターの積分器、サンプルホールド) と、いまの値から作った計算。種類ごとに 1 つの値
//!   ([`Unit`]) なので、状態と計算の種類が食い違うことがない。
//! - **パラメータごとの、いまの値** ([`Smoothed`])。目標値が変わると、表が `ramp` と決めているパラメータ
//!   ([`aoto_core::Smoothing::Ramp`]: 音量、カットオフ、レゾナンス) は [`RAMP_SECONDS`] かけてまっすぐ目標へ向かう。
//!   それ以外は、そのブロックの最初のフレームで切り替わる。
//!
//! だから、計画を取り替えても状態は途切れず、デバイスを並べ替えても (`device-move`) 状態はデバイスについていく。
//!
//! # 置き場の出入り (ブロックの先頭、[`Chain::settle`])
//!
//! - 計画にいなくなったデバイス (抜いた、トラックごと消えた) の置き場は、空く。状態は捨てる。
//! - はじめて現れたデバイスには、空いている置き場を、まっさらな状態で割り当てる。値は、目標値から始まる (向かう途中がない)。
//! - 同じ ID のデバイスが別の種類になって現れたら (コマンドでは起きない)、いなくなったデバイスと、はじめて現れたデバイスとして扱う。
//! - 止まっているトラックの置き場は、すべて空ける (次に鳴らすとき、前の残響を引きずらない)。
//!
//! # バイパス
//!
//! バイパス中のデバイスは、音を素通しする。切り替わるのは、ブロックの最初のフレーム (なめらかにはつながない)。
//! 状態は、止めたときのまま残る。バイパス中に動かした値は、戻したときに、向かう途中なしで効く。
//!
//! # ブロックの切り方
//!
//! 値は 1 フレームずつ進み、向かっている途中のフレームでは、そのフレームの値で係数を作り直す。
//! だから、同じフレームで同じ計画に取り替えるかぎり、ブロックをどう切っても出力は 1 ビットも変わらない。

use aoto_core::{
    Device, DeviceId, DeviceKind, DeviceSettings, Distortion, Filter, ParamId, Smoothing,
    MAX_EFFECTS_PER_TRACK,
};

/// 1 トラックのエフェクトの数の上限。制御側が断る数 ([`aoto_core::MAX_DEVICES_PER_TRACK`]) と同じ定数から決まる。
pub(crate) const MAX_EFFECTS: usize = MAX_EFFECTS_PER_TRACK;

/// デバイス 1 つが持つパラメータの数の上限。置き場は、この数だけ値を持つ。
const MAX_PARAMS: usize = 3;

/// `kinds` のどのデバイスも、パラメータが置き場に入りきるか。
const fn params_fit(kinds: &[DeviceKind]) -> bool {
    match kinds {
        [] => true,
        [first, rest @ ..] => first.params().len() <= MAX_PARAMS && params_fit(rest),
    }
}

const _: () = assert!(
    params_fit(&DeviceKind::ALL),
    "デバイスのパラメータが、置き場に入りきりません。chain.rs の MAX_PARAMS を増やしてください"
);

/// `ramp` のパラメータが、新しい目標値に着くまでの時間 (秒)。
pub const RAMP_SECONDS: f64 = 1.0 / RAMPS_PER_SECOND as f64;

/// [`RAMP_SECONDS`] の逆数 (1 秒を、いくつに割った時間か)。
const RAMPS_PER_SECOND: u32 = 200;

/// サンプルレート `sample_rate` での、[`RAMP_SECONDS`] ぶんのフレーム数 (端数は切り捨て)。
#[must_use]
pub const fn ramp_frames(sample_rate: u32) -> u32 {
    sample_rate / RAMPS_PER_SECOND
}

/// 計画の中のエフェクト 1 つ: どのデバイスか、バイパス中か、設定値 (エンジンが向かう目標値)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DevicePlan {
    pub(crate) id: DeviceId,
    pub(crate) bypassed: bool,
    pub(crate) settings: DeviceSettings,
}

impl DevicePlan {
    pub(crate) const fn of(device: &Device) -> Self {
        Self {
            id: device.id,
            bypassed: device.bypassed,
            settings: device.settings,
        }
    }
}

/// ステレオの 1 フレーム (左、右)。チェーンの入口から出口まで、この形で通る。
pub(crate) type Frame = [f64; 2];

/// パラメータ 1 つの、いまの値と、向かっている目標値。
#[derive(Clone, Copy)]
pub(crate) struct Smoothed {
    current: f64,
    target: f32,
    /// 1 フレームで進む量。
    step: f64,
    /// 目標値に着くまでのフレーム数。0 なら、着いている。
    left: u32,
}

impl Smoothed {
    pub(crate) const IDLE: Self = Self {
        current: 0.0,
        target: 0.0,
        step: 0.0,
        left: 0,
    };

    pub(crate) const fn current(&self) -> f64 {
        self.current
    }

    /// 目標値へ向かっている途中か。
    pub(crate) const fn ramping(&self) -> bool {
        self.left > 0
    }

    /// いますぐ `target` にする。
    pub(crate) fn snap(&mut self, target: f32) {
        *self = Self {
            current: f64::from(target),
            target,
            step: 0.0,
            left: 0,
        };
    }

    /// `target` へ、`frames` フレームかけて向かう。目標値が (ビットまで) 同じなら、何も変えない。
    pub(crate) fn aim(&mut self, target: f32, frames: u32) {
        if target.to_bits() == self.target.to_bits() {
            return;
        }
        if frames == 0 {
            self.snap(target);
            return;
        }
        self.step = (f64::from(target) - self.current) / f64::from(frames);
        self.target = target;
        self.left = frames;
    }

    /// 1 フレーム進む。着いたフレームでは、目標値ちょうどになる (足し込んだ誤差を残さない)。
    pub(crate) fn advance(&mut self) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        self.current = if self.left == 0 {
            f64::from(self.target)
        } else {
            self.current + self.step
        };
    }
}

/// デバイス 1 つの、持ち越す状態と、いまの値から作った計算。種類ごとに variant が 1 つで、状態も計算もその中にある。
///
/// 状態と計算を別々の値にしない: 別々だと「フィルターの状態に、クラッシャーの計算」という組が書けてしまい、
/// その組をどう扱うか (前は、音を素通しした) を決めることになる。ここでは、その組が作れない。
/// 計算は、値が動いたとき ([`Chain::settle`] と、向かっている途中の 1 フレームごと) に作り直す ([`Unit::tuned`])。
/// ブロックごとには作り直さない (フィルターの係数は `tan`、音量は `powf` を使う)。
#[derive(Clone, Copy)]
enum Unit {
    /// 何も持たず、何もしない (空いている置き場、音源)。
    Idle,
    /// 歪み。`None` なら歪みなし。
    Drive(Option<(Distortion, f64)>),
    /// サンプルホールドと、段。取り込む時計 (`phase`) は左右で 1 つ、取り込んだ値は左右別々。`phase` が 1 から始まるので、最初のサンプルは必ず取り込まれる。
    Crush {
        phase: f64,
        held: Frame,
        /// 1 サンプルで進む位相 (0 で、サンプルホールドなし)。
        per_sample: f64,
        /// 段の幅 (ビット数がオフなら `None`)。
        step: Option<f64>,
    },
    /// フィルター。`None` ならフィルターなし (積分器は、そのまま残る)。
    Filter {
        ic1: Frame,
        ic2: Frame,
        svf: Option<Svf>,
    },
    Gain(f64),
}

impl Unit {
    /// このデバイスが `kind` のものか。
    const fn is_of(&self, kind: DeviceKind) -> bool {
        matches!(
            (self, kind),
            (Self::Idle, DeviceKind::Instrument)
                | (Self::Drive(_), DeviceKind::Drive)
                | (Self::Crush { .. }, DeviceKind::Crush)
                | (Self::Filter { .. }, DeviceKind::Filter)
                | (Self::Gain(_), DeviceKind::Gain)
        )
    }

    /// `settings` のデバイスの、いまの値 (`value`) での計算。持ち越す状態は、同じ種類のデバイスだったときだけ引き継ぐ。
    /// 別の種類だった (か、空いていた) なら、まっさらな状態から始める。できるのは、いつも `settings` の種類の variant。
    fn tuned(self, settings: &DeviceSettings, value: impl Fn(ParamId) -> f64, rate: f64) -> Self {
        match *settings {
            DeviceSettings::Instrument { .. } => Self::Idle,
            DeviceSettings::Drive { distortion, .. } => {
                let db = value(ParamId::DriveDb);
                Self::Drive((db > 0.0).then(|| (distortion, db_to_gain(db))))
            }
            DeviceSettings::Crush { crush_bits, .. } => {
                let (phase, held) = match self {
                    Self::Crush { phase, held, .. } => (phase, held),
                    Self::Idle | Self::Drive(_) | Self::Filter { .. } | Self::Gain(_) => {
                        (1.0, [0.0; 2])
                    }
                };
                let levels = (crush_bits > 0)
                    .then(|| 1u32.checked_shl(u32::from(crush_bits)))
                    .flatten();
                Self::Crush {
                    phase,
                    held,
                    per_sample: value(ParamId::CrushRateHz) / rate,
                    step: levels.map(|levels| 2.0 / f64::from(levels)),
                }
            }
            DeviceSettings::Filter { filter, .. } => {
                let (ic1, ic2) = match self {
                    Self::Filter { ic1, ic2, .. } => (ic1, ic2),
                    Self::Idle | Self::Drive(_) | Self::Crush { .. } | Self::Gain(_) => {
                        ([0.0; 2], [0.0; 2])
                    }
                };
                let (cutoff, resonance) = (value(ParamId::CutoffHz), value(ParamId::Resonance));
                Self::Filter {
                    ic1,
                    ic2,
                    svf: Svf::new(filter, cutoff, resonance, rate),
                }
            }
            DeviceSettings::Gain { .. } => Self::Gain(db_to_gain(value(ParamId::GainDb))),
        }
    }

    /// 余韻も、取り込んだままの値もないか: 0 を入れれば、ちょうど 0 が出る (出力に使わない状態は数えない)。
    fn is_at_rest(&self) -> bool {
        let zero = |frame: &Frame| frame.iter().all(|x| x.to_bits() == 0);
        match self {
            Self::Idle | Self::Drive(_) | Self::Gain(_) | Self::Filter { svf: None, .. } => true,
            Self::Crush {
                held, per_sample, ..
            } => *per_sample <= 0.0 || zero(held),
            Self::Filter { ic1, ic2, .. } => zero(ic1) && zero(ic2),
        }
    }

    /// 余韻のないデバイス ([`Self::is_at_rest`]) に、無音を `frames` フレーム通したのと同じだけ、時計を進める。
    /// 1 フレームずつ足す: まとめて掛けると、丸めが変わる。
    fn rest(&mut self, frames: usize) {
        if let Self::Crush {
            phase, per_sample, ..
        } = self
        {
            if *per_sample <= 0.0 {
                return;
            }
            for _ in 0..frames {
                if *phase >= 1.0 {
                    *phase -= phase.floor();
                }
                *phase += *per_sample;
            }
        }
    }

    /// `buf` を、その場で加工する。左右は、同じ計算を別々の状態で通る (片方の音は、もう片方に入らない)。
    fn run(&mut self, buf: &mut [Frame]) {
        match self {
            Self::Idle | Self::Drive(None) | Self::Filter { svf: None, .. } => {}
            Self::Drive(Some((Distortion::Fold, gain))) => {
                for x in buf.as_flattened_mut() {
                    *x = fold(*x * *gain);
                }
            }
            Self::Drive(Some((Distortion::Clip, gain))) => {
                for x in buf.as_flattened_mut() {
                    *x = (*x * *gain).clamp(-1.0, 1.0);
                }
            }
            Self::Crush {
                phase,
                held,
                per_sample,
                step,
            } => {
                if *per_sample <= 0.0 && step.is_none() {
                    return;
                }
                for frame in buf {
                    if *per_sample > 0.0 {
                        if *phase >= 1.0 {
                            *phase -= phase.floor();
                            *held = *frame;
                        }
                        *phase += *per_sample;
                        *frame = *held;
                    }
                    if let Some(step) = step {
                        *frame = frame.map(|x| (x / *step).round() * *step);
                    }
                }
            }
            Self::Filter {
                ic1,
                ic2,
                svf: Some(svf),
            } => {
                svf.run(ic1, ic2, buf);
            }
            Self::Gain(gain) => {
                for x in buf.as_flattened_mut() {
                    *x *= *gain;
                }
            }
        }
    }
}

/// デバイス 1 つぶんの置き場。`owner` が、いまこの置き場を使っているデバイス。
#[derive(Clone, Copy)]
struct DeviceSlot {
    owner: Option<DeviceId>,
    /// パラメータの値 ([`DeviceKind::params`] の順)。数でないパラメータ (選択肢) のところは使わない。
    values: [Smoothed; MAX_PARAMS],
    /// 持ち主の状態と計算。種類は、この値が持つ ([`Unit::is_of`])。
    unit: Unit,
}

impl DeviceSlot {
    const FREE: Self = Self {
        owner: None,
        values: [Smoothed::IDLE; MAX_PARAMS],
        unit: Unit::Idle,
    };

    /// この置き場が、`effect` のもの (同じ ID で、同じ種類) か。
    fn holds(&self, effect: &DevicePlan) -> bool {
        self.owner == Some(effect.id) && self.unit.is_of(effect.settings.kind())
    }

    fn ramping(&self) -> bool {
        self.values.iter().any(Smoothed::ramping)
    }

    /// `settings` の数のパラメータを、目標値にする。`frames` が `None` なら、向かう途中なしで。
    fn aim(&mut self, settings: &DeviceSettings, frames: Option<u32>) {
        let params = settings.kind().params().iter();
        for (param, value) in params.zip(&mut self.values) {
            let Some(target) = settings.get(*param).and_then(aoto_core::ParamValue::number) else {
                continue;
            };
            match (frames, param.descriptor().smoothing) {
                (Some(frames), Smoothing::Ramp) => value.aim(target, frames),
                (None, _) | (_, Smoothing::Step) => value.snap(target),
            }
        }
    }

    /// いまの値から、計算を作り直す。
    fn tune(&mut self, settings: &DeviceSettings, sample_rate: f64) {
        let params = settings.kind().params();
        let values = &self.values;
        let value = |param: ParamId| {
            let index = params.iter().position(|own| *own == param);
            let value = index.and_then(|index| values.get(index));
            value.map_or(0.0, |value| value.current)
        };
        self.unit = self.unit.tuned(settings, value, sample_rate);
    }
}

/// トラック 1 つぶんの、エフェクトの置き場。
#[derive(Clone, Copy)]
pub(crate) struct Chain {
    slots: [DeviceSlot; MAX_EFFECTS],
    /// 計画のエフェクトの並び順に、その置き場の番号 ([`Chain::settle`] が決める)。
    order: [usize; MAX_EFFECTS],
    /// 最後に合わせたエフェクトの並び。次のブロックでも同じなら、合わせ直さない
    /// (合わせるのは、2 度やっても 1 度と同じ。鳴らしているあいだのほとんどのブロックは、前と同じ計画)。
    seen: [Option<DevicePlan>; MAX_EFFECTS],
    /// 置き場を使っているか (まっさらでないか)。
    live: bool,
}

impl Chain {
    pub(crate) const FREE: Self = Self {
        slots: [DeviceSlot::FREE; MAX_EFFECTS],
        order: [0; MAX_EFFECTS],
        seen: [None; MAX_EFFECTS],
        live: false,
    };

    /// 置き場をすべて空ける (止まっているトラック)。
    pub(crate) fn clear(&mut self) {
        if self.live {
            *self = Self::FREE;
        }
    }

    /// `effects` が、最後に合わせた並びと (値のビットまで) 同じか。
    fn settled_for(&self, effects: &[DevicePlan]) -> bool {
        let mut seen = self.seen.iter();
        self.live
            && effects
                .iter()
                .all(|effect| seen.next() == Some(&Some(*effect)))
            && seen.next().is_none_or(Option::is_none)
    }

    /// バイパスしていないデバイスの置き場 (バイパス中のデバイスの状態は、音に出ない)。
    fn active(&self) -> impl Iterator<Item = &DeviceSlot> {
        let effects = self.seen.iter().flatten().zip(self.order);
        effects
            .filter(|(effect, _)| !effect.bypassed)
            .filter_map(|(_, index)| self.slots.get(index))
    }

    /// 余韻がないか: 無音を入れれば、ちょうど無音が出る。
    pub(crate) fn is_at_rest(&self) -> bool {
        self.active().all(|slot| slot.unit.is_at_rest())
    }

    /// 向かう途中の値があるか。
    pub(crate) fn ramping(&self) -> bool {
        self.active().any(DeviceSlot::ramping)
    }

    /// 余韻も、向かう途中の値もないチェーンに、無音を `frames` フレーム通したのと同じ状態にする ([`Chain::process`] の代わり)。
    pub(crate) fn rest(&mut self, frames: usize) {
        for (effect, index) in self.seen.iter().flatten().zip(self.order) {
            if effect.bypassed {
                continue;
            }
            if let Some(slot) = self.slots.get_mut(index) {
                slot.unit.rest(frames);
            }
        }
    }

    /// ブロックの先頭で、置き場を `effects` (計画のエフェクト。[`MAX_EFFECTS`] 個まで) に合わせる:
    /// いなくなったデバイスの置き場を空け、新しいデバイスに割り当て、値を目標値へ向かわせる
    /// (`ramp_frames` フレームかけて)。
    pub(crate) fn settle(&mut self, effects: &[DevicePlan], ramp_frames: u32, sample_rate: f64) {
        if self.settled_for(effects) {
            return;
        }
        self.live = true;
        let mut plans = effects.iter();
        for seen in &mut self.seen {
            *seen = plans.next().copied();
        }
        // 空けてから割り当てるので、上限ぶんのエフェクトには必ず置き場がある。
        // 残るのは、同じ ID で同じ種類のデバイスがいる置き場だけ: 種類が変わったデバイス (コマンドでは起きない) は、
        // いなくなったデバイスと、はじめて現れたデバイスとして扱う。
        for slot in &mut self.slots {
            if !effects.iter().any(|effect| slot.holds(effect)) {
                *slot = DeviceSlot::FREE;
            }
        }
        for (effect, place) in effects.iter().zip(&mut self.order) {
            let free = |slot: &DeviceSlot| slot.owner.is_none();
            let found = self.slots.iter().position(|slot| slot.holds(effect));
            let Some(index) = found.or_else(|| self.slots.iter().position(free)) else {
                continue;
            };
            *place = index;
            let Some(slot) = self.slots.get_mut(index) else {
                continue;
            };
            slot.owner = Some(effect.id);
            // 新しいデバイスと、バイパス中のデバイスの値は、目標値から始まる。
            let frames = (found.is_some() && !effect.bypassed).then_some(ramp_frames);
            slot.aim(&effect.settings, frames);
            slot.tune(&effect.settings, sample_rate);
        }
    }

    /// `buf` を、`effects` に順に通す ([`Chain::settle`] に渡したのと同じ並び)。
    pub(crate) fn process(&mut self, effects: &[DevicePlan], sample_rate: f64, buf: &mut [Frame]) {
        for (effect, index) in effects.iter().zip(self.order) {
            let Some(slot) = self.slots.get_mut(index) else {
                continue;
            };
            if effect.bypassed || !slot.holds(effect) {
                continue;
            }
            // 値が向かっている途中は、1 フレームずつ。着いたら、残りをまとめて。
            let mut done = 0;
            while slot.ramping() {
                let Some(frame) = buf.get_mut(done..=done) else {
                    break;
                };
                for value in &mut slot.values {
                    value.advance();
                }
                slot.tune(&effect.settings, sample_rate);
                slot.unit.run(frame);
                done += 1;
            }
            if let Some(rest) = buf.get_mut(done..) {
                slot.unit.run(rest);
            }
        }
    }
}

pub(crate) fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// [-1, 1] をはみ出した分を折り返す。|x| <= 1 では何もしない。
fn fold(x: f64) -> f64 {
    1.0 - 4.0 * ((x + 1.0).rem_euclid(4.0) / 4.0 - 0.5).abs()
}

/// 入力が止まったあとの、積分器の値。[`crate::QUIET`] より小さくなったら 0 にする: 余韻が非正規化数 (denormal) のまま
/// 残り続けない (出力は、その前に 0 になっている)。
fn settled(x: f64) -> f64 {
    if x.abs() < crate::QUIET {
        0.0
    } else {
        x
    }
}

/// ステートバリアブルフィルター (台形積分)。カットオフやレゾナンスをどう動かしても発散しない。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Svf {
    kind: Filter,
    k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
}

impl Svf {
    fn new(kind: Filter, cutoff_hz: f64, resonance: f64, sample_rate: f64) -> Option<Self> {
        if kind == Filter::Off {
            return None;
        }
        let cutoff = cutoff_hz.clamp(1.0, sample_rate * 0.49);
        let g = (std::f64::consts::PI * cutoff / sample_rate).tan();
        // レゾナンス 0 で Q = 0.5 (山なし)、1 で Q = 25。
        let k = 2.0 - 1.96 * resonance.clamp(0.0, 1.0);
        let a1 = 1.0 / (1.0 + g * (g + k));
        Some(Self {
            kind,
            k,
            a1,
            a2: g * a1,
            a3: g * g * a1,
        })
    }

    /// 入力 `x` と積分器の値から、(出力, 次の積分器の値)。
    #[inline]
    fn step(&self, x: f64, ic1: f64, ic2: f64) -> (f64, f64, f64) {
        let v3 = x - ic2;
        let v1 = self.a1 * ic1 + self.a2 * v3;
        let v2 = ic2 + self.a2 * ic1 + self.a3 * v3;
        let out = match self.kind {
            Filter::Off => x,
            Filter::Lowpass => v2,
            Filter::Bandpass => v1,
            Filter::Highpass => x - self.k * v1 - v2,
        };
        (out, 2.0 * v1 - ic1, 2.0 * v2 - ic2)
    }

    /// 片側の 1 サンプルを通す。
    ///
    /// 入力が (正の) 0 のあいだだけ、余韻の終わりを見る: 鳴っているあいだは、積分器の計算に何も足さない。
    /// 消えきったあと (積分器が 0 で、入力も 0) は、計算しない: 計算しても、積分器も出力も (正の) 0 のまま (係数はどれも正)。
    #[inline]
    fn tick(&self, x: &mut f64, ic1: &mut f64, ic2: &mut f64) {
        let silent = x.to_bits() == 0;
        if silent && ic1.to_bits() == 0 && ic2.to_bits() == 0 {
            return;
        }
        let (out, a, b) = self.step(*x, *ic1, *ic2);
        *x = out;
        (*ic1, *ic2) = if silent {
            (settled(a), settled(b))
        } else {
            (a, b)
        };
    }

    /// `buf` を、その場で通す。係数は左右で同じ、積分器は左右別々。
    fn run(&self, ic1: &mut Frame, ic2: &mut Frame, buf: &mut [Frame]) {
        let ([mut left_1, mut right_1], [mut left_2, mut right_2]) = (*ic1, *ic2);
        for [left, right] in buf {
            self.tick(left, &mut left_1, &mut left_2);
            self.tick(right, &mut right_1, &mut right_2);
        }
        *ic1 = [left_1, right_1];
        *ic2 = [left_2, right_2];
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceId, DeviceSettings, Distortion, Filter};
    use proptest::prelude::*;

    use super::{fold, ramp_frames, Chain, DevicePlan, DeviceSlot, Frame, Smoothed, MAX_EFFECTS};

    /// デバイスチェーンにする前 (`6b233ef`) の、トラックの音の加工。比べる相手として、そのまま残してある。
    /// **直さない**: ここを変えると、「前と同じ音」の意味が変わる。
    mod legacy {
        use aoto_core::{Distortion, Filter};

        /// 版 4 までのトラックの、音作りの項目。
        #[derive(Debug, Clone, Copy)]
        pub(super) struct Track {
            pub(super) gain_db: f32,
            pub(super) drive_db: f32,
            pub(super) distortion: Distortion,
            pub(super) crush_bits: u8,
            pub(super) crush_rate_hz: f32,
            pub(super) filter: Filter,
            pub(super) cutoff_hz: f32,
            pub(super) resonance: f32,
        }

        pub(super) struct TrackState {
            ic1: f64,
            ic2: f64,
            hold_phase: f64,
            held: f64,
        }

        impl TrackState {
            pub(super) const CLEAN: Self = Self {
                ic1: 0.0,
                ic2: 0.0,
                hold_phase: 1.0,
                held: 0.0,
            };
        }

        struct Drive {
            distortion: Distortion,
            gain: f64,
        }

        pub(super) struct TrackPlan {
            drive: Option<Drive>,
            hold_per_sample: f64,
            crush_step: Option<f64>,
            svf: Option<Svf>,
            gain: f64,
        }

        fn db_to_gain(db: f32) -> f64 {
            10f64.powf(f64::from(db) / 20.0)
        }

        fn fold(x: f64) -> f64 {
            1.0 - 4.0 * ((x + 1.0).rem_euclid(4.0) / 4.0 - 0.5).abs()
        }

        #[expect(
            clippy::cast_possible_truncation,
            reason = "前のエンジンの写し: 出力の f32 へ桁を落とすところ"
        )]
        fn to_sample(x: f64) -> f32 {
            x as f32
        }

        struct Svf {
            kind: Filter,
            k: f64,
            a1: f64,
            a2: f64,
            a3: f64,
        }

        impl Svf {
            fn new(track: &Track, sample_rate: f64) -> Option<Self> {
                if track.filter == Filter::Off {
                    return None;
                }
                let cutoff = f64::from(track.cutoff_hz).clamp(1.0, sample_rate * 0.49);
                let g = (std::f64::consts::PI * cutoff / sample_rate).tan();
                let k = 2.0 - 1.96 * f64::from(track.resonance).clamp(0.0, 1.0);
                let a1 = 1.0 / (1.0 + g * (g + k));
                Some(Self {
                    kind: track.filter,
                    k,
                    a1,
                    a2: g * a1,
                    a3: g * g * a1,
                })
            }

            fn tick(&self, x: f64, state: &mut TrackState) -> f64 {
                let v3 = x - state.ic2;
                let v1 = self.a1 * state.ic1 + self.a2 * v3;
                let v2 = state.ic2 + self.a2 * state.ic1 + self.a3 * v3;
                state.ic1 = 2.0 * v1 - state.ic1;
                state.ic2 = 2.0 * v2 - state.ic2;
                match self.kind {
                    Filter::Off => x,
                    Filter::Lowpass => v2,
                    Filter::Bandpass => v1,
                    Filter::Highpass => x - self.k * v1 - v2,
                }
            }
        }

        impl TrackPlan {
            pub(super) fn new(track: &Track, sample_rate: f64) -> Self {
                Self {
                    drive: (track.drive_db > 0.0).then(|| Drive {
                        distortion: track.distortion,
                        gain: db_to_gain(track.drive_db),
                    }),
                    hold_per_sample: f64::from(track.crush_rate_hz) / sample_rate,
                    crush_step: (track.crush_bits > 0)
                        .then(|| 2.0 / f64::from(1u32 << track.crush_bits)),
                    svf: Svf::new(track, sample_rate),
                    gain: db_to_gain(track.gain_db),
                }
            }

            pub(super) fn shape(&self, state: &mut TrackState, dry: &[f64], chunk: &mut [f32]) {
                for (frame, x) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(dry.iter()) {
                    let mut x = *x;
                    if let Some(drive) = &self.drive {
                        x = match drive.distortion {
                            Distortion::Fold => fold(x * drive.gain),
                            Distortion::Clip => (x * drive.gain).clamp(-1.0, 1.0),
                        };
                    }
                    if self.hold_per_sample > 0.0 {
                        if state.hold_phase >= 1.0 {
                            state.hold_phase -= state.hold_phase.floor();
                            state.held = x;
                        }
                        state.hold_phase += self.hold_per_sample;
                        x = state.held;
                    }
                    if let Some(step) = self.crush_step {
                        x = (x / step).round() * step;
                    }
                    if let Some(svf) = &self.svf {
                        x = svf.tick(x, state);
                    }
                    let s = to_sample(x * self.gain);
                    frame[0] += s;
                    frame[1] += s;
                }
            }
        }
    }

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
        // ID は `aoto-core` の外では作れないので、ファイルと同じ入口 (JSON) から読む。
        let id = |id: u64| -> DeviceId { serde_json::from_value(id.into()).expect("id") };
        let device = |number: u64, settings| DevicePlan {
            id: id(number),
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
    fn both(mono: &[f64]) -> Vec<Frame> {
        mono.iter().map(|x| [*x; 2]).collect()
    }

    /// 決まった乱数の音 (-1.5 から 1.5。歪みが折り返す大きさを含む)。
    fn noise(seed: u64, frames: usize) -> Vec<f64> {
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
            let mut chain = Chain::FREE;
            let mut actual = Vec::with_capacity(expected.len());
            let mut rest = dry.as_slice();
            for size in sizes {
                let (block, after) = rest.split_at(size);
                rest = after;
                let mut wet = both(block);
                chain.settle(&effects, ramp_frames(rate), sample_rate);
                chain.process(&effects, sample_rate, &mut wet);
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
    fn fold_is_identity_inside_and_bounded_outside() {
        for i in -100..=100 {
            let x = f64::from(i) / 100.0;
            assert!((fold(x) - x).abs() < 1e-12);
        }
        for i in -1000..=1000 {
            assert!(fold(f64::from(i) / 50.0).abs() <= 1.0 + 1e-12);
        }
        assert!((fold(1.5) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn a_ramp_arrives_exactly_on_the_target_after_its_frames() {
        assert_eq!(ramp_frames(48_000), 240);
        let mut value = Smoothed::IDLE;
        value.snap(-12.0);
        value.aim(0.1, 240);
        let mut previous = value.current;
        for frame in 1..=240 {
            value.advance();
            assert!(value.current > previous, "frame {frame}");
            previous = value.current;
        }
        assert_eq!(value.current.to_bits(), f64::from(0.1f32).to_bits());
        value.advance();
        assert_eq!(value.current.to_bits(), f64::from(0.1f32).to_bits());
        // 同じ目標値をもう一度言っても、向かい直さない。
        value.aim(0.1, 240);
        assert_eq!(value.left, 0);
    }
    /// 音量のデバイス 1 つ。ID は `aoto-core` の外では作れないので、ファイルと同じ入口 (JSON) から読む。
    fn gain(id: u64, gain_db: f32) -> DevicePlan {
        DevicePlan {
            id: serde_json::from_value(id.into()).expect("id"),
            bypassed: false,
            settings: DeviceSettings::Gain { gain_db },
        }
    }

    /// 1.0 が並んだ音を `effects` に通す。出てくるのは、かかった音量そのもの。`sizes` は、ブロックの切り方。
    fn gains(chain: &mut Chain, effects: &[DevicePlan], sizes: &[usize]) -> Vec<f64> {
        let mut heard = Vec::new();
        for size in sizes {
            let mut block = both(&vec![1.0; *size]);
            chain.settle(effects, ramp_frames(48_000), 48_000.0);
            chain.process(effects, 48_000.0, &mut block);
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
    fn a_ramp_is_a_straight_line_in_decibels_and_a_new_target_starts_from_the_value_it_has_reached()
    {
        let bits = |gains: &[f64]| gains.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        // (向かっている途中で言う目標, その 1 フレームの進み, 着いたときの音量)。0 → -18 dB の 100 フレームめは -7.5 dB。
        let retarget = (-6.0, (-6.0 - -7.5) / 240.0, 10f64.powf(-6.0 / 20.0));
        let undo = (0.0, 7.5 / 240.0, 1.0);
        for (target, step, arrived) in [retarget, undo] {
            let run = |sizes: [&[usize]; 3]| {
                let mut chain = Chain::FREE;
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
        let mut chain = Chain::FREE;
        for _ in 0..3 {
            chain.settle(&effects, ramp_frames(48_000), 48_000.0);
            assert!(chain.slots.iter().all(|slot| !slot.ramping()));
            chain.process(&effects, 48_000.0, &mut [[0.5; 2]; 64]);
        }
        // 比べる意味があること: 値を変えれば、向かう途中になる。
        let quieter = chain_of(&legacy::Track {
            gain_db: -3.0,
            ..track
        });
        chain.settle(&quieter, ramp_frames(48_000), 48_000.0);
        assert!(chain.slots.iter().any(DeviceSlot::ramping));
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
        let mut chain = Chain::FREE;
        chain.settle(&effects, ramp_frames(48_000), 48_000.0);
        let state = |chain: &Chain| -> Vec<f64> {
            chain
                .slots
                .iter()
                .filter_map(|slot| match slot.unit {
                    super::Unit::Filter { ic1, ic2, .. } => Some([ic1, ic2].concat()),
                    _ => None,
                })
                .flatten()
                .collect()
        };
        let mut ring = vec![[0.0; 2]; 480];
        ring[0] = [1.0; 2];
        chain.process(&effects, 48_000.0, &mut ring);
        assert!(
            state(&chain).iter().all(|x| x.abs() > 1e-6),
            "鳴っていません"
        );
        // -1200 dB まで減るのに、Q = 25・2 kHz では 0.6 秒ほど。
        let mut least = f64::INFINITY;
        for _ in 0..200 {
            let mut silence = vec![[0.0; 2]; 480];
            chain.process(&effects, 48_000.0, &mut silence);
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
        let mut chain = Chain::FREE;
        assert_eq!(chain.slots.len(), effects.len());
        let heard = gains(&mut chain, &effects, &[8]);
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
            let mut chain = Chain::FREE;
            let mut out = input.to_vec();
            for block in out.chunks_mut(77) {
                chain.settle(effects, ramp_frames(48_000), 48_000.0);
                chain.process(effects, 48_000.0, block);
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
        let cases = whole.iter().chain(&clipped).map(std::slice::from_ref);
        for effects in cases.chain([&whole[..], &clipped]) {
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
}
