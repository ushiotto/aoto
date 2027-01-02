//! トラックのデバイスチェーン (音源のあとのエフェクト) の処理と、その状態の置き場。
//!
//! # 計画には目標値、状態はエンジン
//!
//! 計画 ([`crate::plan::RenderPlan`]) が決めるのは、デバイスの並びと、その設定値 (目標値) だけ
//! ([`DevicePlan`])。係数も、持ち越す状態も、エンジンが持つ。
//!
//! エンジンは、鳴らしている計画のトラックごとに [`Chain`] を 1 つ、その中にデバイスごとの置き場を 1 つ持つ。
//! 置き場は `DeviceId` に結びつき、次の 3 つを持つ:
//!
//! - **デバイスの状態** (フィルターの積分器、サンプルホールド、履歴) と、いまの値から作った計算。種類ごとに 1 つの値
//!   ([`Unit`]) なので、状態と計算の種類が食い違うことがない。
//! - **パラメータごとの、いまの値** ([`Smoothed`])。目標値が変わると、表 ([`aoto_core::ParamDescriptor::smoothing`]) が
//!   決める時間をかけてまっすぐ目標へ向かう。時間のないパラメータは、そのブロックの最初のフレームで切り替わる。
//! - **効いている割合** (門)。バイパスで、[`BYPASS`] の時間をかけて 0 と 1 のあいだを動く。
//!
//! だから、計画を取り替えても状態は途切れず、デバイスを並べ替えても (`device-move`) 状態はデバイスについていく
//! (下の「並べ替え」)。
//!
//! # 置き場は、制御側が、要るぶんだけ確保する
//!
//! 計画を作る側 (制御側) が、その計画のデバイスとちょうど同じ数・同じ大きさの、まっさらな置き場を一緒に作る
//! ([`Racks`])。音声スレッドは、計画を受け取ったブロックの先頭で:
//!
//! 1. 続けて鳴るデバイス (同じトラック・同じ ID・同じ種類) の中身を、新しい置き場の中身と**入れ替える** ([`Chain::follow`])。
//! 2. 新しい置き場を自分のものにし、古い置き場を (いなくなったデバイスの状態と、使わなかったまっさらなものごと) 計画に返す。
//!
//! どちらも、ポインタの入れ替えだけで、確保も解放もしない。返した置き場は、計画が使い終わって制御側に戻ったとき
//! ([`crate::exchange`])、そこで解放される。上限は 1 トラックに [`aoto_core::MAX_EFFECTS_PER_TRACK`] 個、
//! [`aoto_core::MAX_TRACKS`] トラック: それを超えるデバイスは、コマンドが型のあるエラー ([`aoto_core::ChainError::Full`]) で断る。
//!
//! - 計画にいなくなったデバイス (抜いた、トラックごと消えた) の状態は、捨てる。
//! - はじめて現れたデバイスの値は、目標値から始まる (向かう途中がない)。
//! - 同じ ID のデバイスが別の種類になって現れたら (コマンドでは起きない)、いなくなったデバイスと、はじめて現れたデバイスとして扱う。
//! - 余韻が終わったトラックの置き場は、まっさらに戻す (次に鳴らすとき、聞こえない残りを引きずらない)。
//!
//! # 並べ替え
//!
//! 鳴っているチェーンのデバイスを動かすと、前の並びと新しい並びの両方に通し、出てくる音を [`SWITCH`] かけてつなぐ
//! ([`Layer`])。新しい並びのデバイスは、動かしたフレームでの状態の写しから始まる。だから、状態はデバイスについていき、音は飛ばない。
//! 遅れのあるデバイスを持つチェーンでは、そのデバイスに残っていた音 (前の並びで通った分) が出きるまで待ってから、つなぎ始める。
//! つなぎ終えたら、前の並びは通さない。写す先は計画が持ってきたまっさらな置き場なので、確保も解放もしない。
//!
//! # バイパス
//!
//! バイパスを切り替えると、[`BYPASS`] の時間をかけて、通した音と通さない音をつなぐ (どの種類のデバイスも)。鳴らし始めから
//! バイパスしてあるデバイスは、最初から通さない。バイパスし終わったフィルター・EQ・ディレイ・リバーブ・コーラスは、履歴を消す
//! ([`Unit::shut`])。クラッシャーのサンプルホールドは、止めたときのまま残る。バイパス中に動かした値は、
//! 戻したときに、向かう途中なしで効く。
//!
//! # 遅れ
//!
//! 出力が入力より遅れるデバイスは、その数を [`latency`] で言う (種類だけで決まり、バイパス中も同じだけ遅れる)。
//! トラックのあいだの遅れは、音が合流するところでそろえる ([`crate::route`])。
//!
//! # 挿す・抜く
//!
//! 鳴っているチェーンにデバイスを挿す・抜くときは、どの種類でも、挿す前 (抜いたあと) の音と、[`SWITCH`] かけてつなぐ:
//! 音は飛ばない。遅れのあるデバイスは、履歴が溜まるのを待ってからつなぐ。抜いたデバイスの残響ややまびこも、[`SWITCH`] で消える
//! (残したければ、抜かずに、リターンに置く)。
//!
//! # 余韻
//!
//! 止めたトラックは、発音が鳴り終わったあとも無音を通し続け、出口にもう聞こえる音が出ないと言えたところ ([`INAUDIBLE`]) で、
//! 状態を捨てる ([`Chain::ring`])。長くても [`TAIL_LIMIT_SECONDS`] で、[`TAIL_FADE`] かけて消す。
//! デバイスが足すのは、これから先に出しうる大きさの上界 ([`Unit::reach`]) と、小さな音を大きくする割合 ([`Unit::gain`]) だけ。
//!
//! 終わりはデバイスごとに、前から順に来る ([`Chain::settle`]): 入力が無音で、自分も何も出さないデバイスは休む。休んだデバイスは
//! まっさらで、値を変えると、向かう途中なしで効く。だから、うしろに遅れのあるデバイスがあっても、鳴らし直したときの値は変わらない。
//!
//! # ブロックの切り方
//!
//! 値は 1 フレームずつ進み、向かっている途中のフレームでは、そのフレームの値で係数を作り直す。
//! だから、同じフレームで同じ計画に取り替えるかぎり、ブロックをどう切っても出力は 1 ビットも変わらない。

mod ceiling;
mod chorus;
mod crush;
mod delay;
mod drive;
mod dynamics;
mod effect;
mod eq;
mod filter;
mod gain;
mod history;
mod layers;
mod layout;
mod limiter;
mod racks;
mod reverb;
mod saturator;
mod sides;
mod slot;
mod smoothed;
mod svf;
mod tail;
mod unit;

use aoto_core::{
    Automated, Device, DeviceId, DeviceSettings, Host, Rack, RackChainId, SampleRate, Smoothing,
    TrackId, MAX_EFFECTS_PER_TRACK,
};

use crate::broken::Broken;
use crate::envelope::Drive;
use crate::route::{Cue, EdgePlan, Route, SWITCH};

use delay::ROUNDING;
pub use eq::eq_response_db;
pub(crate) use history::{Tanks, MAX_ALIVE};
use layers::{longest_cross, Layer, MAX_LAYERS};
use layout::Layout;
pub(crate) use layout::{effects_of, exit_of, is_passed, LayoutPlan, Layouts};
#[cfg(test)]
pub(crate) use layout::{LaneInput, RackInput};
pub(crate) use racks::{Racks, Resident};
pub(crate) use saturator::Tables;
pub(crate) use sides::Sides;
pub(crate) use slot::Acts;
#[cfg(test)]
pub(crate) use slot::MAX_VALUES;
use slot::{DeviceSlot, Footing, Joint};
pub(crate) use smoothed::Smoothed;
pub use tail::{TailBound, INAUDIBLE};
use unit::Unit;

#[cfg(doc)]
use crate::chain::tail::{TAIL_FADE, TAIL_LIMIT_SECONDS};

/// 1 トラックのエフェクトの数の上限。制御側が断る数 ([`aoto_core::MAX_DEVICES_PER_TRACK`]) と同じ定数から決まる。
pub(crate) const MAX_EFFECTS: usize = MAX_EFFECTS_PER_TRACK;

/// 1 つのチェーンの置き場の数の上限。計画にあるデバイスと、抜いている途中のデバイス。
const MAX_SLOTS: usize = 2 * MAX_EFFECTS;

/// 並べ替えの途中に、1 度に通すフレーム数の上限。
const PIECE: usize = 32;

/// バイパスを切り替えたとき、通した音と通さない音をつなぐ時間。
pub const BYPASS: Smoothing = Smoothing::Ramp { ms: 5 };

/// デバイスの出力が、入力より遅れるフレーム数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct LatencyFrames(u32);

impl LatencyFrames {
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// `settings` のデバイスの、`rate` での遅れ ([`effect::Effect::latency`])。バイパスにはよらない。ほかのトラックを鍵にするコンプレッサーだけは、
/// 鍵のほうが遅く着くとき、そのぶんを足して待つ ([`crate::route`])。
///
/// いまは、どのデバイスの遅れも、種類とレートだけで決まる。設定で変わるものを足すなら、線の長さ ([`crate::route::slowest_device`]) も
/// 決め直す。
#[must_use]
pub fn latency(settings: &DeviceSettings, rate: SampleRate) -> LatencyFrames {
    LatencyFrames(Unit::latency(settings, rate))
}

/// 計画の中のエフェクト 1 つ: どのデバイスか、バイパス中か、設定値 (エンジンが向かう目標値)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DevicePlan {
    pub(crate) id: DeviceId,
    /// 何番めに戻ったか ([`aoto_core::Runtime::arrived_at`])。同じ ID でも、消えて戻ったものは別のデバイス。
    pub(crate) arrived: u64,
    pub(crate) bypassed: bool,
    pub(crate) settings: DeviceSettings,
    /// 1 拍のフレーム数 (拍に合わせるディレイの間隔)。計画にあるのは曲の頭のもので、途中で変わる曲では、エンジンがいまのものにする
    /// ([`Chain::keep_time`])。
    pub(crate) beat: f64,
    /// 遅れ ([`latency`] に、鍵を待つぶんを足したもの)。
    pub(crate) delay: u32,
    /// 鍵の置き場 ([`Cue`]) の番号。ほかのトラックを鍵にしていなければ `None`。
    pub(crate) cue: Option<usize>,
}

impl DevicePlan {
    /// `racks` は、`device` のいるチェーンのもの。
    pub(crate) fn of(
        (device, racks): (&Device, &[Rack]),
        arrived: u64,
        beat: f64,
        delay: u32,
        cue: Option<usize>,
    ) -> Self {
        Self {
            arrived,
            beat,
            delay,
            cue,
            id: device.id,
            bypassed: is_passed(racks, device),
            settings: device.settings,
        }
    }

    /// 門の目標: 効いていれば 1、バイパス中なら 0。
    const fn gate(&self) -> f32 {
        if self.bypassed {
            0.0
        } else {
            1.0
        }
    }
}

/// 音をチェーンに通すときに、デバイスが見るもの。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Around<'a> {
    pub(crate) tables: &'a Tables,
    pub(crate) broken: &'a Broken,
    pub(crate) cues: &'a [Cue],
    /// 通す音の先頭が、鍵の置き場の何フレームめか。
    pub(crate) at: usize,
    /// トラックのエンベロープ。マスターにはない。
    pub(crate) drive: Option<Drive<'a>>,
    /// パッドが名指ししたチェーンに向かう音。ドラムのトラックだけ。`at` は、この中の位置でもある。
    pub(crate) sides: Option<&'a Sides>,
}

impl Around<'_> {
    /// `frames` フレームあとから。
    pub(crate) const fn later(self, frames: usize) -> Self {
        Self {
            at: self.at + frames,
            ..self
        }
    }

    /// `chain` に向かう音。
    fn to(&self, chain: RackChainId) -> Option<&[Frame]> {
        self.sides?.to(chain, self.at)
    }

    /// `plan` のデバイスの鍵の音。
    fn cue(&self, plan: &DevicePlan) -> &[Frame] {
        let cue = plan.cue.and_then(|cue| self.cues.get(cue));
        cue.map_or(&[], |cue| cue.from(self.at))
    }
}

/// ステレオの 1 フレーム (左、右)。チェーンの入口から出口まで、この形で通る。
pub(crate) type Frame = [f64; 2];

/// 有限でない値を 0 にしたもの。履歴のあるデバイスは、入口でこれを通す: 混ぜてからでは、残りの音まで失う。
#[inline]
fn finite(frame: Frame) -> Frame {
    frame.map(|x| if x.is_finite() { x } else { 0.0 })
}

/// `buf` を、`slots` に順に通す。先頭から続く休んでいるデバイスには、無音しか入らず、無音しか出ない。並べ替えで、
/// 鳴っているデバイスのうしろに来たものは、また働く。
fn pass(
    (slots, layout): (&mut [DeviceSlot], &mut Layout),
    around: Around<'_>,
    rate: SampleRate,
    buf: &mut [Frame],
) {
    if let Some(sides) = around.sides {
        sides.add_strays(around.at, buf, |chain| layout.takes(chain));
    }
    if !layout.is_serial() {
        layout.pass(slots, around, rate, buf);
        return;
    }
    for slot in slots.iter_mut().skip_while(|slot| slot.resting) {
        slot.resting = false;
        slot.process(around, rate, buf);
    }
}

/// トラック 1 つか、マスターの、エフェクトの置き場 (計画の並び順)。
#[derive(Debug)]
pub(crate) struct Chain {
    host: Host<TrackId>,
    rate: SampleRate,
    slots: Vec<DeviceSlot>,
    /// `slots` の、並列のところ。
    layout: Layout,
    /// 並べ替える前の並び (古い順に [`MAX_LAYERS`] 個まで)。
    layers: Vec<Layer>,
    /// 鳴っているトラックのものか (余韻だけが鳴っているものを含む)。偽なら、まっさら。
    live: bool,
    /// いま入ってくる音は、何フレーム前から鳴っているか。値は、それより前の時計を読まない: 出どころと一緒に鳴り始めたチェーンに
    /// はじめに入るのは、遅れのぶんの無音で、出どころの鳴り始めより前の音ではない。もう鳴っている音がつながったチェーンや、
    /// 挿したデバイスには、はじめから、遅れて届く音が入る。
    heard: u32,
    /// 余韻だけになってから、通したフレーム数。発音かクリップがあれば `None`。
    rung: Option<u64>,
    /// 余韻にかける音量。ふだんは 1。上限に着いた余韻を消すときだけ動く。
    fade: Smoothed,
    /// チェーンを出た音の行き先 ([`crate::route`])。
    pub(crate) route: Route,
}

#[cfg(test)]
impl Chain {
    /// 余韻が終わったか、休んでいるデバイスがあるか。
    pub(crate) fn is_quiet(&self) -> bool {
        !self.live || self.slots.iter().any(|slot| slot.resting)
    }

    /// デバイス `id` の `param` の、いまの値。
    pub(crate) fn value(&self, id: DeviceId, param: aoto_core::ParamId) -> Option<f64> {
        let slot = self.slots.iter().find(|slot| slot.plan.id == id)?;
        let kind = slot.plan.settings.kind();
        let index = kind.params().iter().position(|own| *own == param)?;
        let settled = slot.plan.settings.get(param)?.number();
        let mut wires = slot.wires.iter();
        if wires.any(|wire| wire.param == param && wire.settled) {
            return settled.map(f64::from);
        }
        slot.values.get(index).map(Smoothed::current)
    }
}

impl Chain {
    /// `effects` ([`MAX_EFFECTS`] 個まで) の、まっさらな置き場。確保する (制御側で呼ぶ)。
    pub(crate) fn new(
        host: Host<TrackId>,
        (effects, layout): (&[DevicePlan], &LayoutPlan),
        edges: &[EdgePlan],
        driven: &[Automated],
        tanks: &mut Tanks,
        rate: SampleRate,
    ) -> Self {
        let effects = effects.get(..MAX_EFFECTS).unwrap_or(effects);
        let delays: Vec<u32> = effects.iter().map(|plan| plan.delay).collect();
        // 抜いている途中のデバイスのぶんも、先に確保しておく。
        let mut slots = Vec::with_capacity(MAX_SLOTS);
        let arrivals = layout.arrivals(&delays);
        let effects = effects.iter().zip(arrivals);
        slots.extend(effects.map(|(plan, late)| DeviceSlot::new(*plan, late, driven, tanks, rate)));
        Self {
            host,
            rate,
            slots,
            layout: Layout::new(layout, &delays),
            layers: Vec::with_capacity(MAX_LAYERS),
            route: Route::new(edges, rate),
            live: false,
            heard: 0,
            rung: None,
            fade: Smoothed::at(1.0),
        }
    }

    /// `arrived` フレーム遅れて入る音を通すチェーン。
    pub(crate) fn fed_after(mut self, arrived: u32) -> Self {
        for slot in &mut self.slots {
            slot.late += arrived;
        }
        self
    }

    pub(crate) const fn host(&self) -> Host<TrackId> {
        self.host
    }

    /// 通しても、何も変わらないか: デバイスがない (抜ききったものだけが残っている)。
    fn is_bare(&self) -> bool {
        self.layout.is_serial()
            && self.slots.iter().all(DeviceSlot::is_gone)
            && !self.crossing()
            && !self.fade.ramping()
            && self.fade.current() >= 1.0
    }

    /// マスターのチェーン: すべてのトラックの和 `mixed` を通す。`fed` フレームめまで、どれかのトラックが鳴っていて、`steady` なら
    /// そのあとも続く。余韻の決まりは、ほかのチェーンと同じ ([`Self::ring`])。`wet` は、作業するところ (`mixed` と同じ長さ)。
    ///
    /// 出口はいつも [`crate::to_sample`]。デバイスがなくても通す: 抜いたデバイスが消えきるのはブロックの途中なので、通すかどうかを
    /// [`Self::is_bare`] で決めると、丸めるフレームがブロックの切り方で変わる (#288)。32-bit float の和をそのまま通すので、
    /// 変わるのは、非正規化数と、上限を超えた値だけ。
    pub(crate) fn master(
        &mut self,
        around: Around<'_>,
        tail: TailBound,
        (fed, steady): (usize, bool),
        mixed: &mut [[f32; 2]],
        wet: &mut [Frame],
    ) {
        if fed > 0 {
            // どの道も、出どころが鳴り始めたフレームから数える ([`Route::extent`]) ので、着く前から起きている。
            self.wake(0);
        }
        if !self.live {
            return;
        }
        let bare = self.is_bare();
        if !bare {
            for (wet, mixed) in wet.iter_mut().zip(mixed.iter()) {
                *wet = mixed.map(f64::from);
            }
        }
        let (sounding, silent) = wet.split_at_mut(fed.min(wet.len()));
        if !bare {
            self.process(around, sounding);
        }
        let mut lived = fed;
        if !steady {
            lived += self.ring(around.later(fed), tail, silent);
        }
        if bare {
            for frame in mixed.iter_mut().take(lived) {
                *frame = frame.map(|x| crate::to_sample(f64::from(x)));
            }
        } else {
            for (mixed, wet) in mixed.iter_mut().zip(wet).take(lived) {
                *mixed = wet.map(crate::to_sample);
            }
        }
        if !steady && !self.live {
            self.clear();
        }
    }

    /// 曲のテンポが途中で変わり、1 拍が `beat` フレームになった。拍に合わせるディレイは、テンポのつまみを動かしたときと同じに、新しい
    /// 間隔へつなぐ。並べ替える前の並び ([`Layer`]) は、消えるまで、いままでの間隔のまま。
    pub(crate) fn keep_time(&mut self, beat: f64) {
        for slot in &mut self.slots {
            slot.keep_time(beat, self.rate);
        }
    }

    /// まっさらに戻す (止まっているトラック)。確保も解放もしない。
    pub(crate) fn clear(&mut self) {
        self.finish();
        self.route.clear();
    }

    /// 余韻が終わった: エフェクトの状態を、まっさらに戻す。線に残った音 ([`Route`]) は、まだ出る。
    fn finish(&mut self) {
        if self.live {
            for slot in &mut self.slots {
                slot.restart(self.rate);
                slot.resting = false;
            }
            for layer in &mut self.layers {
                layer.finish();
            }
            self.layout.clear();
            self.live = false;
            self.rung = None;
            self.fade = Smoothed::at(1.0);
        }
    }

    /// 発音かクリップがある。余韻だけになっていたら、そこから戻る。`heard` は、入ってくる音が何フレーム前から鳴っているか
    /// ([`Self::heard`])。
    pub(crate) fn wake(&mut self, heard: u32) {
        if !self.live {
            self.heard = heard;
            for slot in &mut self.slots {
                slot.heard = heard;
            }
        }
        self.live = true;
        if self.rung.take().is_some() {
            let before = self.layers.iter_mut().flat_map(|layer| &mut layer.slots);
            for slot in before.chain(&mut self.slots) {
                slot.resting = false;
                if slot.footing == Footing::Fresh {
                    // 余韻の途中に挿してから、はじめて音が来る。
                    slot.heard = heard;
                }
            }
            self.restart_clocks();
            // 上限で消えかけていた余韻に、飛びを作らずに戻す。
            self.fade.aim(1.0, BYPASS.frames(self.rate));
        }
    }

    /// 止まっていたトラックが、鳴り始める: デバイスの時計を、頭から始める。発音の余韻がまだ通っていても、止めてからの長さによらず、
    /// 同じところから始まる。
    pub(crate) fn restart_clocks(&mut self) {
        let before = self.layers.iter_mut().flat_map(|layer| &mut layer.slots);
        for slot in before.chain(&mut self.slots) {
            slot.unit.restart_clock();
        }
    }

    /// 前の計画の、同じトラックの置き場 `old` の続きになる。続けているデバイスの中身を入れ替えるだけで、確保も解放もしない:
    /// いなくなったデバイスの状態は `old` に残り、`old` ごと制御側へ返る。`old` が鳴っていなければ、まっさらから始まる。
    /// 休んでいるデバイスも、余韻の途中ではじめて現れたデバイスも、まっさら: 新しい値は、向かう途中なしで効く。
    /// `place` は、いまの計画での、このトラックより後ろにあるトラックの位置。
    /// `cue` は、いまの計画での、デバイスの鍵の置き場の番号。
    pub(crate) fn follow(
        &mut self,
        old: &mut Self,
        place: impl Fn(TrackId) -> Option<usize>,
        cue: impl Fn(DeviceId) -> Option<usize>,
    ) {
        if old.is_active() {
            self.route.follow(&mut old.route, place, &cue);
        }
        if !old.live {
            return;
        }
        let joint = self.joint(old);
        let pushed = joint != Joint::Devices && old.is_heard();
        let own = (&mut *self.slots, self.layout.tail());
        ceiling::follow(own, old, pushed, self.rate);
        // ここまでに、鳴っているデバイスがあるか: なければ、新しく現れたデバイスには無音しか入らないので、つなぐものがない。
        let mut sounding = old.rung.is_none();
        for slot in &mut self.slots {
            let same = old.slots.iter_mut().find(|old| slot.is_of(old));
            if let Some(old) = same.filter(|old| !old.is_gone() && !old.resting) {
                match joint {
                    Joint::Devices => slot.follow(old, self.rate),
                    Joint::Reorder | Joint::Reshape => slot.branch_off(old, joint, self.rate),
                }
                sounding = true;
            } else if sounding {
                slot.enter(joint, old.heard, self.rate);
            } else {
                slot.resting = true;
            }
        }
        match joint {
            Joint::Reorder | Joint::Reshape => {
                let pairs = self.slots.iter().zip(&old.slots);
                let same = pairs.take_while(|(own, old)| own.is_of(old) && !old.leaving);
                self.layout.branch_off(&old.layout, same.count());
            }
            Joint::Devices => self.layout.follow(&mut old.layout, self.rate),
        }
        self.keep_layers(old, joint);
        let own = (&*self.slots, self.layout.tail());
        ceiling::renew(own, &mut self.layers, self.rate);
        if joint == Joint::Devices {
            // 並びごとつなぐときは、抜いたデバイスの音は、前の並びの中でつながる。
            self.keep_leaving(old);
        }
        // 前の並びと、抜いている途中のデバイスは、前の計画の番号を持っている。
        let before = self.layers.iter_mut().flat_map(|layer| &mut layer.slots);
        for slot in before.chain(&mut self.slots) {
            slot.plan.cue = cue(slot.plan.id);
        }
        self.live = true;
        self.heard = old.heard;
        self.rung = old.rung;
        self.fade = old.fade;
    }

    /// 抜いたデバイスを、音がつながるまで、`old` にいたところに残す。確保も解放もしない。消えて戻ったデバイスは、まっさらから始まる
    /// 別のもの: 前のものは、そのうしろで消す (前に置くと、消えかけの音が、戻ったものの履歴に入る)。いくつあっても、もとの順のまま:
    /// 中身が同じ計画がもう 1 度届いても、並びは変わらない。
    fn keep_leaving(&mut self, old: &mut Self) {
        let mut at = 0;
        let mut index = 0;
        while let Some(left) = old.slots.get(index) {
            if let Some(found) = self.slots.iter().position(|slot| slot.is_of(left)) {
                (at, index) = (found + 1, index + 1);
            } else if !left.is_gone() && !left.resting && self.slots.len() < self.slots.capacity() {
                let mut left = old.slots.remove(index);
                let returned = |slot: &DeviceSlot| {
                    !slot.leaving
                        && slot.plan.id == left.plan.id
                        && slot.plan.settings.kind() == left.plan.settings.kind()
                };
                if let Some(found) = self.slots.iter().position(returned) {
                    at = at.max(found + 1);
                }
                left.leave(self.rate);
                self.slots.insert(at.min(self.slots.len()), left);
                at += 1;
            } else {
                index += 1;
            }
        }
    }

    /// 余韻がないか: 無音を入れれば、ちょうど無音が出る。
    pub(crate) fn is_at_rest(&self) -> bool {
        let rests = |slots: &[DeviceSlot], layout: &Layout| {
            slots.iter().all(DeviceSlot::is_at_rest) && layout.is_drained()
        };
        let mut sounding = self.layers.iter().filter(|layer| layer.sounds());
        sounding.all(|layer| rests(&layer.slots, &layer.layout)) && rests(&self.slots, &self.layout)
    }

    /// 無音を通しても、音に出ないものも含めて、何も動かないか。`cues` は、このブロックの鍵の音。
    pub(crate) fn is_still(&self, cues: &[Cue]) -> bool {
        let still = |slot: &DeviceSlot| {
            let cue = slot.plan.cue.and_then(|cue| cues.get(cue));
            slot.is_gone()
                || (slot.unit.is_still(slot.is_shut()) && !cue.is_some_and(Cue::is_heard))
        };
        self.is_at_rest() && self.slots.iter().all(still)
    }

    /// 音を下げるデバイスごとの、直近にいちばん大きく下げた量 (dB)。
    pub(crate) fn reductions(&self) -> impl Iterator<Item = (DeviceId, f64)> + '_ {
        let slots = self.slots.iter().filter(|slot| !slot.leaving);
        slots.filter_map(|slot| Some((slot.plan.id, slot.unit.reduction()?)))
    }

    /// 向かう途中の値があるか。
    pub(crate) fn ramping(&self) -> bool {
        self.fade.ramping()
            || self.crossing()
            || self.layout.ramping()
            || self.slots.iter().any(DeviceSlot::moving)
    }

    /// 鳴っているか (余韻だけのときを含む)。遅らせている音は数えない。
    pub(crate) const fn is_live(&self) -> bool {
        self.live
    }

    /// 音が出うるか: 鳴っているか (余韻だけのときを含む)、鳴り終わっても、遅らせている音が残っている。
    pub(crate) fn is_active(&self) -> bool {
        self.live || self.route.is_draining()
    }

    /// 余韻も、向かう途中の値もないチェーンに、無音を `frames` フレーム通したのと同じ状態にする ([`Chain::process`] の代わり)。
    pub(crate) fn rest(&mut self, frames: usize) {
        self.pass_time(frames);
        for slot in &mut self.slots {
            if !slot.is_gone() {
                let shut = slot.is_shut();
                slot.unit.rest(frames, shut);
                slot.skip(frames, self.rate);
                #[cfg(debug_assertions)]
                slot.count(frames);
            }
        }
        self.route.rest(frames);
    }

    /// 入ってくる音が、`frames` フレーム進んだ。
    fn pass_time(&mut self, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.heard = self.heard.saturating_add(frames);
    }

    /// `buf` を、エフェクトに順に通す。
    pub(crate) fn process(&mut self, around: Around<'_>, buf: &mut [Frame]) {
        self.pass_time(buf.len());
        let done = self.cross(around, buf);
        let rest = buf.get_mut(done..).unwrap_or_default();
        if !rest.is_empty() {
            let slots = (&mut *self.slots, &mut self.layout);
            pass(slots, around.later(done), self.rate, rest);
        }
        if self.fade.ramping() || self.fade.current() < 1.0 {
            for frame in buf {
                self.fade.advance();
                *frame = frame.map(|x| x * self.fade.current());
            }
        }
    }
}

pub(crate) fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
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

/// 左右とも、ちょうど (正の) 0 か。
fn is_zero(frame: &Frame) -> bool {
    frame.iter().all(|x| x.to_bits() == 0)
}

/// 左右の、大きいほうの絶対値。
fn peak(frame: &Frame) -> f64 {
    let [left, right] = frame;
    left.abs().max(right.abs())
}

#[cfg(test)]
mod tests;
