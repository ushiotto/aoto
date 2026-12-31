//! 時間の語彙。フレーム (整数のサンプル位置) と拍 (整数の tick) を別の型にし、
//! 行き来は [`TempoClock`] の変換だけにする。単位をまたぐ演算子は用意しない。
//!
//! # 契約
//!
//! - **時計は整数。** 位置は [`SampleFrame`] か [`Beats`] で持ち、浮動小数を足し込んで進めない。
//!   何時間たっても誤差は増えない。
//! - **イベントは、その拍を含むフレームで起きる。** 拍 `b` のイベントのフレームは [`TempoClock::frame_at`]
//!   (`beats_at(f) <= b` を満たす最後のフレーム `f`) で、実時間より早まるのは 1 フレーム未満。
//! - **ブロックの切り方で結果は変わらない。** ブロック `[s, e)` が受け持つ拍は
//!   `[beats_at(s), beats_at(e))` で、隣り合うブロックの範囲はすき間も重なりもなくつながる。
//! - **順序。** ブロックを [`LoopRegion::split`] / [`Seek::split`] で切った区間は、返る順に処理する。
//!   区間の中のイベントは拍の小さい順、同じ拍なら渡した列の順。ループの終わりちょうどのイベントは
//!   鳴らず、ループの始まりちょうどのイベントは折り返したフレームで鳴る。
//! - **値域の端では飽和する。** `u64` に収まらない結果は最大値で止まる (panic しない)。フレームは
//!   192 kHz で 300 万年、拍は 999 BPM で 3000 年以上先なので、上の性質はその手前で成り立つ。
//!
//! 変換・分割・反復はメモリを確保しないので、音声スレッドから呼べる。
//! 確保するのは [`TempoMap`] を作るときと [`TempoMap::clock`] だけ
//! (テンポが 1 つの [`TempoClock::constant`] は確保しない)。

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::project::{MAX_BPM, MIN_BPM};

/// 1 拍 (4 分音符) の tick 数。`2^11 * 3^3 * 5^2 * 7`。
pub const TICKS_PER_BEAT: u64 = 9_676_800;
/// クリップを回す長さの下限 (1/480 拍)。これより短いクリップは、この長さで回る。
pub const MIN_CLIP_LOOP: Beats = Beats::from_ticks(TICKS_PER_BEAT / 480);
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;
pub const MAX_SAMPLE_RATE_HZ: u32 = 768_000;
pub const MAX_TIME_SIGNATURE_NUMERATOR: u8 = 64;
pub const MAX_TIME_SIGNATURE_DENOMINATOR: u8 = 64;

/// BPM を整数で持つときの刻み (1 BPM の 100 万分の 1)。
const MICRO: f64 = 1_000_000.0;
/// 1 分の秒数 × `MICRO`。テンポの比の分母に使う。
const MICRO_SECONDS_PER_MINUTE: u64 = 60_000_000;

// フレーム → 拍 → フレームが元に戻るのは、どのフレームにも別々の tick が当たるとき、
// つまり 1 フレームが 1 tick 以上のときだけ。一番粗くなる (最低テンポ・最高サンプルレート) 組で確かめる。
const _: () = assert!(
    TICKS_PER_BEAT as f64 * MIN_BPM >= 60.0 * MAX_SAMPLE_RATE_HZ as f64,
    "1 フレームが 1 tick より短くなり、フレーム → 拍 → フレームが元に戻らなくなります。\
     TICKS_PER_BEAT を増やすか、MAX_SAMPLE_RATE_HZ を下げるか、MIN_BPM を上げてください"
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", rename_all = "snake_case")]
pub enum TimeError {
    #[error("tempo must be between {MIN_BPM} and {MAX_BPM} BPM")]
    BpmOutOfRange,
    #[error("sample rate must be between {MIN_SAMPLE_RATE_HZ} and {MAX_SAMPLE_RATE_HZ} Hz")]
    SampleRateOutOfRange,
    #[error(
        "time signature must be 1..={MAX_TIME_SIGNATURE_NUMERATOR} over a power of two up to {MAX_TIME_SIGNATURE_DENOMINATOR}"
    )]
    InvalidTimeSignature,
    #[error("beats must be a finite number that is not negative")]
    BeatsOutOfRange,
    #[error("tempo changes must be after beat 0 and in strictly ascending order")]
    TempoChangesOutOfOrder,
    #[error("a range must not end before it starts")]
    ReversedRange,
    #[error("a loop must be at least one frame long")]
    EmptyLoop,
}

fn saturate(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn to_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn widen(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// フレーム (全チャンネルの 1 サンプルぶん) の位置。0 から数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SampleFrame(u64);

impl SampleFrame {
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub const fn new(frame: u64) -> Self {
        Self(frame)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// `frames` フレーム先の位置。
    #[must_use]
    pub const fn saturating_add(self, frames: u64) -> Self {
        Self(self.0.saturating_add(frames))
    }

    /// `earlier` から何フレーム進んだか。`earlier` のほうが後なら `None`。
    #[must_use]
    pub const fn frames_since(self, earlier: Self) -> Option<u64> {
        self.0.checked_sub(earlier.0)
    }
}

/// 拍の上の位置を、tick に満たない端数まで持つもの。
///
/// サンプルレートの違う時計のあいだで、位置を受け渡すときに使う (音声デバイスを開き直すとき): フレームの頭の拍は、
/// tick ちょうどとは限らない。端数を捨てて渡すと、渡すたびに 1 tick 未満ずつ遅れる。
/// [`TempoClock::position_at`] が作り、[`TempoClock::anchored`] が受け取る。
///
/// `beats` より前の拍のイベントは、もう起きている。`beats` ちょうどの拍のイベントは、まだ起きていない
/// (イベントは、その拍を含むフレームで起きる)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct BeatPosition {
    beats: Beats,
    /// tick に満たない端数 (2^64 分のいくつか)。
    fraction: u64,
}

impl BeatPosition {
    /// 拍 0 ちょうど。
    pub const START: Self = Self::new(Beats::ZERO, 0);

    /// `beats` と、tick に満たない端数 `fraction` (2^64 分のいくつか)。
    #[must_use]
    pub const fn new(beats: Beats, fraction: u64) -> Self {
        Self { beats, fraction }
    }

    /// tick 未満を切り捨てた拍。
    #[must_use]
    pub const fn beats(self) -> Beats {
        self.beats
    }

    /// tick に満たない端数 (2^64 分のいくつか)。
    #[must_use]
    pub const fn fraction(self) -> u64 {
        self.fraction
    }
}

/// 拍で測った位置または長さ。1 拍は 4 分音符。
///
/// 中身は整数の tick (1 拍 = [`TICKS_PER_BEAT`])。浮動小数の拍を足し込むと誤差がたまり、
/// 何時間か後にはイベントが別のフレームへずれる。整数なら足し算は正確で、比較も `Eq` / `Ord` で済む。
/// `TICKS_PER_BEAT` は 2048・27・25・7 で割り切れるので、2048 分音符までと 3・5・7 連符を端数なしで置ける。
/// また、対応する最高のサンプルレートと最低のテンポでも 1 フレームが 1 tick 以上になる大きさなので、
/// どのフレームにも別々の値が当たる (`time.rs` の `const` の `assert!` で検査している)。
///
/// JSON では tick の整数。JavaScript の数値でも 2^53 tick (約 9 億拍) までは正確に表せる。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
pub struct Beats(u64);

impl Beats {
    pub const ZERO: Self = Self(0);
    pub const MAX: Self = Self(u64::MAX);

    #[must_use]
    pub const fn from_ticks(ticks: u64) -> Self {
        Self(ticks)
    }

    #[must_use]
    pub const fn ticks(self) -> u64 {
        self.0
    }

    /// ちょうど `beats` 拍。
    #[must_use]
    pub const fn whole(beats: u32) -> Self {
        Self((beats as u64).saturating_mul(TICKS_PER_BEAT))
    }

    /// 浮動小数の拍から、いちばん近い tick へ。
    ///
    /// # Errors
    /// 負・NaN・無限大・大きすぎる値は [`TimeError::BeatsOutOfRange`]。
    pub fn from_f64(beats: f64) -> Result<Self, TimeError> {
        let ticks = (beats * TICKS_PER_BEAT as f64).round();
        if !ticks.is_finite() || ticks < 0.0 || ticks >= u64::MAX as f64 {
            return Err(TimeError::BeatsOutOfRange);
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "直前で 0 以上 u64::MAX 未満の整数値であることを確かめている"
        )]
        let ticks = ticks as u64;
        Ok(Self(ticks))
    }

    /// 表示用。計算に使って [`Beats`] へ戻さない (戻すなら tick のまま計算する)。
    #[must_use]
    pub fn to_f64(self) -> f64 {
        self.0 as f64 / TICKS_PER_BEAT as f64
    }

    #[must_use]
    pub const fn checked_add(self, other: Self) -> Option<Self> {
        match self.0.checked_add(other.0) {
            Some(ticks) => Some(Self(ticks)),
            None => None,
        }
    }

    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// `other` のほうが大きければ `None`。
    #[must_use]
    pub const fn checked_sub(self, other: Self) -> Option<Self> {
        match self.0.checked_sub(other.0) {
            Some(ticks) => Some(Self(ticks)),
            None => None,
        }
    }
}

/// サンプルレート。[`MIN_SAMPLE_RATE_HZ`] 以上 [`MAX_SAMPLE_RATE_HZ`] 以下。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SampleRate(u32);

impl SampleRate {
    /// # Errors
    /// 範囲の外なら [`TimeError::SampleRateOutOfRange`]。
    pub const fn new(hz: u32) -> Result<Self, TimeError> {
        if hz < MIN_SAMPLE_RATE_HZ || hz > MAX_SAMPLE_RATE_HZ {
            return Err(TimeError::SampleRateOutOfRange);
        }
        Ok(Self(hz))
    }

    /// 範囲の外の値を、近いほうの端に寄せる (音声デバイスが言ってきた値を、断らずに受けるとき)。
    #[must_use]
    pub const fn clamped(hz: u32) -> Self {
        if hz < MIN_SAMPLE_RATE_HZ {
            Self(MIN_SAMPLE_RATE_HZ)
        } else if hz > MAX_SAMPLE_RATE_HZ {
            Self(MAX_SAMPLE_RATE_HZ)
        } else {
            Self(hz)
        }
    }

    #[must_use]
    pub const fn hz(self) -> u32 {
        self.0
    }
}

/// テンポ。`MIN_BPM` 以上 `MAX_BPM` 以下で、100 万分の 1 BPM の整数に丸めて持つ
/// (変換を整数の比で計算するため)。JSON では BPM の数値。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
pub struct Bpm(u32);

impl Bpm {
    /// # Errors
    /// 範囲の外や NaN なら [`TimeError::BpmOutOfRange`]。
    pub fn new(bpm: f64) -> Result<Self, TimeError> {
        if !bpm.is_finite() || !(MIN_BPM..=MAX_BPM).contains(&bpm) {
            return Err(TimeError::BpmOutOfRange);
        }
        Ok(Self::clamped(bpm))
    }

    /// 範囲の外の値を、近いほうの端に寄せる。NaN は `MIN_BPM` になる
    /// (音声スレッドのように、断る相手がいないところで使う)。
    #[must_use]
    pub fn clamped(bpm: f64) -> Self {
        // NaN は、どの比較も偽になるので下の端に落ちる。
        let bpm = if bpm >= MIN_BPM {
            bpm.min(MAX_BPM)
        } else {
            MIN_BPM
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "直前で MIN_BPM..=MAX_BPM に寄せていて、100 万倍しても u32 に収まる"
        )]
        let micro = (bpm * MICRO).round() as u32;
        Self(micro)
    }

    #[must_use]
    pub fn get(self) -> f64 {
        f64::from(self.0) / MICRO
    }

    /// `MICRO_SECONDS_PER_MINUTE * サンプルレート` フレームあたりの tick 数。
    fn ticks_per_span(self) -> u64 {
        TICKS_PER_BEAT.saturating_mul(u64::from(self.0))
    }
}

impl Serialize for Bpm {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.get())
    }
}

impl<'de> Deserialize<'de> for Bpm {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(f64::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// 拍子。分子は 1 以上 [`MAX_TIME_SIGNATURE_NUMERATOR`] 以下、分母は
/// [`MAX_TIME_SIGNATURE_DENOMINATOR`] 以下の 2 のべき。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TimeSignature {
    numerator: u8,
    denominator: u8,
}

#[derive(Deserialize)]
struct RawTimeSignature {
    numerator: u8,
    denominator: u8,
}

impl<'de> Deserialize<'de> for TimeSignature {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawTimeSignature::deserialize(deserializer)?;
        Self::new(raw.numerator, raw.denominator).map_err(D::Error::custom)
    }
}

impl Default for TimeSignature {
    fn default() -> Self {
        Self::FOUR_FOUR
    }
}

impl TimeSignature {
    pub const FOUR_FOUR: Self = Self {
        numerator: 4,
        denominator: 4,
    };

    /// # Errors
    /// 範囲の外なら [`TimeError::InvalidTimeSignature`]。
    pub const fn new(numerator: u8, denominator: u8) -> Result<Self, TimeError> {
        if numerator == 0
            || numerator > MAX_TIME_SIGNATURE_NUMERATOR
            || !denominator.is_power_of_two()
            || denominator > MAX_TIME_SIGNATURE_DENOMINATOR
        {
            return Err(TimeError::InvalidTimeSignature);
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    #[must_use]
    pub const fn numerator(self) -> u8 {
        self.numerator
    }

    #[must_use]
    pub const fn denominator(self) -> u8 {
        self.denominator
    }

    /// 小節の中の 1 拍 (分母の音符) の長さ。6/8 なら 8 分音符。
    #[must_use]
    pub const fn beat_unit(self) -> Beats {
        // 分母は 64 以下の 2 のべきなので、全音符 (4 拍) の tick 数を割り切る。
        Beats(TICKS_PER_BEAT * 4 / self.denominator as u64)
    }

    /// 1 小節の長さ。
    #[must_use]
    pub const fn bar(self) -> Beats {
        // 分母は 64 以下の 2 のべきなので、全音符 (4 拍) の tick 数を割り切る。
        let unit = TICKS_PER_BEAT * 4 / self.denominator as u64;
        Beats(unit * self.numerator as u64)
    }
}

impl std::fmt::Display for TimeSignature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

/// 操作をそろえる格子。小節は拍 0 から数え、小節より細かい格子は小節の頭ごとに数え直す
/// (7/8 拍子の 1/4 なら、小節の頭、1 拍め、2 拍め、3 拍め、次の小節の頭)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Grid {
    /// そろえない。どの位置も境界。
    None,
    #[default]
    Bar,
    /// 指定した数の小節 (0 は 1 と同じ)。曲の頭から数える。
    Bars(u8),
    /// 2 分音符 (2 拍)。
    Half,
    /// 4 分音符 (1 拍)。
    Quarter,
    /// 8 分音符。
    Eighth,
    /// 16 分音符。
    Sixteenth,
}

impl Grid {
    /// 刻み。`None` は刻みなし (どこでも境界)。小節より長い刻みは、小節の長さの倍数。
    const fn step(self, signature: TimeSignature) -> Option<u64> {
        match self {
            Self::None => None,
            Self::Bar | Self::Bars(0) => Some(signature.bar().0),
            Self::Bars(count) => Some(signature.bar().0 * count as u64),
            Self::Half => Some(TICKS_PER_BEAT * 2),
            Self::Quarter => Some(TICKS_PER_BEAT),
            Self::Eighth => Some(TICKS_PER_BEAT / 2),
            Self::Sixteenth => Some(TICKS_PER_BEAT / 4),
        }
    }

    /// 刻みを数え直す周期。
    const fn cycle(self, step: u64, signature: TimeSignature) -> u64 {
        match self {
            Self::Bars(_) => step,
            Self::None
            | Self::Bar
            | Self::Half
            | Self::Quarter
            | Self::Eighth
            | Self::Sixteenth => signature.bar().0,
        }
    }

    /// `position` と同じか、その後で最初の境界。
    #[must_use]
    pub const fn at_or_after(self, position: Beats, signature: TimeSignature) -> Beats {
        let Some(step) = self.step(signature) else {
            return position;
        };
        // 小節の頭で数え直す。刻みが小節より長ければ、刻みごとに。
        let bar = self.cycle(step, signature);
        let within = position.0 % bar;
        let rounded = within.div_ceil(step).saturating_mul(step);
        let within_next = if rounded < bar { rounded } else { bar };
        Beats((position.0 - within).saturating_add(within_next))
    }

    /// `position` と同じか、その前で最後の境界。
    #[must_use]
    pub const fn at_or_before(self, position: Beats, signature: TimeSignature) -> Beats {
        let Some(step) = self.step(signature) else {
            return position;
        };
        let within = position.0 % self.cycle(step, signature);
        Beats(position.0 - within % step)
    }
}

/// フレームの半開区間 `[start, end)`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameRange {
    start: SampleFrame,
    end: SampleFrame,
}

impl FrameRange {
    /// # Errors
    /// `end` が `start` より前なら [`TimeError::ReversedRange`]。
    pub const fn new(start: SampleFrame, end: SampleFrame) -> Result<Self, TimeError> {
        if end.0 < start.0 {
            return Err(TimeError::ReversedRange);
        }
        Ok(Self { start, end })
    }

    /// `start` から `frames` フレームぶんのブロック。
    #[must_use]
    pub fn block(start: SampleFrame, frames: usize) -> Self {
        Self {
            start,
            end: start.saturating_add(widen(frames)),
        }
    }

    #[must_use]
    pub const fn start(self) -> SampleFrame {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> SampleFrame {
        self.end
    }

    #[must_use]
    pub const fn len(self) -> u64 {
        self.end.0 - self.start.0
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start.0 == self.end.0
    }

    #[must_use]
    pub const fn contains(self, frame: SampleFrame) -> bool {
        self.start.0 <= frame.0 && frame.0 < self.end.0
    }
}

/// 拍の半開区間 `[start, end)`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BeatRange {
    start: Beats,
    end: Beats,
}

impl BeatRange {
    /// # Errors
    /// `end` が `start` より前なら [`TimeError::ReversedRange`]。
    pub const fn new(start: Beats, end: Beats) -> Result<Self, TimeError> {
        if end.0 < start.0 {
            return Err(TimeError::ReversedRange);
        }
        Ok(Self { start, end })
    }

    #[must_use]
    pub const fn start(self) -> Beats {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> Beats {
        self.end
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start.0 == self.end.0
    }

    #[must_use]
    pub const fn contains(self, beats: Beats) -> bool {
        self.start.0 <= beats.0 && beats.0 < self.end.0
    }
}

/// テンポの変更 1 つ。`at` から先のテンポが `bpm` になる (段差)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TempoChange {
    pub at: Beats,
    pub bpm: Bpm,
}

/// 曲のテンポ。最初のテンポと、拍の位置で並んだ変更の列。サンプルレートには依らない。
///
/// いまの変更は段差だけ。線形ランプを足すときは [`TempoChange`] に曲線の種類を足し、
/// `Segment` の変換 (`ticks_at` / `frame_at` / `first_frame_reaching`) を曲線ごとに分ける。
/// 区間の頭をフレームにそろえる仕組みと [`TempoClock`] の探索は、そのまま使える。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TempoMap {
    initial: Bpm,
    changes: Vec<TempoChange>,
}

#[derive(Deserialize)]
struct RawTempoMap {
    initial: Bpm,
    #[serde(default)]
    changes: Vec<TempoChange>,
}

impl<'de> Deserialize<'de> for TempoMap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawTempoMap::deserialize(deserializer)?;
        Self::new(raw.initial, raw.changes).map_err(D::Error::custom)
    }
}

impl TempoMap {
    /// 変更のない、一定のテンポ。
    #[must_use]
    pub const fn constant(bpm: Bpm) -> Self {
        Self {
            initial: bpm,
            changes: Vec::new(),
        }
    }

    /// # Errors
    /// 変更が拍 0 にあるか、位置が昇順 (同じ位置は不可) でなければ
    /// [`TimeError::TempoChangesOutOfOrder`]。拍 0 のテンポは `initial` で指定する。
    pub fn new(initial: Bpm, changes: Vec<TempoChange>) -> Result<Self, TimeError> {
        let mut previous = Beats::ZERO;
        for change in &changes {
            if change.at <= previous {
                return Err(TimeError::TempoChangesOutOfOrder);
            }
            previous = change.at;
        }
        Ok(Self { initial, changes })
    }

    #[must_use]
    pub const fn initial(&self) -> Bpm {
        self.initial
    }

    #[must_use]
    pub fn changes(&self) -> &[TempoChange] {
        &self.changes
    }

    /// `position` でのテンポ。
    #[must_use]
    pub fn bpm_at(&self, position: Beats) -> Bpm {
        let count = self.changes.partition_point(|change| change.at <= position);
        count
            .checked_sub(1)
            .and_then(|last| self.changes.get(last))
            .map_or(self.initial, |change| change.bpm)
    }

    /// このサンプルレートでの変換表を作る (変更があればメモリを確保する。音声スレッドの外で呼ぶ)。
    #[must_use]
    pub fn clock(&self, sample_rate: SampleRate) -> TempoClock {
        let TempoClock {
            frames_per_span,
            head,
            ..
        } = TempoClock::constant(self.initial, sample_rate);
        let mut tail = Vec::with_capacity(self.changes.len());
        let mut previous = head;
        for change in &self.changes {
            let segment = Segment {
                tick: change.at.0,
                frame: previous.first_frame_reaching(change.at.0, frames_per_span),
                ticks_per_span: change.bpm.ticks_per_span(),
                remainder: 0,
                behind: 0,
            };
            tail.push(segment);
            previous = segment;
        }
        TempoClock {
            sample_rate,
            frames_per_span,
            head,
            tail,
        }
    }
}

/// テンポが一定の区間。`frame` の頭で拍が `tick + remainder / frames_per_span` になり、そこから
/// `frames_per_span` フレームごとに `ticks_per_span` tick 進む。
///
/// `behind` があれば、本当の位置は区間の頭より `behind / frames_per_span` tick だけ手前にいて、追いつくまでは
/// `tick` にとどまる (ループを折り返したフレーム: [`TempoClock::wrap`])。`remainder` と `behind` の、どちらかは 0。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Segment {
    tick: u64,
    frame: u64,
    ticks_per_span: u64,
    /// `frame` の頭での、tick に満たない端数 (`frames_per_span` 分のいくつか)。`frames_per_span` より小さい。
    /// [`TempoMap`] の区間は拍がフレームにそろうので 0。[`TempoClock::retempo`] は、ここに端数を持ち越す。
    remainder: u64,
    /// `frame` の頭で、`tick` に足りないぶん (`frames_per_span` 分のいくつか)。
    behind: u64,
}

impl Segment {
    /// 区間の頭から `frames` フレーム進んだところの、区間の頭の tick から数えた拍 (`frames_per_span` 分のいくつか)。
    fn progress(&self, frames: u64) -> u128 {
        self.unbounded(frames)
            .saturating_sub(u128::from(self.behind))
    }

    /// [`progress`](Self::progress) に、`behind` を足した値 (`behind` を引く前)。
    fn unbounded(&self, frames: u64) -> u128 {
        u128::from(frames) * u128::from(self.ticks_per_span) + u128::from(self.remainder)
    }

    /// 本当の位置が `tick` に追いつくまでの、区間の頭からのフレーム数 (`behind` がなければ 0)。
    fn frames_to_catch_up(&self) -> u64 {
        saturate(u128::from(self.behind).div_ceil(u128::from(self.ticks_per_span)))
    }

    /// `frame` (この区間の中) の拍。端数は切り捨てる。
    fn ticks_at(&self, frame: u64, frames_per_span: u64) -> u64 {
        let ticks = self.progress(frame.saturating_sub(self.frame)) / u128::from(frames_per_span);
        self.tick.saturating_add(saturate(ticks))
    }

    /// `ticks_at(f) <= tick` を満たす最後のフレーム `f`。
    fn frame_at(&self, tick: u64, frames_per_span: u64) -> u64 {
        let ticks = u128::from(tick.saturating_sub(self.tick));
        // remainder < frames_per_span なので、引いても 0 より大きい。
        let frames = ((ticks + 1) * u128::from(frames_per_span) + u128::from(self.behind)
            - u128::from(self.remainder))
        .div_ceil(u128::from(self.ticks_per_span))
        .saturating_sub(1);
        self.frame.saturating_add(saturate(frames))
    }

    /// `ticks_at(f) >= tick` を満たす最初のフレーム `f`。次の区間はここから始まる。
    fn first_frame_reaching(&self, tick: u64, frames_per_span: u64) -> u64 {
        let ticks = u128::from(tick.saturating_sub(self.tick));
        if ticks == 0 {
            return self.frame;
        }
        let frames = (ticks * u128::from(frames_per_span) + u128::from(self.behind))
            .saturating_sub(u128::from(self.remainder))
            .div_ceil(u128::from(self.ticks_per_span));
        self.frame.saturating_add(saturate(frames))
    }

    /// この区間の頭より `ticks` 前の拍を含むフレームが、区間の頭の何フレーム前か。
    /// この区間のテンポが、頭より前にも続いていたものとして数える。
    fn frames_before(&self, ticks: u64, frames_per_span: u64) -> u64 {
        let ticks = u128::from(ticks);
        let distance =
            ticks.saturating_sub(1) * u128::from(frames_per_span) + u128::from(self.remainder);
        // 本当の位置が頭より手前にいれば、そのぶん近い (同じフレームに来るなら 0)。
        distance
            .checked_sub(u128::from(self.behind))
            .map_or(0, |distance| {
                saturate(distance / u128::from(self.ticks_per_span)).saturating_add(1)
            })
    }
}

/// [`TempoMap`] を 1 つのサンプルレートに当てはめた変換表。
///
/// - [`beats_at`](Self::beats_at) はフレームについて狭義単調増加で、
///   `frame_at(beats_at(f)) == f` が正確に成り立つ。
/// - [`frame_at`](Self::frame_at) は拍について単調増加で、
///   `frame_at(b) >= f` と `b >= beats_at(f)` は同じ意味になる (互いに逆)。
///   拍 → フレーム → 拍は `beats_at(frame_at(b)) <= b < beats_at(frame_at(b) + 1)` で、
///   ずれは 1 フレームぶんの拍より小さい。
/// - テンポの変更は、その拍に届いた最初のフレームちょうどで起きる (拍がそのフレームにそろう)。
///   実時間とのずれは変更 1 つにつき 1 フレーム未満で、時間がたっても増えない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempoClock {
    sample_rate: SampleRate,
    frames_per_span: u64,
    head: Segment,
    tail: Vec<Segment>,
}

impl TempoClock {
    /// テンポが変わらない時計。メモリを確保しないので、音声スレッドでも作れる。
    #[must_use]
    pub fn constant(bpm: Bpm, sample_rate: SampleRate) -> Self {
        Self {
            sample_rate,
            frames_per_span: MICRO_SECONDS_PER_MINUTE * u64::from(sample_rate.hz()),
            head: Segment {
                tick: 0,
                frame: 0,
                ticks_per_span: bpm.ticks_per_span(),
                remainder: 0,
                behind: 0,
            },
            tail: Vec::new(),
        }
    }

    /// フレーム `at` の頭が `position` で、そこから先がテンポ `bpm` の時計。`at` より前のことは持たない
    /// (`at` より前のフレームは、`at` の拍になる。[`retempo`](Self::retempo) の直後と同じ形)。
    ///
    /// 別の時計 (サンプルレートが違ってもよい) の [`position_at`](Self::position_at) を渡せば、その位置から続く:
    /// `beats_at(at)` は `position.beats()` ちょうどで、端数は、この時計の細かさ (1 tick の
    /// `60,000,000 × サンプルレート` 分の 1) に切り捨てる。進むことはない。
    /// メモリを確保しないので、音声スレッドでも作れる。
    #[must_use]
    pub fn anchored(
        bpm: Bpm,
        sample_rate: SampleRate,
        at: SampleFrame,
        position: BeatPosition,
    ) -> Self {
        let mut clock = Self::constant(bpm, sample_rate);
        clock.head.tick = position.beats.0;
        clock.head.frame = at.0;
        // fraction < 2^64 なので、frames_per_span より小さい。
        clock.head.remainder =
            saturate((u128::from(position.fraction) * u128::from(clock.frames_per_span)) >> 64);
        clock
    }

    /// フレームの頭での位置を、tick に満たない端数まで。時計の頭より前のフレームは、頭の位置になる。
    /// メモリを確保しない。
    #[must_use]
    pub fn position_at(&self, frame: SampleFrame) -> BeatPosition {
        let count = self
            .tail
            .partition_point(|segment| segment.frame <= frame.0);
        let segment = self.segment(count);
        let progress = segment.progress(frame.0.saturating_sub(segment.frame));
        let span = u128::from(self.frames_per_span);
        BeatPosition {
            beats: Beats(segment.tick.saturating_add(saturate(progress / span))),
            // progress % span < span <= 2^64 なので、64 ビットずらしても u128 に収まり、商は 2^64 より小さい。
            fraction: saturate(((progress % span) << 64) / span),
        }
    }

    /// `at` から先のテンポを `bpm` にする。`at` より前のテンポは忘れる (`at` より前のフレームは、`at` の拍になる)。
    ///
    /// `at` での位置は、tick に満たない端数まで含めて変わらない。だから、何度変えても遅れはたまらず、
    /// いまと同じテンポへの変更は、`at` から先の変換を何も変えない。
    /// `at` が時計の頭より前なら、頭で変える。メモリを確保しないので、音声スレッドから呼べる。
    pub fn retempo(&mut self, at: SampleFrame, bpm: Bpm) {
        let count = self.tail.partition_point(|segment| segment.frame <= at.0);
        let current = *self.segment(count);
        let frame = at.0.max(current.frame);
        let progress = current.progress(frame - current.frame);
        let span = u128::from(self.frames_per_span);
        self.head = Segment {
            tick: current.tick.saturating_add(saturate(progress / span)),
            frame,
            ticks_per_span: bpm.ticks_per_span(),
            remainder: saturate(progress % span),
            behind: saturate(
                u128::from(current.behind).saturating_sub(current.unbounded(frame - current.frame)),
            ),
        };
        self.tail.clear();
    }

    /// 拍 `from` を含むフレーム `at` ([`frame_at`](Self::frame_at)`(from)`) で、拍 `to` へ折り返す。
    ///
    /// `at` の頭は `to` になり (`to` ちょうどのイベントは、このフレームで起きる)、次のフレームからは、折り返さずに進んだ
    /// 位置から `from - to` を引いた値ちょうど: `at` の頭が `from` に届いていなかったぶんを、次のフレームで差し引く。
    /// だから、何度折り返しても、1 周はちょうど `from - to` で、端数を捨てて早くなることがない。
    /// メモリを確保しないので、音声スレッドから呼べる。
    pub fn wrap(&mut self, at: SampleFrame, from: Beats, to: Beats) {
        let count = self.tail.partition_point(|segment| segment.frame <= at.0);
        let current = *self.segment(count);
        let span = u128::from(self.frames_per_span);
        let here =
            u128::from(current.tick) * span + current.unbounded(at.0.saturating_sub(current.frame));
        let edge = u128::from(from.0) * span + u128::from(current.behind);
        self.head = Segment {
            tick: to.0,
            frame: at.0,
            ticks_per_span: current.ticks_per_span,
            // at が from を含むので、過ぎているのは 1 tick 未満、足りないのは 1 フレームぶん以下。
            remainder: saturate(here.saturating_sub(edge)),
            behind: saturate(edge.saturating_sub(here)),
        };
        self.tail.clear();
    }

    /// 拍 `since` のイベントから `now` までに進んだフレーム数 (`now` のほうが前なら 0)。
    ///
    /// `since` が時計の頭より前 ([`retempo`](Self::retempo) の前に起きたイベント) なら、
    /// いまの最初のテンポが、頭より前にも続いていたものとして数える。
    /// 同じテンポへ `retempo` しても、答えは変わらない。
    #[must_use]
    pub fn frames_since(&self, since: Beats, now: SampleFrame) -> u64 {
        if since.0 >= self.head.tick {
            return now.0.saturating_sub(self.frame_at(since).0);
        }
        self.frames_since_before_head(self.head.tick - since.0, now)
    }

    /// [`frames_since`](Self::frames_since) と同じ。ただし `since` は、曲の頭より前 (負) でもよい tick
    /// (ループを折り返したあとの、前の周に起きたイベント)。
    #[must_use]
    pub fn frames_since_tick(&self, since: i64, now: SampleFrame) -> u64 {
        if let Ok(since) = u64::try_from(since) {
            self.frames_since(Beats(since), now)
        } else {
            let before = self.head.tick.saturating_add(since.unsigned_abs());
            self.frames_since_before_head(before, now)
        }
    }

    /// 時計の頭より `ticks` 前のイベントから `now` までのフレーム数。
    fn frames_since_before_head(&self, ticks: u64, now: SampleFrame) -> u64 {
        now.0
            .saturating_sub(self.head.frame)
            .saturating_add(self.head.frames_before(ticks, self.frames_per_span))
    }

    /// `frame`、`frame + 1`、… の頭での拍を順に返す ([`beats_at`](Self::beats_at) と同じ値。時計の頭より前から始めても)。
    ///
    /// 割り算をするのは最初と、テンポの区間が変わるところだけで、あとは足し算で進む。
    /// 続いたフレームの拍をまとめて求めるときに使う。メモリを確保しない。
    #[must_use]
    pub fn beats_from(&self, frame: SampleFrame) -> BeatsFrom<'_> {
        let mut beats = BeatsFrom {
            clock: self,
            frame: frame.0,
            tick: 0,
            remainder: 0,
            step_ticks: 0,
            step_remainder: 0,
            segment_end: 0,
        };
        beats.seek();
        beats
    }

    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    /// 時計の頭のフレーム: 最後の [`retempo`](Self::retempo) のフレーム (していなければ 0)。
    /// これより前のフレームは、どれも頭の拍になる (1 フレームも拍が進まない)。
    #[must_use]
    pub const fn origin(&self) -> SampleFrame {
        SampleFrame(self.head.frame)
    }

    /// `count` 個めまでの区間のうち最後のもの (`count` が 0 なら最初の区間)。
    fn segment(&self, count: usize) -> &Segment {
        count
            .checked_sub(1)
            .and_then(|last| self.tail.get(last))
            .unwrap_or(&self.head)
    }

    /// フレームの頭での拍 (tick 未満は切り捨て)。
    #[must_use]
    pub fn beats_at(&self, frame: SampleFrame) -> Beats {
        let count = self
            .tail
            .partition_point(|segment| segment.frame <= frame.0);
        Beats(self.segment(count).ticks_at(frame.0, self.frames_per_span))
    }

    /// その拍を含むフレーム。拍 `beats` のイベントはこのフレームで起きる。
    #[must_use]
    pub fn frame_at(&self, beats: Beats) -> SampleFrame {
        let count = self.tail.partition_point(|segment| segment.tick <= beats.0);
        SampleFrame(self.segment(count).frame_at(beats.0, self.frames_per_span))
    }

    /// ブロックが受け持つ拍の範囲。この範囲にあるイベントが、このブロックの中で起きる。
    #[must_use]
    pub fn beat_range(&self, block: FrameRange) -> BeatRange {
        BeatRange {
            start: self.beats_at(block.start),
            end: self.beats_at(block.end),
        }
    }

    /// ブロックの中で起きるイベントを、起きる順に返す。
    ///
    /// `events` は `at` が返す拍の昇順に並べておく (同じ拍のものは、並んでいる順に返る)。
    pub fn events_in<'a, E, F>(
        &'a self,
        block: FrameRange,
        events: &'a [E],
        at: F,
    ) -> BlockEvents<'a, E, F>
    where
        F: Fn(&E) -> Beats,
    {
        let beats = self.beat_range(block);
        let skipped = events.partition_point(|event| at(event) < beats.start);
        BlockEvents {
            clock: self,
            start: block.start,
            end: beats.end,
            events: events.get(skipped..).unwrap_or_default().iter(),
            at,
        }
    }

    /// `frame` と同じか、その後で最初の、格子の境界が起きるフレーム。
    #[must_use]
    pub fn next_grid_frame(
        &self,
        frame: SampleFrame,
        grid: Grid,
        signature: TimeSignature,
    ) -> SampleFrame {
        let beats = self.beats_at(frame);
        if self.frame_at(grid.at_or_before(beats, signature)) == frame {
            return frame;
        }
        self.frame_at(grid.at_or_after(beats, signature))
    }
}

/// [`TempoClock::beats_from`] が返す反復子。終わらない (値域の端では飽和する)。
#[derive(Debug, Clone)]
pub struct BeatsFrom<'a> {
    clock: &'a TempoClock,
    /// 次に返すフレーム。
    frame: u64,
    /// `frame` の頭の拍と、tick に満たない端数 (`frames_per_span` 分のいくつか)。
    tick: u64,
    remainder: u64,
    /// 1 フレームで進む拍。
    step_ticks: u64,
    step_remainder: u64,
    /// いまの区間が終わるフレーム (次の区間の頭)。
    segment_end: u64,
}

impl BeatsFrom<'_> {
    /// `frame` を含む区間に合わせて、拍と 1 フレームぶんの進みを求め直す。
    fn seek(&mut self) {
        let clock = self.clock;
        let count = clock
            .tail
            .partition_point(|segment| segment.frame <= self.frame);
        let segment = clock.segment(count);
        if self.frame < segment.frame {
            // 時計の頭より前 (最初の区間でだけ起きる): 頭に着くまで、頭の拍のまま進まない ([`TempoClock::beats_at`] と同じ)。
            self.tick = segment.tick;
            self.remainder = 0;
            self.step_ticks = 0;
            self.step_remainder = 0;
            self.segment_end = segment.frame;
            return;
        }
        let caught_up = segment.frame.saturating_add(segment.frames_to_catch_up());
        if self.frame < caught_up {
            // 折り返したフレーム ([`TempoClock::wrap`]): 本当の位置が追いつくまで、頭の拍にとどまる。
            self.tick = segment.tick;
            self.remainder = 0;
            self.step_ticks = 0;
            self.step_remainder = 0;
            self.segment_end = clock
                .tail
                .get(count)
                .map_or(caught_up, |next| next.frame.min(caught_up));
            return;
        }
        let span = u128::from(clock.frames_per_span);
        let progress = segment.progress(self.frame.saturating_sub(segment.frame));
        self.tick = segment.tick.saturating_add(saturate(progress / span));
        self.remainder = saturate(progress % span);
        self.step_ticks = segment.ticks_per_span / clock.frames_per_span;
        self.step_remainder = segment.ticks_per_span % clock.frames_per_span;
        self.segment_end = clock.tail.get(count).map_or(u64::MAX, |next| next.frame);
    }
}

impl Iterator for BeatsFrom<'_> {
    type Item = Beats;

    fn next(&mut self) -> Option<Beats> {
        if self.frame >= self.segment_end {
            self.seek();
        }
        let beats = Beats(self.tick);
        self.frame = self.frame.saturating_add(1);
        self.tick = self.tick.saturating_add(self.step_ticks);
        // どちらも frames_per_span より小さいので、和はあふれない。
        self.remainder += self.step_remainder;
        if self.remainder >= self.clock.frames_per_span {
            self.remainder -= self.clock.frames_per_span;
            self.tick = self.tick.saturating_add(1);
        }
        Some(beats)
    }
}

/// ブロックの中で起きるイベント 1 つ。
#[derive(Debug, PartialEq, Eq)]
pub struct BlockEvent<'a, E> {
    /// ブロックの先頭から何フレームめか。
    pub offset: usize,
    pub frame: SampleFrame,
    pub event: &'a E,
}

/// [`TempoClock::events_in`] が返す反復子。
#[derive(Debug)]
pub struct BlockEvents<'a, E, F> {
    clock: &'a TempoClock,
    start: SampleFrame,
    end: Beats,
    events: std::slice::Iter<'a, E>,
    at: F,
}

impl<'a, E, F> Iterator for BlockEvents<'a, E, F>
where
    F: Fn(&E) -> Beats,
{
    type Item = BlockEvent<'a, E>;

    fn next(&mut self) -> Option<Self::Item> {
        let event = self.events.next()?;
        let beats = (self.at)(event);
        if beats >= self.end {
            self.events = std::slice::Iter::default();
            return None;
        }
        let frame = self.clock.frame_at(beats);
        Some(BlockEvent {
            offset: to_usize(frame.0.saturating_sub(self.start.0)),
            frame,
            event,
        })
    }
}

/// ブロックを切った区間 1 つ。ブロックの `offset` フレームめから、タイムラインの `range` を再生する。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockSegment {
    pub offset: usize,
    pub range: FrameRange,
}

/// 再生位置が `from` に届いたら、続きを `to` から再生する。
#[derive(Debug, Clone, Copy)]
struct Jump {
    from: u64,
    to: u64,
}

/// [`LoopRegion::split`] と [`Seek::split`] が返す反復子。区間はブロックをすき間なく順に覆う。
#[derive(Debug, Clone)]
pub struct BlockSplit {
    position: u64,
    offset: usize,
    remaining: usize,
    jump: Option<Jump>,
    repeats: bool,
}

impl BlockSplit {
    /// ここまでに返した区間を再生し終えたときの再生位置。
    /// ループの終わりちょうどに届いていたら、ループの始まりを返す。
    #[must_use]
    pub fn position(&self) -> SampleFrame {
        match self.jump {
            Some(jump) if self.repeats && self.position == jump.from => SampleFrame(jump.to),
            _ => SampleFrame(self.position),
        }
    }
}

impl Iterator for BlockSplit {
    type Item = BlockSegment;

    fn next(&mut self) -> Option<BlockSegment> {
        if self.remaining == 0 {
            return None;
        }
        if let Some(jump) = self.jump {
            if self.position == jump.from {
                self.position = jump.to;
                if !self.repeats {
                    self.jump = None;
                }
            }
        }
        let frames = match self.jump {
            Some(jump) if self.position < jump.from => {
                self.remaining.min(to_usize(jump.from - self.position))
            }
            _ => self.remaining,
        };
        let segment = BlockSegment {
            offset: self.offset,
            range: FrameRange::block(SampleFrame(self.position), frames),
        };
        self.position = segment.range.end.0;
        self.offset = self.offset.saturating_add(frames);
        self.remaining -= frames;
        Some(segment)
    }
}

/// ループする範囲。1 フレーム以上ある。
///
/// 再生位置が範囲の終わりに届くと、始まりへ戻る。終わりより後ろから再生を始めたときは戻らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LoopRegion {
    range: FrameRange,
}

impl LoopRegion {
    /// # Errors
    /// 範囲が空なら [`TimeError::EmptyLoop`]。
    pub const fn new(range: FrameRange) -> Result<Self, TimeError> {
        if range.is_empty() {
            return Err(TimeError::EmptyLoop);
        }
        Ok(Self { range })
    }

    /// 拍で指定した範囲を、このテンポでのフレームにする。
    ///
    /// # Errors
    /// フレームにすると空になるなら [`TimeError::EmptyLoop`]。
    pub fn from_beats(clock: &TempoClock, beats: BeatRange) -> Result<Self, TimeError> {
        Self::new(FrameRange {
            start: clock.frame_at(beats.start),
            end: clock.frame_at(beats.end),
        })
    }

    #[must_use]
    pub const fn range(self) -> FrameRange {
        self.range
    }

    /// `position` から始まる `frames` フレームのブロックを、ループの終わりで切る。
    /// ループがブロックより短ければ、何度でも折り返す。
    #[must_use]
    pub const fn split(self, position: SampleFrame, frames: usize) -> BlockSplit {
        BlockSplit {
            position: position.0,
            offset: 0,
            remaining: frames,
            jump: Some(Jump {
                from: self.range.end.0,
                to: self.range.start.0,
            }),
            repeats: true,
        }
    }

    /// `frames` フレーム再生したあとの再生位置。
    #[must_use]
    pub fn advance(self, position: SampleFrame, frames: usize) -> SampleFrame {
        let mut split = self.split(position, frames);
        split.by_ref().for_each(drop);
        split.position()
    }
}

/// 予約した頭出し。再生位置が `at` に届いたら、続きを `to` から再生する (1 度だけ)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Seek {
    pub at: SampleFrame,
    pub to: SampleFrame,
}

impl Seek {
    /// `position` から始まる `frames` フレームのブロックを、頭出しの位置で切る。
    /// 頭出しが起きるのは、ブロック (`FrameRange::block(position, frames)`) が `at` を含むときだけ。
    #[must_use]
    pub const fn split(self, position: SampleFrame, frames: usize) -> BlockSplit {
        BlockSplit {
            position: position.0,
            offset: 0,
            remaining: frames,
            jump: Some(Jump {
                from: self.at.0,
                to: self.to.0,
            }),
            repeats: false,
        }
    }

    /// `frames` フレーム再生したあとの再生位置。
    #[must_use]
    pub fn advance(self, position: SampleFrame, frames: usize) -> SampleFrame {
        let mut split = self.split(position, frames);
        split.by_ref().for_each(drop);
        split.position()
    }
}
