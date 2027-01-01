//! 曲 (アレンジメント): トラックの上に、始まりの順に並ぶ配置 ([`Placement`])。
//!
//! 配置は、自分のクリップを丸ごと持つ。スロットから置くときも、分けるときも、クリップとノートに新しい ID を振るので、`clip:<id>` は
//! いつもちょうど 1 つを指す。片方を直しても、もう片方は変わらない。起動の設定とフォローアクションは、いつも既定のまま
//! (曲の上のものは起動しない)。
//!
//! # 長さと位相
//!
//! 位置は、どれも時計の tick ([`Beats`])。クリップは [`Clip::period`] の長さで回り、配置の頭では、クリップの頭から `offset` だけ進んだ
//! ところが鳴る。クリップの頭が来る位置は `start - offset` (曲の頭より前でもよい)。`offset` は、周回の数を落とさずに持つ。だから、分けた右も、
//! 左を縮めた残りも、もとと同じところを鳴らす。
//!
//! # 重なり
//!
//! 同じトラックの配置は重ならない。置く・動かす・延ばすと、下にあるものは切られ、真ん中なら 2 つに分かれ、覆われれば消える
//! ([`lay`])。残りが [`MIN_PLACEMENT`] より短ければ、それも消す。
//!
//! # 株 (`stem`)
//!
//! 分けた左右に、同じ値が入る。**「同じ組のもの」という意味ではない**: 真ん中を上書きされて離れた 2 つも、そのあと別々に動かした 2 つも、
//! 同じ株を持つ。音をつないでよいのは、株と中身が同じで、**すき間なく接していて、位相が続いている** (`start - offset` が同じ) ものだけ。

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::change::{broken, check_clip_asset, track_by_id, Change};
use crate::command::CommandError;
use crate::fades::{is_zero, Fades};
use crate::ids::{ClipId, IdAllocator, PlacementRef, TrackId, TrackRef};
use crate::launch::ClipLaunchSettings;
use crate::project::{check_clip, Clip, Project, Track};
use crate::time::{Beats, MIN_CLIP_LOOP, TICKS_PER_BEAT};
use crate::transport::MAX_SONG_BEATS;
use crate::value_error::ValueError;

/// 配置の数の上限 (文書の全体で)。
pub const MAX_PLACEMENTS: usize = 4_096;
/// 文書の全体の、クリップの中身の数の上限: ノート、エンベロープの点、ワープのマーカーを、スロットと曲の両方で数える。
/// 増やす編集だけを断る: 前から超えている文書も開けて、減らせて、取り消せる。
///
/// すべての配置を 1 段で動かすと、ファイルには中身が 3 組入る (いまの曲と、消えたものと、現れたもの)。1 つぶんが JSON でいちばん長いのは、
/// 点が 1 つだけの線で、176 バイト (線の先が 103、点が 73。ノートは 116、マーカーはもっと短い)。3 × 176 × 400,000 = 211 MB で、
/// 配置そのもの (4,096 × 3 × 約 350 バイト) を足しても、ファイルの上限の 256 MiB に収まる
/// (`aoto-file` の `the_largest_step_can_be_saved_and_taken_back`)。
pub const MAX_PARTS: usize = 400_000;
/// 配置の長さの下限 (1/16 拍)。
pub const MIN_PLACEMENT: Beats = Beats::from_ticks(TICKS_PER_BEAT / 16);
/// `offset` の上限 (拍)。この範囲なら、JSON の拍と時計の tick が、ちょうど 1 対 1 に対応する。
pub const MAX_OFFSET_BEATS: u32 = 100_000_000;

/// 中身を直す変更の、宛先のクリップ。トラックの番号と一緒に使う。JSON では `"scene": 3` か `"clip": 17`。
///
/// 曲の上のものは ID で指す: 番号は、配置を動かすたびに変わる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ClipAt {
    /// スロット (シーンの番号、1 始まり)。
    Scene(usize),
    /// 曲の上のクリップ。
    Clip(ClipId),
}

impl std::fmt::Display for ClipAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scene(scene) => write!(f, "scene {scene}"),
            Self::Clip(clip) => write!(f, "clip {clip}"),
        }
    }
}

/// 曲の上に置いたクリップ 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Placement {
    /// 始まり (曲の頭からの拍)。
    #[serde(with = "in_beats")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: Beats,
    /// 終わり (拍)。ここでは、もう鳴らない。
    #[serde(with = "in_beats")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: Beats,
    /// 始まりで、クリップの頭からどれだけ進んでいるか (拍)。何周したかも含む。
    #[serde(with = "in_beats")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub offset: Beats,
    /// 始まりのフェードの長さ (拍)。音の配置だけ。なければ、項目ごと現れない ([`crate::fades`])。
    #[serde(default, skip_serializing_if = "is_zero", with = "in_beats")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub fade_in: Beats,
    /// 終わりのフェードの長さ (拍)。
    #[serde(default, skip_serializing_if = "is_zero", with = "in_beats")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub fade_out: Beats,
    /// 分けた左右が受け継ぐ印。分けたことがなければ、項目ごと現れない。意味は、すき間なく接していて位相が続くときだけある。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stem: Option<ClipId>,
    pub clip: Clip,
}

/// tick を、JSON では拍で書く。ちょうどの tick ではない拍は断る: 丸めて読むと、開いただけで曲が変わる。
pub(crate) mod in_beats {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::time::Beats;

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde が、項目への参照を渡す"
    )]
    pub(crate) fn serialize<S: Serializer>(at: &Beats, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(at.to_f64())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Beats, D::Error> {
        let beats = f64::deserialize(deserializer)?;
        let read = Beats::from_f64(beats).map_err(D::Error::custom)?;
        if read.to_f64().to_bits() == beats.to_bits() {
            return Ok(read);
        }
        Err(D::Error::custom(format!(
            "{beats} beats is not a whole number of ticks"
        )))
    }
}

/// 長さ `length_beats` のクリップが回る長さ ([`Clip::period`])。
pub(crate) fn period_of(length_beats: f64) -> Beats {
    Beats::from_f64(length_beats).map_or(MIN_CLIP_LOOP, |own| own.max(MIN_CLIP_LOOP))
}

const fn between(from: Beats, to: Beats) -> Beats {
    Beats::from_ticks(to.ticks().saturating_sub(from.ticks()))
}

/// 曲に置ける範囲か。
fn check_range(start: Beats, end: Beats) -> Result<(), CommandError> {
    if end.to_f64() > MAX_SONG_BEATS {
        return Err(ValueError::PlacementRange.into());
    }
    if between(start, end) < MIN_PLACEMENT {
        return Err(ValueError::ShortPlacement.into());
    }
    Ok(())
}

/// 位置と長さと `offset` とフェードが、範囲に収まっているか。
fn check_times((start, end): Span, offset: Beats, fades: Fades) -> Result<(), CommandError> {
    check_range(start, end)?;
    fades.check(between(start, end))?;
    if offset > Beats::whole(MAX_OFFSET_BEATS) {
        return Err(ValueError::PlacementOffset.into());
    }
    Ok(())
}

impl SongPlace {
    pub(crate) fn check_times(&self) -> Result<(), CommandError> {
        check_times((self.start, self.end), self.offset, self.fades())
    }
}

impl Placement {
    /// 長さ。
    #[must_use]
    pub const fn length(&self) -> Beats {
        between(self.start, self.end)
    }

    /// 始まりを `start` に動かしたもの。中身は、曲の上で動かない。左へ延ばして `offset` が足りなければ、足りるまで周を足す。
    fn starting_at(&self, start: Beats) -> Self {
        Self {
            start,
            offset: self.offset_from(start),
            ..self.clone()
        }
    }

    /// 始まりを `start` に動かしたときの `offset` ([`starting_at`](Self::starting_at))。
    fn offset_from(&self, start: Beats) -> Beats {
        match self.start.checked_sub(start) {
            None => self.offset.saturating_add(between(self.start, start)),
            Some(more) => self.offset.checked_sub(more).unwrap_or_else(|| {
                let short = between(self.offset, more).ticks();
                let period = self.clip.period().ticks();
                Beats::from_ticks(short.div_ceil(period).saturating_mul(period) - short)
            }),
        }
    }

    fn check_times(&self) -> Result<(), CommandError> {
        check_times((self.start, self.end), self.offset, self.fades())
    }

    /// 曲の中の場所。`track_id` は、この配置のあるトラック。
    pub(crate) const fn place(&self, track_id: TrackId) -> SongPlace {
        SongPlace {
            track_id,
            start: self.start,
            end: self.end,
            offset: self.offset,
            fade_in: self.fade_in,
            fade_out: self.fade_out,
        }
    }

    /// この 1 つが、`track` に置けるものか (ほかの配置との重なりと、アセットがあるかは見ない)。
    pub(crate) fn check(&self, track: &Track) -> Result<(), String> {
        let text = |error: CommandError| error.to_string();
        self.check_times().map_err(text)?;
        self.check_fades(self.fades())?;
        check_clip(&self.clip).map_err(text)?;
        self.check_on(track)
    }

    /// `fades` を付けられるものか (長さは見ない)。
    fn check_fades(&self, fades: Fades) -> Result<(), String> {
        if fades.is_none() || self.clip.audio().is_some() {
            return Ok(());
        }
        Err("only a placement that plays a sound can have fades".to_owned())
    }

    /// クリップが、`track` に置けるものか。クリップの中身そのものは見ない。
    fn check_on(&self, track: &Track) -> Result<(), String> {
        if !track.role.holds(&self.clip.content) {
            return Err(format!("this kind of clip cannot be on a {}", track.role));
        }
        if self.clip.launch != ClipLaunchSettings::default() {
            return Err("a clip in the song has no launch settings".to_owned());
        }
        let mut targets = self.clip.envelopes.iter().map(|own| own.target);
        match targets.find(|target| track.line_value(*target).is_none()) {
            Some(target) => Err(format!(
                "its envelope moves {target}, which is not on this track"
            )),
            None => Ok(()),
        }
    }
}

/// `song` が始まりの順で、重なっていないか。違えば、合わないものの番号 (1 始まり)。
pub(crate) fn check_order<'a>(
    song: impl Iterator<Item = &'a Placement>,
) -> Result<(), (usize, String)> {
    check_spans(song.map(|own| (own.start, own.end)))
}

fn check_spans(spans: impl Iterator<Item = Span>) -> Result<(), (usize, String)> {
    let mut last = Beats::ZERO;
    for (number, (start, end)) in (1..).zip(spans) {
        if start < last {
            return Err((
                number,
                "it starts before the placement in front of it ends".to_owned(),
            ));
        }
        last = end;
    }
    Ok(())
}

/// `track` の曲が、決まりどおりか (アセットがあるかは見ない)。違えば、配置の番号 (1 始まり) と理由。
pub(crate) fn check_song(track: &Track) -> Result<(), (usize, String)> {
    for (number, own) in (1..).zip(&track.song) {
        own.check(track).map_err(|problem| (number, problem))?;
    }
    check_order(track.song.iter())
}

pub(crate) fn check_placement_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_PLACEMENTS {
        return Err(ValueError::TooManyPlacements { found: count }.into());
    }
    Ok(())
}

/// トラック `track_id` の曲から `from` を外し、`to` を入れる (どちらも始まりの順)。[`Change::Song`] の適用。
///
/// 確かめることをすべて済ませてから書き換えるので、断るときは何も変わらない。
pub(crate) fn put_song(
    project: &mut Project,
    track_id: TrackId,
    from: &[Placement],
    to: &[Placement],
) -> Result<(), CommandError> {
    check_placement_count((project.placements() + to.len()).saturating_sub(from.len()))?;
    for own in to {
        check_clip_asset(project, &own.clip)?;
    }
    let track = track_by_id(project, track_id)?;
    for own in to {
        let checked = own.check(track);
        checked.map_err(|problem| broken(format!("track {track_id}: {problem}")))?;
    }
    let mut gone = from.iter().peekable();
    let mut new = to.iter().peekable();
    let mut after: Vec<&Placement> = Vec::with_capacity(track.song.len() + to.len());
    for own in &track.song {
        if gone.next_if(|next| *next == own).is_none() {
            after.extend(std::iter::from_fn(|| {
                new.next_if(|next| next.start < own.start)
            }));
            after.push(own);
        }
    }
    after.extend(new);
    if gone.peek().is_some() {
        return Err(broken(format!(
            "the song of track {track_id} is not the one that was recorded"
        )));
    }
    check_order(after.into_iter())
        .map_err(|(number, problem)| broken(format!("placement {number}: {problem}")))?;
    let mut gone = from.iter().map(|own| own.start).peekable();
    track
        .song
        .retain(|own| gone.next_if_eq(&own.start).is_none());
    track.song.extend_from_slice(to);
    track.song.sort_by_key(|own| own.start);
    Ok(())
}

/// 曲の中の、配置 1 つの場所: 動かす・端を切る・`offset` かフェードを替えると変わるもの。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct SongPlace {
    pub(crate) track_id: TrackId,
    #[serde(with = "in_beats")]
    pub(crate) start: Beats,
    #[serde(with = "in_beats")]
    pub(crate) end: Beats,
    #[serde(with = "in_beats")]
    pub(crate) offset: Beats,
    #[serde(default, skip_serializing_if = "is_zero", with = "in_beats")]
    pub(crate) fade_in: Beats,
    #[serde(default, skip_serializing_if = "is_zero", with = "in_beats")]
    pub(crate) fade_out: Beats,
}

/// 中身はそのままで、場所の変わった配置。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Moved {
    pub(crate) clip_id: ClipId,
    pub(crate) before: SongPlace,
    pub(crate) after: SongPlace,
}

/// 曲の配置を、いっぺんに動かす: `moves` のクリップを、どれも前の場所から外してから、後の場所に置く。[`Change::SongMoved`] の適用。
///
/// 確かめることをすべて済ませてから書き換えるので、断るときは何も変わらない。
pub(crate) fn move_in_song(
    project: &mut Project,
    moves: &[(ClipId, SongPlace, SongPlace)],
) -> Result<(), CommandError> {
    let bound: HashMap<ClipId, SongPlace> = moves.iter().map(|(id, _, to)| (*id, *to)).collect();
    let from: HashMap<ClipId, SongPlace> = moves.iter().map(|(id, at, _)| (*id, *at)).collect();
    if bound.len() != moves.len() {
        return Err(broken("one placement moves twice at once".to_owned()));
    }
    let mut spans: BTreeMap<TrackId, Vec<Span>> = BTreeMap::new();
    let mut found = 0;
    for track in &project.tracks {
        for own in &track.song {
            let Some(to) = bound.get(&own.clip.id) else {
                continue;
            };
            if from.get(&own.clip.id) != Some(&own.place(track.id)) {
                return Err(broken(format!(
                    "placement {} is not where it was recorded",
                    own.clip.id
                )));
            }
            found += 1;
            let there = project.track_of(to.track_id);
            let there =
                there.ok_or_else(|| broken(format!("there is no track {}", to.track_id)))?;
            to.check_times()?;
            let checked = own
                .check_on(there)
                .and_then(|()| own.check_fades(to.fades()));
            checked.map_err(|problem| broken(format!("track {}: {problem}", to.track_id)))?;
            let on = spans.entry(to.track_id).or_default();
            on.push((to.start, to.end));
        }
    }
    if found != moves.len() {
        return Err(broken("a placement that moves is not there".to_owned()));
    }
    for (track_id, mut spans) in spans {
        let stay = project.track_of(track_id).into_iter();
        let stay = stay.flat_map(|track| &track.song);
        let stay = stay.filter(|own| !bound.contains_key(&own.clip.id));
        spans.extend(stay.map(|own| (own.start, own.end)));
        spans.sort_unstable();
        check_spans(spans.into_iter())
            .map_err(|(number, problem)| broken(format!("placement {number}: {problem}")))?;
    }
    let mut out: BTreeMap<TrackId, Vec<Placement>> = BTreeMap::new();
    for track in &mut project.tracks {
        if !track
            .song
            .iter()
            .any(|own| bound.contains_key(&own.clip.id))
        {
            continue;
        }
        for own in std::mem::take(&mut track.song) {
            match bound.get(&own.clip.id) {
                None => track.song.push(own),
                Some(to) => out.entry(to.track_id).or_default().push(Placement {
                    start: to.start,
                    end: to.end,
                    offset: to.offset,
                    fade_in: to.fade_in,
                    fade_out: to.fade_out,
                    ..own
                }),
            }
        }
    }
    for track in &mut project.tracks {
        if let Some(new) = out.remove(&track.id) {
            track.song.extend(new);
            track.song.sort_by_key(|own| own.start);
        }
    }
    Ok(())
}

/// トラック 1 本の曲の、変わった配置だけ。どちらも始まりの順。
#[derive(Debug, Default)]
pub(crate) struct Laid {
    pub(crate) removed: Vec<Placement>,
    pub(crate) added: Vec<Placement>,
}

impl Laid {
    /// トラックごとの変更。数の上限は、変更を 1 つ当てるたびに見る。減るトラックから当てれば、途中の数は、前と後の多いほうを超えない
    /// (取り消すときも)。
    pub(crate) fn changes(mut each: Vec<(TrackId, Self)>) -> Vec<Change> {
        each.sort_by_key(|(_, laid)| laid.added.len() > laid.removed.len());
        let changes = each.into_iter().map(|(track_id, laid)| Change::Song {
            track_id,
            removed: laid.removed,
            added: laid.added,
        });
        changes.collect()
    }
}

/// 曲の上の範囲: 始まりと終わり。
type Span = (Beats, Beats);

/// `under` の、`holes` (始まりの順で、重ならない) に掛からないところ。[`MIN_PLACEMENT`] より短い残りは、残さない。
fn rests(under: &Placement, holes: &[Span]) -> Vec<Span> {
    let mut rests = Vec::new();
    let mut from = under.start;
    for (start, end) in holes {
        rests.push((from, *start));
        from = *end;
    }
    rests.push((from, under.end));
    rests.retain(|(from, to)| *from < *to && between(*from, *to) >= MIN_PLACEMENT);
    rests
}

/// `song` の `holes` (始まりの順で、重ならない) を空ける。
///
/// 残りが 1 つなら、クリップもノートも、もとの ID のまま。いくつかに分かれるなら、いちばん左が ID を受け継ぎ、ほかには新しい ID を振る。
pub(crate) fn clear<'a>(
    song: impl IntoIterator<Item = &'a Placement>,
    holes: &[Span],
    ids: &mut IdAllocator,
) -> Result<Laid, CommandError> {
    let mut laid = Laid::default();
    for under in song {
        let first = holes.partition_point(|(_, end)| *end <= under.start);
        let last = holes.partition_point(|(start, _)| *start < under.end);
        let Some(over) = holes.get(first..last).filter(|over| !over.is_empty()) else {
            continue;
        };
        laid.added.extend(under.parted(&rests(under, over), ids)?);
        laid.removed.push(under.clone());
    }
    laid.added.iter().try_for_each(Placement::check_times)?;
    Ok(laid)
}

/// `song` の上に `new` (始まりの順で、重ならない) を置く。下のものは、`new` の範囲だけなくなる ([`clear`])。
///
/// 数の上限は、当てるとき ([`put_song`]) に、置いたあとの姿で見る。
pub(crate) fn lay<'a>(
    song: impl IntoIterator<Item = &'a Placement>,
    new: Vec<Placement>,
    ids: &mut IdAllocator,
) -> Result<Laid, CommandError> {
    new.iter().try_for_each(Placement::check_times)?;
    let holes: Vec<Span> = new.iter().map(|own| (own.start, own.end)).collect();
    let mut laid = clear(song, &holes, ids)?;
    laid.added.extend(new);
    laid.added.sort_by_key(|own| own.start);
    Ok(laid)
}

impl Placement {
    /// `clip` の写しを、`start` から `end` まで、頭から鳴らすもの。起動の設定は写さない。
    pub(crate) fn of(
        clip: &Clip,
        (start, end): (Beats, Beats),
        ids: &mut IdAllocator,
    ) -> Result<Self, CommandError> {
        Ok(Self {
            start,
            end,
            offset: Beats::ZERO,
            fade_in: Beats::ZERO,
            fade_out: Beats::ZERO,
            stem: None,
            clip: Clip {
                launch: ClipLaunchSettings::default(),
                ..clip.replica(ids)?
            },
        })
    }

    /// `span` に置く、この配置の写し。同じところから、同じフェードで鳴らす。分けた片方ではないので、株は継がない。
    pub(crate) fn copied(&self, span: Span, ids: &mut IdAllocator) -> Result<Self, CommandError> {
        Ok(Self {
            offset: self.offset,
            ..Self::of(&self.clip, span, ids)?
        }
        .faded(self.fades()))
    }

    /// この配置の `spans` (始まりの順で、重ならない) だけを残したもの。
    ///
    /// 2 つ以上に分かれるなら、どれも同じ株を持ち、2 つめからのクリップとノートは新しい ID になる。フェードは、切られていない端にだけ残る。
    fn parted(&self, spans: &[Span], ids: &mut IdAllocator) -> Result<Vec<Self>, CommandError> {
        let stem = match spans {
            [_, _, ..] => Some(self.stem.unwrap_or(self.clip.id)),
            _ => self.stem,
        };
        let mut parts = Vec::with_capacity(spans.len());
        for (start, end) in spans {
            let kept = |fade: Beats, stays: bool| if stays { fade } else { Beats::ZERO };
            let fades = Fades {
                rise: kept(self.fade_in, *start == self.start),
                fall: kept(self.fade_out, *end == self.end),
            };
            let own = Self {
                end: *end,
                stem,
                ..self.starting_at(*start)
            }
            .faded(fades);
            parts.push(if parts.is_empty() {
                own
            } else {
                Self {
                    clip: own.clip.offshoot(ids)?,
                    ..own
                }
            });
        }
        Ok(parts)
    }
}

impl Clip {
    /// クリップが回る長さ: [`Clip::length_beats`] にいちばん近い tick で、[`MIN_CLIP_LOOP`] 以上。**回る長さは、ここだけで決める。**
    #[must_use]
    pub fn period(&self) -> Beats {
        period_of(self.length_beats)
    }

    /// クリップの中身の数 ([`MAX_PARTS`])。
    pub(crate) fn parts(&self) -> usize {
        let points = self.envelopes.iter().map(|own| own.points.len());
        let warp = self.audio().and_then(|audio| audio.warp.as_ref());
        self.notes().len() + points.sum::<usize>() + warp.map_or(0, |warp| warp.markers.len())
    }
}

impl Track {
    /// このトラックのクリップすべて: スロットのもの (シーンの順)、続いて曲のもの (始まりの順)。
    ///
    /// **`clips` と `song` のどちらを見るかを、使う側で選ぶ**: 中身と参照を見るものは両方 (これ)、起動するものはスロットだけ (`clips`)。
    pub fn every_clip(&self) -> impl Iterator<Item = &Clip> {
        let slots = self.clips.iter().flatten();
        slots.chain(self.song.iter().map(|own| &own.clip))
    }

    /// 曲の、クリップ `id` の配置。
    #[must_use]
    pub fn placement(&self, id: ClipId) -> Option<&Placement> {
        self.song.iter().find(|own| own.clip.id == id)
    }

    /// 曲の、拍 `beat` で鳴る配置。すき間なら、ない。
    #[must_use]
    pub fn placement_at(&self, beat: Beats) -> Option<&Placement> {
        let next = self.song.partition_point(|own| own.start <= beat);
        let own = self.song.get(next.checked_sub(1)?)?;
        (beat < own.end).then_some(own)
    }
}

impl Project {
    /// 曲の配置の数 (すべてのトラックで)。
    #[must_use]
    pub fn placements(&self) -> usize {
        self.tracks.iter().map(|track| track.song.len()).sum()
    }

    /// クリップの中身の数 ([`MAX_PARTS`])。
    #[must_use]
    pub fn parts(&self) -> usize {
        let clips = self.tracks.iter().flat_map(Track::every_clip);
        let lines = self.song_lines().map(|(_, own)| own.points.len());
        clips.map(Clip::parts).sum::<usize>() + lines.sum::<usize>()
    }

    /// `track` の配置 `placement`。
    pub(crate) fn placed(
        &self,
        track: TrackRef,
        placement: PlacementRef,
    ) -> Result<(&Track, &Placement), CommandError> {
        let own = self.clip_track(track)?;
        let found = match placement {
            PlacementRef::Position(number) => number.checked_sub(1).and_then(|at| own.song.get(at)),
            PlacementRef::Clip { clip } => own.placement(clip),
        };
        let found = found.ok_or(CommandError::NoSuchPlacement { track, placement })?;
        Ok((own, found))
    }

    /// `track` の曲に `new` を置く変更。
    fn laying(
        track: &Track,
        new: Placement,
        ids: &mut IdAllocator,
    ) -> Result<Change, CommandError> {
        let laid = lay(&track.song, vec![new], ids)?;
        Ok(Change::Song {
            track_id: track.id,
            removed: laid.removed,
            added: laid.added,
        })
    }

    /// 配置を、いっぺんに別の場所へ動かす変更。どれも先に外すので、動くものどうしは切り合わない。
    ///
    /// 動くものの中身は、変更に入らない。入るのは、先にない線 (置いていく) と、下になって切られるものだけ。
    pub(crate) fn relocated(
        &self,
        moves: &[(&Placement, SongPlace, SongPlace)],
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let gone: HashSet<ClipId> = moves.iter().map(|(own, ..)| own.clip.id).collect();
        let mut holes: BTreeMap<TrackId, Vec<Span>> = BTreeMap::new();
        let mut changes = Vec::new();
        for (own, from, to) in moves {
            to.check_times()?;
            let on = holes.entry(to.track_id).or_default();
            on.push((to.start, to.end));
            let there = self.track_of(to.track_id);
            let there = there.filter(|_| from.track_id != to.track_id);
            let left = there.into_iter().flat_map(|track| {
                let lines = own.clip.envelopes.iter();
                lines.filter(|line| track.line_value(line.target).is_none())
            });
            changes.extend(left.map(|line| Change::Envelope {
                clip_id: own.clip.id,
                target: line.target,
                before: Some(line.clone()),
                after: None,
            }));
        }
        let mut cut = Vec::new();
        for track in &self.tracks {
            let Some(mut holes) = holes.remove(&track.id) else {
                continue;
            };
            holes.sort_unstable();
            let stay = track.song.iter();
            let stay = stay.filter(|own| !gone.contains(&own.clip.id));
            let laid = clear(stay, &holes, ids)?;
            if !laid.removed.is_empty() {
                cut.push((track.id, laid));
            }
        }
        changes.extend(Laid::changes(cut));
        let places = moves.iter().map(|(own, before, after)| Moved {
            clip_id: own.clip.id,
            before: *before,
            after: *after,
        });
        changes.push(Change::SongMoved {
            moved: places.collect(),
        });
        Ok(changes)
    }

    /// 行 `scene` (0 始まり) のクリップすべての写しを、`start` から同じ長さで置く変更。`length` を省くと、いちばん長いクリップの 1 周を、
    /// 小節に切り上げた長さ。`rests` なら、行にクリップがないトラックの、同じ範囲を空ける。
    ///
    /// クリップのない行は、`length` と `rests` がそろったときだけ、休みとして置ける。
    pub(crate) fn arrange_scene(
        &self,
        scene: usize,
        (start, length): (Beats, Option<Beats>),
        rests: bool,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let row = || {
            let tracks = self.tracks.iter();
            tracks.map(|track| (track, track.clips.get(scene).and_then(Option::as_ref)))
        };
        let longest = row().filter_map(|(_, clip)| clip).map(Clip::period).max();
        if longest.is_none() && !(rests && length.is_some()) {
            return Err(ValueError::EmptyScene.into());
        }
        let length = length.unwrap_or_else(|| {
            let bar = self.meter().at(start).bar().ticks();
            let bars = longest.unwrap_or(Beats::ZERO).ticks().div_ceil(bar);
            Beats::from_ticks(bars.saturating_mul(bar))
        });
        let end = start.saturating_add(length);
        check_range(start, end)?;
        let mut changes: Vec<(TrackId, Laid)> = Vec::new();
        for (track, clip) in row() {
            let laid = match clip {
                Some(clip) => lay(
                    &track.song,
                    vec![Placement::of(clip, (start, end), ids)?],
                    ids,
                )?,
                None if rests => clear(&track.song, &[(start, end)], ids)?,
                None => continue,
            };
            if !(laid.removed.is_empty() && laid.added.is_empty()) {
                changes.push((track.id, laid));
            }
        }
        Ok(Laid::changes(changes))
    }

    /// 配置の写しを `at` (省くと、もとのすぐ後ろ) に置く変更。
    pub(crate) fn arrange_duplicate(
        &self,
        (track, placement): (TrackRef, PlacementRef),
        at: Option<Beats>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        let start = at.unwrap_or(found.end);
        let new = found.copied((start, start.saturating_add(found.length())), ids)?;
        Ok(vec![Self::laying(own, new, ids)?])
    }

    /// 配置の `offset` を替える変更。
    pub(crate) fn arrange_offset(
        &self,
        track: TrackRef,
        placement: PlacementRef,
        offset: Beats,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        let from = found.place(own.id);
        self.relocated(&[(found, from, SongPlace { offset, ..from })], ids)
    }

    /// スロットのクリップ `clip` の写しを、同じトラックの曲の `start` に置く変更。`length` を省くと、クリップ 1 周ぶん。
    pub(crate) fn arrange_add(
        track: &Track,
        clip: &Clip,
        (start, length): (Beats, Option<Beats>),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let length = length.unwrap_or_else(|| clip.period());
        let new = Placement::of(clip, (start, start.saturating_add(length)), ids)?;
        Ok(vec![Self::laying(track, new, ids)?])
    }

    pub(crate) fn arrange_remove(
        &self,
        track: TrackRef,
        placement: PlacementRef,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        Ok(vec![Change::Song {
            track_id: own.id,
            removed: vec![found.clone()],
            added: Vec::new(),
        }])
    }

    /// 配置のクリップを `clip` (ID は同じ) に入れ替える変更。
    pub(crate) fn arrange_replace(
        &self,
        track: TrackRef,
        id: ClipId,
        clip: Clip,
    ) -> Result<Change, CommandError> {
        let (own, found) = self.placed(track, id.into())?;
        Ok(Change::Song {
            track_id: own.id,
            removed: vec![found.clone()],
            added: vec![Placement {
                clip,
                ..found.clone()
            }],
        })
    }

    /// 配置を `start` へ (`to` があれば、そのトラックへ) 動かす変更。先のトラックにない線は、置いていく。
    pub(crate) fn arrange_move(
        &self,
        (track, placement): (TrackRef, PlacementRef),
        start: Beats,
        to: Option<TrackRef>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        let to = to.map_or(Ok(own), |to| {
            self.track_holding(found.clip.content.role(), to)
        })?;
        let from = found.place(own.id);
        let new = SongPlace {
            track_id: to.id,
            start,
            end: start.saturating_add(found.length()),
            ..from
        };
        self.relocated(&[(found, from, new)], ids)
    }

    /// 配置の両端を動かす変更。中身は、曲の上で動かない。フェードは、端についていく。
    pub(crate) fn arrange_trim(
        &self,
        (track, placement): (TrackRef, PlacementRef),
        (start, end): (Beats, Beats),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        let Fades { rise, fall } = found.fades().fitting(between(start, end));
        let new = SongPlace {
            start,
            end,
            offset: found.offset_from(start),
            fade_in: rise,
            fade_out: fall,
            track_id: own.id,
        };
        self.relocated(&[(found, found.place(own.id), new)], ids)
    }

    /// 配置を `at` で 2 つに分ける変更。
    pub(crate) fn arrange_split(
        &self,
        (track, placement): (TrackRef, PlacementRef),
        at: Beats,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        if at <= found.start || at >= found.end {
            return Err(ValueError::Split {
                start: found.start.to_f64(),
                end: found.end.to_f64(),
            }
            .into());
        }
        let parts = found.parted(&[(found.start, at), (at, found.end)], ids)?;
        parts.iter().try_for_each(Placement::check_times)?;
        Ok(vec![Change::Song {
            track_id: own.id,
            removed: vec![found.clone()],
            added: parts,
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Session};

    /// 変更は、消すものが、記録したものと中身まで同じときだけ当たる。断るときは何も変えない。
    #[test]
    fn a_song_is_changed_only_when_what_goes_is_what_was_recorded() {
        let mut session = Session::demo();
        let add = Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: 4.0.into(),
            length: None,
        };
        session.dispatch(&add).expect("add");
        let mut project = session.project().clone();
        let track = project.tracks[0].id;
        let recorded = project.tracks[0].song.clone();
        let mut other = recorded.clone();
        other[0].clip.name = "other".to_owned();
        let before = project.clone();
        for wrong in [&other[..], &[other[0].clone(), recorded[0].clone()]] {
            assert!(put_song(&mut project, track, wrong, &[]).is_err());
            assert_eq!(project, before);
        }
        put_song(&mut project, track, &recorded, &[]).expect("the recorded one");
        assert_eq!(project.placements(), 0);
    }
}
