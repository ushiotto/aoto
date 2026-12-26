//! 入力のモニター: マイクに届いた音を、入力のコールバックから出力のコールバックへ渡す。
//!
//! ```text
//!  入力のコールバック  Feed::fill ─▶ [ 音の列 (1 秒ぶん)・時刻の列 ] ─▶ Ear::begin / Ear::read  出力のコールバック
//!                                                                      └▶ エンジンが、聞くトラックのチェーンの頭に足す
//! ```
//!
//! どちらの側も、待たず、確保せず、解放せず、I/O をしない。置き場はすべて [`monitor`] が確保する。`Ear` を解放するのは
//! 制御側 (コールバックは、使い終わったら返す)。
//!
//! # 時計が 2 つある
//!
//! 入力と出力は、別のデバイスなら別の水晶で動く。どちらも 48 kHz と言っていても、100 ppm ずれていれば、列は 1 時間に
//! 17,000 フレームたまる (か、足りなくなる)。レートそのものが違うこともある。どちらも、読む速さで吸収する:
//!
//! - 速さは `入力のレート / 出力のレート`。サンプラーと同じ補間 (窓つきの sinc) で読む。レートが同じで、速さを 1 度も
//!   変えていないあいだは、読む位置がフレームちょうどで、**届いた値が 1 ビットも変わらずに出る**。1 度でも変えたら、そのあとは、
//!   速さが戻っても、フレームのあいだを読む (音は変わらないが、同じビットではない)。
//! - 出力 1 回ぶんを読んだあとに列に残る数の、[`WATCH`] 秒間の最小 (`low`) を見張る。ねらいは「余裕 + 1 ブロック」。1 ブロックは、
//!   2 つの時計がずれていって、コールバックの順が入れ替わったときに、1 度に減るぶん。ねらいから離れたら、戻るまで、速さを
//!   [`BEND`] (0.2 %。3.5 セント) だけ変える。離れるまでは変えない: 同じ時計で、片方のブロックの長さがもう片方で割り切れるなら、ずっと元の値のまま
//!   (480 と 512 のような組では、はじめに 1 度、ねらいに合わせる)。
//! - 0.2 % は 2,000 ppm。水晶のずれは大きくても数百 ppm なので、必ず追いつく。
//!
//! # 足りない・多すぎる
//!
//! - **足りない** (入力が止まった・遅れた): 列には、いつも [`FADE`] ぶんを残して読む。残りが切れそうになったら、その残りで
//!   音を下げきって、黙る。次に鳴るのは、また十分にたまってから (上げながら)。1 度を [`Dial::underruns`] に数える。
//! - **多すぎる** (出力が止まっていた): 下げきって、列を捨て、同じようにやり直す。[`Dial::overruns`] に数える。列がいっぱいで
//!   入力が書けなかったときも、出力はその前に必ずここを通る。だから、途中の抜けた音をつないで鳴らすことはない。
//!
//! # 遅れ
//!
//! 列の中の長さは、鳴り始めで「入力 1 ブロック + 出力 1 ブロック + 余裕 3 ms」。[`Dial::latency`] は、両方のデバイスの時刻から
//! 測った、マイクからスピーカーまでの全部 (エンジンの中の遅れは入らない)。

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::chain::Frame;
use crate::voices::kernel::{Kernel, Kernels};

/// 速さ 1 倍 (小数部分は 32 bit)。
const ONE: u64 = 1 << 32;
/// 追いつくために変える速さの割合 (1 / これ)。
const BEND: u32 = 500;
/// 上げる・下げるのにかける長さ (1 秒の、これ分の 1)。
const FADE: u32 = 1_000;
/// 見張る長さ (1 秒の、これ分の 1)。
const WATCH: u32 = 2;
/// これより余計にたまったら (1 秒の、これ分の 1 と、2 ブロック)、追いつくのを待たずに捨てる。
const GLUT: u32 = 50;
/// 時刻の列の長さ。
const MARKS: usize = 1_024;

/// 渡す音の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// 入力デバイスのチャンネル数。
    pub channels: u16,
    /// 聞くチャンネル: `first` 番め (0 始まり) から `count` 個 (1 か 2)。1 個なら、左右に同じ音を出す。
    pub first: u16,
    pub count: u16,
    pub input_rate: u32,
    pub output_rate: u32,
}

/// 列の `index` 番めのフレームが、マイクに届いた時刻。
#[derive(Debug, Clone, Copy)]
struct Mark {
    index: u64,
    nanos: u64,
}

/// 両方の側が書き、制御側が読む数。
#[derive(Debug, Default)]
struct Counts {
    /// 入力の 1 ブロックの長さ (届いたうちで最大)。
    block: AtomicUsize,
    underruns: AtomicU32,
    overruns: AtomicU32,
    /// マイクからスピーカーまで (マイクロ秒)。0 なら、分からない。
    latency: AtomicU32,
}

/// 制御側の口: 数を読むだけ。
#[derive(Debug, Clone)]
pub struct Dial(Arc<Counts>);

impl Dial {
    /// 入力が間に合わず、下げて黙った回数。
    #[must_use]
    pub fn underruns(&self) -> u32 {
        self.0.underruns.load(Ordering::Relaxed)
    }

    /// たまりすぎて捨てた回数。
    #[must_use]
    pub fn overruns(&self) -> u32 {
        self.0.overruns.load(Ordering::Relaxed)
    }

    /// 最後に測った、マイクからスピーカーまでの遅れ。鳴っていないか、デバイスが時刻を言わなければ `None`。
    #[must_use]
    pub fn latency(&self) -> Option<Duration> {
        let micros = self.0.latency.load(Ordering::Relaxed);
        (micros > 0).then(|| Duration::from_micros(micros.into()))
    }
}

/// 入力のコールバックの側。
pub struct Feed {
    frames: Producer<[f32; 2]>,
    marks: Producer<Mark>,
    channels: usize,
    left: usize,
    right: usize,
    /// これまでに列へ入れた数。
    index: u64,
    counts: Arc<Counts>,
}

impl Feed {
    /// 届いた `data` (デバイスのチャンネル数で interleaved) を渡す。`at` は、その頭がマイクに届いた時刻 (ナノ秒)。
    /// 数でない値は 0 にする。列に入りきらなければ、丸ごと渡さない (出力の側が、捨ててやり直す)。
    pub fn fill(&mut self, data: &[f32], at: u64) {
        let count = data.len() / self.channels;
        self.counts.block.fetch_max(count, Ordering::Relaxed);
        let Ok(chunk) = self.frames.write_chunk_uninit(count) else {
            return;
        };
        let (left, right) = (self.left, self.right);
        let side = |frame: &[f32], place: usize| {
            let value = frame.get(place).copied().unwrap_or(0.0);
            if value.is_finite() {
                value
            } else {
                0.0
            }
        };
        let frames = data.chunks_exact(self.channels);
        // 時刻を先に入れる: 音だけが見えることはない。いっぱいなら、前の時刻から数える。
        let _ = self.marks.push(Mark {
            index: self.index,
            nanos: at,
        });
        self.index +=
            chunk.fill_from_iter(frames.map(|it| [side(it, left), side(it, right)])) as u64;
    }
}

/// 追いつき方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lean {
    Even,
    /// 列を増やすために、ゆっくり読む。
    Slow,
    /// 列を減らすために、速く読む。
    Fast,
}

/// 読む速さを決める。音には触らず、数だけを見る。
#[derive(Debug, Clone)]
struct Pace {
    /// 時計がずれていないときの速さ。
    nominal: u64,
    lean: Lean,
    /// 出力 1 回で読む数の、これまでの最大。
    taken: usize,
    /// 見張っているあいだの、残りの最小。
    low: usize,
    /// 見張り終わるまでの、出力のフレーム数。
    left: usize,
    watch: usize,
    /// いつも残しておく数。
    margin: usize,
    /// これだけ残っていれば、次に見るまで途切れない数。
    safe: usize,
    glut: usize,
    /// 速さを変えたまま、見張り 1 回のあいだに動く数。
    coast: usize,
}

impl Pace {
    fn new(input_rate: u32, output_rate: u32) -> Self {
        let watch = (output_rate / WATCH) as usize;
        Self {
            nominal: u64::from(input_rate) * ONE / u64::from(output_rate.max(1)),
            lean: Lean::Even,
            taken: 0,
            low: usize::MAX,
            left: watch,
            watch,
            // 下げきるのに要る 1 ms、届く時刻のゆらぎの 1 ms、次に見るまでに時計がずれるぶんの 1 ms。
            margin: (input_rate / FADE * 3) as usize + 4,
            safe: (input_rate / FADE * 5 / 2) as usize + 4,
            glut: (input_rate / GLUT) as usize,
            coast: (input_rate / WATCH / BEND) as usize,
        }
    }

    const fn step(&self) -> u64 {
        match self.lean {
            Lean::Even => self.nominal,
            Lean::Slow => self.nominal - self.nominal / BEND as u64,
            Lean::Fast => self.nominal + self.nominal / BEND as u64,
        }
    }

    /// 鳴り始めに、列にあるべき数。`block` は、入力の 1 ブロック。
    const fn wanted(&self, block: usize) -> usize {
        block + self.taken + self.margin
    }

    /// 2 つのコールバックの順が入れ替わると、1 度に動く数。
    fn swing(&self, block: usize) -> usize {
        block.min(self.taken)
    }

    /// 鳴り始める。
    const fn start(&mut self) {
        (self.lean, self.low, self.left) = (Lean::Even, usize::MAX, self.watch);
    }

    /// 出力 `frames` フレームを読んだあとに、`rest` 残る。`block` は、入力の 1 ブロック。
    fn watch(&mut self, rest: usize, frames: usize, block: usize) {
        self.low = self.low.min(rest);
        self.left = self.left.saturating_sub(frames);
        if self.left > 0 {
            return;
        }
        let swing = self.swing(block);
        let aim = self.margin + swing;
        let low = std::mem::replace(&mut self.low, usize::MAX);
        self.left = self.watch;
        self.lean = match self.lean {
            // 次に見るまでに、入れ替わりで 1 ブロック減り、時計がずれ、遅れて届いても、下げきるぶんが残るように。
            Lean::Even if low < swing + self.safe => Lean::Slow,
            Lean::Even if low > aim + swing / 2 + self.coast => Lean::Fast,
            Lean::Slow if low < aim => Lean::Slow,
            // 次に見るまでに、ねらいを通り過ぎない。
            Lean::Fast if low > aim + self.coast => Lean::Fast,
            _ => Lean::Even,
        };
    }

    /// 追いつくのを待てないほど、たまっているか。
    fn is_glutted(&self, rest: usize, block: usize) -> bool {
        rest > self.margin + 2 * (block + self.taken) + self.glut
    }
}

/// 出力のコールバックの側の、いま。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Voice {
    /// 黙って、たまるのを待っている。
    Waiting,
    Playing,
    /// あと何フレーム読んだら、下げ始める。下げきったら、列を捨てて、待つ。
    Ending(usize),
}

/// 出力のコールバックの側。
pub struct Ear {
    frames: Consumer<[f32; 2]>,
    marks: Consumer<Mark>,
    mark: Option<Mark>,
    /// これまでに列から出した数。
    index: u64,
    kernel: Option<&'static Kernel>,
    /// 補間の窓の長さの半分。
    half: usize,
    /// 補間の窓。同じものを 2 つ続けて書いて、どこからでも 1 続きに読む。
    window: [Vec<f32>; 2],
    /// `window` の、いちばん古いフレームのところ。
    oldest: usize,
    /// 次に読む位置の小数部分。
    fraction: u32,
    pace: Pace,
    voice: Voice,
    /// 音量 (`fade` が 1 倍)。
    gain: u32,
    fade: u32,
    leaving: bool,
    /// 前に読んでから、誰も読んでいないあいだがあった: 列にあるのは古い音で、途中が抜けているかもしれない。
    stale: bool,
    input_rate: u32,
    counts: Arc<Counts>,
}

/// 入力から出力へ渡す組を作る。確保は、すべてここで済む。
#[must_use]
pub fn monitor(shape: Shape) -> (Feed, Ear, Dial) {
    let Shape {
        channels,
        first,
        count,
        input_rate,
        output_rate,
    } = shape;
    let counts = Arc::new(Counts::default());
    let (frames, received) = RingBuffer::new(input_rate.max(FADE) as usize);
    let (marks, noted) = RingBuffer::new(MARKS);
    let pace = Pace::new(input_rate, output_rate);
    let left = usize::from(first);
    let feed = Feed {
        frames,
        marks,
        channels: usize::from(channels.max(1)),
        left,
        right: if count > 1 { left + 1 } else { left },
        index: 0,
        counts: Arc::clone(&counts),
    };
    // 表は、もとの速さで選ぶ: 追いついているあいだに、音色が変わらない。
    let speed = f64::from(input_rate) / f64::from(output_rate.max(1));
    let kernel = Kernels::shared().at(speed);
    let half = kernel.map_or(1, Kernel::half);
    let taps = half * 2;
    let ear = Ear {
        frames: received,
        marks: noted,
        mark: None,
        index: 0,
        kernel,
        half,
        window: [vec![0.0; taps * 2], vec![0.0; taps * 2]],
        oldest: 0,
        fraction: 0,
        pace,
        voice: Voice::Waiting,
        gain: 0,
        fade: (output_rate / FADE).max(1),
        leaving: false,
        stale: true,
        input_rate,
        counts: Arc::clone(&counts),
    };
    (feed, ear, Dial(counts))
}

impl Ear {
    /// `frames` フレーム読むのに、列から出す数。
    fn need(&self, frames: usize) -> usize {
        let end =
            u64::from(self.fraction).saturating_add(self.pace.step().saturating_mul(frames as u64));
        usize::try_from(end >> 32).unwrap_or(usize::MAX)
    }

    /// `available` フレームあれば読める長さ。
    fn playable(&self, available: usize) -> usize {
        // `need(n) <= available` となる、いちばん大きい `n`。
        let room = (available as u64 + 1) * ONE - 1 - u64::from(self.fraction);
        usize::try_from(room / self.pace.step().max(1)).unwrap_or(usize::MAX)
    }

    /// 出力のコールバックの頭で 1 度: このあと [`read`](Self::read) で、合わせて `frames` フレーム読む。`leaves` は、その頭が
    /// スピーカーから出る時刻 (ナノ秒。分からなければ `None`)。
    pub fn begin(&mut self, frames: usize, leaves: Option<u64>) {
        if std::mem::replace(&mut self.stale, false) {
            self.skip(self.frames.slots());
        }
        let block = self.counts.block.load(Ordering::Relaxed);
        let available = self.frames.slots();
        self.pace.taken = self.pace.taken.max(self.need(frames));
        if self.voice == Voice::Waiting {
            let taps = self.half * 2;
            let wanted = self.pace.wanted(block) + taps;
            if self.is_leaving() || block == 0 || available < wanted {
                self.counts.latency.store(0, Ordering::Relaxed);
                return;
            }
            self.skip(available - wanted);
            // 窓を、届いた音で満たしてから鳴らす: 音の頭が、無音からの飛びにならない。
            for _ in 0..taps {
                self.advance(taps);
            }
            (self.fraction, self.gain) = (0, 0);
            self.pace.start();
            self.voice = Voice::Playing;
        }
        // 途切れて下げるところでも、やめるなら、いますぐ下げる。
        if self.is_leaving() && self.voice != Voice::Waiting {
            self.voice = Voice::Ending(0);
        }
        let available = self.frames.slots();
        if self.voice == Voice::Playing {
            let need = self.need(frames);
            let rest = available.saturating_sub(need);
            let reserve = self.need(self.fade as usize + 1) + 1;
            if available < need + reserve {
                self.counts.underruns.fetch_add(1, Ordering::Relaxed);
                let playable = self.playable(available);
                self.voice = Voice::Ending(playable.saturating_sub(self.fade as usize));
            } else if self.pace.is_glutted(rest, block) {
                self.counts.overruns.fetch_add(1, Ordering::Relaxed);
                self.voice = Voice::Ending(0);
            } else {
                self.pace.watch(rest, frames, block);
            }
        }
        self.measure(leaves);
    }

    /// 次に出るフレームが、マイクに届いてからどれだけたつかを書く。
    fn measure(&mut self, leaves: Option<u64>) {
        while let Ok(mark) = self.marks.peek() {
            if mark.index > self.index {
                break;
            }
            self.mark = self.marks.pop().ok();
        }
        let nanos = |frames: u64| frames * 1_000_000_000 / u64::from(self.input_rate.max(1));
        // いま出るのは、窓の、真ん中のすぐ手前のフレーム。
        let behind = nanos(self.half as u64 + 1);
        let since = |mark: Mark| {
            let newest = mark.nanos + nanos(self.index.saturating_sub(mark.index));
            let took = leaves?.checked_add(behind)?.checked_sub(newest)?;
            u32::try_from(took / 1_000).ok()
        };
        let latency = self.mark.and_then(since).unwrap_or(0);
        self.counts.latency.store(latency, Ordering::Relaxed);
    }

    /// 次の `out` を書く。
    pub fn read(&mut self, out: &mut [Frame]) {
        let step = self.pace.step();
        for frame in out {
            *frame = [0.0; 2];
            match &mut self.voice {
                Voice::Waiting => continue,
                Voice::Playing => self.gain = (self.gain + 1).min(self.fade),
                Voice::Ending(0) => {
                    self.gain = self.gain.saturating_sub(1);
                    if self.gain == 0 {
                        self.voice = Voice::Waiting;
                        self.skip(self.frames.slots());
                        continue;
                    }
                }
                Voice::Ending(left) => {
                    *left -= 1;
                    self.gain = (self.gain + 1).min(self.fade);
                }
            }
            let taps = self.half * 2;
            let gain = f64::from(self.gain) / f64::from(self.fade);
            for (side, window) in frame.iter_mut().zip(&self.window) {
                let seen = window.get(self.oldest..self.oldest + taps);
                let value = self
                    .kernel
                    .map_or(0.0, |it| it.read(self.fraction, seen.unwrap_or_default()));
                *side = value * gain;
            }
            let next = u64::from(self.fraction) + step;
            for _ in 0..next >> 32 {
                self.advance(taps);
            }
            self.fraction = (next & (ONE - 1)) as u32;
        }
    }

    /// 列から 1 フレーム出して、窓に入れる。
    fn advance(&mut self, taps: usize) {
        let frame = self.frames.pop();
        self.index += u64::from(frame.is_ok());
        for (window, value) in self.window.iter_mut().zip(frame.unwrap_or_default()) {
            for place in [self.oldest, self.oldest + taps] {
                if let Some(place) = window.get_mut(place) {
                    *place = value;
                }
            }
        }
        self.oldest = (self.oldest + 1) % taps;
    }

    /// 列から `count` フレームを、読まずに出す。
    fn skip(&mut self, count: usize) {
        if let Ok(chunk) = self.frames.read_chunk(count) {
            chunk.commit_all();
            self.index += count as u64;
        }
    }

    /// やめるところか。入力の側がなくなっていれば、頼まれなくても、残りで下げてやめる。
    fn is_leaving(&self) -> bool {
        self.leaving || self.frames.is_abandoned()
    }

    /// 聞くのをやめる。下げきったら [`has_left`](Self::has_left) が真になる。
    pub const fn leave(&mut self) {
        self.leaving = true;
    }

    /// 黙っていて、もう鳴らないか。
    #[must_use]
    pub fn has_left(&self) -> bool {
        self.is_leaving() && self.voice == Voice::Waiting
    }

    /// また聞く。止めているあいだにたまった音は、鳴らさない。
    pub const fn stay(&mut self) {
        (self.leaving, self.stale) = (false, true);
    }

    /// 入力の側が、もう壊れたか。`dial` は、この組のもの。真になってから両方を捨てれば、置き場を解放するのは、捨てたスレッドになる。
    #[must_use]
    pub fn is_released(&self, dial: &Dial) -> bool {
        // 数の置き場を持っているのは、自分と `dial` だけ。
        self.frames.is_abandoned()
            && self.marks.is_abandoned()
            && Arc::ptr_eq(&self.counts, &dial.0)
            && Arc::strong_count(&self.counts) == 2
    }
}

/// トラック 1 つの、入力の音の門。開け閉めは、かけら 1 つの中で上げ下げする。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Gate(u32);

impl Gate {
    pub(crate) const SHUT: Self = Self(0);

    /// 閉じきっているか。
    pub(crate) const fn is_shut(self) -> bool {
        self.0 == 0
    }

    /// 次の `heard` を、門を通して `out` に足す。`open` なら開ける向きに、そうでなければ閉じる向きに、`ramp` フレームかけて動かす。
    /// 返すのは、音のあるところまでの長さ。
    pub(crate) fn pass(
        &mut self,
        open: bool,
        ramp: u32,
        heard: &[Frame],
        out: &mut [Frame],
    ) -> usize {
        let ramp = ramp.max(1);
        let mut passed = 0;
        for (out, heard) in out.iter_mut().zip(heard) {
            self.0 = if open {
                (self.0 + 1).min(ramp)
            } else {
                self.0.saturating_sub(1)
            };
            if self.0 == 0 {
                break;
            }
            let gain = f64::from(self.0) / f64::from(ramp);
            for (out, heard) in out.iter_mut().zip(heard) {
                *out += heard * gain;
            }
            passed += 1;
        }
        passed
    }
}

#[cfg(test)]
#[path = "monitor_tests.rs"]
mod tests;
