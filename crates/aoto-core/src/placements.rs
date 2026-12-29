//! 曲の、いくつもの配置をまとめて直す: 動かす・写す・消す。
//!
//! # 選んだものどうしは、切り合わない
//!
//! どれも同じ拍とトラックの差だけずれるので、間隔は変わらない。先に全部を曲から外し、行き先を 1 度に空けて置くから、動く途中の姿もない
//! (`arrange-move` を並べて同じことをするには、進む向きの先にあるものから当てなければならない)。切られるのは、選んでいないものだけ。
//! 写しは、もとを残して置くので、選んだものの端から端までより短くずらせば、もとも切る ([`crate::Command::ArrangeDuplicate`] と同じ)。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{ClipId, IdAllocator, InvalidSelector, PlacementRef, Ref, TrackId};
use crate::project::{Clip, Project, Track};
use crate::song::{lay, Laid, Placement, SongPlace};
use crate::time::Beats;

/// 曲の、いくつもの配置の指し方: 中のクリップの ID の並び、またはすべて。
///
/// JSON では `[{"clip": 17}]` か `"all"`、CLI では `clip:17,clip:21` か `all`。ID は文書に 1 つなので、トラックは書かない。
/// 始まりの順の番号は、トラックの中でしか決まらないので、書けない。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, as = "PlacementsForm"))]
pub enum PlacementsRef {
    All,
    These(Vec<ClipId>),
}

/// [`PlacementsRef`] の、JSON での形。
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    untagged,
    expecting = "a list of placements ({\"clip\": <n>}), or \"all\""
)]
enum PlacementsForm {
    All(#[cfg_attr(feature = "ts", ts(type = "\"all\""))] AllWord),
    These(#[cfg_attr(feature = "ts", ts(inline))] Vec<Named>),
}

#[derive(Serialize, Deserialize)]
enum AllWord {
    #[serde(rename = "all")]
    All,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
struct Named {
    clip: ClipId,
}

impl<'de> Deserialize<'de> for PlacementsRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match PlacementsForm::deserialize(deserializer)? {
            PlacementsForm::All(AllWord::All) => Self::All,
            PlacementsForm::These(own) => {
                Self::These(own.into_iter().map(|Named { clip }| clip).collect())
            }
        })
    }
}

impl Serialize for PlacementsRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let form = match self {
            Self::All => PlacementsForm::All(AllWord::All),
            Self::These(own) => {
                PlacementsForm::These(own.iter().map(|clip| Named { clip: *clip }).collect())
            }
        };
        form.serialize(serializer)
    }
}

impl fmt::Display for PlacementsRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => f.write_str("all"),
            Self::These(own) => {
                let words = own.iter().map(|clip| PlacementRef::from(*clip).to_string());
                f.write_str(&words.collect::<Vec<_>>().join(","))
            }
        }
    }
}

impl FromStr for PlacementsRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "all" {
            return Ok(Self::All);
        }
        if text.is_empty() {
            return Ok(Self::These(Vec::new())); // 書けるが、実行すると断られる ([`CommandError::NoPlacementsNamed`])。
        }
        let forms = "placements as clip:<n> separated by commas, or all";
        let own = text.split(',').map(|word| {
            let Ok(PlacementRef::Clip { clip }) = word.parse() else {
                return Err(InvalidSelector::expected(forms, text));
            };
            Ok(clip)
        });
        own.collect::<Result<_, _>>().map(Self::These)
    }
}

/// どれだけずらすか: 拍と、クリップを置けるトラックだけを数えた差。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shift {
    pub(crate) beats: f64,
    pub(crate) tracks: i32,
}

impl Shift {
    /// `own` を曲の上でずらした始まりと終わり。曲の頭より前なら断る (終わりの上限は、置くときに見る)。
    fn moved(self, own: &Placement) -> Result<(Beats, Beats), CommandError> {
        let by = Beats::from_f64(self.beats.abs())
            .map_err(|error| CommandError::InvalidValue(error.to_string()))?;
        let start = if self.beats < 0.0 {
            own.start.checked_sub(by)
        } else {
            Some(own.start.saturating_add(by))
        };
        let start = start.ok_or_else(|| {
            let from = own.start.to_f64();
            misfit(
                own,
                &format!(
                    "it starts at beat {from}, so it cannot go {} beats earlier",
                    by.to_f64()
                ),
            )
        })?;
        Ok((start, start.saturating_add(own.length())))
    }
}

fn misfit(own: &Placement, why: &str) -> CommandError {
    CommandError::InvalidValue(format!(
        "placement {}: {why}",
        PlacementRef::from(own.clip.id)
    ))
}

/// クリップを置けるトラックの中での位置と、選んだ配置。
type Chosen<'a> = Vec<(usize, &'a Placement)>;

impl Project {
    /// クリップを置けるトラック。曲の画面の行と同じ並び。
    fn rows(&self) -> Vec<&Track> {
        let rows = self.tracks.iter();
        rows.filter(|track| track.role.has_clips()).collect()
    }

    /// `named` が指す配置を、トラックの順、始まりの順に。1 つでもなければ、全体を断る。
    fn chosen(&self, named: &PlacementsRef) -> Result<Chosen<'_>, CommandError> {
        let rows = self.rows();
        let every = rows.iter().zip(0..);
        let every = every.flat_map(|(track, row)| track.song.iter().map(move |own| (row, own)));
        let named = match named {
            PlacementsRef::All => {
                let every: Chosen<'_> = every.collect();
                return if every.is_empty() {
                    Err(CommandError::EmptySong)
                } else {
                    Ok(every)
                };
            }
            PlacementsRef::These(named) if named.is_empty() => {
                return Err(CommandError::NoPlacementsNamed);
            }
            PlacementsRef::These(named) => named,
        };
        let mut wanted = HashSet::with_capacity(named.len());
        if let Some(twice) = named.iter().find(|clip| !wanted.insert(**clip)) {
            return Err(CommandError::PlacementNamedTwice((*twice).into()));
        }
        let found: Chosen<'_> = every
            .filter(|(_, own)| wanted.remove(&own.clip.id))
            .collect();
        match named.iter().find(|clip| wanted.contains(clip)) {
            Some(missing) => Err(CommandError::NotInTheSong((*missing).into())),
            None => Ok(found),
        }
    }

    /// 選んだものそれぞれと、その行き先のトラック。
    fn bound<'a>(
        &'a self,
        named: &PlacementsRef,
        tracks: i32,
    ) -> Result<Vec<(&'a Placement, &'a Track)>, CommandError> {
        let rows = self.rows();
        let by = isize::try_from(tracks).unwrap_or(isize::MAX);
        let chosen = self.chosen(named)?.into_iter();
        let bound = chosen.map(|(row, own)| {
            let to = row.checked_add_signed(by).and_then(|row| rows.get(row));
            let to = to.ok_or_else(|| misfit(own, "there is no track that far to put it on"))?;
            self.track_holding(own.clip.content.role(), Ref::Id { id: to.id })?;
            Ok((own, *to))
        });
        bound.collect()
    }

    /// 曲の配置それぞれの、いるトラック。
    fn homes(&self) -> HashMap<ClipId, &Track> {
        let tracks = self.tracks.iter();
        tracks
            .flat_map(|track| track.song.iter().map(move |own| (own.clip.id, track)))
            .collect()
    }

    /// 別のトラックへずらすなら、クリップと、もとのトラックと、行き先。持っていけない線を言うため。断られる頼みなら、空。
    pub(crate) fn carried(
        &self,
        named: &PlacementsRef,
        tracks: i32,
    ) -> Vec<(&Track, &Clip, &Track)> {
        if tracks == 0 {
            return Vec::new();
        }
        let home = self.homes();
        let bound = self.bound(named, tracks).unwrap_or_default().into_iter();
        bound
            .filter_map(|(own, to)| Some((*home.get(&own.clip.id)?, &own.clip, to)))
            .collect()
    }

    /// 選んだ配置を、`shift` だけ動かす変更。
    pub(crate) fn placements_moved(
        &self,
        named: &PlacementsRef,
        shift: Shift,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let home = self.homes();
        let bound = self.bound(named, shift.tracks)?.into_iter();
        let moves = bound.filter_map(|(own, to)| Some((own, home.get(&own.clip.id)?, to)));
        let moves = moves.map(|(own, track, to)| {
            let (start, end) = shift.moved(own)?;
            let from = own.place(track.id);
            let to = SongPlace {
                track_id: to.id,
                start,
                end,
                ..from
            };
            Ok((own, from, to))
        });
        self.relocated(&moves.collect::<Result<Vec<_>, CommandError>>()?, ids)
    }

    /// 選んだ配置の写しを、`shift` だけずらして置く変更。株は継がない。
    pub(crate) fn placements_copied(
        &self,
        named: &PlacementsRef,
        shift: Shift,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let mut new: BTreeMap<TrackId, Vec<Placement>> = BTreeMap::new();
        for (own, to) in self.bound(named, shift.tracks)? {
            let copy = Placement {
                offset: own.offset,
                ..Placement::of(&own.clip, shift.moved(own)?, ids)?
            };
            new.entry(to.id).or_default().push(fitted(copy, to));
        }
        self.relaid(&HashSet::new(), new, ids)
    }

    /// 選んだ配置を消す変更。
    pub(crate) fn placements_removed(
        &self,
        named: &PlacementsRef,
    ) -> Result<Vec<Change>, CommandError> {
        let chosen = self.chosen(named)?;
        Ok(self.without(&chosen.iter().map(|(_, own)| own.clip.id).collect()))
    }

    /// 曲から `gone` を外す変更。トラックごとに 1 つ。
    fn without(&self, gone: &HashSet<ClipId>) -> Vec<Change> {
        let tracks = self.tracks.iter().filter_map(|track| {
            let own = track.song.iter();
            let removed: Vec<_> = own
                .filter(|own| gone.contains(&own.clip.id))
                .cloned()
                .collect();
            (!removed.is_empty()).then(|| Change::Song {
                track_id: track.id,
                removed,
                added: Vec::new(),
            })
        });
        tracks.collect()
    }

    /// 曲から `gone` を外してから、トラックごとの `new` (始まりの順で、重ならない) を置く変更。
    fn relaid(
        &self,
        gone: &HashSet<ClipId>,
        mut new: BTreeMap<TrackId, Vec<Placement>>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let mut changes = self.without(gone);
        let mut over = Vec::new();
        for track in &self.tracks {
            if let Some(new) = new.remove(&track.id) {
                let stay = track.song.iter();
                let stay = stay.filter(|own| !gone.contains(&own.clip.id));
                over.push((track.id, lay(stay, new, ids)?));
            }
        }
        changes.extend(Laid::changes(over));
        Ok(changes)
    }
}

/// `own` を、トラック `to` に置けるもの。先にない線は、置いていく。
fn fitted(own: Placement, to: &Track) -> Placement {
    Placement {
        clip: Clip {
            envelopes: to.fitting(&own.clip),
            ..own.clip
        },
        ..own
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placements_are_written_the_same_way_in_words_and_in_json() {
        let these = |own: &[u64]| {
            PlacementsRef::These(own.iter().map(|id| ClipId::from_number(*id)).collect())
        };
        for (own, words, json) in [
            (PlacementsRef::All, "all", r#""all""#),
            (these(&[]), "", "[]"),
            (
                these(&[17, 21]),
                "clip:17,clip:21",
                r#"[{"clip":17},{"clip":21}]"#,
            ),
        ] {
            assert_eq!(own.to_string(), words);
            assert_eq!(words.parse::<PlacementsRef>().expect(words), own);
            assert_eq!(serde_json::to_string(&own).expect("json"), json);
            assert_eq!(
                serde_json::from_str::<PlacementsRef>(json).expect(json),
                own
            );
        }
        // 番号は、どのトラックのものか決まらないので、読まない。
        for words in ["1", "clip:17,2", "clip:17,", "id:17", "All"] {
            words.parse::<PlacementsRef>().expect_err(words);
        }
        for json in [
            "[17]",
            r#"[{"id":17}]"#,
            r#"[{"clip":17,"track":1}]"#,
            "null",
            r#""every""#,
        ] {
            serde_json::from_str::<PlacementsRef>(json).expect_err(json);
        }
    }
}
