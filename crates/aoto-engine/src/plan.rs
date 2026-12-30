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
//! - **エフェクトの状態の置き場 ([`crate::chain`] の「置き場は、制御側が、要るぶんだけ確保する」)。** 計画のデバイスと
//!   ちょうど同じだけのまっさらな置き場で、鳴らすエンジンが 1 度だけ受け取る。
//! - **サンプラーの音 ([`aoto_pcm::Sample`])。** 計画が持つのは手がかりで、写しても音は動かない。発音は、手がかりを写して読む:
//!   計画を捨てても、鳴っている音は残る。解放は、置き場のある制御側だけでする ([`aoto_pcm`])。
//! - **トラックのストリップと、マスターの音量 ([`crate::strip`])。** ミュートとソロは、聞こえるかどうかの 1 つに決めてある。
//! - **起動と停止の依頼 ([`crate::launch`]) と、それが鳴らすクリップ ([`ClipPlan`])。**ノートの位置は tick にして並べてあり、
//!   索引がついている。ID を引くのも、浮動小数の拍を tick にするのも、作るときに済んでいる。
//! - **フォローアクションで移りうるトラックの、クリップすべて ([`Cell`])。** どれを、いつ鳴らすかは、エンジンがその中で決める
//!   (制御側の答えを待たない)。フォローアクションのないトラックでは、空。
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
//! 索引からイベントを取り出すのは [`crate::scheduler`] (並べ替えも、置き場への書き込みもしない)。
//! ノートの位置を読む道は 1 つだけで、読むたびに数える (`table` モジュール。数えずには読めない)。
//!
//! 鳴っている発音が「自分のノートが、まだ計画にあるか」を確かめるために、ノートを ID で引く列も持つ
//! ([`ClipPlan::find`])。
//!
//! # 同じ計画かどうか
//!
//! 計画は、作るたびに違う印 ([`RenderPlan::stamp`]) を持つ。エンジンは、前のブロックと同じ印の計画なら、
//! トラックの置き場・エフェクトの並び・鳴っている発音を、合わせ直さない (中身は変わらないと分かっている)。
//! 印が違えば、中身を比べて合わせる: 中身が同じ別の計画に取り替えても、出力は 1 ビットも変わらない。
//!
//! # 確保
//!
//! 確保するのは、計画を作るとき ([`Planner::plan`]、[`RenderPlan::new`]) だけ。
//! 計画の解放は、作った側 (制御側) でする ([`crate::exchange`])。

use std::collections::BTreeMap;
use std::ops::{ControlFlow, Range};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use aoto_core::{
    Beats, Bpm, ChainPart, Clip, ClipContent, ClipId, Device, DeviceId, EmptySlots, Envelope,
    FollowAction, Generation, Host, LaunchAction, LaunchQuantize, Monitor, Note, NoteId, Project,
    Runtime, SampleRate, SceneFollow, SceneId, TimeSignature, Track, TrackId, MAX_NOTES_PER_CLIP,
    MAX_TRACKS, TICKS_PER_BEAT,
};
use aoto_pcm::{Sample, Samples};

use crate::chain::{effects_of, Chain, DevicePlan, LayoutPlan, Layouts, Racks, Tanks, MAX_ALIVE};
use crate::envelope::{Lanes, Score, TrackLanes};
use crate::lfo::{SongClock, TrackMods};
use crate::names::{name, named, Names, NoteNames};
use crate::notes::NoteChain;
use crate::route::{self, Cue, EdgePlan, Port};
use crate::song::Row;
use crate::stream::Flow;
use crate::strip::StripPlan;

#[cfg(doc)]
use crate::timeline::Timeline;
use crate::timeline::{whole_ticks_per_frame, Playback};
use crate::transport::TransportPlan;
use crate::voices::{Choke, Dials, Lender, Patch, Source};

// ノートの添字を 16 bit で持つ (索引の大きさを、ノート 1 つにつき数十バイトに抑える)。
const _: () = assert!(
    MAX_NOTES_PER_CLIP < NONE as usize,
    "クリップのノートの添字が 16 bit に入りません。plan.rs の Id を広げてください"
);

/// [`ClipPlan`] の中でのノートの添字 (クリップの中の並び順)。
pub(crate) type Id = u16;
/// 「ない」の印 (木の子)。
const NONE: Id = Id::MAX;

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
pub(crate) struct StabTree {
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

    pub(crate) const fn is_empty(&self) -> bool {
        self.root == NONE
    }

    /// `start < point <= end` のノートを `found` に渡す (順は決まっていない)。読んだノートの数を `visited` に足す。
    pub(crate) fn stab(
        &self,
        table: &Table,
        point: u64,
        visited: &mut u64,
        mut found: impl FnMut(Span),
    ) {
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
    heard: u128,
    /// トラックのドラムの、鳴らせるパッド。
    chokes: Vec<Choke>,
    /// ノートごとの、同じパッドか同じ組のパッドに止められる tick (止められなければ `u64::MAX`)。`chokes` がなければ、空。
    hushed: Vec<u64>,
    /// 長いノートのうち音になるもの (`heard`) を、発音の tick の順 (同じならノートの並び順) に。
    pub(crate) long_by_start: Vec<Id>,
    /// 長いノートすべてを、消音の tick の順 (同じならノートの並び順) に。もう音にならない高さのノートも入れる: 値を変える前に
    /// 鳴り始めた音も、自分の終わりで離れる。
    pub(crate) long_by_end: Vec<Id>,
    pub(crate) short: StabTree,
    /// 長いノートを、「発音がある tick より前で、消音がある tick 以降のもの」で引く木 (`long_by_start` の上)。
    /// 途中から鳴らすノートを探すのに使う ([`under_way`](Self::under_way))。
    long_latest: Latest,
    /// ノートを、ID の順に。
    by_id: Vec<Id>,
    /// 短いノートのうち、いちばん長いものの長さ (なければ 0)。
    longest_short: u64,
    /// 長いノートのうち、いちばん短いものの長さ (なければ `u64::MAX`)。
    shortest_long: u64,
    /// オーディオクリップの音。ノートのクリップは `None` (トラックの音源で鳴る)。
    own: Option<Source>,
}

impl ClipPlan {
    /// `clip` の索引を、1 フレームに必ず入る tick 数が `frame_ticks` の時計のために作る。オーディオクリップは鳴らない
    /// (音を渡していない)。
    #[must_use]
    pub fn new(clip: &Clip, frame_ticks: u64) -> Self {
        Self::indexed(clip, (clip.id, None), frame_ticks, (None, &Ear::ALL))
    }

    /// [`new`](Self::new) と同じだが、オーディオクリップは `patch` の音を鳴らし、発音するのは `ear` に聞こえるものだけ。
    ///
    /// オーディオクリップは、クリップの頭から終わりまで鳴るノート 1 つとして引く: 起動・折り返し・頭出し・停止がどのフレームで
    /// 起きるかは、ノートと同じところ ([`crate::scheduler`]) が決める。
    fn indexed(
        clip: &Clip,
        (name, notes): Named<'_>,
        frame_ticks: u64,
        (patch, ear): (Option<Patch>, &Ear),
    ) -> Self {
        let heard = ear.pitches;
        let playback = Playback::looping(clip);
        let entries: Vec<Entry> = match &clip.content {
            ClipContent::Notes(_) => {
                let own = playback.notes().iter();
                let own = own.map(|note| Entry {
                    id: named(notes, note.id),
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
        let sorted_by = |key: fn(&Span) -> u64| -> Vec<Id> {
            let mut spans = long.clone();
            spans.sort_unstable_by_key(|span| (key(span), span.note));
            spans.iter().map(|span| span.note).collect()
        };
        let length_of = |span: &Span| span.end - span.start;
        let mut by_id: Vec<Id> = (0..NONE).take(entries.len()).collect();
        by_id.sort_unstable_by_key(|id| entries.get(usize::from(*id)).map(|entry| (entry.id, *id)));
        let mut long_by_start = sorted_by(|span| span.start);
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
            long_by_end: sorted_by(|span| span.end),
            longest_short: short.iter().map(length_of).max().unwrap_or(0),
            shortest_long: long.iter().map(length_of).min().unwrap_or(u64::MAX),
            short: StabTree::new(short),
            by_id,
            heard,
            hushed: hushed(&entries, &ear.chokes),
            chokes: ear.chokes.clone(),
            table: Table::new(entries),
            own: clip.audio().map(|_| Source::Reel(patch)),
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

    /// `note` が、この索引で長いノート (必ずフレームの境をまたぐ) か。
    pub(crate) const fn is_long(&self, note: &PlannedNote) -> bool {
        note.sounds() && note.end - note.start >= self.shortest_long
    }

    /// 拍 `position` (tick) で鳴っている途中で、次のフレームでも鳴っている**長い**ノートを、発音の順
    /// (同じなら並び順。[`Order::Newest`] なら、その逆) に `limit` 個まで `found` に渡す (添字、ノート、発音の tick)。`next` は、次のフレームの頭の拍:
    /// 消音がそれより前のノート (このフレームで消音する) は、渡さない。短いノートも、鳴っていても次のフレームまでに
    /// 消音するので、渡さない。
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
struct Ear {
    /// 音になる高さの旗 ([`NoteChain::heard`])。
    pitches: u128,
    /// ドラムの、鳴らせるパッド。ノートのデバイスがあれば、どのパッドに届くかが分からないので、空。
    chokes: Vec<Choke>,
}

impl Ear {
    const ALL: Self = Self {
        pitches: u128::MAX,
        chokes: Vec::new(),
    };

    fn of(notes: &NoteChain, source: &Source) -> Self {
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

/// トラック 1 つのチェーンの 3 つの部分 (ノートの加工、音源、音の加工) と、起動の依頼。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrackPlan {
    pub(crate) id: TrackId,
    /// 音源の前: ノートの加工 ([`crate::notes`])。
    pub(crate) notes: NoteChain,
    /// 音源。
    pub(crate) source: Source,
    /// 音源の値のうち、鳴っているノートの音も変えるもの。
    pub(crate) dials: Dials,
    /// 録音の対象か。弾いた音 ([`crate::live`]) が鳴る。
    pub(crate) armed: bool,
    /// 入力の音を、いつ聞くか。アームも見てある: `Auto` なら、クリップが鳴っていないあいだ。
    pub(crate) monitor: Monitor,
    /// 最後に録音の対象から外れたときの世代 (`aoto_core::Runtime::disarmed_at`)。当てた世代がこれより小さければ、弾いた音を離す。
    pub(crate) disarmed: u64,
    /// 音源の後ろ: 音の加工 (チェーンの順。[`crate::chain::MAX_EFFECTS`] 個まで)。
    pub(crate) effects: Vec<DevicePlan>,
    /// `effects` の、並列のところ。
    pub(crate) layout: LayoutPlan,
    pub(crate) strip: StripPlan,
    /// 音の行き先 (センド、最後に出力)。先は、いつもこのトラックより後ろ ([`crate::route`])。
    pub(crate) edges: Vec<EdgePlan>,
    /// チェーンに入るまでの、音の遅れ。
    pub(crate) arrived: u32,
    /// 鳴らすことになっている起動の世代 (`aoto_core::Runtime::launch_of`)。書き出しは、これを鳴らす。
    pub(crate) standing: Option<u64>,
    /// 起動と停止の依頼 (世代の順)。いま鳴っているものの依頼も入っている ([`crate::launch`])。
    pub(crate) launches: Vec<PlannedLaunch>,
    /// クリップを置けるか (リターンとグループは、置けない)。置けないトラックは、行が移っても、何も変わらない。
    pub(crate) has_clips: bool,
    /// フォローアクションで移りうるクリップ。移りえないトラックでは空。
    pub(crate) cells: Cells,
    /// 曲の配置。鳴らすかどうかは、エンジンが、トラックの出所 ([`crate::launch::Source`]) で決める。
    pub(crate) song: Row,
    /// クリップのエンベロープ。
    pub(crate) lanes: TrackLanes,
    /// LFO。
    pub(crate) mods: TrackMods,
}

/// トラックのクリップ 1 つと、そのフォローアクション。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cell {
    /// シーンの位置 (0 始まり)。
    pub(crate) scene: usize,
    pub(crate) clip: Arc<ClipPlan>,
    pub(crate) follow: Option<PlannedFollow>,
    /// 空きスロットをはさまずに続いているクリップの組 ([`Cells`] の中の範囲)。自分も入っている。
    pub(crate) group: Range<usize>,
    /// 1 度消えて戻ったときの世代 (なければ 0。`aoto_core::Runtime::returned_at`)。当てた世代がこれより小さければ、
    /// いまここへ移って鳴っているのは、消える前のもの。
    pub(crate) returned: u64,
}

/// フォローアクションと、その間隔 (クリップの長さと拍子から、作るときに決める)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlannedFollow {
    pub(crate) every: Beats,
    pub(crate) action: FollowAction,
}

/// トラックのクリップ (シーンの順。空きスロットは入らない)。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Cells {
    all: Vec<Cell>,
    /// ID の順に、`all` の中の位置。
    by_id: Vec<(ClipId, usize)>,
}

impl Cells {
    /// `track` のクリップすべて。`index` は、クリップの索引を作るか、控えから出す。
    fn of(
        track: &Track,
        runtime: &Runtime,
        signature: TimeSignature,
        mut index: impl FnMut(&Clip) -> Arc<ClipPlan>,
    ) -> Self {
        let mut all = Vec::new();
        let slots: Vec<(usize, &Option<Clip>)> = track.clips.iter().enumerate().collect();
        for group in slots.split(|(_, slot)| slot.is_none()) {
            let range = all.len()..all.len() + group.len();
            let clips = group
                .iter()
                .filter_map(|(at, slot)| Some((*at, slot.as_ref()?)));
            all.extend(clips.map(|(scene, clip)| {
                let plan = index(clip);
                let follow = clip.launch.follow.map(|action| PlannedFollow {
                    every: action.every(plan.loop_length(), signature),
                    action,
                });
                Cell {
                    scene,
                    clip: plan,
                    follow,
                    group: range.clone(),
                    returned: runtime.returned_at(clip.id),
                }
            }));
        }
        let ids = all.iter().map(|cell| cell.clip.id());
        let mut by_id: Vec<(ClipId, usize)> = ids.zip(0..).collect();
        by_id.sort_unstable();
        Self { all, by_id }
    }

    pub(crate) fn get(&self, place: usize) -> Option<&Cell> {
        self.all.get(place)
    }

    /// シーンの位置 `scene` にあるクリップ。
    pub(crate) fn at_scene(&self, scene: usize) -> Option<&Cell> {
        let found = self.all.binary_search_by_key(&scene, |cell| cell.scene);
        self.get(found.ok()?)
    }

    /// クリップ `clip` の位置。
    pub(crate) fn place(&self, clip: ClipId) -> Option<usize> {
        let found = self.by_id.binary_search_by_key(&clip, |(id, _)| *id);
        Some(self.by_id.get(found.ok()?)?.1)
    }

    pub(crate) fn find(&self, clip: ClipId) -> Option<&Cell> {
        self.get(self.place(clip)?)
    }
}

/// 計画の中の、行の起動の依頼 1 つ (`aoto_core::RowRequest`)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlannedRow {
    pub(crate) launch: u64,
    pub(crate) scene: Option<SceneId>,
    pub(crate) ends: bool,
    pub(crate) quantize: LaunchQuantize,
    pub(crate) seeks: u64,
    pub(crate) pressed: Option<u64>,
}

/// シーン 1 つと、行のフォローアクション。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedScene {
    pub(crate) id: SceneId,
    pub(crate) follow: Option<PlannedRowFollow>,
    /// クリップが 1 つでもある行の、途切れない並び (シーンの位置)。自分も入っている。空の行は、自分だけ。
    pub(crate) group: Range<usize>,
    /// 1 度消えて戻ったときの世代 ([`Cell::returned`] と同じ)。
    pub(crate) returned: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlannedRowFollow {
    pub(crate) every: Beats,
    pub(crate) action: SceneFollow,
}

/// 起動した行のためのもの ([`crate::row`])。行が進んでも待ってもいなければ、空: シーンを並べ替えても、計画は変わらない。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Rows {
    pub(crate) requests: Vec<PlannedRow>,
    pub(crate) scenes: Vec<PlannedScene>,
    /// ID の順に、`scenes` の中の位置。
    by_id: Vec<(SceneId, usize)>,
    /// 行が移った先の空のスロットで、トラックを止めるか。
    pub(crate) stops: bool,
}

impl Rows {
    fn of(project: &Project, runtime: &Runtime) -> Self {
        if !runtime.has_row() {
            return Self::default();
        }
        let requests = runtime.rows().iter().map(|own| PlannedRow {
            launch: own.launch,
            scene: own.scene,
            ends: own.ends,
            quantize: own.quantize,
            seeks: own.seeks,
            pressed: own.pressed,
        });
        let filled = |at: usize| {
            let mut tracks = project.tracks.iter();
            tracks.any(|own| own.clips.get(at).is_some_and(Option::is_some))
        };
        let filled: Vec<bool> = (0..project.scenes.len()).map(filled).collect();
        let mut groups = Vec::with_capacity(filled.len());
        for run in filled.chunk_by(|a, b| *a && *b) {
            let range = groups.len()..groups.len() + run.len();
            groups.extend(run.iter().map(|_| range.clone()));
        }
        let signature = project.transport.time_signature;
        let scenes = project.scenes.iter().zip(groups);
        let ids = project.scenes.iter().map(|own| own.id);
        let mut by_id: Vec<(SceneId, usize)> = ids.zip(0..).collect();
        by_id.sort_unstable();
        Self {
            requests: requests.collect(),
            scenes: scenes
                .map(|(own, group)| PlannedScene {
                    id: own.id,
                    follow: own.follow.map(|action| PlannedRowFollow {
                        every: action.every(signature),
                        action,
                    }),
                    group,
                    returned: runtime.scene_returned_at(own.id),
                })
                .collect(),
            by_id,
            stops: project.launch.empty_slots == EmptySlots::Stop,
        }
    }

    /// `scene` の位置と、その中身。
    pub(crate) fn find(&self, scene: SceneId) -> Option<(usize, &PlannedScene)> {
        let found = self.by_id.binary_search_by_key(&scene, |(id, _)| *id);
        let place = self.by_id.get(found.ok()?)?.1;
        Some((place, self.scenes.get(place)?))
    }
}

impl TrackPlan {
    /// 出力の先に入るときの、音の遅れ。
    pub(crate) fn out_late(&self) -> u32 {
        let mut outs = self.edges.iter().filter(|edge| edge.port == Port::Out);
        outs.next().map_or(0, |edge| edge.late)
    }

    /// 音源から、どこかの値が時計を読む、いちばん遅いところまでの遅れ: チェーンの出口か、道の先。
    pub(crate) fn latest(&self) -> u32 {
        let delays: Vec<u32> = self.effects.iter().map(|device| device.delay).collect();
        let chain = self.arrived + self.layout.leaves(&delays);
        let ends = self.edges.iter().map(|edge| edge.late);
        ends.fold(chain, u32::max)
    }

    /// 世代が `launch` の依頼。
    pub(crate) fn find(&self, launch: u64) -> Option<&PlannedLaunch> {
        self.launches.iter().find(|entry| entry.launch == launch)
    }
}

/// 計画の中の、起動か停止の依頼 1 つ (`aoto_core::LaunchRequest`)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedLaunch {
    pub(crate) launch: u64,
    pub(crate) deed: Deed,
    pub(crate) quantize: LaunchQuantize,
    /// 依頼したときの、頭出しの世代。
    pub(crate) seeks: u64,
    /// パッドで押した時刻 (ホストの時計、ナノ秒)。
    pub(crate) pressed: Option<u64>,
    /// フォローアクションが移した先 (制御側が知っているもの)。書き出しだけが使う。
    moved: Option<ClipId>,
}

/// 依頼の中身 (`aoto_core::LaunchAction`)。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Deed {
    Start(Arc<ClipPlan>),
    Stop,
    /// 曲に戻す。
    Return,
    /// この世代の起動を取り下げる。
    Withdraw(u64),
    Cancelled,
    Cut,
}

/// 音声スレッドに渡す、ある時点の演奏の計画。中身はモジュール先頭のコメント。
///
/// 作るのは [`Planner::plan`] (続けて作るとき。変わっていないクリップの索引を使い回す) か、[`RenderPlan::new`]。
#[derive(Debug)]
pub struct RenderPlan {
    stamp: Stamp,
    generation: Generation,
    rate: SampleRate,
    bpm: Bpm,
    transport: TransportPlan,
    /// マスターの音量 (dB)。
    master_db: f32,
    /// マスターの、曲の線。
    master_lanes: TrackLanes,
    /// 音がマスターの音量に着くまでの遅れ (どのトラックも同じ)。
    mixed: u32,
    /// マスターの、音量のあとのエフェクト。
    master: Vec<DevicePlan>,
    /// `master` の、並列のところ。
    master_layout: LayoutPlan,
    /// 入っている依頼の世代の、いちばん大きいもの (`aoto_core::Runtime::launches`)。
    launches: u64,
    /// 起動した行のためのもの。
    rows: Rows,
    /// フォローアクションの選び方の種。
    follow_seed: u32,
    /// 処理の順 ([`crate::route`])。リターンもグループもなければ、ID の順。
    tracks: Vec<TrackPlan>,
    /// 音がマスターのチェーンを出るまでの遅れ (どのトラックも同じ)。
    latency: u32,
    /// 計画を受け取るエンジンが、前の計画と突き合わせるための索引。
    index: Index,
    /// エフェクトの置き場。鳴らすエンジンが、1 度だけ受け取る ([`crate::chain`])。
    racks: Racks,
    /// 1 度だけの計画 ([`RenderPlan::with_samples`]) が貸した写し。続けて作る計画では [`Planner`] が持つ。最後に手放すよう、最後に置く。
    /// 写し ([`Clone`]) とは分け合う: どちらを先に捨てても、残ったほうが最後に手放す。
    lender: Option<Arc<Lender>>,
}

/// ID の順に並べた、トラックの位置と、鍵のあるデバイスの置き場の番号。計画を受け取るときに、音声スレッドが全部を見て回らない。
#[derive(Debug, Clone)]
pub(crate) struct Index {
    tracks: Vec<(TrackId, usize)>,
    cues: Vec<(DeviceId, usize)>,
}

impl Index {
    fn of(tracks: &[TrackPlan], master: &[DevicePlan]) -> Self {
        let ids = tracks.iter().map(|track| track.id);
        let mut places: Vec<_> = ids.zip(0..).collect();
        places.sort_unstable();
        let devices = tracks.iter().flat_map(|track| &track.effects);
        let devices = devices.chain(master);
        let mut cues: Vec<_> = devices
            .filter_map(|device| Some((device.id, device.cue?)))
            .collect();
        cues.sort_unstable();
        Self {
            tracks: places,
            cues,
        }
    }

    /// トラックの、処理の順の中の位置。
    pub(crate) fn place(&self, track: TrackId) -> Option<usize> {
        let found = self.tracks.binary_search_by_key(&track, |(id, _)| *id);
        Some(self.tracks.get(found.ok()?)?.1)
    }

    /// デバイスの鍵の置き場の番号。鍵がないか、デバイスがなければ `None`。
    pub(crate) fn cue(&self, device: DeviceId) -> Option<usize> {
        let found = self.cues.binary_search_by_key(&device, |(id, _)| *id);
        Some(self.cues.get(found.ok()?)?.1)
    }
}

/// トラックごとの、まっさらな置き場。最後が、マスターのもの。
fn racks(
    tracks: &[TrackPlan],
    (master, layout): (&[DevicePlan], &LayoutPlan),
    (lanes, mixed): (&TrackLanes, u32),
    tanks: &mut Tanks,
    rate: SampleRate,
) -> Racks {
    let devices = tracks.iter().flat_map(|track| &track.effects);
    let devices = devices.chain(master);
    let keyed = devices.filter_map(|device| device.cue).max();
    let cues = keyed.map_or(0, |last| last + 1);
    let chains = tracks.iter().map(|track| {
        let sound = (&*track.effects, &track.layout, &*track.edges);
        let lanes = track.lanes.targets().iter().copied();
        let driven: Vec<aoto_core::Automated> = lanes.chain(track.mods.targets()).collect();
        (Host::Track(track.id), sound, driven, track.arrived)
    });
    let chains = chains.chain([(
        Host::Master,
        (master, layout, &[][..]),
        lanes.targets().to_vec(),
        mixed,
    )]);
    let chains = chains.map(|(host, (effects, layout, edges), driven, arrived)| {
        Chain::new(host, (effects, layout), edges, &driven, tanks, rate).fed_after(arrived)
    });
    let latest: Vec<u32> = tracks.iter().map(TrackPlan::latest).collect();
    let scores = tracks.iter().zip(&latest);
    let scores = scores.map(|(track, late)| Score::new(&track.lanes, *late));
    let delays: Vec<u32> = master.iter().map(|device| device.delay).collect();
    let scores = scores.chain([Score::of_master(lanes, mixed + layout.leaves(&delays))]);
    let housing = (
        chains.collect(),
        (0..cues).map(|_| Cue::new()).collect(),
        tracks.iter().map(|track| Flow::new(&track.notes)).collect(),
        scores.collect(),
        SongClock::new(latest.iter().copied().max().unwrap_or(0)),
    );
    Racks::new(tanks.home(), housing)
}

#[cfg(test)]
mod again;
#[cfg(test)]
mod exit;
#[cfg(test)]
mod loops;

#[cfg(test)]
impl RenderPlan {
    /// [`new`](Self::new) と同じだが、並列のところは `layouts`。
    pub(crate) fn laid_out(
        project: &Project,
        runtime: &Runtime,
        layouts: &Layouts,
        sample_rate: u32,
    ) -> Self {
        let mut planner = Planner::new(sample_rate);
        let playing = (runtime, &Samples::NONE);
        planner.tanks.begin(Generation::FIRST);
        planner.compile(Generation::FIRST, project, playing, layouts)
    }
}

/// 中身も印も同じ計画に、まだ誰も受け取っていない置き場をつける: 1 つの計画を 2 つのエンジンで鳴らすときは、写しを渡す。
impl Clone for RenderPlan {
    fn clone(&self) -> Self {
        Self {
            stamp: self.stamp,
            generation: self.generation,
            rate: self.rate,
            bpm: self.bpm,
            transport: self.transport,
            master_db: self.master_db,
            master_lanes: self.master_lanes.clone(),
            mixed: self.mixed,
            master: self.master.clone(),
            master_layout: self.master_layout.clone(),
            launches: self.launches,
            rows: self.rows.clone(),
            follow_seed: self.follow_seed,
            tracks: self.tracks.clone(),
            index: self.index.clone(),
            latency: self.latency,
            // 長い履歴も、別に確保する: 2 つのエンジンが、同じ置き場に書かない。
            racks: racks(
                &self.tracks,
                (&self.master, &self.master_layout),
                (&self.master_lanes, self.mixed),
                &mut Tanks::default(),
                self.rate,
            ),
            lender: self.lender.clone(),
        }
    }
}

/// 計画の印。作るたびに違う値になる (写し [`Clone`] は、中身が同じなので同じ印)。
///
/// 同じ印の計画は、中身が同じ。印が違っても中身が同じことはある (エンジンは、そのとき中身を比べる)。
///
/// あとから作った計画の印ほど大きい (制御側は、送った計画かそれより新しいものが当たったことを、大小で確かめる)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp(u64);

/// 次の印。数えるだけで、待たない (ロックではない)。計画を作るのは制御側。
/// 0 は、どの計画のものでもない: まだ計画を読んでいないところの印 ([`crate::envelope::Cursor`])。
static NEXT_STAMP: AtomicU64 = AtomicU64::new(1);

impl Stamp {
    fn next() -> Self {
        Self(NEXT_STAMP.fetch_add(1, Ordering::Relaxed))
    }

    /// 数として (音声スレッドが、原子変数で書くため)。[`from_raw`](Self::from_raw) で戻る。
    #[must_use]
    pub const fn to_raw(self) -> u64 {
        self.0
    }

    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

/// 中身を比べる (印は比べない: 同じ入力から 2 度作った計画は、等しい)。
impl PartialEq for RenderPlan {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            stamp: _,
            generation,
            rate,
            bpm,
            transport,
            master_db,
            master_lanes,
            mixed,
            master,
            master_layout,
            launches,
            rows,
            follow_seed,
            tracks,
            latency,
            // `tracks` と `master` から決まる。
            index: _,
            racks: _,
            lender: _,
        } = self;
        (
            generation,
            rate,
            bpm,
            transport,
            (master, master_layout, master_lanes, mixed),
            (launches, rows, follow_seed),
            tracks,
            latency,
        ) == (
            &other.generation,
            &other.rate,
            &other.bpm,
            &other.transport,
            (
                &other.master,
                &other.master_layout,
                &other.master_lanes,
                &other.mixed,
            ),
            (&other.launches, &other.rows, &other.follow_seed),
            &other.tracks,
            &other.latency,
        ) && master_db.to_bits() == other.master_db.to_bits()
    }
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
        Self::with_samples(generation, project, runtime, &Samples::NONE, sample_rate)
    }

    /// [`new`](Self::new) と同じだが、サンプラーが `samples` の音を鳴らす。
    ///
    /// ワープの写しは、この計画が持つ。鳴らしたエンジンを先に捨てれば、すべて解放される (計画を先に捨てると、鳴っている写しは
    /// 置いていかれる: 音声スレッドに解放させない)。
    #[must_use]
    pub fn with_samples(
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        samples: &Samples,
        sample_rate: u32,
    ) -> Self {
        let (planner, plan) = Planner::starting(sample_rate, generation, project, runtime, samples);
        Self {
            lender: Some(Arc::new(planner.lender)),
            ..plan
        }
    }

    /// この計画の印。前のブロックと同じ印なら、同じ計画。
    #[must_use]
    pub const fn stamp(&self) -> Stamp {
        self.stamp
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

    /// トランスポートのぶん (再生しているか、世代、ループ、メトロノーム)。
    #[must_use]
    pub const fn transport(&self) -> &TransportPlan {
        &self.transport
    }

    /// 保存されたループを使わない計画にする (曲の書き出し)。
    pub(crate) fn without_loop(mut self) -> Self {
        self.transport.loop_range = None;
        self
    }

    /// 書き出し用の計画 (印は新しくなる): 曲の頭 (拍 0) から再生する。再生の状態のうち、停止・頭出し・カウントインは
    /// 捨てる (起動中のアプリの再生位置は、書き出しに影響しない)。メトロノームは、`click` のときだけ
    /// 入れる (プロジェクトの設定で切ってあっても、入れる)。
    #[must_use]
    pub fn for_export(mut self, click: bool) -> Self {
        self.stamp = Stamp::next();
        self.transport = TransportPlan {
            loop_range: self.transport.loop_range,
            signature: self.transport.signature,
            click,
            click_gain: self.transport.click_gain,
            ..TransportPlan::PLAYING
        };
        // 行も、最後に起動したものを、はじめから。
        self.rows.requests = self.rows.requests.pop().into_iter().collect();
        for entry in &mut self.rows.requests {
            entry.quantize = LaunchQuantize::None;
            entry.seeks = 0;
        }
        // 鳴らすことになっているものだけを、はじめから鳴っていたものとして鳴らす (境界を待っていても、待たない)。
        for track in &mut self.tracks {
            let standing = track.standing;
            track
                .launches
                .retain(|entry| Some(entry.launch) == standing);
            for entry in &mut track.launches {
                entry.quantize = LaunchQuantize::None;
                entry.seeks = 0;
                // 起動したクリップが消えていて、移った先だけが鳴っているなら、移った先から始める。
                let moved = entry.moved.and_then(|clip| track.cells.find(clip));
                if let (Deed::Cancelled, Some(cell)) = (&entry.deed, moved) {
                    entry.deed = Deed::Start(Arc::clone(&cell.clip));
                }
            }
        }
        self
    }

    /// 続きの計画 (印は新しくなる): すべてのトラックを、当てたフレームで止める (`track-stop-now` と同じ)。曲の時計は進み続け、
    /// メトロノームの次の拍は鳴らない。ほかは何も変わらない。
    pub(crate) fn stopping(&self) -> Self {
        let mut own = self.clone();
        own.stamp = Stamp::next();
        own.transport.click = false;
        own.launches = self.launches.saturating_add(1);
        for track in &mut own.tracks {
            track.launches.push(PlannedLaunch {
                launch: own.launches,
                deed: Deed::Stop,
                quantize: LaunchQuantize::None,
                seeks: own.transport.seeks,
                pressed: None,
                moved: None,
            });
        }
        own
    }

    pub(crate) const fn rows(&self) -> &Rows {
        &self.rows
    }

    pub(crate) const fn master_db(&self) -> f32 {
        self.master_db
    }

    pub(crate) const fn master_lanes(&self) -> &TrackLanes {
        &self.master_lanes
    }

    /// 音がマスターの音量に着くまでの遅れ。
    pub(crate) const fn mixed_after(&self) -> u32 {
        self.mixed
    }

    /// 起動の依頼が指すクリップ (トラックの並び順、依頼の順)。
    pub fn clips(&self) -> impl Iterator<Item = &ClipPlan> {
        let launches = self.tracks.iter().flat_map(|track| &track.launches);
        launches.filter_map(|entry| match &entry.deed {
            Deed::Start(clip) => Some(&**clip),
            Deed::Stop | Deed::Return | Deed::Withdraw(_) | Deed::Cancelled | Deed::Cut => None,
        })
    }

    pub(crate) const fn launches(&self) -> u64 {
        self.launches
    }

    pub(crate) const fn follow_seed(&self) -> u32 {
        self.follow_seed
    }

    /// 音がマスターのチェーンを出るまでの遅れ (フレーム)。どのトラックの音も、起きるフレームから、これだけ遅れて出る。
    #[must_use]
    pub const fn latency_frames(&self) -> u32 {
        self.latency
    }

    pub(crate) const fn index(&self) -> &Index {
        &self.index
    }

    pub(crate) const fn racks(&self) -> &Racks {
        &self.racks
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
    /// 索引を作ったときのクリップの中身。ノートの並びは、握っているあいだ、この `Arc` の中身が変わらない
    /// (書き換える側は `Arc::make_mut` で写しを作り、別の `Arc` になる)。だから、同じ `Arc` なら、同じノート。
    /// 中身を比べないので、Undo の枝をまたいでも取り違えない (同じ中身に戻っても、別の `Arc` なら作り直すだけ)。
    content: ClipContent,
    /// 索引を作ったときの、オーディオクリップの音。
    sample: Option<Sample>,
    /// ループの長さ (拍) のビット。
    length_bits: u64,
    /// 索引 (最後に使ったものが先頭。[`KEPT_INDEXES`] 個まで)。分かれ方か、音になる高さが違うものを、1 つずつ。
    indexes: Vec<Arc<ClipPlan>>,
}

/// クリップの名前と、ノートの名前 ([`crate::names`])。
type Named<'a> = (ClipId, Option<&'a NoteNames>);

impl Kept {
    fn is_of(&self, clip: &Clip, sample: Option<&Sample>) -> bool {
        let same = match (&self.content, &clip.content) {
            (ClipContent::Notes(own), ClipContent::Notes(notes)) => Arc::ptr_eq(own, notes),
            (ClipContent::Audio(own), ClipContent::Audio(audio)) => {
                own == audio && self.sample.as_ref() == sample
            }
            (ClipContent::Notes(_), ClipContent::Audio(_))
            | (ClipContent::Audio(_), ClipContent::Notes(_)) => false,
        };
        same && self.length_bits == clip.length_beats.to_bits()
    }

    /// `frame_ticks` の時計で引ける索引。控えになければ作り、先頭に置く。
    fn index(
        &mut self,
        (clip, named): (&Clip, Named<'_>),
        (frame_ticks, ear): (u64, &Ear),
        (rate, lender): (SampleRate, &mut Lender),
    ) -> Arc<ClipPlan> {
        let usable = |plan: &Arc<ClipPlan>| {
            plan.fits(frame_ticks) && plan.heard == ear.pitches && plan.chokes == ear.chokes
        };
        let found = self.indexes.iter().position(usable);
        let plan = if let Some(position) = found {
            self.indexes.remove(position)
        } else {
            let sound = clip.audio().zip(self.sample.as_ref());
            let patch = sound.and_then(|(audio, sample)| {
                let mut patch =
                    Patch::of_clip(audio, sample, rate, |warp| Some(lender.lend(warp)))?;
                patch.prepare(lender);
                Some(patch)
            });
            Arc::new(ClipPlan::indexed(clip, named, frame_ticks, (patch, ear)))
        };
        self.indexes.insert(0, Arc::clone(&plan));
        self.indexes.truncate(KEPT_INDEXES);
        plan
    }
}

/// 前の計画と、いま作っている計画の、線の控え。
#[derive(Debug, Default)]
struct KeptLanes {
    before: BTreeMap<ClipId, KeptLane>,
    now: BTreeMap<ClipId, KeptLane>,
    /// 曲の時間の線。
    song_before: BTreeMap<Host<TrackId>, KeptLane>,
    song_now: BTreeMap<Host<TrackId>, KeptLane>,
}

/// クリップ 1 つか、トラック 1 つの曲の線と、それを作ったもの。点の並びは `Arc` で握っているので、同じ `Arc` なら同じ点 ([`Kept::content`] と同じ)。
#[derive(Debug)]
struct KeptLane {
    envelopes: Vec<Envelope>,
    /// クリップの長さ。曲の線では、0 のまま。
    length_bits: u64,
    bpm: Bpm,
    lanes: Arc<Lanes>,
}

impl KeptLane {
    /// `lines` の線を作る。`before` が同じものから作ってあれば、それを使い回す。
    fn of(
        before: Option<Self>,
        lines: &[Envelope],
        (length_bits, bpm): (u64, Bpm),
        rate: SampleRate,
        build: impl FnOnce(f64) -> Lanes,
    ) -> Self {
        let same = |kept: &Self| {
            let mut pairs = kept.envelopes.iter().zip(lines);
            kept.envelopes.len() == lines.len()
                && pairs.all(|(a, b)| a.target == b.target && Arc::ptr_eq(&a.points, &b.points))
                && (kept.length_bits, kept.bpm) == (length_bits, bpm)
        };
        before.filter(same).unwrap_or_else(|| Self {
            envelopes: lines.to_vec(),
            length_bits,
            bpm,
            lanes: Arc::new(build(
                bpm.get() / 60.0 * TICKS_PER_BEAT as f64 / f64::from(rate.hz()),
            )),
        })
    }
}

impl KeptLanes {
    fn of(&mut self, clip: &Clip, bpm: Bpm, rate: SampleRate) -> Arc<Lanes> {
        let (before, length) = (self.before.remove(&clip.id), clip.length_beats.to_bits());
        let kept = KeptLane::of(before, &clip.envelopes, (length, bpm), rate, |ticks| {
            Lanes::new(clip, ticks, rate)
        });
        let lanes = Arc::clone(&kept.lanes);
        self.now.insert(clip.id, kept);
        lanes
    }

    /// `host` の、曲の時間の線 `lines`。なければ `None`。
    fn along_the_song(
        &mut self,
        (host, own): (Host<TrackId>, &[Envelope]),
        bpm: Bpm,
        rate: SampleRate,
    ) -> Option<Arc<Lanes>> {
        if own.is_empty() {
            return None;
        }
        let before = self.song_before.remove(&host);
        let kept = KeptLane::of(before, own, (0, bpm), rate, |ticks| {
            Lanes::along_the_song(own, ticks, rate)
        });
        let lanes = Arc::clone(&kept.lanes);
        self.song_now.insert(host, kept);
        Some(lanes)
    }

    /// 計画を作り終えた。
    fn turn(&mut self) {
        self.before = std::mem::take(&mut self.now);
        self.song_before = std::mem::take(&mut self.song_now);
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
    /// 最後に作った計画にあったクリップの、索引の控え。クリップの ID で引く: ノートの並びを分け合う別のクリップ (複製) には、
    /// 長さが同じでも使い回さない (索引は、クリップの ID を持つ)。
    kept: BTreeMap<ClipId, Kept>,
    /// 前の計画のために作った、クリップのエンベロープの線。
    lanes: KeptLanes,
    /// 前の計画での、分けた配置の名前。
    names: Names,
    /// 長い履歴の置き場。続く計画の、同じデバイスは、同じ置き場を使う ([`crate::chain`])。
    tanks: Tanks,
    /// ワープの写し。貸したものは、発音が持っているあいだ、ここにも残る ([`Lender`])。
    lender: Lender,
}

/// 長い履歴を持つデバイスが、まだ解放されていない計画のものと合わせて、多くなりすぎる: いま作れば、メモリに上限がなくなる。
/// 音声スレッドが前の計画を手放して、それを解放したあとなら作れる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crowded;

impl std::fmt::Display for Crowded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the plans still in use and the new one would hold more than {MAX_ALIVE} delays, reverbs and choruses: \
             release the old plans, then plan again"
        )
    }
}

impl std::error::Error for Crowded {}

impl Planner {
    /// `sample_rate` が対応する範囲の外なら、近いほうの端として扱う。
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self {
            rate: SampleRate::clamped(sample_rate),
            kept: BTreeMap::new(),
            lanes: KeptLanes::default(),
            names: Names::default(),
            tanks: Tanks::default(),
            lender: Lender::default(),
        }
    }

    /// 作った計画のうち、まだ解放されていないものが持つ、長い履歴 (ディレイ・リバーブ・コーラス) の大きさの合計 (バイト)。
    #[must_use]
    pub fn history_bytes(&self) -> usize {
        self.tanks.bytes()
    }

    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    /// `project` を、`runtime` が鳴らしているもので鳴らす計画を作る。
    /// `runtime` が指すクリップが `project` になければ、そのトラックは鳴らない。
    ///
    /// サンプラーは鳴らない (音を渡していない)。鳴らすときは [`plan_with`](Self::plan_with)。
    ///
    /// # Errors
    ///
    /// まだ解放されていない計画の長い履歴と合わせて、多くなりすぎるとき ([`Crowded`])。何も確保していない。
    pub fn plan(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
    ) -> Result<RenderPlan, Crowded> {
        self.plan_with(generation, project, runtime, &Samples::NONE)
    }

    /// [`plan`](Self::plan) と同じだが、サンプラーは `samples` にある音を鳴らす。そこにない音 (読み込みの途中、
    /// ファイルがない・壊れている) を選んだトラックは、鳴らない。
    ///
    /// # Errors
    ///
    /// [`plan`](Self::plan) と同じ。
    pub fn plan_with(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        samples: &Samples,
    ) -> Result<RenderPlan, Crowded> {
        let layouts = Layouts::of(project);
        self.plan_laid_out(generation, project, (runtime, samples), &layouts)
    }

    /// [`plan_with`](Self::plan_with) の、並列のところが `layouts` のもの。
    pub(crate) fn plan_laid_out(
        &mut self,
        generation: Generation,
        project: &Project,
        (runtime, samples): (&Runtime, &Samples),
        layouts: &Layouts,
    ) -> Result<RenderPlan, Crowded> {
        self.tanks.begin(generation);
        let devices = project.chains().flat_map(|(_, chain)| chain);
        let keeping = devices.filter(|device| device.kind().keeps_history());
        let keeping = keeping.map(|device| (device.id, runtime.arrived_at(device.id)));
        if !self.tanks.has_room(keeping) {
            return Err(Crowded);
        }
        Ok(self.compile(generation, project, (runtime, samples), layouts))
    }

    /// 新しいエンジンのための、制御側と、最初の計画。まだ 1 つも計画がないので、断ることはない。1 つの制御側の計画は、1 つの
    /// エンジンでだけ鳴る ([`crate::Engine::render`]) ので、エンジンを作るたびにこれを呼ぶ。
    #[must_use]
    pub fn starting(
        sample_rate: u32,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        samples: &Samples,
    ) -> (Self, RenderPlan) {
        let mut planner = Self::new(sample_rate);
        planner.tanks.begin(generation);
        let layouts = Layouts::of(project);
        let plan = planner.compile(generation, project, (runtime, samples), &layouts);
        (planner, plan)
    }

    fn compile(
        &mut self,
        generation: Generation,
        project: &Project,
        (runtime, samples): (&Runtime, &Samples),
        layouts: &Layouts,
    ) -> RenderPlan {
        self.lender.sweep();
        let bpm = Bpm::clamped(project.tempo);
        let beat = 60.0 * f64::from(self.rate.hz()) / bpm.get();
        let frame_ticks = whole_ticks_per_frame(self.rate, bpm);
        let mut kept = BTreeMap::new();
        let names = self.names.next(
            project,
            |id| {
                self.kept
                    .get(&id)
                    .map(|own| (&own.content, own.length_bits))
            },
            |id| {
                self.lanes
                    .before
                    .get(&id)
                    .map(|own| own.envelopes.as_slice())
            },
        );
        let sample_of = |clip: &Clip| {
            let asset = project.asset(clip.audio()?.asset.into()).ok()?;
            samples.get(&asset.source)
        };
        let rate = self.rate;
        let heard = project.heard();
        let compiled = route::compile(project, &heard, layouts, self.rate);
        let (keyed, latency, mixed) = (compiled.keyed, compiled.latency, compiled.mixed);
        let effect = |(device, delay): (&Device, u32)| {
            let cue = keyed.iter().position(|id| *id == device.id);
            let arrived = runtime.arrived_at(device.id);
            DevicePlan::of(device, arrived, beat, delay, cue)
        };
        let master = effects_of(&project.master.devices).zip(compiled.master);
        let master: Vec<DevicePlan> = master.map(effect).collect();
        let order = compiled.order.iter().zip(compiled.edges);
        let order = order.zip(compiled.delays).zip(compiled.arrivals);
        let tracks: Vec<TrackPlan> = order
            .filter_map(|(((at, edges), delays), arrived)| {
                let chain = (delays, layouts.track(*at));
                let edges = (edges, arrived);
                Some((project.tracks.get(*at)?, heard.get(*at)?, edges, chain))
            })
            .take(MAX_TRACKS)
            .map(|own| (NoteChain::of(own.0.part(ChainPart::Notes)), own))
            .map(|(notes, own)| {
                let source = Source::of(project, own.0, samples, rate);
                (Ear::of(&notes, &source), source, notes, own)
            })
            .map(
                |(ear, mut source, notes, (track, heard, (edges, arrived), (delays, layout)))| {
                    source.prepare(&mut self.lender);
                    let own = (Host::Track(track.id), track.lines.as_slice());
                    let song = self.lanes.along_the_song(own, bpm, self.rate);
                    let lanes = TrackLanes::of(track, &names, runtime.hands(), song, |clip| {
                        self.lanes.of(clip, bpm, self.rate)
                    });
                    let mods = TrackMods::of(track, self.rate);
                    TrackPlan {
                        dials: Dials::of(track, &source, (&lanes, &mods), self.rate),
                        edges,
                        arrived,
                        id: track.id,
                        notes,
                        source,
                        armed: track.plays_notes(),
                        monitor: if track.strip.monitor.listens(track.strip.armed) {
                            track.strip.monitor
                        } else {
                            Monitor::Off
                        },
                        disarmed: runtime.disarmed_at(track.id),
                        effects: effects_of(&track.devices).zip(delays).map(effect).collect(),
                        layout: layout.clone(),
                        strip: StripPlan {
                            volume_db: track.strip.volume_db,
                            pan: track.strip.pan,
                            audible: heard.output,
                        },
                        standing: runtime.launch_of(track.id),
                        launches: launches_of(track, runtime, |clip| {
                            self.index(
                                (clip, (clip.id, None)),
                                sample_of(clip),
                                (frame_ticks, &ear),
                                &mut kept,
                            )
                        }),
                        has_clips: track.role.has_clips(),
                        cells: if runtime.row_follows()
                            || runtime.requests_of(track.id).iter().any(|own| own.follows)
                        {
                            let signature = project.transport.time_signature;
                            Cells::of(track, runtime, signature, |clip| {
                                self.index(
                                    (clip, (clip.id, None)),
                                    sample_of(clip),
                                    (frame_ticks, &ear),
                                    &mut kept,
                                )
                            })
                        } else {
                            Cells::default()
                        },
                        song: Row::of(track, &names, |own| {
                            let clip = &own.clip;
                            let labels = (name(own), names.notes(clip.id));
                            let index = (frame_ticks, &ear);
                            self.index((clip, labels), sample_of(clip), index, &mut kept)
                        }),
                        lanes,
                        mods,
                    }
                },
            )
            .collect();
        let own = (Host::Master, project.master.lines.as_slice());
        let song = self.lanes.along_the_song(own, bpm, self.rate);
        let master_lanes = TrackLanes::of_master(&project.master, runtime.hands(), song);
        self.kept = kept;
        self.names = names;
        self.lanes.turn();
        RenderPlan {
            stamp: Stamp::next(),
            generation,
            rate: self.rate,
            bpm,
            transport: transport_of(project, runtime),
            racks: racks(
                &tracks,
                (&master, &layouts.master),
                (&master_lanes, mixed),
                &mut self.tanks,
                self.rate,
            ),
            master_db: project.master.volume_db,
            master_lanes,
            mixed,
            launches: runtime.launches(),
            rows: Rows::of(project, runtime),
            follow_seed: runtime.follow_seed(),
            index: Index::of(&tracks, &master),
            master,
            master_layout: layouts.master.clone(),
            tracks,
            latency,
            lender: None,
        }
    }

    /// `clip` の、`frame_ticks` の時計で引ける索引。控えは、いま作っている計画でもう使っていれば (同じクリップを指すものが
    /// 2 つ以上ある) `used` から、そうでなければ前の計画のものから取り、`used` に移す。なければ作る。
    fn index(
        &mut self,
        (clip, named): (&Clip, Named<'_>),
        sample: Option<&Sample>,
        (frame_ticks, ear): (u64, &Ear),
        used: &mut BTreeMap<ClipId, Kept>,
    ) -> Arc<ClipPlan> {
        let found = used
            .remove(&clip.id)
            .or_else(|| self.kept.remove(&clip.id))
            .filter(|kept| kept.is_of(clip, sample));
        let mut kept = found.unwrap_or_else(|| Kept {
            content: clip.content.clone(),
            sample: sample.cloned(),
            length_bits: clip.length_beats.to_bits(),
            indexes: Vec::new(),
        });
        let index = kept.index(
            (clip, named),
            (frame_ticks, ear),
            (self.rate, &mut self.lender),
        );
        used.insert(clip.id, kept);
        index
    }
}

/// 計画の時計: 鳴っているか、どこからか、ループ、拍子、メトロノーム。
fn transport_of(project: &Project, runtime: &Runtime) -> TransportPlan {
    let settings = &project.transport;
    let state = runtime.transport();
    let bars = u64::from(settings.metronome.count_in_bars);
    TransportPlan {
        playing: state.playing(),
        origin: state.position(),
        starts: state.starts(),
        seeks: state.seeks(),
        stops: state.stops(),
        counted_in: state.counted_in(),
        align: state.align().grid(),
        loop_range: settings.loop_range.active(),
        signature: settings.time_signature,
        click: settings.metronome.enabled,
        click_gain: 10f64.powf(settings.metronome.level_db / 20.0),
        count_in: Beats::from_ticks(settings.time_signature.bar().ticks().saturating_mul(bars)),
    }
}

/// `track` に頼まれている起動。`index` は、クリップの索引を作る。
fn launches_of(
    track: &Track,
    runtime: &Runtime,
    mut index: impl FnMut(&Clip) -> Arc<ClipPlan>,
) -> Vec<PlannedLaunch> {
    runtime
        .requests_of(track.id)
        .iter()
        .map(|request| {
            let clip = match request.action {
                LaunchAction::Start { clip } => {
                    track.clips.iter().flatten().find(|own| own.id == clip)
                }
                _ => None,
            };
            let index = clip.map(&mut index);
            PlannedLaunch {
                launch: request.launch,
                deed: crate::launch::deed(request.action, index),
                quantize: request.quantize,
                seeks: request.seeks,
                pressed: request.pressed,
                moved: request.moved,
            }
        })
        .collect()
}
