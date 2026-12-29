//! クリップの中のオートメーション (エンベロープ): クリップが鳴っているあいだ、トラックの値 1 つを、クリップの時間で動かす。
//!
//! # 置き場所と先
//!
//! エンベロープは **クリップの一部** ([`crate::Clip::envelopes`])。1 つの先 ([`EnvelopeTarget`]) に 1 つで、先は、クリップのある
//! トラックのものだけ: デバイスのパラメータ、ストリップの音量とパン、もうあるセンドの量。だから、先はトラックを言わない。
//! デバイスは ID で指すので、並べ替えても同じものを動かす。先が消えるときは、エンベロープも同じ編集の中で消え、Undo で一緒に戻る。
//!
//! # 値
//!
//! 点 ([`EnvelopePoint`]) の値は、つまみと同じ単位の、そのままの値 (割合ではない)。通るかどうかは、`device-set-param` と
//! `track-set-mix` と同じ表 ([`crate::ParamId::descriptor`]、[`crate::MixParam::descriptor`]) が決める。
//! 線 ([`PointShape::Linear`]) は、つまみの目盛りの上でまっすぐ (周波数は対数)。どの値が動かせて、線が引けるかも、同じ表
//! ([`crate::Automation`]) にある。
//!
//! 最初の点より前は最初の点の値、最後の点より後は最後の点の値。クリップの終わりより後ろの点は、消えずに残り、鳴らない:
//! ノートと違って、終わりをまたぐ線の傾きを決めているので、消すと、残ったところの音まで変わる。

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::ids::{ClipId, DeviceId, DeviceRef, Host, InvalidSelector, Raw, TrackId, TrackRef};
use crate::mixer::MixParam;
use crate::overrides::Override;
use crate::parameters::{Automation, ParamError, ParamId, ParamValue};
use crate::project::{Clip, Project, SameBits, Spot, Track, MAX_CLIP_BEATS};
use crate::time::Beats;

/// エンベロープ 1 つの点の数の上限。
pub const MAX_ENVELOPE_POINTS: usize = 4_096;
/// クリップ 1 つのエンベロープの数の上限。
pub const MAX_ENVELOPES_PER_CLIP: usize = 32;

/// エンベロープが動かす先。`D` / `T` は、デバイスとリターンの指し方: プロジェクトの中では ID、コマンドでは番号か ID。
///
/// `/` で区切って書く (CLI): `device_param/3/cutoff_hz`、`track_mix/volume_db`、`send_level/7`。
/// トラックは書かない: いつも、クリップのあるトラック。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum EnvelopeTarget<D, T> {
    /// デバイスのパラメータ。
    DeviceParam { device: D, param: ParamId },
    /// ストリップの音量・パン。
    TrackMix { param: MixParam },
    /// リターンへのセンドの量 (もうあるセンドだけ)。
    SendLevel { to: T },
}

/// プロジェクトの中の先 (ID で指す)。
pub type Automated = EnvelopeTarget<DeviceId, TrackId>;
/// コマンドの中の先 (番号か ID で指す)。
pub type EnvelopeTargetRef = EnvelopeTarget<DeviceRef, TrackRef>;

/// 点から、次の点までの動き方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PointShape {
    /// 次の点まで、この点の値のまま。
    Hold,
    /// 次の点まで、つまみの目盛りの上でまっすぐ。
    #[default]
    Linear,
}

/// エンベロープの点 1 つ。
///
/// CLI では `<拍>:<値>` か `<拍>:<値>:hold` (`0:200`、`2.5:8000:hold`、`0:lowpass:hold`)。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct EnvelopePoint {
    /// クリップの頭からの拍。
    pub beat: f64,
    pub value: ParamValue,
    pub shape: PointShape,
}

impl PartialEq for EnvelopePoint {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self { beat, value, shape } = self;
        beat.same_bits(&other.beat) && value.same_bits(&other.value) && *shape == other.shape
    }
}

/// エンベロープ 1 つ。点は、拍の小さい順で、同じ拍に 2 つはない。空にはならない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub target: Automated,
    /// `Arc` で持つ理由は、[`crate::ClipContent::Notes`] と同じ。
    pub points: Arc<Vec<EnvelopePoint>>,
}

/// エンベロープが通らなかった理由。どれも、何も変えていない。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EnvelopeError {
    /// 時間で動かせない値。
    #[error("{param} cannot be automated: it only takes effect on the next note, or decides which instrument plays")]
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
    #[error("a clip can have at most {MAX_ENVELOPES_PER_CLIP} envelopes, found {found}")]
    TooManyEnvelopes { found: usize },
    #[error("a point must be between beat 0 and {MAX_CLIP_BEATS}, found {found}")]
    OutOfTime { found: f64 },
    #[error("the points of an envelope must be in order, one per beat: found beat {found} after beat {after}")]
    OutOfOrder { found: f64, after: f64 },
    #[error("the clip has no envelope for {target}")]
    NoEnvelope { target: Automated },
    #[error("the envelope has no point {point}: it has {count}")]
    NoSuchPoint { point: usize, count: usize },
    #[error("the envelope for {target} has nothing to move on this track")]
    NoSuchTarget { target: Automated },
    #[error("the clip has two envelopes for {target}")]
    Twice { target: Automated },
    /// 並び順が違う (コマンドでは作れない)。
    #[error("the envelopes of a clip are not in their order: {target} comes too late")]
    Unsorted { target: Automated },
}

/// 別のトラックへ移した・写したクリップが、置いてきたエンベロープ 1 つ。先が、そのトラックにはない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DroppedEnvelope {
    /// もとのクリップ。
    pub clip: ClipId,
    /// もとのトラック。
    pub track: TrackId,
    pub target: Automated,
}

/// いま、エンベロープが動かしている値 1 つ。つまみの値 (`stored`) は、そのあいだ聞こえない。手で動かすと、つまみの値が鳴り、
/// ここから外れて、上書き ([`crate::Override`]) になる。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct DrivenValue {
    pub track: TrackId,
    pub clip: ClipId,
    pub target: Automated,
    pub stored: ParamValue,
}

/// 鳴っているクリップ `playing` (トラックとクリップ) のエンベロープが、いま動かしている値。手で上書きしたもの
/// (`overrides`) は、入らない。
pub fn driven_values(
    project: &Project,
    playing: impl IntoIterator<Item = (TrackId, ClipId)>,
    overrides: &[Override],
) -> Vec<DrivenValue> {
    let mut driven = Vec::new();
    for (track_id, clip_id) in playing {
        let track = project.tracks.iter().find(|track| track.id == track_id);
        let Some(track) = track else { continue };
        let clip = track.every_clip().find(|clip| clip.id == clip_id);
        let Some(clip) = clip else { continue };
        let sounding = clip.envelopes.iter();
        for envelope in sounding.filter(|own| own.sounds_in(clip.length_beats)) {
            let by_hand = |own: &Override| (own.track, own.target) == (track_id, envelope.target);
            if overrides.iter().any(by_hand) {
                continue;
            }
            if let Some(stored) = track.stored(envelope.target) {
                driven.push(DrivenValue {
                    track: track_id,
                    clip: clip_id,
                    target: envelope.target,
                    stored,
                });
            }
        }
    }
    driven
}

impl<D: fmt::Display, T: fmt::Display> fmt::Display for EnvelopeTarget<D, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceParam { device, param } => write!(f, "device_param/{device}/{param}"),
            Self::TrackMix { param } => write!(f, "track_mix/{param}"),
            Self::SendLevel { to } => write!(f, "send_level/{to}"),
        }
    }
}

/// 同じ先を、ID で指す。
impl From<Automated> for EnvelopeTargetRef {
    fn from(target: Automated) -> Self {
        match target {
            EnvelopeTarget::DeviceParam { device, param } => Self::DeviceParam {
                device: device.into(),
                param,
            },
            EnvelopeTarget::TrackMix { param } => Self::TrackMix { param },
            EnvelopeTarget::SendLevel { to } => Self::SendLevel { to: to.into() },
        }
    }
}

impl FromStr for EnvelopeTargetRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || {
            InvalidSelector::expected(
                "a target as device_param/<device>/<param>, track_mix/<param> or send_level/<return track>",
                text,
            )
        };
        let words: Vec<&str> = text.split('/').collect();
        Ok(match words.as_slice() {
            ["device_param", device, param] => Self::DeviceParam {
                device: device.parse().map_err(|_| wrong())?,
                param: ParamId::all()
                    .find(|own| own.name() == *param)
                    .ok_or_else(wrong)?,
            },
            ["track_mix", param] => Self::TrackMix {
                param: MixParam::ALL
                    .into_iter()
                    .find(|own| own.name() == *param)
                    .ok_or_else(wrong)?,
            },
            ["send_level", to] => Self::SendLevel {
                to: to.parse().map_err(|_| wrong())?,
            },
            _ => return Err(wrong()),
        })
    }
}

impl FromStr for PointShape {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "hold" => Ok(Self::Hold),
            "linear" => Ok(Self::Linear),
            _ => Err(InvalidSelector::expected("hold or linear", text)),
        }
    }
}

impl FromStr for EnvelopePoint {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong =
            || InvalidSelector::expected("a point as <beat>:<value> or <beat>:<value>:hold", text);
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
    let number = value.number().ok_or_else(|| {
        CommandError::InvalidValue(format!("{param} must be a number, found {value}"))
    })?;
    Ok(param.accept(number)?)
}

impl Envelope {
    /// 通る値のエンベロープ。点の値は、つまみと同じ形にそろえる。
    ///
    /// # Errors
    ///
    /// 動かせない値、範囲の外の値、線の引けない値の線、順でない点、多すぎる点、点がないとき。
    pub fn new(target: Automated, points: &[EnvelopePoint]) -> Result<Self, CommandError> {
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
        envelope.check()?;
        Ok(envelope)
    }

    /// 決まりに合っているか (先があるかは見ない)。
    pub(crate) fn check(&self) -> Result<(), CommandError> {
        let automation = self.target.automation();
        if let (Automated::DeviceParam { param, .. }, Automation::Never) = (self.target, automation)
        {
            return Err(EnvelopeError::NotAutomatable { param }.into());
        }
        if self.points.is_empty() {
            return Err(EnvelopeError::NoPoints.into());
        }
        if self.points.len() > MAX_ENVELOPE_POINTS {
            let found = self.points.len();
            return Err(EnvelopeError::TooManyPoints { found }.into());
        }
        let mut before: Option<f64> = None;
        for point in self.points.iter() {
            let found = point.beat;
            if !(0.0..=MAX_CLIP_BEATS).contains(&found) {
                return Err(EnvelopeError::OutOfTime { found }.into());
            }
            if let Some(after) = before.filter(|before| found <= *before) {
                return Err(EnvelopeError::OutOfOrder { found, after }.into());
            }
            before = Some(found);
            self.target.accept(point.value)?;
            if let (Automated::DeviceParam { param, .. }, Automation::Hold, PointShape::Linear) =
                (self.target, automation, point.shape)
            {
                return Err(EnvelopeError::OnlyHolds { param }.into());
            }
        }
        let lines = self.points.windows(2);
        let mut lines =
            lines.filter(|pair| matches!(pair, [from, _] if from.shape == PointShape::Linear));
        if let Automated::DeviceParam { param, .. } = self.target {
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
    target: Automated,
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

/// クリップのエンベロープが、決まりに合っているか (先があるかは見ない)。
pub(crate) fn check_envelopes(clip: &Clip) -> Result<(), CommandError> {
    let found = clip.envelopes.len();
    if found > MAX_ENVELOPES_PER_CLIP {
        return Err(EnvelopeError::TooManyEnvelopes { found }.into());
    }
    clip.envelopes.iter().try_for_each(Envelope::check)?;
    let next = clip.envelopes.iter().skip(1);
    for (own, next) in clip.envelopes.iter().zip(next) {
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
            if track.stored(target).is_none() {
                return Err((spot, EnvelopeError::NoSuchTarget { target }));
            }
        }
    }
    Ok(())
}

impl Track {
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
    pub fn envelope(&self, target: Automated) -> Option<&Envelope> {
        self.envelopes.iter().find(|own| own.target == target)
    }

    /// 先が `target` のエンベロープを `envelope` に替える (`None` なら消す)。並びは、先の順: 足した順によらず、消して戻しても
    /// 同じ並びになる。
    pub(crate) fn put_envelope(&mut self, target: Automated, envelope: Option<Envelope>) {
        self.envelopes.retain(|own| own.target != target);
        if let Some(envelope) = envelope {
            let place = order(target);
            let at = self
                .envelopes
                .partition_point(|own| order(own.target) < place);
            self.envelopes.insert(at, envelope);
        }
    }
}

/// エンベロープと、LFO の先の並び順。
pub(crate) fn order(target: Automated) -> (u8, u64, &'static str) {
    match target {
        EnvelopeTarget::DeviceParam { device, param } => (0, device.raw(), param.name()),
        EnvelopeTarget::TrackMix { param } => (1, 0, param.name()),
        EnvelopeTarget::SendLevel { to } => (2, to.raw(), ""),
    }
}

/// トラック `own` の `clip` を `to` に置くとき、先が `to` になくて持っていけないエンベロープ。
fn left_by<'a>(
    own: &'a Track,
    clip: &'a Clip,
    to: &'a Track,
) -> impl Iterator<Item = DroppedEnvelope> + 'a {
    let gone = clip.envelopes.iter().map(|own| own.target);
    gone.filter(|target| to.stored(*target).is_none())
        .map(|target| DroppedEnvelope {
            clip: clip.id,
            track: own.id,
            target,
        })
}

impl Project {
    /// クリップのエンベロープの先を、ID にする。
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
                let (_, _, found) = self.device_position(Host::Track(track), device)?;
                let missing = ParamError::NoSuchParam {
                    device: found.kind(),
                    param,
                };
                found.settings.get(param).ok_or(missing)?;
                Automated::DeviceParam {
                    device: found.id,
                    param,
                }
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
    pub(crate) fn left_behind(&self, command: &Command) -> Vec<DroppedEnvelope> {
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
