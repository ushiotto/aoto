//! 分けた配置の、計画をまたいだ名前。
//!
//! 配置を分けると、右はクリップとノートの新しい ID をもらう。鳴っている声は ID で見分けるので、そのままでは、左を消しただけで右の声が
//! 途切れる。ここでは、分けたものに、もとの名前を付ける:
//!
//! - **クリップ**は株 ([`aoto_core::Placement::stem`])。ID だけで決まり、覚えることはない。
//! - **ノート**は、文書が持つ名前 ([`aoto_core::Note::name`])。ノートの ID を種にするハットの雑音も、これで決まるので、開き直しても同じ。
//! - **線** (エンベロープ) は、株の線と同じ中身のあいだ、株。違えば自分の ID。前の計画の線を覚えて決める。

use std::collections::BTreeMap;

use aoto_core::{ClipId, ClipOrigin, Envelope, Placement, Project};

use crate::song::origin;

/// 分けた配置の名前。
#[derive(Debug, Default)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Names {
    /// 自分の ID と違う名前の線と、その中身。
    lines: BTreeMap<ClipId, (ClipId, Vec<Envelope>)>,
    /// 株と頭が同じ仲間の、最後の 1 つ。
    kin: BTreeMap<(ClipId, ClipOrigin), ClipId>,
}

impl Names {
    /// 次の計画のための名前。`drawn` は、前の計画にあったクリップの線。
    pub(crate) fn next<'a>(
        &self,
        project: &'a Project,
        drawn: impl Fn(ClipId) -> Option<&'a [Envelope]>,
    ) -> Self {
        let mut next = Self::default();
        for track in &project.tracks {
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
                next.kin.insert(place, clip.id);
            }
        }
        next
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
