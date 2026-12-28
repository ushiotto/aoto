//! 取り込む前に聞く音 (試し聞き) の声。曲のものではない: 計画にも、書き出しにも、録音にも、マスターのメーターにも入らず、
//! アプリの出力のコールバックが、エンジンの出力のあとで足す ([`Stage::mix`])。
//!
//! ```text
//!  読む側    Feeder::pour ─▶ [ 音の列 (2 秒) ] ─┐
//!  制御側    Booth::play ──▶ [ 頼みの列 ] ──────┴▶ Stage::mix  出力のコールバック
//!            Booth::stop ──▶ 鳴らしてよい番号 ───▶
//!            Booth::reclaim ◀── [ 帰りの列 ] ◀──── 終わったもの (解放は制御側)
//! ```
//!
//! [`Stage::mix`] は、待たず、確保せず、解放せず、I/O をしない。鳴らすものがなければ、出力に触らない。
//!
//! # どの列を、いつ読むか
//!
//! 声は 1 つ。呼ばれるたびに、頭で番号を 1 度読む。
//!
//! 1. 鳴っている声の番号がまだよければ、その声の列だけを読む。
//! 2. よくなければ (別の音・停止・別の文書)、[`FALL`] で下げきる。そのあいだも読むのは、その声の列だけ。頼みの列は見ない。
//! 3. 声が終わったら、帰りの列へ入れ、頼みの列の先頭を見る。番号の古いものは、1 フレームも鳴らさずに帰りの列へ移す。よい番号のものは、
//!    **そのフレームから**鳴らす。その文書の計画がまだ届いていなければ、列に置いたまま待つ。
//!
//! だから、下げている途中に何度頼まれても、下げ直さない。1 度のコールバックのあいだに 3 度頼まれたら、鳴るのは最後の 1 つだけ。
//!
//! 番号は増えるだけで、使い回さない。止めるのは番号を替えるだけなので、読む側が止まっていても、必ず止まる。
//!
//! # 音が足りないとき
//!
//! 残りが下げきるのに要る長さになったら、その残りで下げきって黙り、1 度を [`Look::gaps`] に数える。[`READY`] ぶんたまったら、続きから鳴らす。
//! 終わりまで入った音は、残りがどれだけ短くても鳴らしきる。
//!
//! # 大きさを判断しない
//!
//! ここは、0 dBFS を超える値も、そのまま掛けて足す。ピークと、超えた数を数えるだけ ([`Look`])。大きすぎるファイルを
//! 鳴らす前に止めるかどうかは、列へ入れる前に値を見ている、読む側が決める。

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

use aoto_core::{Generation, SampleRate};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::dsp::db_to_gain;
use crate::to_sample;

mod shift;

pub use shift::Shift;

/// 音の列の長さ (秒)。
const HELD: u32 = 2;
/// 鳴り始めに上げる長さ (1 秒の、これ分の 1)。打音の頭を削らないように、短い。
const RISE: u32 = 1_000;
/// 下げきる長さと、大きさを替える長さ (1 秒の、これ分の 1)。
const FALL: u32 = 200;
/// 鳴り始めるのに、たまっているべき長さ (1 秒の、これ分の 1)。
const READY: u32 = 20;
/// 制御側へまだ戻っていない音の数の上限。頼みの列も帰りの列もこの大きさなので、コールバックが返せなくなることはない。
pub const LENT: usize = 4;

/// 大きさ (dB)。ファイルより大きくはしない。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level(f64);

impl Level {
    pub const MIN_DB: f64 = -70.0;
    pub const MAX_DB: f64 = 0.0;
    pub const DEFAULT: Self = Self(-12.0);

    /// 範囲の外か、数でなければ `None`。
    #[must_use]
    pub fn new(db: f64) -> Option<Self> {
        (Self::MIN_DB..=Self::MAX_DB)
            .contains(&db)
            .then_some(Self(db))
    }

    #[must_use]
    pub const fn db(self) -> f64 {
        self.0
    }
}

impl Default for Level {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// 音 1 つの、いまの段階。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    /// まだ鳴り始めていないか、足りなくて黙っている。
    Waiting = 0,
    Playing = 1,
    /// 終わった。鳴らずに終わったものは [`Look::frames`] が 0。
    Over = 2,
}

/// 音 1 つについて、コールバックが書き、制御側が読む数。大きさを掛ける前の、ファイルの値のこと。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub phase: Phase,
    /// 列から読んだフレーム数。
    pub frames: u64,
    /// ここまでのピーク (1.0 が 0 dBFS)。
    pub peak: f32,
    /// 0 dBFS を超えた値の数。
    pub over: u64,
    /// 足りずに黙った回数。
    pub gaps: u32,
}

#[derive(Debug, Default)]
struct Notes {
    phase: AtomicU8,
    frames: AtomicU64,
    peak: AtomicU32,
    over: AtomicU64,
    gaps: AtomicU32,
}

/// 音 1 つの数を読む口。
#[derive(Debug, Clone)]
pub struct Dial(Arc<Notes>);

impl Dial {
    #[must_use]
    pub fn look(&self) -> Look {
        // 段階を先に読む: 終わりが見えたら、残りの数も終わりのもの。
        let phase = match self.0.phase.load(Ordering::Acquire) {
            0 => Phase::Waiting,
            1 => Phase::Playing,
            _ => Phase::Over,
        };
        Look {
            phase,
            frames: self.0.frames.load(Ordering::Relaxed),
            peak: f32::from_bits(self.0.peak.load(Ordering::Relaxed)),
            over: self.0.over.load(Ordering::Relaxed),
            gaps: self.0.gaps.load(Ordering::Relaxed),
        }
    }
}

/// 音の列に、このあとも入るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Supply {
    Open = 0,
    /// 終わりまで入った。
    Whole = 1,
    /// 途中で、入れるのをやめた。
    Cut = 2,
}

/// 読む側の口。捨てると、途中でやめたことになる (残りで下げきって終わる)。
#[derive(Debug)]
pub struct Feeder {
    frames: Producer<[f32; 2]>,
    supply: Arc<AtomicU8>,
    end: Supply,
}

impl Feeder {
    /// いま入る数。
    #[must_use]
    pub fn room(&self) -> usize {
        self.frames.slots()
    }

    /// 出力のレートの音を、入るだけ入れて、入った数を返す。数でない値と無限大は 0 にする。
    pub fn pour(&mut self, frames: &[[f32; 2]]) -> usize {
        let count = frames.len().min(self.room());
        let Ok(chunk) = self.frames.write_chunk_uninit(count) else {
            return 0;
        };
        let clean = |value: f32| if value.is_finite() { value } else { 0.0 };
        chunk.fill_from_iter(frames.iter().map(|frame| frame.map(clean)))
    }

    /// 終わりまで入れた。
    pub fn finish(mut self) {
        self.end = Supply::Whole;
    }
}

impl Drop for Feeder {
    fn drop(&mut self) {
        // 最後に入れた音のあと: これが見えたら、音もすべて見えている。
        self.supply.store(self.end as u8, Ordering::Release);
    }
}

/// 鳴らす音 1 つ。[`Booth::play`] に渡す。
#[derive(Debug)]
pub struct Reel {
    frames: Consumer<[f32; 2]>,
    supply: Arc<AtomicU8>,
    notes: Arc<Notes>,
    rate: SampleRate,
}

impl Reel {
    fn supply(&self) -> Supply {
        match self.supply.load(Ordering::Acquire) {
            0 => Supply::Open,
            1 => Supply::Whole,
            _ => Supply::Cut,
        }
    }
}

/// 鳴らし始められなかったわけ。何も変わっていない: 鳴っていた音は、鳴ったまま。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// 別のレートの流れのために用意した音。
    Rate,
    /// 前に渡した音が、まだ [`LENT`] 個戻っていない。
    Busy,
}

/// 制御側が書き、コールバックが読む数。
#[derive(Debug)]
struct Orders {
    /// 鳴らしてよい番号。0 なら、どれも鳴らさない。
    allowed: AtomicU64,
    /// 大きさの倍率 (`f64` のビット)。
    gain: AtomicU64,
}

/// 番号と文書の付いた音。
#[derive(Debug)]
struct Errand {
    turn: u64,
    document: Generation,
    reel: Reel,
}

/// 制御側の口。流れ 1 つに 1 つ。
#[derive(Debug)]
pub struct Booth {
    errands: Producer<Errand>,
    back: Consumer<Reel>,
    orders: Arc<Orders>,
    rate: SampleRate,
    /// 最後に使った番号。
    turn: u64,
    /// 渡して、まだ戻っていない数。
    lent: usize,
}

/// `rate` で動く流れのための組を作る。コールバックの側の確保は、すべてここで済む。
#[must_use]
pub fn preview(rate: SampleRate) -> (Booth, Stage) {
    let gain = db_to_gain(Level::DEFAULT.db());
    let orders = Arc::new(Orders {
        allowed: AtomicU64::new(0),
        gain: AtomicU64::new(gain.to_bits()),
    });
    let (errands, asked) = RingBuffer::new(LENT);
    let (back, returned) = RingBuffer::new(LENT);
    let booth = Booth {
        errands,
        back: returned,
        orders: Arc::clone(&orders),
        rate,
        turn: 0,
        lent: 0,
    };
    let stage = Stage {
        errands: asked,
        back,
        orders,
        voice: None,
        pace: Pace::new(rate),
        gain: Gain::at(gain),
    };
    (booth, stage)
}

impl Booth {
    /// 音 1 つぶんの列を用意する。確保はここ。
    #[must_use]
    pub fn reel(&self) -> (Feeder, Reel, Dial) {
        let (frames, held) = RingBuffer::new((self.rate.hz() * HELD) as usize);
        let supply = Arc::new(AtomicU8::new(Supply::Open as u8));
        let notes = Arc::new(Notes::default());
        let feeder = Feeder {
            frames,
            supply: Arc::clone(&supply),
            end: Supply::Cut,
        };
        let reel = Reel {
            frames: held,
            supply,
            notes: Arc::clone(&notes),
            rate: self.rate,
        };
        (feeder, reel, Dial(notes))
    }

    /// `document` の計画が鳴っているあいだに、`reel` を頭から鳴らす。前の音は、下げきって終わる。
    ///
    /// # Errors
    /// 鳴らし始められなければ、そのわけ。何も変えない。
    pub fn play(&mut self, document: Generation, reel: Reel) -> Result<(), Refused> {
        self.reclaim();
        if reel.rate != self.rate {
            return Err(Refused::Rate);
        }
        if self.lent >= LENT {
            return Err(Refused::Busy);
        }
        self.turn += 1;
        // 番号を先に替える: 入れたものがコールバックに見えたとき、前の番号のままで、古いと見なされない。
        self.orders.allowed.store(self.turn, Ordering::Release);
        let errand = Errand {
            turn: self.turn,
            document,
            reel,
        };
        // 戻っていないものが `LENT` より少ないので、必ず入る。
        if self.errands.push(errand).is_ok() {
            self.lent += 1;
        }
        Ok(())
    }

    /// 鳴っているものも、待っているものも、止める。
    pub fn stop(&self) {
        self.orders.allowed.store(0, Ordering::Release);
    }

    pub fn set_level(&self, level: Level) {
        let gain = db_to_gain(level.db()).to_bits();
        self.orders.gain.store(gain, Ordering::Relaxed);
    }

    /// 終わって戻ってきた音を、ここ (呼んだスレッド) で解放する。
    pub fn reclaim(&mut self) {
        while self.back.pop().is_ok() {
            self.lent = self.lent.saturating_sub(1);
        }
    }

    /// 渡して、まだ戻っていない数。
    #[must_use]
    pub const fn lent(&self) -> usize {
        self.lent
    }
}

/// レートで決まる長さ (フレーム)。
#[derive(Debug, Clone, Copy)]
struct Pace {
    /// 上げきる長さ。
    rise: u32,
    /// 下げきる長さ。
    fall: u32,
    ready: usize,
}

impl Pace {
    fn new(rate: SampleRate) -> Self {
        let part = |of: u32| (rate.hz() / of).max(1);
        Self {
            rise: part(RISE),
            fall: part(FALL),
            ready: part(READY) as usize,
        }
    }

    /// 開ききったときの、門の値。上げるときは `fall`、下げるときは `rise` ずつ動かすと、どちらもちょうどの長さで終わる。
    const fn full(self) -> u32 {
        self.rise * self.fall
    }
}

/// 大きさの倍率。替わったら、直線で移る。
#[derive(Debug, Clone, Copy)]
struct Gain {
    from: f64,
    to: f64,
    /// 移り終わるまでのフレーム数。
    left: u32,
}

impl Gain {
    const fn at(gain: f64) -> Self {
        Self {
            from: gain,
            to: gain,
            left: 0,
        }
    }

    /// `length` フレームかけて `to` へ移り始める。もう向かっているなら、そのまま。
    fn head_for(&mut self, to: f64, length: u32) {
        if to.to_bits() != self.to.to_bits() {
            (self.from, self.to, self.left) = (self.now(length), to, length);
        }
    }

    fn now(&self, length: u32) -> f64 {
        if self.left == 0 {
            return self.to;
        }
        self.to + (self.from - self.to) * f64::from(self.left) / f64::from(length)
    }

    fn next(&mut self, length: u32) -> f64 {
        self.left = self.left.saturating_sub(1);
        self.now(length)
    }
}

/// 鳴っている音 1 つ。
#[derive(Debug)]
struct Voice {
    turn: u64,
    document: Generation,
    reel: Reel,
    /// 門の開き。[`Pace::full`] で全部。
    gate: u32,
    phase: Phase,
    /// もう鳴らしてはいけない。下げきったら終わる。
    leaving: bool,
    /// 足りなくて、下げている。
    dipping: bool,
    frames: u64,
    peak: f32,
    over: u64,
    gaps: u32,
}

impl Voice {
    fn new(errand: Errand) -> Self {
        Self {
            turn: errand.turn,
            document: errand.document,
            reel: errand.reel,
            gate: 0,
            phase: Phase::Waiting,
            leaving: false,
            dipping: false,
            frames: 0,
            peak: 0.0,
            over: 0,
            gaps: 0,
        }
    }

    /// `out` に足す。終わったら、次の声が始まるフレームを返す。
    fn add(&mut self, out: &mut [[f32; 2]], pace: Pace, gain: &mut Gain) -> Option<usize> {
        // 終わりの印を先に見る: 印が見えたら、数えた残りが、残りのすべて。
        let supply = self.reel.supply();
        let mut have = self.reel.frames.slots();
        for (at, frame) in out.iter_mut().enumerate() {
            self.phase = self.phase_with(supply, have, pace);
            match self.phase {
                Phase::Waiting => continue,
                Phase::Playing => {}
                Phase::Over => return Some(at),
            }
            // 残りをすべて使えば、ちょうど下げきれるところ。
            self.dipping |= supply != Supply::Whole && have <= pace.fall as usize;
            self.gate = if self.leaving || self.dipping {
                self.gate.saturating_sub(pace.rise)
            } else {
                (self.gate + pace.fall).min(pace.full())
            };
            let sound = self.reel.frames.pop().unwrap_or_default();
            have = have.saturating_sub(1);
            self.note(sound);
            let scale = gain.next(pace.fall) * f64::from(self.gate) / f64::from(pace.full());
            for (sample, value) in frame.iter_mut().zip(sound) {
                *sample = to_sample(f64::from(*sample) + f64::from(value) * scale);
            }
            if self.gate == 0 {
                if self.leaving || supply == Supply::Cut {
                    self.phase = Phase::Over;
                    return Some(at + 1);
                }
                (self.phase, self.dipping) = (Phase::Waiting, false);
                self.gaps += 1;
            }
        }
        None
    }

    /// 列に `have` フレームあるときの、次のフレームでの段階。
    fn phase_with(&self, supply: Supply, have: usize, pace: Pace) -> Phase {
        match self.phase {
            // 黙っているところから下げるものは、ない。
            Phase::Waiting if self.leaving => Phase::Over,
            Phase::Waiting if supply == Supply::Open && have < pace.ready => Phase::Waiting,
            Phase::Waiting | Phase::Playing if have > 0 => Phase::Playing,
            _ => Phase::Over,
        }
    }

    fn note(&mut self, sound: [f32; 2]) {
        self.frames += 1;
        for value in sound {
            self.peak = self.peak.max(value.abs());
            self.over += u64::from(value.abs() > 1.0);
        }
    }

    fn publish(&self) {
        let notes = &self.reel.notes;
        notes.frames.store(self.frames, Ordering::Relaxed);
        notes.peak.store(self.peak.to_bits(), Ordering::Relaxed);
        notes.over.store(self.over, Ordering::Relaxed);
        notes.gaps.store(self.gaps, Ordering::Relaxed);
        notes.phase.store(self.phase as u8, Ordering::Release);
    }
}

/// 出力のコールバックの側。
#[derive(Debug)]
pub struct Stage {
    errands: Consumer<Errand>,
    back: Producer<Reel>,
    orders: Arc<Orders>,
    voice: Option<Voice>,
    pace: Pace,
    gain: Gain,
}

impl Stage {
    /// 鳴っている音を、`out` (左右の順の interleaved) に足す。`document` は、いま鳴らしている計画の文書。
    /// 鳴らすものがなければ、`out` に触らない。出力は、ブロックの切り方によらない。
    pub fn mix(&mut self, document: Generation, out: &mut [f32]) {
        let allowed = self.orders.allowed.load(Ordering::Acquire);
        let to = f64::from_bits(self.orders.gain.load(Ordering::Relaxed));
        let mut rest = out.as_chunks_mut::<2>().0;
        loop {
            if self.voice.is_none() {
                // 鳴っていないあいだに替わった大きさには、移っていくところがない。
                self.gain = Gain::at(to);
                self.voice = self.next(allowed, document);
            }
            let Some(voice) = &mut self.voice else {
                return;
            };
            self.gain.head_for(to, self.pace.fall);
            // 1 度だめになったら、番号や文書が戻っても、鳴らし続けない。
            voice.leaving |= voice.turn != allowed || voice.document != document;
            let ended = voice.add(rest, self.pace, &mut self.gain);
            voice.publish();
            let Some(at) = ended else {
                return;
            };
            rest = rest.get_mut(at..).unwrap_or_default();
            if !self.give_back() {
                return;
            }
        }
    }

    /// 列の先頭のもの。番号の古いものも取り出す: 鳴らないまま終わって、返る。
    fn next(&mut self, allowed: u64, document: Generation) -> Option<Voice> {
        let first = self.errands.peek().ok()?;
        if first.turn == allowed && first.document != document {
            return None;
        }
        self.errands.pop().ok().map(Voice::new)
    }

    /// 終わった声の音を、制御側へ返す。渡すのは [`LENT`] 個までなので、必ず入る。入らなければ、ここで解放はせずに、持ち続ける。
    fn give_back(&mut self) -> bool {
        if self.back.is_full() {
            return false;
        }
        (self.voice.take()).is_none_or(|voice| self.back.push(voice.reel).is_ok())
    }
}
