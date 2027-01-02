//! 画面に渡すクリップの中身と、トラックの曲: どれを、いつのものまで渡したか。
//!
//! 要約 ([`crate::ClipSummary`]) には、そのクリップが最後に変わった revision (`changed_at`) が付く。画面は、読んだ中身を
//! その番号と一緒に持ち、番号が同じあいだは、どの表示が届いても出し続ける。だから、ここの覚えが画面と食い違っても
//! (届かなかった、別のクリップを開いた)、起きるのは余分な読みか余分な中身だけで、違う中身が出ることはない。
//!
//! トラックの並び ([`crate::TrackList`]: スロット、曲の配置、ドラムのパッド) も同じ決まり: 何千にもなるので、番号が変わったときにだけ付ける。
//! 画面が持っていない番号なら、画面は [`crate::Request::Show`] で読み直す (その答えには、いつもすべての並びが付く: [`Opened::read_all`])。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Deref;
use std::sync::Arc;

use aoto_core::{
    Clip, ClipContent, ClipId, Envelope, Placement, Project, Revision, Track, TrackId,
};

use serde::{Serialize, Serializer};

use crate::summary::{LineAt, List, ListAt};
use crate::{
    AudioReport, DocumentId, FilesSeen, Looked, OnDisk, ProjectSummary, Protection, Saving, View,
};

/// クリップが最後に変わった revision。同じ文書の同じクリップで、番号が同じなら、中身も同じ。
///
/// 番号の意味は「その revision のときの中身」。
#[derive(Debug, Clone, PartialEq)]
pub struct Changes {
    /// 見はじめたときの revision: 変わるのを見ていないクリップの番号。
    since: Revision,
    clips: Arc<BTreeMap<ClipId, Revision>>,
    /// トラックの並びが最後に変わった revision。消えたトラックのものは残さない: 戻ったトラックの並びは、戻ったときに変わったもの。
    lists: Arc<BTreeMap<ListAt, Revision>>,
    /// 曲の時間の線が最後に変わった revision。`lists` と同じで、消えたものは残さない。
    lines: Arc<HashMap<LineAt, Revision>>,
}

impl Changes {
    /// `since` から見はじめて、まだ何も変わっていない。
    #[must_use]
    pub fn since(since: Revision) -> Self {
        Self {
            since,
            clips: Arc::default(),
            lists: Arc::default(),
            lines: Arc::default(),
        }
    }

    /// クリップ `id` が最後に変わった revision。
    #[must_use]
    pub fn of(&self, id: ClipId) -> Revision {
        self.clips.get(&id).copied().unwrap_or(self.since)
    }

    /// 並び `at` が最後に変わった revision。
    #[must_use]
    pub(crate) fn of_list(&self, at: ListAt) -> Revision {
        self.lists.get(&at).copied().unwrap_or(self.since)
    }

    /// 曲の時間の線 `at` が最後に変わった revision。
    #[must_use]
    pub(crate) fn of_line(&self, at: LineAt) -> Revision {
        self.lines.get(&at).copied().unwrap_or(self.since)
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
        let changed: BTreeSet<ClipId> = clips(now)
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
        self.follow_lists(before, now, revision, &changed);
        self.follow_lines(before, now, revision);
        if !changed.is_empty() {
            Arc::make_mut(&mut self.clips).extend(changed.into_iter().map(|id| (id, revision)));
        }
    }

    /// 変わった曲の時間の線に、番号を付ける。
    fn follow_lines(&mut self, before: &Project, now: &Project, revision: Revision) {
        // たいていは、どの線もそのまま。変わったものがあるときだけ、場所で探す。
        let mut beside = lines(before);
        let same = |(at, line)| {
            let old = beside.next();
            old.is_some_and(|(was, old)| was == at && is_same_line(old, line))
        };
        if lines(now).all(same) && beside.next().is_none() {
            return;
        }
        let old: HashMap<LineAt, &Envelope> = lines(before).collect();
        let here: HashSet<LineAt> = lines(now).map(|(at, _)| at).collect();
        let changed: Vec<LineAt> = lines(now)
            .filter(|(at, line)| !old.get(at).is_some_and(|old| is_same_line(old, line)))
            .map(|(at, _)| at)
            .collect();
        let gone = self.lines.keys().any(|at| !here.contains(at));
        if gone || !changed.is_empty() {
            let own = Arc::make_mut(&mut self.lines);
            own.retain(|at, _| here.contains(at));
            own.extend(changed.into_iter().map(|at| (at, revision)));
        }
    }

    /// 変わった並びに、番号を付ける。`clips` は、中身の変わったクリップ。
    fn follow_lists(
        &mut self,
        before: &Project,
        now: &Project,
        revision: Revision,
        clips: &BTreeSet<ClipId>,
    ) {
        let old: BTreeMap<TrackId, &Track> =
            before.tracks.iter().map(|own| (own.id, own)).collect();
        let changed: Vec<ListAt> = lists(now)
            .filter(|(track, list)| {
                let same = old.get(&track.id);
                !same.is_some_and(|same| list.is_same(same, track, clips))
            })
            .map(|(track, list)| (track.id, list))
            .collect();
        let here: BTreeSet<TrackId> = now.tracks.iter().map(|own| own.id).collect();
        let gone = self.lists.keys().any(|(id, _)| !here.contains(id));
        if gone || !changed.is_empty() {
            let own = Arc::make_mut(&mut self.lists);
            own.retain(|(id, _), _| here.contains(id));
            own.extend(changed.into_iter().map(|at| (at, revision)));
        }
    }
}

/// どのトラックの、どの並びも。
fn lists(project: &Project) -> impl Iterator<Item = (&Track, List)> {
    let tracks = project.tracks.iter();
    tracks.flat_map(|track| List::ALL.map(|list| (track, list)))
}

impl List {
    const ALL: [Self; 3] = [Self::Slots, Self::Song, Self::Pads];

    /// 画面には同じ並びか。`changed` は、中身の変わったクリップ。
    fn is_same(self, one: &Track, other: &Track, changed: &BTreeSet<ClipId>) -> bool {
        match self {
            Self::Slots => is_same_slots(&one.clips, &other.clips, changed),
            Self::Song => is_same_song(&one.song, &other.song, changed),
            Self::Pads => one.pads == other.pads,
        }
    }
}

/// 画面には同じスロットか。`changed` は、中身の変わったクリップ。
fn is_same_slots(one: &[Option<Clip>], other: &[Option<Clip>], changed: &BTreeSet<ClipId>) -> bool {
    let ids = |slots: &[Option<Clip>]| -> Vec<Option<ClipId>> {
        slots.iter().map(|own| Some(own.as_ref()?.id)).collect()
    };
    let now = ids(other);
    ids(one) == now && !now.iter().flatten().any(|id| changed.contains(id))
}

/// どのトラックの、どの曲の時間の線も。
fn lines(project: &Project) -> impl Iterator<Item = (LineAt, &Envelope)> {
    let lines = project.song_lines();
    lines.map(|(host, line)| ((host, line.target), line))
}

/// 画面には同じ並びか。`changed` は、中身の変わったクリップ。
fn is_same_song(one: &[Placement], other: &[Placement], changed: &BTreeSet<ClipId>) -> bool {
    let is_same = |(one, other): (&Placement, &Placement)| {
        // 項目を並べて分ける: 配置に項目を足したら、ここで比べるまでコンパイルできない。株は、画面に渡さない。
        let Placement {
            start,
            end,
            offset,
            fade_in,
            fade_out,
            stem: _,
            clip,
        } = one;
        (*start, *end, *offset, clip.id) == (other.start, other.end, other.offset, other.clip.id)
            && (*fade_in, *fade_out) == (other.fade_in, other.fade_out)
            && !changed.contains(&clip.id)
    };
    one.len() == other.len() && one.iter().zip(other).all(is_same)
}

fn clips(project: &Project) -> impl Iterator<Item = &Clip> {
    let tracks = project.tracks.iter();
    tracks.flat_map(Track::every_clip)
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
    content
        && *name == other.name
        && length_beats.to_bits() == other.length_beats.to_bits()
        && *launch == other.launch
        && envelopes.len() == other.envelopes.len()
        && envelopes
            .iter()
            .zip(&other.envelopes)
            .all(|(a, b)| is_same_line(a, b))
}

/// 同じ先の、同じ点か。
fn is_same_line(Envelope { target, points }: &Envelope, other: &Envelope) -> bool {
    *target == other.target && (Arc::ptr_eq(points, &other.points) || *points == other.points)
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
        Numbered {
            view,
            changes,
            files: Files::Unseen(0),
        }
    }
}

/// 番号の付いた表示。画面へ渡せるのは、ここから作る [`Windowed`] だけなので、番号を付け忘れた道は、コンパイルできない。
#[derive(Debug, Clone, PartialEq)]
pub struct Numbered {
    view: View,
    changes: Changes,
    files: Files,
}

/// 表示に、音声ファイルの状態が入っているか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Files {
    /// まだ見ていない。そのときまでに、何回見はじめていたか ([`OnDisk::Looking`])。
    Unseen(u64),
    /// 何回めに見たものか ([`FilesSeen::look`])。
    Seen(u64),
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

    /// 守りの状態も、番号を付けたあとに決まることがある (記録を書き終えるまで待った答え)。
    pub fn protection_mut(&mut self) -> &mut Protection {
        &mut self.view.protection
    }

    /// 音声ファイルの状態と波形の絵は、番号を付けたあとに分かる。番号は、プロジェクトだけから付くので、変わらない。
    pub fn fill(&mut self, looked: Looked) {
        if let Some(look) = looked.look {
            self.files = Files::Seen(look);
        }
        self.view.fill(looked);
    }

    /// 音声ファイルを見終わるのを待たずに渡す。`after` は、この答えを作るまでに見はじめた回数。
    pub const fn still_looking(&mut self, after: u64) {
        self.files = Files::Unseen(after);
    }

    /// 待っていた保存が長びいて、表示を作ったあとで、見せるものになった。
    #[must_use]
    pub fn with_saving(mut self, saving: Option<Saving>) -> Self {
        self.view.saving = saving;
        self
    }

    /// 音声の状態は、番号を付けたあとに新しくなることがある (設定ファイルに書いたあと)。
    pub fn audio_mut(&mut self) -> Option<&mut AudioReport> {
        self.view.audio.as_mut()
    }

    fn opening(self, open: (Option<ClipId>, Option<LineAt>), lists: BTreeSet<ListAt>) -> Windowed {
        let Self {
            view,
            changes,
            files,
        } = self;
        Windowed {
            view,
            changes,
            files,
            open,
            lists,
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
    files: Files,
    /// 中身を付けるクリップと、曲の時間の線。
    open: (Option<ClipId>, Option<LineAt>),
    /// 付ける並び。
    lists: BTreeSet<ListAt>,
}

/// [`Windowed`] の JSON の形。
#[derive(Serialize)]
struct WindowedView<'a> {
    project: ProjectSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_disk: Option<OnDisk>,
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

/// 音声ファイルの状態を、画面に言うとおりに。使っていなければ `None`。
fn on_disk(view: &View, files: Files) -> Option<OnDisk> {
    if view.project.assets.is_empty() {
        return None;
    }
    Some(match files {
        Files::Unseen(after) => OnDisk::Looking { after },
        Files::Seen(look) => OnDisk::Seen(FilesSeen {
            look,
            files: view.assets.clone(),
            folder: view.asset_folder.clone(),
            help: view.asset_help.clone(),
        }),
    })
}

impl Serialize for Windowed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let project =
            ProjectSummary::with_lists(&self.view.project, self.open, &self.changes, |at| {
                self.lists.contains(&at)
            });
        WindowedView {
            project,
            on_disk: on_disk(&self.view, self.files),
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
    /// 画面が最後に読んだ曲の時間の線と、渡した点の番号。
    line: Option<(DocumentId, LineAt, Revision)>,
    /// どの文書の、どの並びを、いつのものまで渡したか。
    lists: Option<(DocumentId, BTreeMap<ListAt, Revision>)>,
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
        let line = self.unsent_line(&view);
        let lists = self.unsent_lists(&view);
        view.opening((open, line), lists)
    }

    /// 最後に読まれた線が、渡したあとに変わっていれば、その場所。渡したことにする。
    fn unsent_line(&mut self, view: &Numbered) -> Option<LineAt> {
        let (document, at, given) = self.line.as_mut()?;
        let now = view.changes.of_line(*at);
        if *document != view.document || *given == now {
            return None;
        }
        *given = now;
        Some(*at)
    }

    /// 画面が、いまの状態を読んだ答え: [`Opened::show`] と同じ表示に、すべての並びを付けたもの。
    #[must_use]
    pub fn read_all(&mut self, view: Numbered) -> Windowed {
        self.lists = None;
        self.show(view)
    }

    /// `view` の並びのうち、画面がまだその番号のものをもらっていないもの。渡したことにする。
    fn unsent_lists(&mut self, view: &Numbered) -> BTreeSet<ListAt> {
        let before = match self.lists.take() {
            Some((document, before)) if document == view.document => before,
            _ => BTreeMap::new(),
        };
        let now: BTreeMap<ListAt, Revision> = lists(&view.project)
            .map(|(track, list)| (track.id, list))
            .map(|at| (at, view.changes.of_list(at)))
            .collect();
        let unsent = now
            .iter()
            .filter(|(own, at)| before.get(own) != Some(at))
            .map(|(own, _)| *own)
            .collect();
        self.lists = Some((view.document, now));
        unsent
    }

    /// 画面がクリップか、曲の時間の線を読んだ答え: 読んだのと同じ状態の表示に、その中身を付けたもの。画面は、それを開いている。
    #[must_use]
    pub fn read(&mut self, mut view: Numbered) -> Windowed {
        let open = view.view.clip_detail.take().map(|clip| clip.id);
        if let Some(id) = open {
            self.given = Some((view.document, id, view.changed_at(id)));
        }
        let line = view.view.line_detail.take();
        let line = line.map(|own| (own.track, own.line.target));
        if let Some(at) = line {
            self.line = Some((view.document, at, view.changes.of_line(at)));
        }
        let lists = self.unsent_lists(&view);
        view.opening((open, line), lists)
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{Command, LineHome, Session};

    use super::*;

    /// 消えた線の番号は、残さない。線を描いては消しても、覚えは増えず、残った線の番号も動かない。
    #[test]
    fn the_number_of_a_line_that_is_gone_is_not_kept() {
        let mut session = Session::default();
        let mut run = |command: Command| {
            session.dispatch(&command).expect("ran");
            session.project().clone()
        };
        let before = run(Command::TrackAdd { name: "a".into() });
        let set = |target: &str| Command::EnvelopeSet {
            track: 1.into(),
            scene: LineHome::Song,
            target: target.parse().expect("a target"),
            points: vec!["0:-1".parse().expect("a point")],
        };
        let one = run(set("track_mix/pan"));
        let two = run(set("track_mix/volume_db"));
        let mut changes = Changes::since(Revision::default());
        changes.follow(&before, &one, Revision::from(1));
        changes.follow(&one, &two, Revision::from(2));
        let places: Vec<LineAt> = lines(&two).map(|(at, _)| at).collect();
        let numbers = |changes: &Changes| {
            places
                .iter()
                .map(|at| changes.of_line(*at))
                .collect::<Vec<_>>()
        };
        assert_eq!(numbers(&changes), [1.into(), 2.into()]);
        changes.follow(&two, &one, Revision::from(3));
        assert_eq!(
            (changes.lines.len(), changes.of_line(places[0])),
            (1, 1.into())
        );
        changes.follow(&one, &before, Revision::from(4));
        assert!(changes.lines.is_empty());
    }
}
