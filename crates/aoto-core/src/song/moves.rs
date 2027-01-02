//! 配置を、中身はそのままで動かす ([`Change::SongMoved`] の適用)。
//!
//! つまんで端を動かすと、1 つの段が何百回も当たる。だから、並びの順が変わらない動き (端を切る・少しずらす・`offset` やフェードを替える) は、
//! 動くものと、その両隣だけを見て、その場で書き換える ([`in_place`])。そうと言い切れないものは、どれも曲を組み直し、断る理由も
//! そこでだけ決める ([`rebuilt`])。

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::change::broken;
use crate::command::CommandError;
use crate::fades::is_zero;
use crate::ids::{ClipId, TrackId};
use crate::project::{Project, Track};
use crate::song::{check_spans, in_beats, Placement, Span};
use crate::time::Beats;

#[cfg(doc)]
use crate::change::Change;

#[cfg(test)]
thread_local! {
    /// 見た配置の数。
    static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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

/// 動かすもの 1 つ: クリップと、前の場所と、後の場所。
type Move = (ClipId, SongPlace, SongPlace);

/// いまの居場所: トラックの番号と、その曲の中の番号 (どちらも 0 始まり)。
type Seat = (usize, usize);

/// 曲の配置を、いっぺんに動かす: `moves` のクリップを、どれも前の場所から外してから、後の場所に置く。[`Change::SongMoved`] の適用。
///
/// 確かめることをすべて済ませてから書き換えるので、断るときは何も変わらない。
pub(crate) fn move_in_song(project: &mut Project, moves: &[Move]) -> Result<(), CommandError> {
    let seated = seated(project, moves);
    if let Some(seated) = &seated {
        if in_place(project, seated) {
            return Ok(());
        }
    }
    // どれも記録した場所にいるなら、関わるトラックだけを見ればよい。いなければ、全部を見て、何が違うかを言う。
    let near = seated.map(|_| {
        let ends = moves.iter().flat_map(|(_, from, to)| [from, to]);
        ends.map(|place| place.track_id).collect()
    });
    rebuilt(project, moves, near.as_ref())
}

/// 動くものの居場所と後の場所を、曲の並びの順に。記録した場所にいないものか、2 度動くものがあれば、`None`。
fn seated(project: &Project, moves: &[Move]) -> Option<Vec<(Seat, SongPlace)>> {
    let mut seated = Vec::with_capacity(moves.len());
    for (id, from, to) in moves {
        let on = project
            .tracks
            .iter()
            .position(|own| own.id == from.track_id)?;
        let song = &project.tracks.get(on)?.song;
        let at = song.partition_point(|own| {
            look(1);
            own.start < from.start
        });
        let own = song.get(at)?;
        if own.clip.id != *id || own.place(from.track_id) != *from {
            return None;
        }
        seated.push(((on, at), *to));
    }
    seated.sort_unstable_by_key(|(seat, _)| *seat);
    let twice = seated.windows(2).any(|pair| match pair {
        [(one, _), (next, _)] => one == next,
        _ => false,
    });
    (!twice).then_some(seated)
}

/// 並びの順が変わらないなら、その場で書き換えて真。変わるか、置けないものがあれば、何も変えずに偽。
fn in_place(project: &mut Project, seated: &[(Seat, SongPlace)]) -> bool {
    let fits = (0..seated.len()).all(|index| fits_in_place(project, seated, index).is_some());
    if fits {
        for ((on, at), to) in seated {
            let song = project.tracks.get_mut(*on).map(|track| &mut track.song);
            if let Some(own) = song.and_then(|song| song.get_mut(*at)) {
                own.put(to);
            }
        }
    }
    fits
}

/// `index` 番めに動くものが、いまの並びの順のまま、両隣と重ならずに置けるか。隣も動くなら、その後の場所と比べる。
fn fits_in_place(project: &Project, seated: &[(Seat, SongPlace)], index: usize) -> Option<()> {
    let ((on, at), to) = seated.get(index)?;
    let track = project.tracks.get(*on)?;
    let own = track.song.get(*at)?;
    look(3);
    let same_track = to.track_id == track.id;
    (same_track && to.check_times().is_ok()).then_some(())?;
    own.check_on(track).ok()?;
    own.check_fades(to.fades()).ok()?;
    if let Some(before) = at.checked_sub(1) {
        let moving = index.checked_sub(1).and_then(|last| seated.get(last));
        let end = match moving.filter(|(seat, _)| *seat == (*on, before)) {
            Some((_, place)) => place.end,
            None => track.song.get(before)?.end,
        };
        (end <= to.start).then_some(())?;
    }
    // 後ろの隣も動くなら、そちらの番に、こちらの後の場所と比べる。
    let after = at + 1;
    let moving = seated.get(index + 1);
    if moving.is_none_or(|(seat, _)| *seat != (*on, after)) {
        let clear = track
            .song
            .get(after)
            .is_none_or(|next| to.end <= next.start);
        clear.then_some(())?;
    }
    Some(())
}

/// 曲を組み直して動かす。`near` があれば、見るのはそのトラックだけ。
fn rebuilt(
    project: &mut Project,
    moves: &[Move],
    near: Option<&BTreeSet<TrackId>>,
) -> Result<(), CommandError> {
    let near = |track: &Track| near.is_none_or(|near| near.contains(&track.id));
    let bound: HashMap<ClipId, SongPlace> = moves.iter().map(|(id, _, to)| (*id, *to)).collect();
    let from: HashMap<ClipId, SongPlace> = moves.iter().map(|(id, at, _)| (*id, *at)).collect();
    if bound.len() != moves.len() {
        return Err(broken("one placement moves twice at once".to_owned()));
    }
    let mut spans: BTreeMap<TrackId, Vec<Span>> = BTreeMap::new();
    let mut found = 0;
    for track in project.tracks.iter().filter(|track| near(track)) {
        look(track.song.len());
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
    for track in project.tracks.iter_mut().filter(|track| near(track)) {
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
                Some(to) => {
                    let mut own = own;
                    own.put(to);
                    out.entry(to.track_id).or_default().push(own);
                }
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

impl Placement {
    /// 中身はそのままで、`to` に置く (トラックは、置く側が選ぶ)。
    const fn put(&mut self, to: &SongPlace) {
        self.start = to.start;
        self.end = to.end;
        self.offset = to.offset;
        self.fade_in = to.fade_in;
        self.fade_out = to.fade_out;
    }
}

/// 配置を `count` 個見た。数えるのは、テストだけ。
#[cfg(test)]
pub(super) fn look(count: usize) {
    LOOKED.with(|looked| looked.set(looked.get() + count));
}

#[cfg(not(test))]
pub(super) const fn look(_count: usize) {}
