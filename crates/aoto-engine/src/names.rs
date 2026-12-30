//! 分けた配置の、計画をまたいだ名前。
//!
//! 配置を分けると、右はクリップとノートの新しい ID をもらう。鳴っている声は ID で見分けるので、そのままでは、左を消しただけで右の声が
//! 途切れる。ここでは、分けたものに、もとの名前を付ける:
//!
//! - **クリップ**は株 ([`aoto_core::Placement::stem`])。ID だけで決まり、覚えることはない。
//! - **ノート**は、はじめて見たときに同じ中身だった仲間 (同じ株で、頭も同じ) のノートの名前。そのあと直しても、もとからあったノートの
//!   名前は変わらない。直してから増えたノートは、自分の ID。
//! - **線** (エンベロープ) は、株の線と同じ中身のあいだ、株。違えば自分の ID。
//!
//! 覚えているのは、続けて計画を作っているあいだだけ: ファイルを開き直すと、仲間がもういない配置のノートは、自分の ID で鳴る
//! (ノートの ID を種にするハットの雑音は、開き直す前と違う雑音になる)。

use std::collections::BTreeMap;
use std::sync::Arc;

use aoto_core::{Clip, ClipContent, ClipId, ClipOrigin, Envelope, NoteId, Placement, Project};

use crate::song::{origin, sounds_the_same};

/// ノートの ID と、その名前。ID の順。
pub(crate) type NoteNames = Arc<[(NoteId, NoteId)]>;

/// 分けた配置の名前。
#[derive(Debug, Default)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Names {
    /// 分けた右の、ノートの名前。`None` なら、はじめて見たときに同じ中身の仲間がいなかった: どれも自分の ID。
    notes: BTreeMap<ClipId, Option<NoteNames>>,
    /// 自分の ID と違う名前の線と、その中身。
    lines: BTreeMap<ClipId, (ClipId, Vec<Envelope>)>,
    /// 株と頭が同じ仲間の、最後の 1 つ。
    kin: BTreeMap<(ClipId, ClipOrigin), ClipId>,
}

/// 前の計画のときの、クリップの中身と長さのビット。
pub(crate) type Sound<'a> = (&'a ClipContent, u64);

impl Names {
    /// 次の計画のための名前。`heard` は、前の計画にあったクリップの中身、`drawn` は、その線。
    pub(crate) fn next<'a>(
        &self,
        project: &'a Project,
        heard: impl Fn(ClipId) -> Option<Sound<'a>>,
        drawn: impl Fn(ClipId) -> Option<&'a [Envelope]>,
    ) -> Self {
        let mut next = Self::default();
        for track in &project.tracks {
            // このトラックの、株と頭が同じ仲間のうち、直前のもの。
            let mut kin: BTreeMap<(ClipId, ClipOrigin), &Clip> = BTreeMap::new();
            // まだ残っている株の線。
            let stems = track
                .song
                .iter()
                .filter(|own| own.stem == Some(own.clip.id));
            let stems: BTreeMap<ClipId, &[Envelope]> = stems
                .map(|own| (own.clip.id, own.clip.envelopes.as_slice()))
                .collect();
            for own in &track.song {
                let Some(stem) = own.stem else { continue };
                let (clip, place) = (&own.clip, (stem, origin(own)));
                let before = self.kin.get(&place).copied();
                if stem != clip.id {
                    // 1 度決めた名前は、直しても、仲間がいなくなっても、変わらない。
                    let notes = self.notes.get(&clip.id).cloned().unwrap_or_else(|| {
                        let beside = kin.get(&place).and_then(|kin| {
                            let sound = (&kin.content, kin.length_beats.to_bits());
                            named_after(clip, sound, next.notes(kin.id))
                        });
                        beside.or_else(|| {
                            let mut before = [before, Some(stem)].into_iter().flatten();
                            before.find_map(|kin| named_after(clip, heard(kin)?, self.notes(kin)))
                        })
                    });
                    next.notes.insert(clip.id, notes);

                    let lines = clip.envelopes.as_slice();
                    // 株が残っていれば株の線、なければ、前の計画で株の線だったもの。
                    let of = |id| self.lines.get(&id).map(|own| own.1.as_slice());
                    let theirs = stems.get(&stem).copied().or_else(|| {
                        if drawn(clip.id).is_some() {
                            return of(clip.id);
                        }
                        before.and_then(of).or_else(|| drawn(stem))
                    });
                    let follows = theirs == Some(lines);
                    if follows && !lines.is_empty() {
                        next.lines.insert(clip.id, (stem, lines.to_vec()));
                    }
                }
                kin.insert(place, clip);
                next.kin.insert(place, clip.id);
            }
        }
        next
    }

    /// `clip` のノートの名前。`None` なら、どれも自分の ID。
    pub(crate) fn notes(&self, clip: ClipId) -> Option<&NoteNames> {
        self.notes.get(&clip)?.as_ref()
    }

    /// `clip` の線の名前。
    pub(crate) fn line(&self, clip: ClipId) -> ClipId {
        self.lines.get(&clip).map_or(clip, |own| own.0)
    }
}

/// 配置のクリップの名前。
pub(crate) fn name(own: &Placement) -> ClipId {
    own.stem.unwrap_or(own.clip.id)
}

/// `clip` のノートに、同じ中身の `other` の (`names` の名前の) ノートの名前を付ける。中身が違えば `None`。
fn named_after(clip: &Clip, other: Sound<'_>, names: Option<&NoteNames>) -> Option<NoteNames> {
    if !sounds_the_same((&clip.content, clip.length_beats.to_bits()), other) {
        return None;
    }
    let (ClipContent::Notes(own), ClipContent::Notes(other)) = (&clip.content, other.0) else {
        return None;
    };
    let pairs = own.iter().zip(other.iter());
    let mut all: Vec<(NoteId, NoteId)> = pairs
        .map(|(own, other)| (own.id, named(names, other.id)))
        .collect();
    all.sort_unstable();
    Some(all.into())
}

/// ノート `id` の、`names` の中での名前。
pub(crate) fn named(names: Option<&NoteNames>, id: NoteId) -> NoteId {
    let found = names.and_then(|names| {
        let at = names.binary_search_by_key(&id, |own| own.0).ok()?;
        names.get(at)
    });
    found.map_or(id, |own| own.1)
}
