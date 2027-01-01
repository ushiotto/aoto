//! クリップの中のオートメーション (エンベロープ): クリップが鳴っているあいだ、トラックの値 1 つを、クリップの時間で動かす。
//!
//! # 置き場所と先
//!
//! エンベロープは **クリップの一部** ([`crate::Clip::envelopes`]) か、**曲の時間のもの** ([`crate::Track::lines`]。拍は、曲の頭から。
//! 配置を動かしても動かない)。どちらも、形も決まりも同じで、違うのは、点を置ける拍の終わりだけ ([`LineHome::last_beat`])。
//!
//! 1 つの先 ([`EnvelopeTarget`]) に 1 つで、先は、クリップのある
//! トラックのものだけ: デバイスのパラメータ、ストリップの音量とパン、もうあるセンドの量。だから、先はトラックを言わない。
//! デバイスは ID で指すので、並べ替えても同じものを動かす。先が消えるときは、エンベロープも同じ編集の中で消え、Undo で一緒に戻る。
//!
//! # 値
//!
//! 点 ([`EnvelopePoint`]) の値は、つまみと同じ単位の、そのままの値 (割合ではない)。通るかどうかは、`device-set-param` と
//! `track-set-mix` と同じ表 ([`crate::ParamId::descriptor`]、[`crate::MixParam::descriptor`]) が決める。
//! 線 ([`PointShape::Line`]) は、つまみの目盛りの上で、まっすぐか、決まった式で曲がる ([`crate::Bend`]。周波数は対数)。どの値が動かせて、線が引けるかも、同じ表
//! ([`crate::Automation`]) にある。
//!
//! 最初の点より前は最初の点の値、最後の点より後は最後の点の値。クリップの終わりより後ろの点は、消えずに残り、鳴らない:
//! ノートと違って、終わりをまたぐ線の傾きを決めているので、消すと、残ったところの音まで変わる。

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::curve::Bend;
use crate::ids::{
    ClipId, DeviceRef, Host, HostRef, InvalidSelector, LineHome, Raw, TrackId, TrackRef,
};
use crate::mixer::{Master, MixParam};
use crate::opened::{aims, mover};
use crate::overrides::Override;
use crate::parameters::{Automation, ParamError, ParamId, ParamValue};
use crate::project::{Clip, Project, SameBits, Spot, Track, MAX_CLIP_BEATS};
use crate::racks::Rack;
use crate::stroke;
use crate::target::{Automated, EnvelopeTarget, EnvelopeTargetRef, LineTarget, LineTargetRef};
use crate::time::Beats;
use crate::transport::MAX_SONG_BEATS;
use crate::value_error::ValueError;

/// エンベロープ 1 つの点の数の上限。
pub const MAX_ENVELOPE_POINTS: usize = 4_096;
/// クリップ 1 つの、また、トラック 1 本かマスターの曲の、エンベロープの数の上限。
pub const MAX_ENVELOPES_PER_CLIP: usize = 32;

/// 点から、次の点までの動き方。
///
/// `==` はない: 線かどうかは `matches!` で、曲がりのある線も含めて見る。まっすぐな線とだけ比べると、曲がった線を段のように扱ってしまう。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(from = "WrittenShape", into = "WrittenShape")]
pub enum PointShape {
    /// 次の点まで、この点の値のまま。
    Hold,
    /// 次の点まで、線で動く。曲がりがなければ、つまみの目盛りの上でまっすぐ。
    Line(Bend),
}

/// [`PointShape`] の、ファイルと通信での書き方。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "PointShape"))]
#[serde(rename_all = "snake_case")]
enum WrittenShape {
    /// 次の点まで、この点の値のまま。
    Hold,
    /// 次の点まで、つまみの目盛りの上でまっすぐ。
    Linear,
    /// 次の点まで、曲がった線で。曲がりは -1 から 1 で、正は上へ ([`crate::Bend`])。
    Curve(f64),
}

impl PointShape {
    /// まっすぐな線。
    pub const LINEAR: Self = Self::Line(Bend::NONE);

    /// 次の点までの `share` (0 から 1) のところで切ったときの、前と後ろの動き方。
    #[must_use]
    pub fn split(self, share: f64) -> (Self, Self) {
        match self {
            Self::Hold => (Self::Hold, Self::Hold),
            Self::Line(bend) => {
                let (head, tail) = bend.split(share);
                (Self::Line(head), Self::Line(tail))
            }
        }
    }
}

impl Default for PointShape {
    fn default() -> Self {
        Self::LINEAR
    }
}

impl SameBits for PointShape {
    fn same_bits(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Hold, Self::Hold) => true,
            (Self::Line(own), Self::Line(other)) => own.get().same_bits(&other.get()),
            (Self::Hold | Self::Line(_), _) => false,
        }
    }
}

impl From<PointShape> for WrittenShape {
    fn from(shape: PointShape) -> Self {
        match shape {
            PointShape::Hold => Self::Hold,
            PointShape::Line(bend) if bend.is_none() => Self::Linear,
            PointShape::Line(bend) => Self::Curve(bend.get()),
        }
    }
}

impl From<WrittenShape> for PointShape {
    fn from(shape: WrittenShape) -> Self {
        match shape {
            WrittenShape::Hold => Self::Hold,
            WrittenShape::Linear => Self::LINEAR,
            WrittenShape::Curve(bend) => Self::Line(Bend::written(bend)),
        }
    }
}

/// エンベロープの点 1 つ。
///
/// CLI では `<拍>:<値>` か `<拍>:<値>:hold` (`0:200`、`2.5:8000:hold`、`0:lowpass:hold`) か、曲がりを書いた `<拍>:<値>:<曲がり>` (`0:200:0.5`)。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct EnvelopePoint {
    /// クリップの頭からの拍。曲の線では、曲の頭からの拍。
    pub beat: f64,
    pub value: ParamValue,
    #[cfg_attr(feature = "ts", ts(as = "WrittenShape"))]
    pub shape: PointShape,
}

impl PartialEq for EnvelopePoint {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self { beat, value, shape } = self;
        beat.same_bits(&other.beat)
            && value.same_bits(&other.value)
            && shape.same_bits(&other.shape)
    }
}

/// エンベロープ 1 つ。点は、拍の小さい順で、同じ拍に 2 つはない。空にはならない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub target: LineTarget,
    /// `Arc` で持つ理由は、[`crate::ClipContent::Notes`] と同じ。
    pub points: Arc<Vec<EnvelopePoint>>,
}

/// エンベロープが通らなかった理由。どれも、何も変えていない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum EnvelopeError {
    /// 時間で動かせない値。
    #[error("{param} cannot be automated: it only takes effect on the next note")]
    NotAutomatable { param: ParamId },
    /// 線を引けない値に、線を引こうとした。
    #[error(
        "{param} moves in steps: every point of its envelope must hold (write <beat>:<value>:hold)"
    )]
    OnlyHolds { param: ParamId },
    /// 「オフ」の値 (範囲の外にある) を、線の端にした。
    #[error("{param} cannot move in a line from or to off: make the point before it hold (write <beat>:<value>:hold)")]
    LineToOff { param: ParamId },
    #[error("an envelope needs at least one point: use envelope-clear to remove it")]
    NoPoints,
    #[error("an envelope can have at most {MAX_ENVELOPE_POINTS} points, found {found}")]
    TooManyPoints { found: usize },
    #[error("a clip, or the song of a track or of the master, can have at most {MAX_ENVELOPES_PER_CLIP} envelopes, found {found}")]
    TooManyEnvelopes { found: usize },
    #[error("a point must be between beat 0 and {last}, found {found}")]
    OutOfTime {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        last: f64,
    },
    #[error("the points of an envelope must be in order, one per beat: found beat {found} after beat {after}")]
    OutOfOrder {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        after: f64,
    },
    /// 曲がりが、範囲の外。
    #[error("the bend of a line must be between -1 and 1, found {found}")]
    BendOutOfRange {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f64,
    },
    #[error("there is no envelope for {target}")]
    NoEnvelope { target: LineTarget },
    /// マスターに、クリップはない。
    #[error(
        "the master has no clips: its values move only along the song (write `song` for the scene)"
    )]
    OnMaster,
    /// マスターに、パンとセンドはない。
    #[error("the master has no {target}: a line moves its volume (track_mix/volume_db) or a parameter of its devices")]
    NotOnMaster { target: LineTarget },
    #[error("the envelope has no point {point}: it has {count}")]
    NoSuchPoint { point: usize, count: usize },
    #[error("the envelope for {target} has nothing to move there")]
    NoSuchTarget { target: LineTarget },
    #[error("there are two envelopes for {target}")]
    Twice { target: LineTarget },
    /// 並び順が違う (コマンドでは作れない)。
    #[error("the envelopes are not in their order: {target} comes too late")]
    Unsorted { target: LineTarget },
}

/// 別のトラックへ移した・写したクリップが、置いてきたエンベロープ 1 つ。先が、そのトラックにはない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DroppedEnvelope {
    /// もとのクリップ。
    pub clip: ClipId,
    /// もとのトラック。
    pub track: TrackId,
    pub target: LineTarget,
}

/// いま、エンベロープが動かしている値 1 つ。つまみの値 (`stored`) は、そのあいだ聞こえない。手で動かすと、つまみの値が鳴り、
/// ここから外れて、上書き ([`crate::Override`]) になる。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct DrivenValue {
    pub track: Host<TrackId>,
    /// 動かしているクリップ。曲の線 ([`Track::lines`]) なら、項目ごと出ない。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<ClipId>,
    /// マクロなら、値は、その位置。マクロの線が動かす先も、それぞれ並ぶ。
    pub target: LineTarget,
    pub stored: ParamValue,
}

/// 鳴っているクリップ `playing` (トラックとクリップ) のエンベロープと、曲を鳴らしているトラック (`on_the_song`) の曲の線が、いま
/// 動かしている値。マスターは、いつも曲を鳴らしている。どちらにもある先は、クリップのもの。手で上書きしたもの (`overrides`) は、入らない:
/// マクロは、先のすべてを手が持っているとき。
pub fn driven_values(
    project: &Project,
    playing: impl IntoIterator<Item = (TrackId, ClipId)>,
    on_the_song: impl Fn(TrackId) -> bool,
    overrides: &[Override],
) -> Vec<DrivenValue> {
    let mut driven = Vec::new();
    for (track_id, clip_id) in playing {
        let track = project.tracks.iter().find(|track| track.id == track_id);
        let Some(track) = track else { continue };
        let clip = track.every_clip().find(|clip| clip.id == clip_id);
        let Some(clip) = clip else { continue };
        for target in reached(&clip.envelopes, &track.racks) {
            let line = match target.straight() {
                Ok(own) => mover(&clip.envelopes, &track.racks, own),
                Err(_) => line_to(&clip.envelopes, target),
            };
            if !line.is_some_and(|own| own.sounds_in(clip.length_beats)) {
                continue;
            }
            if let Some(stored) = track.line_value(target) {
                driven.push(DrivenValue {
                    track: Host::Track(track_id),
                    clip: Some(clip_id),
                    target,
                    stored,
                });
            }
        }
    }
    let by_clips: HashSet<_> = driven.iter().map(|own| (own.track, own.target)).collect();
    let tracks = project.tracks.iter().map(|own| Host::Track(own.id));
    for track in tracks.chain([Host::Master]) {
        if track.track().is_some_and(|track| !on_the_song(track)) {
            continue;
        }
        let lines = project.lines_of(track).unwrap_or_default();
        for target in reached(lines, project.racks_of(track)) {
            if by_clips.contains(&(track, target)) {
                continue;
            }
            if let Some(stored) = project.line_value(track, target) {
                driven.push(DrivenValue {
                    track,
                    clip: None,
                    target,
                    stored,
                });
            }
        }
    }
    let held: HashSet<_> = overrides
        .iter()
        .map(|own| (own.track, own.target))
        .collect();
    driven.retain(|own| {
        let is_held = |target| held.contains(&(own.track, target));
        !held_by(project.racks_of(own.track), own.target, is_held)
    });
    driven
}

/// `lines` が動かす先と、線のあるマクロ。先の順。
fn reached(lines: &[Envelope], racks: &[Rack]) -> Vec<LineTarget> {
    let macros = lines.iter().map(|own| own.target);
    let macros = macros.filter(|own| own.straight().is_err());
    let mut all: Vec<LineTarget> = aims(lines, racks).map(LineTarget::from).collect();
    all.extend(macros);
    all.sort_by_key(|own| order(*own));
    all
}

/// `target` を、手がもう動かしているか (`held` は、先 1 つの答え)。マクロは、先をどれも手が持っているとき: 線は、もう何も動かさない。
pub(crate) fn held_by(
    racks: &[Rack],
    target: LineTarget,
    held: impl Fn(Automated) -> bool,
) -> bool {
    target.straight().map_or_else(
        |id| {
            let mut macros = racks.iter().flat_map(|own| &own.macros);
            let own = macros.find(|own| own.id == id);
            own.is_none_or(|own| own.targets.iter().all(|own| held(own.place())))
        },
        &held,
    )
}

impl FromStr for PointShape {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "hold" => Ok(Self::Hold),
            "linear" => Ok(Self::LINEAR),
            _ => {
                let bend = text.parse().map_err(|_| {
                    InvalidSelector::expected("hold, linear or a bend from -1 to 1", text)
                })?;
                Ok(Self::Line(Bend::written(bend)))
            }
        }
    }
}

impl FromStr for EnvelopePoint {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || {
            InvalidSelector::expected("a point as <beat>:<value>, <beat>:<value>:hold or <beat>:<value>:<bend from -1 to 1>", text)
        };
        let words: Vec<&str> = text.split(':').collect();
        let (beat, value, shape) = match words.as_slice() {
            [beat, value] => (beat, value, PointShape::default()),
            [beat, value, shape] => (beat, value, shape.parse().map_err(|_| wrong())?),
            _ => return Err(wrong()),
        };
        Ok(Self {
            beat: beat.parse().map_err(|_| wrong())?,
            value: value.parse().map_err(|_| wrong())?,
            shape,
        })
    }
}

impl Automated {
    /// どう動かせるか。ストリップとセンドの値は、どれも線を引ける。
    #[must_use]
    pub const fn automation(&self) -> Automation {
        match self {
            Self::DeviceParam { param, .. } => param.descriptor().automation,
            Self::TrackMix { .. } | Self::SendLevel { .. } => Automation::Linear,
            Self::Macro { r#macro } => match *r#macro {},
        }
    }

    /// 点に書く値を確かめ、`device-set-param`・`track-set-mix` と同じ形にして返す。
    ///
    /// # Errors
    ///
    /// その先が取れない値のとき。
    pub fn accept(&self, value: ParamValue) -> Result<ParamValue, CommandError> {
        let param = match self {
            Self::DeviceParam { param, .. } => {
                let descriptor = param.descriptor();
                descriptor.check(value)?;
                return Ok(descriptor.canonical(value));
            }
            Self::TrackMix { param } => *param,
            Self::SendLevel { .. } => MixParam::VolumeDb,
            Self::Macro { r#macro } => match *r#macro {},
        };
        Ok(ParamValue::Number(mix_value(param, value)?))
    }
}

/// ストリップの値 `param` にする数。
///
/// # Errors
///
/// 数ではないか、範囲の外のとき。
pub(crate) fn mix_value(param: MixParam, value: ParamValue) -> Result<f32, CommandError> {
    let number = value.number().ok_or(ValueError::MixNotANumber {
        param,
        found: value,
    })?;
    Ok(param.accept(number)?)
}

impl Envelope {
    /// 通る値のエンベロープ。点の値は、つまみと同じ形にそろえる。
    ///
    /// # Errors
    ///
    /// 動かせない値、範囲の外の値、線の引けない値の線、順でない点、多すぎる点、点がないとき。
    pub fn new(target: LineTarget, points: &[EnvelopePoint]) -> Result<Self, CommandError> {
        Self::of(LineHome::Clip(()), target, points)
    }

    /// [`Envelope::new`] の、`home` のもの。
    pub(crate) fn of(
        home: LineHome<()>,
        target: LineTarget,
        points: &[EnvelopePoint],
    ) -> Result<Self, CommandError> {
        let mut own = Vec::with_capacity(points.len());
        for point in points {
            own.push(EnvelopePoint {
                value: target.accept(point.value)?,
                beat: point.beat + 0.0,
                ..*point
            });
        }
        let envelope = Self {
            target,
            points: Arc::new(own),
        };
        envelope.check(home)?;
        Ok(envelope)
    }

    /// `home` のものとして、決まりに合っているか (先があるかは見ない)。
    pub(crate) fn check(&self, home: LineHome<()>) -> Result<(), CommandError> {
        let param = self.target.param();
        let automation = self.target.automation();
        if let (Some(param), Automation::Never) = (param, automation) {
            return Err(EnvelopeError::NotAutomatable { param }.into());
        }
        if self.points.is_empty() {
            return Err(EnvelopeError::NoPoints.into());
        }
        if self.points.len() > MAX_ENVELOPE_POINTS {
            let found = self.points.len();
            return Err(EnvelopeError::TooManyPoints { found }.into());
        }
        let last = home.last_beat();
        let mut before: Option<f64> = None;
        for point in self.points.iter() {
            let found = point.beat;
            if !(0.0..=last).contains(&found) {
                return Err(EnvelopeError::OutOfTime { found, last }.into());
            }
            if let Some(after) = before.filter(|before| found <= *before) {
                return Err(EnvelopeError::OutOfOrder { found, after }.into());
            }
            before = Some(found);
            self.target.accept(point.value)?;
            if let PointShape::Line(bend) = point.shape {
                let found = bend.get();
                if Bend::new(found).is_none() {
                    return Err(EnvelopeError::BendOutOfRange { found }.into());
                }
            }
            if let (Some(param), Automation::Hold, PointShape::Line(_)) =
                (param, automation, point.shape)
            {
                return Err(EnvelopeError::OnlyHolds { param }.into());
            }
        }
        let lines = self.points.windows(2);
        let mut lines = lines
            .filter(|pair| matches!(pair, [from, _] if matches!(from.shape, PointShape::Line(_))));
        if let Some(param) = param {
            if lines.any(|pair| pair.iter().any(|point| param.is_off(point.value))) {
                return Err(EnvelopeError::LineToOff { param }.into());
            }
        }
        Ok(())
    }

    /// 長さ `length_beats` のクリップで鳴らして、値を動かすか: 鳴る範囲に、点が 1 つでもあるか。クリップを短くして、どの点も
    /// 隠れたエンベロープは、何も動かさない (点は残っていて、長さを戻せばまた鳴る)。
    #[must_use]
    pub fn sounds_in(&self, length_beats: f64) -> bool {
        let length = crate::song::period_of(length_beats);
        let first = self.points.first();
        first.is_some_and(|point| Beats::from_f64(point.beat).is_ok_and(|beat| beat < length))
    }

    /// ヒープに持つ大きさ (バイト)。
    pub(crate) fn heap_bytes(&self) -> usize {
        size_of_val(self.points.as_slice())
    }
}

/// `points` に `point` を、拍の順の位置に入れたもの。同じ拍の点があれば、替える。
pub(crate) fn with_point(points: &[EnvelopePoint], point: EnvelopePoint) -> Vec<EnvelopePoint> {
    let at = points.partition_point(|own| own.beat < point.beat);
    let (before, after) = points.split_at(at);
    let after = after.iter().skip_while(|own| own.beat == point.beat);
    let before = before.iter().chain([&point]);
    before.chain(after).copied().collect()
}

/// `target` のエンベロープの `points` から、番号 `point` (1 始まり) の点を抜いたものと、抜いた点。
pub(crate) fn without_point(
    target: LineTarget,
    points: Option<&[EnvelopePoint]>,
    point: usize,
) -> Result<(Vec<EnvelopePoint>, EnvelopePoint), EnvelopeError> {
    let points = points.ok_or(EnvelopeError::NoEnvelope { target })?;
    let count = points.len();
    let index = point.checked_sub(1).filter(|index| *index < count);
    let index = index.ok_or(EnvelopeError::NoSuchPoint { point, count })?;
    let mut rest = points.to_vec();
    let own = rest.remove(index);
    Ok((rest, own))
}

impl LineHome<()> {
    /// 点を置ける、最後の拍。
    const fn last_beat(self) -> f64 {
        match self {
            Self::Song => MAX_SONG_BEATS,
            Self::Clip(()) => MAX_CLIP_BEATS,
        }
    }
}

/// `home` のエンベロープの並び `lines` が、決まりに合っているか (先があるかは見ない)。
pub(crate) fn check_envelopes(home: LineHome<()>, lines: &[Envelope]) -> Result<(), CommandError> {
    let found = lines.len();
    if found > MAX_ENVELOPES_PER_CLIP {
        return Err(EnvelopeError::TooManyEnvelopes { found }.into());
    }
    lines.iter().try_for_each(|own| own.check(home))?;
    let next = lines.iter().skip(1);
    for (own, next) in lines.iter().zip(next) {
        let target = next.target;
        match order(own.target).cmp(&order(target)) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => return Err(EnvelopeError::Twice { target }.into()),
            std::cmp::Ordering::Greater => return Err(EnvelopeError::Unsorted { target }.into()),
        }
    }
    Ok(())
}

/// `track` のクリップのエンベロープの先が、どれもそのトラックにあるか。違えば、クリップの場所と理由。
pub(crate) fn check_targets(track: &Track) -> Result<(), (Spot, EnvelopeError)> {
    for (spot, clip) in track.spots() {
        for envelope in &clip.envelopes {
            let target = envelope.target;
            if track.line_value(target).is_none() {
                return Err((spot, EnvelopeError::NoSuchTarget { target }));
            }
        }
    }
    Ok(())
}

/// `track` の曲の線 ([`Track::lines`]) が、決まりに合っていて、先がどれもそのトラックにあるか。
pub(crate) fn check_song_lines(track: &Track) -> Result<(), CommandError> {
    check_lines(&track.lines, |target| track.line_value(target))
}

/// 曲の線の並び `lines` が、決まりに合っていて、先がどれも `stored` にあるか。
fn check_lines(
    lines: &[Envelope],
    stored: impl Fn(LineTarget) -> Option<ParamValue>,
) -> Result<(), CommandError> {
    check_envelopes(LineHome::Song, lines)?;
    let mut targets = lines.iter().map(|own| own.target);
    let lost = targets.find(|target| stored(*target).is_none());
    lost.map_or(Ok(()), |target| {
        Err(EnvelopeError::NoSuchTarget { target }.into())
    })
}

impl Master {
    /// `target` の、つまみの値 (線が動かしていないときの値)。マスターになければ `None`: パンとセンドはない。
    #[must_use]
    pub fn stored(&self, target: Automated) -> Option<ParamValue> {
        match target {
            EnvelopeTarget::DeviceParam { device, param } => {
                let device = self.devices.iter().find(|own| own.id == device)?;
                device.settings.get(param)
            }
            EnvelopeTarget::TrackMix {
                param: MixParam::VolumeDb,
            } => Some(ParamValue::Number(self.volume_db)),
            EnvelopeTarget::TrackMix {
                param: MixParam::Pan,
            }
            | EnvelopeTarget::SendLevel { .. } => None,
        }
    }

    /// 線の先 `target` の、つまみの値。マスターになければ `None`。
    #[must_use]
    pub fn line_value(&self, target: LineTarget) -> Option<ParamValue> {
        line_value(&self.racks, target, |own| self.stored(own))
    }

    /// 曲の線が、決まりに合っているか ([`check_song_lines`] と同じ)。
    pub(crate) fn check_lines(&self) -> Result<(), CommandError> {
        check_lines(&self.lines, |target| self.line_value(target))
    }
}

impl Track {
    /// 線の先 `target` の、つまみの値。このトラックになければ `None`。
    #[must_use]
    pub fn line_value(&self, target: LineTarget) -> Option<ParamValue> {
        line_value(&self.racks, target, |own| self.stored(own))
    }

    /// 先が `target` の、曲の線。
    #[must_use]
    pub fn line(&self, target: LineTarget) -> Option<&Envelope> {
        self.lines.iter().find(|own| own.target == target)
    }

    /// `target` の、つまみの値 (エンベロープが動かしていないときの値)。このトラックになければ `None`。
    #[must_use]
    pub fn stored(&self, target: Automated) -> Option<ParamValue> {
        match target {
            EnvelopeTarget::DeviceParam { device, param } => {
                let device = self.devices.iter().find(|own| own.id == device)?;
                device.settings.get(param)
            }
            EnvelopeTarget::TrackMix { param } => Some(ParamValue::Number(self.strip.get(param))),
            EnvelopeTarget::SendLevel { to } => {
                Some(ParamValue::Number(self.send_to(to)?.level_db))
            }
        }
    }
}

impl Clip {
    /// 先が `target` のエンベロープ。
    #[must_use]
    pub fn envelope(&self, target: LineTarget) -> Option<&Envelope> {
        self.envelopes.iter().find(|own| own.target == target)
    }

    /// 先が `target` のエンベロープを `envelope` に替える (`None` なら消す)。並びは、先の順: 足した順によらず、消して戻しても
    /// 同じ並びになる。
    pub(crate) fn put_envelope(&mut self, target: LineTarget, envelope: Option<Envelope>) {
        put_line(&mut self.envelopes, target, envelope);
    }
}

/// `lines` の、先が `target` のものを `line` に替える (`None` なら消す)。並びは、先の順。
pub(crate) fn put_line(lines: &mut Vec<Envelope>, target: LineTarget, line: Option<Envelope>) {
    lines.retain(|own| own.target != target);
    if let Some(line) = line {
        let place = order(target);
        let at = lines.partition_point(|own| order(own.target) < place);
        lines.insert(at, line);
    }
}

/// エンベロープと、LFO の先の並び順。
pub(crate) fn order(target: LineTarget) -> (u8, u64, &'static str) {
    match target {
        EnvelopeTarget::DeviceParam { device, param } => (0, device.raw(), param.name()),
        EnvelopeTarget::TrackMix { param } => (1, 0, param.name()),
        EnvelopeTarget::SendLevel { to } => (2, to.raw(), ""),
        EnvelopeTarget::Macro { r#macro } => (3, r#macro.raw(), ""),
    }
}

/// トラック `own` の `clip` を `to` に置くとき、先が `to` になくて持っていけないエンベロープ。
fn left_by<'a>(
    own: &'a Track,
    clip: &'a Clip,
    to: &'a Track,
) -> impl Iterator<Item = DroppedEnvelope> + 'a {
    let gone = clip.envelopes.iter().map(|own| own.target);
    gone.filter(|target| to.line_value(*target).is_none())
        .map(|target| DroppedEnvelope {
            clip: clip.id,
            track: own.id,
            target,
        })
}

/// `target` の、つまみの値。マクロなら、位置。
fn line_value(
    racks: &[Rack],
    target: LineTarget,
    stored: impl Fn(Automated) -> Option<ParamValue>,
) -> Option<ParamValue> {
    target.straight().map_or_else(
        |id| {
            let mut all = racks.iter().flat_map(|own| &own.macros);
            let own = all.find(|own| own.id == id)?;
            Some(ParamValue::Number(own.value))
        },
        stored,
    )
}

/// 点の時刻。
fn tick(own: &EnvelopePoint) -> u64 {
    Beats::from_f64(own.beat).map_or(u64::MAX, Beats::ticks)
}

/// `points` のうち、`at` での値を決めるもの: 最後に通った点 (なければ、ない) と、次に来る点 (同じ tick のものは、どれも)。
pub(crate) fn around(points: &[EnvelopePoint], at: Beats) -> &[EnvelopePoint] {
    let after = points.partition_point(|own| tick(own) <= at.ticks());
    let (_, ahead) = points.split_at(after);
    let next = ahead.first().map(tick);
    let same = ahead.iter().take_while(|own| Some(tick(own)) == next);
    let end = after + same.count();
    points.get(after.saturating_sub(1)..end).unwrap_or_default()
}

/// `target` を動かす線 `points` の、頭から `at` のところの値。はじめの点より前は、はじめの点の値。点がなければ `None`。
///
/// 値の計算は、線を書くとき・線の途中に時間を入れるときと同じもの ([`stroke`])。エンジンは、区間ごとに作っておいた式で鳴らす
/// (`aoto-engine` の `envelope/line.rs`): 同じ値になることは、そこのテストが確かめる。
#[must_use]
pub fn value_on(target: LineTarget, points: &[EnvelopePoint], at: Beats) -> Option<ParamValue> {
    let near = around(points, at);
    let passed = near.first().filter(|own| tick(own) <= at.ticks());
    let Some(own) = passed else {
        return Some(near.last()?.value);
    };
    // 1 tick より近い点は、あとのものだけが残る。
    let next = near.last().filter(|own| tick(own) > at.ticks());
    let knot = |own: &EnvelopePoint| (tick(own), own.value, own.shape);
    Some(stroke::between(
        target,
        knot(own),
        next.map(knot),
        at.ticks(),
    ))
}

/// `lines` の、先が `target` のもの。
#[must_use]
pub fn line_to(lines: &[Envelope], target: LineTarget) -> Option<&Envelope> {
    lines.iter().find(|own| own.target == target)
}

impl Project {
    /// `host` の、曲の時間の線 ([`Track::lines`]、[`Master::lines`])。そのトラックがなければ `None`。
    #[must_use]
    pub fn lines_of(&self, host: Host<TrackId>) -> Option<&[Envelope]> {
        match host {
            Host::Master => Some(&self.master.lines),
            Host::Track(id) => {
                let track = self.tracks.iter().find(|own| own.id == id)?;
                Some(&track.lines)
            }
        }
    }

    /// `host` の、`target` のつまみの値。どちらかがなければ `None`。
    #[must_use]
    pub fn stored(&self, host: Host<TrackId>, target: Automated) -> Option<ParamValue> {
        match host {
            Host::Master => self.master.stored(target),
            Host::Track(id) => self.tracks.iter().find(|own| own.id == id)?.stored(target),
        }
    }

    /// `host` の、線の先 `target` のつまみの値。どちらかがなければ `None`。
    #[must_use]
    pub fn line_value(&self, host: Host<TrackId>, target: LineTarget) -> Option<ParamValue> {
        match host {
            Host::Master => self.master.line_value(target),
            Host::Track(id) => {
                let track = self.tracks.iter().find(|own| own.id == id)?;
                track.line_value(target)
            }
        }
    }

    /// `host` のラック。
    pub(crate) fn racks_of(&self, host: Host<TrackId>) -> &[Rack] {
        match host {
            Host::Master => &self.master.racks,
            Host::Track(id) => {
                let track = self.tracks.iter().find(|own| own.id == id);
                track.map_or(&[], |own| &own.racks)
            }
        }
    }

    /// 曲の時間の線のすべてと、その持ち主。トラックの順で、マスターは最後。
    pub fn song_lines(&self) -> impl Iterator<Item = (Host<TrackId>, &Envelope)> {
        let tracks = self.tracks.iter();
        let tracks = tracks.map(|own| (Host::Track(own.id), own.lines.as_slice()));
        let hosts = tracks.chain([(Host::Master, self.master.lines.as_slice())]);
        hosts.flat_map(|(host, lines)| lines.iter().map(move |line| (host, line)))
    }

    /// `host` の、`target` を動かす曲の時間の線と、その持ち主。
    ///
    /// # Errors
    ///
    /// トラックか、先か、その線が無いとき。
    pub fn song_line(
        &self,
        host: HostRef,
        target: LineTargetRef,
    ) -> Result<(Host<TrackId>, &Envelope), CommandError> {
        let (own, target) = (self.chain(host)?.id, self.line_place(host, target)?);
        let line = line_to(self.lines_of(own).unwrap_or_default(), target);
        Ok((own, line.ok_or(EnvelopeError::NoEnvelope { target })?))
    }

    /// 線の先を、ID にする。マクロのほかは、[`Self::line_target`]。
    ///
    /// # Errors
    ///
    /// トラックか、先がないとき。
    pub fn line_place(
        &self,
        host: HostRef,
        target: LineTargetRef,
    ) -> Result<LineTarget, CommandError> {
        match target.straight() {
            Ok(own) => Ok(self.line_target(host, own)?.into()),
            Err(own) => Ok(LineTarget::Macro {
                r#macro: self.find_macro(host, own)?.id,
            }),
        }
    }

    /// マクロのほかの、線の先を、ID にする。マスターなら、音量か、デバイスのパラメータだけ。
    ///
    /// # Errors
    ///
    /// トラックか、先がないとき。
    pub fn line_target(
        &self,
        host: HostRef,
        target: EnvelopeTargetRef,
    ) -> Result<Automated, CommandError> {
        let track = match host {
            Host::Track(track) => return self.envelope_target(track, target),
            Host::Master => Host::Master,
        };
        let found = match target {
            EnvelopeTarget::DeviceParam { device, param } => {
                return self.param_target(track, device, param)
            }
            EnvelopeTarget::TrackMix { param } => Automated::TrackMix { param },
            EnvelopeTarget::SendLevel { to } => Automated::SendLevel {
                to: self.track(to)?.id,
            },
        };
        let known = self.master.stored(found).is_some();
        let known = known.then_some(found);
        Ok(known.ok_or(EnvelopeError::NotOnMaster {
            target: found.into(),
        })?)
    }

    /// `host` のデバイスのパラメータを、先にする。
    fn param_target(
        &self,
        host: HostRef,
        device: DeviceRef,
        param: ParamId,
    ) -> Result<Automated, CommandError> {
        let (_, _, found) = self.device_position(host, device)?;
        let missing = ParamError::NoSuchParam {
            device: found.kind(),
            param,
        };
        found.settings.get(param).ok_or(missing)?;
        Ok(Automated::DeviceParam {
            device: found.id,
            param,
        })
    }

    /// エンベロープの先を、ID にする。
    ///
    /// # Errors
    ///
    /// クリップがない、先がそのトラックにないとき。
    pub fn envelope_target(
        &self,
        track: TrackRef,
        target: EnvelopeTargetRef,
    ) -> Result<Automated, CommandError> {
        let own = self.track(track)?;
        Ok(match target {
            EnvelopeTarget::DeviceParam { device, param } => {
                self.param_target(Host::Track(track), device, param)?
            }
            EnvelopeTarget::TrackMix { param } => Automated::TrackMix { param },
            EnvelopeTarget::SendLevel { to } => {
                let to = self.track(to)?.id;
                let missing = crate::routing::RoutingError::NoSuchSend { from: own.id, to };
                own.send_to(to).ok_or(missing)?;
                Automated::SendLevel { to }
            }
        })
    }

    /// `command` がクリップを別のトラックに置くなら、先がそこになくて持っていけないエンベロープ。
    pub(crate) fn envelopes_left_by(&self, command: &Command) -> Vec<DroppedEnvelope> {
        let (clip, to) = match command {
            Command::ClipMove {
                track,
                scene,
                to_track,
                ..
            }
            | Command::ClipCopy {
                track,
                scene,
                to_track,
                ..
            } => (self.clip(*track, *scene).ok(), *to_track),
            Command::ArrangeMove {
                track,
                placement,
                to_track: Some(to_track),
                ..
            } => {
                let found = self.placed(*track, *placement).ok();
                (found.map(|(own, found)| (own, &found.clip)), *to_track)
            }
            Command::PlacementsMove {
                placements, tracks, ..
            }
            | Command::PlacementsCopy {
                placements, tracks, ..
            } => {
                let carried = self.carried(placements, *tracks).into_iter();
                return carried
                    .flat_map(|(own, clip, to)| left_by(own, clip, to))
                    .collect();
            }
            _ => return Vec::new(),
        };
        let (Some((own, clip)), Ok(to)) = (clip, self.track(to)) else {
            return Vec::new();
        };
        left_by(own, clip, to).collect()
    }
}
