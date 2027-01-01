//! 値を、何フレームかまとめて読む。
//!
//! [`Cursor::read`] は 1 フレームずつ読み、どのフレームでも「クリップは同じか、飛んだか、計画は替わったか」を確かめる。その確かめが、
//! 値の計算そのものよりずっと重い (#178)。ここでは、**何も起きないと分かっているフレームの続き** だけを、値 1 つごとにまとめて
//! 読む ([`Cursor::run`])。計算は同じ式なので、値は 1 ビットも変わらない。起きるフレーム (飛び、起動、折り返し、区間の境目、計画の
//! 取り替え、手のもの) は、いつも [`Cursor::read`] が読む: どちらで読んでも、読み終えたときの [`Cursor`] は同じ。
//!
//! 時計と LFO の値は、同じところを読む値どうしで使い回す ([`Page`])。

use aoto_core::{LineHome, ParamValue, MAX_LFOS_PER_TRACK};

use super::line::{Segment, Shape};
use super::{Cursor, Drive, Motion, Pace, Swung, Tick};
use crate::chain::Smoothed;
use crate::lfo::{Instant, Knob, Wave};

/// まとめて読むフレーム数の上限。
pub(crate) const RUN: usize = 32;

/// 値 1 つの、まとめて読んだフレームごとの値。
pub(crate) type Trail = [f64; RUN];

/// これより短いところは、1 フレームずつ読む (まとめる支度のほうが重い)。
pub(crate) const SHORTEST: usize = 8;

/// `f32` から広げた値を、ちょうどもとに戻す。
#[expect(
    clippy::cast_possible_truncation,
    reason = "f32 から広げた値だけを渡すので、ちょうど戻る"
)]
const fn narrow(value: f64) -> f32 {
    value as f32
}

/// `count` 個の 1 が、`from` 番めのビットから並んだもの。
const fn bits(from: usize, count: usize) -> u32 {
    let ones = if count >= RUN {
        u32::MAX
    } else {
        (1 << count) - 1
    };
    if from >= RUN {
        0
    } else {
        ones << from
    }
}

/// 続いた [`RUN`] フレームまでの、クリップか曲の時計。
struct Stretch {
    /// 最初のフレームの時計と、同じ起動の同じ周が、そこから何フレーム続くか (`None` なら、鳴っていないのが何フレーム続くか)。
    first: Option<Tick>,
    steady: usize,
    /// その続くあいだの、フレームの頭と終わりの tick。
    heads: [u64; RUN],
    ends: [u64; RUN],
}

impl Stretch {
    const BLANK: Self = Self {
        first: None,
        steady: 0,
        heads: [0; RUN],
        ends: [0; RUN],
    };

    /// `len` フレームの時計を読む。`tick` は、何フレームめかの時計。
    fn look(&mut self, len: usize, tick: impl Fn(usize) -> Option<Tick>) {
        self.first = tick(0);
        self.steady = 0;
        let places = self.heads.iter_mut().zip(&mut self.ends).take(len);
        for (index, (head, end)) in places.enumerate() {
            match (tick(index), self.first) {
                (None, None) => {}
                (Some(tick), Some(first)) if tick.goes_on(&first) => {
                    (*head, *end) = (tick.at, tick.end);
                }
                _ => return,
            }
            self.steady = index + 1;
        }
    }

    /// `from` フレームめから、`idle` のとおり何も動かさないのが、何フレーム続くか。
    fn idle(&self, from: usize, idle: impl Fn(&Tick) -> bool) -> usize {
        if self.first.as_ref().is_none_or(idle) {
            self.steady.saturating_sub(from)
        } else {
            0
        }
    }
}

/// 続いた [`RUN`] フレームまでの、同じ遅れで読む時計。
pub(crate) struct Page {
    /// いま書いている音の、何フレームめからか。
    at: usize,
    late: u32,
    len: usize,
    /// 鳴っているクリップと、鳴らしている曲。線がなければ、どちらも、ずっと鳴っていないのと同じ。
    clip: Stretch,
    song: Stretch,
    /// 1 つ前のフレームと、フレームごとの、曲の時計。読めないところがあるか、LFO がなければ `None`。
    before: Option<Instant>,
    now: Option<[Instant; RUN]>,
    /// LFO ごとの、フレームごとの値と、1 つ前のフレームから飛んだところ。使うものだけを作る。
    waves: [Option<Sway>; MAX_LFOS_PER_TRACK],
}

/// LFO 1 つの、[`Page`] のあいだの値。
struct Sway {
    levels: Trail,
    leaps: u32,
}

/// まとめて読めたフレーム。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Run {
    /// 1 フレームも読めない。[`Cursor::read`] で読む。
    Nothing,
    /// どのフレームも [`Motion::Still`]。
    Still(usize),
    /// どのフレームも、飛ばない [`Motion::At`]。
    At(usize),
}

impl Page {
    /// まだ何も読まないもの。大きいので (大半は LFO の置き場)、作ってから動かさず、置いたところで [`Self::open`] する。
    #[inline]
    pub(crate) const fn blank() -> Self {
        Self {
            at: 0,
            late: 0,
            len: 0,
            clip: Stretch::BLANK,
            song: Stretch::BLANK,
            before: None,
            now: None,
            waves: [const { None }; MAX_LFOS_PER_TRACK],
        }
    }

    /// いま書いている音の `at` フレームめから `len` フレームを、`late` フレーム前の時計で読む。[`Self::blank`] のものに、1 度だけ。
    pub(crate) fn open(&mut self, drive: &Drive<'_>, at: usize, late: u32, len: usize) {
        debug_assert_eq!(self.len, 0, "前に読んだものが残っている");
        let len = len.min(RUN);
        (self.at, self.late, self.len) = (at, late, len);
        (self.clip.steady, self.song.steady) = (len, len);
        if !drive.lanes.clips.is_empty() {
            (self.clip).look(len, |index| drive.score.at(at + index, late));
        }
        if drive.lanes.song.is_some() {
            (self.song).look(len, |index| drive.score.song_at(at + index, late));
        }
        if !drive.mods.is_empty() {
            self.before = drive.clock.at(at, late.saturating_add(1));
            self.now = self.instants(drive);
        }
    }

    fn instants(&self, drive: &Drive<'_>) -> Option<[Instant; RUN]> {
        let mut now = [drive.clock.at(self.at, self.late)?; RUN];
        for (index, place) in now.iter_mut().enumerate().take(self.len).skip(1) {
            *place = drive.clock.at(self.at + index, self.late)?;
        }
        Some(now)
    }

    /// `from` フレームめの 1 つ前の、曲の時計。
    fn previous(&self, from: usize) -> Option<Instant> {
        match from.checked_sub(1) {
            Some(index) => self.now.as_ref()?.get(index).copied(),
            None => self.before,
        }
    }

    /// `index` 番めの LFO (`wave`) の値。
    fn wave(&mut self, index: usize, wave: &Wave) -> Option<&Sway> {
        let place = self.waves.get_mut(index)?;
        if place.is_none() {
            let (before, now) = (self.before?, self.now.as_ref()?);
            let mut levels = [0.0; RUN];
            let leaps = wave.follow(before, now.get(..self.len)?, &mut levels);
            *place = Some(Sway { levels, leaps });
        }
        place.as_ref()
    }

    /// `home` の時計。
    const fn stretch<C>(&self, home: LineHome<C>) -> &Stretch
    where
        C: Copy,
    {
        match home {
            LineHome::Song => &self.song,
            LineHome::Clip(_) => &self.clip,
        }
    }
}

impl Tick {
    /// `first` と同じ起動の、同じ周の中のフレームか (フレームの中でも、折り返さない)。
    fn goes_on(&self, first: &Self) -> bool {
        (self.home, self.launch, self.run) == (first.home, first.launch, first.run)
            && self.lap == first.lap
            && self.end_lap == first.lap
    }
}

impl Segment {
    /// クリップか曲の頭から `heads` tick のところの値。
    fn follow(&self, heads: &[u64], out: &mut [f64]) {
        let Some(start) = self.value.number().filter(|_| self.shape != Shape::Hold) else {
            // 途中のない選択肢 ([`ParamValue::level`]) は、追いかけるところがないので、何を書いても使わない。
            out.fill(f64::from(self.value.level().unwrap_or(0.0)));
            return;
        };
        let start = f64::from(start);
        let end = f64::from(self.end);
        let (low, high) = (start.min(end), start.max(end));
        #[expect(
            clippy::cast_possible_truncation,
            reason = "f32 の 2 つの値のあいだにあるので、あふれない"
        )]
        let kept = |value: f64| f64::from(value.clamp(low, high) as f32);
        let gone = |head: &u64| head.saturating_sub(self.head) as f64;
        let places = out.iter_mut().zip(heads);
        match self.shape {
            Shape::Hold => {}
            Shape::Line(slope) => {
                places.for_each(|(out, head)| *out = kept(start + slope * gone(head)));
            }
            Shape::Curve(rate) => {
                places.for_each(|(out, head)| *out = kept(start * (rate * gone(head)).exp()));
            }
            Shape::Bent { span, rate } => places.for_each(|(out, head)| {
                *out = kept(start + span * (rate * gone(head)).exp_m1());
            }),
            Shape::BentCurve { span, rate } => places.for_each(|(out, head)| {
                *out = kept(start * (span * (rate * gone(head)).exp_m1()).exp());
            }),
        }
    }
}

impl Cursor {
    /// `page` の `from` フレームめから、何も起きないあいだの値を `out` に書く。[`Self::read`] を、その数だけ呼んだのと同じ。
    /// `out` は、`from` からの置き場。
    pub(crate) fn run(
        &mut self,
        drive: &Drive<'_>,
        page: &mut Page,
        from: usize,
        stored: f32,
        out: &mut [f64],
    ) -> Run {
        // 計画かテンポが替わったところは、`read` が引き直す。
        if !self.knows(drive) || self.knob.is_some() != self.swung.is_some() {
            return Run::Nothing;
        }
        let line = if let Some((seen, _)) = self.seen {
            let Some((lane, count)) = self.along(drive, page, from, seen) else {
                return Run::Nothing;
            };
            let count = count.min(out.len());
            let (Some(heads), Some(places)) = (
                page.stretch(seen.home).heads.get(from..from + count),
                out.get_mut(..count).filter(|out| !out.is_empty()),
            ) else {
                return Run::Nothing;
            };
            lane.follow(heads, places);
            count
        } else {
            let count = self.idle(page, from).min(out.len());
            if count == 0 {
                return Run::Nothing;
            }
            if self.knob.is_none() {
                return Run::Still(count);
            }
            if let Some(places) = out.get_mut(..count) {
                places.fill(f64::from(stored));
            }
            count
        };
        let out = out.get_mut(..line).unwrap_or_default();
        let Some((before, knob)) = self.swung.zip(self.knob) else {
            let base = out.last().copied().unwrap_or(0.0);
            self.keep(page, from + line - 1, narrow(base));
            return Run::At(line);
        };
        let knob = drive.mods.knob(knob);
        let Some((count, swung)) = knob.and_then(|knob| swing(knob, before, page, from, out))
        else {
            return Run::Nothing;
        };
        self.keep(page, from + count - 1, swung.base);
        self.swung = Some(swung);
        Run::At(count)
    }

    /// `page` の `from` フレームめから、クリップの線が、この値を動かさないと分かっているのが、何フレーム続くか。
    fn clip_idle(&self, page: &Page, from: usize) -> usize {
        page.clip.idle(from, |own| {
            matches!(own.home, LineHome::Clip(clip) if self.lacks == Some(clip))
                || self.by_hand.contains(&Some(own.launch))
        })
    }

    /// 同じく、クリップの線も、曲の線も。
    fn idle(&self, page: &Page, from: usize) -> usize {
        let song = page.song.idle(from, |own| {
            self.song.is_none() || self.by_hand.contains(&Some(own.launch))
        });
        self.clip_idle(page, from).min(song)
    }

    /// 線の、いまの区間と、`from` フレームめから何フレームその中にいるか。`seen` は、最後に読んだ時計。
    fn along(
        &self,
        drive: &Drive<'_>,
        page: &Page,
        from: usize,
        seen: Tick,
    ) -> Option<(Segment, usize)> {
        let own = page.stretch(seen.home);
        own.first.filter(|first| {
            (seen.home, seen.launch, seen.run) == (first.home, first.launch, first.run)
                && seen.end_lap == first.lap
        })?;
        // 曲の線を読むのは、クリップの線が動かさないあいだだけ。
        let steady = match seen.home {
            LineHome::Song => own.steady.min(from + self.clip_idle(page, from)),
            LineHome::Clip(_) => own.steady,
        };
        let (heads, ends) = (&own.heads, own.ends.get(from..steady)?);
        let lane = drive.lanes.lane(self.lane)?;
        let (place, part) = self.at;
        let own = self.parts.get(part).copied().flatten()?;
        let [_, second] = self.parts;
        let border = second.filter(|_| part == 0).map(|second| second.from);
        let count = border
            .or_else(|| lane.until(place))
            .map_or(ends.len(), |next| {
                ends.iter().take_while(|end| **end < next).count()
            });
        // 区間の頭をまたぐフレームは、`read` が読む。ふつうはもう読んであるが、鳴り始めは、遅れが溜まるまで同じフレームを読み続けるので、
        // その中に線の角があると、溜まって初めてのフレームも、またいでいる。
        let started = heads.get(from).is_some_and(|head| own.from <= *head);
        started.then_some((own, count))
    }

    /// `index` フレームめまで読んだ。`value` は、そのフレームでの線の値 (数でない値は、区間の中では変わらない)。
    fn keep(&mut self, page: &Page, index: usize, value: f32) {
        let Some((seen, last)) = &mut self.seen else {
            return;
        };
        let own = page.stretch(seen.home);
        let tick = own.first.zip(own.heads.get(index).zip(own.ends.get(index)));
        if let Some((first, (at, end))) = tick {
            *seen = Tick {
                at: *at,
                end: *end,
                ..first
            };
            if last.number().is_some() {
                *last = ParamValue::Number(value);
            }
        }
    }

    /// `page` の先頭から `len` フレームのあいだ、何も動かさず、何も起きないか。
    pub(crate) fn idles(&self, drive: &Drive<'_>, page: &Page, len: usize) -> bool {
        self.knows(drive) && !self.is_driven() && self.knob.is_none() && len <= self.idle(page, 0)
    }

    /// 選択肢のように、あいだの値がなく、設定から読む値 `now` が、`page` の先頭から何フレームそのままか。
    pub(crate) fn holds(
        &self,
        drive: &Drive<'_>,
        page: &mut Page,
        now: Option<ParamValue>,
        len: usize,
    ) -> usize {
        let settled = self.seen.is_none_or(|(_, value)| Some(value) == now);
        let (mut trial, mut out) = (*self, [0.0; RUN]);
        let out = out.get_mut(..len).unwrap_or_default();
        match trial.run(drive, page, 0, 0.0, out) {
            Run::Still(count) | Run::At(count) if settled => count,
            _ => 0,
        }
    }
}

/// もとの値 `out` (`from` フレームめから) に、LFO の揺れを足す。飛ぶフレームの手前まで。
fn swing(
    knob: &Knob,
    before: Swung,
    page: &mut Page,
    from: usize,
    out: &mut [f64],
) -> Option<(usize, Swung)> {
    // 鳴り始めは、遅れが溜まるまで、始まりの時刻を読み続ける。溜まって初めてのフレームが読むのは、前のフレームと同じ時刻: 値も同じで、
    // 始まりにちょうど LFO の角があっても、そのフレームを `read` が読むだけ。ほかに時計が飛ぶのは、計画が替わったとき (`read` が読む)。
    debug_assert!(
        [page.previous(from), page.previous(from + 1)].contains(&Some(before.now)),
        "曲の時計が、前に読んだフレームから続いていません"
    );
    let mut sums = [0.0; RUN];
    let mut leaps = 0;
    for (index, wave, depth) in knob.pulls() {
        let sway = page.wave(index, wave)?;
        // 量が 0 の LFO は、何も動かさないので、飛びにも数えない ([`Knob::jumps`])。
        if depth != 0.0 {
            leaps |= sway.leaps;
        }
        let levels = sway.levels.get(from..)?;
        for (sum, level) in sums.iter_mut().zip(levels) {
            *sum += depth * level;
        }
    }
    let clear = usize::try_from((leaps >> from).trailing_zeros()).unwrap_or(0);
    let count = out.len().min(clear);
    let last = count.checked_sub(1)?;
    let (mut base, mut value) = (0.0, 0.0);
    for (place, sum) in out.iter_mut().zip(&sums).take(count) {
        base = narrow(*place);
        value = knob.shift(base, *sum);
        *place = f64::from(value);
    }
    let now = page.now.as_ref()?.get(from + last).copied()?;
    let turning = page.previous(from + last) != Some(now);
    Some((
        count,
        Swung {
            now,
            base,
            value,
            turning,
        },
    ))
}

/// 値 1 つを、`page` の先頭から `trail` の長さだけ動かし、フレームごとの値を `trail` に書く。返すのは、値の変わったフレーム
/// (0 番めのビットから)。[`Course::plot`] と [`Course::travel`] を続けたもの。
pub(crate) fn glide(
    value: &mut Smoothed,
    cursor: &mut Cursor,
    place: (&Drive<'_>, &mut Page),
    stored: f32,
    speed: Option<&Pace>,
    trail: &mut [f64],
) -> u32 {
    Course::plot(cursor, place, stored, speed, trail).travel(value, trail)
}

/// 続けて読めたのが [`SCRAP`] フレームより短かったら、[`CROWDED`] フレームは 1 フレームずつ読む (点が詰まっている線)。
const SCRAP: usize = 4;
const CROWDED: usize = 8;

/// 値 1 つの、読み終えた行き先。`trail` には、フレームごとの目標が入っている。
pub(crate) struct Course<'a> {
    /// 目標のあるフレーム。
    aimed: u32,
    /// 目標の飛ぶフレーム。
    jumps: u32,
    /// つまみへ放すフレーム。
    freed: u32,
    stored: f32,
    /// `None` なら、つながない。
    speed: Option<&'a Pace>,
}

impl<'a> Course<'a> {
    /// `page` の先頭から `trail` の長さだけ読む。まだ何も通していないところと、時計を読むところが移る途中では呼ばない: そこは、
    /// 呼ぶ側が 1 フレームずつ動かす。`stored` は、つまみの値。
    pub(crate) fn plot(
        cursor: &mut Cursor,
        (drive, page): (&Drive<'_>, &mut Page),
        stored: f32,
        speed: Option<&'a Pace>,
        trail: &mut [f64],
    ) -> Self {
        let mut course = Self {
            aimed: 0,
            jumps: 0,
            freed: 0,
            stored,
            speed,
        };
        let mut done = 0;
        let mut apart = 0;
        while let Some(rest) = trail.get_mut(done..).filter(|rest| !rest.is_empty()) {
            let run = if done < apart {
                Run::Nothing
            } else {
                cursor.run(drive, page, done, stored, rest)
            };
            let count = match run {
                Run::Still(count) => count,
                Run::At(count) => {
                    course.aimed |= bits(done, count);
                    count
                }
                Run::Nothing => {
                    match cursor.read(Some(*drive), page.at + done, page.late, || stored) {
                        Motion::At { value, jumps } => {
                            if let Some(place) = rest.first_mut() {
                                *place = f64::from(value.level().unwrap_or(stored));
                            }
                            course.aimed |= bits(done, 1);
                            course.jumps |= bits(done, usize::from(jumps));
                        }
                        Motion::Free => course.freed |= bits(done, 1),
                        Motion::Still => {}
                    }
                    1
                }
            };
            if run != Run::Nothing && count < SCRAP {
                apart = done + count + CROWDED;
            }
            done += count;
        }
        course
    }

    /// 目標が飛ばず、`value` がもう追いついているか。
    pub(crate) fn is_calm(&self, value: &Smoothed) -> bool {
        self.jumps == 0 && self.freed == 0 && !value.ramping()
    }

    /// `trail` の長さだけ、行き先を追う。返すのは、値の変わったフレーム。
    pub(crate) fn travel(&self, value: &mut Smoothed, trail: &mut [f64]) -> u32 {
        let mut moved = 0;
        for (index, place) in trail.iter_mut().enumerate() {
            moved |= self.step(index, value, place) << index;
        }
        moved
    }

    /// `index` フレームめだけ追う。`place` は、そのフレームの目標で、そこに値を書く。変わったら 1。
    ///
    /// 追いついていない値の次のフレームは、前のフレームの割り算と `powf` を待つ。値がいくつもあるなら、フレームごとに値を並べて
    /// 進めるほうが速い: 待つあいだに、隣の値を計算できる。
    pub(crate) fn step(&self, index: usize, value: &mut Smoothed, place: &mut f64) -> u32 {
        let has = |frames: u32| frames >> index & 1 == 1;
        let before = value.current().to_bits();
        if !has(self.aimed) {
            let freed = has(self.freed);
            if freed {
                value.release(self.stored, self.speed.map_or(0, |speed| speed.ramp));
            }
            let moves = value.ramping();
            value.advance();
            *place = value.current();
            return u32::from(moves || freed);
        }
        let target = narrow(*place);
        if let Some(speed) = self.speed {
            if has(self.jumps) {
                value.hurry(speed.ramp);
            }
            value.chase(target, speed);
        } else {
            value.snap(target);
        }
        *place = value.current();
        u32::from(place.to_bits() != before)
    }
}

/// 目標へ向かう途中の値を、`trail` の長さだけ進める。返すのは、値の変わったフレーム ([`glide`] と同じ形)。
pub(crate) fn coast(value: &mut Smoothed, trail: &mut [f64]) -> u32 {
    if !value.ramping() {
        trail.fill(value.current());
        return 0;
    }
    let mut count = 0;
    for place in trail {
        if value.ramping() {
            value.advance();
            count += 1;
        }
        *place = value.current();
    }
    bits(0, count)
}
