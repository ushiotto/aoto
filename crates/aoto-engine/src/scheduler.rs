//! 計画の索引 ([`ClipPlan`]) から、ブロックの中の発音と消音を、起きるフレームの順に取り出す。
//!
//! 並べ替えも、置き場への書き込みもしない: 前もって tick の順に並べてある列を前から読み、見つけたそばから
//! 受け取り手 ([`Sink`]) に渡す。確保しない。
//!
//! # 渡すもの
//!
//! 頭 (拍 0) から回り続けているクリップの、**音になる**発音と消音だけ: 発音のフレームと消音のフレームが違うノート。
//! 同じフレームで発音して消音するノート (1 フレームも鳴らない) は、発音も消音も渡さない。
//! だから、発音 1 つには消音がちょうど 1 つあり、消音は発音より後のフレームに来る
//! (どのフレームで起きるかは [`crate::timeline`] の契約どおり。`tests/scheduler.rs` が
//! [`crate::timeline::EventBuffer::fill_audible`] と比べる)。
//!
//! # 順序
//!
//! フレームの小さい順。同じフレームの中は、次の順 (ブロックの切り方によらず、索引だけで決まる):
//!
//! 1. ループの回の早い順 (1 フレームにかかるループの回は 2 つまで)。
//! 2. 同じ回の中は、消音が先、発音が後。
//! 3. その中は、長いノート (tick の順、同じならノートの並び順) が先、短いノート (索引の木を引いた順) が後。
//!
//! 消音が先なので、前のノートやループの前の回の終わりは、次の発音より先に片づく。
//!
//! # まとまり (同じフレームに、たくさん来るとき)
//!
//! 受け取り手が、同時に鳴らせる発音の数 ([`Sink::burst`]) を持つなら、同じフレーム・同じ回のイベントは、長いノートと
//! 短いノートのそれぞれで、その数までを 1 つずつ渡したあと、残りをまとめて渡す。結果は、1 つずつ渡したときと同じ (切り方にもよらない):
//!
//! - **消音**: 残りの範囲 ([`Offs`]。消音の tick と添字の最初と最後か、またいでいる tick) を 1 度で渡す ([`Sink::note_offs`])。受け取り手は、
//!   押さえている発音のうち、範囲に入るものだけを離す (押さえていないノートの消音は、もともと何もしない)。
//! - **発音**: 残りが `burst` の 2 倍以上あれば、先頭から `burst` の倍数だけ飛ばして ([`Sink::note_ons_skipped`])、
//!   最後の `burst` 個以上 `2 × burst` 個未満を 1 つずつ渡す。`burst` 個を渡したあとは、置き場がすべて「このフレームで
//!   発音したばかり」になっていて、そこから先の発音は、いちばん古いものを順に入れ替えるだけ (`burst` 個で 1 周する)。
//!   飛ばしたぶんは、1 フレームも鳴らずに入れ替わる発音。
//!
//! 短いノートの発音をこう飛ばすのは、あとから渡したものが残る受け取り手 ([`Sink::skips_short`]) だけ。ノートのデバイスのあるトラックは、
//! 渡した順によらず、拍の新しいものを残す。短いノートは拍の順に渡していないので、はじめの `burst` 個のあとは、始まりの順の列を後ろから読み、
//! 拍の新しい `burst` 個のうち、まだ渡していないものだけを渡して、残りは数だけを渡す ([`ClipPlan::newest_short_ons`])。
//!
//! 短いノート (フレームの境をまたぐもの) の残りの数は、木の節ごとの二分探索で数える ([`crate::plan`] の `stab`)。
//!
//! # 仕事の量
//!
//! 読むノートの数 (`visited` に足す) は、`n` をクリップのノート数として
//!
//! ```text
//! 渡したイベントの数 + 範囲に入るループの回数 × 2
//!   + 範囲に入るループの回数 × 4 × (log2(n) + 1)                       (二分探索)
//!   + (短いノートがあれば) フレーム数 × 2 × (log2(n) + 3)               (区間の木)
//! ```
//!
//! 以下 (`tests/scheduler.rs` の性質テスト)。鳴らないノートの数には比例しない。
//! まとめて渡すときは、まとまり 1 つにつき `log2(n) + 2` を足し、飛ばした・まとめた数は「渡したイベントの数」に入らない:
//! 同じフレームのイベントは、回ごと、長いノートと短いノートのそれぞれで、消音が `burst` 個、発音が `3 × burst` 個まで。
//! 短いノートのまとまりは、木を引き直すぶん (`3 × (log2(n) + 3)`) と、節ごとの二分探索 2 回ぶん (`2 × (log2(n) + 2)²`) も足す。
//! 拍の新しいほうから渡すまとまりでは、このフレームで始まる短いノートのうち、鳴らないもの (次の境をまたがない) を読み飛ばすぶんも。

//!
//! # テンポの変わる曲
//!
//! 索引は 1 つで、曲のいちばん速いところで分けてある。遅いところのフレームは短いので、短いノートも、いくつもの境をまたぐ。そこでは、
//! 消音は「頭の境をまたいでいて、次の境より前で終わるもの」、発音は「このフレームで始まって、次の境をまたぐもの」だけを渡す。
//! 発音の順は、木を引いた順ではなく、tick の順。
//!
//! 仕事には、フレームごとに、またいでいる短いノートが `burst` 個までと、そのフレームで始まる短いノート (鳴らないものも。まとめるときは
//! 2 回まで) が足される。速いところと、テンポの変わらない曲では、何も足されない。

use std::ops::ControlFlow;

use aoto_core::{Beats, ClipOrigin, FrameRange, SampleFrame};

use crate::plan::{between, ClipPlan, Id, Span, Table};
use crate::timeline::Timeline;

/// [`ClipPlan::schedule`] が、発音と消音を渡す相手。
pub trait Sink {
    /// 同時に鳴らせる発音の数。同じフレーム・同じ回の、長いノートか短いノートのイベントがこれを超えたら、残りをまとめて受け取る
    /// (モジュール先頭の「まとまり」)。まとめずに 1 つずつ受け取るなら、`usize::MAX`。
    fn burst(&self) -> usize;
    /// 同じフレームの発音のうち、**あとから渡した**ものが残るか。偽なら、残るのは拍の新しいもの (同じなら、添字の大きいもの) で、
    /// 渡す順にはよらない。短いノートは拍の順には渡さないので、どれを飛ばしてよいかが、これで変わる。
    fn skips_short(&self) -> bool;
    /// ループの頭が `base` (クリップの頭からの tick) の回の、`offs` のノートが、すべて `frame` で消音する (その順に)。
    fn note_offs(&mut self, frame: SampleFrame, base: u64, offs: Offs);
    /// `frame` の発音を `count` 個飛ばした。あとから渡したものが残る受け取り手には、[`burst`](Self::burst) の倍数で、このあとに続く発音が、
    /// それらを鳴る前に入れ替える。拍の新しいものが残る受け取り手には、短いノートなら、残らないものすべて。
    fn note_ons_skipped(&mut self, frame: SampleFrame, count: usize);
    /// 添字 `note` のノートのうち、`tick` で発音したものが、`frame` で消音する。
    fn note_off(&mut self, frame: SampleFrame, note: usize, tick: u64);
    /// 添字 `note` のノートが、`frame` で発音する。`tick` は、発音の拍 (クリップの頭からの tick。何回めのループかを含む)。
    fn note_on(&mut self, frame: SampleFrame, note: usize, tick: u64);
}

/// まとめて消音するノート。tick は、ループの頭から。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offs {
    /// 長いノートのうち、(消音の tick, 添字) が `first` 以上 `last` 以下のもの。
    Long {
        first: (u64, usize),
        last: (u64, usize),
    },
    /// 短いノートのうち、tick `point` をまたいで、`before` より前で終わるもの。
    Short { point: u64, before: u64 },
}

/// tick の順に並んだノートの列を、前から 1 つずつ読む。
struct Stream<'a> {
    ids: std::slice::Iter<'a, Id>,
    /// 次に渡すノート。
    next: Option<Span>,
}

impl<'a> Stream<'a> {
    fn new(ids: &'a [Id], table: &Table, visited: &mut u64) -> Self {
        let mut stream = Self {
            ids: ids.iter(),
            next: None,
        };
        stream.pull(table, visited);
        stream
    }

    fn pull(&mut self, table: &Table, visited: &mut u64) {
        self.next = self.ids.next().and_then(|id| table.span(*id, visited));
    }

    /// 次に渡すノートから数えて、`before` が真のノートがいくつ続くか (列は `before` が真のものが先に並んでいる)。
    /// 次のノートは、真だと分かっているものとして数える。二分探索で求める。
    fn run(&self, table: &Table, visited: &mut u64, before: impl Fn(&Span) -> bool) -> usize {
        let rest = self.ids.as_slice();
        1 + rest.partition_point(|id| table.span(*id, visited).is_some_and(|span| before(&span)))
    }

    /// 次に渡すノートから `count` 個 (1 以上) を、渡さずに飛ばす。最後に飛ばしたノートを返す。
    fn skip(&mut self, count: usize, table: &Table, visited: &mut u64) -> Option<Span> {
        let last = match count.checked_sub(2) {
            None => self.next,
            Some(nth) => self.ids.nth(nth).and_then(|id| table.span(*id, visited)),
        };
        self.pull(table, visited);
        last
    }
}

/// フレームと、その頭の tick・次のフレームの頭の tick。1 つずつ先へ進む (足し算で)。
struct Frames<I> {
    frame: SampleFrame,
    at: u64,
    next: u64,
    rest: I,
}

impl<I: Iterator<Item = Beats>> Frames<I> {
    fn new(frame: SampleFrame, mut beats: I) -> Self {
        let mut tick = || beats.next().map_or(u64::MAX, Beats::ticks);
        Self {
            frame,
            at: tick(),
            next: tick(),
            rest: beats,
        }
    }

    fn advance(&mut self) {
        self.frame = self.frame.saturating_add(1);
        self.at = self.next;
        self.next = self.rest.next().map_or(u64::MAX, Beats::ticks);
    }
}

/// ループ 1 回ぶんの、長いノートの発音と消音。
struct Pass<'a> {
    table: &'a Table,
    /// この回の頭 (tick)。
    base: u64,
    ons: Stream<'a>,
    offs: Stream<'a>,
    /// フレームが、いちばん長い短いノートより短いか (モジュール先頭の「テンポの変わる曲」)。
    slow: bool,
}

impl Pass<'_> {
    /// tick が `bound` より前の長いノートの消音を、`frame` のものとして渡す。渡した数を返す。
    fn offs_before(
        &mut self,
        bound: u64,
        frame: SampleFrame,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) -> usize {
        let (base, burst) = (self.base, sink.burst());
        let mut count = 0;
        while let Some(span) = self.offs.next {
            if base.saturating_add(span.end) >= bound {
                break;
            }
            if count == burst {
                // 残りは、範囲で渡す。
                let before = |span: &Span| base.saturating_add(span.end) < bound;
                let rest = self.offs.run(self.table, visited, before);
                let Some(last) = self.offs.skip(rest, self.table, visited) else {
                    break;
                };
                let key = |span: Span| (span.end, usize::from(span.note));
                sink.note_offs(
                    frame,
                    base,
                    Offs::Long {
                        first: key(span),
                        last: key(last),
                    },
                );
                return count + rest;
            }
            let on = base.saturating_add(span.start);
            sink.note_off(frame, usize::from(span.note), on);
            self.offs.pull(self.table, visited);
            count += 1;
        }
        count
    }

    /// tick が `bound` より前の長いノートの発音を、`frame` のものとして渡す。渡した数を返す。
    fn ons_before(
        &mut self,
        bound: u64,
        frame: SampleFrame,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) -> usize {
        let (base, burst) = (self.base, sink.burst());
        let mut count = 0;
        while let Some(span) = self.ons.next {
            let tick = base.saturating_add(span.start);
            if tick >= bound {
                break;
            }
            if count == burst {
                // 残りが多ければ、先頭から burst の倍数だけ飛ばす。残すのは burst 個以上: 先に渡したぶんも、
                // 飛ばしたぶんも、すべて入れ替わる。
                let before = |span: &Span| base.saturating_add(span.start) < bound;
                let rest = self.ons.run(self.table, visited, before);
                let skipped = (rest / burst).saturating_sub(1).saturating_mul(burst);
                if skipped > 0 {
                    self.ons.skip(skipped, self.table, visited);
                    sink.note_ons_skipped(frame, skipped);
                    count += skipped;
                    continue;
                }
            }
            sink.note_on(frame, usize::from(span.note), tick);
            self.ons.pull(self.table, visited);
            count += 1;
        }
        count
    }

    /// 次のイベントの tick (この回の頭から)。もうなければ `None`。
    fn next_tick(&self) -> Option<u64> {
        match (self.ons.next, self.offs.next) {
            (Some(on), Some(off)) => Some(on.start.min(off.end)),
            (Some(on), None) => Some(on.start),
            (None, Some(off)) => Some(off.end),
            (None, None) => None,
        }
    }
}

impl ClipPlan {
    /// `range` の中の、音になる発音と消音を、モジュール先頭の順で `sink` に渡す。読んだノートの数を `visited` に足す。
    ///
    /// `range` は、時計の起点 ([`Timeline::origin`]) より前から始まってもよい: 起点より前のフレームでは拍が進まないので、
    /// イベントはすべて起点のフレーム以降に来る。
    ///
    /// `timeline` でこの索引を引けなければ ([`reads`](Self::reads))、何も渡さずに `false`。
    pub fn schedule(
        &self,
        timeline: &Timeline,
        range: FrameRange,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) -> bool {
        self.schedule_from(
            timeline,
            ClipOrigin::SONG_START,
            (Beats::ZERO, 0),
            range,
            visited,
            sink,
        )
    }

    /// [`schedule`](Self::schedule) と同じ。ただしクリップの頭は、曲の `origin` にある ([`crate::launch`])。
    ///
    /// `lead` は、範囲の最初のフレームが、その頭の拍より前に受け持つ長さ: ループを折り返したフレームの頭は、ループの始まり
    /// ちょうどになるが、クリップの時計では、折り返す前の拍から始まっている。そのあいだのイベントも、このフレームで起きる。
    /// `floor` は、クリップの頭から、もう済んだことにする長さ (tick): それより前のイベントは渡さない ([`crate::song`])。
    pub(crate) fn schedule_from(
        &self,
        timeline: &Timeline,
        origin: ClipOrigin,
        (lead, floor): (Beats, u64),
        range: FrameRange,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) -> bool {
        if !self.reads(timeline.whole_ticks_per_frame()) {
            return false;
        }
        let head = range.start().max(timeline.origin());
        if head >= range.end() || (self.long_by_end.is_empty() && self.short.is_empty()) {
            return true;
        }
        let start = origin.elapsed(timeline.beats_at(head)).ticks();
        let start = start.saturating_sub(lead.ticks()).max(floor);
        let end = origin.elapsed(timeline.beats_at(range.end())).ticks();
        // 短いノートがあれば、フレームを 1 つずつ進んで、境ごとに木を引く。なければ、イベントのあるフレームだけを見る。
        let mut frames = (!self.short.is_empty()).then(|| {
            let elapsed = move |song| origin.elapsed(song);
            let mut frames = Frames::new(head, timeline.beats_from(head).map(elapsed));
            frames.at = start;
            frames
        });
        let mut base = self.first_base(start);
        while base < end {
            let (from, to) = (start.saturating_sub(base), end - base);
            let by_start = |span: &Span| span.start;
            let by_end = |span: &Span| span.end;
            let ons = between(
                &self.long_by_start,
                &self.table,
                by_start,
                from,
                to,
                visited,
            );
            let offs = between(&self.long_by_end, &self.table, by_end, from, to, visited);
            let mut pass = Pass {
                table: &self.table,
                base,
                ons: Stream::new(ons, &self.table, visited),
                offs: Stream::new(offs, &self.table, visited),
                slow: timeline.whole_ticks_per_frame() < self.longest_short,
            };
            let loop_end = base.saturating_add(self.length);
            match frames.as_mut() {
                None => sparse(timeline, origin, &mut pass, visited, sink),
                Some(frames) => {
                    if !self.dense(frames, range.end(), &mut pass, loop_end, visited, sink) {
                        return true;
                    }
                }
            }
            base = loop_end;
        }
        true
    }

    /// 短いノートのあるクリップの、ループ 1 回ぶん。フレームを 1 つずつ進む。
    /// この回がフレームの途中で終わったら、そのフレームに留まって `true` (次の回が、同じフレームから続ける)。
    /// 範囲の終わりまで進んだら `false`。
    fn dense<I: Iterator<Item = Beats>>(
        &self,
        frames: &mut Frames<I>,
        end: SampleFrame,
        pass: &mut Pass<'_>,
        loop_end: u64,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) -> bool {
        let base = pass.base;
        loop {
            let (frame, at, next) = (frames.frame, frames.at, frames.next);
            if frame >= end {
                return false;
            }
            if at > loop_end {
                return true;
            }
            pass.offs_before(next, frame, visited, sink);
            // このフレームの頭の境をまたいでいる短いノートは、前のフレームまでに発音していて、次の境もまたぐのでなければ、ここで消音する。
            if base < at {
                self.short_offs(base, (at - base, next - base), frame, visited, sink);
            }
            pass.ons_before(next, frame, visited, sink);
            // 次のフレームの頭の境をまたいでいる短いノートは、ここで発音する。
            if base < next && next <= loop_end && pass.slow {
                self.short_ons_by_start(
                    base,
                    (at.saturating_sub(base), next - base),
                    frame,
                    visited,
                    sink,
                );
            } else if base < next && next <= loop_end {
                self.short_ons((base, at), next - base, frame, visited, sink);
            }
            if next > loop_end {
                return true;
            }
            frames.advance();
        }
    }
}

impl ClipPlan {
    /// `point` (ループの頭からの tick) をまたぎ、`before` より前で終わる短いノートの消音を、`frame` のものとして渡す。
    fn short_offs(
        &self,
        base: u64,
        (point, before): (u64, u64),
        frame: SampleFrame,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) {
        let mut left = sink.burst();
        let rest = self.short.stab(&self.table, (point, 0), visited, |span| {
            if left == 0 {
                return ControlFlow::Break(());
            }
            left -= 1;
            if span.end < before {
                sink.note_off(frame, usize::from(span.note), base + span.start);
            }
            ControlFlow::Continue(())
        });
        if rest.is_break() {
            // もう離したものは、押さえている発音の中にない。
            sink.note_offs(frame, base, Offs::Short { point, before });
        }
    }

    /// 遅いところのフレーム: `at` 以降、`next` より前 (ループの頭からの tick) に始まって、`next` をまたぐ短いノートの発音を、tick の順に、
    /// `frame` のものとして渡す。ノートを読むのは、始まるフレームだけ: 何フレームまたいでいても、読み直さない。
    fn short_ons_by_start(
        &self,
        base: u64,
        (at, next): (u64, u64),
        frame: SampleFrame,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) {
        let any = |_| ControlFlow::Break(());
        let crossed = self.short.stab(&self.table, (next, 0), visited, any);
        if crossed.is_continue() {
            return;
        }
        let by_start = |span: &Span| span.start;
        let ids = between(
            &self.short_by_start,
            &self.table,
            by_start,
            at,
            next,
            visited,
        );
        let heard = |id: &Id, visited: &mut u64| {
            let span = self.table.span(*id, visited);
            span.filter(|span| span.end >= next)
        };
        let burst = sink.burst();
        let (mut given, mut rest) = (0, ids.iter());
        while given < burst {
            let Some(id) = rest.next() else {
                return;
            };
            if let Some(span) = heard(id, visited) {
                sink.note_on(frame, usize::from(span.note), base + span.start);
                given += 1;
            }
        }
        // 長いノート ([`Pass::ons_before`]) と同じに、残りの頭から burst の倍数だけ飛ばす。
        let left = rest.clone().filter_map(|id| heard(id, visited)).count();
        let skipped = (left / burst).saturating_sub(1).saturating_mul(burst);
        if skipped > 0 {
            sink.note_ons_skipped(frame, skipped);
        }
        for span in rest.filter_map(|id| heard(id, visited)).skip(skipped) {
            sink.note_on(frame, usize::from(span.note), base + span.start);
        }
    }

    /// `point` (ループの頭からの tick) をまたぐ短いノートのうち、`at` (クリップの頭からの tick) より前に始まっていないものの発音を、
    /// `frame` のものとして渡す。
    fn short_ons(
        &self,
        (base, at): (u64, u64),
        point: u64,
        frame: SampleFrame,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) {
        // このフレームが、短いノートより長ければ、またぐものはどれも、このフレームで始まる。頭出しの最初のフレームなどでは、
        // 前から鳴っているものが混ざるので、数えずに 1 つずつ見る。
        let all_begin = base.saturating_add(point) >= at.saturating_add(self.longest_short);
        let burst = sink.burst();
        let (mut given, mut last) = (0, None);
        let mut give = |span: Span| {
            // このフレームより前に発音したノートは、折り返した先で鳴っている途中のもの (短いので鳴らさない)。
            if base + span.start >= at {
                sink.note_on(frame, usize::from(span.note), base + span.start);
            }
        };
        let rest = self.short.stab(&self.table, (point, 0), visited, |span| {
            if all_begin && given == burst {
                return ControlFlow::Break(());
            }
            given += 1;
            last = Some(span);
            give(span);
            ControlFlow::Continue(())
        });
        if rest.is_continue() {
            return;
        }
        let rest = self.short.count(&self.table, point, visited) - burst;
        if let Some(last) = last.filter(|_| !sink.skips_short()) {
            self.newest_short_ons(base, (point, last), rest, frame, visited, sink);
            return;
        }
        // 長いノート ([`Pass::ons_before`]) と同じに、残りの頭から burst の倍数だけ飛ばす。
        let skipped = (rest / burst).saturating_sub(1).saturating_mul(burst);
        if skipped > 0 {
            sink.note_ons_skipped(frame, skipped);
        }
        let _ = self
            .short
            .stab(&self.table, (point, burst + skipped), visited, |span| {
                sink.note_on(frame, usize::from(span.note), base + span.start);
                ControlFlow::Continue(())
            });
    }

    /// `point` (ループの頭からの tick) をまたぐ短いノートを、木の順で `last` まで渡した。まだ渡していない `rest` 個のうち、またぐものすべての中で
    /// 始まりの新しい [`Sink::burst`] 個に入るものだけを、`frame` の発音として渡し、残りは数を渡す。
    fn newest_short_ons(
        &self,
        base: u64,
        (point, last): (u64, Span),
        rest: usize,
        frame: SampleFrame,
        visited: &mut u64,
        sink: &mut impl Sink,
    ) {
        let place = |span: &Span| (self.short.place((span.start, span.end), point), span.note);
        let given = place(&last);
        let ids = &self.short_by_start;
        let begun = ids.partition_point(|id| {
            let span = self.table.span(*id, visited);
            span.is_some_and(|span| span.start < point)
        });
        let newest = ids.iter().take(begun).rev();
        let newest = newest.filter_map(|id| self.table.span(*id, visited));
        let newest = newest.filter(|span| span.end >= point).take(sink.burst());
        let mut left = rest;
        for span in newest.filter(|span| place(span) > given) {
            sink.note_on(frame, usize::from(span.note), base + span.start);
            left = left.saturating_sub(1);
        }
        if left > 0 {
            sink.note_ons_skipped(frame, left);
        }
    }
}

/// 短いノートのないクリップの、ループ 1 回ぶん。イベントのあるフレームだけを見る。
fn sparse(
    timeline: &Timeline,
    origin: ClipOrigin,
    pass: &mut Pass<'_>,
    visited: &mut u64,
    sink: &mut impl Sink,
) {
    while let Some(tick) = pass.next_tick() {
        // 折り返したフレームの頭より前のイベントは、時計の起点 (そのフレーム) に来る。曲の頭より前でも同じ。
        let song = origin.after(Beats::from_ticks(pass.base.saturating_add(tick)));
        let song = Beats::from_ticks(u64::try_from(song).unwrap_or(0));
        let frame = timeline.frame_at(song);
        let bound = origin.elapsed(timeline.beats_at(frame.saturating_add(1)));
        let bound = bound.ticks();
        let passed = pass.offs_before(bound, frame, visited, sink)
            + pass.ons_before(bound, frame, visited, sink);
        // いちばん早いイベントは、必ずこのフレームにある。位置があふれたときだけ、ここで止める。
        if passed == 0 {
            return;
        }
    }
}
