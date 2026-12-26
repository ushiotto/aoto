//! トランスポート (曲の上の位置を進める・止める・移す) の語彙。
//!
//! 2 つに分かれる (`docs/architecture.md` の「トランスポート」):
//!
//! - **プロジェクトに入るもの** ([`TransportSettings`]): 拍子、ループの範囲、パンチの範囲、メトロノーム。
//!   編集のコマンドで変え、Undo でき、保存される。
//! - **再生の状態に入るもの** ([`TransportState`]): 再生しているか、命じた位置、開始・頭出しの世代。
//!   再生のコマンドで変え、Undo にも revision にもファイルにも入らない。
//!
//! 位置は、どちらも拍で持つ。小節:拍:tick の書き方 ([`SongPosition::Bar`]) は、コマンドを実行するときの拍子で拍に直す。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::launch::LaunchQuantize;
use crate::project::SameBits;
use crate::time::{BeatRange, Beats, SampleFrame, TempoClock, TimeSignature, TICKS_PER_BEAT};

/// 位置の書き方 (`3:2:0`) の tick。1 拍 (4 分音符) の 480 分の 1。
pub const POSITION_TICKS_PER_BEAT: u32 = 480;
/// 曲の上の位置の上限 (拍)。
pub const MAX_SONG_BEATS: f64 = 1_000_000.0;
/// ループとパンチの範囲の長さの下限 (拍)。16 分音符 1 つ。
///
/// どのテンポ・サンプルレートでも 120 フレーム以上 (999 BPM・8 kHz で 120.1 フレーム) なので、
/// 128 フレームのブロックに入る折り返しは 2 回まで。
pub const MIN_LOOP_BEATS: f64 = 0.25;
/// [`MIN_LOOP_BEATS`] を、時計の tick で。長さは、いつもこの整数で比べる。
const MIN_LOOP_TICKS: u64 = TICKS_PER_BEAT / 4;
const _: () = assert!(
    MIN_LOOP_TICKS as f64 == MIN_LOOP_BEATS * TICKS_PER_BEAT as f64,
    "MIN_LOOP_TICKS と MIN_LOOP_BEATS が、別の長さになっています"
);
/// カウントインの小節数の上限。
pub const MAX_COUNT_IN_BARS: u8 = 4;
/// メトロノームの音量の範囲 (dB)。
pub const MIN_METRONOME_DB: f64 = -60.0;
pub const MAX_METRONOME_DB: f64 = 6.0;
pub const DEFAULT_METRONOME_DB: f64 = -12.0;

/// 位置の書き方の 1 tick が、時計の何 tick か。
const TICK: u64 = TICKS_PER_BEAT / POSITION_TICKS_PER_BEAT as u64;

const _: () = assert!(
    TICKS_PER_BEAT.is_multiple_of(POSITION_TICKS_PER_BEAT as u64),
    "位置の書き方の tick が、時計の tick の整数倍になりません"
);

/// CLI に書かれた位置が読めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "expected a position as <bar>:<beat>[:<tick>] (bars and beats count from 1, {POSITION_TICKS_PER_BEAT} ticks per beat) \
     or as beats from the start (0 is the start), found \"{0}\""
)]
pub struct InvalidPosition(String);

/// 曲の上の位置の書き方。
///
/// - `Beats`: 曲の頭からの拍 (4 分音符)。0 が頭 (ノートの `start` と同じ)。JSON では数、CLI では `9.5`。
/// - `Bar`: 小節・拍・tick。小節と拍は 1 始まり、tick は 0 始まりで 1 拍 (4 分音符) の 480 分の 1。
///   ここでの「拍」は、拍子の分母の音符 (6/8 なら 8 分音符)。JSON では `{"bar":3,"beat":2,"tick":0}`、CLI では `3:2:0` (`3:2` でもよい)。
///
/// 小節:拍 は、コマンドを実行するときの拍子で拍に直す ([`SongPosition::resolve`])。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "beats from the start as a number, or {\"bar\": <n>, \"beat\": <n>, \"tick\": <n>}"
)]
pub enum SongPosition {
    Beats(f64),
    Bar { bar: u32, beat: u32, tick: u32 },
}

impl SongPosition {
    /// 曲の頭。
    pub const START: Self = Self::Beats(0.0);

    /// 拍子 `signature` での、曲の頭からの位置。
    ///
    /// # Errors
    ///
    /// 数でない・負・[`MAX_SONG_BEATS`] を超える位置、0 の小節や拍、小節に入らない拍、拍に入らない tick。
    pub fn resolve(self, signature: TimeSignature) -> Result<Beats, CommandError> {
        let invalid = |problem: String| CommandError::InvalidValue(problem);
        let ticks = match self {
            Self::Beats(beats) => {
                if !beats.is_finite() || !(0.0..=MAX_SONG_BEATS).contains(&beats) {
                    return Err(invalid(format!(
                        "a position must be between 0 and {MAX_SONG_BEATS} beats"
                    )));
                }
                Beats::from_f64(beats)
                    .map_err(|error| invalid(error.to_string()))?
                    .ticks()
            }
            Self::Bar { bar, beat, tick } => {
                let unit = signature.beat_unit().ticks();
                let numerator = u32::from(signature.numerator());
                if bar == 0 || beat == 0 {
                    return Err(invalid(
                        "bars and beats count from 1 (the start is 1:1:0)".to_owned(),
                    ));
                }
                if beat > numerator {
                    return Err(invalid(format!(
                        "a bar of {signature} has beats 1 to {numerator}, not {beat}"
                    )));
                }
                let offset = u64::from(tick) * TICK;
                if offset >= unit {
                    return Err(invalid(format!(
                        "a beat of {signature} has ticks 0 to {}, not {tick}",
                        unit / TICK - 1
                    )));
                }
                u64::from(bar - 1)
                    .saturating_mul(signature.bar().ticks())
                    .saturating_add(u64::from(beat - 1) * unit)
                    .saturating_add(offset)
            }
        };
        let position = Beats::from_ticks(ticks);
        if position.to_f64() > MAX_SONG_BEATS {
            return Err(invalid(format!(
                "a position must be between 0 and {MAX_SONG_BEATS} beats"
            )));
        }
        Ok(position)
    }
}

impl From<f64> for SongPosition {
    fn from(beats: f64) -> Self {
        Self::Beats(beats)
    }
}

impl fmt::Display for SongPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Beats(beats) => write!(f, "{beats}"),
            Self::Bar { bar, beat, tick } => write!(f, "{bar}:{beat}:{tick}"),
        }
    }
}

impl FromStr for SongPosition {
    type Err = InvalidPosition;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidPosition(text.to_owned());
        if !text.contains(':') {
            // 数でないもの (`nan`、`inf`) は、位置ではない (JSON にも書けない)。
            return match text.parse::<f64>() {
                Ok(beats) if beats.is_finite() => Ok(Self::Beats(beats)),
                _ => Err(invalid()),
            };
        }
        let mut parts = text.split(':').map(|part| part.parse::<u32>().ok());
        let (Some(Some(bar)), Some(Some(beat))) = (parts.next(), parts.next()) else {
            return Err(invalid());
        };
        let tick = match parts.next() {
            None => 0,
            Some(Some(tick)) => tick,
            Some(None) => return Err(invalid()),
        };
        if parts.next().is_some() {
            return Err(invalid());
        }
        Ok(Self::Bar { bar, beat, tick })
    }
}

/// 位置を、小節・拍・tick で書いたもの (表示用)。小節と拍は 1 始まり、tick は 0 始まり ([`SongPosition::Bar`] と同じ読み方)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BarBeatTick {
    pub bar: u32,
    pub beat: u32,
    pub tick: u32,
}

impl BarBeatTick {
    /// 拍子 `signature` での `position` (tick 未満は切り捨て)。
    #[must_use]
    pub fn of(position: Beats, signature: TimeSignature) -> Self {
        let bar = signature.bar().ticks();
        let unit = signature.beat_unit().ticks();
        let within = position.ticks() % bar;
        Self {
            bar: u32::try_from(position.ticks() / bar)
                .map_or(u32::MAX, |bar| bar.saturating_add(1)),
            beat: u32::try_from(within / unit).map_or(u32::MAX, |beat| beat.saturating_add(1)),
            tick: u32::try_from(within % unit / TICK).unwrap_or(u32::MAX),
        }
    }
}

impl fmt::Display for BarBeatTick {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { bar, beat, tick } = self;
        write!(f, "{bar}:{beat}:{tick}")
    }
}

/// 曲の上の範囲 `[start, end)` (拍) と、それを使うかどうか。ループとパンチの両方が、この形。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub enabled: bool,
    /// 始まり (曲の頭からの拍)。この拍は範囲の中。
    pub start: f64,
    /// 終わり (曲の頭からの拍)。この拍は範囲の外。
    pub end: f64,
}

impl PartialEq for Span {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            enabled,
            start,
            end,
        } = self;
        *enabled == other.enabled && start.same_bits(&other.start) && end.same_bits(&other.end)
    }
}

impl Span {
    /// 最初の 1 小節 (4/4)。使わない。
    pub const FIRST_BAR: Self = Self {
        enabled: false,
        start: 0.0,
        end: 4.0,
    };

    /// 範囲を tick で。値が範囲の決まり ([`check_span`]) を満たしていなければ `None`。
    #[must_use]
    pub fn beats(&self) -> Option<BeatRange> {
        check_span(self.start, self.end).ok()
    }

    /// 使うことになっていれば、範囲を tick で。
    #[must_use]
    pub fn active(&self) -> Option<BeatRange> {
        self.beats().filter(|_| self.enabled)
    }
}

/// 範囲 `[start, end)` (拍) が、ループ・パンチの範囲として通るなら、それを tick で。
///
/// 前後と長さは、時計の tick (整数) で比べる。小数の拍で引き算すると、ちょうど下限の長さの範囲が、誤差で断られる。
///
/// # Errors
///
/// 数でない・負・[`MAX_SONG_BEATS`] を超える位置、終わりが始まり以下の範囲、[`MIN_LOOP_BEATS`] より短い範囲。
pub(crate) fn check_span(start: f64, end: f64) -> Result<BeatRange, CommandError> {
    let invalid = |problem: String| Err(CommandError::InvalidValue(problem));
    let on_the_song = |beats: f64| {
        beats.is_finite() && beats.is_sign_positive() && (0.0..=MAX_SONG_BEATS).contains(&beats)
    };
    if !on_the_song(start) || !on_the_song(end) {
        return invalid(format!(
            "a range must lie between 0 and {MAX_SONG_BEATS} beats"
        ));
    }
    let ticks =
        |beats: f64| Beats::from_f64(beats).map_err(|e| CommandError::InvalidValue(e.to_string()));
    let (start, end) = (ticks(start)?, ticks(end)?);
    let range = match BeatRange::new(start, end) {
        Ok(range) if !range.is_empty() => range,
        _ => return invalid("a range must end after it starts".to_owned()),
    };
    if end.ticks() - start.ticks() < MIN_LOOP_TICKS {
        return invalid(format!(
            "a range must be at least {MIN_LOOP_BEATS} beats long"
        ));
    }
    Ok(range)
}

/// メトロノームの設定。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Metronome {
    /// 再生中に鳴らすか。
    pub enabled: bool,
    /// 音量 (dB。[`MIN_METRONOME_DB`] 以上 [`MAX_METRONOME_DB`] 以下)。
    pub level_db: f64,
    /// カウントインの小節数 (0 で切。[`MAX_COUNT_IN_BARS`] まで)。
    pub count_in_bars: u8,
}

impl PartialEq for Metronome {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            enabled,
            level_db,
            count_in_bars,
        } = self;
        *enabled == other.enabled
            && level_db.same_bits(&other.level_db)
            && *count_in_bars == other.count_in_bars
    }
}

impl Default for Metronome {
    fn default() -> Self {
        Self {
            enabled: false,
            level_db: DEFAULT_METRONOME_DB,
            count_in_bars: 0,
        }
    }
}

pub(crate) fn check_metronome_level(db: f64) -> Result<(), CommandError> {
    if !db.is_finite() || !(MIN_METRONOME_DB..=MAX_METRONOME_DB).contains(&db) {
        return Err(CommandError::InvalidValue(format!(
            "the metronome level must be between {MIN_METRONOME_DB} and {MAX_METRONOME_DB} dB"
        )));
    }
    Ok(())
}

pub(crate) fn check_count_in(bars: u8) -> Result<(), CommandError> {
    if bars > MAX_COUNT_IN_BARS {
        return Err(CommandError::InvalidValue(format!(
            "the count-in is at most {MAX_COUNT_IN_BARS} bars (0 turns it off)"
        )));
    }
    Ok(())
}

/// プロジェクトに入る、トランスポートの設定。編集のコマンドで変える (Undo でき、保存される)。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct TransportSettings {
    /// 拍子 (曲に 1 つ)。小節は、曲の頭から数える。
    pub time_signature: TimeSignature,
    /// ループの範囲。
    #[serde(rename = "loop")]
    pub loop_range: Span,
    /// パンチの範囲 (録音が使う)。
    pub punch: Span,
    pub metronome: Metronome,
}

impl Default for TransportSettings {
    fn default() -> Self {
        Self {
            time_signature: TimeSignature::FOUR_FOUR,
            loop_range: Span::FIRST_BAR,
            punch: Span::FIRST_BAR,
            metronome: Metronome::default(),
        }
    }
}

impl TransportSettings {
    /// コマンドだけで作れる値かどうか。
    ///
    /// # Errors
    ///
    /// コマンドが断る値があるとき。
    pub(crate) fn check(&self) -> Result<(), CommandError> {
        check_span(self.loop_range.start, self.loop_range.end)?;
        check_span(self.punch.start, self.punch.end)?;
        check_metronome_level(self.metronome.level_db)?;
        check_count_in(self.metronome.count_in_bars)
    }

    /// 書き換えられた項目の集まり (1 ビットが 1 つの項目)。ジェスチャーが「同じ項目の書き換え」を見分けるのに使う。
    pub(crate) fn differing(&self, other: &Self) -> u16 {
        let Self {
            time_signature,
            loop_range,
            punch,
            metronome,
        } = self;
        let bit = |differs: bool, bit: u16| if differs { 1 << bit } else { 0 };
        let range = |a: &Span, b: &Span| !a.start.same_bits(&b.start) || !a.end.same_bits(&b.end);
        bit(*time_signature != other.time_signature, 0)
            | bit(loop_range.enabled != other.loop_range.enabled, 1)
            | bit(range(loop_range, &other.loop_range), 2)
            | bit(punch.enabled != other.punch.enabled, 3)
            | bit(range(punch, &other.punch), 4)
            | bit(metronome.enabled != other.metronome.enabled, 5)
            | bit(!metronome.level_db.same_bits(&other.metronome.level_db), 6)
            | bit(metronome.count_in_bars != other.metronome.count_in_bars, 7)
    }
}

/// パンチの窓: 録音が、どこからどこまでを録るか。`[start, end)`: 入りの拍は中、出の拍は外。
///
/// 窓の境をどのフレームで越えるかは、エンジンが決める (`aoto_engine::record`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PunchWindow(BeatRange);

impl PunchWindow {
    /// パンチが入っていれば、その窓。切ってあれば `None` (どこも窓の外)。
    #[must_use]
    pub fn of(settings: &TransportSettings) -> Option<Self> {
        settings.punch.active().map(Self)
    }

    #[must_use]
    pub const fn range(self) -> BeatRange {
        self.0
    }

    /// 拍 `position` が窓の中か。入りの拍ちょうどは中、出の拍ちょうどは外。
    #[must_use]
    pub const fn contains(self, position: Beats) -> bool {
        self.0.contains(position)
    }

    /// フレーム `frame` が窓の中か: 入りの拍を含むフレームから、出の拍を含むフレームの手前まで。
    /// イベントが「その拍を含むフレームで起きる」のと同じ丸め ([`TempoClock::frame_at`])。
    #[must_use]
    pub fn contains_frame(self, clock: &TempoClock, frame: SampleFrame) -> bool {
        clock.frame_at(self.0.start()) <= frame && frame < clock.frame_at(self.0.end())
    }
}

/// 再生の状態に入る、トランスポートの状態。再生のコマンドで変える (Undo・revision・保存の対象外)。
///
/// 音声エンジンに届くのは、2 回のコールバックのあいだに通った状態のうち、**最後の 1 つだけ**。だから、起きたことは
/// 「前の状態との差」ではなく、この 1 つと、エンジンが最後に当てたものから分かる形で持つ:
/// 世代 (起きるたびに 1 増える数) と、いまの再生がどう始まったか。
/// 停止の世代が同じで、どちらも再生中なら、同じ再生が続いている。違えば、あいだに止まっている。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TransportState {
    /// 再生しているか。
    pub(crate) playing: bool,
    /// 命じた位置: 最後の頭出しの行き先 (していなければ、曲の頭)。実際の再生位置は、音声エンジンが持つ。
    pub(crate) position: Beats,
    /// 開始の世代 (`transport-start` と、止まっているときのクリップの起動で 1 増える)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub(crate) starts: u64,
    /// 頭出しの世代。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub(crate) seeks: u64,
    /// 停止の世代 (再生中の停止で 1 増える)。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub(crate) stops: u64,
    /// いまの再生が、カウントインつきで始まったか (止まっているときの `transport-start` で、カウントインが 1 小節以上)。
    /// 止まっているあいだは偽。
    pub(crate) counted_in: bool,
    /// いまの再生が、止まっているときの起動で始まったなら、その起動の境界。曲は、止まっていた位置と同じか前の、最後の境界へ
    /// 戻って動き出す。`none` なら、止まっていた位置から。停止と頭出しで `none` に戻る。
    pub(crate) align: LaunchQuantize,
}

/// 止まっていて、曲の頭にいる。1 度も動いていない。
impl Default for TransportState {
    fn default() -> Self {
        Self {
            playing: false,
            position: Beats::ZERO,
            starts: 0,
            seeks: 0,
            stops: 0,
            counted_in: false,
            // 起動の境界の既定 (1 小節) ではない: まだ何も起動していない。
            align: LaunchQuantize::None,
        }
    }
}

impl TransportState {
    #[must_use]
    pub const fn playing(&self) -> bool {
        self.playing
    }

    #[must_use]
    pub const fn position(&self) -> Beats {
        self.position
    }

    #[must_use]
    pub const fn starts(&self) -> u64 {
        self.starts
    }

    #[must_use]
    pub const fn seeks(&self) -> u64 {
        self.seeks
    }

    #[must_use]
    pub const fn stops(&self) -> u64 {
        self.stops
    }

    #[must_use]
    pub const fn counted_in(&self) -> bool {
        self.counted_in
    }

    /// 動き出す前に戻る境界 (`none` なら、戻らない)。
    #[must_use]
    pub const fn align(&self) -> LaunchQuantize {
        self.align
    }

    /// 再生を始める。`count_in` なら、カウントインつき。
    pub(crate) const fn start(&mut self, count_in: bool) {
        if !self.playing {
            self.counted_in = count_in;
        }
        self.playing = true;
        self.starts = self.starts.saturating_add(1);
    }

    /// 止まっていたら、直前の境界 `align` へ戻って始める (クリップやシーンの起動。カウントインなし)。
    /// 再生中なら、何もしない (鳴らし直さない)。
    pub(crate) const fn roll(&mut self, align: LaunchQuantize) {
        if !self.playing {
            self.start(false);
            self.align = align;
        }
    }

    /// 止める。止まっていたら、頭に戻す。
    pub(crate) const fn stop(&mut self) {
        if self.playing {
            self.playing = false;
            self.counted_in = false;
            self.align = LaunchQuantize::None;
            self.stops = self.stops.saturating_add(1);
        } else {
            self.seek(Beats::ZERO);
        }
    }

    pub(crate) const fn seek(&mut self, position: Beats) {
        self.position = position;
        self.align = LaunchQuantize::None;
        self.seeks = self.seeks.saturating_add(1);
    }
}
