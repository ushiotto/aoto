//! 鳴らすクリップ 1 つの、準備済みのノートと、その索引 ([`ClipPlan`])。決まりは [`crate::plan`] の「索引」。

use std::ops::ControlFlow;

use aoto_core::{Beats, Clip, ClipContent, ClipId, Note, NoteId, MAX_NOTES_PER_CLIP};

use super::dub::Passed;
use super::stab::StabTree;
use crate::notes::NoteChain;
use crate::scheduler::Offs;
use crate::timeline::Playback;
#[cfg(doc)]
use crate::timeline::Timeline;
use crate::voices::{Choke, Patch, Source};

// ノートの添字を 16 bit で持つ (索引の大きさを、ノート 1 つにつき数十バイトに抑える)。
const _: () = assert!(
    MAX_NOTES_PER_CLIP < NONE as usize,
    "クリップのノートの添字が 16 bit に入りません。plan/clip.rs の Id を広げてください"
);

/// [`ClipPlan`] の中でのノートの添字 (クリップの中の並び順)。
pub(crate) type Id = u16;
/// 「ない」の印 (木の子)。
pub(super) const NONE: Id = Id::MAX;

/// 計画の中のノート 1 つ。[`ClipPlan`] の表に、クリップの中の並び順で入る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedNote {
    pub id: NoteId,
    /// ループの頭からの tick。鳴るノートは `start < end` で、`end` はループの長さ以下。鳴らないノートは、どちらも 0。
    pub start: u64,
    pub end: u64,
    pub pitch: u8,
    pub velocity: u8,
}

type Entry = PlannedNote;

impl PlannedNote {
    fn of(playback: &Playback<'_>, note: &Note) -> Self {
        let (start, end) = playback.ticks_of(note).unwrap_or((0, 0));
        Self {
            id: note.id,
            start,
            end,
            pitch: note.pitch,
            velocity: note.velocity,
        }
    }

    /// オーディオクリップの 1 周 (`length` は、その長さ)。
    const fn lap(length: u64) -> Self {
        Self {
            id: NoteId::PLAYED,
            start: 0,
            end: length,
            pitch: 0,
            velocity: 127,
        }
    }

    const fn sounds(&self) -> bool {
        self.start < self.end
    }
}

/// ループの中のノート 1 つ (ループの頭からの tick)。`start < end`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) note: Id,
}

/// ノートの表を、読んだ数を数えずには読めないようにする囲い。
///
/// 走査 ([`crate::scheduler`]) がノートの位置を知る道は [`Table::span`] だけで、呼ぶたびに 1 つ数える。
/// 中の列はこのモジュールの外から見えないので、数えずに全ノートをなめる走査は書けない
/// (`tests/scheduler.rs` が、数えた値に上限をかけている)。
mod table {
    use super::{Entry, Id, Span};

    /// ノートの位置 (tick) と音。クリップの中の並び順。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct Table(Vec<Entry>);

    impl Table {
        pub(super) const fn new(entries: Vec<Entry>) -> Self {
            Self(entries)
        }

        pub(super) fn len(&self) -> usize {
            self.0.len()
        }

        /// 添字 `id` のノートの位置。読んだ数として `visited` に 1 つ足す。
        pub(crate) fn span(&self, id: Id, visited: &mut u64) -> Option<Span> {
            *visited += 1;
            let entry = self.0.get(usize::from(id))?;
            Some(Span {
                start: entry.start,
                end: entry.end,
                note: id,
            })
        }

        /// 添字 `note` のノートそのもの。数えない: 走査が見つけたノート (鳴らすと決まったもの) の音を作るのと、
        /// 鳴っている発音が自分のノートを確かめるのにだけ使う (どちらも、読む数はイベントと発音の数まで)。
        pub(super) fn note(&self, note: usize) -> Option<&Entry> {
            self.0.get(note)
        }
    }
}

pub(crate) use table::Table;

/// 鳴っている途中のノートを、どちらから数えるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    /// 発音の早いほうから。
    Oldest,
    /// 発音の遅いほうから。
    Newest,
}

/// 長いノートを「発音が早い順に並べた列の、先頭からいくつかのうち、消音がある tick 以降のもの」で引く木。
/// 途中から鳴らすノートを探すのに使う ([`ClipPlan::under_way`])。
///
/// 発音の順の列 (`long_by_start`) を葉にした勝ち抜きの木で、節は、その下の葉のうち消音がいちばん遅いノートを持つ。
/// 作るのは、ノート 1 つにつき比較 1 回 (並べ替えない)。大きさは、ノート 1 つにつき 4〜8 バイト。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Latest {
    /// 葉の数 (2 のべき。ノートがなければ 0)。
    leaves: usize,
    /// 節 `n` の子は `2n` と `2n + 1`。根は 1、葉は `leaves` から。空いている葉は [`NONE`]。
    nodes: Vec<Id>,
}

impl Latest {
    /// `by_start` (発音の順) のノートの木。`end` は、添字からノートの消音の tick を引く。
    fn new(by_start: &[Id], end: impl Fn(Id) -> u64) -> Self {
        if by_start.is_empty() {
            return Self {
                leaves: 0,
                nodes: Vec::new(),
            };
        }
        let leaves = by_start.len().next_power_of_two();
        let mut nodes = vec![NONE; leaves * 2];
        for (leaf, id) in nodes.iter_mut().skip(leaves).zip(by_start) {
            *leaf = *id;
        }
        for node in (1..leaves).rev() {
            let child = |index: usize| nodes.get(index).copied().unwrap_or(NONE);
            let (left, right) = (child(node * 2), child(node * 2 + 1));
            // 同じなら左 (発音が早いほう)。空いている葉には、負ける。
            let winner = if right != NONE && (left == NONE || end(right) > end(left)) {
                right
            } else {
                left
            };
            if let Some(place) = nodes.get_mut(node) {
                *place = winner;
            }
        }
        Self { leaves, nodes }
    }

    /// 列の先頭から `prefix` 個のうち、消音が `bound` 以降のノートを、`order` の順に `found` に渡す。
    /// `found` が `Break` を返したら、そこでやめる。読むノートの数 (`visited` に足す) は、
    /// 渡したノート 1 つにつき `2 × (log2(n) + 1)` 以下と、はじめの `2 × (log2(n) + 1)`。
    fn each(
        &self,
        table: &Table,
        (prefix, bound): (usize, u64),
        order: Order,
        visited: &mut u64,
        found: &mut impl FnMut(Span) -> ControlFlow<()>,
    ) {
        let all = (1, 0, self.leaves);
        let _ = self.walk(table, all, (prefix, bound, order), visited, found);
    }

    /// 節 `node` (葉 `first` から `last` の手前までを持つ) の下を見る。
    fn walk(
        &self,
        table: &Table,
        (node, first, last): (usize, usize, usize),
        (prefix, bound, order): (usize, u64, Order),
        visited: &mut u64,
        found: &mut impl FnMut(Span) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        let Some(id) = self.nodes.get(node).copied().filter(|id| *id != NONE) else {
            return ControlFlow::Continue(());
        };
        if first >= prefix {
            return ControlFlow::Continue(());
        }
        // この下でいちばん遅い消音が bound に届かなければ、この下には、ない。
        let Some(span) = table.span(id, visited).filter(|span| span.end >= bound) else {
            return ControlFlow::Continue(());
        };
        if last - first <= 1 {
            return found(span);
        }
        let middle = first + (last - first) / 2;
        let (left, right) = ((node * 2, first, middle), (node * 2 + 1, middle, last));
        let (one, other) = match order {
            Order::Oldest => (left, right),
            Order::Newest => (right, left),
        };
        self.walk(table, one, (prefix, bound, order), visited, found)?;
        self.walk(table, other, (prefix, bound, order), visited, found)
    }
}

/// `ids` (`key` の小さい順) のうち、`key` が `from` 以上 `to` 未満のもの。
pub(crate) fn between<'a>(
    ids: &'a [Id],
    table: &Table,
    key: impl Fn(&Span) -> u64,
    from: u64,
    to: u64,
    visited: &mut u64,
) -> &'a [Id] {
    let mut lower = |bound: u64| {
        ids.partition_point(|id| {
            table
                .span(*id, visited)
                .is_some_and(|span| key(&span) < bound)
        })
    };
    let (first, last) = (lower(from), lower(to));
    ids.get(first..last).unwrap_or_default()
}

/// 鳴らしているクリップ 1 つの、準備済みのノート。拍 0 (クリップの頭) から回り続けているものとして引く。
/// 頭が曲のどこにあるかは、引く側が持つ ([`crate::launch`])。
///
/// 索引は、1 フレームに必ず入る tick 数 ([`Timeline::whole_ticks_per_frame`]) でノートを分けて作る。
/// 作ったときと分かれ方が違う時計 (テンポやサンプルレートが違う) では引けない ([`fits`](Self::fits))。
///
/// 大きさは、ノート 1 つにつき 50 バイトほど (ID・位置・音の表が 32 バイト、添字の列が 2 バイト × 5 本、
/// 途中から鳴らすノートを引く木が 4〜8 バイト)。
#[derive(Debug, Clone, PartialEq)]
pub struct ClipPlan {
    id: ClipId,
    /// ノートの ID・位置 (tick)・音。クリップの先頭から [`MAX_NOTES_PER_CLIP`] 個まで、並び順。イベントの `note` は、この添字。
    pub(crate) table: Table,
    /// 実際に回すループの長さ (tick)。
    pub(crate) length: u64,
    /// 音になる高さの旗 ([`NoteChain::heard`]。ノートの加工のないトラックでは、すべて)。
    pub(super) heard: u128,
    /// トラックのドラムの、鳴らせるパッド。
    pub(super) chokes: Vec<Choke>,
    /// ノートごとの、同じパッドか同じ組のパッドに止められる tick (止められなければ `u64::MAX`)。`chokes` がなければ、空。
    hushed: Vec<u64>,
    /// 長いノートのうち音になるもの (`heard`) を、発音の tick の順 (同じならノートの並び順) に。
    pub(crate) long_by_start: Vec<Id>,
    /// 長いノートすべてを、消音の tick の順 (同じならノートの並び順) に。もう音にならない高さのノートも入れる: 値を変える前に
    /// 鳴り始めた音も、自分の終わりで離れる。
    pub(crate) long_by_end: Vec<Id>,
    pub(crate) short: StabTree,
    /// 短いノートすべてを、発音の tick の順 (同じならノートの並び順) に。遅いところのフレームだけが読む ([`crate::scheduler`])。
    pub(crate) short_by_start: Vec<Id>,
    /// 長いノートを、「発音がある tick より前で、消音がある tick 以降のもの」で引く木 (`long_by_start` の上)。
    /// 途中から鳴らすノートを探すのに使う ([`under_way`](Self::under_way))。
    long_latest: Latest,
    /// ノートを、ID の順に。
    by_id: Vec<Id>,
    /// 短いノートのうち、いちばん長いものの長さ (なければ 0)。
    pub(crate) longest_short: u64,
    /// 長いノートのうち、いちばん短いものの長さ (なければ `u64::MAX`)。
    shortest_long: u64,
    /// オーディオクリップの音。ノートのクリップは `None` (トラックの音源で鳴る)。
    own: Option<Source>,
    /// 仮の ID で鳴っている発音が、もらう ID ([`super::Dub`])。
    pub(super) passed: Passed,
}

impl ClipPlan {
    /// `clip` の索引を、1 フレームに必ず入る tick 数が `frame_ticks` の時計のために作る。オーディオクリップは鳴らない
    /// (音を渡していない)。
    #[must_use]
    pub fn new(clip: &Clip, frame_ticks: u64) -> Self {
        Self::indexed(clip, clip.id, frame_ticks, (None, &Ear::ALL))
    }

    /// [`new`](Self::new) と同じだが、オーディオクリップは `patch` の音を鳴らし、発音するのは `ear` に聞こえるものだけ。
    ///
    /// オーディオクリップは、クリップの頭から終わりまで鳴るノート 1 つとして引く: 起動・折り返し・頭出し・停止がどのフレームで
    /// 起きるかは、ノートと同じところ ([`crate::scheduler`]) が決める。
    pub(super) fn indexed(
        clip: &Clip,
        name: ClipId,
        frame_ticks: u64,
        (patch, ear): (Option<Patch>, &Ear),
    ) -> Self {
        let heard = ear.pitches;
        let playback = Playback::looping(clip);
        let entries: Vec<Entry> = match &clip.content {
            ClipContent::Notes(_) => {
                let own = playback.notes().iter();
                let own = own.map(|note| Entry {
                    id: note.name(),
                    ..Entry::of(&playback, note)
                });
                own.collect()
            }
            ClipContent::Audio(_) => vec![Entry::lap(playback.loop_length().ticks())],
        };
        let spans = (0..NONE)
            .zip(&entries)
            .filter(|(_, entry)| entry.sounds())
            .map(|(id, entry)| Span {
                start: entry.start,
                end: entry.end,
                note: id,
            });
        let (short, long): (Vec<Span>, Vec<Span>) =
            spans.partition(|span| span.end - span.start <= frame_ticks);
        let sorted = |spans: &[Span], key: fn(&Span) -> u64| -> Vec<Id> {
            let mut spans = spans.to_vec();
            spans.sort_unstable_by_key(|span| (key(span), span.note));
            spans.iter().map(|span| span.note).collect()
        };
        let length_of = |span: &Span| span.end - span.start;
        let mut by_id: Vec<Id> = (0..NONE).take(entries.len()).collect();
        by_id.sort_unstable_by_key(|id| entries.get(usize::from(*id)).map(|entry| (entry.id, *id)));
        let mut long_by_start = sorted(&long, |span| span.start);
        long_by_start.retain(|id| {
            let entry = entries.get(usize::from(*id));
            entry.is_some_and(|entry| heard >> (entry.pitch & 127) & 1 == 1)
        });
        Self {
            id: name,
            length: playback.loop_length().ticks(),
            long_latest: Latest::new(&long_by_start, |id| {
                entries.get(usize::from(id)).map_or(0, |entry| entry.end)
            }),
            long_by_start,
            long_by_end: sorted(&long, |span| span.end),
            short_by_start: sorted(&short, |span| span.start),
            longest_short: short.iter().map(length_of).max().unwrap_or(0),
            shortest_long: long.iter().map(length_of).min().unwrap_or(u64::MAX),
            short: StabTree::new(short),
            by_id,
            heard,
            hushed: hushed(&entries, &ear.chokes),
            chokes: ear.chokes.clone(),
            table: Table::new(entries),
            own: clip.audio().map(|_| Source::Reel(patch)),
            passed: Passed::default(),
        }
    }

    /// 発音を鳴らす音源。オーディオクリップは自分の音、ノートのクリップは `track` (トラックの音源)。
    pub(crate) fn source<'a>(&'a self, track: &'a Source) -> &'a Source {
        self.own.as_ref().unwrap_or(track)
    }

    /// オーディオクリップの音。ノートのクリップか、音がまだなければ `None`。
    pub(crate) const fn patch(&self) -> Option<&Patch> {
        match &self.own {
            Some(Source::Reel(patch)) => patch.as_ref(),
            Some(_) | None => None,
        }
    }

    /// どのクリップか。分けた配置では、もとの名前 (`crate::names`)。
    #[must_use]
    pub const fn id(&self) -> ClipId {
        self.id
    }

    /// 1 フレームに必ず入る tick 数が `frame_ticks` の時計で、この索引を引けるか: 長いノートが、どれもそれより長い。短いノートは、
    /// いくつの境をまたいでもよい ([`crate::scheduler`] の「テンポの変わる曲」)。
    #[must_use]
    pub const fn reads(&self, frame_ticks: u64) -> bool {
        frame_ticks < self.shortest_long
    }

    /// この索引が、`frame_ticks` で分けたものと同じか
    /// (短いノートがどれも `frame_ticks` 以下、長いノートがどれもそれより長い)。
    #[must_use]
    pub const fn fits(&self, frame_ticks: u64) -> bool {
        self.longest_short <= frame_ticks && frame_ticks < self.shortest_long
    }

    /// 鳴らすノートの数 (クリップの先頭から [`MAX_NOTES_PER_CLIP`] 個まで)。イベントの `note` は、この中の添字。
    #[must_use]
    pub fn note_count(&self) -> usize {
        self.table.len()
    }

    /// 添字 `note` のノート。
    #[must_use]
    pub fn note(&self, note: usize) -> Option<&PlannedNote> {
        self.table.note(note)
    }

    /// ID が `id` のノートの添字 (同じ ID が 2 つあれば、並び順で先のもの)。二分探索で引く。
    #[must_use]
    pub fn find(&self, id: NoteId) -> Option<usize> {
        let key = |index: &Id| self.table.note(usize::from(*index)).map(|entry| entry.id);
        let first = self.by_id.partition_point(|index| key(index) < Some(id));
        let index = self.by_id.get(first)?;
        (key(index) == Some(id)).then_some(usize::from(*index))
    }

    /// 鳴っている発音のノート `id` の、いまの添字。置く前の仮の ID ([`NoteId::passing`]) なら、置いたノートのもの。計画を取り替えた
    /// ときにだけ使う。
    pub(crate) fn follow(&self, id: NoteId) -> Option<usize> {
        self.find(id).or_else(|| {
            let at = self.passed.binary_search_by_key(&id, |own| own.0).ok()?;
            self.find(self.passed.get(at)?.1)
        })
    }

    /// 実際に回すループの長さ。
    #[must_use]
    pub const fn loop_length(&self) -> Beats {
        Beats::from_ticks(self.length)
    }

    /// `position` 以降にイベントがありうる最初のループの頭 (tick)。
    /// (`position` がループの頭ちょうどなら、その前の回: ループの終わりまで鳴るノートの消音が `position` に来る。)
    pub(crate) fn first_base(&self, position: u64) -> u64 {
        position
            .div_ceil(self.length)
            .saturating_sub(1)
            .saturating_mul(self.length)
    }

    /// ループの頭が `base` の回に `on` で発音した、添字 `index` のノート `note` が、`offs` に入るなら、1 つずつ渡したときの順。
    pub(crate) fn turn(
        &self,
        (index, note, on): (usize, &PlannedNote, u64),
        base: u64,
        offs: &Offs,
    ) -> Option<(u32, u64, usize)> {
        if on != base.saturating_add(note.start) {
            return None;
        }
        match *offs {
            Offs::Long { first, last } => {
                let key = (note.end, index);
                let own = self.is_long(note) && first <= key && key <= last;
                own.then_some((0, note.end, index))
            }
            Offs::Short { point, before } => {
                let own = note.sounds() && !self.is_long(note);
                (own && note.start < point && point <= note.end && note.end < before).then(|| {
                    let (depth, place) = self.short.place((note.start, note.end), point);
                    (depth, place, index)
                })
            }
        }
    }

    /// `note` が、この索引で長いノート (必ずフレームの境をまたぐ) か。
    pub(crate) const fn is_long(&self, note: &PlannedNote) -> bool {
        note.sounds() && note.end - note.start >= self.shortest_long
    }

    /// 拍 `position` (tick) で鳴っている途中で、次のフレームでも鳴っている**長い**ノートを、発音の順
    /// (同じなら並び順。[`Order::Newest`] なら、その逆) に `limit` 個まで `found` に渡す (添字、ノート、発音の tick)。`next` は、次のフレームの頭の拍:
    /// 消音がそれより前のノート (このフレームで消音する) は、渡さない。短いノートも、渡さない: 次のフレームまでに消音するか、
    /// 遅いところでも、曲のいちばん速いところの 1 フレームぶんの拍しか鳴らない。
    ///
    /// 読むノートの数 (`visited` に足す) は `(limit + 2) × 2 × (log2(n) + 1)` 以下で、クリップのノートの数にはよらない。
    pub(crate) fn under_way(
        &self,
        position: u64,
        next: u64,
        (order, limit): (Order, usize),
        visited: &mut u64,
        mut found: impl FnMut(usize, &PlannedNote, u64),
    ) {
        let base = self.first_base(position);
        let mut left = limit;
        if position == base || left == 0 {
            return;
        }
        let (point, bound) = (position - base, next.saturating_sub(base));
        // 発音が position より前の長いノートは、発音の順の列の先頭から、ここまで。
        let started = self.long_by_start.partition_point(|id| {
            let span = self.table.span(*id, visited);
            span.is_some_and(|span| span.start < point)
        });
        let table = &self.table;
        let mut each = |span: Span| {
            let index = usize::from(span.note);
            // もう止められているノートは、鳴らさない。
            let hushed = self.hushed.get(index).is_some_and(|tick| *tick < point);
            if let Some(note) = table.note(index).filter(|_| !hushed) {
                found(index, note, base.saturating_add(span.start));
            }
            left -= 1;
            if left == 0 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        self.long_latest
            .each(table, (started, bound), order, visited, &mut each);
    }

    /// 拍 `position` (tick) の手前までのイベントをすべて済ませた時点で、添字 `note` のノートが鳴っているか
    /// (`position` ちょうどで消音するノートは鳴っている。`position` ちょうどで発音するノートは、まだ)。
    pub(crate) fn is_sounding(&self, note: &PlannedNote, position: u64) -> bool {
        let base = self.first_base(position);
        note.sounds() && base + note.start < position && position <= base.saturating_add(note.end)
    }
}

/// トラックの音源に、クリップのどのノートが、どう届くか。
#[derive(Debug)]
pub(super) struct Ear {
    /// 音になる高さの旗 ([`NoteChain::heard`])。
    pub(super) pitches: u128,
    /// ドラムの、鳴らせるパッド。ノートのデバイスがあれば、どのパッドに届くかが分からないので、空。
    pub(super) chokes: Vec<Choke>,
}

impl Ear {
    const ALL: Self = Self {
        pitches: u128::MAX,
        chokes: Vec::new(),
    };

    pub(super) fn of(notes: &NoteChain, source: &Source) -> Self {
        Self {
            pitches: notes.heard(),
            chokes: if notes.is_empty() {
                source.chokes()
            } else {
                Vec::new()
            },
        }
    }
}

/// ノートごとの、同じパッドか同じ組のパッドが次に鳴る tick (なければ `u64::MAX`)。同じ tick で弾かれるものは、並び順で最後のものだけが
/// 鳴り、ほかはその tick で止まる。`chokes` がなければ、空。
fn hushed(entries: &[Entry], chokes: &[Choke]) -> Vec<u64> {
    if chokes.is_empty() {
        return Vec::new();
    }
    let hit = |(index, entry): (usize, &Entry)| {
        let strike = Choke::hit(chokes, entry).filter(|_| entry.sounds())?;
        Some((strike.circle(), entry.start, index))
    };
    let mut hits: Vec<_> = entries.iter().enumerate().filter_map(hit).collect();
    hits.sort_unstable();
    let mut ticks = vec![u64::MAX; entries.len()];
    for ((own, _, index), (next, start, _)) in hits.iter().zip(hits.iter().skip(1)) {
        if let Some(tick) = ticks.get_mut(*index).filter(|_| own == next) {
            *tick = *start;
        }
    }
    ticks
}
