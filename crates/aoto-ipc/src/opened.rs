//! 画面に渡すクリップの中身: どのクリップを、いつの中身まで渡したか。
//!
//! 要約 ([`crate::ClipSummary`]) には、そのクリップが最後に変わった revision (`changed_at`) が付く。画面は、読んだ中身を
//! その番号と一緒に持ち、番号が同じあいだは、どの表示が届いても出し続ける。だから、ここの覚えが画面と食い違っても
//! (届かなかった、別のクリップを開いた)、起きるのは余分な読みか余分な中身だけで、違う中身が出ることはない。

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use aoto_core::{Clip, ClipContent, ClipId, Envelope, Project, Revision};

use serde::{Serialize, Serializer};

use crate::{AudioReport, DocumentId, ProjectSummary, View};

/// クリップが最後に変わった revision。同じ文書の同じクリップで、番号が同じなら、中身も同じ。
///
/// 番号の意味は「その revision のときの中身」。
#[derive(Debug, Clone, PartialEq)]
pub struct Changes {
    /// 見はじめたときの revision: 変わるのを見ていないクリップの番号。
    since: Revision,
    clips: Arc<BTreeMap<ClipId, Revision>>,
}

impl Changes {
    /// `since` から見はじめて、まだ何も変わっていない。
    #[must_use]
    pub fn since(since: Revision) -> Self {
        Self {
            since,
            clips: Arc::default(),
        }
    }

    /// クリップ `id` が最後に変わった revision。
    #[must_use]
    pub fn of(&self, id: ClipId) -> Revision {
        self.clips.get(&id).copied().unwrap_or(self.since)
    }

    /// `before` から `now` (revision `revision`) までに変わったものに、番号を付ける。
    fn follow(&mut self, before: &Project, now: &Project, revision: Revision) {
        // たいていは、同じクリップが同じところにある。動いたものがあるときだけ、ID で探す。
        let moved = clips(before)
            .map(|clip| clip.id)
            .ne(clips(now).map(|clip| clip.id));
        let old: BTreeMap<ClipId, &Clip> = if moved {
            clips(before).map(|clip| (clip.id, clip)).collect()
        } else {
            BTreeMap::new()
        };
        let mut beside = clips(before);
        let changed: Vec<ClipId> = clips(now)
            .filter(|clip| {
                let same = if moved {
                    old.get(&clip.id).copied()
                } else {
                    beside.next()
                };
                !same.is_some_and(|same| is_same(same, clip))
            })
            .map(|clip| clip.id)
            .collect();
        if !changed.is_empty() {
            Arc::make_mut(&mut self.clips).extend(changed.into_iter().map(|id| (id, revision)));
        }
    }
}

fn clips(project: &Project) -> impl Iterator<Item = &Clip> {
    let tracks = project.tracks.iter();
    tracks.flat_map(|track| track.clips.iter().flatten())
}

/// 同じ中身か。ノートと線の点は、分け合っているもの (同じ `Arc`) なら、1 つずつ見ない。
fn is_same(one: &Clip, other: &Clip) -> bool {
    // 項目を並べて分ける: クリップに項目を足したら、ここで比べるまでコンパイルできない。
    let Clip {
        id: _,
        name,
        length_beats,
        launch,
        content,
        envelopes,
    } = one;
    let content = match (content, &other.content) {
        (ClipContent::Notes(a), ClipContent::Notes(b)) => Arc::ptr_eq(a, b) || a == b,
        (a, b) => a == b,
    };
    let is_line = |(Envelope { target, points }, other): (&Envelope, &Envelope)| {
        *target == other.target && (Arc::ptr_eq(points, &other.points) || *points == other.points)
    };
    content
        && *name == other.name
        && length_beats.to_bits() == other.length_beats.to_bits()
        && *launch == other.launch
        && envelopes.len() == other.envelopes.len()
        && envelopes.iter().zip(&other.envelopes).all(is_line)
}

/// クリップに番号を付ける側。アプリと同じ錠の中に置く: 番号は、状態を取り出した順に付く。
#[derive(Debug, Default)]
pub struct Numbers {
    seen: Option<Seen>,
}

#[derive(Debug)]
struct Seen {
    document: DocumentId,
    revision: Revision,
    project: Arc<Project>,
    changes: Changes,
}

impl Numbers {
    /// アプリから取り出したばかりの表示の、どのクリップにも番号を付ける。[`Numbered`] を作れるのは、ここだけ。
    #[must_use]
    pub fn number(&mut self, view: View) -> Numbered {
        let project = view.project.shared();
        let changes = match self.seen.take() {
            // 編集は、どれも revision を進める。同じ revision なら、同じプロジェクト。
            Some(seen) if seen.document == view.document && seen.revision == view.revision => {
                debug_assert!(
                    *seen.project == *project,
                    "the project changed at one revision"
                );
                seen.changes
            }
            Some(mut seen) if seen.document == view.document => {
                seen.changes.follow(&seen.project, &project, view.revision);
                seen.changes
            }
            // 別の文書では、同じ ID が別のクリップを指す。
            _ => Changes::since(view.revision),
        };
        self.seen = Some(Seen {
            document: view.document,
            revision: view.revision,
            project,
            changes: changes.clone(),
        });
        Numbered { view, changes }
    }
}

/// 番号の付いた表示。画面へ渡せるのは、ここから作る [`Windowed`] だけなので、番号を付け忘れた道は、コンパイルできない。
#[derive(Debug, Clone, PartialEq)]
pub struct Numbered {
    view: View,
    changes: Changes,
}

impl Numbered {
    /// 番号を捨てて、もとの表示を取り出す。
    #[must_use]
    pub fn into_view(self) -> View {
        self.view
    }

    /// クリップ `id` が最後に変わった revision。
    #[must_use]
    pub fn changed_at(&self, id: ClipId) -> Revision {
        self.changes.of(id)
    }

    /// 音声の状態だけは、番号を付けたあとに新しくなることがある (設定ファイルに書いたあと)。
    pub fn audio_mut(&mut self) -> Option<&mut AudioReport> {
        self.view.audio.as_mut()
    }

    fn opening(self, open: Option<ClipId>) -> Windowed {
        let Self { view, changes } = self;
        Windowed {
            view,
            changes,
            open,
        }
    }
}

impl Deref for Numbered {
    type Target = View;

    fn deref(&self) -> &View {
        &self.view
    }
}

/// 画面に渡す表示。JSON は [`View`] で、プロジェクトは要約 ([`ProjectSummary`]) になる。[`Opened`] だけが作る。
#[derive(Debug, Clone, PartialEq)]
pub struct Windowed {
    view: View,
    changes: Changes,
    open: Option<ClipId>,
}

/// [`Windowed`] の JSON の形。
#[derive(Serialize)]
struct WindowedView<'a> {
    project: ProjectSummary,
    #[serde(flatten, serialize_with = "but_the_project")]
    view: &'a View,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde が、項目への参照を渡す"
)]
fn but_the_project<S: Serializer>(view: &&View, serializer: S) -> Result<S::Ok, S::Error> {
    View::serialize(view, serializer)
}

impl Serialize for Windowed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let project = ProjectSummary::of(&self.view.project, self.open, &self.changes);
        WindowedView {
            project,
            view: &self.view,
        }
        .serialize(serializer)
    }
}

/// 画面に、最後に渡した中身の覚え。
#[derive(Debug, Default)]
pub struct Opened {
    /// 画面が最後に読んだクリップと、渡した中身の番号。
    given: Option<(DocumentId, ClipId, Revision)>,
}

impl Opened {
    /// 画面に渡す表示: 最後に読まれたクリップの中身は、渡したあとに変わったときだけ付ける。
    #[must_use]
    pub fn show(&mut self, view: Numbered) -> Windowed {
        let mut open = None;
        if let Some((document, clip, given)) = &mut self.given {
            let now = view.changed_at(*clip);
            if *document == view.document && *given != now {
                *given = now;
                open = Some(*clip);
            }
        }
        view.opening(open)
    }

    /// 画面がクリップを読んだ答え: 読んだのと同じ状態の表示に、その中身を付けたもの。画面は、それを開いている。
    #[must_use]
    pub fn read(&mut self, mut view: Numbered) -> Windowed {
        let open = view.view.clip_detail.take().map(|clip| clip.id);
        if let Some(id) = open {
            self.given = Some((view.document, id, view.changed_at(id)));
        }
        view.opening(open)
    }
}
