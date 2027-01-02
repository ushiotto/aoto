//! エフェクトの表と、置き場の中身 ([`Unit`])。
//!
//! エフェクトを足すときは、下の表に名前を足す。足し忘れると、`Unit::new` の `match` が「`DeviceKind::…` がない」と言う。

use aoto_core::{DeviceKind, DeviceSettings, ParamId, SampleRate};

use super::chorus::Chorus;
use super::crush::Crush;
use super::delay::Delay;
use super::drive::Drive;
use super::dynamics::Compressor;
use super::effect::{Effect, Values};
use super::eq::Eq;
use super::filter::Filter;
use super::gain::Gain;
use super::limiter::Limiter;
use super::reverb::Reverb;
use super::saturator::Saturator;
use super::{Acts, Around, DevicePlan, Frame, Smoothed, Tanks};

/// 表から、[`Unit`] と、種類ごとの呼び分けを作る。`DeviceKind` の名前と、型の名前は、同じ。呼び分けは `match` で、間接呼び出しはない。
macro_rules! effects {
    (
        silent: $($silent:ident),+;
        in_place: $($small:ident),+;
        boxed: $($large:ident),+;
    ) => {
        /// デバイス 1 つの、持ち越す状態と、いまの値から作った計算 ([`Effect`])。種類ごとに variant が 1 つで、状態も計算もその中にある。
        ///
        /// 状態と計算を別々の値にしない: 別々だと「フィルターの状態に、クラッシャーの計算」という組が書けてしまい、
        /// その組をどう扱うか (前は、音を素通しした) を決めることになる。ここでは、その組が作れない。
        /// 計算は、値が動いたとき (計画が替わったときと、向かっている途中の 1 フレームごと) に作り直す ([`Unit::tune`])。
        /// ブロックごとには作り直さない (フィルターの係数は `tan`、音量は `powf` を使う)。
        ///
        /// 種類は、このファイルの外からは見えない: 外で「リミッターなら」と書く代わりに、[`Effect`] に聞く。
        #[derive(Debug)]
        pub(super) struct Unit(Any);

        #[derive(Debug)]
        enum Any {
            /// 何も持たず、何もしない (音源と、ノートを加工するデバイス)。
            Idle,
            $($small($small),)+
            $($large(Box<$large>),)+
        }

        impl Unit {
            /// [`Effect::fresh`]。
            pub(super) fn new(tanks: &mut Tanks, plan: &DevicePlan, rate: SampleRate) -> Self {
                Self(match plan.settings.kind() {
                    // エフェクトの置き場には来ない ([`aoto_core::ChainPart`])。
                    $(DeviceKind::$silent)|+ => Any::Idle,
                    $(DeviceKind::$small => Any::$small(Effect::fresh(tanks, plan, rate)),)+
                    $(DeviceKind::$large => Any::$large(Box::new(Effect::fresh(tanks, plan, rate))),)+
                })
            }

            /// [`Effect::BLENDS_ITSELF`]。
            const fn blends_itself(&self) -> bool {
                match &self.0 {
                    Any::Idle => false,
                    $(Any::$small(_) => $small::BLENDS_ITSELF,)+
                    $(Any::$large(_) => $large::BLENDS_ITSELF,)+
                }
            }

            /// [`Effect::HOLDS_CEILING`]。
            pub(super) const fn holds_ceiling(&self) -> bool {
                match &self.0 {
                    Any::Idle => false,
                    $(Any::$small(_) => $small::HOLDS_CEILING,)+
                    $(Any::$large(_) => $large::HOLDS_CEILING,)+
                }
            }

            /// [`Effect::SWEEPS`]。
            pub(super) const fn sweeps(&self) -> bool {
                match &self.0 {
                    Any::Idle => false,
                    $(Any::$small(_) => $small::SWEEPS,)+
                    $(Any::$large(_) => $large::SWEEPS,)+
                }
            }

            /// [`Effect::latency`]。
            pub(super) fn latency(settings: &DeviceSettings, rate: SampleRate) -> u32 {
                match settings.kind() {
                    $(DeviceKind::$silent)|+ => 0,
                    $(DeviceKind::$small => $small::latency(settings, rate),)+
                    $(DeviceKind::$large => $large::latency(settings, rate),)+
                }
            }

            /// [`Effect::acts`]。
            pub(super) fn acts(kind: DeviceKind, param: ParamId) -> Option<Acts> {
                match kind {
                    $(DeviceKind::$silent)|+ => None,
                    $(DeviceKind::$small => $small::acts(param),)+
                    $(DeviceKind::$large => $large::acts(param),)+
                }
            }

            /// [`Effect::sweep`]。
            pub(super) fn sweep(
                &mut self,
                buf: &mut [Frame],
                moved: u32,
                now: impl Fn(usize, usize) -> f64,
                rate: SampleRate,
            ) {
                match &mut self.0 {
                    Any::Idle => {}
                    $(Any::$small(own) => own.sweep(buf, moved, now, rate),)+
                    $(Any::$large(own) => own.sweep(buf, moved, now, rate),)+
                }
            }

            /// [`Effect::reads_within`]。
            #[cfg(debug_assertions)]
            pub(super) fn reads_within(&self, delay: u32, heard: u32) -> bool {
                match &self.0 {
                    Any::Idle => delay <= heard,
                    $(Any::$small(own) => own.reads_within(delay, heard),)+
                    $(Any::$large(own) => own.reads_within(delay, heard),)+
                }
            }

            /// [`Effect::copy_from`]。種類が違うことはない ([`super::DeviceSlot::is_of`])。
            pub(super) fn copy_from(&mut self, old: &Self) {
                match (&mut self.0, &old.0) {
                    $((Any::$small(own), Any::$small(old)) => own.copy_from(old),)+
                    $((Any::$large(own), Any::$large(old)) => own.copy_from(old),)+
                    _ => {}
                }
            }

            /// [`Effect::join`]。種類が違うことはない。
            pub(super) fn join(&mut self, twin: &Self, wait: u32, frames: u32) {
                match (&mut self.0, &twin.0) {
                    $((Any::$small(own), Any::$small(twin)) => own.join(twin, wait, frames),)+
                    $((Any::$large(own), Any::$large(twin)) => own.join(twin, wait, frames),)+
                    _ => {}
                }
            }

            /// [`Effect::grow`]。種類が違うことはない。
            pub(super) fn grow(&mut self, fresh: &mut Self) {
                match (&mut self.0, &mut fresh.0) {
                    $((Any::$small(own), Any::$small(fresh)) => own.grow(fresh),)+
                    $((Any::$large(own), Any::$large(fresh)) => own.grow(fresh),)+
                    _ => {}
                }
            }

            effects! { @each [$($small)+ $($large)+]
                fn clear(&mut self) { }
                fn shut(&mut self) { }
                fn settle_delay(&mut self) { }
                fn restart_clock(&mut self) { }
                fn rest(&mut self, frames: usize, shut: bool) { }
                fn fork(&mut self) { }
                fn hold(&mut self, frames: u32) { }
                fn follow_silence(&mut self) { }
                fn miss(&mut self) { }
                fn miss_for(&mut self, frames: u32) { }
            }
            effects! { @each [$($small)+ $($large)+]
                fn gliding(&self) -> bool { false }
                fn is_still(&self, shut: bool) -> bool { true }
                fn reduction(&self) -> Option<f64> { None }
                fn restrain(&self, share: f64, buf: &mut [Frame]) { }
            }

            /// [`Effect::is_at_rest`]。
            pub(super) fn is_at_rest(&self, shut: bool) -> bool {
                if shut && !self.blends_itself() {
                    return true;
                }
                match &self.0 {
                    Any::Idle => true,
                    $(Any::$small(own) => own.is_at_rest(),)+
                    $(Any::$large(own) => own.is_at_rest(),)+
                }
            }

            /// [`Effect::reach`]。
            pub(super) fn reach(&self, shut: bool, input: f64) -> f64 {
                if shut && !self.blends_itself() {
                    return input;
                }
                match &self.0 {
                    Any::Idle => input,
                    $(Any::$small(own) => own.reach(shut, input),)+
                    $(Any::$large(own) => own.reach(shut, input),)+
                }
            }

            /// [`Effect::gain`]。
            pub(super) fn gain(&self, shut: bool) -> f64 {
                if shut && !self.blends_itself() {
                    return 1.0;
                }
                match &self.0 {
                    Any::Idle => 1.0,
                    $(Any::$small(own) => own.gain(shut),)+
                    $(Any::$large(own) => own.gain(shut),)+
                }
            }

            /// [`Effect::tune`]。`values` は [`DeviceKind::params`] の順。
            pub(super) fn tune(&mut self, plan: &DevicePlan, values: &[Smoothed], rate: SampleRate) {
                let values = Values::new(plan.settings.kind().params(), values);
                match &mut self.0 {
                    Any::Idle => {}
                    $(Any::$small(own) => own.tune(plan, values, rate),)+
                    $(Any::$large(own) => own.tune(plan, values, rate),)+
                }
            }

            /// [`Effect::shape`]。
            fn shape(&mut self, around: Around<'_>, plan: &DevicePlan, gate: f64, buf: &mut [Frame]) {
                match &mut self.0 {
                    Any::Idle => {}
                    $(Any::$small(own) => own.shape(around, plan, gate, buf),)+
                    $(Any::$large(own) => own.shape(around, plan, gate, buf),)+
                }
            }
        }
    };

    // 引数をそのまま渡すだけの呼び分け。`{ }` の中は、`Idle` の答え。
    (@each $kinds:tt $(fn $name:ident($($me:tt)+) $(-> $out:ty)? { $($idle:expr)? })+) => {
        $(effects! { @one $kinds $name ($($me)+) ($($out)?) ($($idle)?) })+
    };
    (@one [$($kind:ident)+] $name:ident (&mut self $(, $arg:ident: $ty:ty)*) ($($out:ty)?) ($($idle:expr)?)) => {
        #[doc = concat!("[`Effect::", stringify!($name), "`]。")]
        pub(super) fn $name(&mut self $(, $arg: $ty)*) $(-> $out)? {
            effects! { @match (&mut self.0) [$($kind)+] $name ($($arg),*) ($($idle)?) }
        }
    };
    (@one [$($kind:ident)+] $name:ident (&self $(, $arg:ident: $ty:ty)*) ($($out:ty)?) ($($idle:expr)?)) => {
        #[doc = concat!("[`Effect::", stringify!($name), "`]。")]
        pub(super) fn $name(&self $(, $arg: $ty)*) $(-> $out)? {
            effects! { @match (&self.0) [$($kind)+] $name ($($arg),*) ($($idle)?) }
        }
    };
    (@match $me:tt [$($kind:ident)+] $name:ident $args:tt ($($idle:expr)?)) => {
        match $me {
            Any::Idle => { $($idle)? }
            $(Any::$kind(own) => own.$name $args,)+
        }
    };
}

effects! {
    // 音を通さない: 音源と、ノートを加工するデバイス。
    silent: Instrument, Scale, Chord, Arpeggiator;
    // 小さいものは、置き場にじかに。大きいものは箱に入れる: 置き場の大きさは、いちばん大きいものに合わせて、どのデバイスにも要る。
    in_place: Drive, Crush, Gain;
    boxed: Filter, Eq, Saturator, Delay, Reverb, Chorus, Compressor, Limiter;
}

/// 置き場の大きさを見張る: 毎ブロック、鳴っているトラックのすべてのデバイスを、順に読む。大きくなったら、増えたものを箱に入れられないか、
/// 先に考える。それでも要るなら、`scripts/bench-compare.sh` で確かめて、この数を直す。
const _: () = assert!(
    size_of::<Unit>() <= 72,
    "エフェクトの置き場が大きくなりました"
);

impl Unit {
    /// `buf` を、その場で加工する。`gate` は、デバイスが効いている割合。1 より小さければ、通す前の音とつなぐ。
    pub(super) fn run(
        &mut self,
        around: Around<'_>,
        plan: &DevicePlan,
        gate: f64,
        buf: &mut [Frame],
    ) {
        if self.blends_itself() || gate >= 1.0 {
            self.shape(around, plan, gate, buf);
        } else if gate > 0.0 {
            for frame in buf {
                let dry = *frame;
                self.shape(around, plan, 1.0, std::slice::from_mut(frame));
                for (x, dry) in frame.iter_mut().zip(dry) {
                    *x = dry + gate * (*x - dry);
                }
            }
        } else {
            self.miss();
        }
    }
}

/// テストが、中身をじかに見る。
#[cfg(test)]
impl Unit {
    pub(super) const fn filter(&self) -> Option<&Filter> {
        match &self.0 {
            Any::Filter(filter) => Some(&**filter),
            _ => None,
        }
    }

    pub(super) fn chorus(&mut self) -> Option<&mut Chorus> {
        match &mut self.0 {
            Any::Chorus(chorus) => Some(chorus),
            _ => None,
        }
    }

    pub(super) fn reverb(&mut self) -> Option<&mut Reverb> {
        match &mut self.0 {
            Any::Reverb(reverb) => Some(reverb),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 遅れるデバイスの値は、どれも、効くところが決まっている。書き忘れると、入口で効くことになり、エンベロープで動かしたときに音とずれる。
    #[test]
    fn every_value_of_an_effect_has_a_place_where_it_acts() {
        for kind in DeviceKind::ALL {
            if kind.part() != aoto_core::ChainPart::Audio {
                continue;
            }
            for param in kind.params() {
                assert!(
                    Unit::acts(kind, *param).is_some(),
                    "{kind:?} の {param:?} の効くところを、`Effect::acts` に書いてください"
                );
            }
        }
    }
}
