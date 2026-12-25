//! 音声スレッドに渡す、準備済みの演奏の計画 ([`RenderPlan`])。
//!
//! 制御側 (コマンドを実行するスレッド) が、変更が通るたびに `Project` と `Runtime` から 1 つ作り、
//! [`crate::exchange`] で音声スレッドに渡す。作ったあとは変わらない。
//!
//! # 入っているもの
//!
//! - **世代・テンポ・サンプルレート。** どれも、同じ時点の 1 組 (別々の文書のものが混ざらない)。
//! - **トラックごとの音源と、エフェクトの並び ([`crate::chain`])。** エフェクトは、デバイスの ID・バイパス・設定値
//!   (エンジンが向かう目標値) で、係数にはしていない: 係数は、エンジンが「いまの値」から作る (値は、目標値へなめらかに向かう)。
//!   トラックの並びは `Project` と同じで、[`aoto_core::MAX_TRACKS`] まで。
//! - **鳴らしているクリップ ([`ClipPlan`])。** 止まっているトラックにはない。ノートの位置は tick にして並べてあり、
//!   索引がついている。ID を引くのも、浮動小数の拍を tick にするのも、作るときに済んでいる。
//!
//! [`crate::Engine::render`] は、これだけを読む (`Project` も `Runtime` も見ない)。
//!
//! # 索引
//!
//! ノートを、長さで 2 つに分ける。境は、1 フレームに必ず入る tick 数 ([`Timeline::whole_ticks_per_frame`])。
//!
//! - **長いノート** (境より長い) は、必ずフレームの境をまたぐので、発音も消音も必ず音になる。
//!   発音の tick で並べた列と、消音の tick で並べた列を持ち、範囲に入るものを二分探索で取り出す。
//! - **短いノート** (境以下) は、フレームの境をまたいだときだけ音になり、またぐ境は 1 つまで。
//!   範囲の中のフレームの境ごとに「その tick をまたいでいるノート」を区間の木で引く。
//!   またがないノート (1 フレームも鳴らない) は、見ない。
//!
//! 範囲の先頭で鳴っているノートは、「先頭の tick をまたいでいるノート」を区間の木で引く。
//!
//! # 仕事の量
//!
//! 走査がノートの位置を読む道は 1 つだけで、読むたびに数える (`table` モジュール。数えずには読めない)。
//! 1 回の走査で読むノートの数 ([`EventList::visited`]) は、`n` をクリップのノート数として
//!
//! ```text
//! 入れたイベントの数 + 先頭で鳴っているノートの数
//!   + 範囲に入るループの回数 × 4 × (log2(n) + 1)       (二分探索)
//!   + (短いノートがあれば フレーム数 + 2、なければ 1) × (log2(n) + 3)    (区間の木)
//! ```
//!
//! 以下 (`tests/plan.rs` の性質テスト)。鳴らないノートの数には比例しない。
//!
//! # イベントの契約
//!
//! [`ClipPlan::fill_sounding`] と [`ClipPlan::fill_audible`] が入れるものは、頭から回り続けているクリップ
//! ([`Playback::looping`]) についての [`crate::timeline::EventBuffer`] の同じ名前の走査と同じ
//! (順序、`until`、先頭で鳴っているノート。`tests/plan.rs` が比べる)。1 度に入りきらないときに
//! どこまで埋めるかだけが違ってよい (続きの頼み方は同じ)。
//!
//! # 確保
//!
//! 確保するのは、計画を作るとき ([`Planner::plan`]、[`RenderPlan::new`]) と [`EventList::new`] だけ。
//! 走査は確保も解放もしない。計画の解放は、作った側 (制御側) でする ([`crate::exchange`])。

use std::sync::Arc;

use aoto_core::{
    Beats, Bpm, Clip, ClipId, FrameRange, Generation, Instrument, Note, Project, Runtime,
    SampleFrame, SampleRate, TrackId, MAX_NOTES_PER_CLIP, MAX_TRACKS,
};

use crate::chain::{DevicePlan, MAX_EFFECTS};

use crate::timeline::{
    offset_in, whole_ticks_per_frame, Event, EventKind, Playback, SoundingNote, Timeline,
    EVENT_CAPACITY,
};
use crate::Tone;

// ノートの添字を 16 bit で持つ (索引の大きさを、ノート 1 つにつき数十バイトに抑える)。
const _: () = assert!(
    MAX_NOTES_PER_CLIP < NONE as usize,
    "クリップのノートの添字が 16 bit に入りません。plan.rs の Id を広げてください"
);

/// [`ClipPlan`] の中でのノートの添字 (クリップの中の並び順)。
type Id = u16;
/// 「ない」の印 (木の子)。
const NONE: Id = Id::MAX;

/// ノート 1 つの、鳴らし方。[`ClipPlan`] の表に、クリップの中の並び順で入る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    /// ループの頭からの tick。鳴るノートは `start < end` で、`end` はループの長さ以下。鳴らないノートは、どちらも 0。
    start: u64,
    end: u64,
    pitch: u8,
    velocity: u8,
}

impl Entry {
    fn of(playback: &Playback<'_>, note: &Note) -> Self {
        let (start, end) = playback.ticks_of(note).unwrap_or((0, 0));
        Self {
            start,
            end,
            pitch: note.pitch,
            velocity: note.velocity,
        }
    }

    const fn sounds(&self) -> bool {
        self.start < self.end
    }
}

/// ループの中のノート 1 つ (ループの頭からの tick)。`start < end`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: u64,
    end: u64,
    note: Id,
}

/// ノートの表を、読んだ数を数えずには読めないようにする囲い。
///
/// 走査 ([`ClipPlan::fill_sounding`] など) がノートの位置を知る道は [`Table::span`] だけで、呼ぶたびに 1 つ数える。
/// 中の列はこのモジュールの外から見えないので、数えずに全ノートをなめる走査は書けない
/// (`tests/plan.rs` が、数えた値 [`EventList::visited`] に上限をかけている)。
mod table {
    use super::{Entry, Id, Span};

    /// ノートの位置 (tick) と音。クリップの中の並び順。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) struct Table(Vec<Entry>);

    impl Table {
        pub(super) const fn new(entries: Vec<Entry>) -> Self {
            Self(entries)
        }

        pub(super) fn len(&self) -> usize {
            self.0.len()
        }

        /// 添字 `id` のノートの位置。読んだ数として `visited` に 1 つ足す。
        pub(super) fn span(&self, id: Id, visited: &mut u64) -> Option<Span> {
            *visited += 1;
            let entry = self.0.get(usize::from(id))?;
            Some(Span {
                start: entry.start,
                end: entry.end,
                note: id,
            })
        }

        /// 添字 `note` のノートの高さと強さ (位置は分からない。鳴らすと決まったノートの音を作るのに使う)。
        pub(super) fn tone(&self, note: usize) -> Option<(u8, u8)> {
            self.0.get(note).map(|entry| (entry.pitch, entry.velocity))
        }
    }
}

use table::Table;

/// 区間の木の節。`center` をまたぐノート (`start < center <= end`) を持つ。
/// 左の子は `center` より前で終わるもの、右の子は `center` 以降に始まるもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Node {
    center: u64,
    /// この節のノートが、`by_start` と `by_end` のどこにあるか (どちらも同じ場所)。
    first: Id,
    count: Id,
    /// 子の節の番号。なければ [`NONE`]。
    left: Id,
    right: Id,
}

/// 「ある tick をまたいでいるノート」を引く木 (中心で分ける区間の木)。ノートは添字で持ち、位置は表から引く。
///
/// 深さは `log2(端の tick の種類) + 1` 以下: 節は、端の tick を小さい順に並べた列の真ん中で分ける。
#[derive(Debug, Clone, PartialEq, Eq)]
struct StabTree {
    nodes: Vec<Node>,
    /// 節ごとに、発音の早い順。
    by_start: Vec<Id>,
    /// 節ごとに、消音の遅い順。
    by_end: Vec<Id>,
    root: Id,
}

impl StabTree {
    fn new(spans: Vec<Span>) -> Self {
        let mut ticks: Vec<u64> = spans
            .iter()
            .flat_map(|span| [span.start, span.end])
            .collect();
        ticks.sort_unstable();
        ticks.dedup();
        let mut tree = Self {
            nodes: Vec::new(),
            by_start: Vec::with_capacity(spans.len()),
            by_end: Vec::with_capacity(spans.len()),
            root: NONE,
        };
        tree.root = tree.grow(spans, &ticks);
        tree.nodes.shrink_to_fit();
        tree
    }

    /// `spans` (端はどれも `ticks` にある) の木を作り、根の番号を返す (空なら [`NONE`])。
    fn grow(&mut self, spans: Vec<Span>, ticks: &[u64]) -> Id {
        let (before, rest) = ticks.split_at(ticks.len() / 2);
        let (Some(center), false) = (rest.first().copied(), spans.is_empty()) else {
            return NONE;
        };
        let mut here = Vec::new();
        let mut left = Vec::new();
        let mut right = Vec::new();
        for span in spans {
            if span.end < center {
                left.push(span);
            } else if span.start >= center {
                right.push(span);
            } else {
                here.push(span);
            }
        }
        // 節の数は端の tick の種類 (ノートの数の 2 倍以下) を超えず、ノートの数は MAX_NOTES_PER_CLIP 以下。どれも 16 bit に入る。
        let (Ok(index), Ok(first), Ok(count)) = (
            Id::try_from(self.nodes.len()),
            Id::try_from(self.by_start.len()),
            Id::try_from(here.len()),
        ) else {
            return NONE;
        };
        here.sort_unstable_by_key(|span| (span.start, span.note));
        self.by_start.extend(here.iter().map(|span| span.note));
        here.sort_unstable_by_key(|span| (std::cmp::Reverse(span.end), span.note));
        self.by_end.extend(here.iter().map(|span| span.note));
        self.nodes.push(Node {
            center,
            first,
            count,
            left: NONE,
            right: NONE,
        });
        let left = self.grow(left, before);
        // 端が 1 種類しかなければ、右に行くノートはない (始まりと終わりは違う tick)。同じ列で潜り続けない。
        let right = self.grow(right, if before.is_empty() { &[] } else { rest });
        if let Some(node) = self.nodes.get_mut(usize::from(index)) {
            node.left = left;
            node.right = right;
        }
        index
    }

    const fn is_empty(&self) -> bool {
        self.root == NONE
    }

    /// `start < point <= end` のノートを `found` に渡す (順は決まっていない)。読んだノートの数を `visited` に足す。
    fn stab(&self, table: &Table, point: u64, visited: &mut u64, mut found: impl FnMut(Span)) {
        let mut next = self.root;
        while let Some(node) = self.nodes.get(usize::from(next)) {
            let side = point.cmp(&node.center);
            let range = usize::from(node.first)..usize::from(node.first) + usize::from(node.count);
            // 中心より前なら発音の早い順に、後なら消音の遅い順に、またがなくなるところまで読む。
            let ids = match side {
                std::cmp::Ordering::Greater => &self.by_end,
                std::cmp::Ordering::Less | std::cmp::Ordering::Equal => &self.by_start,
            };
            for id in ids.get(range).unwrap_or_default() {
                let Some(span) = table.span(*id, visited) else {
                    break;
                };
                let crosses = match side {
                    std::cmp::Ordering::Equal => true,
                    std::cmp::Ordering::Less => span.start < point,
                    std::cmp::Ordering::Greater => span.end >= point,
                };
                if !crosses {
                    break;
                }
                found(span);
            }
            next = match side {
                std::cmp::Ordering::Equal => return,
                std::cmp::Ordering::Less => node.left,
                std::cmp::Ordering::Greater => node.right,
            };
        }
    }
}

/// `ids` (`key` の小さい順) のうち、`key` が `from` 以上 `to` 未満のもの。
fn between<'a>(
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

/// 鳴らしているクリップ 1 つの、準備済みのノート。頭 (拍 0) から回り続けているものとして鳴らす。
///
/// 索引は、1 フレームに必ず入る tick 数 ([`Timeline::whole_ticks_per_frame`]) でノートを分けて作る。
/// 作ったときと分かれ方が違う時計 (テンポやサンプルレートが違う) では引けない ([`fits`](Self::fits))。
///
/// 大きさは、ノート 1 つにつき 32 バイトほど (位置と音の表が 24 バイト、添字の列が 2 バイト × 4 本)。
#[derive(Debug, Clone, PartialEq)]
pub struct ClipPlan {
    id: ClipId,
    /// ノートの位置 (tick) と音。クリップの先頭から [`MAX_NOTES_PER_CLIP`] 個まで、並び順。イベントの `note` は、この添字。
    table: Table,
    /// 実際に回すループの長さ (tick)。
    length: u64,
    /// 長いノートを、発音の tick の順 (同じならノートの並び順) に。
    long_by_start: Vec<Id>,
    /// 長いノートを、消音の tick の順 (同じならノートの並び順) に。
    long_by_end: Vec<Id>,
    long: StabTree,
    short: StabTree,
    /// 短いノートの数。
    short_count: usize,
    /// 短いノートのうち、いちばん長いものの長さ (なければ 0)。
    longest_short: u64,
    /// 長いノートのうち、いちばん短いものの長さ (なければ `u64::MAX`)。
    shortest_long: u64,
}

impl ClipPlan {
    /// `clip` の索引を、1 フレームに必ず入る tick 数が `frame_ticks` の時計のために作る。
    #[must_use]
    pub fn new(clip: &Clip, frame_ticks: u64) -> Self {
        let playback = Playback::looping(clip);
        let entries: Vec<Entry> = playback
            .notes()
            .iter()
            .map(|note| Entry::of(&playback, note))
            .collect();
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
        let sorted_by = |key: fn(&Span) -> u64| -> Vec<Id> {
            let mut spans = long.clone();
            spans.sort_unstable_by_key(|span| (key(span), span.note));
            spans.iter().map(|span| span.note).collect()
        };
        let length_of = |span: &Span| span.end - span.start;
        Self {
            id: clip.id,
            length: playback.loop_length().ticks(),
            long_by_start: sorted_by(|span| span.start),
            long_by_end: sorted_by(|span| span.end),
            short_count: short.len(),
            longest_short: short.iter().map(length_of).max().unwrap_or(0),
            shortest_long: long.iter().map(length_of).min().unwrap_or(u64::MAX),
            long: StabTree::new(long),
            short: StabTree::new(short),
            table: Table::new(entries),
        }
    }

    /// 1 フレームに必ず入る tick 数が `frame_ticks` の時計で、この索引を引けるか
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

    /// 添字 `note` のノートの音。
    pub(crate) fn tone(&self, note: usize) -> Option<Tone> {
        self.table
            .tone(note)
            .map(|(pitch, velocity)| Tone { pitch, velocity })
    }

    /// 実際に回すループの長さ。
    #[must_use]
    pub const fn loop_length(&self) -> Beats {
        Beats::from_ticks(self.length)
    }

    /// `range` の先頭で鳴っているノートを [`EventList::sounding`] に、`range` の中の音になるイベントを
    /// [`EventList::events`] に入れる。返すのは、埋めた範囲 ([`crate::timeline::EventBuffer::fill_sounding`] と同じ決まり)。
    ///
    /// `range` は、時計の起点 ([`Timeline::origin`]) より前から始まってもよい: 起点より前のフレームでは拍が進まないので、
    /// イベントはすべて起点のフレーム以降に来る (`EventBuffer` と同じ)。
    ///
    /// `timeline` でこの索引を引けなければ ([`fits`](Self::fits))、何も入れずに `None`。
    pub fn fill_sounding(
        &self,
        timeline: &Timeline,
        range: FrameRange,
        list: &mut EventList,
    ) -> Option<FrameRange> {
        self.scan(timeline, range, true, list)
    }

    /// `range` の中の音になるイベントを [`EventList::events`] に入れる
    /// ([`crate::timeline::EventBuffer::fill_audible`] と同じ決まり)。先頭で鳴っているノートは入れない。
    ///
    /// `timeline` でこの索引を引けなければ ([`fits`](Self::fits))、何も入れずに `None`。
    pub fn fill_audible(
        &self,
        timeline: &Timeline,
        range: FrameRange,
        list: &mut EventList,
    ) -> Option<FrameRange> {
        self.scan(timeline, range, false, list)
    }

    /// `position` 以降にイベントがありうる最初のループの頭 (tick)。
    /// (`position` がループの頭ちょうどなら、その前の回: ループの終わりまで鳴るノートの消音が `position` に来る。)
    fn first_base(&self, position: u64) -> u64 {
        position
            .div_ceil(self.length)
            .saturating_sub(1)
            .saturating_mul(self.length)
    }

    fn scan(
        &self,
        timeline: &Timeline,
        range: FrameRange,
        with_sounding: bool,
        list: &mut EventList,
    ) -> Option<FrameRange> {
        list.clear();
        if !self.fits(timeline.whole_ticks_per_frame()) {
            return None;
        }
        if self.long.is_empty() && self.short.is_empty() {
            return Some(range);
        }
        let start = timeline.beats_at(range.start()).ticks();
        let end = timeline.beats_at(range.end()).ticks();
        let first = self.first_base(start);
        // 時計の起点より前のフレームでは拍が進まない (どのフレームの頭も、起点の拍)。そこにはフレームの境をまたぐ
        // ノートがないので、短いノートのために境を見るのは、起点のフレームから。range が起点より前から始まっていれば、
        // 先頭で鳴っている短いノートが消音するのも、range の先頭ではなく起点のフレームになる。
        let head = range.start().max(timeline.origin());
        if with_sounding {
            let EventList {
                sounding, visited, ..
            } = list;
            let mut found = |span: Span, until: Option<SampleFrame>| {
                let on = Beats::from_ticks(first + span.start);
                let off = Beats::from_ticks(first.saturating_add(span.end));
                push(
                    sounding,
                    SoundingNote {
                        note: usize::from(span.note),
                        age: timeline.frames_since(on, range.start()),
                        until: until.unwrap_or_else(|| timeline.frame_at(off)),
                    },
                );
            };
            self.long.stab(&self.table, start - first, visited, |span| {
                found(span, None);
            });
            // 先頭の境をまたいでいる短いノートは、その境のフレームで消音する (またぐ境は 1 つまで)。
            self.short
                .stab(&self.table, start - first, visited, |span| {
                    found(span, Some(head));
                });
        }

        // ループの回ごとに進む。回 1 つぶんが入らなければ、その回の頭を含むフレームの手前までで切る
        // (短いノートのぶんは、引くまで数が分からないので、その回のあいだだけ「全部が鳴る」と見積もる)。
        // 最初の 2 回は必ず入り、2 回めの終わりは range の先頭より 1 フレーム以上先にある (MIN_LOOP)。
        let mut covered = range.end();
        let mut room = EVENT_CAPACITY;
        let mut base = first;
        // 短いノートのために見る、フレームの境 (フレームと、その頭の tick)。range の先頭 (起点より前なら起点) から終わりまで。
        let mut boundaries = (!self.short.is_empty()).then(|| {
            (head.get()..=range.end().get())
                .zip(timeline.beats_from(head))
                .peekable()
        });
        while base < end {
            let (from, to) = (start.saturating_sub(base), end - base);
            let ons = between(
                &self.long_by_start,
                &self.table,
                |span| span.start,
                from,
                to,
                &mut list.visited,
            );
            let offs = between(
                &self.long_by_end,
                &self.table,
                |span| span.end,
                from,
                to,
                &mut list.visited,
            );
            if ons.len() + offs.len() + self.short_count * 2 > room {
                covered = timeline.frame_at(Beats::from_ticks(base)).min(range.end());
                break;
            }
            let before = list.events.len();
            let EventList {
                events, visited, ..
            } = &mut *list;
            // 長いノート: この回の、範囲に入る発音と消音。
            for id in ons {
                let Some(span) = self.table.span(*id, visited) else {
                    continue;
                };
                let on = Beats::from_ticks(base + span.start);
                let off = Beats::from_ticks(base.saturating_add(span.end));
                let frame = timeline.frame_at(on);
                push(
                    events,
                    Event {
                        offset: offset_in(range, frame),
                        frame,
                        beats: on,
                        kind: EventKind::On {
                            until: timeline.frame_at(off),
                        },
                        note: usize::from(span.note),
                    },
                );
            }
            for id in offs {
                let Some(span) = self.table.span(*id, visited) else {
                    continue;
                };
                let off = Beats::from_ticks(base + span.end);
                let frame = timeline.frame_at(off);
                push(
                    events,
                    Event {
                        offset: offset_in(range, frame),
                        frame,
                        beats: off,
                        kind: EventKind::Off,
                        note: usize::from(span.note),
                    },
                );
            }
            // 短いノート: この回の中にあるフレームの境ごとに、その境をまたいでいるものを引く。
            // 境の手前のフレームで発音し、境のフレームで消音する。先頭の境 (`head`) をまたいでいるものの発音と、
            // range の終わりの境をまたいでいるものの消音は、range の外。
            let loop_end = base.saturating_add(self.length);
            while let Some((frame, boundary)) = boundaries.as_mut().and_then(|boundaries| {
                boundaries.next_if(|(_, boundary)| boundary.ticks() <= loop_end)
            }) {
                let frame = SampleFrame::new(frame);
                let point = boundary.ticks().saturating_sub(base);
                self.short.stab(&self.table, point, visited, |span| {
                    if let Some(before) = frame.get().checked_sub(1).map(SampleFrame::new) {
                        if frame > head {
                            push(
                                events,
                                Event {
                                    offset: offset_in(range, before),
                                    frame: before,
                                    beats: Beats::from_ticks(base + span.start),
                                    kind: EventKind::On { until: frame },
                                    note: usize::from(span.note),
                                },
                            );
                        }
                    }
                    if frame < range.end() {
                        push(
                            events,
                            Event {
                                offset: offset_in(range, frame),
                                frame,
                                beats: Beats::from_ticks(base.saturating_add(span.end)),
                                kind: EventKind::Off,
                                note: usize::from(span.note),
                            },
                        );
                    }
                });
            }
            room = room.saturating_sub(list.events.len() - before);
            let Some(next) = base.checked_add(self.length) else {
                break;
            };
            base = next;
        }

        list.sounding.sort_unstable_by_key(|sounding| sounding.note);
        list.events
            .sort_unstable_by_key(|event| (event.beats, event.kind.rank(), event.note));
        let kept = list.events.partition_point(|event| event.frame < covered);
        list.events.truncate(kept);
        FrameRange::new(range.start(), covered).ok()
    }
}

/// 置き場の大きさを超えては入れない (確保しない)。走査は、入る数だけを入れるように範囲を切っている。
fn push<T>(items: &mut Vec<T>, item: T) {
    if items.len() < items.capacity() {
        items.push(item);
    }
}

/// [`ClipPlan`] の走査の結果の置き場。大きさは決まっていて、作るときにだけ確保する。
#[derive(Debug)]
pub struct EventList {
    events: Vec<Event>,
    sounding: Vec<SoundingNote>,
    visited: u64,
}

impl Default for EventList {
    fn default() -> Self {
        Self::new()
    }
}

impl EventList {
    #[must_use]
    pub fn new() -> Self {
        Self {
            events: Vec::with_capacity(EVENT_CAPACITY),
            sounding: Vec::with_capacity(MAX_NOTES_PER_CLIP),
            visited: 0,
        }
    }

    fn clear(&mut self) {
        self.events.clear();
        self.sounding.clear();
        self.visited = 0;
    }

    /// 最後の走査が入れたイベント。順序は [`crate::timeline`] の「イベントの順序」。
    #[must_use]
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// 最後の [`ClipPlan::fill_sounding`] の範囲の先頭で鳴っていたノート (ノートの並び順)。ほかの走査のあとは空。
    #[must_use]
    pub fn sounding(&self) -> &[SoundingNote] {
        &self.sounding
    }

    /// 最後の走査が読んだノートの数 (二分探索で比べたもの、木で見たものを含む)。
    /// 上限はモジュール先頭の「仕事の量」。
    #[must_use]
    pub const fn visited(&self) -> u64 {
        self.visited
    }
}

/// トラック 1 つの音源と、エフェクトの並び、鳴らしているクリップ。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrackPlan {
    pub(crate) id: TrackId,
    pub(crate) instrument: Instrument,
    /// 音源のあとに並ぶエフェクト (チェーンの順。[`MAX_EFFECTS`] 個まで)。
    pub(crate) effects: Vec<DevicePlan>,
    /// 鳴らしているクリップ。止まっていれば `None`。
    pub(crate) clip: Option<Arc<ClipPlan>>,
}

/// 音声スレッドに渡す、ある時点の演奏の計画。中身はモジュール先頭のコメント。
///
/// 作るのは [`Planner::plan`] (続けて作るとき。変わっていないクリップの索引を使い回す) か、[`RenderPlan::new`]。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPlan {
    generation: Generation,
    rate: SampleRate,
    bpm: Bpm,
    tracks: Vec<TrackPlan>,
}

impl RenderPlan {
    /// `project` を、`runtime` が鳴らしているもので鳴らす計画。`generation` は、`project` がどの文書のものか。
    ///
    /// `sample_rate` が対応する範囲の外なら、近いほうの端として扱う ([`crate::Engine::new`] と同じ)。
    #[must_use]
    pub fn new(
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        sample_rate: u32,
    ) -> Self {
        Planner::new(sample_rate).plan(generation, project, runtime)
    }

    /// どの文書の計画か。
    #[must_use]
    pub const fn generation(&self) -> Generation {
        self.generation
    }

    /// 何 Hz のエンジンのための計画か。違うレートのエンジンは、この計画を鳴らさない。
    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    #[must_use]
    pub const fn bpm(&self) -> Bpm {
        self.bpm
    }

    /// 鳴らしているクリップ (トラックの並び順)。
    pub fn clips(&self) -> impl Iterator<Item = &ClipPlan> {
        self.tracks.iter().filter_map(|track| track.clip.as_deref())
    }

    pub(crate) fn tracks(&self) -> &[TrackPlan] {
        &self.tracks
    }
}

/// 1 つのクリップについて控えておく索引の数。テンポを行き来して短い・長いの分かれ方 ([`ClipPlan::fits`]) が
/// 2 通りを行き来しても、作り直さずに済む数。
const KEPT_INDEXES: usize = 2;

/// 最後に作った計画で鳴らしていたクリップ 1 つの、索引の控え。
#[derive(Debug)]
struct Kept {
    /// どのクリップの索引か。索引は、クリップの ID を持つ ([`ClipPlan`]): ノートの並びを分け合う別のクリップ
    /// (複製) には、長さが同じでも使い回さない。
    clip: ClipId,
    /// 索引を作ったときのノートの並びそのもの。握っているあいだ、この `Arc` の中身は変わらない
    /// (書き換える側は `Arc::make_mut` で写しを作り、別の `Arc` になる)。だから、同じ `Arc` なら、同じノート。
    /// 中身を比べないので、Undo の枝をまたいでも取り違えない (同じ中身に戻っても、別の `Arc` なら作り直すだけ)。
    notes: Arc<Vec<Note>>,
    /// ループの長さ (拍) のビット。
    length_bits: u64,
    /// 索引 (最後に使ったものが先頭。[`KEPT_INDEXES`] 個まで)。分かれ方が違うものを、1 つずつ。
    indexes: Vec<Arc<ClipPlan>>,
}

impl Kept {
    fn is_of(&self, clip: &Clip) -> bool {
        self.clip == clip.id
            && Arc::ptr_eq(&self.notes, &clip.notes)
            && self.length_bits == clip.length_beats.to_bits()
    }

    /// `frame_ticks` の時計で引ける索引。控えになければ作り、先頭に置く。
    fn index(&mut self, clip: &Clip, frame_ticks: u64) -> Arc<ClipPlan> {
        let found = self.indexes.iter().position(|plan| plan.fits(frame_ticks));
        let plan = match found {
            Some(position) => self.indexes.remove(position),
            None => Arc::new(ClipPlan::new(clip, frame_ticks)),
        };
        self.indexes.insert(0, Arc::clone(&plan));
        self.indexes.truncate(KEPT_INDEXES);
        plan
    }
}

/// 計画を続けて作る。ノートを書き換えていないクリップは、索引を作り直さずに使い回す:
/// 音量やフィルターを動かしても、ほかのクリップを編集しても、そのクリップのノートは 1 つも読まない。
/// 書き換えたかどうかは、同じクリップ (ID) の、ノートの並びの `Arc` とループの長さが同じかどうかで決める (中身は比べない)。
/// テンポを動かして短い・長いの分かれ方が変わったときは、分かれ方ごとに [`KEPT_INDEXES`] 個まで控える。
///
/// 制御側で使う (確保する)。使い回す索引は `Arc` で前の計画と分け合うが、音声スレッドは参照を増やしも減らしもしない
/// (計画を借りて読むだけ)。
#[derive(Debug)]
pub struct Planner {
    rate: SampleRate,
    /// 最後に作った計画で鳴らしていたクリップの、索引の控え。
    kept: Vec<Kept>,
}

impl Planner {
    /// `sample_rate` が対応する範囲の外なら、近いほうの端として扱う。
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            rate: SampleRate::clamped(sample_rate),
            kept: Vec::new(),
        }
    }

    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    /// `project` を、`runtime` が鳴らしているもので鳴らす計画を作る。
    /// `runtime` が指すクリップが `project` になければ、そのトラックは鳴らない。
    #[must_use]
    pub fn plan(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
    ) -> RenderPlan {
        let bpm = Bpm::clamped(project.tempo);
        let frame_ticks = whole_ticks_per_frame(self.rate, bpm);
        let mut kept = Vec::new();
        let tracks: Vec<TrackPlan> = project
            .tracks
            .iter()
            .take(MAX_TRACKS)
            .map(|track| TrackPlan {
                id: track.id,
                instrument: track.instrument(),
                effects: track
                    .devices
                    .iter()
                    .skip(1)
                    .take(MAX_EFFECTS)
                    .map(DevicePlan::of)
                    .collect(),
                clip: runtime.playing_clip(track).map(|clip| {
                    let mut entry = self.take(clip);
                    let index = entry.index(clip, frame_ticks);
                    kept.push(entry);
                    index
                }),
            })
            .collect();
        self.kept = kept;
        RenderPlan {
            generation,
            rate: self.rate,
            bpm,
            tracks,
        }
    }

    /// `clip` の索引の控えを取り出す。なければ、空の控えを作る。
    fn take(&mut self, clip: &Clip) -> Kept {
        match self.kept.iter().position(|kept| kept.is_of(clip)) {
            Some(position) => self.kept.swap_remove(position),
            None => Kept {
                clip: clip.id,
                notes: Arc::clone(&clip.notes),
                length_bits: clip.length_beats.to_bits(),
                indexes: Vec::new(),
            },
        }
    }
}
