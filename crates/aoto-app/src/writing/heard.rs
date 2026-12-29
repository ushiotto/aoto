//! いつ、何が、どこで鳴っていたか ([`Record`])。エンジンの報告を読むたびに書き足す、短い記録。
//!
//! **動きの場所は、動いた時刻だけから、1 度だけ決まる。決まらなければ、どこでもない** ([`Record::place`])。時刻は、どれもアプリの、
//! 進むだけの時計 ([`Heard::at_ms`])。
//!
//! 起動 1 つが鳴っているあいだを、テンポで進む区間 ([`Span`]) の並びで持つ。報告は、ブロックの粒 ([`Heard::grain_ms`]) でしか届かない
//! ので、報告のたびに位置を合わせ直すと、動きの間隔が揺れる: 1 つの区間は、最初に読んだところから数え続ける。**粒より大きく違ったら、
//! 新しい報告が正しい**: 区間を分ける。急に違ったのなら音が途切れたので、あいだの時刻は、どこでもない。少しずつ離れたのなら
//! (時計の進み方の違い)、続きから。前の動きは、前の区間のまま。
//!
//! 終わった起動も、しばらく覚えておく ([`Past`]): 遅れて届いた「放した」が、いつのことか分かるように。
//!
//! 起動の終わりは、エンジンが起きると決めた境界か、待っている依頼から計算した境界。どちらも、次の起動があってもなくても同じ。

use std::collections::VecDeque;

use aoto_core::{
    Beats, ClipId, ClipOrigin, LaunchAction, LaunchQuantize, LaunchReport, Project, Runtime,
    Session, Sounding, TrackId, TICKS_PER_BEAT,
};
use aoto_ipc::Heard;

/// 数えた長さは、報告と、1 ブロックとこれだけまでは違ってよい (時刻の丸めと、音声スレッドの揺れ)。
const SLACK_MS: u64 = 5;
/// 覚えておく、終わった起動の数。
const PASTS: usize = 64;
/// 時刻が、報告を読んだときより先でも、これだけまでなら、いまのこととする (時計が、少し直された)。
pub(super) const AHEAD_MS: u64 = 150;
/// 覚えておく長さ。
pub const REMEMBERED_MS: u64 = 10_000;

/// テンポで進む、1 続きの区間。
#[derive(Debug, Clone, Copy)]
struct Span {
    /// はじめと、最後に合っていると分かった時刻。
    from: u64,
    to: u64,
    /// ある時刻と、そのときの、クリップの頭から進んだ長さ (tick)。
    anchor: (u64, u64),
    ticks_per_ms: f64,
    /// 前の区間が進んだ長さ: 数え直しても、戻ることはない (戻ると、あとの動きが、前の動きより前になる)。
    least: u64,
}

impl Span {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "f64 から u64 への変換は、範囲の外なら端になる。負にはならない"
    )]
    fn elapsed(&self, at: u64) -> u64 {
        let (from, elapsed) = self.anchor;
        let gone = |ms: u64| (ms as f64 * self.ticks_per_ms).round() as u64;
        let own = if at >= from {
            elapsed.saturating_add(gone(at - from))
        } else {
            elapsed.saturating_sub(gone(from - at))
        };
        own.max(self.least)
    }
}

/// 起動 1 つ (フォローアクションで移ったら、別のもの) が鳴っているあいだ。
#[derive(Debug, Clone)]
struct Stretch {
    now: Sounding,
    spans: Vec<Span>,
    /// 最後の報告での長さと、数えた長さより、どれだけ進んでいたか (ミリ秒)。
    seen: u64,
    off: f64,
    /// 起きると分かっている終わりの長さ。
    until: Option<u64>,
    /// 決まった長さで、次へ移る (か、止まる) クリップなら、その間隔。
    every: Option<u64>,
    /// 行が次に移る長さと、行の起動の世代。
    row: Option<(u64, u64)>,
}

/// 終わった起動。
#[derive(Debug, Clone)]
struct Past {
    own: Stretch,
    /// 終わりの長さと、終わったと分かった時刻。
    end: u64,
    known: u64,
}

/// 動きの場所: どの起動の、どのクリップの、頭からどれだけ進んだところか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Place {
    pub launch: u64,
    pub clip: ClipId,
    pub elapsed: u64,
    /// その起動は、もう終わっている。
    pub over: bool,
}

/// 場所の決まらない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Nowhere {
    /// そのトラックで、何も鳴っていない。
    Silent,
    /// その時刻に何が鳴っていたか、もう分からないか、その起動は、もう終わっている。
    Over,
}

/// 終わった起動。`end` は、終わりの長さ。
#[derive(Debug, Clone, Copy)]
pub(super) struct Ended {
    pub track: TrackId,
    pub launch: u64,
    pub clip: ClipId,
    pub end: u64,
}

/// 記録。
#[derive(Debug, Default)]
pub(super) struct Record {
    stretches: Vec<Stretch>,
    /// 古い順。
    past: VecDeque<Past>,
    last: Option<Last>,
    /// 最後に読んだ時刻。
    now: u64,
    /// 最後に、再生位置を動かしたか、曲を動かした・止めた時刻。これより前の動きは、どこでもない。
    moved: u64,
}

/// 最後に読んだ報告。
#[derive(Debug, Clone, Copy)]
struct Last {
    at: u64,
    song: Beats,
    /// どの依頼まで当ててあったか。
    applied: u64,
    /// そのすぐあとに、再生位置を動かす依頼が通った。
    jumped: bool,
}

impl Record {
    /// 報告 `heard` を書き足す。返すのは、前の報告から、いままでに終わった起動。
    pub(super) fn hear(&mut self, heard: Option<&Heard>, session: &Session) -> Vec<Ended> {
        self.now = heard.map_or(self.now, |heard| heard.at_ms);
        let heard = heard.filter(|heard| heard.rolling);
        let project = session.project();
        let runtime = heard.map(|heard| session.runtime_as_of(&heard.launches));
        let sounding = |track: TrackId| runtime.as_ref()?.sounding_on(track);
        let mut ended = Vec::new();
        let mut going = Vec::new();
        for own in std::mem::take(&mut self.stretches) {
            let next = sounding(own.now.track);
            match (heard, next) {
                (Some(heard), Some(next))
                    if (next.launch, next.clip) == (own.now.launch, own.now.clip) =>
                {
                    let jumped = self.last.is_some_and(|last| last.jumped);
                    going.push(own.followed(heard, next, project.tempo, jumped));
                }
                _ => {
                    let end = own.end(heard, next);
                    ended.push(Ended {
                        track: own.now.track,
                        launch: own.now.launch,
                        clip: own.now.clip,
                        end,
                    });
                    self.past.push_back(Past {
                        own,
                        end,
                        known: self.now,
                    });
                }
            }
        }
        if let Some(heard) = heard {
            for track in &project.tracks {
                let known = going.iter().any(|own| own.now.track == track.id);
                if let Some(now) = sounding(track.id).filter(|_| !known) {
                    going.push(Stretch::begun(
                        heard,
                        now,
                        self.last.map(|last| last.at),
                        project.tempo,
                    ));
                }
            }
            if let Some(runtime) = &runtime {
                for own in &mut going {
                    own.expect(&heard.launches, runtime, heard.position, project);
                }
            }
        }
        self.stretches = going;
        let oldest = self.now.saturating_sub(REMEMBERED_MS);
        self.past.retain(|own| own.known >= oldest);
        let over = self.past.len().saturating_sub(PASTS);
        self.past.drain(..over);
        self.last = heard.map(|heard| Last {
            at: heard.at_ms,
            song: heard.position,
            applied: heard.launches.applied,
            jumped: false,
        });
        ended
    }

    /// 依頼が通ったあと: いま頼まれた起動と停止の起きる境界を、報告を待たずに書き留める。`jumps` は、再生位置を動かす依頼か:
    /// それより前の動きは、もう場所がない。
    pub(super) fn asked(&mut self, session: &Session, jumps: bool) {
        if jumps {
            self.moved = self.now;
        }
        let Some(last) = &mut self.last else {
            return;
        };
        last.jumped |= jumps;
        let last = *last;
        for own in &mut self.stretches {
            if let Some(until) = asked(session.runtime(), &own.now, &last, session.project()) {
                own.until = Some(until);
            }
        }
    }

    /// 最後に読んだ時刻。
    pub(super) const fn now(&self) -> u64 {
        self.now
    }

    /// 時刻 `at` に、トラック `track` で鳴っていたところ。
    pub(super) fn place(&self, track: TrackId, at: u64) -> Result<Place, Nowhere> {
        if at < self.moved {
            return Err(Nowhere::Over);
        }
        let place = |own: &Stretch, elapsed: u64, over: bool| Place {
            launch: own.now.launch,
            clip: own.now.clip,
            elapsed,
            over,
        };
        let own = self.stretches.iter().find(|own| own.now.track == track);
        if let Some((own, elapsed)) = own.and_then(|own| Some((own, own.at(at)?))) {
            return Ok(place(own, elapsed, false));
        }
        let mut past = self.past.iter().rev();
        let past = past
            .by_ref()
            .filter(|past| past.own.now.track == track)
            .find_map(|past| Some((past, past.at(at)?)));
        match past {
            Some((past, elapsed)) => Ok(place(&past.own, elapsed, true)),
            None if own.is_some() => Err(Nowhere::Over),
            None => Err(Nowhere::Silent),
        }
    }

    /// 起動 `launch` のクリップ `clip` が、時刻 `at` までに進んだ (いまより少し先なら、このまま進む) 長さ。終わった起動なら、終わりまで。
    /// 分からない時刻なら、その前の、最後に確かめたところ。
    pub(super) fn reached(
        &self,
        track: TrackId,
        launch: u64,
        clip: ClipId,
        at: u64,
    ) -> Option<u64> {
        let here =
            |own: &Stretch| (own.now.track, own.now.launch, own.now.clip) == (track, launch, clip);
        if let Some(own) = self.stretches.iter().find(|own| here(own)) {
            return Some(own.reached(at));
        }
        let past = self.past.iter().rev().find(|past| here(&past.own))?;
        Some(past.own.reached(at).min(past.end))
    }
}

impl Past {
    /// 時刻 `at` に鳴っていたなら、そこまでに進んだ長さ。
    fn at(&self, at: u64) -> Option<u64> {
        let last = self.own.spans.last()?;
        let elapsed = if at > last.to {
            last.elapsed(at)
        } else {
            self.own.at(at)?
        };
        (elapsed < self.end).then_some(elapsed)
    }
}

impl Stretch {
    /// 報告 `heard` で、`now` が鳴っていると分かった。始まったのは、`last` の報告よりあと。
    fn begun(heard: &Heard, now: Sounding, last: Option<u64>, tempo: f64) -> Self {
        let elapsed = now.origin.elapsed(heard.position).ticks();
        let ticks_per_ms = tempo / 60_000.0 * TICKS_PER_BEAT as f64;
        let span = Span {
            from: heard.at_ms,
            to: heard.at_ms,
            anchor: (heard.at_ms, elapsed),
            ticks_per_ms,
            least: 0,
        };
        // それより前から鳴っていたのなら、前の報告でも鳴っていたはず。はじめての報告なら、それより前は知らない。
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "f64 から u64 への変換は、範囲の外なら端になる。負にはならない"
        )]
        let gone = (elapsed as f64 / ticks_per_ms) as u64;
        let from = last.map_or(heard.at_ms, |last| {
            last.max(heard.at_ms.saturating_sub(gone))
        });
        Self {
            now,
            spans: vec![Span {
                from: from.min(heard.at_ms),
                ..span
            }],
            seen: elapsed,
            off: 0.0,
            until: None,
            every: None,
            row: None,
        }
    }

    /// 同じ起動が、報告 `heard` でも鳴っている。`jumped` は、前の報告のすぐあとに、位置を動かしたか。
    fn followed(mut self, heard: &Heard, now: Sounding, tempo: f64, jumped: bool) -> Self {
        // 曲のループを折り返すと、クリップの頭も動く。長さは続く。
        self.now = now;
        let elapsed = now.origin.elapsed(heard.position).ticks();
        let ticks_per_ms = tempo / 60_000.0 * TICKS_PER_BEAT as f64;
        self.seen = elapsed;
        let mut span = Span {
            from: heard.at_ms,
            to: heard.at_ms,
            anchor: (heard.at_ms, elapsed),
            ticks_per_ms,
            least: 0,
        };
        match self.spans.last_mut() {
            Some(last) if jumped => {
                span.from = last.to;
                self.spans = vec![span];
            }
            Some(last) => {
                // テンポが変わったのは、前の報告のすぐあと。長さは続いている。
                let turned = last.ticks_per_ms.to_bits() != ticks_per_ms.to_bits();
                let counted = if turned {
                    let own = Span {
                        anchor: (last.to, last.elapsed(last.to)),
                        ..span
                    };
                    own.elapsed(heard.at_ms)
                } else {
                    last.elapsed(heard.at_ms)
                };
                let gone = elapsed.abs_diff(counted) as f64 / ticks_per_ms;
                let off = if elapsed < counted { -gone } else { gone };
                let allowed = heard.grain_ms.saturating_add(SLACK_MS) as f64;
                let jumped = (off - self.off).abs() > allowed;
                self.off = off;
                if turned || gone > allowed {
                    span.least = last.elapsed(last.to);
                    if !jumped {
                        span.from = last.to + 1;
                    }
                    self.off = 0.0;
                    self.spans.push(span);
                } else {
                    last.to = heard.at_ms;
                }
            }
            None => self.spans.push(span),
        }
        let oldest = heard.at_ms.saturating_sub(REMEMBERED_MS);
        self.spans.retain(|own| own.to >= oldest);
        self
    }

    /// 終わりの境界を読む: エンジンが決めたものがあれば、それ。まだ受け取っていない依頼は、待つ境界から計算する。
    fn expect(&mut self, report: &LaunchReport, runtime: &Runtime, song: Beats, project: &Project) {
        let mut lanes = report.lanes.iter();
        let lane = lanes.find(|own| own.track == self.now.track);
        let queued = lane.and_then(|own| own.queued);
        let queued = queued.and_then(|(_, beat)| length_at(self.now.origin, beat, song));
        let last = Last {
            at: 0,
            song,
            applied: report.applied,
            jumped: false,
        };
        self.until = asked(runtime, &self.now, &last, project).or(queued);
        // 行が移るなら、このクリップも、そこで終わる (移った先が空で、そのまま続けるのでなければ)。
        self.row = report.row.active.and_then(|row| {
            let beat = u64::try_from(row.origin.after(row.next?)).ok()?;
            let end = length_at(self.now.origin, Beats::from_ticks(beat), song)?;
            Some((row.launch, end))
        });
        let mut clips = project
            .tracks
            .iter()
            .flat_map(|own| own.clips.iter().flatten());
        let clip = clips.find(|own| own.id == self.now.clip);
        self.every = clip.and_then(|own| {
            let length = Beats::from_f64(own.length_beats).ok()?;
            let signature = project.transport.time_signature;
            Some(own.launch.follow?.every(length, signature).ticks())
        });
    }

    /// 時刻 `at` までに進んだ長さ。知らない時刻なら `None`。
    fn at(&self, at: u64) -> Option<u64> {
        let own = self.spans.iter().rev().find(|own| own.from <= at)?;
        // 最後の報告より先か、前の区間とのあいだ。
        (at <= own.to).then(|| self.within(own.elapsed(at)))
    }

    /// 時刻 `at` までに進んだ長さ。最後の報告より先なら、このまま鳴ったとして。分からない時刻なら、その前の、最後に確かめたところ。
    fn reached(&self, at: u64) -> u64 {
        let own = self.spans.iter().rposition(|own| own.from <= at);
        let Some((index, own)) = own.and_then(|index| Some((index, self.spans.get(index)?))) else {
            return 0;
        };
        let last = index + 1 == self.spans.len();
        self.within(own.elapsed(if last { at } else { at.min(own.to) }))
    }

    /// 報告を読んだときには、この起動が鳴っていた: 報告の粒のぶん、終わりを越えて数えることはない。
    fn within(&self, elapsed: u64) -> u64 {
        elapsed.min(self.until.map_or(u64::MAX, |own| own.saturating_sub(1)))
    }

    /// 終わりの長さ。`heard` で、もう鳴っていないと分かり、`next` が鳴っていた。
    ///
    /// 起きると分かっていた境界か、決まった長さで移るクリップの境目か、次が始まったところ。どれでもなければ、最後に確かめた長さ:
    /// 鳴っていたと分からないところには、書かない。
    fn end(&self, heard: Option<&Heard>, next: Option<Sounding>) -> u64 {
        let (Some(heard), Some(own)) = (heard, self.spans.last()) else {
            return self.seen;
        };
        let song = self.now.origin.elapsed(heard.position).ticks();
        let now = own.elapsed(heard.at_ms).max(song);
        let began = next.map(|next| {
            let gone = next.origin.elapsed(heard.position).ticks();
            now.saturating_sub(gone)
        });
        // 行が移ったなら、次に鳴っているのは、行の起動。クリップが自分で移ったのかもしれないので、次の頭に近いほうを取る。
        let row = self
            .row
            .filter(|(launch, _)| next.is_none_or(|next| next.launch == *launch));
        let row = row.map(|(_, end)| end);
        // 頼まれていないのに終わったのは、フォローアクション。
        let follows = next.is_none_or(|next| next.launch == self.now.launch);
        let turn = self.every.filter(|_| follows);
        // 最後の報告がちょうど境目なら、そこ: 境目のブロックを書くまで、報告は、まだ前のクリップを言う。
        let turn = turn.map(|every| self.seen.div_ceil(every).max(1).saturating_mul(every));
        // 押したパッドは、少し過ぎた境界から始まることがある。そのときは、予定していた境界までは鳴らない。
        let known = self.until.or(turn).into_iter().chain(row);
        let known = known.filter(|end| *end <= now);
        let known = known.min_by_key(|end| began.map_or(*end, |began| end.abs_diff(began)));
        known.or(began).unwrap_or(self.seen).max(self.seen)
    }
}

/// 曲の拍 `beat` が、頭 `origin` のクリップのどこか。曲のループを折り返す手前 (`beat` が、いまの `song` より前) なら、分からない。
fn length_at(origin: ClipOrigin, beat: Beats, song: Beats) -> Option<u64> {
    (beat >= song).then(|| origin.elapsed(beat).ticks())
}

/// エンジンがまだ当てていない依頼が、`own` を終わらせる長さ。いちばん新しいものが、前のものに置き換わっている。
fn asked(runtime: &Runtime, own: &Sounding, last: &Last, project: &Project) -> Option<u64> {
    let mut requests = runtime.requests_of(own.track).iter();
    let entry = requests.rfind(|entry| entry.launch > own.launch.max(last.applied))?;
    let signature = project.transport.time_signature;
    let quantize = match entry.action {
        LaunchAction::Start { .. } | LaunchAction::Stop | LaunchAction::Return => entry.quantize,
        // 取り下げは、待っている依頼を消すだけのこともある。エンジンの報告を待つ。
        LaunchAction::Withdraw { .. } | LaunchAction::Cancelled => return None,
        LaunchAction::Cut => LaunchQuantize::None,
    };
    let beat = quantize.grid().at_or_after(last.song, signature);
    length_at(own.origin, beat, last.song)
}
