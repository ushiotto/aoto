//! エフェクト 1 種類が、チェーンに約束すること ([`Effect`])。
//!
//! **既定の実装は置かない。** 要らないものも、要らないと書く (`no_history!()` など)。だから、エフェクトを足した人が忘れたことは、
//! コンパイラが名前で言う。足し方: ファイルを 1 つ作り、[`Effect`] を満たし、`unit.rs` の表に名前を足す。

use aoto_core::{DeviceSettings, ParamId, SampleRate};

use super::{Acts, Around, DevicePlan, Frame, Smoothed, Tanks};

/// いまの値 ([`aoto_core::DeviceKind::params`] の順)。
#[derive(Debug, Clone, Copy)]
pub(super) struct Values<'a> {
    params: &'static [ParamId],
    values: &'a [Smoothed],
}

impl<'a> Values<'a> {
    pub(super) const fn new(params: &'static [ParamId], values: &'a [Smoothed]) -> Self {
        Self { params, values }
    }

    /// `param` の値。そのデバイスのものでなければ 0。
    pub(super) fn get(&self, param: ParamId) -> f64 {
        let mut pairs = self.params.iter().zip(self.values);
        let found = pairs.find(|(own, _)| **own == param);
        found.map_or(0.0, |(_, value)| value.current())
    }

    pub(super) const fn all(&self) -> &'a [Smoothed] {
        self.values
    }
}

/// エフェクト 1 種類の、持ち越す状態と、いまの値から作った計算。
///
/// [`Effect::fresh`] だけが確保する (制御側で呼ぶ)。ほかは音声スレッドで呼ばれ、確保も解放もしない。
/// 引数の `shut` は、バイパスしきっているか。
pub(super) trait Effect: Sized {
    /// 効いている割合 (門) を、自分で使うか。元の音も遅らせてつなぐデバイスがそうする: バイパスしきっていても
    /// 音 (遅らせている音) を持っているので、通さなければならない。`false` なら、[`super::Unit::run`] が元の音とつなぎ、
    /// バイパスしきっているあいだは通さない。
    const BLENDS_ITSELF: bool;

    /// まっさらな状態。計算は、[`Self::tune`] が作る。
    fn fresh(tanks: &mut Tanks, plan: &DevicePlan, rate: SampleRate) -> Self;

    /// `old` の写しにする。箱の中身は、箱の中へ写す。長い履歴は写さず、同じ置き場を使う (`old` もまだ鳴らすなら、[`Self::fork`] する)。
    fn copy_from(&mut self, old: &Self);

    /// 持ち越す状態を、まっさらに戻す。
    fn clear(&mut self);

    /// バイパスし終わった。戻したときに前の音を出さないデバイスは、ここで状態を消す。
    fn shut(&mut self);

    /// いまの値での計算を作る。持ち越す状態は変えない。値が動いているあいだは、1 フレームごとに呼ばれる。
    fn tune(&mut self, plan: &DevicePlan, values: Values<'_>, rate: SampleRate);

    /// `buf` を、その場で加工する。左右は、同じ計算を別々の状態で通る (片方の音は、もう片方に入らない)。
    /// `gate` (効いている割合) を見るのは、[`Self::BLENDS_ITSELF`] のデバイスだけ。
    fn shape(&mut self, around: Around<'_>, plan: &DevicePlan, gate: f64, buf: &mut [Frame]);

    /// 余韻も、取り込んだままの値もないか: 0 を入れれば、ちょうど 0 が出る (出力に使わない状態は数えない)。
    fn is_at_rest(&self) -> bool;

    /// これから先、このデバイスから出うる、いちばん大きな音 (絶対値の上界)。入力は、これから先 `input` を超えないとする。
    /// 値は、もう動いていないとする。
    ///
    /// 止めたトラックの余韻は、これをチェーンの順にたどった、出口での大きさで終わりを決める ([`super::Chain::ring`])。だから、
    /// うしろに音を大きくするデバイスがあれば、前のデバイスの余韻は、そのぶん長く待つ。小さくなってもまた鳴るもの
    /// (うなり、やまびこの間) は、いまの出力ではなく、持っている状態から見積もる。
    fn reach(&self, shut: bool, input: f64) -> f64;

    /// 入力の小さな違いが、出力で大きくなる割合の上界。持っている状態にはよらない: 前のデバイスの消えかけた余韻が、
    /// このデバイスを通ったあとに、どれだけの大きさになるかを見積もる ([`super::Chain::at_rest`])。
    /// 値は、もう動いていないとする。
    fn gain(&self, shut: bool) -> f64;

    /// 履歴の読みどころか、遅らせる長さを、つないでいる途中か。
    fn gliding(&self) -> bool;

    // ---- 遅れ。なければ `no_latency!()`

    /// 出力が、入力より遅れるフレーム数 ([`super::latency`])。バイパスにはよらない: バイパスしていても、同じだけ遅らせて出す。
    fn latency(settings: &DeviceSettings, rate: SampleRate) -> u32;

    /// `param` が効くところ。このデバイスのパラメータでなければ `None`。
    fn acts(param: ParamId) -> Option<Acts>;

    // ---- 時計。なければ `no_clock!()`

    /// 余韻だけになっていたチェーンに、また音が入る。まだ休んでいないデバイスの時計も、頭から始める: 鳴らし直した音の刻みが、
    /// 前の音の余韻がどこまで進んでいたかによらない。
    fn restart_clock(&mut self);

    /// 余韻のないデバイス ([`Self::is_at_rest`]) に、無音を `frames` フレーム通したのと同じだけ、時計を進める。
    /// 1 フレームずつ足す: まとめて掛けると、丸めが変わる。
    fn rest(&mut self, frames: usize, shut: bool);

    // ---- 長い履歴。なければ `no_history!()`

    /// 並べ替えの前の並びに残る。長い履歴の置き場は、新しい並びが続けて使う。
    fn fork(&mut self);

    /// 前の並びに残った、同じデバイスの枝 `twin` が覚える音から、自分が覚える音へ、少しずつつなぐ。
    fn join(&mut self, twin: &Self, wait: u32, frames: u32);

    /// 覚える音を、少なくともこの `frames` フレームのあいだは、つなぎ始めない ([`Self::join`])。
    fn hold(&mut self, frames: u32);

    /// ここまでは無音だった (余韻が終わった): 前に聞き逃した音 ([`Self::miss`]) は、もう読まれない。
    fn follow_silence(&mut self);

    /// 音が、このデバイスを通らずに過ぎていく (バイパスしきっている)。
    fn miss(&mut self);

    /// 鳴っている途中に挿したか、バイパスを解いた。並びが聞こえ始めるまでの `frames` フレームのあいだは、動かしたデバイスや道の線に残っている音が
    /// 出きる途中で、来る音の時刻が飛ぶことがある。覚えるデバイスは、その音を、あとから聞かせない。
    fn miss_for(&mut self, frames: u32);

    // ---- 音量を下げる量。なければ `no_reduction!()`

    /// 直近に、いちばん大きく下げた量 (dB)。下げないデバイスでは `None`。
    fn reduction(&self) -> Option<f64>;

    /// 無音を通しても、音に出ないものも含めて、もう何も動かないか (時計は [`Self::rest`] が進める)。[`Self::is_at_rest`] だけでは、
    /// 0 しか出さないあいだも戻っていく、下げる量が分からない。
    fn is_still(&self, shut: bool) -> bool;

    // ---- 値を動かしながら通す近道。なければ `no_sweep!()`

    /// [`Self::sweep`] で通せるか。
    const SWEEPS: bool;

    /// 値を動かしながら、`buf` を通す。`moved` の立っているビットが、値の変わったフレーム。`now(値の番号, フレーム)` が、そのときの値
    /// (番号は [`Values::all`] と同じ並び)。フレームごとに [`Self::tune`] と [`Self::shape`] を呼ぶのと、1 ビットも違わない。
    /// 効ききっている (門が 1 の) ときだけ呼ぶ。
    fn sweep(
        &mut self,
        buf: &mut [Frame],
        moved: u32,
        now: impl Fn(usize, usize) -> f64,
        rate: SampleRate,
    );

    // ---- 天井。なければ `no_ceiling!()`

    /// 出す音を、天井の下に収めるか。チェーンの末尾にいれば、並べ替えの途中の、つないだ音も収める ([`super::ceiling`])。
    const HOLDS_CEILING: bool;

    /// このデバイスを通さない音 `buf` に、天井を割合 `share` だけ効かせる。
    fn restrain(&self, share: f64, buf: &mut [Frame]);

    // ---- 遅れて着く鍵。待たなければ `no_key!()`

    /// 前の計画の、同じデバイスの中身を、入れ替えて受け取った。`fresh` は、この計画が持ってきた、まっさらなもの。
    /// 計画で大きさの決まるものが足りなければ、`fresh` のものに移す。
    fn grow(&mut self, fresh: &mut Self);

    /// 遅らせる長さを、向かう途中なしで、計画のものにする。
    fn settle_delay(&mut self);

    /// 出す音を、最後の `heard` フレームの中からだけ読むか。`delay` は、計画での遅れ。
    #[cfg(debug_assertions)]
    fn reads_within(&self, delay: u32, heard: u32) -> bool;
}

/// 遅れない: どの値も、音が通るその場で効く。
macro_rules! no_latency {
    () => {
        fn latency(_settings: &aoto_core::DeviceSettings, _rate: aoto_core::SampleRate) -> u32 {
            0
        }
        fn acts(_param: aoto_core::ParamId) -> Option<$crate::chain::Acts> {
            Some($crate::chain::Acts::Inside)
        }
    };
}

/// 時計を持たない: 無音を通しても、何も進まない。
macro_rules! no_clock {
    () => {
        fn restart_clock(&mut self) {}
        fn rest(&mut self, _frames: usize, _shut: bool) {}
    };
}

/// 長い履歴を持たない: 聞き逃した音も、枝もない。
macro_rules! no_history {
    () => {
        fn fork(&mut self) {}
        fn join(&mut self, _twin: &Self, _wait: u32, _frames: u32) {}
        fn hold(&mut self, _frames: u32) {}
        fn follow_silence(&mut self) {}
        fn miss(&mut self) {}
        fn miss_for(&mut self, _frames: u32) {}
    };
}

/// 音量を下げる量を持たない: 余韻がなければ、もう何も動かない。
macro_rules! no_reduction {
    () => {
        fn reduction(&self) -> Option<f64> {
            None
        }
        fn is_still(&self, shut: bool) -> bool {
            shut && !Self::BLENDS_ITSELF || self.is_at_rest()
        }
    };
}

/// 近道を持たない: 値の動いたフレームごとに、計算を作り直して通す。
macro_rules! no_sweep {
    () => {
        const SWEEPS: bool = false;
        fn sweep(
            &mut self,
            _buf: &mut [$crate::chain::Frame],
            _moved: u32,
            _now: impl Fn(usize, usize) -> f64,
            _rate: aoto_core::SampleRate,
        ) {
        }
    };
}

/// 天井を持たない: 通さない音には、何もしない。
macro_rules! no_ceiling {
    () => {
        const HOLDS_CEILING: bool = false;
        fn restrain(&self, _share: f64, _buf: &mut [$crate::chain::Frame]) {}
    };
}

/// 遅れて着く鍵を待たない: 計画で大きさの決まるものも、待つ長さもない。
macro_rules! no_key {
    () => {
        fn grow(&mut self, _fresh: &mut Self) {}
        fn settle_delay(&mut self) {}
        #[cfg(debug_assertions)]
        fn reads_within(&self, delay: u32, heard: u32) -> bool {
            delay <= heard
        }
    };
}

pub(super) use {no_ceiling, no_clock, no_history, no_key, no_latency, no_reduction, no_sweep};
