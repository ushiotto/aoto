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
mod delay;
mod dynamics;
mod eq;
mod history;
mod layout;
mod reverb;
mod saturator;
mod sides;

use std::cell::Cell;

use aoto_core::{
    Automated, Automation, Device, DeviceId, DeviceKind, DeviceSettings, Distortion, Filter, Host,
    ParamId, ParamValue, RackChainId, Range, SampleRate, Smoothing, TrackId, MAX_EFFECTS_PER_TRACK,
};

use crate::envelope::{
    coast, driven_ramp, Course, Cursor, Drive, Motion, Pace, Page, Reading, Score, RUN, SHORTEST,
};
pub(crate) use sides::Sides;

use crate::lfo::SongClock;
use crate::route::{slowest_device, Cue, EdgePlan, Route, SWITCH};
use crate::stream::Flow;

use ceiling::Grip;
use chorus::Chorus;
use delay::{Delay, ROUNDING};
use dynamics::{Compressor, Limiter};
pub use eq::eq_response_db;
use eq::Eq;
pub(crate) use history::{Tanks, MAX_ALIVE};
use layout::Layout;
pub(crate) use layout::{effects_of, exit_of, LayoutPlan, Layouts};
#[cfg(test)]
pub(crate) use layout::{LaneInput, RackInput};
use reverb::Reverb;
use saturator::Saturator;
pub(crate) use saturator::Tables;

/// 1 トラックのエフェクトの数の上限。制御側が断る数 ([`aoto_core::MAX_DEVICES_PER_TRACK`]) と同じ定数から決まる。
pub(crate) const MAX_EFFECTS: usize = MAX_EFFECTS_PER_TRACK;

/// 1 つのチェーンの置き場の数の上限。計画にあるデバイスと、抜いている途中のデバイス。
const MAX_SLOTS: usize = 2 * MAX_EFFECTS;

/// 並べ替えの途中で、つなぎ終えていない前の並びを、いくつまで鳴らしておくか。埋まっているあいだは、いまの並びはつなぎ始めずに待つ:
/// 次に変わったら、まだ聞こえていない、いまの並びが置き換わる。[`SWITCH`] のあいだにこれより多く並べ替えなければ、待たない。
const MAX_LAYERS: usize = 5;

/// 並べ替えの途中に、1 度に通すフレーム数の上限。
const PIECE: usize = 32;

/// バイパスを切り替えたとき、通した音と通さない音をつなぐ時間。
pub const BYPASS: Smoothing = Smoothing::Ramp { ms: 5 };

/// 止めたトラックの余韻の終わり: チェーンの出口に、これから先これより大きな音が出ないと言えたら、そこで切る (-140 dBFS)。
///
/// 24 bit の最下位ビット (-138.5 dBFS) より小さい。ストリップとマスターを上限 (+6 dB ずつ) にした
/// [`aoto_core::MAX_TRACKS`] トラックが、同じフレームで、同じ向きに切れても -92 dBFS で、16 bit の最下位ビットに届かない。
pub const INAUDIBLE: f64 = 1e-7;

/// 余韻の長さの上限 (秒)。止めてからこれだけ経っても聞こえるなら、[`TAIL_FADE`] で消す。
///
/// チェーン 1 つ (音の道の 1 段) ごとの上限: グループとリターンは、入ってくる音が終わってから数える。だから、いちばん長い道
/// (22 段) のどの段も上限まで鳴れば、止めてから終わるまで、合わせて約 660 秒。道の全体にかける上限はない (書き出しは、頼んだ長さで切る)。
/// 残響時間 (-60 dB まで) が 13 秒の残響なら、上限の前に [`INAUDIBLE`] まで下がる。
pub(crate) const TAIL_LIMIT_SECONDS: u32 = 30;

/// 上限に着いた余韻を消す時間。20 Hz の音でも 2 周期かかる。
pub(crate) const TAIL_FADE: Smoothing = Smoothing::Ramp { ms: 100 };

/// 止めたトラックの余韻を、どこまで待って、どれだけかけて消すか (フレーム)。発音とクリップがなくなってから
/// `limit + fade` フレームめで、必ず終わる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TailBound {
    /// 余韻だけになってから、消し始めるまで。
    pub limit: u32,
    /// 消し始めてから、消しきるまで。
    pub fade: u32,
}

impl TailBound {
    /// エンジンが使う長さ ([`TAIL_LIMIT_SECONDS`] と [`TAIL_FADE`])。
    #[must_use]
    pub fn at(rate: SampleRate) -> Self {
        Self {
            limit: TAIL_LIMIT_SECONDS.saturating_mul(rate.hz()),
            fade: TAIL_FADE.frames(rate),
        }
    }

    fn end(self) -> u64 {
        u64::from(self.limit) + u64::from(self.fade)
    }
}

/// 余韻が終わったかを見る間隔 (止めてからのフレーム数で数えるので、ブロックの切り方によらない)。
const TAIL_CHECK_FRAMES: u64 = 64;

/// デバイスの出力が、入力より遅れるフレーム数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct LatencyFrames(u32);

impl LatencyFrames {
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// `kind` のデバイスの、`rate` での遅れ。設定にも、バイパスにもよらない。ほかのトラックを鍵にするコンプレッサーだけは、鍵のほうが
/// 遅く着くとき、そのぶんを足して待つ ([`crate::route`])。
#[must_use]
pub const fn latency(kind: DeviceKind, rate: SampleRate) -> LatencyFrames {
    match kind {
        DeviceKind::Scale
        | DeviceKind::Chord
        | DeviceKind::Arpeggiator
        | DeviceKind::Instrument
        | DeviceKind::Drive
        | DeviceKind::Crush
        | DeviceKind::Filter
        | DeviceKind::Gain
        | DeviceKind::Eq
        | DeviceKind::Delay
        | DeviceKind::Reverb
        | DeviceKind::Chorus => LatencyFrames(0),
        DeviceKind::Saturator => LatencyFrames(saturator::LATENCY_FRAMES),
        DeviceKind::Compressor | DeviceKind::Limiter => {
            LatencyFrames(dynamics::lookahead_frames(rate))
        }
    }
}

/// 計画の中のエフェクト 1 つ: どのデバイスか、バイパス中か、設定値 (エンジンが向かう目標値)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DevicePlan {
    pub(crate) id: DeviceId,
    /// 何番めに戻ったか ([`aoto_core::Runtime::arrived_at`])。同じ ID でも、消えて戻ったものは別のデバイス。
    pub(crate) arrived: u64,
    pub(crate) bypassed: bool,
    pub(crate) settings: DeviceSettings,
    /// 1 拍のフレーム数 (拍に合わせるディレイの間隔)。
    pub(crate) beat: f64,
    /// 遅れ ([`latency`] に、鍵を待つぶんを足したもの)。
    pub(crate) delay: u32,
    /// 鍵の置き場 ([`Cue`]) の番号。ほかのトラックを鍵にしていなければ `None`。
    pub(crate) cue: Option<usize>,
}

impl DevicePlan {
    pub(crate) const fn of(
        device: &Device,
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
            bypassed: device.bypassed,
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
    const fn later(self, frames: usize) -> Self {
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

/// パラメータ 1 つの、いまの値と、向かっている目標値。
#[derive(Debug, Clone, Copy)]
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

    /// 目標値に着くまでのフレーム数。
    pub(crate) const fn left(&self) -> u32 {
        self.left
    }

    /// `target` に着いている値。
    pub(crate) const fn at(target: f32) -> Self {
        Self {
            current: target as f64,
            target,
            step: 0.0,
            left: 0,
        }
    }

    /// いますぐ `target` にする。
    pub(crate) fn snap(&mut self, target: f32) {
        *self = Self::at(target);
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

    /// まとめて動かしたあとで、途中のフレームの値 `current` を見せる。最後のフレームの値を見せれば、もとに戻る。
    pub(crate) const fn show(&mut self, current: f64) {
        self.current = current;
    }

    /// これからの `frames` フレームで、動いている目標 ([`Self::chase`]) に追いつく。
    pub(crate) const fn hurry(&mut self, frames: u32) {
        self.left = frames;
    }

    /// 動いている目標 `target` を、1 フレームぶん追う (エンベロープの値)。追いついているあいだは、いつも `target` ちょうど。
    /// 途中なら、残りのフレームで割ったぶんだけ、目盛りの上で寄る。どのフレームでも、`pace` より速くは動かない: 目標が逃げれば、
    /// 着くのが遅れる。
    pub(crate) fn chase(&mut self, target: f32, pace: &Pace) {
        let next = (pace.ramp > 0).then(|| pace.toward(self.current, target.into(), self.left));
        let Some(next) = next.flatten() else {
            self.snap(target);
            return;
        };
        self.current = next;
        self.left = self.left.saturating_sub(1).max(1);
        self.target = target;
        self.step = 0.0;
    }

    /// 追うのをやめて、`target` へ `frames` フレームかけて向かう。
    pub(crate) fn release(&mut self, target: f32, frames: u32) {
        let from = self.current;
        self.snap(target);
        if from.to_bits() != self.current.to_bits() && frames > 0 {
            self.step = (self.current - from) / f64::from(frames);
            (self.current, self.left) = (from, frames);
        }
    }

    /// いますぐ、向かっている目標値にする。
    pub(crate) fn arrive(&mut self) {
        self.snap(self.target);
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
/// 計算は、値が動いたとき (計画が替わったときと、向かっている途中の 1 フレームごと) に作り直す ([`Unit::tune`])。
/// ブロックごとには作り直さない (フィルターの係数は `tan`、音量は `powf` を使う)。
#[derive(Debug)]
enum Unit {
    /// 何も持たず、何もしない (音源)。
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
    /// フィルター。`None` ならフィルターなし (積分器は空)。
    Filter {
        ic1: Frame,
        ic2: Frame,
        svf: Option<Svf>,
    },
    Gain(f64),
    /// 大きいものは箱に入れる: 置き場の大きさは、そこにいるデバイスの種類で決まる。
    Eq(Box<Eq>),
    Saturator(Box<Saturator>),
    Delay(Box<Delay>),
    Reverb(Box<Reverb>),
    Chorus(Box<Chorus>),
    Compressor(Box<Compressor>),
    Limiter(Box<Limiter>),
}

impl Unit {
    /// `kind` のデバイスの、まっさらな状態。計算は、[`Unit::tune`] が作る。確保する (制御側で呼ぶ)。
    fn new(plan: &DevicePlan, tanks: &mut Tanks, rate: SampleRate) -> Self {
        match plan.settings.kind() {
            // エフェクトの置き場には来ない ([`aoto_core::ChainPart`])。
            DeviceKind::Scale
            | DeviceKind::Chord
            | DeviceKind::Arpeggiator
            | DeviceKind::Instrument => Self::Idle,
            DeviceKind::Drive => Self::Drive(None),
            DeviceKind::Crush => Self::Crush {
                phase: 1.0,
                held: [0.0; 2],
                per_sample: 0.0,
                step: None,
            },
            DeviceKind::Filter => Self::Filter {
                ic1: [0.0; 2],
                ic2: [0.0; 2],
                svf: None,
            },
            DeviceKind::Gain => Self::Gain(1.0),
            DeviceKind::Eq => Self::Eq(Box::new(Eq::new())),
            DeviceKind::Saturator => Self::Saturator(Box::new(Saturator::new())),
            DeviceKind::Delay => Self::Delay(Box::new(Delay::new(tanks, plan, rate))),
            DeviceKind::Reverb => Self::Reverb(Box::new(Reverb::new(tanks, plan, rate))),
            DeviceKind::Chorus => Self::Chorus(Box::new(Chorus::new(tanks, plan, rate))),
            DeviceKind::Compressor => Self::Compressor(Box::new(Compressor::new(plan, rate))),
            DeviceKind::Limiter => Self::Limiter(Box::new(Limiter::new(rate))),
        }
    }

    /// 同じ種類の `old` の写しにする。確保も解放もしない: 箱の中身は、箱の中へ写す。長い履歴は写さず、同じ置き場を使う
    /// (`old` もまだ鳴らすなら、[`Unit::fork`] する)。
    fn copy_from(&mut self, old: &Self) {
        match (self, old) {
            (Self::Eq(own), Self::Eq(old)) => own.clone_from(old),
            (Self::Saturator(own), Self::Saturator(old)) => own.clone_from(old),
            (Self::Delay(own), Self::Delay(old)) => own.continue_from(old),
            (Self::Reverb(own), Self::Reverb(old)) => own.continue_from(old),
            (Self::Chorus(own), Self::Chorus(old)) => own.continue_from(old),
            (Self::Compressor(own), Self::Compressor(old)) => own.copy_from(old),
            (Self::Limiter(own), Self::Limiter(old)) => own.copy_from(old),
            // 種類が違うことはない ([`DeviceSlot::is_of`])。
            (
                _,
                Self::Idle
                | Self::Eq(_)
                | Self::Saturator(_)
                | Self::Delay(_)
                | Self::Reverb(_)
                | Self::Chorus(_)
                | Self::Compressor(_)
                | Self::Limiter(_),
            ) => {}
            (own, Self::Drive(drive)) => *own = Self::Drive(*drive),
            (own, Self::Gain(gain)) => *own = Self::Gain(*gain),
            (
                own,
                &Self::Crush {
                    phase,
                    held,
                    per_sample,
                    step,
                },
            ) => {
                *own = Self::Crush {
                    phase,
                    held,
                    per_sample,
                    step,
                };
            }
            (own, &Self::Filter { ic1, ic2, svf }) => *own = Self::Filter { ic1, ic2, svf },
        }
    }

    /// 前の計画の、同じデバイスの中身を、入れ替えて受け取った。`fresh` は、この計画が持ってきた、まっさらなもの。
    /// 計画で大きさの決まるものが足りなければ、`fresh` のものに移す。確保も解放もしない。
    fn grow(&mut self, fresh: &mut Self) {
        if let (Self::Compressor(own), Self::Compressor(fresh)) = (self, fresh) {
            own.grow(fresh);
        }
    }

    /// 遅らせる長さを、向かう途中なしで、計画のものにする。
    fn settle_delay(&mut self) {
        if let Self::Compressor(compressor) = self {
            compressor.settle_delay();
        }
    }

    /// 並べ替えの前の並びに残る。長い履歴の置き場は、新しい並びが続けて使う。
    fn fork(&mut self) {
        match self {
            Self::Delay(delay) => delay.fork(),
            Self::Reverb(reverb) => reverb.fork(),
            Self::Chorus(chorus) => chorus.fork(),
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_)
            | Self::Saturator(_)
            | Self::Compressor(_)
            | Self::Limiter(_) => {}
        }
    }

    /// 前の並びに残った、同じデバイスの枝 `twin` が覚える音から、自分が覚える音へ、少しずつつなぐ。
    fn join(&mut self, twin: &Self, wait: u32, frames: u32) {
        match (self, twin) {
            (Self::Delay(own), Self::Delay(twin)) => own.join(twin, wait, frames),
            (Self::Reverb(own), Self::Reverb(twin)) => own.join(twin, wait, frames),
            (Self::Chorus(own), Self::Chorus(twin)) => own.join(twin, wait, frames),
            (
                _,
                Self::Idle
                | Self::Drive(_)
                | Self::Crush { .. }
                | Self::Filter { .. }
                | Self::Gain(_)
                | Self::Eq(_)
                | Self::Saturator(_)
                | Self::Delay(_)
                | Self::Reverb(_)
                | Self::Chorus(_)
                | Self::Compressor(_)
                | Self::Limiter(_),
            ) => {}
        }
    }

    /// 覚える音を、少なくともこの `frames` フレームのあいだは、つなぎ始めない ([`Self::join`])。
    fn hold(&mut self, frames: u32) {
        match self {
            Self::Delay(delay) => delay.hold(frames),
            Self::Reverb(reverb) => reverb.hold(frames),
            Self::Chorus(chorus) => chorus.hold(frames),
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_)
            | Self::Saturator(_)
            | Self::Compressor(_)
            | Self::Limiter(_) => {}
        }
    }

    /// 履歴の読みどころを、つないでいる途中か。
    fn gliding(&self) -> bool {
        match self {
            Self::Delay(delay) => delay.gliding(),
            Self::Reverb(reverb) => reverb.gliding(),
            Self::Chorus(chorus) => chorus.gliding(),
            Self::Compressor(compressor) => compressor.gliding(),
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_)
            | Self::Saturator(_)
            | Self::Limiter(_) => false,
        }
    }

    /// 持ち越す状態を、まっさらに戻す。確保も解放もしない。
    fn clear(&mut self) {
        match self {
            Self::Idle | Self::Drive(_) | Self::Gain(_) => {}
            Self::Crush { phase, held, .. } => {
                *phase = 1.0;
                *held = [0.0; 2];
            }
            Self::Filter { ic1, ic2, .. } => {
                *ic1 = [0.0; 2];
                *ic2 = [0.0; 2];
            }
            Self::Eq(eq) => eq.clear(),
            Self::Saturator(saturator) => saturator.clear(),
            Self::Delay(delay) => delay.clear(),
            Self::Reverb(reverb) => reverb.clear(),
            Self::Chorus(chorus) => chorus.clear(),
            Self::Compressor(compressor) => compressor.clear(),
            Self::Limiter(limiter) => limiter.clear(),
        }
    }

    /// ここまでは無音だった (余韻が終わった): 前に聞き逃した音 ([`Self::miss`]) は、もう読まれない。
    fn follow_silence(&mut self) {
        match self {
            Self::Chorus(chorus) => chorus.follow_silence(),
            Self::Delay(delay) => delay.entrance().open(),
            Self::Reverb(reverb) => reverb.entrance().open(),
            _ => {}
        }
    }

    /// 音が、このデバイスを通らずに過ぎていく (バイパスしきっている)。
    fn miss(&mut self) {
        match self {
            Self::Chorus(chorus) => chorus.shut(),
            Self::Delay(delay) => delay.entrance().close_for(0),
            Self::Reverb(reverb) => reverb.entrance().close_for(0),
            _ => {}
        }
    }

    /// 鳴っている途中に挿したか、バイパスを解いた。並びが聞こえ始めるまでの `frames` フレームのあいだは、動かしたデバイスや道の線に残っている音が
    /// 出きる途中で、来る音の時刻が飛ぶことがある。覚えるデバイスは、その音を、あとから聞かせない。
    fn miss_for(&mut self, frames: u32) {
        match self {
            Self::Chorus(chorus) => chorus.miss_for(frames),
            Self::Delay(delay) => delay.entrance().close_for(frames),
            Self::Reverb(reverb) => reverb.entrance().close_for(frames),
            _ => {}
        }
    }

    /// いまの値 `values` ([`DeviceKind::params`] の順) での計算を作る。持ち越す状態は変えない。
    fn tune(&mut self, plan: &DevicePlan, values: &[Smoothed], sample_rate: SampleRate) {
        let settings = &plan.settings;
        let rate = f64::from(sample_rate.hz());
        let params = settings.kind().params();
        let value = |param: ParamId| {
            let mut pairs = params.iter().zip(values);
            let found = pairs.find(|(own, _)| **own == param);
            found.map_or(0.0, |(_, value)| value.current())
        };
        // 状態は、いつも同じ設定の種類から作り ([`DeviceSlot::new`])、同じ種類どうしでしか入れ替えないので、設定の種類は
        // 合っている。場合分けは `Unit` だけでする: 種類を足したら、ここに書くまでコンパイルできない。
        match self {
            Self::Idle => {}
            Self::Drive(drive) => {
                let DeviceSettings::Drive { distortion, .. } = settings else {
                    return;
                };
                let db = value(ParamId::DriveDb);
                *drive = (db > 0.0).then(|| (*distortion, db_to_gain(db)));
            }
            Self::Crush {
                per_sample, step, ..
            } => {
                let DeviceSettings::Crush { crush_bits, .. } = settings else {
                    return;
                };
                let levels = (*crush_bits > 0)
                    .then(|| 1u32.checked_shl(u32::from(*crush_bits)))
                    .flatten();
                *per_sample = value(ParamId::CrushRateHz) / rate;
                *step = levels.map(|levels| 2.0 / f64::from(levels));
            }
            Self::Filter { ic1, ic2, svf } => {
                let DeviceSettings::Filter { filter, .. } = settings else {
                    return;
                };
                let (cutoff, resonance) = (value(ParamId::CutoffHz), value(ParamId::Resonance));
                *svf = Svf::new(*filter, cutoff, resonance, rate);
                if svf.is_none() {
                    // 残しておくと、戻したときに、オフにした瞬間の続きが鳴り出す。
                    (*ic1, *ic2) = ([0.0; 2], [0.0; 2]);
                }
            }
            Self::Gain(gain) => *gain = db_to_gain(value(ParamId::GainDb)),
            Self::Eq(eq) => eq.tune(values, rate),
            Self::Saturator(saturator) => {
                let DeviceSettings::Saturator { sat_shape, .. } = settings else {
                    return;
                };
                let blend = ParamId::SatShape.descriptor().smoothing;
                saturator.bend_as(*sat_shape, blend.frames(sample_rate));
                saturator.tune(
                    value(ParamId::SatDriveDb),
                    value(ParamId::SatOutputDb),
                    value(ParamId::SatMix),
                );
            }
            Self::Delay(delay) => {
                let DeviceSettings::Delay(settings) = settings else {
                    return;
                };
                delay.tune(settings, value, plan.beat, sample_rate);
            }
            Self::Reverb(reverb) => {
                let DeviceSettings::Reverb(settings) = settings else {
                    return;
                };
                reverb.tune(settings, value, sample_rate);
            }
            Self::Chorus(chorus) => chorus.tune(value, sample_rate),
            Self::Compressor(unit) => {
                unit.tune(value, plan);
            }
            Self::Limiter(limiter) => {
                limiter.tune(value);
            }
        }
    }

    /// 効いている割合 (門) を、デバイスが自分で使うか。元の音も遅らせてつなぐデバイスがそうする: バイパスしきっていても
    /// 音 (遅らせている音) を持っているので、通さなければならない。`false` なら、[`Unit::run`] が元の音とつなぎ、
    /// バイパスしきっているあいだは通さない。
    const fn blends_itself(&self) -> bool {
        match self {
            Self::Saturator(_) | Self::Compressor(_) | Self::Limiter(_) => true,
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_)
            | Self::Delay(_)
            | Self::Reverb(_)
            | Self::Chorus(_) => false,
        }
    }

    /// バイパスし終わった。戻したときに前の音を出さないデバイスは、ここで状態を消す。確保も解放もしない。
    fn shut(&mut self) {
        match self {
            Self::Eq(eq) => eq.clear(),
            Self::Filter { ic1, ic2, .. } => {
                *ic1 = [0.0; 2];
                *ic2 = [0.0; 2];
            }
            // 凍らせておくと、戻した瞬間に、止めたときのやまびこや残響の続きが鳴る。流し続けると、聞こえないのに計算だけが要る。
            Self::Delay(delay) => delay.clear(),
            Self::Reverb(reverb) => reverb.clear(),
            // 揺れの位置は、止めたときのまま残す (クラッシャーの時計と同じ)。
            Self::Chorus(chorus) => chorus.shut(),
            // 遅らせている音は残す。下げる量は、戻したところから付け直す。
            Self::Compressor(compressor) => compressor.shut(),
            Self::Limiter(limiter) => limiter.shut(),
            // クラッシャーは、止めたときのまま残す。サチュレーターの歪ませるほうの履歴は、戻すときに、遅らせている音から作り直す。
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Gain(_)
            | Self::Saturator(_) => {}
        }
    }

    /// 余韻も、取り込んだままの値もないか: 0 を入れれば、ちょうど 0 が出る (出力に使わない状態は数えない)。
    /// `shut` は、バイパスしきっているか。
    fn is_at_rest(&self, shut: bool) -> bool {
        if shut && !self.blends_itself() {
            return true;
        }
        let zero = |frame: &Frame| frame.iter().all(|x| x.to_bits() == 0);
        match self {
            Self::Idle | Self::Drive(_) | Self::Gain(_) | Self::Filter { svf: None, .. } => true,
            Self::Crush {
                held, per_sample, ..
            } => *per_sample <= 0.0 || zero(held),
            Self::Filter { ic1, ic2, .. } => zero(ic1) && zero(ic2),
            Self::Eq(eq) => eq.is_at_rest(),
            Self::Saturator(saturator) => saturator.is_at_rest(),
            Self::Delay(delay) => delay.is_at_rest(),
            Self::Reverb(reverb) => reverb.is_at_rest(),
            Self::Chorus(chorus) => chorus.is_at_rest(),
            Self::Compressor(compressor) => compressor.is_at_rest(),
            Self::Limiter(limiter) => limiter.is_at_rest(),
        }
    }

    /// 無音を通しても、音に出ないものも含めて、もう何も動かないか (時計は [`Self::rest`] が進める)。[`Self::is_at_rest`] だけでは、
    /// 0 しか出さないあいだも戻っていく、下げる量が分からない。
    fn is_still(&self, shut: bool) -> bool {
        match self {
            Self::Compressor(compressor) => compressor.is_still(shut),
            Self::Limiter(limiter) => limiter.is_still(shut),
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_)
            | Self::Saturator(_)
            | Self::Delay(_)
            | Self::Reverb(_)
            | Self::Chorus(_) => self.is_at_rest(shut),
        }
    }

    /// このデバイスを通さない音 `buf` に、天井のあるデバイスなら、天井を割合 `share` だけ効かせる。
    fn restrain(&self, share: f64, buf: &mut [Frame]) {
        if let Self::Limiter(limiter) = self {
            for frame in buf {
                limiter.restrain(share, frame);
            }
        }
    }

    /// 直近に、いちばん大きく下げた量 (dB)。下げないデバイスでは `None`。
    fn reduction(&self) -> Option<f64> {
        match self {
            Self::Compressor(compressor) => Some(compressor.reduction()),
            Self::Limiter(limiter) => Some(limiter.reduction()),
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_)
            | Self::Saturator(_)
            | Self::Delay(_)
            | Self::Reverb(_)
            | Self::Chorus(_) => None,
        }
    }

    /// これから先、このデバイスから出うる、いちばん大きな音 (絶対値の上界)。入力は、これから先 `input` を超えないとする。
    /// 値は、もう動いていないとする。`shut` は、バイパスしきっているか。
    ///
    /// 止めたトラックの余韻は、これをチェーンの順にたどった、出口での大きさで終わりを決める ([`Chain::ring`])。だから、
    /// うしろに音を大きくするデバイスがあれば、前のデバイスの余韻は、そのぶん長く待つ。小さくなってもまた鳴るもの
    /// (うなり、やまびこの間) は、いまの出力ではなく、持っている状態から見積もる。
    fn reach(&self, shut: bool, input: f64) -> f64 {
        if shut && !self.blends_itself() {
            return input;
        }
        match self {
            Self::Idle | Self::Drive(None) | Self::Filter { svf: None, .. } => input,
            // 折り返しても切っても、入った大きさを超えず、1 も超えない。ただし折り返しは、1 を足してから引くので、1 の刻みに丸まる
            // (とても小さな音では、入った大きさより大きくなる)。
            Self::Drive(Some((Distortion::Fold, gain))) if input > 0.0 => {
                (input * gain * ROUNDING + f64::EPSILON).min(1.0)
            }
            Self::Drive(Some((_, gain))) => (input * gain).min(1.0),
            Self::Crush {
                held,
                per_sample,
                step,
                ..
            } => {
                let held = if *per_sample > 0.0 {
                    peak(held).max(input)
                } else {
                    input
                };
                match step {
                    // 段の半分に届かない音は、0 に丸まる。届く音は、多くても 2 倍に丸まる。
                    Some(step) if held < step / 2.0 => 0.0,
                    Some(_) => held * 2.0,
                    None => held,
                }
            }
            Self::Filter {
                ic1,
                ic2,
                svf: Some(svf),
            } => ring_reach(svf.k, svf.mix(), ic1, ic2, input) * ROUNDING,
            Self::Gain(gain) => input * gain,
            Self::Eq(eq) => eq.reach(input) * ROUNDING,
            Self::Saturator(saturator) => saturator.reach(shut, input) * ROUNDING,
            Self::Delay(delay) => delay.reach(input),
            Self::Reverb(reverb) => reverb.reach(input),
            Self::Chorus(chorus) => chorus.reach(input),
            Self::Compressor(compressor) => compressor.reach(shut, input),
            Self::Limiter(limiter) => limiter.reach(shut, input),
        }
    }

    /// 入力の小さな違いが、出力で大きくなる割合の上界。持っている状態にはよらない: 前のデバイスの消えかけた余韻が、
    /// このデバイスを通ったあとに、どれだけの大きさになるかを見積もる ([`Chain::at_rest`])。
    /// 値は、もう動いていないとする。`shut` は、バイパスしきっているか。
    fn gain(&self, shut: bool) -> f64 {
        if shut && !self.blends_itself() {
            return 1.0;
        }
        match self {
            // 段は、違いを大きくしない (丸める境をまたぐフレームが、わずかに動くだけ)。
            Self::Idle
            | Self::Drive(None)
            | Self::Filter { svf: None, .. }
            | Self::Crush { .. } => 1.0,
            Self::Drive(Some((_, gain))) | Self::Gain(gain) => *gain,
            Self::Filter { svf: Some(svf), .. } => driven(svf.k, svf.mix()),
            Self::Eq(eq) => eq.gain(),
            Self::Saturator(saturator) => saturator.gain(shut),
            Self::Delay(delay) => delay.gain(),
            Self::Reverb(reverb) => reverb.gain(),
            Self::Chorus(chorus) => chorus.gain(),
            Self::Compressor(compressor) => compressor.gain(shut),
            Self::Limiter(limiter) => limiter.gain(shut),
        }
    }

    /// 余韻だけになっていたチェーンに、また音が入る。まだ休んでいないデバイスの時計も、頭から始める: 鳴らし直した音の刻みが、
    /// 前の音の余韻がどこまで進んでいたかによらない。
    fn restart_clock(&mut self) {
        match self {
            Self::Crush { phase, .. } => *phase = 1.0,
            Self::Chorus(chorus) => chorus.restart(),
            // 時計を持たない。
            Self::Idle
            | Self::Drive(_)
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_)
            | Self::Saturator(_)
            | Self::Delay(_)
            | Self::Reverb(_)
            | Self::Compressor(_)
            | Self::Limiter(_) => {}
        }
    }

    /// 余韻のないデバイス ([`Self::is_at_rest`]) に、無音を `frames` フレーム通したのと同じだけ、時計を進める。
    /// 1 フレームずつ足す: まとめて掛けると、丸めが変わる。`shut` は、バイパスしきっているか。
    fn rest(&mut self, frames: usize, shut: bool) {
        match self {
            Self::Compressor(compressor) => compressor.rest(frames, shut),
            Self::Limiter(limiter) => limiter.rest(frames, shut),
            // ほかは、バイパスしきっていれば、時計も止まっている。
            _ if shut => {}
            Self::Crush {
                phase, per_sample, ..
            } if *per_sample > 0.0 => {
                for _ in 0..frames {
                    if *phase >= 1.0 {
                        *phase -= phase.floor();
                    }
                    *phase += *per_sample;
                }
            }
            Self::Saturator(saturator) => saturator.settle(),
            Self::Chorus(chorus) => chorus.rest(frames),
            Self::Delay(delay) => delay.entrance().rest(frames),
            Self::Reverb(reverb) => reverb.entrance().rest(frames),
            // 時計を持たない。
            Self::Idle
            | Self::Drive(_)
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain(_)
            | Self::Eq(_) => {}
        }
    }

    /// `buf` を、その場で加工する。左右は、同じ計算を別々の状態で通る (片方の音は、もう片方に入らない)。
    /// `gate` は、デバイスが効いている割合。1 より小さければ、通す前の音とつなぐ。
    fn run(&mut self, around: Around<'_>, plan: &DevicePlan, gate: f64, buf: &mut [Frame]) {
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

    /// [`Unit::run`] の、つながないとき。`gate` を見るのは、自分で使うデバイス ([`Self::blends_itself`]) だけ。
    fn shape(&mut self, around: Around<'_>, plan: &DevicePlan, gate: f64, buf: &mut [Frame]) {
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
            Self::Eq(eq) => eq.run(buf),
            Self::Saturator(saturator) => saturator.run(around.tables, gate, buf),
            Self::Delay(delay) => delay.run(buf),
            Self::Reverb(reverb) => reverb.run(buf),
            Self::Chorus(chorus) => chorus.run(buf),
            Self::Compressor(compressor) => compressor.run(around.cue(plan), gate, buf),
            Self::Limiter(limiter) => limiter.run(gate, buf),
        }
    }
}

/// デバイスのどこで、値が効くか: そこまでの、デバイスの中での遅れ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acts {
    /// 入口か、下げる量を決めるところ。鍵を待つデバイスでは、待ったあと。
    Inside,
    /// サチュレーターの歪ませるところ: 前後の補間フィルターの真ん中。
    Between,
    /// 出口。
    Outside,
}

impl Acts {
    const ALL: [Self; 3] = [Self::Inside, Self::Between, Self::Outside];

    pub(crate) const fn of(param: ParamId) -> Self {
        match param {
            ParamId::SatDriveDb | ParamId::SatShape => Self::Between,
            ParamId::SatOutputDb
            | ParamId::SatMix
            | ParamId::CompMakeupDb
            | ParamId::CompMix
            | ParamId::LimInputDb
            | ParamId::LimCeilingDb
            | ParamId::LimReleaseMs => Self::Outside,
            _ => Self::Inside,
        }
    }

    /// 遅れが `delay` の、`kind` のデバイスでの遅れ。
    pub(crate) fn late(self, kind: DeviceKind, delay: u32, rate: SampleRate) -> u32 {
        let own = latency(kind, rate).get();
        let waits = delay.saturating_sub(own);
        match self {
            Self::Inside => waits,
            Self::Between => waits + own / 2,
            Self::Outside => waits + own,
        }
    }
}

/// エンベロープが動かすパラメータ 1 つ。
#[derive(Debug, Clone, Copy)]
struct Wire {
    param: ParamId,
    /// [`DeviceKind::params`] の中の番号。
    index: usize,
    acts: Acts,
    /// 追う速さ。
    pace: Pace,
    /// デバイスが、いまの値を設定 ([`DevicePlan::settings`]) から読むか: あいだの値がないもの。
    settled: bool,
    /// 途中の値を持つ選択肢 (EQ のバンドの入切、ディレイの行き来) なら、切り替わる途中をつなぐフレーム数。つまみと同じに動く。
    switch: Option<u32>,
    cursor: Cursor,
}

impl Wire {
    fn new(id: DeviceId, index: usize, param: ParamId, rate: SampleRate) -> Self {
        let target = Automated::DeviceParam { device: id, param };
        let pace = Pace::of(target, rate);
        let own = param.descriptor();
        let choice = matches!(own.range, Range::Choice { .. });
        Self {
            param,
            index,
            acts: Acts::of(param),
            pace,
            settled: own.automation != Automation::Linear,
            switch: choice.then(|| ramp_frames(own.smoothing, rate)),
            cursor: Cursor::new(target),
        }
    }
}

/// デバイス 1 つが持つ値の数の上限 (`every_effect_fits_in_the_trails` が確かめる)。
pub(crate) const MAX_VALUES: usize = 24;

/// [`DeviceSlot::run_together`] のしたこと。
enum Together {
    /// どこまで音を通したかと、どこまで値を動かしたか (あいだは、いまの計算のまま)。
    Done(usize, usize),
    /// 何もしていない。このフレーム数は、1 フレームずつ。
    Apart(usize),
}

/// 値の効くところ ([`Acts::ALL`] の順) ごとの、時計。使うものだけを作り、同じ遅れなら同じものを使う。
struct Pages {
    late: [u32; 3],
    /// `opened` のもののほかは、まだ何も読んでいない。
    own: [Page; 3],
    opened: [bool; 3],
}

impl Pages {
    #[inline]
    const fn new(late: [u32; 3]) -> Self {
        Self {
            late,
            own: [Page::blank(), Page::blank(), Page::blank()],
            opened: [false; 3],
        }
    }

    fn of(&mut self, acts: Acts, drive: &Drive<'_>, at: usize, len: usize) -> &mut Page {
        let [inside, between, outside] = self.late;
        let [first, second, third] = &mut self.own;
        let [one, two, three] = &mut self.opened;
        let (late, page, opened) = match acts {
            Acts::Between if between != inside => (between, second, two),
            Acts::Outside if outside != inside => (outside, third, three),
            _ => (inside, first, one),
        };
        if !std::mem::replace(opened, true) {
            page.open(drive, at, late, len);
        }
        page
    }
}

/// 鳴っている途中の計画の取り替えを、どうつなぐか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Joint {
    /// デバイスごと: 挿したものは少しずつ入り、抜いたものは少しずつ消える。
    Devices,
    /// 1 列の並べ替え: 前の並び ([`Layer`]) からいまの並びへつなぐ。一緒に挿したものは、その中でも少しずつ入る。
    Reorder,
    /// 並列のところの形が変わった: 並びごとだけでつなぐ。いまの並びのデバイスは、どれも、つなぎが始まる前に入りきっている
    /// (デバイスごとにもつなぐと、前にもあとにもない大きさの音が出る)。
    Reshape,
}

/// エンベロープと LFO の値を、前のフレームからつなぐか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Footing {
    /// まだ何も通していない。最初の値は、つながずに効く。
    Fresh,
    /// 時計を読むところを、置き直したばかり ([`DeviceSlot::place`])。次に読む値は、つながずに効く。
    Placed,
    /// 続けて通している。
    Running,
}

/// デバイス 1 つぶんの置き場。
#[derive(Debug)]
struct DeviceSlot {
    /// この置き場のデバイスと、いまの設定: エンベロープが動かしている値のほかは、つまみの値 ([`Self::stored`])。
    plan: DevicePlan,
    /// つまみの値。
    stored: DeviceSettings,
    /// 曲の時計から、このデバイスに入る音までの遅れ: チェーンに入るまで (リターンとグループでは、前のトラックを通ったぶん) と、
    /// ここまでのデバイスの和。
    late: u32,
    /// エンベロープが動かすパラメータ。
    wires: Box<[Wire]>,
    /// 値の効くところ ([`Acts::ALL`] の順) ごとの、時計を読むところ。音の遅れと一緒に動くので、エンベロープがなくても進める。
    readings: [Reading; 3],
    /// 入ってくる音が、何フレーム前から鳴っているか ([`Chain::heard`])。
    heard: u32,
    footing: Footing,
    /// パラメータの値 ([`DeviceKind::params`] の順)。途中の値がないパラメータ (選択肢) のところは使わない。
    values: Box<[Smoothed]>,
    /// 効いている割合。1 で効ききっている、0 でバイパスしきっている。
    gate: Smoothed,
    /// 状態と計算。
    unit: Unit,
    /// チェーンに入っている割合。鳴っている途中に挿した・抜いたデバイスが、途中の値を持つ。
    presence: Smoothed,
    /// チェーンにいることにした割合。挿したフレームから、待たずに上がる: 天井のあるデバイスが、遅れた音が出てくる前の、通さない音にも
    /// 天井を効かせ始めるため ([`Unit::restrain`])。
    within: Smoothed,
    /// リミッターが、並べ替えのつなぎのあいだに、前の並びの音を収める割合。
    grip: Grip,
    /// 挿したデバイスから、遅れた音が出てくるまでの、残りのフレーム数。そのあいだは、入力をそのまま通す。
    wait: u32,
    /// 鳴っているチェーンに挿してから通した音のフレーム数。はじめからいたデバイスでは、どこまでも ([`Self::waits_enough`])。
    #[cfg(debug_assertions)]
    passed: u32,
    /// 計画にはもうない (抜いた) デバイス。`presence` が 0 になったら、何もしない。
    leaving: bool,
    /// 休んでいるか: チェーンの余韻のあいだに、入る音も、出しうる音もなくなって、まっさらに戻した ([`Chain::settle`])。
    /// 余韻だけのチェーン ([`Chain::rung`] が `Some`) でだけ真になる。
    resting: bool,
}

impl DeviceSlot {
    /// `plan` のデバイスの、まっさらな置き場。値は、どれも目標値。`late` は、ここまでのデバイスの遅れの和、`driven` は、
    /// エンベロープが動かす先。確保する (制御側で呼ぶ)。
    fn new(
        plan: DevicePlan,
        late: u32,
        driven: &[Automated],
        tanks: &mut Tanks,
        rate: SampleRate,
    ) -> Self {
        let kind = plan.settings.kind();
        // 並べ替えの前と後の同じリミッターは、値も線もそろえる ([`ceiling::renew`])。前の並びはいまの計画の線を知らないので、
        // いつも全部を持つ。
        let all = kind == DeviceKind::Limiter;
        let params = kind.params().iter().enumerate();
        let wires = params.filter(|(_, param)| {
            let own = Automated::DeviceParam {
                device: plan.id,
                param: **param,
            };
            all || driven.contains(&own)
        });
        let wires = wires.map(|(index, param)| Wire::new(plan.id, index, *param, rate));
        let mut slot = Self {
            plan,
            stored: plan.settings,
            late,
            wires: wires.collect(),
            readings: [Reading::at(0); 3],
            heard: 0,
            footing: Footing::Fresh,
            values: vec![Smoothed::IDLE; kind.params().len()].into_boxed_slice(),
            gate: Smoothed::IDLE,
            unit: Unit::new(&plan, tanks, rate),
            presence: Smoothed::at(1.0),
            within: Smoothed::at(1.0),
            grip: Grip::fresh(false),
            wait: 0,
            #[cfg(debug_assertions)]
            passed: u32::MAX,
            leaving: false,
            resting: false,
        };
        slot.restart(rate);
        slot
    }

    /// まっさらに戻す: 状態を消し、どの値も目標値にする。確保も解放もしない。
    fn restart(&mut self, rate: SampleRate) {
        self.unit.clear();
        self.unit.follow_silence();
        self.presence.snap(if self.leaving { 0.0 } else { 1.0 });
        self.within = self.presence;
        self.wait = 0;
        #[cfg(debug_assertions)]
        {
            self.passed = u32::MAX;
        }
        self.gate.snap(self.plan.gate());
        for wire in &mut self.wires {
            wire.cursor.reset();
        }
        self.plan.settings = self.stored;
        (self.heard, self.footing) = (0, Footing::Fresh);
        self.arrive();
        self.tune(rate);
    }

    /// エンベロープが、いま動かしている値があるか。
    fn is_driven(&self) -> bool {
        self.wires.iter().any(|wire| wire.cursor.is_driven())
    }

    /// 動かしている値が、これからも動くか ([`Cursor::is_moving`])。
    fn is_swept(&self) -> bool {
        self.wires.iter().any(|wire| wire.cursor.is_moving())
    }

    /// 途中の値を持つパラメータの、目標値と動く時間 (と、その値の置き場)。エンベロープが動かしている値は、除く。
    fn targets(&mut self) -> impl Iterator<Item = (&mut Smoothed, f32, Smoothing)> {
        let settings = self.stored;
        let params = settings.kind().params().iter();
        let wires = &self.wires;
        let driven = move |param: ParamId| {
            let mut wires = wires.iter();
            wires.any(|wire| wire.param == param && wire.cursor.is_driven())
        };
        params
            .zip(&mut self.values)
            .filter(move |(param, _)| !driven(**param))
            .filter_map(move |(param, value)| {
                let target = settings.get(*param).and_then(ParamValue::level)?;
                Some((value, target, param.descriptor().smoothing))
            })
    }

    /// どの値も、いますぐ目標値にする。
    fn arrive(&mut self) {
        for (value, target, _) in self.targets() {
            value.snap(target);
        }
    }

    fn tune(&mut self, rate: SampleRate) {
        self.unit.tune(&self.plan, &self.values, rate);
    }

    /// 同じデバイス (同じ ID で、あいだに消えておらず、同じ種類) の置き場か。
    fn is_of(&self, other: &Self) -> bool {
        (self.plan.id, self.plan.arrived) == (other.plan.id, other.plan.arrived)
            && self.plan.settings.kind() == other.plan.settings.kind()
    }

    /// バイパスしきっているか (目標が変わるまで、音に触らない)。
    const fn is_shut(&self) -> bool {
        self.gate.current() <= 0.0 && !self.gate.ramping()
    }

    /// 値か門が、向かう途中か。
    fn ramping(&self) -> bool {
        self.gate.ramping() || self.values.iter().any(Smoothed::ramping)
    }

    /// 天井のあるデバイスが、チェーンで効いている割合 ([`Self::within`] とバイパス)。
    fn held(&self) -> f64 {
        self.within.current() * self.gate.current()
    }

    /// 挿している途中か、抜いている途中か。
    const fn joining(&self) -> bool {
        self.wait > 0 || self.presence.ramping() || self.within.ramping()
    }

    /// 抜ききったデバイスか。
    const fn is_gone(&self) -> bool {
        self.leaving && !self.joining()
    }

    /// 鳴っているチェーンに挿した。通さない音から通した音へ、[`SWITCH`] かけてつなぐ。遅れのあるデバイスは、入れたとたんに音が
    /// 途切れて、遅れて出てくるので、履歴が溜まるまで待ってからつなぐ。ほかのトラックの遅れ ([`crate::route`]) も、同じだけ待って、
    /// 同じ時間でつなぐ。形が変わったのなら、履歴が溜まったところで、いちどに入る: 並びのつなぎが始まるのは、そのあと。
    fn enter(&mut self, joint: Joint, heard: u32, rate: SampleRate) {
        self.wait = self.plan.delay;
        #[cfg(debug_assertions)]
        {
            self.passed = 0;
        }
        self.presence.snap(0.0);
        self.presence.aim(1.0, SWITCH.frames(rate));
        self.within = self.presence;
        if joint == Joint::Reshape {
            self.presence.snap(1.0);
        }
        // 前のデバイスを通ってきた音が、もう鳴っている。
        self.heard = heard;
        self.unit.miss();
    }

    /// 鳴っているチェーンから抜いた。
    fn leave(&mut self, rate: SampleRate) {
        self.leaving = true;
        if self.wait > 0 {
            // まだ、通した音は出ていない。
            self.presence.snap(0.0);
        }
        self.wait = 0;
        self.presence.aim(0.0, SWITCH.frames(rate));
        self.within.aim(0.0, SWITCH.frames(rate));
    }

    /// 前の計画の、同じデバイスの置き場 `old` の続きになる: 中身を入れ替え、いまの値から、この計画の目標値へ向かう。
    fn follow(&mut self, old: &mut Self, rate: SampleRate) {
        std::mem::swap(&mut self.values, &mut old.values);
        std::mem::swap(&mut self.gate, &mut old.gate);
        std::mem::swap(&mut self.unit, &mut old.unit);
        self.unit.grow(&mut old.unit);
        self.go_on_from(old, rate);
    }

    /// [`follow`](Self::follow) と同じだが、`old` もそのまま鳴り続けられるように、中身を入れ替えずに写す。
    fn branch_off(&mut self, old: &Self, joint: Joint, rate: SampleRate) {
        self.values.copy_from_slice(&old.values);
        self.gate = old.gate;
        self.unit.copy_from(&old.unit);
        self.go_on_from(old, rate);
        if joint == Joint::Reshape {
            self.presence.snap(1.0);
            // 前の並びと天井をそろえているリミッターは、値も、聞こえている前の並びのまま動く ([`ceiling::renew`])。
            if !self.grip.is_kept() {
                self.place(rate);
            }
        }
    }

    /// 前の並びとは遅れの違うところで通り始める: 時計を読むところを、はじめから新しい遅れに置く。古い遅れから移っていくのでは、
    /// 音はもう新しい遅れで来ているのに、値だけがずれる。
    fn place(&mut self, rate: SampleRate) {
        let (delay, kind) = (self.plan.delay, self.plan.settings.kind());
        for (reading, acts) in self.readings.iter_mut().zip(Acts::ALL) {
            let late = self.late + acts.late(kind, delay, rate);
            let placed = Reading::at(late);
            if std::mem::replace(reading, placed) != placed && self.footing == Footing::Running {
                self.footing = Footing::Placed;
            }
        }
    }

    /// `old` の中身を受け取った。いまの値から、この計画の目標値へ向かう。
    fn go_on_from(&mut self, old: &Self, rate: SampleRate) {
        (self.presence, self.within, self.wait) = (old.presence, old.within, old.wait);
        self.keep_driving(old);
        self.let_go(old, rate);
        #[cfg(debug_assertions)]
        {
            self.passed = old.passed;
        }
        self.presence.aim(1.0, SWITCH.frames(rate));
        self.within.aim(1.0, SWITCH.frames(rate));
        self.head_for_plan(rate);
        if old.wait > 0 {
            // まだつなぎ始めていないので、通した音は聞こえていない。遅れが変わったら、新しい遅れのぶんを待つ
            // (前の遅れで待って開くと、挿す前の、通っていない音を読む)。
            let waited = old.plan.delay.saturating_sub(old.wait);
            self.wait = self.plan.delay.saturating_sub(waited);
            if self.wait > old.wait {
                // 並びのつなぎが、先に始まるかもしれない。
                self.presence.snap(0.0);
                self.presence.aim(1.0, SWITCH.frames(rate));
            }
            self.unit.settle_delay();
        }
    }

    /// `old` ではエンベロープか LFO が動かしていて、この計画では何も動かさない値を、つまみの値へ放す。すぐに切り替わるつまみも、
    /// ここではつなぐ。
    fn let_go(&mut self, old: &Self, rate: SampleRate) {
        for before in old.wires.iter().filter(|wire| wire.cursor.is_driven()) {
            if self.wires.iter().any(|wire| wire.param == before.param) {
                continue;
            }
            let stored = self.stored.get(before.param).and_then(ParamValue::level);
            let ramp = driven_ramp(before.param, rate);
            let value = self.values.get_mut(before.index);
            if let (Some(value), Some(stored), Some(ramp)) = (value, stored, ramp) {
                value.release(stored, ramp);
            }
        }
    }

    /// `old` のエンベロープの続きを読む。動かしている値は、そのまま。
    fn keep_driving(&mut self, old: &Self) {
        (self.heard, self.footing, self.readings) = (old.heard, old.footing, old.readings);
        for wire in &mut self.wires {
            let mut same = old.wires.iter();
            let Some(before) = same.find(|before| before.param == wire.param) else {
                continue;
            };
            wire.cursor = before.cursor;
            if let Some(value) = old.plan.settings.get(wire.param) {
                if wire.settled && wire.cursor.is_driven() {
                    // 範囲の中の値しか、入っていない。
                    drop(self.plan.settings.set(wire.param, value));
                }
            }
        }
    }

    /// 時計を読むところを、いまの計画の遅れへ向かわせる。
    fn aim_readings(&mut self, rate: SampleRate) {
        let (delay, kind) = (self.plan.delay, self.plan.settings.kind());
        for (reading, acts) in self.readings.iter_mut().zip(Acts::ALL) {
            let late = self.late + acts.late(kind, delay, rate);
            if self.footing == Footing::Fresh {
                *reading = Reading::at(late);
            } else {
                reading.aim(late);
            }
        }
    }

    /// エンベロープを読まずに `frames` フレーム通した。時計を読むところは、読んだのと同じだけ進む。
    fn skip(&mut self, frames: usize, rate: SampleRate) {
        if self.leaving || frames == 0 {
            return;
        }
        self.aim_readings(rate);
        for reading in &mut self.readings {
            reading.skip(frames, SWITCH.frames(rate));
        }
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.heard = self.heard.saturating_add(frames);
        self.footing = Footing::Running;
    }

    /// 1 フレームぶん、エンベロープの値を読み、向かう途中の値を進める。`at` は、いま書いている音の何フレームめか。
    /// 計算を作り直すことになれば真。`shut` なら (バイパスしきっている)、つながない。
    fn drive(&mut self, around: &Around<'_>, at: usize, rate: SampleRate, shut: bool) -> bool {
        let mut changed = false;
        let mut driven = 0u64;
        self.aim_readings(rate);
        let frames = SWITCH.frames(rate);
        let places = self.readings.each_mut().map(|reading| {
            let moved = reading.step(frames);
            (reading.now(), moved)
        });
        let settings = &mut self.plan.settings;
        for wire in &mut self.wires {
            let [inside, between, outside] = places;
            let (late, moved) = match wire.acts {
                Acts::Inside => inside,
                Acts::Between => between,
                Acts::Outside => outside,
            };
            // 数でないものは、LFO が動かさない。
            let stored = || {
                let stored = self.stored.get(wire.param).and_then(ParamValue::number);
                stored.unwrap_or(0.0)
            };
            let motion = (wire.cursor).read(around.drive, at, late.min(self.heard), stored);
            let value = self.values.get_mut(wire.index);
            let (now, jumps) = match motion {
                Motion::Still => continue,
                Motion::Free => (self.stored.get(wire.param), false),
                Motion::At { value, jumps } => (Some(value), jumps || moved),
            };
            let Some(now) = now else { continue };
            if wire.settled && settings.get(wire.param) != Some(now) {
                drop(settings.set(wire.param, now));
                changed = true;
            }
            let Some((value, level)) = value.zip(now.level()) else {
                continue;
            };
            if let Some(frames) = wire.switch {
                // 段は、手で変えたのと同じ。進めるのは、下の、動かされていない値と一緒に。
                let before = value.current();
                if shut || self.footing != Footing::Running {
                    value.snap(level);
                } else {
                    value.aim(level, frames);
                }
                changed |= value.current().to_bits() != before.to_bits();
                continue;
            }
            if motion == Motion::Free {
                value.release(level, if shut { 0 } else { wire.pace.ramp });
                changed = true;
                continue;
            }
            driven |= 1 << wire.index;
            let before = value.current();
            if shut || self.footing != Footing::Running {
                value.snap(level);
            } else {
                if jumps {
                    value.hurry(wire.pace.ramp);
                }
                value.chase(level, &wire.pace);
            }
            changed |= value.current().to_bits() != before.to_bits();
        }
        for (index, value) in self.values.iter_mut().enumerate() {
            if driven >> index & 1 == 0 && value.ramping() {
                value.advance();
                changed = true;
            }
        }
        self.heard = self.heard.saturating_add(1);
        if std::mem::replace(&mut self.footing, Footing::Running) == Footing::Fresh && changed {
            self.unit.clear();
        }
        changed
    }

    /// いまの値から、計画の目標値へ向かう。
    fn head_for_plan(&mut self, rate: SampleRate) {
        if self.is_shut() {
            // バイパス中に動かした値は、戻したときに、向かう途中なしで効く。
            self.arrive();
        } else {
            for (value, target, smoothing) in self.targets() {
                value.aim(target, ramp_frames(smoothing, rate));
            }
        }
        self.gate.aim(self.plan.gate(), BYPASS.frames(rate));
        self.tune(rate);
    }

    fn is_at_rest(&self) -> bool {
        self.is_gone() || self.unit.is_at_rest(self.is_shut())
    }

    /// 音の変わる途中か。抜いているデバイスでは、つなぎ終わるまで。
    fn moving(&self) -> bool {
        self.joining()
            || (!self.leaving && (self.ramping() || self.unit.gliding() || self.is_swept()))
    }

    /// [`Unit::reach`]。抜ききったデバイスは、素通し。
    fn reach(&self, input: f64) -> f64 {
        if self.is_gone() {
            input
        } else {
            self.unit.reach(self.is_shut(), input)
        }
    }

    /// [`Unit::gain`]。抜ききったデバイスは、素通し。
    fn gain(&self) -> f64 {
        if self.is_gone() {
            1.0
        } else {
            self.unit.gain(self.is_shut())
        }
    }

    /// 1 フレーム進める。
    fn advance(&mut self, rate: SampleRate) {
        self.gate.advance();
        if self.is_shut() {
            // バイパスし終わった。向かう途中の値を残さない。
            self.arrive();
            self.unit.shut();
        } else if self.values.iter().any(Smoothed::ramping) {
            self.values.iter_mut().for_each(Smoothed::advance);
        } else {
            return;
        }
        self.tune(rate);
    }

    /// つなぎ始めてから読むところが、どれも、挿したあとに通した音か。抜いたデバイスの、聞こえない音は見ない。
    #[cfg(debug_assertions)]
    fn waits_enough(&self) -> bool {
        let heard = self.passed.saturating_add(self.wait);
        let silent = self.leaving && self.presence.current() <= 0.0;
        silent
            || match &self.unit {
                Unit::Compressor(compressor) => compressor.reads_within(heard),
                _ => self.plan.delay <= heard,
            }
    }

    /// 線に入った音を数える ([`Self::passed`])。
    #[cfg(debug_assertions)]
    fn count(&mut self, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.passed = self.passed.saturating_add(frames);
    }

    fn process(&mut self, around: Around<'_>, rate: SampleRate, buf: &mut [Frame]) {
        let mut done = 0;
        while self.joining() {
            let Some(frame) = buf.get_mut(done..=done) else {
                return;
            };
            #[cfg(debug_assertions)]
            {
                assert!(
                    self.waits_enough(),
                    "挿す前の、通っていない音を読むデバイスがあります。つなぎ始める前に遅れが変わったら、DeviceSlot::go_on_from で wait を新しい遅れまで延ばし、Unit::settle_delay で読む位置をそろえてください"
                );
                self.count(1);
            }
            let mut wet = [[0.0; 2]; 1];
            wet.copy_from_slice(frame);
            self.run(around.later(done), rate, &mut wet);
            done += 1;
            self.within.advance();
            let held = self.held();
            self.unit.restrain(held, frame);
            if self.wait > 0 {
                self.wait -= 1;
                continue;
            }
            self.presence.advance();
            let share = self.presence.current();
            for (x, wet) in frame.as_flattened_mut().iter_mut().zip(wet.as_flattened()) {
                // つなぎ終えたフレームは、ちょうど通した音。
                *x = if share < 1.0 {
                    *x + share * (*wet - *x)
                } else {
                    *wet
                };
            }
            if held >= 1.0 {
                // つなぐ計算の丸めで、天井を超えない。
                self.unit.restrain(held, frame);
            }
        }
        if let Some(rest) = buf.get_mut(done..).filter(|_| !self.leaving) {
            #[cfg(debug_assertions)]
            self.count(rest.len());
            self.run(around.later(done), rate, rest);
        }
    }

    fn run(&mut self, around: Around<'_>, rate: SampleRate, buf: &mut [Frame]) {
        // 抜いているデバイスの値は、抜いたときのまま。
        if !self.leaving {
            if !self.wires.is_empty() && (around.drive.is_some() || self.is_driven()) {
                self.run_driven(around, rate, buf);
                return;
            }
            self.skip(buf.len(), rate);
        }
        // 値が向かっている途中は、1 フレームずつ。着いたら、残りをまとめて。
        let mut done = 0;
        while self.ramping() {
            let Some(frame) = buf.get_mut(done..=done) else {
                return;
            };
            self.advance(rate);
            let gate = self.gate.current();
            self.unit.run(around.later(done), &self.plan, gate, frame);
            done += 1;
        }
        if let Some(rest) = buf.get_mut(done..) {
            let gate = self.gate.current();
            self.unit.run(around.later(done), &self.plan, gate, rest);
        }
    }
}

impl DeviceSlot {
    /// [`run`](Self::run) の、エンベロープが動かすデバイスのとき。値の変わらないフレームは、まとめて通す。
    fn run_driven(&mut self, around: Around<'_>, rate: SampleRate, buf: &mut [Frame]) {
        let mut done = 0;
        let mut at = 0;
        // ここまでは、1 フレームずつ。
        let mut apart = 0;
        // 続けてまとめられなければ、しばらく試さない: 途中のない値が数フレームごとに替わる線では、試すほうが重い。
        let mut pause = 0;
        while at < buf.len() {
            if at >= apart {
                match self.run_together(around, rate, buf, (done, at)) {
                    Together::Done(shaped, next) => {
                        (done, at, pause) = (shaped, next, 0);
                        continue;
                    }
                    Together::Apart(frames) => {
                        (apart, pause) = (at + frames.max(pause), 2 * RUN);
                    }
                }
            }
            let turning = self.gate.ramping();
            if turning {
                self.shape(around, buf, done..at);
                done = at;
                self.gate.advance();
            }
            let shut = self.is_shut();
            if turning && shut {
                self.arrive();
                self.unit.shut();
            }
            // 計算は、ここではまだ前の値のもの。
            if self.drive(&around, around.at + at, rate, shut) || turning {
                self.shape(around, buf, done..at);
                done = at;
                self.tune(rate);
            }
            at += 1;
        }
        let end = buf.len();
        self.shape(around, buf, done..end);
    }

    /// `at` フレームめからの何フレームかの値を、値 1 つずつまとめて読んで動かし ([`Course`])、`done` からそこまでの音を通す。
    /// 音も、そのあとの状態も、1 フレームずつ ([`Self::drive`]) と同じ。まとめられないのは、
    /// バイパスの途中、挿したばかり、時計を読むところが移る途中、設定から読む値が替わるところ。
    fn run_together(
        &mut self,
        around: Around<'_>,
        rate: SampleRate,
        buf: &mut [Frame],
        (done, at): (usize, usize),
    ) -> Together {
        let len = (buf.len() - at).min(RUN);
        let Some(drive) = around.drive.filter(|_| len >= SHORTEST) else {
            return Together::Apart(1);
        };
        if self.footing != Footing::Running || self.gate.ramping() {
            return Together::Apart(1);
        }
        self.aim_readings(rate);
        let late = self.readings.map(|own| own.now());
        let settled = |own: &Reading| own.is_settled() && own.now() <= self.heard;
        if !self.readings.iter().all(settled) {
            return Together::Apart(1);
        }
        let mut pages = Pages::new(late);
        let mut len = len;
        for wire in self.wires.iter().filter(|wire| wire.settled) {
            let page = pages.of(wire.acts, &drive, around.at + at, len);
            let now = self.plan.settings.get(wire.param);
            len = len.min(wire.cursor.holds(&drive, page, now, len));
        }
        if len < SHORTEST {
            // 替わるフレームまで。
            return Together::Apart(len + 1);
        }
        let place = (&drive, around.at + at, len);
        let moves = self.values.iter().any(Smoothed::ramping)
            || !self.wires.iter().all(|wire| {
                let page = pages.of(wire.acts, place.0, place.1, len);
                wire.cursor.idles(place.0, page, len)
            });
        let done = if moves {
            self.glide_all(around, rate, (&mut pages, place), (buf, done, at))
        } else {
            done
        };
        let frames = SWITCH.frames(rate);
        for reading in &mut self.readings {
            reading.skip(len, frames);
        }
        let len_frames = u32::try_from(len).unwrap_or(u32::MAX);
        self.heard = self.heard.saturating_add(len_frames);
        Together::Done(done, at + len)
    }

    /// [`Self::run_together`] の、値の動くとき。返すのは、どこまで音を通したか。
    fn glide_all(
        &mut self,
        around: Around<'_>,
        rate: SampleRate,
        (pages, (drive, start, len)): (&mut Pages, (&Drive<'_>, usize, usize)),
        (buf, mut done, at): (&mut [Frame], usize, usize),
    ) -> usize {
        let shut = self.is_shut();
        let mut trails = [[0.0; RUN]; MAX_VALUES];
        let mut moved = 0;
        // 追いついていない値の行き先: あとで、フレームごとに、並べて追う。
        let mut courses = [const { None }; MAX_VALUES];
        let mut waiting = false;
        let mut wires = self.wires.iter_mut().peekable();
        for (index, (value, trail)) in self.values.iter_mut().zip(&mut trails).enumerate() {
            let trail = trail.get_mut(..len).unwrap_or_default();
            let Some(wire) = wires.next_if(|wire| wire.index == index) else {
                moved |= coast(value, trail);
                continue;
            };
            let page = pages.of(wire.acts, drive, start, len);
            let stored = self.stored.get(wire.param).and_then(ParamValue::level);
            let Some(stored) = stored else {
                // 途中のない選択肢: 読んだことにするだけ (`len` フレームのあいだ変わらないのは、もう確かめた)。
                wire.cursor.run(drive, page, 0, 0.0, trail);
                continue;
            };
            if wire.switch.is_some() {
                wire.cursor.run(drive, page, 0, 0.0, trail);
                moved |= coast(value, trail);
                continue;
            }
            let speed = (!shut).then_some(&wire.pace);
            let course = Course::plot(&mut wire.cursor, (drive, page), stored, speed, trail);
            if course.is_calm(value) {
                moved |= course.travel(value, trail);
            } else if let Some(place) = courses.get_mut(index) {
                (*place, waiting) = (Some(course), true);
            }
        }
        for frame in 0..if waiting { len } else { 0 } {
            for ((value, trail), course) in self.values.iter_mut().zip(&mut trails).zip(&courses) {
                if let Some((course, place)) = course.as_ref().zip(trail.get_mut(frame)) {
                    moved |= course.step(frame, value, place) << frame;
                }
            }
        }
        if let Unit::Eq(eq) = &mut self.unit {
            // フレームごとに、値を並べ直して計算を作り直さなくて済む。バイパスの途中では、ここへ来ない (`run_together`)。
            if moved != 0 && self.gate.current() >= 1.0 {
                if let Some(part) = buf.get_mut(done..at).filter(|part| !part.is_empty()) {
                    eq.run(part);
                }
                let now = |index: usize, frame: usize| {
                    let trail = trails.get(index);
                    trail.and_then(|own| own.get(frame)).map_or(0.0, |own| *own)
                };
                if let Some(part) = buf.get_mut(at..at + len) {
                    eq.sweep(part, moved, now, f64::from(rate.hz()));
                }
                return at + len;
            }
        }
        for frame in 0..len {
            if moved >> frame & 1 == 0 {
                continue;
            }
            self.shape(around, buf, done..at + frame);
            done = at + frame;
            for (value, trail) in self.values.iter_mut().zip(&trails) {
                if let Some(current) = trail.get(frame) {
                    value.show(*current);
                }
            }
            self.tune(rate);
        }
        done
    }

    /// `buf` の `range` を、いまの計算で通す。
    fn shape(&mut self, around: Around<'_>, buf: &mut [Frame], range: std::ops::Range<usize>) {
        let gate = self.gate.current();
        let around = around.later(range.start);
        if let Some(buf) = buf.get_mut(range).filter(|buf| !buf.is_empty()) {
            self.unit.run(around, &self.plan, gate, buf);
        }
    }
}

/// 並べ替える前の並び (並列のところの形が変わる前も)。次の並びへつなぎ終えるまで、同じ音を通し続ける。
#[derive(Debug)]
struct Layer {
    slots: Vec<DeviceSlot>,
    layout: Layout,
    /// 次の並びへつなぎ始めるまでの、残りのフレーム数。遅れのあるデバイスには、動かす前にそこを通った音が残っている:
    /// それが次の並びを出きるまで待つ。
    wait: u32,
    /// あと何フレームまで、待つのを延ばしてよいか ([`Chain::postpone`])。合わせて [`longest_cross`] まで。
    room: u32,
    /// 次の並び (次の [`Layer`]。最後なら、いまの並び) の割合。
    next: Smoothed,
}

impl Layer {
    /// まだ、つなぎ終えていないか。
    const fn sounds(&self) -> bool {
        self.wait > 0 || self.next.ramping()
    }

    /// 待つのもつなぐのも、次に区切りが来るまでの、残りのフレーム数。
    const fn left(&self) -> u32 {
        if self.wait > 0 {
            self.wait
        } else {
            self.next.left()
        }
    }

    /// つなぎ終えたことにする。
    fn finish(&mut self) {
        self.wait = 0;
        self.next.arrive();
    }

    /// この並びの音 `heard` を、次の並びの音 `next` へつなぐ。長さは [`Layer::left`] まで。つなぎ終えたら、ちょうど `next`。
    fn blend(&mut self, heard: &mut [Frame], next: &[Frame]) {
        if self.wait > 0 {
            let frames = u32::try_from(next.len()).unwrap_or(u32::MAX);
            self.wait = self.wait.saturating_sub(frames);
            return;
        }
        for (heard, next) in heard.iter_mut().zip(next) {
            self.next.advance();
            for (x, next) in heard.iter_mut().zip(next) {
                *x = if self.next.ramping() {
                    *x + self.next.current() * (*next - *x)
                } else {
                    *next
                };
            }
        }
    }
}

/// 並べ替えで、つなぎ始めるまでに待つ長さの上限。
fn longest_cross(rate: SampleRate) -> u32 {
    let effects = u32::try_from(MAX_EFFECTS).unwrap_or(u32::MAX);
    slowest_device(rate).saturating_mul(effects)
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
    pub(crate) fn value(&self, id: DeviceId, param: ParamId) -> Option<f64> {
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

    /// 前の並びの置き場が埋まっているか。そのあいだは、いまの並びはつなぎ始めない ([`Self::cross`])。
    fn is_full(&self) -> bool {
        self.layers.iter().filter(|layer| layer.sounds()).count() >= MAX_LAYERS
    }

    /// いまの並びが、鳴っている音を決めているか。まだ待たれていて聞こえていないなら、並べ替えたときに飛ばしてよい。
    fn is_heard(&self) -> bool {
        let last = self.layers.iter().rfind(|layer| layer.sounds());
        let begun = last.is_none_or(|last| last.wait == 0 && !self.is_full());
        begun || ceiling::is_holding(&self.slots)
    }

    /// `old` から、どちらでつなぐか。
    fn joint(&self, old: &Self) -> Joint {
        let serial = self.layout.is_serial() && old.layout.is_serial();
        if serial && self.reorders(old) {
            Joint::Reorder
        } else if !serial && self.reshapes(old) {
            Joint::Reshape
        } else {
            Joint::Devices
        }
    }

    /// 続けているデバイスの順が、`old` と違うか。
    fn reorders(&self, old: &Self) -> bool {
        let places = self.slots.iter().filter_map(|slot| {
            let mut slots = old.slots.iter();
            slots.position(|old| slot.is_of(old) && !old.is_gone())
        });
        !places.is_sorted()
    }

    /// 並列のところがあるか、あったチェーンで、並びか形が `old` と違うか。挿したものも、抜いたものも、違いに数える: 道の遅れが
    /// 変わるので、そこだけではつなげない。
    fn reshapes(&self, old: &Self) -> bool {
        let same = |(own, old): (&DeviceSlot, &DeviceSlot)| own.is_of(old) && !old.leaving;
        self.slots.len() != old.slots.len()
            || !self.slots.iter().zip(&old.slots).all(same)
            || !self.layout.is_like(&old.layout)
    }

    /// つなぎ終えていない前の並びを引き継ぐ。並びごとつなぐなら、`old` のいまの並びも、その最後に加える。確保も解放もしない:
    /// つなぎ終えた並びは `old` に残り、制御側へ返る。置き場 ([`MAX_LAYERS`]) が埋まっているあいだは、いまの並びのつなぎを
    /// 始めない ([`Self::cross`]) ので、まだ聞こえている並びを手放すことはない (まだ聞こえていない並びの末尾のリミッターが、もう前の音を
    /// 収めているとき ([`ceiling::is_holding`]) だけは、置き換えられずに溢れることがあり、いちばん古い並びから手放す。前からいる
    /// リミッターが末尾に来たときも同じ)。
    fn keep_layers(&mut self, old: &mut Self, joint: Joint) {
        let heard = old.is_heard();
        let kept = old.layers.iter().filter(|layer| layer.sounds()).count();
        let pushed = joint != Joint::Devices && heard;
        let extra = (kept + usize::from(pushed)).saturating_sub(MAX_LAYERS);
        let sounding = old.layers.iter_mut().filter(|layer| layer.sounds());
        for layer in sounding.skip(extra) {
            self.layers.push(Layer {
                slots: std::mem::take(&mut layer.slots),
                layout: std::mem::take(&mut layer.layout),
                ..*layer
            });
        }
        if joint == Joint::Devices {
            self.postpone(old);
            return;
        }
        if heard {
            let mut next = Smoothed::at(0.0);
            next.aim(1.0, SWITCH.frames(self.rate));
            for slot in &mut old.slots {
                slot.unit.fork();
            }
            self.layers.push(Layer {
                slots: std::mem::take(&mut old.slots),
                layout: std::mem::take(&mut old.layout),
                wait: 0,
                room: 0,
                next,
            });
        }
        // 鍵を待つぶんがとても長いときは、履歴の置き場 ([`Tanks`]) が枝を覚えていられる長さまでしか待たない。
        let mut late = self.layout.leaves().min(longest_cross(self.rate));
        if joint == Joint::Reshape {
            // 置き直した値 ([`DeviceSlot::place`]) は、向かう途中を飛ばす: それが聞こえないうちに。
            let wires = self.slots.iter().flat_map(|slot| &slot.wires);
            late = wires.map(|wire| wire.pace.ramp).fold(late, u32::max);
        }
        if let Some(last) = self.layers.last_mut() {
            last.wait = late;
            last.room = longest_cross(self.rate).saturating_sub(late);
            for slot in &mut self.slots {
                let twin = last.slots.iter().find(|twin| slot.is_of(twin));
                // 余韻の途中で休んだものは、もう何も書かない。つなぐと、いまの並びのものを、無音のために起こしてしまう。
                if let Some(twin) = twin.filter(|twin| !twin.is_shut() && !twin.resting) {
                    slot.unit.join(&twin.unit, late, SWITCH.frames(self.rate));
                } else if !slot.resting {
                    slot.unit.miss_for(late);
                }
            }
        }
    }

    /// いまの並びが、つなぎ始めるのを待っているあいだに、デバイスを挿したか、遅れが延びた。動かす前の音の残りが、そのぶん
    /// 遅れて出てくるので、待つのも、そのぶん延ばす。覚える音も、並びと一緒に待ち、挿したものとバイパスを解いたものは、並びが
    /// 聞こえ始めてから覚える。
    ///
    /// 延びたり縮んだりし続けても、延ばすのは、合わせて履歴の置き場 ([`Tanks`]) が枝を覚えていられる長さまで: 動かした並びが、
    /// いつまでも聞こえないことはない。
    fn postpone(&mut self, old: &Self) {
        let Some(last) = self.layers.last_mut().filter(|last| last.wait > 0) else {
            return;
        };
        let longer = self.slots.iter().map(|slot| {
            let before = old.slots.iter().find(|old| slot.is_of(old));
            let before = before.map_or(0, |old| old.plan.delay);
            slot.plan.delay.saturating_sub(before)
        });
        let longer = longer.sum::<u32>().min(last.room);
        if longer > 0 {
            last.room -= longer;
            last.wait += longer;
            for slot in &mut self.slots {
                slot.unit.hold(last.wait);
            }
        }
        for slot in &mut self.slots {
            let new = !old.slots.iter().any(|old| slot.is_of(old));
            if !slot.resting && (new || slot.gate.current() <= 0.0) {
                slot.unit.miss_for(last.wait);
            }
        }
    }

    /// 並べ替える前の並びから、つなぐ途中か。
    fn crossing(&self) -> bool {
        self.layers.iter().any(Layer::sounds)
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

    /// 並べ替えの途中なら、つなぎ終えるフレームまで、前の並びといまの並びの両方に通して、つなぐ。返すのは、書いたフレーム数。
    fn cross(&mut self, around: Around<'_>, buf: &mut [Frame]) -> usize {
        let mut done = 0;
        loop {
            // 天井をエンベロープが動かすかもしれないなら、どのフレームで動き出すかは、通してみるまで分からない。
            let moves = around.drive.is_some() || self.ceiling_moves();
            let piece = if moves { 1 } else { PIECE };
            let full = self.is_full();
            let sounding = self.layers.iter().filter(|layer| layer.sounds());
            let left = sounding.map(Layer::left).min();
            let left = left.and_then(|left| usize::try_from(left).ok());
            let rest = buf.get_mut(done..).unwrap_or_default();
            let run = left.unwrap_or(0).min(piece).min(rest.len());
            let (mut input, mut heard, mut other) =
                ([[0.0; 2]; PIECE], [[0.0; 2]; PIECE], [[0.0; 2]; PIECE]);
            let (Some(now), Some(input), Some(heard), Some(other)) = (
                rest.get_mut(..run).filter(|now| !now.is_empty()),
                input.get_mut(..run),
                heard.get_mut(..run),
                other.get_mut(..run),
            ) else {
                return done;
            };
            input.copy_from_slice(now);
            // いちばん古い並びから順に、次の並びへつないでいく。
            let mut before: Option<&mut Layer> = None;
            let mut governed = true;
            for layer in self.layers.iter_mut().filter(|layer| layer.sounds()) {
                other.copy_from_slice(input);
                let slots = (&mut *layer.slots, &mut layer.layout);
                pass(slots, around.later(done), self.rate, other);
                if let Some(before) = before.take() {
                    ceiling::hold(&mut layer.slots, heard);
                    before.blend(heard, other);
                    let own = (&*layer.slots, layer.layout.tail());
                    governed = ceiling::finish(own, governed, heard);
                } else {
                    heard.copy_from_slice(other);
                }
                before = Some(layer);
            }
            if let Some(before) = before.as_mut().filter(|_| full) {
                // 置き場が空くまで、つなぎ始めない。覚える音も、並びと一緒に待つ。
                let run = u32::try_from(run).unwrap_or(u32::MAX);
                before.wait = before.wait.max(run);
                for slot in &mut self.slots {
                    slot.unit.hold(run);
                }
            }
            let slots = (&mut *self.slots, &mut self.layout);
            pass(slots, around.later(done), self.rate, now);
            if let Some(before) = before {
                ceiling::hold(&mut self.slots, heard);
                before.blend(heard, now);
                let own = (&*self.slots, self.layout.tail());
                ceiling::finish(own, governed, heard);
            }
            now.copy_from_slice(heard);
            done += run;
            // つなぎ終えた並びより古い並びは、もう聞こえていない。待つ長さは並びごとに違うので、あとから始めたつなぎが先に終わる
            // ことがある: 残しておくと、消えたはずの並びが、いまの並びに直接混ざって、音が飛ぶ。
            let mut newer = self.layers.iter_mut().rev();
            if newer.any(|layer| !layer.sounds()) {
                newer.for_each(Layer::finish);
            }
        }
    }

    /// 余韻だけのチェーンの先頭から、休ませてよいデバイスの数。
    ///
    /// 休ませてよいのは、前のデバイスがどれも休んでいて (入力が無音)、自分も何も出さないもの:
    ///
    /// - 無音を入れれば、ちょうど無音が出る ([`Unit::is_at_rest`])。値が動いている途中でもよい。
    /// - そこまでのデバイスの余韻が、うしろのデバイスを通って出口に着いても、[`INAUDIBLE`] に届かない。見積もりは、
    ///   値がもう動かないときのものなので、まだ余韻のあるデバイスから先に、動いている途中の値があれば、待つ。
    ///
    /// 全部を休ませてよければ、チェーンの余韻は終わり。並列のところがあるチェーンは、全部を 1 度に休ませる ([`layout`])。
    fn at_rest(&self) -> usize {
        if !self.layout.is_serial() {
            // 並列のところがあれば、全部か、なしか。
            let still = !self.layout.ramping() && !self.slots.iter().any(DeviceSlot::moving);
            let quiet = still && self.layout.reach(&self.slots) < INAUDIBLE;
            return if quiet { self.slots.len() } else { 0 };
        }
        let exact = self.slots.iter().take_while(|slot| slot.is_at_rest());
        let exact = exact.count();
        if self.slots.iter().skip(exact).any(DeviceSlot::moving) {
            return exact;
        }
        // デバイスごとの、うしろのデバイスをすべて通ったときの倍率。
        let mut behind = [1.0; MAX_SLOTS];
        let mut gain = 1.0;
        for (slot, behind) in self.slots.iter().zip(&mut behind).rev() {
            *behind = gain;
            gain *= slot.gain();
        }
        let mut quiet = exact;
        let mut reach = 0.0;
        for ((slot, behind), count) in self.slots.iter().zip(behind).zip(1..).skip(exact) {
            reach = slot.reach(reach);
            if reach * behind < INAUDIBLE {
                quiet = count;
            }
        }
        quiet
    }

    /// 休ませてよいデバイスを休ませる。どれも休んで、前の並びもつなぎ終えていたら真。
    ///
    /// 前のデバイスが休むと、その残りが見積もりから消えて、次のデバイスも休ませてよくなることがある。だから、増えなくなるまで
    /// 繰り返す: 同じフレームで 2 度呼んでも結果は変わらず、余韻の終わりはブロックの切り方によらない。
    fn settle(&mut self) -> bool {
        let mut rested = 0;
        loop {
            let count = self.at_rest();
            if count <= rested {
                return rested == self.slots.len() && !self.crossing();
            }
            for slot in self.slots.iter_mut().take(count) {
                if !slot.resting {
                    slot.restart(self.rate);
                    slot.resting = true;
                }
            }
            rested = count;
        }
    }

    /// 発音もクリップもないチェーンに、無音 `buf` (0 で埋めてある) を通す。余韻が終わったら、そこでまっさらに戻す。
    /// 返すのは、通したフレーム数: 余韻が続くかぎり `buf` の長さで、それより後ろは書かない。
    ///
    /// 終わりは、聞こえなくなったところ ([`Chain::settle`]) か、`bound` で消しきったフレームちょうど。どちらでも、その場で
    /// 状態をすべて捨てる: **終わったトラックがそれまでに出した音は、そのあとのどのサンプルにも影響しない。**
    pub(crate) fn ring(
        &mut self,
        around: Around<'_>,
        bound: TailBound,
        buf: &mut [Frame],
    ) -> usize {
        let (limit, end) = (u64::from(bound.limit), bound.end());
        let mut done = 0;
        while self.live {
            let rung = *self.rung.get_or_insert(0);
            if rung >= end || (rung.is_multiple_of(TAIL_CHECK_FRAMES) && self.settle()) {
                self.finish();
                break;
            }
            if rung == limit {
                self.fade.aim(0.0, bound.fade);
            }
            // 次に何かが起きるフレームの手前まで。
            let check = TAIL_CHECK_FRAMES - rung % TAIL_CHECK_FRAMES;
            let run = check.min(if rung < limit { limit } else { end } - rung);
            let left = buf.get_mut(done..).unwrap_or_default();
            let run = usize::try_from(run).map_or(left.len(), |run| run.min(left.len()));
            let Some(now) = left.get_mut(..run).filter(|now| !now.is_empty()) else {
                break;
            };
            self.process(around.later(done), now);
            self.rung = Some(rung + run as u64);
            done += run;
        }
        done
    }
}

/// 計画 1 つぶんの、エフェクトの置き場 (トラックの並び順。最後がマスター)。制御側が計画と一緒に作り、エンジンが 1 度だけ受け取る。
///
/// 計画は借りて読むだけなので ([`crate::Engine::render`])、受け渡しは [`Cell`] でする (音声スレッドが計画を借りているあいだ、
/// 制御側は同じ計画に触らない。`Cell` は、2 つのスレッドから同時に見ることを、型で禁じる)。
pub(crate) struct Racks(Cell<Rack>);

struct Rack {
    /// まだ、どのエンジンも受け取っていないか。偽なら、`chains` はエンジンがそれまで使っていた置き場で、
    /// 計画と一緒に解放されるのを待っている。
    fresh: bool,
    chains: Vec<Chain>,
    /// 鍵の置き場 (計画の、鍵のあるデバイスの順)。
    cues: Vec<Cue>,
    /// ノートを加工するデバイスの状態 (トラックの並び順)。
    flows: Vec<Flow>,
    /// エンベロープの時計 (トラックの並び順)。
    scores: Vec<Score>,
    /// 曲の時計 (エンジンに 1 つ)。
    clock: SongClock,
}

/// 受け渡しする置き場: エフェクト、鍵、ノートの加工、エンベロープの時計、曲の時計。
pub(crate) type Housing = (Vec<Chain>, Vec<Cue>, Vec<Flow>, Vec<Score>, SongClock);

impl Racks {
    pub(crate) fn new((chains, cues, flows, scores, clock): Housing) -> Self {
        Self(Cell::new(Rack {
            fresh: true,
            chains,
            cues,
            flows,
            scores,
            clock,
        }))
    }

    /// 置き場を受け取る。確保も解放もしない。もう受け取られていれば `None`。
    pub(crate) fn take(&self) -> Option<Housing> {
        // 空の `Vec` は、何も確保していない。
        let rack = self.0.replace(Rack {
            fresh: false,
            chains: Vec::new(),
            cues: Vec::new(),
            flows: Vec::new(),
            scores: Vec::new(),
            clock: SongClock::none(),
        });
        if rack.fresh {
            Some((rack.chains, rack.cues, rack.flows, rack.scores, rack.clock))
        } else {
            self.0.set(rack);
            None
        }
    }

    /// 使い終わった置き場を、計画に預ける ([`Racks::take`] のあとに 1 度だけ)。解放は、計画を解放する側がする。
    pub(crate) fn give_back(&self, (chains, cues, flows, scores, clock): Housing) {
        self.0.set(Rack {
            fresh: false,
            chains,
            cues,
            flows,
            scores,
            clock,
        });
    }
}

impl std::fmt::Debug for Racks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Racks")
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

/// パラメータの値そのものが動く時間。つなぐもの ([`Smoothing::Fade`]) は、デバイスが 2 つの音をつなぐので、値は途中を通らない。
fn ramp_frames(smoothing: Smoothing, rate: SampleRate) -> u32 {
    match smoothing {
        Smoothing::Fade { .. } | Smoothing::Step | Smoothing::NextNote => 0,
        Smoothing::Ramp { .. } => smoothing.frames(rate),
    }
}

/// 左右の、大きいほうの絶対値。
fn peak(frame: &Frame) -> f64 {
    let [left, right] = frame;
    left.abs().max(right.abs())
}

/// 台形積分のステートバリアブルフィルターから、これから先に出うる、いちばん大きな音 ([`Unit::reach`])。
/// 出力は `m0·入力 + m1·v1 + m2·v2` (`v1`・`v2` は、バンドパスとローパスの出力)、入力は `input` を超えない。
///
/// - 状態の余韻: 入力が 0 なら `ic1² + ic2²` は増えない。`(v1, v2)` は前後の状態の真ん中なので、その長さも超えない。
/// - 入力のぶん: `v1` と `v2` のインパルス応答の絶対値の和は、どの周波数でも `3/k` と `2 + 2/k` を超えない
///   (`the_gain_of_a_band_never_exceeds_its_bound` が測る)。
fn ring_reach(k: f64, [m0, m1, m2]: [f64; 3], ic1: &Frame, ic2: &Frame, input: f64) -> f64 {
    let side = |index: usize| {
        let of = |frame: &Frame| frame.get(index).copied().unwrap_or(0.0);
        of(ic1).hypot(of(ic2))
    };
    let state = side(0).max(side(1));
    m1.hypot(m2) * state + driven(k, [m0, m1, m2]) * input
}

/// [`ring_reach`] の、入力のぶんの倍率。
fn driven(k: f64, [m0, m1, m2]: [f64; 3]) -> f64 {
    m0.abs() + m1.abs() * 3.0 / k + m2.abs() * (2.0 + 2.0 / k)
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

    /// 出力に混ざる、入力・`v1`・`v2` の重み ([`Self::step`] の `out` と同じもの)。
    const fn mix(&self) -> [f64; 3] {
        match self.kind {
            Filter::Off => [1.0, 0.0, 0.0],
            Filter::Lowpass => [0.0, 0.0, 1.0],
            Filter::Bandpass => [0.0, 1.0, 0.0],
            Filter::Highpass => [1.0, -self.k, -1.0],
        }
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
    use aoto_core::{
        DeviceId, DeviceKind, DeviceSettings, Distortion, Filter, Host, ParamId, ParamValue,
        SampleRate, TrackId,
    };
    use proptest::prelude::*;

    use super::{
        fold, latency, Around, Chain, DevicePlan, DeviceSlot, Frame, LayoutPlan, Smoothed, Tables,
        Tanks, MAX_EFFECTS,
    };

    /// エンジンがするように、並びが変わったら置き場を替えながら、音を通すもの。
    pub(super) struct Rig {
        pub(super) chain: Chain,
        effects: Vec<DevicePlan>,
        /// 次からの計画の、並列のところ。
        pub(super) layout: LayoutPlan,
        /// いまの計画の、並列のところ。
        laid: LayoutPlan,
        tables: Tables,
        tanks: Tanks,
        rate: SampleRate,
    }

    /// ID は `aoto-core` の外では作れないので、ファイルと同じ入口 (JSON) から読む。
    pub(super) fn id<T: serde::de::DeserializeOwned>(id: u64) -> T {
        serde_json::from_value(id.into()).expect("id")
    }

    /// 鍵のトラックのないところ。
    const fn silent(tables: &Tables) -> Around<'_> {
        Around {
            tables,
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
                    delay: plan
                        .delay
                        .max(latency(plan.settings.kind(), self.rate).get()),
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
            self.chain.process(silent(&self.tables), buf);
        }

        /// 余韻だけになったところへ、無音 `buf` を通す。返すのは、通したフレーム数 ([`Chain::ring`])。
        pub(super) fn ring(&mut self, buf: &mut [Frame]) -> usize {
            let bound = super::TailBound::at(self.rate);
            self.chain.ring(silent(&self.tables), bound, buf)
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
                self.chain
                    .master(silent(&self.tables), bound, fed, block, &mut wet);
            }
        }

        /// これから先、無音だけを入れたときに、出口から出うる、いちばん大きな音。
        pub(super) fn reach(&self) -> f64 {
            let slots = self.chain.slots.iter();
            slots.fold(0.0, |input, slot| slot.unit.reach(slot.is_shut(), input))
        }
    }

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
    fn a_ramp_is_a_straight_line_in_decibels_and_a_new_target_starts_from_the_value_it_has_reached()
    {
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
                .filter_map(|slot| match slot.unit {
                    super::Unit::Filter { ic1, ic2, .. } => Some([ic1, ic2].concat()),
                    _ => None,
                })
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
                let bound = |mix| super::ring_reach(k, mix, &still, &still, 1.0);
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
        assert_eq!(rig.chain.ring(silent(&rig.tables), bound, &mut out), 10);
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
        assert_eq!(rig.chain.ring(silent(&rig.tables), bound, &mut out), 1_000);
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
}
