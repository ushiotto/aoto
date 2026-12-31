//! 録っている途中の、まだ文書に置いていないノートを、重ねているクリップから鳴らす ([`Dub`])。

use std::sync::Arc;

use aoto_core::{Clip, ClipContent, ClipId, Note, NoteId, Project};

use super::planner::Named;

/// 仮の ID ([`NoteId::passing`]) と、それが文書に置かれてもらった ID。仮の ID の順。
pub(crate) type Passed = Arc<[(NoteId, NoteId)]>;

/// クリップ 1 つに、文書の外から重ねるもの。
///
/// - **置く前**は、文書のノートに、弾いたノートを仮の ID で足した並び。文書の並びの代わりに鳴らす。
/// - **置いたあと**は、文書の並びをそのまま鳴らす。仮の ID で鳴っている発音だけが、計画を取り替えたときに、置いたノートの ID を
///   もらって鳴り続ける (切れず、2 度鳴らない)。次に鳴り始めるものは、はじめから文書の ID: 雑音の種 (ハット) も、書き出し・開き直した
///   あとと同じ。
#[derive(Debug, Clone, PartialEq)]
pub struct Dub {
    clip: ClipId,
    notes: Option<Arc<Vec<Note>>>,
    passed: Passed,
}

impl Dub {
    /// `clip` に、`notes` (文書のノートに足したもの。なければ文書のまま) を鳴らさせる。`passed` は、仮の ID と、置いた ID。
    #[must_use]
    pub fn new(
        clip: ClipId,
        notes: Option<Arc<Vec<Note>>>,
        mut passed: Vec<(NoteId, NoteId)>,
    ) -> Self {
        passed.sort_unstable();
        Self {
            clip,
            notes,
            passed: passed.into(),
        }
    }

    #[must_use]
    pub const fn clip(&self) -> ClipId {
        self.clip
    }

    /// 文書の並びの代わりに鳴らすノート。
    #[must_use]
    pub const fn notes(&self) -> Option<&Arc<Vec<Note>>> {
        self.notes.as_ref()
    }

    /// 仮の ID と、置いた ID。
    #[must_use]
    pub fn passed(&self) -> &[(NoteId, NoteId)] {
        &self.passed
    }
}

/// 計画を 1 つ作るあいだの、重ねたクリップ。
pub(super) struct Dubbed {
    own: Option<(Clip, Passed)>,
    /// 重ねていないクリップのもの。
    pub(super) none: Passed,
}

impl Dubbed {
    /// `project` のクリップに `dub` を重ねる。そのクリップがなければ、何も重ねない。
    pub(super) fn new(dub: Option<&Dub>, project: &Project) -> Self {
        let own = dub.and_then(|dub| {
            let mut clip = project.clip_wherever(dub.clip)?.clone();
            if let (ClipContent::Notes(own), Some(notes)) = (&mut clip.content, &dub.notes) {
                *own = Arc::clone(notes);
            }
            Some((clip, Arc::clone(&dub.passed)))
        });
        Self {
            own,
            none: Passed::default(),
        }
    }

    /// スロットのクリップ `clip` が鳴らすもの。
    pub(super) fn of<'a>(&'a self, clip: &'a Clip) -> (&'a Clip, Named<'a>, &'a Passed) {
        let own = self.own.as_ref().filter(|own| own.0.id == clip.id);
        let (clip, passed) = own.map_or((clip, &self.none), |own| (&own.0, &own.1));
        (clip, (clip.id, None), passed)
    }
}
