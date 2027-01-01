//! 操作盤: MIDI の割り当て ([`aoto_core::Mapping`]) を、画面が送るのと同じ依頼にして実行する。
//!
//! ```text
//! 機器のコールバック ─▶ Surface::receive (宛先を決めて、並べる) ─▶ Surface::take ─▶ Operator::run ─▶ App::execute
//! ```
//!
//! 2 つに分かれている:
//!
//! - [`Surface`] は、届いたものの列。割り当ての写しを持ち、割り当てのあるものだけを受け取る。機器のコールバックが呼ぶので、
//!   すぐに返る: `App` の錠を待たない。
//! - [`Operator`] は、列から取り出したものを、`App` を持ったまま当てる。取り出したもの ([`Portion`]) が `App` を借りているので、
//!   取り出してから当てるまでに、ほかの誰かが文書を変えることはない (型が通らない)。
//!
//! どちらも、スレッドも錠も持たず、時計も読まない (起こすのは、アプリ本体)。
//!
//! # 宛先は、届いたときに決まる
//!
//! 届いたものは、その場で、そのときの割り当てを引いて宛先 (`bindings::Aim`) を持ち、届いた順に並ぶ。割り当てを消した・
//! 変えた、別の文書になった、先の値やスイッチをほかの誰か (画面・CLI・Undo) が変えたら、その前に届いて待っているものは捨てる。
//! 新しい割り当てに、前に届いたものが当たることはない。
//!
//! 同じ先に、決まった入力の割り当てと、どの入力でもよい割り当てがあれば、決まったほうだけが動く。
//!
//! # 値 (つまみ)
//!
//! - **たまらない。** 続けて届いた動きは、つまみと割り当ての組ごとに、最後の値と、通った範囲だけにまとめる。どれだけ速く届いても、
//!   当てるのは最新の値だけ。まとめるのは、押したものを挟まないあいだだけで、押したことを追い越さない。
//! - **拾い上げ (ピックアップ)。** つまみの位置が、いまの値を通り過ぎるまで、値は動かない。つまみに触れたとたんに値が跳ぶと、
//!   音が跳ぶ (音量・共振では、耳に痛い) ため。通り過ぎた (か、[`NEAR`] まで近づいた) ところから、ついていく。画面・CLI・Undo が
//!   値を変えたら、また拾い上げから。つかんでいるかは、入力・つながり・割り当ての組ごと。2 つのつまみが同じ先をつかんで
//!   回しているあいだは、あとに届いたほうが残る。拾い上げを待っている割り当ては [`Surface::waiting`] に出る。
//! - **14 bit の位置** (`MapControl::Cc14`) は、上と下の 7 bit が別のメッセージで届く。上だけが届いたあいだは、動いた向きの手前の端にいる
//!   ことにする ([`Halves`]): 前の位置と次の位置のあいだなので、行き過ぎて戻ることがない。待たないし、時計も見ない。
//! - **回した量で送るつまみ** (`MapControl::CcTwos` など) は、いまの値から動かすので、拾い上げはない。届いた量は足し合わせる。同じ先を 2 つで
//!   回せば、どちらの量も効く。
//! - **1 度回すのが、Undo 1 回。** 止まってから [`TURN_ENDS_NS`] たつか、ほかの誰かが編集するまでを、1 つのジェスチャーにまとめる。
//!   名前はつまみを回すたびに新しいので、画面のドラッグとも、ほかのつまみともまとまらない。同時に回しているつまみ
//!   ([`TOGETHER_NS`]) は、1 つの組にする (交互に送ると、履歴が 1 目盛りずつに割れる)。休んだかどうかはつまみごとで、組の中の
//!   1 つが休んでから回り始めたら、ほかが回り続けていても、新しい段。
//!
//! # 操作 (パッド)
//!
//! 届いた順に、すべて当てる (取り替えない)。1 度押して動く編集 (ミュートなど) がいくつもあれば、1 つの組にする: Undo 1 回で戻る。
//! 届いた時刻を持っていくので、起動は、押したときの境界に数えられる ([`crate::Order::pressed`])。[`MAX_PRESSES`] を超えて
//! 待たせたら、超えたぶんは捨てて数える。
//!
//! # 覚えるあいだ
//!
//! 次に動いたものが割り当てになるまで、ほかの割り当ても、新しく弾いた音も止める ([`Surface::learn`])。離したことは通す。

mod bindings;
mod lines;
mod operator;
mod travel;

use std::collections::{HashMap, HashSet, VecDeque};

use aoto_core::{control_of, share_of, MapControl, MappedTo, MappingId, MidiMessage, PRESSED_FROM};

pub use bindings::{Input, Sight};
pub use operator::{Operator, Ran};

use crate::App;
use bindings::{Aim, Bindings, Key};
use travel::{Halves, Pull, Travel};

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

/// つまみ 1 つが、割り当て 1 つを動かした、まだ当てていない動き。
#[derive(Debug)]
struct Move {
    key: Key,
    aim: Aim,
    travel: Travel,
    /// 最後の値が、何番目に届いたか。
    arrived: u64,
    /// 最初と最後に動いたとき。
    first: u64,
    moved: u64,
}

/// 当てるのを待っているもの 1 つ。多くても、依頼 1 つになる。
#[derive(Debug)]
enum Step {
    /// 覚えた。
    Learned { key: Key, target: MappedTo },
    /// 押した。編集はいくつでもまとめ、再生の操作は 1 つずつ。
    Press {
        aims: Vec<Aim>,
        at: Option<u64>,
        /// 1 度押したことの、最初の 1 つか。
        first: bool,
    },
    /// 押したことを挟まずに届いた、つまみの動き。
    Turn(Vec<Move>),
}

impl Step {
    /// 宛先の古くなったものを除く。何も残らなければ偽。
    fn keep(&mut self, still: impl Fn(&Aim) -> bool) -> bool {
        match self {
            Self::Learned { .. } => true,
            Self::Press { aims, .. } => {
                aims.retain(still);
                !aims.is_empty()
            }
            Self::Turn(moves) => {
                moves.retain(|own| still(&own.aim));
                !moves.is_empty()
            }
        }
    }
}

/// 覚えるのを待っている先。
#[derive(Debug)]
struct Learning {
    target: MappedTo,
    /// 見つけて、列に並べた ([`Step::Learned`])。当てるまで、待っているのと同じ。
    found: bool,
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

/// つまみの、最後の位置。この中身の割り当てができてから動いたものだけ。
#[derive(Debug, Clone, Copy)]
struct Place {
    made: u64,
    /// 範囲の中の位置。
    share: f64,
    /// 14 bit で送るつまみの、上と下。
    halves: Option<Halves>,
}

/// 届いたものの列。
#[derive(Debug, Default)]
pub struct Surface {
    bindings: Bindings,
    learning: Option<Learning>,
    /// 待ち始めた回数。
    learns: u32,
    places: HashMap<(Key, MappingId), Place>,
    /// 押したままの、CC のボタン。
    down: HashSet<Key>,
    steps: VecDeque<Step>,
    /// 届いたものの数。
    arrived: u64,
    missed: u32,
    waiting: Vec<MappingId>,
    /// いなくなった入力のつながり。
    gone: Vec<u32>,
    /// 取り出したものを、当てているところ: 先が変わっても、変えたのは割り当て自身。
    applying: bool,
}

/// [`Surface::take`] が取り出したもの。当て終わるまで、`App` を借りている。
#[must_use = "Operator::run に渡さないと、届いたものが失われる"]
pub struct Portion<'a> {
    app: &'a mut App,
    steps: Vec<Step>,
    gone: Vec<u32>,
    /// 取り出した時刻。
    now: u64,
}

impl Surface {
    /// 割り当てを、いまの文書に合わせる。文書が変わりうるたびに呼ぶ。宛先が変わったものは捨てる。
    pub fn follow(&mut self, sight: &Sight<'_>) {
        if self.bindings.document() != Some(sight.document()) {
            self.learning = None;
            self.steps.clear();
        }
        if self.bindings.follow(sight, self.applying) {
            let bindings = &self.bindings;
            self.steps
                .retain_mut(|step| step.keep(|aim| bindings.has(aim)));
            self.places
                .retain(|(_, id), place| bindings.has_made(*id, place.made));
            self.waiting.retain(|id| bindings.has_id(*id));
        }
        let learning = self.learning();
        if learning.is_some_and(|target| !sight.still_has(target)) {
            self.stop_learning();
        }
    }

    fn stop_learning(&mut self) {
        self.learning = None;
        self.steps
            .retain(|step| !matches!(step, Step::Learned { .. }));
    }

    /// 次に動いたつまみ・パッドを、`target` に割り当てる。`None` なら、待つのをやめる。`only` があれば、その番号
    /// ([`Surface::learns`]) の待ちが続いているときだけ: 別の誰かが待ち始めていたら、何もしない。
    pub fn learn(&mut self, target: Option<MappedTo>, only: Option<u32>) {
        if only.is_some_and(|only| self.learning.is_none() || only != self.learns) {
            return;
        }
        self.stop_learning();
        self.learning = target.map(|target| Learning {
            target,
            found: false,
        });
        if self.learning.is_some() {
            self.learns = self.learns.wrapping_add(1);
        }
    }

    /// 覚えるのを待っている先。
    #[must_use]
    pub fn learning(&self) -> Option<MappedTo> {
        self.learning.as_ref().map(|learning| learning.target)
    }

    /// 最後に待ち始めたものの番号。
    #[must_use]
    pub const fn learns(&self) -> u32 {
        self.learns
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

    /// `input` から `message` が届いた。真なら、受け取った: 弾いた音にはしない。`at` は届いた時刻 (ホストの時計。分からなければ
    /// `None`)、`now` はいま (ナノ秒。同じ時計で、戻らなければ何でもよい)。
    ///
    /// 離したこと (ノートオフ、サステインを上げた) は、いつも弾いた音にも渡す: 押さえたあとで割り当てた鍵が、鳴りっぱなしに
    /// ならない。
    pub fn receive(
        &mut self,
        input: &Input,
        at: Option<u64>,
        now: u64,
        message: MidiMessage,
    ) -> bool {
        let Some((channel, control, value)) = control_of(message) else {
            return false;
        };
        let key = Key {
            input: input.clone(),
            channel,
            control,
        };
        self.arrived += 1;
        let (down, released) = match control {
            MapControl::Note(_) => (value > 0, value == 0),
            MapControl::Cc(number) if value < PRESSED_FROM => {
                self.down.remove(&key);
                (false, number == SUSTAIN)
            }
            MapControl::Cc(_) => (self.down.insert(key.clone()), false),
            // 送り方は、割り当てのほうにある。届くのは、ただの CC。
            _ => (false, false),
        };
        let aims = self.bindings.aims(&key);
        let mapped = !aims.is_empty();
        let (values, operations): (Vec<Aim>, Vec<Aim>) = aims
            .into_iter()
            .partition(|aim| aim.mapping().range.is_some());
        // 覚えるあいだも、つまみの位置は覚えておく。
        let mut turns = Vec::with_capacity(values.len());
        for aim in values {
            let knob = key.knob(&aim.mapping().source);
            if let Some(pull) = self.pull(&key, &knob, &aim, value) {
                turns.push((knob, aim, pull));
            }
        }
        if let Some(learning) = &mut self.learning {
            let target = learning.target;
            let fits = target.accepts(control).is_ok() && (down || target.full_range().is_some());
            if fits && !learning.found {
                learning.found = true;
                self.steps.push_back(Step::Learned { key, target });
            }
            return !released;
        }
        if down && !operations.is_empty() {
            self.press(operations, at);
        }
        for (knob, aim, pull) in turns {
            self.turn(knob, aim, pull, now);
        }
        mapped && !released
    }

    /// `key` に届いた `value` が、つまみ `knob` の割り当て `aim` をどう動かすか。位置なら、覚えておく。動かさないなら `None`。
    fn pull(&mut self, key: &Key, knob: &Key, aim: &Aim, value: u8) -> Option<Pull> {
        let control = aim.mapping().source.control;
        if let Some(steps) = control.steps(value) {
            return (steps != 0).then_some(Pull::By(steps));
        }
        let held = (knob.clone(), aim.mapping().id);
        // 前の中身の割り当てで動いた位置は、`follow` が捨てている。
        let before = self.places.get(&held).copied();
        let halves = before.and_then(|own| own.halves);
        let halves = match control {
            MapControl::Cc14(_) if key.control == knob.control => {
                Some(Halves::upper(halves, value))
            }
            MapControl::Cc14(_) => Some(Halves::lower(halves, value)?),
            _ => None,
        };
        let share = halves.map_or_else(|| share_of(value), Halves::share);
        let made = aim.made();
        let place = Place {
            made,
            share,
            halves,
        };
        self.places.insert(held, place);
        let from = before.map_or(share, |before| before.share);
        Some(Pull::To { from, to: share })
    }

    fn press(&mut self, aims: Vec<Aim>, at: Option<u64>) {
        let presses = self.steps.iter();
        let presses = presses.filter(|step| matches!(step, Step::Press { first: true, .. }));
        if presses.count() >= MAX_PRESSES {
            self.missed = self.missed.saturating_add(1);
            return;
        }
        let (edits, deeds): (Vec<Aim>, Vec<Aim>) = aims
            .into_iter()
            .partition(|aim| aim.mapping().target.is_edit());
        let edits = Some(edits).filter(|edits| !edits.is_empty());
        let deeds = deeds.into_iter().map(|deed| vec![deed]);
        for (index, aims) in edits.into_iter().chain(deeds).enumerate() {
            let first = index == 0;
            self.steps.push_back(Step::Press { aims, at, first });
        }
    }

    fn turn(&mut self, key: Key, aim: Aim, pull: Pull, now: u64) {
        if !matches!(self.steps.back(), Some(Step::Turn(_))) {
            self.steps.push_back(Step::Turn(Vec::new()));
        }
        let Some(Step::Turn(moves)) = self.steps.back_mut() else {
            return;
        };
        let id = aim.mapping().id;
        let same = |own: &&mut Move| own.key == key && own.aim.mapping().id == id;
        if let Some(own) = moves.iter_mut().find(same) {
            own.travel.join(pull, now);
            (own.arrived, own.moved) = (self.arrived, now);
        } else {
            moves.push(Move {
                key,
                aim,
                travel: Travel::new(pull, now),
                arrived: self.arrived,
                first: now,
                moved: now,
            });
        }
    }

    /// `input` がいなくなった: 位置も、押したままのボタンも忘れる (つなぎ直したときに、つまみがどこにあるかは分からない)。
    /// もう届いているものは、当てる。
    pub fn forget(&mut self, input: &Input) {
        self.places.retain(|(key, _), _| key.input != *input);
        self.down.retain(|key| key.input != *input);
        self.gone.push(input.connection());
    }

    /// 当てるものがあるか。
    #[must_use]
    pub fn due(&self) -> Due {
        match self.steps.front() {
            None => Due::Nothing,
            // 2 つ目があれば、押したことが挟まっている (か、挟まっていたものが捨てられた): 待たせない。
            Some(Step::Turn(_)) if self.steps.len() == 1 => Due::Values,
            Some(_) => Due::Now,
        }
    }

    /// 待っているものの数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// 届いた順に、`steps` 個までを取り出す。`App` を持ったまま [`Operator::run`] に渡し、終わったら [`Surface::settle`] を呼ぶ。
    pub fn take<'a>(&mut self, app: &'a mut App, steps: usize, now: u64) -> Portion<'a> {
        if self.bindings.document() != Some(app.document().id()) {
            self.steps.clear();
        }
        let steps: Vec<Step> = self.steps.drain(..steps.min(self.steps.len())).collect();
        if steps
            .iter()
            .any(|step| matches!(step, Step::Learned { .. }))
        {
            self.learning = None;
        }
        self.applying = true;
        let gone = if self.steps.is_empty() {
            std::mem::take(&mut self.gone)
        } else {
            // 列に残っているものは、もういない入力から届いたのかもしれない。
            Vec::new()
        };
        Portion {
            app,
            steps,
            gone,
            now,
        }
    }

    /// いちばん前で待っているのがつまみの動きなら、それだけを取り出す。押したことより後ろのものは、追い越させないので、残す。
    /// 使い方は [`Surface::take`] と同じ。
    pub fn take_turn<'a>(&mut self, app: &'a mut App, now: u64) -> Option<Portion<'a>> {
        matches!(self.steps.front(), Some(Step::Turn(_))).then(|| self.take(app, 1, now))
    }

    /// [`Surface::take`] で取り出したものを、当て終えた。
    pub fn settle(&mut self, operator: &Operator) {
        self.applying = false;
        self.waiting.clear();
        self.waiting.extend_from_slice(operator.waiting());
    }
}
