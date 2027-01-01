//! 割り当てを当てる側 ([`Operator`])。

use std::collections::HashMap;

use aoto_core::{Command, MappedTo, Mapping, MappingId, ParamValue, Revision};
use aoto_ipc::{Expected, HandMove, Request, View};

use super::bindings::{Aim, Key};
use super::lines::Lines;
use super::travel::Travel;
use super::{Move, Portion, Step, NEAR, TOGETHER_NS, TURN_ENDS_NS};
use crate::{App, Error, Order, Withheld};

/// どのつまみの (入力とつながりまで)、どの割り当てか。
type Hold = (Key, MappingId);

/// つまみがついていっていること。
#[derive(Debug, Clone, Copy)]
struct Grip {
    /// つかんだときの宛先の番号 ([`Aim::touched`])。ほかの誰かが先を変えたら、違う番号になる。
    touched: u64,
    /// 最後に当てた値。
    value: ParamValue,
    moved: u64,
}

/// 先と、それを動かすコマンド。
type Sent = (MappedTo, Command);
/// 先と、つまみが通った値と、その時刻。
type Trail = (MappedTo, Vec<(u64, ParamValue)>);

/// 1 度の回し。
#[derive(Debug)]
struct Turn {
    gesture: String,
    /// 回しているつまみと、最後に動いたとき。
    holds: Vec<(Hold, u64)>,
    /// この回しで動かした先と、いちばん新しいコマンド。動いた順。
    commands: Vec<Sent>,
    /// この回しの、最後の編集のあとの revision。
    revision: Revision,
}

impl Move {
    /// 途中で通った値と、その時刻。`base` は、動き始める前の値。まだつかんでいなければ (`held` が偽)、つかむ前の値は、つまみの値にならなかった。
    fn passed(&self, mapping: &Mapping, base: ParamValue, held: bool) -> Vec<(u64, ParamValue)> {
        match &self.travel {
            Travel::To { trail, .. } => {
                let skip = if held {
                    0
                } else {
                    trail.len().saturating_sub(1)
                };
                let value = |(at, share): &(u64, f64)| Some((*at, mapping.value_at_share(*share)?));
                trail.iter().skip(skip).filter_map(value).collect()
            }
            Travel::By { trail, .. } => {
                let value = |(at, steps): &(u64, i32)| Some((*at, mapping.stepped(base, *steps)?));
                trail.iter().filter_map(value).collect()
            }
        }
    }

    fn hold(&self) -> Hold {
        (self.key.clone(), self.aim.mapping().id)
    }

    /// `moved` に最後に動いてから、休まずに動き始めたか。
    const fn follows(&self, moved: u64, pause: u64) -> bool {
        self.first.saturating_sub(moved) < pause
    }
}

impl Turn {
    /// `moves` が、この回しの続きか。休んだかどうかは、つまみごとに決まる。
    fn goes_on(&self, moves: &[&Move], revision: Revision) -> bool {
        let latest = self.holds.iter().map(|(_, last)| *last).max();
        let joins = |own: &&Move| {
            let mut holds = self.holds.iter();
            match holds.find(|(hold, _)| *hold == own.hold()) {
                Some((_, last)) => own.follows(*last, TURN_ENDS_NS),
                None => latest.is_some_and(|latest| own.follows(latest, TOGETHER_NS)),
            }
        };
        self.revision == revision && moves.iter().all(joins)
    }

    fn moved(&mut self, own: &Move) {
        let hold = own.hold();
        match self.holds.iter_mut().find(|(known, _)| *known == hold) {
            Some((_, last)) => *last = own.moved,
            None => self.holds.push((hold, own.moved)),
        }
    }

    /// 先 `target` の、いちばん新しいコマンドにする。並びは、動いた順: マクロと、その先の両方を回していれば、あとに動いたほうが残る。
    fn put(&mut self, target: MappedTo, command: Command) {
        self.commands.retain(|(own, _)| *own != target);
        self.commands.push((target, command));
    }

    /// この回しで動かした先を、すべて、いまの値にする依頼。`fresh` は、いま動いたもの。つまみの動きを書くことになっていれば、`trails`
    /// (先と、途中の値と、その時刻) も言う。`now` は、同じ時計のいま。`touched` は、書かなくても手の動きとして送るときの、いまの UNIX 時刻。
    fn requests(
        &self,
        app: &App,
        (fresh, trails): (&[Sent], &[Trail]),
        now: u64,
        touched: Option<u64>,
    ) -> Vec<Request> {
        let Some(unix_ms) = app.writing_clock().or(touched) else {
            let commands = commands_of(&self.commands);
            return vec![request_of(commands, Some(self.gesture.clone()))];
        };
        let clock = |at: u64| unix_ms.saturating_sub(now.saturating_sub(at) / 1_000_000);
        let session = app.document().session();
        let fits = |sent: &[Sent]| session.check_hands(&commands_of(sent)).is_ok();
        if fits(&self.commands) {
            return vec![self.touch(&self.commands, trails, 0, clock)];
        }
        // 書く手は、同じ値を 2 度は動かせない: マクロと、その先は、動いた順に、別の依頼にする。いま動いていないものは送らない
        // (もう 1 度送ると、その値が、いまの動きとして線に残る)。
        let mut parts: Vec<Vec<Sent>> = Vec::new();
        for own in fresh {
            let mut joined = parts.last().cloned().unwrap_or_default();
            joined.push(own.clone());
            if fits(&joined) {
                parts.pop();
                parts.push(joined);
            } else {
                parts.push(vec![own.clone()]);
            }
        }
        let mut since = 0;
        let requests = parts.iter().map(|part| {
            let request = self.touch(part, trails, since, clock);
            let own = trails.iter();
            let own = own.filter(|(target, _)| part.iter().any(|(own, _)| own == target));
            let ends = own.filter_map(|(_, trail)| Some(trail.last()?.0));
            since = ends.fold(since, u64::max);
            request
        });
        requests.collect()
    }

    /// `sent` を、手の動きとして。`since` より前の動きは言わない: 前の依頼が、同じ値を、そこまで書いている。
    /// `since` は先ごとではなく 1 つなので、前の依頼と関わりのない先の、それより前の動きも言わない。1 度に当てる分だけのことで (ふつうは数ミリ秒)、
    /// いちばん新しい値は必ず残る。
    fn touch(
        &self,
        sent: &[Sent],
        trails: &[Trail],
        since: u64,
        clock: impl Fn(u64) -> u64,
    ) -> Request {
        let mut moves = Vec::new();
        for (target, trail) in trails {
            let Some(command) = sent.iter().position(|(own, _)| own == target) else {
                continue;
            };
            let trail = trail.iter().filter(|(at, _)| *at >= since);
            moves.extend(trail.map(|(at, value)| HandMove {
                command: command + 1,
                at: clock(*at),
                value: *value,
            }));
        }
        Request::Touch {
            gesture: self.gesture.clone(),
            // つまみから手を離したことは、届かない。
            grip: aoto_ipc::HandGrip::Loose,
            commands: commands_of(sent),
            moves,
            expected: Expected::NOTHING,
        }
    }
}

fn commands_of(sent: &[Sent]) -> Vec<Command> {
    sent.iter().map(|(_, command)| command.clone()).collect()
}

/// `commands` を、1 つの依頼で。
fn request_of(mut commands: Vec<Command>, gesture: Option<String>) -> Request {
    let expected = Expected::NOTHING;
    match commands.pop() {
        Some(command) if commands.is_empty() => Request::Dispatch {
            command,
            expected,
            gesture,
        },
        last => {
            commands.extend(last);
            Request::Batch {
                commands,
                expected,
                gesture,
            }
        }
    }
}

/// [`Operator::run`] がしたこと。
#[derive(Default)]
pub struct Ran {
    /// 通った依頼と、そのあとの表示。
    pub done: Vec<(Withheld<View>, Request)>,
    /// 通らなかった理由。
    pub failed: Vec<Error>,
}

impl Ran {
    /// 依頼を実行して、書き留める。通ったら真。
    fn record(&mut self, app: &mut App, request: Request, pressed: Option<u64>) -> bool {
        let order = match pressed {
            Some(at) => Order::pressed(&request, at),
            None => Order::from(&request),
        };
        match app.execute_as_news(order) {
            Ok(view) => {
                self.done.push((view, request));
                true
            }
            Err(error) => {
                self.failed.push(error);
                false
            }
        }
    }
}

/// 割り当てを当てる側。
#[derive(Debug, Default)]
pub struct Operator {
    grips: HashMap<Hold, Grip>,
    waiting: Vec<MappingId>,
    turn: Option<Turn>,
    /// 回した回数 (ジェスチャーの名前にする)。
    turns: u64,
}

impl Operator {
    /// 拾い上げを待っている割り当て (いちばんあとに動いたつまみが、まだつかんでいないもの)。
    #[must_use]
    pub fn waiting(&self) -> &[MappingId] {
        &self.waiting
    }

    /// 取り出したものを、届いた順に当てる。1 つ ([`Step`]) が、多くても依頼 1 つになる (書きながら、マクロとその先を
    /// 一緒に回したときだけは、いくつか)。
    pub fn run(&mut self, portion: Portion<'_>) -> Ran {
        let Portion {
            app,
            steps,
            gone,
            now,
        } = portion;
        let mut ran = Ran::default();
        for step in steps {
            match step {
                Step::Learned { key, target } => Self::learned(app, &key, target, &mut ran),
                Step::Press { aims, at, .. } => Self::press(app, &aims, at, &mut ran),
                Step::Turn(moves) => self.turn(app, moves, now, &mut ran),
            }
        }
        let mappings = &app.document().session().project().mappings;
        let here = |id: &MappingId| mappings.iter().any(|mapping| mapping.id == *id);
        self.grips
            .retain(|(key, id), _| here(id) && !gone.contains(&key.input.connection()));
        self.waiting.retain(here);
        ran
    }

    fn learned(app: &mut App, key: &Key, target: MappedTo, ran: &mut Ran) {
        let mappings = &app.document().session().project().mappings;
        // もう動かせるなら、覚えたのと同じ。
        let known = |own: &Mapping| own.target == target && key.drives(&own.source);
        if !mappings.iter().any(known) {
            let (source, target) = (key.source(), target.by_id());
            let request = Request::dispatch(Command::MappingAdd { source, target });
            ran.record(app, request, None);
        }
    }

    fn press(app: &mut App, aims: &[Aim], at: Option<u64>, ran: &mut Ran) {
        // 切り替えの向きは、当てるときの状態で決まる: 続けて 2 度押せば、もとに戻る。
        let project = app.document().session().project();
        let pressed = |aim: &Aim| aim.mapping().press(project);
        let commands: Vec<Command> = aims.iter().filter_map(pressed).collect();
        if !commands.is_empty() {
            ran.record(app, request_of(commands, None), at);
        }
    }

    /// `own` が、前からつかんでいるか。
    fn holds(&self, own: &Move, current: ParamValue) -> bool {
        // 回しているあいだに、別のつまみが同じ先を動かしても、つかんだまま。休んでから戻ったら、つかみ直す。
        self.grips.get(&own.hold()).is_some_and(|grip| {
            grip.touched == own.aim.touched()
                && (grip.value == current || own.follows(grip.moved, TURN_ENDS_NS))
        })
    }

    /// `own` が、いまの値をつかんでいるか、通り過ぎたか。線が動かしているなら (`moving`)、線の値を: 前につかんでいても、もう離れている。
    fn catches(
        &self,
        own: &Move,
        app: &App,
        current: ParamValue,
        moving: Option<ParamValue>,
    ) -> bool {
        // 回した量で動かすつまみには、位置がない: いつでも、いまの値から。
        let Travel::To { low, high, .. } = own.travel else {
            return true;
        };
        let mapping = own.aim.mapping();
        let (held, place) = match moving {
            Some(value) => (false, mapping.place_of(value)),
            None => {
                let place = mapping.place(app.document().session().project());
                (self.holds(own, current), place)
            }
        };
        held || place.is_some_and(|place| (low - NEAR..=high + NEAR).contains(&place))
    }

    fn turn(&mut self, app: &mut App, mut moves: Vec<Move>, now: u64, ran: &mut Ran) {
        // 同じ先を動かすつまみが 2 つあれば、あとに届いたほうが残る。
        moves.sort_by_key(|own| own.arrived);
        let writes = app.writing_clock().is_some();
        let lines = Lines::now(app);
        // 線から取るのに、値がしまってあるままのもの: 編集では何も変わらないので、手の動きとして送る。
        let mut unchanged = false;
        let mut fresh: Vec<(Sent, bool)> = Vec::new();
        let mut caught: Vec<(&Move, ParamValue)> = Vec::new();
        let mut trails: Vec<Trail> = Vec::new();
        let mut reached: Vec<(MappedTo, ParamValue)> = Vec::new();
        for own in &moves {
            let mapping = own.aim.mapping();
            let project = app.document().session().project();
            let current = mapping.current(project);
            // 回した量は、この依頼の中で先に動いたところから数える: 同じ先を 2 つのつまみで回したら、どちらも効く。先にマクロが動かしたなら、
            // マクロが回した値から: どこで区切って当てても、同じ。
            let mut sooner = reached.iter().rev();
            let base = sooner.find_map(|(moved, value)| mapping.led_by(project, *moved, *value));
            // この依頼の中でマクロか別のつまみが先に動かしたら、線はもう離れている。
            let moving = lines.as_ref().and_then(|own| own.moving(app, mapping));
            let heard = moving.filter(|_| base.is_none());
            let base = base.or(heard).or(current);
            let value = match &own.travel {
                Travel::To { last, .. } => mapping.value_at_share(*last),
                Travel::By { steps, .. } => base.and_then(|base| mapping.stepped(base, *steps)),
            };
            let (Some(value), Some(current), Some(base)) = (value, current, base) else {
                continue;
            };
            self.waiting.retain(|id| *id != mapping.id);
            // 線は動いていくので、動かないつまみの上を通ることもある。それは、つかんだことにしない。
            let still = heard.is_some() && !own.travel.moved();
            if still || !self.catches(own, app, current, heard) {
                self.grips.remove(&own.hold());
                self.waiting.push(mapping.id);
                continue;
            }
            if let Some(command) = mapping.set(value) {
                let held = heard.is_none() && self.holds(own, current);
                let trail = own.passed(mapping, base, held);
                reached.retain(|(target, _)| *target != mapping.target);
                reached.push((mapping.target, value));
                // 動いて戻ったことも、書くことになっていれば、動き。
                let went = writes && trail.iter().any(|(_, passed)| *passed != current);
                trails.push((mapping.target, trail));
                fresh.retain(|((target, _), _)| *target != mapping.target);
                let takes = moving.is_some();
                unchanged |= takes && value == current;
                fresh.push(((mapping.target, command), value != current || went || takes));
                caught.push((own, value));
            }
        }
        let revision = app.document().session().revision();
        let turned: Vec<&Move> = caught.iter().map(|(own, _)| *own).collect();
        let changes = fresh.iter().any(|(_, changes)| *changes);
        let fresh: Vec<Sent> = fresh.into_iter().map(|(sent, _)| sent).collect();
        let goes_on = |turn: &Turn| turn.goes_on(&turned, revision);
        if changes {
            let mut turn = self.turn.take().filter(goes_on).unwrap_or_else(|| {
                self.turns = self.turns.wrapping_add(1);
                Turn {
                    gesture: format!("midi:{}", self.turns),
                    holds: Vec::new(),
                    commands: Vec::new(),
                    revision,
                }
            });
            for (target, command) in &fresh {
                turn.put(*target, command.clone());
            }
            let touched = lines.as_ref().filter(|_| unchanged).map(Lines::unix_ms);
            for request in turn.requests(app, (&fresh, &trails), now, touched) {
                if !ran.record(app, request, None) {
                    return;
                }
            }
            turn.revision = app.document().session().revision();
            for own in turned {
                turn.moved(own);
            }
            self.turn = Some(turn);
        } else if let Some(turn) = self.turn.as_mut().filter(|turn| goes_on(turn)) {
            // 値は同じでも、触っている: 休んでいない。
            for own in turned {
                turn.moved(own);
            }
        }
        for (own, value) in caught {
            let grip = Grip {
                touched: own.aim.touched(),
                value,
                moved: own.moved,
            };
            self.grips.insert(own.hold(), grip);
        }
    }
}
