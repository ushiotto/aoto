//! 演奏したものを曲に並べる ([`Session::perform`])。
//!
//! 何をどこに並べるかは、アプリの側が、エンジンの印から決めて渡す。ここは、それを Undo 1 段の編集にする。
//!
//! - クリップは、ID で指し、並べるときの中身を写す (録っているあいだに、ほかのトラックへ動かしていても)。もう消えていたら、渡された写し ([`PerformedClip::kept`]) を使う。
//! - 演奏した範囲にあった配置は切られる。1/16 拍 ([`MIN_PLACEMENT`]) より短く鳴っただけのものは置けないので、そこは空く。
//! - 録っているあいだに消えたトラックのものは、並べるところがない。

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::history::check_clip_asset;
use crate::history::Change;
use crate::ids::IdAllocator;
use crate::project::{Clip, Project, Track};
use crate::song::{clear, in_beats, Laid, Placement, MAX_PARTS, MAX_PLACEMENTS, MIN_PLACEMENT};
use crate::time::Beats;
use crate::{ClipId, TrackId};

/// トラック 1 本に並べるもの。始まりの順で、重ならない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Performed {
    pub track: TrackId,
    pub stretches: Vec<PerformedStretch>,
}

/// 曲の `[start, end)`。`clip` がなければ、空ける。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerformedStretch {
    #[serde(with = "in_beats")]
    pub start: Beats,
    #[serde(with = "in_beats")]
    pub end: Beats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<PerformedClip>,
}

/// 鳴っていたクリップ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerformedClip {
    /// 同じトラックのスロットのクリップ。
    pub id: ClipId,
    /// 区間の始まりで、クリップの頭からどれだけ進んでいるか。
    #[serde(with = "in_beats")]
    pub offset: Beats,
    /// `id` のクリップがもうないときに使う、鳴っていたときの写し。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Box<Clip>>,
}

/// 並べた結果。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Laying {
    /// 置いた配置の数。
    pub placed: usize,
    /// そのうち、消えていたクリップを写しから置いたもの。
    pub from_copies: usize,
    /// 置けなかった区間: 短すぎるもの、トラック・クリップ・音がもうないもの。
    pub left_out: usize,
}

impl Project {
    /// `performed` を並べた結果。文書は変えない。
    ///
    /// # Errors
    ///
    /// [`Session::perform`](crate::Session::perform) が、並べる前に断るとき。
    pub fn would_lay(&self, performed: &[Performed]) -> Result<Laying, CommandError> {
        let mut ids = IdAllocator::after(self.max_id());
        self.performed(performed, &mut ids)
            .map(|(_, laying)| laying)
    }

    /// `performed` を並べても、あと少し演奏しても、曲の上限に収まるか。多めに数える: 下にある配置は、切れ目ごとに 1 つ増え、
    /// どれも、そのトラックでいちばん大きなものとする。
    #[must_use]
    pub fn has_room_to_perform(&self, performed: &[Performed]) -> bool {
        let (mut placements, mut parts) = (self.placements(), self.parts());
        for Performed { track, stretches } in performed {
            let Some(own) = self.tracks.iter().find(|own| own.id == *track) else {
                continue;
            };
            let largest = |all: &mut dyn Iterator<Item = &Clip>| all.map(Clip::parts).max();
            let under = largest(&mut own.song.iter().map(|own| &own.clip)).unwrap_or(0);
            let apart = stretches.windows(2).filter(|pair| match pair {
                [before, after] => before.end < after.start,
                _ => false,
            });
            let cuts = apart.count() + 1;
            placements += cuts;
            parts += cuts * under;
            for clip in stretches.iter().filter_map(|own| own.clip.as_ref()) {
                placements += 1;
                parts += self
                    .played_clip(own, clip)
                    .map_or(0, |(own, _)| own.parts());
            }
            // いま鳴っているものは、まだ `performed` にない。
            placements += 1;
            parts += largest(&mut own.clips.iter().flatten()).unwrap_or(0);
        }
        placements <= MAX_PLACEMENTS && parts <= MAX_PARTS
    }

    /// `performed` を並べる変更と、その結果。
    pub(crate) fn performed(
        &self,
        performed: &[Performed],
        ids: &mut IdAllocator,
    ) -> Result<(Vec<Change>, Laying), CommandError> {
        let mut laying = Laying::default();
        let mut each: Vec<(TrackId, Laid)> = Vec::new();
        for Performed { track, stretches } in performed {
            let all = stretches.iter();
            if each.iter().any(|(own, _)| own == track) || !in_order(stretches) {
                return Err(CommandError::InvalidValue(
                    "a performance names each track once, in the order of the song".to_owned(),
                ));
            }
            let Some(own) = self.tracks.iter().find(|own| own.id == *track) else {
                laying.left_out += all.filter(|own| own.clip.is_some()).count();
                continue;
            };
            let holes: Vec<_> = all.map(|own| (own.start, own.end)).collect();
            let mut laid = clear(&own.song, &holes, ids)?;
            for stretch in stretches {
                let Some(clip) = &stretch.clip else {
                    continue;
                };
                let long = stretch.end.checked_sub(stretch.start) >= Some(MIN_PLACEMENT);
                let found = self.played_clip(own, clip).filter(|_| long);
                let Some((found, copied)) = found else {
                    laying.left_out += 1;
                    continue;
                };
                let mut new = Placement::of(found, (stretch.start, stretch.end), ids)?;
                new.offset = clip.offset;
                // 鳴らしたあとで抜いたデバイスの線は、先がない。
                let lines = &mut new.clip.envelopes;
                lines.retain(|line| own.stored(line.target).is_some());
                laying.placed += 1;
                laying.from_copies += usize::from(copied);
                laid.added.push(new);
            }
            laid.added.sort_by_key(|own| own.start);
            each.push((*track, laid));
        }
        each.retain(|(_, laid)| !laid.added.is_empty() || !laid.removed.is_empty());
        Ok((Laid::changes(each), laying))
    }

    /// スロットにあるクリップ。どのトラックにあってもよい: 演奏で鳴ったクリップは、そのあと、ほかのトラックへ動かせる。
    #[must_use]
    pub fn clip_wherever(&self, id: ClipId) -> Option<&Clip> {
        let mut slots = self
            .tracks
            .iter()
            .flat_map(|own| own.clips.iter().flatten());
        slots.find(|own| own.id == id)
    }

    /// 並べるクリップと、それが写しか。どちらも使えなければ `None`。
    fn played_clip<'a>(
        &'a self,
        track: &'a Track,
        clip: &'a PerformedClip,
    ) -> Option<(&'a Clip, bool)> {
        // ふつうは、鳴ったトラックにある。長い演奏では何千回も探すので、先に見る。
        let mut near = track.clips.iter().flatten();
        let own = near.find(|own| own.id == clip.id);
        let own = own.or_else(|| self.clip_wherever(clip.id));
        let own = own.map(|own| (own, false));
        let kept = clip.kept.as_deref().map(|own| (own, true));
        own.or(kept).filter(|(own, _)| {
            track.role.holds(&own.content) && check_clip_asset(self, own).is_ok()
        })
    }
}

fn in_order(stretches: &[PerformedStretch]) -> bool {
    let after = |pair: &[PerformedStretch]| match pair {
        [before, after] => before.end <= after.start,
        _ => true,
    };
    stretches.iter().all(|own| own.start < own.end) && stretches.windows(2).all(after)
}
