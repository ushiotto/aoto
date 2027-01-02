//! ワープ ([`Warp`]): オーディオクリップの音を、曲のテンポに合わせて伸び縮みさせるときの、拍とファイルの対応。
//!
//! # 写しは、マーカーだけが決める
//!
//! マーカー ([`WarpMarker`]) は「ファイルのこのフレームは、この拍」という組で、フレームも拍も、並び順に必ず増える。2 つ以上ある。
//! 隣どうしのあいだはまっすぐで、最初より前と最後より後は、いちばん近い区間の傾きのまま続く。
//!
//! もとのテンポは、別の値としては持たない: 最初と最後のマーカーから求める ([`Warp::tempo`])。「マーカー 1 つとテンポ」という持ち方もあるが、
//! 2 つめを足したところで、テンポが、効かない値として残る (どちらが正しいかを、読む側が選ぶことになる)。テンポを決めるコマンドは、
//! マーカーの拍を、最初のマーカーを動かさずに、同じ割合で伸び縮みさせる。
//!
//! # 拍は、音の中の拍
//!
//! マーカーの拍は、クリップの頭ではなく、音の側の目盛り。クリップの頭で鳴るのは [`crate::AudioClip::start`] のフレームで、そこから
//! 目盛りを、曲と同じ速さで進む。だから、始まり・区間・ループを動かしても、マーカーは書き換わらない。始まりが最初のマーカー (拍 0) に
//! あれば、マーカーの拍は、そのままクリップの拍になる。

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::assets::AssetSource;
use crate::audio_clip::{FrameSpan, MAX_ASSET_FRAMES};
use crate::command::CommandError;
use crate::project::{SameBits, MAX_BPM, MIN_BPM};
use crate::time::{Bpm, TimeSignature, MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ};

/// マーカーの数の上限。1,024 拍までのクリップなら、1 拍に 1 つ。もっと長い音は、間をあけて置く。
pub const MAX_WARP_MARKERS: usize = 1_024;
/// マーカーの拍の、0 からの遠さの上限。
pub const MAX_WARP_BEATS: f64 = 1_048_576.0;
/// テンポの範囲を確かめるときに、計算の丸めとして許す割合。
const ROUNDING: f64 = 1e-9;

/// マーカー 1 つ: ファイルの `frame` フレームめは、音の中の `beat` 拍め。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct WarpMarker {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frame: u64,
    pub beat: f64,
}

impl PartialEq for WarpMarker {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        self.frame == other.frame && self.beat.same_bits(&other.beat)
    }
}

/// 伸び縮みのさせ方。いまは 1 つだけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum WarpMode {
    /// 打音の頭をそのまま残し、あいだを短い切れ端でつなぐ。ドラムとループに向く。長く伸びる和音には濁りがのる (低いほど、倍音が多いほど)。
    #[default]
    Beats,
}

/// ワープの設定。切っているあいだも、マーカーは残る。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Warp {
    pub enabled: bool,
    pub mode: WarpMode,
    #[cfg_attr(feature = "ts", ts(as = "Vec<WarpMarker>"))]
    pub markers: WarpMarkers,
}

/// 確かめたマーカーの並び: 2 つ以上あり、フレームも拍も並び順に増え、どの区間の傾きも [`SLOPES`] の中。だから、写しはどちら向きにも
/// 必ず求まり、数でない値にならない。作る道は [`Self::new`] だけ: コマンドも、ファイルの読み込みも、ここを通る。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<WarpMarker>")]
pub struct WarpMarkers(
    // `Arc` で持つ理由は、[`crate::ClipContent::Notes`] と同じ。
    Arc<Vec<WarpMarker>>,
);

/// 1 拍に進むフレーム数の範囲: 読めるいちばん低いレートのいちばん速いテンポから、いちばん高いレートのいちばん遅いテンポまで。
/// アセットを違うレートのものに差し替えても、並びは書き換わらないので、アセットのレートによらない範囲にする。
const SLOPES: (f64, f64) = (
    60.0 * MIN_SAMPLE_RATE_HZ as f64 / MAX_BPM * (1.0 - ROUNDING),
    60.0 * MAX_SAMPLE_RATE_HZ as f64 / MIN_BPM * (1.0 + ROUNDING),
);

/// どの区間のもとのテンポも、アセットのレートで数えて、この中 (コマンドが書くとき)。
pub const WARP_TEMPOS: (f64, f64) = (MIN_BPM * (1.0 - ROUNDING), MAX_BPM * (1.0 + ROUNDING));

impl WarpMarkers {
    /// 決まりに合っているか確かめて作る。アセットの長さとは比べない ([`crate::AudioClip`] の区間と同じ: 短いファイルに差し替えたあとは、
    /// はみ出していてよい)。
    ///
    /// # Errors
    ///
    /// 数・順・範囲・傾きのどれかが、決まりに合わない。
    pub fn new(markers: Vec<WarpMarker>) -> Result<Self, WarpError> {
        in_order(&markers)?;
        for (a, b) in markers.iter().zip(markers.iter().skip(1)) {
            let found = real(b.frame - a.frame) / (b.beat - a.beat);
            if !(SLOPES.0..=SLOPES.1).contains(&found) {
                let (from, to) = (a.frame, b.frame);
                return Err(WarpError::SlopeOutOfRange { from, to, found });
            }
        }
        Ok(Self(Arc::new(markers)))
    }

    /// コマンドが作れるもの: [`Self::new`] に加えて、どの区間も、`source` のレートで数えたテンポが範囲の中。
    fn for_source(markers: Vec<WarpMarker>, source: &AssetSource) -> Result<Self, WarpError> {
        in_order(&markers)?;
        for (a, b) in markers.iter().zip(markers.iter().skip(1)) {
            let frames = real(b.frame - a.frame);
            let found = tempo_of(b.beat - a.beat, frames, f64::from(source.sample_rate));
            if !(WARP_TEMPOS.0..=WARP_TEMPOS.1).contains(&found) {
                let (from, to) = (a.frame, b.frame);
                return Err(WarpError::TempoOutOfRange { from, to, found });
            }
        }
        Self::new(markers)
    }

    /// 同じ並びを、写さずに分け合っている数 (手放し忘れを確かめるため)。
    #[must_use]
    pub fn holders(&self) -> usize {
        Arc::strong_count(&self.0)
    }
}

impl TryFrom<Vec<WarpMarker>> for WarpMarkers {
    type Error = WarpError;

    fn try_from(markers: Vec<WarpMarker>) -> Result<Self, WarpError> {
        Self::new(markers)
    }
}

impl std::ops::Deref for WarpMarkers {
    type Target = [WarpMarker];

    fn deref(&self) -> &[WarpMarker] {
        &self.0
    }
}

/// もとのテンポの読み違いの直し方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum WarpScale {
    /// もとのテンポを 2 倍にする (拍の数も 2 倍)
    Double,
    /// もとのテンポを半分にする (拍の数も半分)
    Halve,
}

/// ワープが通らなかった理由。どれも、何も変えていない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum WarpError {
    #[error("the clip has no source tempo yet: say it first (clip-set-warp-tempo or clip-set-warp-bars)")]
    NoTempo,
    #[error("a warped clip needs at least two markers")]
    TooFewMarkers,
    #[error("a clip can have at most {MAX_WARP_MARKERS} warp markers, found {found}")]
    TooManyMarkers { found: usize },
    #[error("the clip has no warp marker {marker}: it has {count}")]
    NoSuchMarker { marker: usize, count: usize },
    #[error("a warp marker must be at frame {frames} or earlier, found {found}")]
    OutOfSound {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        found: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        frames: u64,
    },
    #[error(
        "a warp marker must be between beat -{MAX_WARP_BEATS} and {MAX_WARP_BEATS}, found {found}"
    )]
    OutOfTime {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f64,
    },
    #[error(
        "warp markers must go forward in the sound and in the beats: frame {frame} at beat {beat} \
         does not come after frame {after_frame} at beat {after_beat}"
    )]
    OutOfOrder {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        frame: u64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        beat: f64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        after_frame: u64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        after_beat: f64,
    },
    #[error("the source tempo must be between {MIN_BPM} and {MAX_BPM} BPM everywhere, but from frame {from} to {to} it would be {found:.3}")]
    TempoOutOfRange {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        from: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        to: u64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f64,
    },
    #[error(
        "warp markers must be {:.0} to {:.0} frames apart per beat, but from frame {from} to {to} it would be {found}",
        SLOPES.0,
        SLOPES.1
    )]
    SlopeOutOfRange {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        from: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        to: u64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f64,
    },
    #[error("the number of bars must be above 0, found {found}")]
    NoBars {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f64,
    },
}

#[expect(
    clippy::cast_precision_loss,
    reason = "アセットのフレーム数は 2^53 よりずっと小さい"
)]
const fn real(frames: u64) -> f64 {
    frames as f64
}

/// 音の `frames` フレームが、レート `rate` で `beats` 拍なら、何 BPM か。
fn tempo_of(beats: f64, frames: f64, rate: f64) -> f64 {
    beats * 60.0 * rate / frames
}

/// `frame` が、音 `source` の中か (終わりちょうどを含む)。見るのは、書くマーカーだけ: 短いファイルに差し替えて、はみ出したほかのマーカーは、
/// 直すじゃまをしない。
const fn within(frame: u64, source: &AssetSource) -> Result<(), WarpError> {
    let frames = source.frames;
    if frame > frames {
        return Err(WarpError::OutOfSound {
            found: frame,
            frames,
        });
    }
    Ok(())
}

/// 数・順・範囲の決まり。
fn in_order(markers: &[WarpMarker]) -> Result<(), WarpError> {
    let found = markers.len();
    if found < 2 {
        return Err(WarpError::TooFewMarkers);
    }
    if found > MAX_WARP_MARKERS {
        return Err(WarpError::TooManyMarkers { found });
    }
    let mut before: Option<&WarpMarker> = None;
    for marker in markers {
        let WarpMarker { frame, beat } = *marker;
        if frame > MAX_ASSET_FRAMES {
            let frames = MAX_ASSET_FRAMES;
            let found = frame;
            return Err(WarpError::OutOfSound { found, frames });
        }
        if !(-MAX_WARP_BEATS..=MAX_WARP_BEATS).contains(&beat) {
            return Err(WarpError::OutOfTime { found: beat });
        }
        if let Some(after) = before.filter(|it| frame <= it.frame || beat <= it.beat) {
            return Err(WarpError::OutOfOrder {
                frame,
                beat,
                after_frame: after.frame,
                after_beat: after.beat,
            });
        }
        before = Some(marker);
    }
    Ok(())
}

impl Warp {
    /// `span` の頭を拍 0 とする、テンポ `bpm` の音として、ワープを入れる。
    pub(crate) fn steady(
        span: FrameSpan,
        bpm: Bpm,
        source: &AssetSource,
    ) -> Result<Self, WarpError> {
        let last = real(span.end - span.start) * bpm.get() / 60.0 / f64::from(source.sample_rate);
        Self::spanning(span, last, source)
    }

    /// `span` の頭を拍 0、終わりを拍 `beats` として、ワープを入れる。
    fn spanning(span: FrameSpan, beats: f64, source: &AssetSource) -> Result<Self, WarpError> {
        let markers = [(span.start, 0.0), (span.end, beats)];
        let markers = markers.map(|(frame, beat)| WarpMarker { frame, beat });
        Ok(Self {
            enabled: true,
            mode: WarpMode::default(),
            markers: WarpMarkers::for_source(markers.to_vec(), source)?,
        })
    }

    /// 最初のマーカーから最後のマーカーまでの、フレーム数と拍数。
    fn whole(&self) -> (f64, f64) {
        let ends = self.markers.first().zip(self.markers.last());
        ends.map_or((0.0, 0.0), |(first, last)| {
            let frames = last.frame.saturating_sub(first.frame);
            (real(frames), last.beat - first.beat)
        })
    }

    /// もとのテンポ (最初のマーカーから最後のマーカーまでの平均)。
    #[must_use]
    pub fn tempo(&self, source: &AssetSource) -> f64 {
        let (frames, beats) = self.whole();
        tempo_of(beats, frames, f64::from(source.sample_rate))
    }

    /// `beat` に来る、ファイルの位置 (フレーム。ファイルの外にもなる)。
    #[must_use]
    pub fn frame_at(&self, beat: f64) -> f64 {
        let next = self.markers.partition_point(|marker| marker.beat <= beat);
        let Some((anchor, slope)) = self.line(next) else {
            return 0.0;
        };
        real(anchor.frame) + (beat - anchor.beat) * slope
    }

    /// ファイルの `frame` の拍 ([`Self::frame_at`] の逆)。
    #[must_use]
    pub fn beat_at(&self, frame: f64) -> f64 {
        let next = self
            .markers
            .partition_point(|marker| real(marker.frame) <= frame);
        let Some((anchor, slope)) = self.line(next) else {
            return 0.0;
        };
        anchor.beat + (frame - real(anchor.frame)) / slope
    }

    /// 番号 `next` (0 始まり) の手前のマーカーと、そこから先の傾き (1 拍に進むフレーム数)。
    fn line(&self, next: usize) -> Option<(WarpMarker, f64)> {
        let last = self.markers.len().checked_sub(2)?;
        let anchor = next.saturating_sub(1);
        let from = anchor.min(last);
        let (a, b) = (self.markers.get(from)?, self.markers.get(from + 1)?);
        let slope = real(b.frame.saturating_sub(a.frame)) / (b.beat - a.beat);
        Some((*self.markers.get(anchor)?, slope))
    }

    /// `edit` で並びを書き換えたもの。
    fn with(
        &self,
        source: &AssetSource,
        edit: impl FnOnce(&mut Vec<WarpMarker>) -> Result<(), WarpError>,
    ) -> Result<Self, WarpError> {
        let mut markers = self.markers.to_vec();
        edit(&mut markers)?;
        Ok(Self {
            markers: WarpMarkers::for_source(markers, source)?,
            ..*self
        })
    }

    /// 最初のマーカーを動かさずに、ほかのマーカーの、そこからの拍を `share` で書き換える。
    fn respaced(
        &self,
        source: &AssetSource,
        share: impl Fn(f64) -> f64,
    ) -> Result<Self, WarpError> {
        self.with(source, |markers| {
            let origin = markers.first().map_or(0.0, |first| first.beat);
            for marker in markers.iter_mut().skip(1) {
                marker.beat = origin + share(marker.beat - origin);
            }
            Ok(())
        })
    }

    /// 最初から最後までを `beats` 拍にする。最後のマーカーでは、割合がちょうど 1 になる。
    fn lasting(&self, beats: f64, source: &AssetSource) -> Result<Self, WarpError> {
        let (_, whole) = self.whole();
        self.respaced(source, |own| own / whole * beats)
    }

    pub(crate) fn at_tempo(&self, bpm: Bpm, source: &AssetSource) -> Result<Self, WarpError> {
        let (frames, _) = self.whole();
        let beats = frames * bpm.get() / 60.0 / f64::from(source.sample_rate);
        self.lasting(beats, source)
    }

    pub(crate) fn scaled(&self, by: WarpScale, source: &AssetSource) -> Result<Self, WarpError> {
        self.respaced(source, |own| match by {
            WarpScale::Double => own * 2.0,
            WarpScale::Halve => own / 2.0,
        })
    }

    /// `span` が、拍子 `signature` で `bars` 小節になるように、もとのテンポを決める。
    pub(crate) fn of_bars(
        before: Option<&Self>,
        span: FrameSpan,
        (bars, signature): (f64, TimeSignature),
        source: &AssetSource,
    ) -> Result<Self, WarpError> {
        let beats = bars * signature.bar().to_f64();
        if !(beats > 0.0 && beats.is_finite()) {
            return Err(WarpError::NoBars { found: bars });
        }
        let Some(before) = before else {
            return Self::spanning(span, beats, source);
        };
        let now = before.beat_at(real(span.end)) - before.beat_at(real(span.start));
        let (_, whole) = before.whole();
        before.lasting(whole / now * beats, source)
    }

    /// `frame` にマーカーを足す。拍を省くと、いまそこに来ている拍 (写しは変わらない)。
    pub(crate) fn adding(
        &self,
        frame: u64,
        beat: Option<f64>,
        source: &AssetSource,
    ) -> Result<Self, WarpError> {
        within(frame, source)?;
        let beat = beat.unwrap_or_else(|| self.beat_at(real(frame))) + 0.0;
        self.with(source, |markers| {
            let at = markers.partition_point(|marker| marker.frame < frame);
            markers.insert(at, WarpMarker { frame, beat });
            Ok(())
        })
    }

    /// 番号 `marker` (1 始まり) のマーカーを動かす。隣は越えられず、ほかのマーカーは動かない。
    pub(crate) fn moving(
        &self,
        marker: usize,
        to: WarpMarker,
        source: &AssetSource,
    ) -> Result<Self, WarpError> {
        within(to.frame, source)?;
        let count = self.markers.len();
        self.with(source, |markers| {
            let own = marker.checked_sub(1).and_then(|at| markers.get_mut(at));
            let own = own.ok_or(WarpError::NoSuchMarker { marker, count })?;
            *own = WarpMarker {
                beat: to.beat + 0.0,
                ..to
            };
            Ok(())
        })
    }

    /// 番号 `marker` (1 始まり) のマーカーを消す。
    pub(crate) fn removing(&self, marker: usize, source: &AssetSource) -> Result<Self, WarpError> {
        let count = self.markers.len();
        let at = marker.checked_sub(1).filter(|at| *at < count);
        let at = at.ok_or(WarpError::NoSuchMarker { marker, count })?;
        self.with(source, |markers| {
            markers.remove(at);
            Ok(())
        })
    }

    /// ヒープに持つ大きさ (バイト)。
    pub(crate) fn heap_bytes(&self) -> usize {
        size_of_val::<[WarpMarker]>(&self.markers)
    }
}

/// いまの設定。まだなければ断る。
pub(crate) fn existing(warp: Option<&Warp>) -> Result<&Warp, CommandError> {
    Ok(warp.ok_or(WarpError::NoTempo)?)
}
