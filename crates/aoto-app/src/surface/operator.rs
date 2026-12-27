//! 割り当てを当てる側 ([`Operator`])。

use std::collections::HashMap;

use aoto_core::{share_of, Command, MappedTo, Mapping, MappingId, ParamValue, Revision};
use aoto_ipc::{Expected, HandMove, Request, View};

use super::bindings::{Aim, Key};
use super::{Move, Portion, Step, NEAR, TOGETHER_NS, TURN_ENDS_NS};
use crate::{App, Error, Order};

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

/// 1 度の回し。
#[derive(Debug)]
struct Turn {
    gesture: String,
    /// 回しているつまみと、最後に動いたとき。
    holds: Vec<(Hold, u64)>,
    /// この回しで動かした先と、いちばん新しいコマンド。
    commands: Vec<(MappedTo, Command)>,
    /// この回しの、最後の編集のあとの revision。
    revision: Revision,
}

impl Move {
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

    /// 先 `target` の、いちばん新しいコマンドにする。
    fn put(&mut self, target: MappedTo, command: Command) {
        match self.commands.iter_mut().find(|(own, _)| *own == target) {
            Some((_, own)) => *own = command,
            None => self.commands.push((target, command)),
        }
    }

    /// この回しで動かした先を、すべて、いまの値にする依頼。
    fn request(&self) -> Request {
        let commands = self.commands.iter().map(|(_, command)| command.clone());
        request_of(commands.collect(), Some(self.gesture.clone()))
    }

    /// 同じ依頼。つまみの動きを書くことになっていれば、`trails` (先と、途中の値と、その時刻) も言う。`now` は、同じ時計のいま。
    fn told(&self, app: &App, trails: &[(MappedTo, Vec<(u64, ParamValue)>)], now: u64) -> Request {
        let Some(unix_ms) = app.writing_clock() else {
            return self.request();
        };
        let moves = trails.iter().flat_map(|(target, trail)| {
            let mut commands = self.commands.iter();
            let command = commands.position(|(own, _)| own == target);
            trail.iter().filter_map(move |(at, value)| {
                Some(HandMove {
                    command: command? + 1,
                    at: unix_ms.saturating_sub(now.saturating_sub(*at) / 1_000_000),
                    value: *value,
                })
            })
        });
        Request::Touch {
            gesture: self.gesture.clone(),
            // つまみから手を離したことは、届かない。
            grip: aoto_ipc::HandGrip::Loose,
            commands: self
                .commands
                .iter()
                .map(|(_, command)| command.clone())
                .collect(),
            moves: moves.collect(),
            expected: Expected::NOTHING,
        }
    }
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
#[derive(Debug, Default)]
pub struct Ran {
    /// 通った依頼と、そのあとの表示。
    pub done: Vec<(View, Request)>,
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
        match app.execute(order) {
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

    /// 取り出したものを、届いた順に当てる。1 つ ([`Step`]) が、多くても依頼 1 つになる。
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

    /// `own` が、いまの値をつかんでいるか、通り過ぎたか。
    fn catches(&self, own: &Move, app: &App, current: ParamValue) -> bool {
        let held = self.holds(own, current);
        let place = own.aim.mapping().place(app.document().session().project());
        held || place.is_some_and(|place| {
            let (low, high) = (share_of(own.low), share_of(own.high));
            (low - NEAR..=high + NEAR).contains(&place)
        })
    }

    fn turn(&mut self, app: &mut App, mut moves: Vec<Move>, now: u64, ran: &mut Ran) {
        // 同じ先を動かすつまみが 2 つあれば、あとに届いたほうが残る。
        moves.sort_by_key(|own| own.arrived);
        let writes = app.writing_clock().is_some();
        let mut fresh: Vec<(MappedTo, Command, bool)> = Vec::new();
        let mut caught: Vec<(&Move, ParamValue)> = Vec::new();
        let mut trails: Vec<(MappedTo, Vec<(u64, ParamValue)>)> = Vec::new();
        for own in &moves {
            let mapping = own.aim.mapping();
            let current = mapping.current(app.document().session().project());
            let (Some(value), Some(current)) = (mapping.value_at(own.last), current) else {
                continue;
            };
            self.waiting.retain(|id| *id != mapping.id);
            if !self.catches(own, app, current) {
                self.grips.remove(&own.hold());
                self.waiting.push(mapping.id);
                continue;
            }
            if let Some(command) = mapping.set(value) {
                // つかむ前の値は、つまみの値にならなかった。
                let skip = if self.holds(own, current) {
                    0
                } else {
                    own.trail.len().saturating_sub(1)
                };
                let trail = own.trail.iter().skip(skip);
                let trail = trail.filter_map(|(at, value)| Some((*at, mapping.value_at(*value)?)));
                let trail: Vec<(u64, ParamValue)> = trail.collect();
                // 動いて戻ったことも、書くことになっていれば、動き。
                let went = writes && trail.iter().any(|(_, passed)| *passed != current);
                trails.push((mapping.target, trail));
                fresh.retain(|(target, ..)| *target != mapping.target);
                fresh.push((mapping.target, command, value != current || went));
                caught.push((own, value));
            }
        }
        let revision = app.document().session().revision();
        let turned: Vec<&Move> = caught.iter().map(|(own, _)| *own).collect();
        let changes = fresh.iter().any(|(.., changes)| *changes);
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
            for (target, command, _) in fresh {
                turn.put(target, command);
            }
            let request = turn.told(app, &trails, now);
            if !ran.record(app, request, None) {
                return;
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
