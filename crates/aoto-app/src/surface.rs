//! 操作盤: MIDI の割り当て ([`aoto_core::Mapping`]) を、画面が送るのと同じ依頼にして実行する。
//!
//! ```text
//! 機器のコールバック ─▶ Surface::receive (たまるだけ。App は触らない) ─▶ Surface::take ─▶ Operator::run ─▶ App::execute
//! ```
//!
//! 2 つに分かれている:
//!
//! - [`Surface`] は、届いたものの置き場。割り当ての写しを持ち、割り当てのあるものだけを受け取る。機器のコールバックが呼ぶので、
//!   すぐに返る: `App` の錠を待たない。
//! - [`Operator`] は、たまったものを、`App` を持ったまま 1 度に当てる。読んだ文書と、当てる文書が、いつも同じ。
//!
//! どちらも、スレッドも錠も持たず、時計も読まない (起こすのは、アプリ本体)。
//!
//! # 値 (つまみ)
//!
//! - **たまらない。** つまみ 1 つにつき、最後の値と、通った範囲だけを持つ。どれだけ速く届いても、当てるのは最新の値だけ。
//! - **拾い上げ (ピックアップ)。** つまみの位置が、いまの値を通り過ぎるまで、値は動かない。つまみに触れたとたんに値が跳ぶと、
//!   音が跳ぶ (音量・共振では、耳に痛い) ため。通り過ぎた (か、[`NEAR`] まで近づいた) ところから、ついていく。画面・CLI・Undo が
//!   値を変えたら、また拾い上げから。拾い上げを待っている割り当ては [`Surface::waiting`] に出る。
//! - **1 度回すのが、Undo 1 回。** 止まってから [`TURN_ENDS_NS`] たつか、ほかの誰かが編集するまでを、1 つのジェスチャーにまとめる。
//!   名前はつまみを回すたびに新しいので、画面のドラッグとも、ほかのつまみともまとまらない。同時に回しているつまみ
//!   ([`TOGETHER_NS`]) は、1 つの組にする (交互に送ると、履歴が 1 目盛りずつに割れる)。
//!
//! # 操作 (パッド)
//!
//! 届いた順に、1 つずつ、すべて当てる (取り替えない)。届いた時刻を持っていくので、起動は、押したときの境界に数えられる
//! ([`crate::Order::pressed`])。[`MAX_PRESSES`] を超えて待たせたら、超えたぶんは捨てて数える。

use std::collections::HashMap;
use std::sync::Arc;

use aoto_core::{
    control_of, share_of, Command, MapControl, MapSource, MappedTo, Mapping, MappingId,
    MidiMessage, ParamValue, Revision, PRESSED_FROM,
};
use aoto_ipc::{DocumentId, Expected, Request, View};

use crate::{App, Document, Error, Order};

/// 当てるのを待てる、押した回数。
pub const MAX_PRESSES: usize = 256;
/// つまみが止まってから、1 度の回しが終わるまで (ナノ秒)。
pub const TURN_ENDS_NS: u64 = 800_000_000;
/// 前のつまみが動いてから、この時間のうちに動き始めたつまみは、同時に回している (ナノ秒)。
pub const TOGETHER_NS: u64 = 100_000_000;
/// いまの値にここまで近づいたら、拾い上げる (範囲の割合。つまみの 1 目盛り半)。
pub const NEAR: f64 = 1.5 / 127.0;

/// サステインペダルの番号。値の割り当てでも、上げたことは弾いた音に渡す。
const SUSTAIN: u8 = 64;

/// つまみかパッド 1 つ (どの入力の、どのチャンネルの、何番か)。入力が `None` なのは、`midi-send`。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    input: Option<Arc<str>>,
    channel: u8,
    control: MapControl,
}

impl Key {
    fn drives(&self, source: &MapSource) -> bool {
        source.matches(self.input.as_deref(), self.channel, self.control)
    }

    /// これだけを指す出どころ。`midi-send` から覚えたものは、どの入力でもよい。
    fn source(&self) -> MapSource {
        MapSource {
            input: self.input.as_deref().map(str::to_owned),
            channel: self.channel,
            control: self.control,
        }
    }
}

/// つまみ 1 つの、まだ当てていない動き。
#[derive(Debug, Clone, PartialEq)]
struct Move {
    key: Key,
    /// 通った範囲 (動き始める前の位置から)。
    low: u8,
    high: u8,
    last: u8,
}

/// パッドを 1 度押したこと。
#[derive(Debug, Clone, PartialEq)]
struct Press {
    key: Key,
    at: Option<u64>,
}

/// 覚えるのを待っている先と、見つけた出どころ。
#[derive(Debug, Clone)]
struct Learning {
    target: MappedTo,
    found: Option<Key>,
}

/// 当てるものがあるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Nothing,
    /// 値だけ。続けて届くので、少し待ってまとめてよい。
    Values,
    /// すぐに当てるもの (押した、覚えた) がある。
    Now,
}

/// 届いたものの置き場。
#[derive(Debug, Default)]
pub struct Surface {
    document: Option<DocumentId>,
    mappings: Arc<[Mapping]>,
    learning: Option<Learning>,
    /// 届いた最後の値 (CC)。
    last: HashMap<Key, u8>,
    moves: Vec<Move>,
    presses: Vec<Press>,
    missed: u32,
    waiting: Vec<MappingId>,
}

/// [`Surface::take`] が取り出したもの。
#[derive(Debug, Default)]
pub struct Taken {
    document: Option<DocumentId>,
    learned: Option<(Key, MappedTo)>,
    moves: Vec<Move>,
    presses: Vec<Press>,
}

impl Surface {
    /// 割り当てを、いまの文書に合わせる。文書が変わりうるたびに呼ぶ。別の文書になったら、前の文書に向けて届いたものは捨てる。
    pub fn follow(&mut self, document: &Document) {
        let project = document.session().project();
        if self.document != Some(document.id()) {
            self.document = Some(document.id());
            self.learning = None;
            self.moves.clear();
            self.presses.clear();
        }
        if *self.mappings != *project.mappings {
            self.mappings = project.mappings.as_slice().into();
        }
        let mappings = &self.mappings;
        self.waiting
            .retain(|id| mappings.iter().any(|mapping| mapping.id == *id));
        let gone = |learning: &mut Learning| project.map_target(learning.target.by_id()).is_err();
        self.learning.take_if(gone);
    }

    /// 次に動いたつまみ・パッドを、`target` に割り当てる。`None` なら、待つのをやめる。
    pub fn learn(&mut self, target: Option<MappedTo>) {
        self.learning = target.map(|target| Learning {
            target,
            found: None,
        });
    }

    /// 覚えるのを待っている先。
    #[must_use]
    pub fn learning(&self) -> Option<MappedTo> {
        self.learning.as_ref().map(|learning| learning.target)
    }

    /// つまみは動いたが、いまの値をまだ拾い上げていない割り当て。
    #[must_use]
    pub fn waiting(&self) -> &[MappingId] {
        &self.waiting
    }

    /// 待たせすぎて捨てた、押した回数。
    #[must_use]
    pub const fn missed(&self) -> u32 {
        self.missed
    }

    /// `input` (`None` は `midi-send`) から、`at` に `message` が届いた。真なら、割り当てが受け取った: 弾いた音にはしない。
    ///
    /// 離したこと (ノートオフ、サステインを上げた) は、いつも弾いた音にも渡す: 押さえたあとで割り当てた鍵が、鳴りっぱなしに
    /// ならない。
    pub fn receive(
        &mut self,
        input: Option<&Arc<str>>,
        at: Option<u64>,
        message: MidiMessage,
    ) -> bool {
        let Some((channel, control, value)) = control_of(message) else {
            return false;
        };
        let key = Key {
            input: input.cloned(),
            channel,
            control,
        };
        let (down, before) = match control {
            MapControl::Note(_) => (value > 0, None),
            MapControl::Cc(_) => {
                let before = self.last.insert(key.clone(), value);
                let was_down = before.is_some_and(|before| before >= PRESSED_FROM);
                (value >= PRESSED_FROM && !was_down, before)
            }
        };
        let released = match control {
            MapControl::Note(_) => !down,
            MapControl::Cc(number) => number == SUSTAIN && value < PRESSED_FROM,
        };
        if let Some(learning) = &mut self.learning {
            let fits = learning.target.accepts(control).is_ok()
                && (down || learning.target.full_range().is_some());
            match &learning.found {
                None if fits => {
                    learning.found = Some(key);
                    return !released;
                }
                Some(found) if *found == key => return !released,
                _ => {}
            }
        }
        let (mut turns, mut hits) = (false, false);
        for mapping in self.mappings.iter().filter(|own| key.drives(&own.source)) {
            match mapping.range {
                Some(_) => turns = true,
                None => hits = true,
            }
        }
        if hits && down {
            if self.presses.len() < MAX_PRESSES {
                self.presses.push(Press {
                    key: key.clone(),
                    at,
                });
            } else {
                self.missed = self.missed.saturating_add(1);
            }
        }
        if turns {
            if let Some(own) = self.moves.iter_mut().find(|own| own.key == key) {
                (own.low, own.high) = (own.low.min(value), own.high.max(value));
                own.last = value;
            } else {
                let before = before.unwrap_or(value);
                self.moves.push(Move {
                    key,
                    low: value.min(before),
                    high: value.max(before),
                    last: value,
                });
            }
        }
        (turns || hits) && !released
    }

    /// `input` がいなくなった: 最後の値を忘れる (つなぎ直したときに、つまみがどこにあるかは分からない)。
    pub fn forget(&mut self, input: &str) {
        self.last
            .retain(|key, _| key.input.as_deref() != Some(input));
    }

    /// 当てるものがあるか。
    #[must_use]
    pub fn due(&self) -> Due {
        let learned = self
            .learning
            .as_ref()
            .is_some_and(|own| own.found.is_some());
        if learned || !self.presses.is_empty() {
            Due::Now
        } else if self.moves.is_empty() {
            Due::Nothing
        } else {
            Due::Values
        }
    }

    /// たまったものを、すべて取り出す。`App` を持ったまま呼び、そのまま [`Operator::run`] に渡す。
    pub fn take(&mut self) -> Taken {
        let learned = self.learning.take_if(|learning| learning.found.is_some());
        Taken {
            document: self.document,
            learned: learned.and_then(|own| Some((own.found?, own.target))),
            moves: std::mem::take(&mut self.moves),
            presses: std::mem::take(&mut self.presses),
        }
    }

    /// 拾い上げを待っている割り当てを、[`Operator::run`] のあとのものにする。
    pub fn wait_for(&mut self, waiting: &[MappingId]) {
        self.waiting.clear();
        self.waiting.extend_from_slice(waiting);
    }
}

/// 1 度の回し。
#[derive(Debug)]
struct Turn {
    key: String,
    controls: Vec<Key>,
    /// この回しで動かした先と、いちばん新しいコマンド。
    commands: Vec<(MappedTo, Command)>,
    /// この回しの、最後の編集のあとの revision。
    revision: Revision,
    moved_at: u64,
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
    fn record(&mut self, app: &mut App, request: Request) -> bool {
        match app.execute(&request) {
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
    document: Option<DocumentId>,
    /// つまみがついていっている割り当てと、最後に当てた値。いまの値がこれと違えば、また拾い上げから。
    held: HashMap<MappingId, ParamValue>,
    waiting: Vec<MappingId>,
    turn: Option<Turn>,
    /// 回した回数 (ジェスチャーの名前にする)。
    turns: u64,
}

impl Operator {
    /// 拾い上げを待っている割り当て。
    #[must_use]
    pub fn waiting(&self) -> &[MappingId] {
        &self.waiting
    }

    /// `taken` を、`app` のいまの文書に当てる。`now` は、いま (ナノ秒。同じ時計で、戻らなければ何でもよい)。
    pub fn run(&mut self, app: &mut App, taken: Taken, now: u64) -> Ran {
        let mut ran = Ran::default();
        let document = app.document().id();
        if self.document != Some(document) {
            *self = Self {
                document: Some(document),
                turns: self.turns,
                ..Self::default()
            };
        }
        if taken.document != Some(document) {
            return ran;
        }
        if let Some((key, target)) = taken.learned {
            let source = key.source();
            let mappings = &app.document().session().project().mappings;
            // もう同じ割り当てがあれば、覚えたのと同じ。
            if !mappings
                .iter()
                .any(|own| own.source == source && own.target == target)
            {
                let target = target.by_id();
                let request = Request::dispatch(Command::MappingAdd { source, target });
                ran.record(app, request);
            }
        }
        for press in taken.presses {
            Self::press(app, &press, &mut ran);
        }
        if !taken.moves.is_empty() {
            self.turn(app, &taken.moves, now, &mut ran);
        }
        let mappings = &app.document().session().project().mappings;
        let here = |id: &MappingId| mappings.iter().any(|mapping| mapping.id == *id);
        self.held.retain(|id, _| here(id));
        self.waiting.retain(here);
        ran
    }

    fn press(app: &mut App, press: &Press, ran: &mut Ran) {
        let hit = |mapping: &&Mapping| press.key.drives(&mapping.source);
        let mappings = &app.document().session().project().mappings;
        let hits: Vec<Mapping> = mappings.iter().filter(hit).cloned().collect();
        for mapping in hits {
            // 切り替えの向きは、当てるときの状態で決まる: 続けて 2 度押せば、もとに戻る。
            let Some(command) = mapping.press(app.document().session().project()) else {
                continue;
            };
            let request = Request::dispatch(command);
            let order = match press.at {
                Some(at) => Order::pressed(&request, at),
                None => Order::from(&request),
            };
            match app.execute(order) {
                Ok(view) => ran.done.push((view, request)),
                Err(error) => ran.failed.push(error),
            }
        }
    }

    fn turn(&mut self, app: &mut App, moves: &[Move], now: u64, ran: &mut Ran) {
        let session = app.document().session();
        let (project, revision) = (session.project(), session.revision());
        let mut fresh: Vec<(MappedTo, Command)> = Vec::new();
        let mut caught = Vec::new();
        let mut changes = false;
        for own in moves {
            for mapping in project
                .mappings
                .iter()
                .filter(|m| own.key.drives(&m.source))
            {
                let (Some(value), Some(current)) =
                    (mapping.value_at(own.last), mapping.current(project))
                else {
                    continue;
                };
                self.waiting.retain(|id| *id != mapping.id);
                let follows = self.held.get(&mapping.id) == Some(&current)
                    || mapping.place(project).is_some_and(|place| {
                        let (low, high) = (share_of(own.low), share_of(own.high));
                        (low - NEAR..=high + NEAR).contains(&place)
                    });
                if !follows {
                    self.held.remove(&mapping.id);
                    self.waiting.push(mapping.id);
                    continue;
                }
                let Some(command) = mapping.set(value) else {
                    continue;
                };
                changes |= value != current;
                caught.push(mapping.clone());
                put(&mut fresh, mapping.target, command);
            }
        }
        if caught.is_empty() {
            return;
        }
        let joins = |turn: &Turn| {
            let idle = now.saturating_sub(turn.moved_at);
            let known = moves.iter().all(|own| turn.controls.contains(&own.key));
            turn.revision == revision && idle < if known { TURN_ENDS_NS } else { TOGETHER_NS }
        };
        let mut turn = self.turn.take().filter(joins).unwrap_or_else(|| {
            self.turns = self.turns.wrapping_add(1);
            Turn {
                key: format!("midi:{}", self.turns),
                controls: Vec::new(),
                commands: Vec::new(),
                revision,
                moved_at: now,
            }
        });
        turn.moved_at = now;
        for own in moves {
            if !turn.controls.contains(&own.key) {
                turn.controls.push(own.key.clone());
            }
        }
        for (target, command) in fresh {
            put(&mut turn.commands, target, command);
        }
        if changes {
            let gesture = Some(turn.key.clone());
            let expected = Expected::NOTHING;
            let request = match turn.commands.as_slice() {
                [(_, only)] => Request::Dispatch {
                    command: only.clone(),
                    expected,
                    gesture,
                },
                all => Request::Batch {
                    commands: all.iter().map(|(_, command)| command.clone()).collect(),
                    expected,
                    gesture,
                },
            };
            if !ran.record(app, request) {
                return;
            }
        }
        let session = app.document().session();
        turn.revision = session.revision();
        for mapping in caught {
            if let Some(value) = mapping.current(session.project()) {
                self.held.insert(mapping.id, value);
            }
        }
        self.turn = Some(turn);
    }
}

/// `target` のコマンドを、新しいものに取り替える (なければ足す)。
fn put(commands: &mut Vec<(MappedTo, Command)>, target: MappedTo, command: Command) {
    match commands.iter_mut().find(|(own, _)| *own == target) {
        Some((_, own)) => *own = command,
        None => commands.push((target, command)),
    }
}
