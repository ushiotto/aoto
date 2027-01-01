//! 演奏を曲に録っているあいだの、つまみの動き。終わったら、曲の時間の線にする (#51)。
//!
//! **聞こえたものが、そのあと曲が鳴らすもの。** 手が触った値は、触ってから、つまみの値で鳴っていたあいだを書く。
//!
//! - **手** は、クリップに書くとき ([`crate::writing`]) と同じ: 値を書く編集のコマンド (画面のつまみ、割り当てたつまみ、マクロ、CLI)。Undo / Redo は手では
//!   ないが、もう触った値を戻したら、戻った値が聞こえたので、それも書く。
//! - **どこまで。** もう曲の線があれば、線がつまみを取り返すまで: 線に戻した、トラックを曲に戻した、演奏が終わった。線がなければ、つまみは、だれも
//!   取り返さない。触る前のところは、触る前の値。終わったあとは、最後の値。
//! - 録り始めたあと、曲が動き出す前に触った値は、線がつまみを待っていれば、動き出したところから書く。線がなければ、ずっと同じ値なら、線は要らない。
//!   あとで変わったら (Undo で戻した)、動き出したところから書く。
//! - **線がいつ取り返したかは、印が言う** ([`crate::performance::Turned`])。印のない取り返しは、線に戻す依頼だけで、依頼のときに、すぐ読む。
//! - **同じ拍を 2 度通ったら、あとが残る。** 動かさずに持っていただけの周も、聞こえていた ([`Performance::road`])。
//! - **クリップと曲の、どちらか一方。** 書くことにしてあって (`envelope-arm`)、起動したクリップが鳴っていれば、クリップに。ほかは曲に。
//! - **クリップが自分の線を持つところには書かない。** 曲の線より勝つので、書いても鳴らない。名前を言う ([`KnobLeftOutReason::ClipLine`])。
//!
//! - **マクロ** は、マクロの線 1 本。それでは聞こえたとおりにならない先だけが、自分の線を持つ ([`crate::writing::grip`])。クリップに書くときの
//!   わけのほかに、手のものだったところが、マクロのほかの先と違うときも: 先の 1 つだけを、途中で線に戻した。
//!
//! 時刻から曲の拍を求めるのは、報告 (`Heard`) と印 ([`Performance`]) から。音声スレッドには、何も足さない。拍は、多くて 1 ブロックずれる。

use aoto_core::{
    along_the_song, line_to, opened_to, Automated, Automation, Beats, Command, Drawn, Envelope,
    EnvelopePoint, Hand, Host, LineHome, LineTarget, MacroTarget, Override, ParamValue, Passage,
    PointShape, Position, Project, Rack, Stroke, TrackId, Written, MAX_ENVELOPES_PER_CLIP,
    MAX_ENVELOPE_POINTS,
};
use aoto_ipc::{Heard, KnobLeftOut, KnobLeftOutReason, MacroWritten};

use crate::performance::{Performance, Source};
use crate::writing::count::Count;
use crate::writing::grip::{driving, Grip, Riding};
use crate::writing::pace::Pace;
use crate::writing::{told, JOINED_MS, REMEMBERED_MS};

/// 手が触った値 1 つ。時刻は、どれも、進んだ長さ ([`Performance::elapsed`])。
#[derive(Debug, Clone)]
struct Held {
    host: Host<TrackId>,
    target: LineTarget,
    /// つまみを、ずっとマクロだけが動かしているなら。
    by: Option<Riding>,
    /// 触り始めた時刻。
    first: Option<u64>,
    /// 触る前の、履歴の位置と、つまみの値。
    since: Position,
    before: ParamValue,
    stroke: Stroke,
    /// 最後に動いた時刻 (アプリの時計)。
    last: u64,
    /// つまみの値で鳴っていたところ。最後のものは、まだ続いているなら `open`。
    ours: Vec<(u64, u64)>,
    open: Option<u64>,
    /// 最後に持ち始めたときまでに聞いていた、出所の替わり目の数 ([`Performance::turns`])。
    opened: u64,
    /// 点の上限に届いて、溜めるのをやめたところ。あとの周が古い動きを置き換えて空いたら、また溜める。
    full: Option<u64>,
    /// 溜めるのをやめていたあいだ。まだ曲に残っているものだけ。
    missed: Vec<(u64, u64)>,
}

impl Held {
    fn new(hand: &Grip, since: Position, last: u64) -> Self {
        Self {
            host: hand.host,
            target: hand.target,
            by: hand.by,
            first: None,
            since,
            before: hand.before,
            stroke: Stroke::new(hand.target),
            last,
            ours: Vec::new(),
            open: None,
            opened: 0,
            full: None,
            missed: Vec::new(),
        }
    }

    fn is_at(&self, host: Host<TrackId>, target: LineTarget) -> bool {
        (self.host, self.target) == (host, target)
    }

    const fn at(&self) -> (Host<TrackId>, LineTarget) {
        (self.host, self.target)
    }

    /// 線を足したあとも、つまみの値で鳴らしておく手。マクロなら `None`: 先ごとにある。
    fn hand(&self) -> Option<Hand> {
        Some(Hand {
            command: 0,
            track: self.host,
            target: self.target.straight().ok()?,
            before: self.stroke.value()?,
            moved: true,
            through: None,
        })
    }

    fn is_whole(&self) -> bool {
        self.target.straight().is_err()
    }

    /// マクロ `whole` の線を書けば、この値も、聞こえたとおりになるか。
    fn is_covered(&self, whole: &Self, now: Now<'_>, road: &[Passage]) -> bool {
        let rides = self.by.is_some_and(|own| {
            (self.host, own.r#macro()) == (whole.host, whole.target)
                && own.still(now.racks(self.host))
                && !own.needs_own(now.lines(self.host))
        });
        rides && self.first == whole.first && self.heard(road) == whole.heard(road)
    }

    /// `at` で、`value` になった。`joined` は、前の動きから続いているか。
    fn push(
        &mut self,
        at: u64,
        value: ParamValue,
        joined: bool,
        road: impl FnOnce() -> Vec<Passage>,
    ) {
        self.first.get_or_insert(at);
        if let Some(from) = self.full {
            let road = road();
            if self.stroke.keep(&road) {
                self.full = None;
                self.missed.push((from, at));
                self.missed.retain(|own| is_on(&road, *own));
                self.stroke.push(Beats::from_ticks(at), value, false);
            }
            return;
        }
        self.stroke.push(Beats::from_ticks(at), value, joined);
        if self.stroke.len() > 2 * MAX_ENVELOPE_POINTS && !self.stroke.keep(&road()) {
            self.full = Some(at);
        }
    }

    /// `at` で、線がつまみを取り返した。
    fn close(&mut self, at: u64) {
        if let Some(from) = self.open.take().filter(|from| *from < at) {
            self.ours.push((from, at));
        }
    }

    /// 進んだ長さ `until` までの印のとおりに、線がつまみを取り返す。線があるときに呼ぶ。
    fn give_back(&mut self, performance: &Performance, until: u64) {
        let Some(track) = self.host.track() else {
            return;
        };
        let turned = performance.turned(track).iter();
        let backs = turned.filter(|own| own.now == Source::Song && own.at <= until);
        for back in backs {
            // 同じ時刻なら、持ち始めたときに、もう聞いていた印は、その前のこと。
            let takes = |from| from < back.at || (from == back.at && back.order > self.opened);
            if self.open.is_some_and(takes) {
                self.close(back.at);
                continue;
            }
            // 取り返したと、報告のほうが先に言っていた。
            let last = self.ours.last_mut();
            if let Some((_, to)) = last.filter(|own| takes(own.0) && back.at < own.1) {
                *to = back.at;
            }
        }
    }

    /// `at` から、つまみの値で鳴っている。もう持っていれば、前から。
    fn hold(&mut self, at: u64, performance: &Performance) {
        if self.open.is_none() {
            (self.open, self.opened) = (Some(at), performance.turns());
        }
    }

    /// `road` のうち、つまみの値で鳴っていたところ。
    fn heard(&self, road: &[Passage]) -> Vec<Passage> {
        let open = self.open.map(|from| (from, u64::MAX));
        let ours = || self.ours.iter().copied().chain(open);
        let part = |own: &Passage, (from, to): (u64, u64)| {
            let start = own.from.ticks().max(from);
            let end = own.to.ticks().min(to);
            (start < end).then(|| Passage {
                from: Beats::from_ticks(start),
                to: Beats::from_ticks(end),
                at: Beats::from_ticks(own.at.ticks() + (start - own.from.ticks())),
            })
        };
        let all = road.iter();
        all.flat_map(|own| ours().filter_map(|ours| part(own, ours)))
            .collect()
    }
}

/// 進んだ長さ `from` から `to` のあいだが、`road` に残っているか。
fn is_on(road: &[Passage], (from, to): (u64, u64)) -> bool {
    road.iter()
        .any(|own| own.from.ticks() < to && from < own.to.ticks())
}

/// いまの文書と再生の状態。
#[derive(Clone, Copy)]
pub(crate) struct Now<'a> {
    pub(crate) project: &'a Project,
    pub(crate) overrides: &'a [Override],
    pub(crate) performance: &'a Performance,
}

impl Now<'_> {
    fn lines(&self, host: Host<TrackId>) -> &[Envelope] {
        self.project.lines_of(host).unwrap_or_default()
    }

    fn racks(&self, host: Host<TrackId>) -> &[Rack] {
        racks_of(self.project, host)
    }

    /// 曲の中で、`target` を動かす線。マクロの先なら、マクロの線のことも。
    fn line(&self, host: Host<TrackId>, target: LineTarget) -> Option<&Envelope> {
        driving(self.lines(host), self.racks(host), target)
    }

    /// [`Self::line`] を、`target` の値で。
    fn opened(&self, host: Host<TrackId>, target: LineTarget) -> Option<Envelope> {
        let (lines, racks) = (self.lines(host), self.racks(host));
        target.straight().map_or_else(
            |_| line_to(lines, target).cloned(),
            |own| opened_to(lines, racks, own),
        )
    }

    /// マクロ `whole` の知らせ。`line` は、マクロの線を書いたか、`drawn` は、ほかに書いた線。
    fn written(
        &self,
        whole: &Held,
        line: bool,
        drawn: &[(Host<TrackId>, LineTarget)],
    ) -> Option<MacroWritten> {
        let r#macro = whole.target.straight().err()?;
        let beside: Vec<Automated> = turned_by(self.racks(whole.host), whole.target)
            .filter(|own| drawn.contains(&(whole.host, (*own).into())))
            .collect();
        (line || !beside.is_empty()).then_some(MacroWritten {
            track: whole.host,
            r#macro,
            line,
            beside,
        })
    }

    /// 先の値 `value` が、いまもマクロの置いたところなら、`by` のまま。マクロと一緒にではなく、先だけが動いたり戻ったりしたら `None`。
    fn still_put(
        &self,
        host: Host<TrackId>,
        by: Option<Riding>,
        value: ParamValue,
    ) -> Option<Riding> {
        let share = self.project.line_value(host, by?.r#macro())?;
        by.filter(|own| own.puts(share, value))
    }

    /// `at` での出所。リターン・グループ・マスターは、いつも曲。
    fn source(&self, host: Host<TrackId>, at: u64) -> Source {
        host.track()
            .map_or(Source::Song, |track| self.performance.source(track, at))
    }

    /// 曲を鳴らしているところで、つまみの値が鳴っているか: 線がないか、手が上書きしている。
    /// マクロなら、その線の動かす先の、どれか 1 つでも。
    fn is_ours(&self, host: Host<TrackId>, target: LineTarget) -> bool {
        let own = target.straight().ok();
        let turned = aims_of(self.lines(host), self.racks(host), target);
        let mut overrides = self.overrides.iter().filter(|own| own.track == host);
        self.line(host, target).is_none()
            || overrides.any(|by| own == Some(by.target) || turned.contains(&by.target))
    }
}

/// 線を置くところ。`laid` は、演奏したクリップを並べたあとの文書、`road` は、どの拍を最後にいつ通ったか、`elapsed` は、いままでに進んだ長さ。
#[derive(Clone, Copy)]
struct Ground<'a> {
    now: Now<'a>,
    laid: &'a Project,
    road: &'a [Passage],
    elapsed: u64,
}

/// 動かした手 1 つ。`moves` は、UNIX 時刻と、先の値。
pub(crate) struct Turn {
    pub(crate) hand: Grip,
    pub(crate) moves: Vec<(u64, ParamValue)>,
}

/// 録っている演奏の、つまみ。
#[derive(Debug, Clone, Default)]
pub(crate) struct Knobs {
    /// 時刻と、進んだ長さ。
    count: Option<Count>,
    /// 最後に読んだ報告の時刻と、拍と、そのときまでに戻った回数。
    seen: Option<(u64, Beats, usize)>,
    /// いままでに進んだ長さ。
    now: u64,
    held: Vec<Held>,
    /// 曲が動き出す前に触った値と、触る前の、履歴の位置。
    waiting: Vec<(Grip, Position)>,
    /// 曲が動き出す前に触った、線のない値のうち、動き出してから変わっていないもの。
    still: Vec<Held>,
    /// 時間で動かせない値。
    never: Vec<(Host<TrackId>, LineTarget)>,
}

/// 曲の線と、ならなかったもの。
#[derive(Debug, Default)]
pub(crate) struct Lines {
    pub(crate) drawn: Vec<Drawn>,
    /// `drawn` の、それぞれの先。
    pub(crate) targets: Vec<(Host<TrackId>, LineTarget)>,
    pub(crate) left_out: Vec<KnobLeftOut>,
    /// 前には線がなかった先のうち、いま曲を鳴らしていて、つまみの値で鳴っているもの。
    pub(crate) new: Vec<Hand>,
    /// 書いたマクロ。
    pub(crate) macros: Vec<MacroWritten>,
}

impl Knobs {
    /// 曲の線にできる値の数。マクロだけが回した先は、数えない。
    pub(crate) fn count(&self) -> usize {
        self.held.iter().filter(|own| own.by.is_none()).count()
    }

    /// 報告 `heard` を読む。印を聞いたすぐあとで呼ぶ。
    pub(crate) fn hear(&mut self, heard: &Heard, performance: &Performance, project: &Project) {
        let Some(began) = performance.began().filter(|_| heard.rolling) else {
            return;
        };
        let pace = Pace::of(project);
        let laps = performance.laps();
        let elapsed = performance.elapsed(heard.position);
        if let (Some(count), Some((_, position, before))) = (&mut self.count, self.seen) {
            // 折り返した印が、まだ届いていない。次に読むときには、届いている。
            if laps == before && heard.position < position {
                return;
            }
            // 折り返した印のほうが、先に届いた: 報告は、まだ前の周の終わり。
            let turn = performance.elapsed(Beats::ZERO).min(elapsed) / laps.max(1) as u64;
            if laps != before && elapsed > count.reached(heard.at_ms).saturating_add(turn / 2) {
                return;
            }
            count.follow(heard, elapsed, &pace, false);
        } else {
            self.count = Some(Count::begun(heard, elapsed, Some(0), pace));
        }
        self.seen = Some((heard.at_ms, heard.position, laps));
        self.now = self.now.max(elapsed).max(began.ticks());
    }

    /// いまの拍。折り返した印と報告の片方しか届いていないあいだは `None`。
    pub(crate) fn position(&self, performance: &Performance) -> Option<Beats> {
        let seen = self.seen.filter(|own| own.2 == performance.laps());
        seen.map(|own| own.1)
    }

    /// 遅れて届く動きのためだけに覚えている長さより前。
    pub(crate) fn oldest(&self) -> u64 {
        let known = self.count.as_ref().zip(self.seen);
        known.map_or(0, |(count, (at, ..))| {
            count.reached(at.saturating_sub(REMEMBERED_MS))
        })
    }

    /// UNIX 時刻 `at` に進んでいた長さと、アプリの時計でのその時刻。分からない時刻なら、いま。
    fn place(&self, at: u64, heard: &Heard, performance: &Performance) -> (u64, u64) {
        let at = told(at, heard).unwrap_or(heard.at_ms);
        let elapsed = self.count.as_ref().map_or(self.now, |own| own.reached(at));
        let began = performance.began().map_or(0, Beats::ticks);
        (elapsed.max(began), at)
    }

    /// 曲が動き出す前に、手が触った。
    pub(crate) fn touched_early(&mut self, hands: impl Iterator<Item = Grip>, since: Position) {
        for hand in hands {
            match self.waiting.iter_mut().find(|own| own.0.at() == hand.at()) {
                Some((own, _)) => own.by = own.by.filter(|_| hand.by.is_some()),
                None => self.waiting.push((hand, since)),
            }
        }
    }

    /// 曲が動き出した。まだ手のものになっている値は、そこから持っている。線のない値は、変わるまで待つ ([`Self::changed`])。
    fn begin(&mut self, now: Now<'_>) {
        let Some(began) = now.performance.began() else {
            return;
        };
        for (hand, since) in std::mem::take(&mut self.waiting) {
            let (host, target) = hand.at();
            let ours = now.is_ours(host, target);
            let value = now.project.line_value(host, target).filter(|_| ours);
            if let Some(value) = value {
                let mut own = Held::new(&hand, since, 0);
                own.by = now.still_put(host, own.by, value);
                own.stroke.push(began, value, false);
                own.hold(began.ticks(), now.performance);
                if now.line(host, target).is_some() {
                    self.held.push(own);
                } else {
                    self.still.push(own);
                }
            }
        }
    }

    /// 動き出す前に触ってあった値が、手を触れずに変わった (Undo)。動き出したところから、持っていたことになる。
    fn changed(&mut self, now: Now<'_>) {
        let value = |own: &Held| now.project.line_value(own.host, own.target);
        let changed = self
            .still
            .extract_if(.., |own| value(own) != own.stroke.value());
        for own in changed {
            if own.target.automation() == Automation::Never {
                self.never.push(own.at());
            } else {
                self.held.push(own);
            }
        }
    }

    /// 手が動かした。`armed` は、鳴っているクリップに書くことにしてあるか。
    pub(crate) fn turned(
        &mut self,
        turns: Vec<Turn>,
        (since, armed): (Position, bool),
        heard: &Heard,
        now: Now<'_>,
    ) {
        for Turn { hand, moves } in turns {
            let (host, target) = hand.at();
            // 変わるまでは、線のなかった値: いま触り始めたのと同じ。
            self.still.retain(|own| !own.is_at(host, target));
            if target.automation() == Automation::Never {
                if !self.never.contains(&(host, target)) {
                    self.never.push((host, target));
                }
                continue;
            }
            for (at, value) in moves {
                let (at, clock) = self.place(at, heard, now.performance);
                let source = now.source(host, at);
                if armed && source == Source::Clip {
                    // クリップに書く。もう触っていた値なら、つまみの値として、あとで合わせる。
                    continue;
                }
                let own = self.held.iter().position(|own| own.is_at(host, target));
                let index = own.unwrap_or_else(|| {
                    self.held.push(Held::new(&hand, since, clock));
                    self.held.len() - 1
                });
                let Some(held) = self.held.get_mut(index) else {
                    continue;
                };
                // 先のほうだけも動いたか、範囲が変わったら、もう、マクロだけのものではない。
                let same = |own: &Riding| {
                    let by = hand.by.map(|by| by.through.target);
                    by == Some(own.through.target)
                };
                held.by = held.by.filter(same);
                if now.line(host, target).is_some() {
                    held.give_back(now.performance, at);
                }
                let near = clock.saturating_sub(held.last) <= JOINED_MS;
                held.push(at, value, near, || now.performance.road(at));
                held.last = clock;
                if source != Source::Song || now.is_ours(host, target) {
                    held.hold(at, now.performance);
                }
            }
        }
    }

    /// いまの値と、つまみの値で鳴っているかを、いまの文書と再生の状態に合わせる。
    pub(crate) fn follow(&mut self, now: Now<'_>) {
        self.begin(now);
        self.changed(now);
        let at = self.reached();
        self.now = at;
        for own in &mut self.held {
            let (host, target) = (own.host, own.target);
            let Some(value) = now.project.line_value(host, target) else {
                continue;
            };
            // マクロと一緒に戻ったのでなければ、先だけが動いた。先の値が同じでも、マクロだけが戻ったのかもしれない。
            own.by = now.still_put(host, own.by, value);
            // 溜めるのをやめていたら、値が同じでも、空いたかを見る。
            if own.full.is_some() || own.stroke.value() != Some(value) {
                own.push(at, value, false, || now.performance.road(at));
            }
            if now.line(host, target).is_none() {
                continue;
            }
            own.give_back(now.performance, u64::MAX);
            if now.source(host, at) == Source::Song && !now.is_ours(host, target) {
                own.close(at);
            }
        }
    }

    fn reached(&self) -> u64 {
        let known = self.count.as_ref().zip(self.seen);
        known.map_or(self.now, |(count, (at, ..))| {
            count.reached(at).max(self.now)
        })
    }

    /// 曲の線にする。`laid` は、演奏したクリップを置いたあとの文書。
    pub(crate) fn lines(&self, now: Now<'_>, laid: &Project) -> Lines {
        let mut done = Lines::default();
        for (host, target) in &self.never {
            done.leave_out(
                now.project,
                (*host, *target),
                KnobLeftOutReason::NotAutomatable,
            );
        }
        let road = now.performance.road(self.now);
        let ground = Ground {
            now,
            laid,
            road: &road,
            elapsed: self.now,
        };
        // 先の自分の線が先で、マクロの線はあと: 文書に入りきらなければ、うしろからやめる ([`Lines::drop_last`]) ので、自分の線の要る先を、マクロの
        // 線だけが動かすことはない。
        let (wholes, knobs): (Vec<&Held>, Vec<&Held>) =
            self.held.iter().partition(|own| own.is_whole());
        for own in &knobs {
            let whole = wholes.iter().any(|by| own.is_covered(by, now, &road));
            if whole {
                let heard = now.performance.in_window(own.heard(&road));
                done.leave_out_masked(own, now.project, &masked(heard, laid, own.at()).1);
            } else {
                done.draw(own, ground);
            }
        }
        for whole in wholes {
            let covered = knobs.iter().filter(|own| own.is_covered(whole, now, &road));
            let covered: Vec<&Held> = covered.copied().collect();
            if !covered.is_empty() {
                let known: Vec<LineTarget> = covered.iter().map(|own| own.target).collect();
                done.keep_others(whole, &known, now);
            }
            let line = !covered.is_empty() && done.draw(whole, ground);
            if line && now.source(whole.host, self.now) == Source::Song {
                let free = |own: &&&Held| now.line(own.host, own.target).is_none();
                done.new
                    .extend(covered.iter().filter(free).filter_map(|own| own.hand()));
            }
            done.macros.extend(now.written(whole, line, &done.targets));
        }
        done
    }
}

impl Lines {
    /// `own` の線を足す。返すのは、足したか。入らなければ、そのわけも。
    fn draw(
        &mut self,
        own: &Held,
        Ground {
            now,
            laid,
            road,
            elapsed,
        }: Ground<'_>,
    ) -> bool {
        let at = own.at();
        let Some(value) = now.project.line_value(own.host, own.target) else {
            self.leave_out(now.project, at, KnobLeftOutReason::Gone);
            return false;
        };
        let heard = now.performance.in_window(own.heard(road));
        let (heard, hidden) = masked(heard, laid, at);
        self.leave_out_masked(own, now.project, &hidden);
        let line = now.opened(own.host, own.target);
        let line = line.as_ref();
        let end = Beats::from_ticks(own.full.unwrap_or(u64::MAX));
        // パンチの外は、触る前と同じに鳴る。
        let punched = now.performance.window().is_some();
        let after = if punched { own.before } else { value };
        let written = along_the_song(line, (own.before, after), &own.stroke, &heard, end);
        let (points, full) = match written {
            Written::Whole(points) => {
                let missed = own.missed.iter().any(|part| is_on(&heard, *part));
                (points, own.full.is_some() || missed)
            }
            Written::Until(_, points) => (points, true),
            Written::Untouched => return false,
            Written::Full => {
                self.leave_out(now.project, at, KnobLeftOutReason::TooManyPoints);
                return false;
            }
        };
        if !self.add(at, points, own.since, now) {
            return false;
        }
        if full {
            self.leave_out(now.project, at, KnobLeftOutReason::TooManyPoints);
        }
        if line.is_none() && now.source(own.host, elapsed) == Source::Song {
            self.new.extend(own.hand());
        }
        if punched && line.is_none() && value != own.before {
            self.leave_out(now.project, at, KnobLeftOutReason::OutsidePunch);
        }
        true
    }

    /// マクロ `whole` の線を足すと、回していない先も、それが動かすようになる。線のない先 (`covered` のほか) には、いままでと同じに鳴る線を足す: 手の
    /// ものになってすぐ線に戻したか、曲が動き出す前に戻した先と、演奏のあいだに足した先。
    fn keep_others(&mut self, whole: &Held, covered: &[LineTarget], now: Now<'_>) {
        let host = whole.host;
        for target in turned_by(now.racks(host), whole.target) {
            let at = (host, target.into());
            let has = line_to(now.lines(host), at.1).is_some() || self.targets.contains(&at);
            if has || covered.contains(&at.1) {
                continue;
            }
            let still = now.project.stored(host, target).map(|value| EnvelopePoint {
                beat: 0.0,
                value,
                shape: PointShape::Hold,
            });
            let points = now.opened(host, at.1).map_or_else(
                || still.into_iter().collect(),
                |own| own.points.as_ref().clone(),
            );
            self.add(at, points, whole.since, now);
        }
    }

    /// 線を 1 本足す。返すのは、足したか。入らなければ、そのわけも。
    fn add(
        &mut self,
        at: (Host<TrackId>, LineTarget),
        points: Vec<EnvelopePoint>,
        since: Position,
        now: Now<'_>,
    ) -> bool {
        let (host, target) = at;
        let lines = now.lines(host);
        let is_new = line_to(lines, target).is_none();
        if is_new && lines.len() + self.new_lines(now, host) >= MAX_ENVELOPES_PER_CLIP {
            self.leave_out(now.project, at, KnobLeftOutReason::TooManyLines);
            return false;
        }
        self.targets.push(at);
        self.drawn.push(Drawn {
            command: Command::EnvelopeSet {
                track: host_ref(host),
                scene: LineHome::Song,
                target: target.into(),
                points,
            },
            since,
        });
        true
    }

    /// クリップの線が勝つところ `hidden` で動いていたら、そう言う。
    fn leave_out_masked(&mut self, own: &Held, project: &Project, hidden: &[Passage]) {
        if hidden.iter().any(|part| own.stroke.moves_in(part)) {
            self.leave_out(project, own.at(), KnobLeftOutReason::ClipLine);
        }
    }

    pub(crate) fn leave_out(
        &mut self,
        project: &Project,
        (track, target): (Host<TrackId>, LineTarget),
        reason: KnobLeftOutReason,
    ) {
        let message = message(project, (track, target), reason);
        self.left_out.push(KnobLeftOut {
            track,
            target,
            reason,
            message,
        });
    }

    /// 文書がいっぱいで入らないので、最後の線をやめる。返すのは、やめたか。
    pub(crate) fn drop_last(&mut self, project: &Project) -> bool {
        let (Some(_), Some(at)) = (self.drawn.pop(), self.targets.pop()) else {
            return false;
        };
        self.new.retain(|own| (own.track, own.target.into()) != at);
        for own in self.macros.iter_mut().filter(|own| own.track == at.0) {
            own.line &= Err(own.r#macro) != at.1.straight();
            own.beside.retain(|own| Ok(*own) != at.1.straight());
        }
        self.macros.retain(|own| own.line || !own.beside.is_empty());
        // 途中までだった、と言うことは、もうない。
        self.left_out.retain(|own| {
            (own.track, own.target) != at
                || !matches!(
                    own.reason,
                    KnobLeftOutReason::TooManyPoints | KnobLeftOutReason::OutsidePunch
                )
        });
        self.leave_out(project, at, KnobLeftOutReason::DocumentFull);
        true
    }

    /// `host` に足す、新しい線の数。
    fn new_lines(&self, now: Now<'_>, host: Host<TrackId>) -> usize {
        let own = self.targets.iter().filter(|own| own.0 == host);
        own.filter(|own| line_to(now.lines(own.0), own.1).is_none())
            .count()
    }
}

/// `heard` を、曲の線で鳴らせるところと、置いてあるクリップの、自分の線が勝つところに分ける。
fn masked(
    heard: Vec<Passage>,
    laid: &Project,
    (host, target): (Host<TrackId>, LineTarget),
) -> (Vec<Passage>, Vec<Passage>) {
    let mut tracks = laid.tracks.iter();
    let track = tracks.find(|own| host == Host::Track(own.id));
    let song = track.map_or_default(|own| own.song.as_slice());
    let clips: Vec<(u64, u64)> = song
        .iter()
        .filter(|own| {
            let line = driving(&own.clip.envelopes, racks_of(laid, host), target);
            line.is_some_and(|line| line.sounds_in(own.clip.length_beats))
        })
        .map(|own| (own.start.ticks(), own.end.ticks()))
        .collect();
    let (mut ours, mut theirs) = (Vec::with_capacity(heard.len()), Vec::new());
    for own in heard {
        let (at, from) = (own.at.ticks(), own.from.ticks());
        let end = at + own.to.ticks().saturating_sub(from);
        let part = |start: u64, end: u64| Passage {
            from: Beats::from_ticks(from + (start - at)),
            to: Beats::from_ticks(from + (end - at)),
            at: Beats::from_ticks(start),
        };
        let mut done = at;
        let first = clips.partition_point(|own| own.1 <= at);
        for clip in clips.iter().skip(first).take_while(|own| own.0 < end) {
            let (start, stop) = (clip.0.max(at), clip.1.min(end));
            if done < start {
                ours.push(part(done, start));
            }
            theirs.push(part(start, stop));
            done = stop;
        }
        if done < end {
            ours.push(part(done, end));
        }
    }
    (ours, theirs)
}

fn racks_of(project: &Project, host: Host<TrackId>) -> &[Rack] {
    match host {
        Host::Master => &project.master.racks,
        Host::Track(id) => {
            let own = project.tracks.iter().find(|own| own.id == id);
            own.map_or_default(|own| own.racks.as_slice())
        }
    }
}

/// マクロ `target` の先。マクロでなければ、空。
fn turned_by(racks: &[Rack], target: LineTarget) -> impl Iterator<Item = Automated> + '_ {
    let mut macros = racks.iter().flat_map(|own| &own.macros);
    let own = macros.find(|own| target.straight() == Err(own.id));
    let turned = own.map_or_default(|own| own.targets.as_slice());
    turned.iter().map(MacroTarget::place)
}

/// マクロ `target` の線が `lines` にあるとき、それが動かす先。
fn aims_of(lines: &[Envelope], racks: &[Rack], target: LineTarget) -> Vec<Automated> {
    let free = |own: &Automated| line_to(lines, (*own).into()).is_none();
    turned_by(racks, target).filter(free).collect()
}

fn host_ref(host: Host<TrackId>) -> aoto_core::HostRef {
    match host {
        Host::Master => Host::Master,
        Host::Track(track) => track.into(),
    }
}

fn message(
    project: &Project,
    (host, target): (Host<TrackId>, LineTarget),
    reason: KnobLeftOutReason,
) -> String {
    let track = project
        .tracks
        .iter()
        .find(|own| Host::Track(own.id) == host);
    let track = match (host, track) {
        (Host::Master, _) => "the master".to_owned(),
        (_, Some(track)) => format!("track {:?}", track.name),
        (Host::Track(id), None) => format!("track {id}"),
    };
    let why = match reason {
        KnobLeftOutReason::ClipLine => {
            "a clip that sounded has its own envelope for it, which wins over the line of the song: \
             to write into the clip, turn WRITE on (envelope-arm true) and play it again"
        }
        KnobLeftOutReason::NotAutomatable => "this value cannot change over time",
        KnobLeftOutReason::TooManyLines => {
            "the song of a track can have at most 32 lines: clear one and play it again"
        }
        KnobLeftOutReason::TooManyPoints => {
            "a line can have at most 4096 points: the movements that did not fit were left out"
        }
        KnobLeftOutReason::DocumentFull => "the project cannot hold more notes and points",
        KnobLeftOutReason::Gone => "the track or the device is gone",
        KnobLeftOutReason::OutsidePunch => {
            "its line is written inside the punch range. Outside it the song plays the value from \
             before you touched it, so the knob goes back there when the song is played"
        }
    };
    format!("{target} of {track}: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::writing::grip::grips;
    use aoto_core::MixParam;

    /// 1 周の長さと、動きの間 (tick)。1 周で、点の上限の 3 倍動ける。
    const STEP: u64 = 1_000;
    const LAP: u64 = 3 * MAX_ENVELOPE_POINTS as u64 * STEP;

    fn passage(from: u64, to: u64, at: u64) -> Passage {
        let [from, to, at] = [from, to, at].map(Beats::from_ticks);
        Passage { from, to, at }
    }

    /// 頭からループを回っているときの、どの拍を最後にいつ通ったか。
    fn road(now: u64) -> Vec<Passage> {
        let (lap, into) = (now / LAP * LAP, now % LAP);
        let before = (lap > 0).then(|| passage(lap - LAP + into, lap, into));
        before.into_iter().chain([passage(lap, now, 0)]).collect()
    }

    fn held() -> Held {
        let hand = Hand {
            command: 0,
            track: Host::Master,
            target: Automated::TrackMix {
                param: MixParam::VolumeDb,
            },
            before: ParamValue::Number(0.0),
            moved: true,
            through: None,
        };
        let hand = grips(&Project::default(), &[hand])[0];
        Held::new(&hand, aoto_core::Session::default().position(), 0)
    }

    /// `from` から、`count` 回、間を空けずに動かす。
    fn sweep(own: &mut Held, from: u64, count: u64) {
        for turn in 0..count {
            let at = from + turn * STEP;
            let value = ParamValue::Number(if turn % 2 == 0 { -1.0 } else { -2.0 });
            own.push(at, value, false, || road(at));
        }
    }

    /// 1 周めで点が上限に届いても、あとの周が古い動きを置き換えたら、また溜める。書けなかったところも、置き換わったら言わない。
    #[test]
    fn a_later_lap_makes_room_for_new_movements() {
        let mut own = held();
        sweep(&mut own, 0, LAP / STEP);
        assert!(own.full.is_some(), "1 周めで、いっぱい");
        // 2 周めは 100 回だけ動かして、あとは持っているだけ。
        sweep(&mut own, LAP, 100);
        let last = ParamValue::Number(-7.0);
        for at in [2 * LAP - STEP, 2 * LAP + 200 * STEP] {
            own.push(at, last, false, || road(at));
        }
        assert_eq!(own.full, None);
        assert_eq!(own.stroke.value(), Some(last));
        let now = road(3 * LAP);
        assert!(!own.missed.iter().any(|part| is_on(&now, *part)));
        assert!(own.stroke.len() <= MAX_ENVELOPE_POINTS + 2);
    }

    /// 同じ周のあいだは空かない: 書けなかったところは、覚えている。何時間回しても、覚えるものは増えつづけない。
    #[test]
    fn what_was_missed_stays_known_and_nothing_grows() {
        let mut own = held();
        for lap in 0..20 {
            sweep(&mut own, lap * LAP, LAP / STEP);
            assert!(own.stroke.len() <= 2 * MAX_ENVELOPE_POINTS + 2);
        }
        let now = road(20 * LAP);
        let open = own.full.map(|from| (from, u64::MAX));
        let missed = own.missed.iter().copied().chain(open);
        assert!(missed.into_iter().any(|part| is_on(&now, part)));
        assert!(own.missed.len() <= 4_096, "{}", own.missed.len());
    }
}
