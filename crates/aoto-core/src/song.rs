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

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::history::{broken, check_clip_asset, track_by_id, Change};
use crate::ids::{ClipId, IdAllocator, PlacementRef, TrackId, TrackRef};
use crate::launch::ClipLaunchSettings;
use crate::project::{check_clip, Clip, Project, Track};
use crate::time::{Beats, MIN_CLIP_LOOP, TICKS_PER_BEAT};
use crate::transport::MAX_SONG_BEATS;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
        return Err(CommandError::InvalidValue(format!(
            "a placement must lie between 0 and {MAX_SONG_BEATS} beats"
        )));
    }
    if between(start, end) < MIN_PLACEMENT {
        return Err(CommandError::InvalidValue(format!(
            "a placement must be at least {} beats long",
            MIN_PLACEMENT.to_f64()
        )));
    }
    Ok(())
}

impl Placement {
    /// 長さ。
    #[must_use]
    pub const fn length(&self) -> Beats {
        between(self.start, self.end)
    }

    /// 始まりを `start` に動かしたもの。中身は、曲の上で動かない。左へ延ばして `offset` が足りなければ、足りるまで周を足す。
    fn starting_at(&self, start: Beats) -> Self {
        let offset = match self.start.checked_sub(start) {
            None => self.offset.saturating_add(between(self.start, start)),
            Some(more) => self.offset.checked_sub(more).unwrap_or_else(|| {
                let short = between(self.offset, more).ticks();
                let period = self.clip.period().ticks();
                Beats::from_ticks(short.div_ceil(period).saturating_mul(period) - short)
            }),
        };
        Self {
            start,
            offset,
            ..self.clone()
        }
    }

    /// 位置と長さと `offset` が、範囲に収まっているか。
    fn check_times(&self) -> Result<(), CommandError> {
        check_range(self.start, self.end)?;
        if self.offset > Beats::whole(MAX_OFFSET_BEATS) {
            return Err(CommandError::InvalidValue(format!(
                "a placement can start at most {MAX_OFFSET_BEATS} beats into its clip"
            )));
        }
        Ok(())
    }

    /// この 1 つが、`track` に置けるものか (ほかの配置との重なりと、アセットがあるかは見ない)。
    pub(crate) fn check(&self, track: &Track) -> Result<(), String> {
        let text = |error: CommandError| error.to_string();
        self.check_times().map_err(text)?;
        check_clip(&self.clip).map_err(text)?;
        if !track.role.holds(&self.clip.content) {
            return Err(format!("this kind of clip cannot be on a {}", track.role));
        }
        if self.clip.launch != ClipLaunchSettings::default() {
            return Err("a clip in the song has no launch settings".to_owned());
        }
        let mut targets = self.clip.envelopes.iter().map(|own| own.target);
        match targets.find(|target| track.stored(*target).is_none()) {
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
    let mut end = Beats::ZERO;
    for (number, own) in (1..).zip(song) {
        if own.start < end {
            return Err((
                number,
                "it starts before the placement in front of it ends".to_owned(),
            ));
        }
        end = own.end;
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
        return Err(CommandError::InvalidValue(format!(
            "a project holds at most {MAX_PLACEMENTS} placements in its song, and this would make {count}"
        )));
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

/// トラック 1 本の曲の、変わった配置だけ。どちらも始まりの順。
#[derive(Debug, Default)]
struct Laid {
    removed: Vec<Placement>,
    added: Vec<Placement>,
}

/// 下にあって切られる配置 1 つの、残るところ: 新しい始まりと終わり。
type Rest = (Beats, Beats);

/// `song` の `from` から `to` までを空ける。`own` があれば、その配置は丸ごと消す。
///
/// 残りが 1 つなら、クリップもノートも、もとの ID のまま。2 つに分かれるなら、左が ID を受け継ぎ、右には新しい ID を振る。
fn clear(
    song: &[Placement],
    own: Option<ClipId>,
    (from, to): (Beats, Beats),
    ids: &mut IdAllocator,
) -> Result<Laid, CommandError> {
    let mut cut: Vec<(&Placement, Vec<Rest>)> = Vec::new();
    for under in song {
        if Some(under.clip.id) == own {
            cut.push((under, Vec::new()));
        } else if under.start < to && from < under.end {
            let rests = [(under.start, from), (to, under.end)];
            let long = |(from, to): &Rest| *from < *to && between(*from, *to) >= MIN_PLACEMENT;
            cut.push((under, rests.into_iter().filter(long).collect()));
        }
    }
    let mut laid = Laid::default();
    for (under, rests) in cut {
        laid.added.extend(match rests.as_slice() {
            [(_, end), (start, _)] => under.divided(*end, *start, ids)?.to_vec(),
            [(start, end)] => vec![Placement {
                end: *end,
                ..under.starting_at(*start)
            }],
            _ => Vec::new(),
        });
        laid.removed.push(under.clone());
    }
    laid.added.iter().try_for_each(Placement::check_times)?;
    Ok(laid)
}

/// `song` の上に `new` を置く。`own` は、`new` のもと (動かす・縮める配置) で、`new` に替わる。
///
/// 下のものは、`new` の範囲だけなくなる ([`clear`])。数の上限は、当てるとき ([`put_song`]) に、置いたあとの姿で見る。
fn lay(
    song: &[Placement],
    own: Option<ClipId>,
    new: Placement,
    ids: &mut IdAllocator,
) -> Result<Laid, CommandError> {
    new.check_times()?;
    let mut laid = clear(song, own, (new.start, new.end), ids)?;
    let at = laid.added.partition_point(|other| other.start < new.start);
    laid.added.insert(at, new);
    Ok(laid)
}

impl Placement {
    /// `clip` の写しを、`start` から `end` まで、頭から鳴らすもの。起動の設定は写さない。
    fn of(
        clip: &Clip,
        start: Beats,
        end: Beats,
        ids: &mut IdAllocator,
    ) -> Result<Self, CommandError> {
        Ok(Self {
            start,
            end,
            offset: Beats::ZERO,
            stem: None,
            clip: Clip {
                launch: ClipLaunchSettings::default(),
                ..clip.replica(ids)?
            },
        })
    }

    /// `end` までの左と、`start` からの右。同じ株を持ち、右のクリップとノートは新しい ID になる。
    fn divided(
        &self,
        end: Beats,
        start: Beats,
        ids: &mut IdAllocator,
    ) -> Result<[Self; 2], CommandError> {
        let stem = Some(self.stem.unwrap_or(self.clip.id));
        let right = self.starting_at(start);
        Ok([
            Self {
                end,
                stem,
                ..self.clone()
            },
            Self {
                stem,
                clip: right.clip.replica(ids)?,
                ..right
            },
        ])
    }
}

/// まとめて実行した段のうち、曲が初めて変わるところから後ろ。段が覚える曲の変更を、前と後の違いだけにする。
///
/// 1 つずつの変更を並べたままにすると、途中で動いただけの配置が、動くたびに中身ごと残り、小さな曲でもファイルに入らなくなる。
#[derive(Debug)]
pub(crate) struct Window {
    /// ここから後ろの変更が対象。
    from: usize,
    /// 始まりでの、トラックごとの曲。
    before: Vec<(TrackId, Vec<Placement>)>,
}

/// ID が `ids` にある配置と、そのトラック。
fn located<'a>(
    songs: impl Iterator<Item = (TrackId, &'a [Placement])>,
    ids: &BTreeSet<ClipId>,
) -> BTreeMap<ClipId, (TrackId, &'a Placement)> {
    let all = songs.flat_map(|(track, song)| song.iter().map(move |own| (track, own)));
    let own = all.filter(|(_, own)| ids.contains(&own.clip.id));
    own.map(|(track, own)| (own.clip.id, (track, own)))
        .collect()
}

/// `from` にあって、`to` に同じ姿ではいないものを、トラックごとに (曲の並びの順で)。
fn missing<'a>(
    songs: impl Iterator<Item = (TrackId, &'a [Placement])>,
    from: &BTreeMap<ClipId, (TrackId, &Placement)>,
    to: &BTreeMap<ClipId, (TrackId, &Placement)>,
) -> Vec<(TrackId, Vec<Placement>)> {
    let gone = |own: &&Placement| {
        let id = own.clip.id;
        from.contains_key(&id) && from.get(&id) != to.get(&id)
    };
    songs
        .map(|(track, song)| (track, song.iter().filter(gone).cloned().collect::<Vec<_>>()))
        .filter(|(_, song)| !song.is_empty())
        .collect()
}

impl Window {
    pub(crate) fn open(project: &Project, from: usize) -> Self {
        let tracks = project.tracks.iter();
        Self {
            from,
            before: tracks.map(|own| (own.id, own.song.clone())).collect(),
        }
    }

    /// `changes` を当て終えた `project` と、始まりとの違いにした、同じ働きの変更。
    ///
    /// 曲の変更に出てきた配置は、先に消し、ほかの変更を当て、最後に置く。消すのはいつでもでき、置く先 (トラック、デバイス、アセット) は最後には
    /// そろっている。その配置の中身を直した変更は、置く姿に入っているので要らない。
    pub(crate) fn close(self, mut changes: Vec<Change>, project: &Project) -> Vec<Change> {
        let mut inside = changes.split_off(self.from.min(changes.len()));
        let songs = inside.iter().filter_map(|change| match change {
            Change::Song { removed, added, .. } => Some(removed.iter().chain(added)),
            _ => None,
        });
        let moved: BTreeSet<ClipId> = songs.flatten().map(|own| own.clip.id).collect();
        inside.retain(|change| {
            let edited = change.edits_in_the_song();
            !matches!(change, Change::Song { .. })
                && edited.is_none_or(|clip| !moved.contains(&clip))
        });
        for change in &mut inside {
            // 消えたトラックも現れたトラックも、覚えるのは動かなかった配置だけ。動いたものは、前に消し、後で置く。
            if let Change::TrackRemoved { value, .. } | Change::TrackAdded { value, .. } = change {
                value.song.retain(|own| !moved.contains(&own.clip.id));
            }
        }
        let old = || {
            self.before
                .iter()
                .map(|(track, song)| (*track, song.as_slice()))
        };
        let new = || {
            project
                .tracks
                .iter()
                .map(|own| (own.id, own.song.as_slice()))
        };
        let (before, after) = (located(old(), &moved), located(new(), &moved));
        let removed = missing(old(), &before, &after);
        let added = missing(new(), &after, &before);
        let song =
            |track_id: TrackId, removed: Vec<Placement>, added: Vec<Placement>| Change::Song {
                track_id,
                removed,
                added,
            };
        match (removed.as_slice(), added.as_slice()) {
            // 1 本の曲だけなら、1 つの変更に。
            ([(from, gone)], [(to, new)]) if from == to && inside.is_empty() => {
                changes.push(song(*from, gone.clone(), new.clone()));
            }
            _ => {
                let gone = removed.into_iter();
                changes.extend(gone.map(|(track, own)| song(track, own, Vec::new())));
                changes.append(&mut inside);
                let new = added.into_iter();
                changes.extend(new.map(|(track, own)| song(track, Vec::new(), own)));
            }
        }
        changes
    }
}

impl Clip {
    /// クリップが回る長さ: [`Clip::length_beats`] にいちばん近い tick で、[`MIN_CLIP_LOOP`] 以上。**回る長さは、ここだけで決める。**
    #[must_use]
    pub fn period(&self) -> Beats {
        period_of(self.length_beats)
    }

    /// クリップの中身の数 ([`MAX_PARTS`])。
    fn parts(&self) -> usize {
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
}

impl Project {
    /// 曲の配置の数 (すべてのトラックで)。
    #[must_use]
    pub fn placements(&self) -> usize {
        self.tracks.iter().map(|track| track.song.len()).sum()
    }

    /// クリップの中身の数 ([`MAX_PARTS`])。
    pub(crate) fn parts(&self) -> usize {
        let clips = self.tracks.iter().flat_map(Track::every_clip);
        clips.map(Clip::parts).sum()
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

    /// `track` の曲に `new` を置く変更。`own` は [`lay`] と同じ。
    fn laying(
        track: &Track,
        own: Option<ClipId>,
        new: Placement,
        ids: &mut IdAllocator,
    ) -> Result<Change, CommandError> {
        let laid = lay(&track.song, own, new, ids)?;
        Ok(Change::Song {
            track_id: track.id,
            removed: laid.removed,
            added: laid.added,
        })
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
            return Err(CommandError::InvalidValue(
                "the scene has no clips: give both --length and --rests to put it into the song as a rest".to_owned(),
            ));
        }
        let length = length.unwrap_or_else(|| {
            let bar = self.transport.time_signature.bar().ticks();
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
                    None,
                    Placement::of(clip, start, end, ids)?,
                    ids,
                )?,
                None if rests => clear(&track.song, None, (start, end), ids)?,
                None => continue,
            };
            if !(laid.removed.is_empty() && laid.added.is_empty()) {
                changes.push((track.id, laid));
            }
        }
        // 数の上限は、変更を 1 つ当てるたびに見る。減るトラックから当てれば、途中の数は、前と後の多いほうを超えない (取り消すときも)。
        changes.sort_by_key(|(_, laid)| laid.added.len() > laid.removed.len());
        let changes = changes.into_iter().map(|(track_id, laid)| Change::Song {
            track_id,
            removed: laid.removed,
            added: laid.added,
        });
        Ok(changes.collect())
    }

    /// 配置の写しを `at` (省くと、もとのすぐ後ろ) に置く変更。分けた片方ではないので、株は継がない。
    pub(crate) fn arrange_duplicate(
        &self,
        (track, placement): (TrackRef, PlacementRef),
        at: Option<Beats>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        let start = at.unwrap_or(found.end);
        let new = Placement {
            offset: found.offset,
            ..Placement::of(
                &found.clip,
                start,
                start.saturating_add(found.length()),
                ids,
            )?
        };
        Ok(vec![Self::laying(own, None, new, ids)?])
    }

    /// 配置の `offset` を替える変更。
    pub(crate) fn arrange_offset(
        &self,
        track: TrackRef,
        placement: PlacementRef,
        offset: Beats,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        let new = Placement {
            offset,
            ..found.clone()
        };
        new.check_times()?;
        Ok(vec![Change::Song {
            track_id: own.id,
            removed: vec![found.clone()],
            added: vec![new],
        }])
    }

    /// スロットのクリップ `clip` の写しを、同じトラックの曲の `start` に置く変更。`length` を省くと、クリップ 1 周ぶん。
    pub(crate) fn arrange_add(
        track: &Track,
        clip: &Clip,
        (start, length): (Beats, Option<Beats>),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let length = length.unwrap_or_else(|| clip.period());
        let new = Placement::of(clip, start, start.saturating_add(length), ids)?;
        Ok(vec![Self::laying(track, None, new, ids)?])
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
        let moved = Placement {
            start,
            end: start.saturating_add(found.length()),
            ..found.clone()
        };
        let to = to.map_or(Ok(own), |to| {
            self.track_holding(found.clip.content.role(), to)
        })?;
        if to.id == own.id {
            let change = Self::laying(own, Some(found.clip.id), moved, ids)?;
            return Ok(vec![change]);
        }
        let moved = Placement {
            clip: Clip {
                envelopes: to.fitting(&found.clip),
                ..moved.clip
            },
            ..moved
        };
        Ok(vec![
            Change::Song {
                track_id: own.id,
                removed: vec![found.clone()],
                added: Vec::new(),
            },
            Self::laying(to, None, moved, ids)?,
        ])
    }

    /// 配置の両端を動かす変更。中身は、曲の上で動かない。
    pub(crate) fn arrange_trim(
        &self,
        (track, placement): (TrackRef, PlacementRef),
        (start, end): (Beats, Beats),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        let new = Placement {
            end,
            ..found.starting_at(start)
        };
        Ok(vec![Self::laying(own, Some(found.clip.id), new, ids)?])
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
            return Err(CommandError::InvalidValue(format!(
                "a split must be inside the placement ({} to {} beats)",
                found.start.to_f64(),
                found.end.to_f64()
            )));
        }
        let parts = found.divided(at, at, ids)?;
        parts.iter().try_for_each(Placement::check_times)?;
        Ok(vec![Change::Song {
            track_id: own.id,
            removed: vec![found.clone()],
            added: parts.into(),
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
