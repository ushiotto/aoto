//! 演奏を曲に録っているあいだの、つまみの動き。終わったら、曲の時間の線にする (#51)。
//!
//! **聞こえたものが、そのあと曲が鳴らすもの。** 手が触った値は、触ってから、つまみの値で鳴っていたあいだを書く。
//!
//! - **手** は、クリップに書くとき ([`crate::writing`]) と同じ: 値を書く編集のコマンド (画面のつまみ、割り当てたつまみ、マクロ、CLI)。Undo / Redo は手では
//!   ないが、もう触った値を戻したら、戻った値が聞こえたので、それも書く。
//! - **どこまで。** もう曲の線があれば、線がつまみを取り返すまで: 線に戻した、トラックを曲に戻した、演奏が終わった。線がなければ、つまみは、だれも
//!   取り返さない。触る前のところは、触る前の値。終わったあとは、最後の値。
//! - 録り始めたあと、曲が動き出す前に触った値は、線がつまみを待っていれば、動き出したところから書く。線がなければ、ずっと同じ値なので、線は要らない。
//! - **同じ拍を 2 度通ったら、あとが残る。** 動かさずに持っていただけの周も、聞こえていた ([`Performance::road`])。
//! - **クリップと曲の、どちらか一方。** 書くことにしてあって (`envelope-arm`)、起動したクリップが鳴っていれば、クリップに。ほかは曲に。
//! - **クリップが自分の線を持つところには書かない。** 曲の線より勝つので、書いても鳴らない。名前を言う ([`KnobLeftOutReason::ClipLine`])。
//!
//! 時刻から曲の拍を求めるのは、報告 (`Heard`) と印 ([`Performance`]) から。音声スレッドには、何も足さない。拍は、多くて 1 ブロックずれる。

use aoto_core::{
    along_the_song, Automated, Automation, Beats, Command, Drawn, Envelope, Hand, Host, LineHome,
    Override, ParamValue, Passage, Position, Project, Stroke, TrackId, Written,
    MAX_ENVELOPES_PER_CLIP, MAX_ENVELOPE_POINTS,
};
use aoto_ipc::{Heard, KnobLeftOut, KnobLeftOutReason};

use crate::performance::{Performance, Source};
use crate::writing::count::Count;
use crate::writing::pace::Pace;
use crate::writing::{told, JOINED_MS, REMEMBERED_MS};

/// 手が触った値 1 つ。時刻は、どれも、進んだ長さ ([`Performance::elapsed`])。
#[derive(Debug, Clone)]
struct Held {
    host: Host<TrackId>,
    target: Automated,
    /// 触る前の、履歴の位置と、つまみの値。
    since: Position,
    before: ParamValue,
    stroke: Stroke,
    /// 最後に動いた時刻 (アプリの時計)。
    last: u64,
    /// つまみの値で鳴っていたところ。最後のものは、まだ続いているなら `open`。
    ours: Vec<(u64, u64)>,
    open: Option<u64>,
    /// 点の上限に届いて、溜めるのをやめたところ。あとの周が古い動きを置き換えて空いたら、また溜める。
    full: Option<u64>,
    /// 溜めるのをやめていたあいだ。まだ曲に残っているものだけ。
    missed: Vec<(u64, u64)>,
}

impl Held {
    fn new(hand: &Hand, since: Position, last: u64) -> Self {
        Self {
            host: hand.track,
            target: hand.target,
            since,
            before: hand.before,
            stroke: Stroke::new(hand.target.into()),
            last,
            ours: Vec::new(),
            open: None,
            full: None,
            missed: Vec::new(),
        }
    }

    fn is_at(&self, host: Host<TrackId>, target: Automated) -> bool {
        (self.host, self.target) == (host, target)
    }

    /// `at` で、`value` になった。`joined` は、前の動きから続いているか。
    fn push(
        &mut self,
        at: u64,
        value: ParamValue,
        joined: bool,
        road: impl FnOnce() -> Vec<Passage>,
    ) {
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
    fn line(&self, host: Host<TrackId>, target: Automated) -> Option<&Envelope> {
        line_of(self.project, host, target)
    }

    /// `at` での出所。リターン・グループ・マスターは、いつも曲。
    fn source(&self, host: Host<TrackId>, at: u64) -> Source {
        host.track()
            .map_or(Source::Song, |track| self.performance.source(track, at))
    }

    /// 曲を鳴らしているところで、つまみの値が鳴っているか: 線がないか、手が上書きしている。
    fn is_ours(&self, host: Host<TrackId>, target: Automated) -> bool {
        let mut overrides = self.overrides.iter();
        self.line(host, target).is_none()
            || overrides.any(|own| (own.track, own.target) == (host, target))
    }
}

/// 動かした手 1 つ。`moves` は、UNIX 時刻と、先の値。
pub(crate) struct Turn {
    pub(crate) hand: Hand,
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
    waiting: Vec<(Hand, Position)>,
    /// 時間で動かせない値。
    never: Vec<(Host<TrackId>, Automated)>,
}

/// 曲の線と、ならなかったもの。
#[derive(Debug, Default)]
pub(crate) struct Lines {
    pub(crate) drawn: Vec<Drawn>,
    /// `drawn` の、それぞれの先。
    pub(crate) targets: Vec<(Host<TrackId>, Automated)>,
    pub(crate) left_out: Vec<KnobLeftOut>,
    /// 前には線がなかった先のうち、いま曲を鳴らしていて、つまみの値で鳴っているもの。
    pub(crate) new: Vec<Hand>,
}

impl Knobs {
    /// 曲の線にできる値の数。
    pub(crate) const fn count(&self) -> usize {
        self.held.len()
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
    pub(crate) fn touched_early(&mut self, hands: impl Iterator<Item = Hand>, since: Position) {
        for hand in hands {
            let same = |own: &(Hand, _)| (own.0.track, own.0.target) == (hand.track, hand.target);
            if !self.waiting.iter().any(same) {
                self.waiting.push((hand, since));
            }
        }
    }

    /// 曲が動き出した。まだ手のものになっている、線のある値は、そこから持っている。
    fn begin(&mut self, now: Now<'_>) {
        let Some(began) = now.performance.began() else {
            return;
        };
        for (hand, since) in std::mem::take(&mut self.waiting) {
            let (host, target) = (hand.track, hand.target);
            let held = now.line(host, target).is_some() && now.is_ours(host, target);
            let value = now.project.stored(host, target).filter(|_| held);
            if let Some(value) = value {
                let mut own = Held::new(&hand, since, 0);
                own.stroke.push(began, value, false);
                own.open = Some(began.ticks());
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
            let (host, target) = (hand.track, hand.target);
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
                let near = clock.saturating_sub(held.last) <= JOINED_MS;
                held.push(at, value, near, || now.performance.road(at));
                held.last = clock;
                if source != Source::Song || now.is_ours(host, target) {
                    held.open.get_or_insert(at);
                }
            }
        }
    }

    /// いまの値と、つまみの値で鳴っているかを、いまの文書と再生の状態に合わせる。
    pub(crate) fn follow(&mut self, now: Now<'_>) {
        self.begin(now);
        let (before, at) = (self.now, self.reached());
        self.now = at;
        for own in &mut self.held {
            let (host, target) = (own.host, own.target);
            let Some(value) = now.project.stored(host, target) else {
                continue;
            };
            // 溜めるのをやめていたら、値が同じでも、空いたかを見る。
            if own.full.is_some() || own.stroke.value() != Some(value) {
                own.push(at, value, false, || now.performance.road(at));
            }
            let Some(from) = own.open.filter(|_| now.line(host, target).is_some()) else {
                continue;
            };
            let turned = host.track().map(|own| now.performance.turned(own));
            let mut turned = turned.unwrap_or_default().iter();
            let back = turned.find(|own| own.at > from && own.now == Source::Song);
            if let Some(back) = back {
                own.close(back.at);
            } else if now.source(host, at) == Source::Song && !now.is_ours(host, target) {
                own.close(taken_back(now, host, (before.max(from), at)));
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
        for own in &self.held {
            let at = (own.host, own.target);
            let Some(value) = now.project.stored(own.host, own.target) else {
                done.leave_out(now.project, at, KnobLeftOutReason::Gone);
                continue;
            };
            let heard = now.performance.in_window(own.heard(&road));
            let (heard, masked) = masked(heard, laid, at);
            if masked.iter().any(|part| own.stroke.moves_in(part)) {
                done.leave_out(now.project, at, KnobLeftOutReason::ClipLine);
            }
            let line = now.line(own.host, own.target);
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
                Written::Untouched => continue,
                Written::Full => {
                    done.leave_out(now.project, at, KnobLeftOutReason::TooManyPoints);
                    continue;
                }
            };
            let lines = now.project.lines_of(own.host).unwrap_or_default().len();
            let new = done.new_lines(now, own.host);
            if line.is_none() && lines + new >= MAX_ENVELOPES_PER_CLIP {
                done.leave_out(now.project, at, KnobLeftOutReason::TooManyLines);
                continue;
            }
            if full {
                done.leave_out(now.project, at, KnobLeftOutReason::TooManyPoints);
            }
            if line.is_none() && now.source(own.host, self.now) == Source::Song {
                done.new.push(Hand {
                    command: 0,
                    track: own.host,
                    target: own.target,
                    before: value,
                    moved: true,
                    through: None,
                });
            }
            if punched && line.is_none() && value != own.before {
                done.leave_out(now.project, at, KnobLeftOutReason::OutsidePunch);
            }
            done.targets.push(at);
            done.drawn.push(Drawn {
                command: Command::EnvelopeSet {
                    track: host_ref(own.host),
                    scene: LineHome::Song,
                    target: own.target.into(),
                    points,
                },
                since: own.since,
            });
        }
        done
    }
}

impl Lines {
    pub(crate) fn leave_out(
        &mut self,
        project: &Project,
        (track, target): (Host<TrackId>, Automated),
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
        self.new.retain(|own| (own.track, own.target) != at);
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
        own.filter(|own| now.line(own.0, own.1).is_none()).count()
    }
}

/// 曲を鳴らしているトラックが、線を取り返したところ: 見ていなかった `(from, to]` のあいだの、起動の境界。なければ、いま。
fn taken_back(now: Now<'_>, host: Host<TrackId>, (from, to): (u64, u64)) -> u64 {
    if host.track().is_none() {
        return to;
    }
    let lap = now.performance.elapsed(Beats::ZERO);
    let grid = now.project.launch.quantize.grid();
    let from = Beats::from_ticks(from.saturating_sub(lap));
    let next = now.project.meter().at_or_after(grid, from);
    now.performance.elapsed(next).min(to)
}

/// `heard` を、曲の線で鳴らせるところと、置いてあるクリップの、自分の線が勝つところに分ける。
fn masked(
    heard: Vec<Passage>,
    laid: &Project,
    (host, target): (Host<TrackId>, Automated),
) -> (Vec<Passage>, Vec<Passage>) {
    let mut tracks = laid.tracks.iter();
    let track = tracks.find(|own| host == Host::Track(own.id));
    let song = track.map_or_default(|own| own.song.as_slice());
    let clips: Vec<(u64, u64)> = song
        .iter()
        .filter(|own| {
            let line = own.clip.envelope(target.into());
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

fn line_of(project: &Project, host: Host<TrackId>, target: Automated) -> Option<&Envelope> {
    let mut lines = project.lines_of(host)?.iter();
    lines.find(|own| own.target == target.into())
}

fn host_ref(host: Host<TrackId>) -> aoto_core::HostRef {
    match host {
        Host::Master => Host::Master,
        Host::Track(track) => track.into(),
    }
}

fn message(
    project: &Project,
    (host, target): (Host<TrackId>, Automated),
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
