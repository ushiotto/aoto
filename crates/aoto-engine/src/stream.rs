//! ノートの流れ: クリップのノートと弾いた鍵が、音源の前のデバイス ([`crate::notes`]) を順に通って、発音になるまで。
//!
//! # 1 本の流れ
//!
//! トラックごとに流れは 1 本。クリップのノートも、弾いた鍵も、同じ「鳴り始めた・離れた」の出来事として、起きるフレームで入り、
//! デバイスを前から順に通る。どのデバイスも、前のデバイスが実際に出したものだけを見る (もとのノートまでさかのぼらない)。
//!
//! - スケールとコードは、鳴り始めた音を別の音に変えて、そのまま次へ渡す。離れた出来事は、素通しする。
//! - アルペジエーターは、前のデバイスがいま鳴らしている音を持ち ([`Held`])、ステップの頭で選んだ音を「鳴り始めた」として、鳴る長さの終わりで
//!   「離れた」として、次へ渡す。
//! - 1 フレームの中の順: 入ってくる出来事 (弾いた鍵、クリップの消音、クリップの発音) → 1 つめのアルペジエーター (鳴る長さの終わり → ステップの頭)
//!   → 2 つめ → … 。だから、同じフレームで頭がそろえば、後ろは、前がいま出した音を選ぶ。
//!
//! 音はどれも、もとの入力 ([`Origin`]: どのクリップのノートか、どの入力のどのチャンネルのどの鍵か) を持ち続ける。入力がなくなった・チャンネルの音を
//! 止めた・曲げたときに変わるのは、そこから来た音だけ。
//!
//! # アルペジエーターが持つ音
//!
//! - 鳴り始めた音は、同じフレームのうちに離れたら、なかったことになる。
//! - ステップの頭で、持っている音をすべて読む。まだ 1 度も読んでいない音は、離れても、次の頭で 1 度読むまで持っておく。
//!   ただし、鳴り始めてから 1 ステップの長さが過ぎたら捨てる: 時計が途切れなければ、それまでに必ず頭が 1 度来る。来ないのは、頭を含まないループを
//!   回っているときだけで、そのときは鳴らない。
//! - ホールドなら、離れた音も持ち続ける。何も押さえていないところで次の音が鳴り始めたら、捨てる (まだ読んでいなければ、1 度読んでから)。
//!   同じ高さが弾き直されたときも、前のほうは捨てる。ホールドを切ったら、離れた音はその場で捨てる。
//! - 持てるのは [`FINGERS`] 個。超えたら、離れた音、その次に古い音から捨てる。
//!
//! # 時計と、途中から
//!
//! ステップの頭は、曲の位置だけで決まる (曲の頭から数えて、長さの整数倍)。曲が止まっていれば、弾いた鍵のための時計で数える
//! ([`crate::Engine`] の `clock_in`)。時計が跳んだら、持っている音の時刻と、鳴っている音の終わりを、同じだけずらす。
//!
//! 曲やクリップの途中に入ったら (頭出し、停止と開始、起動、フォローアクション)、前のクリップから来た音を捨て、そこで鳴っている途中のノートを、前の
//! デバイスから順に入れ直す ([`Flow::begin`])。アルペジエーターは、何も鳴らしていなければ、いまのステップの音を途中から鳴らす。
//! アルペジエーターを挿した・抜いた・並べ替えたときも同じで、変わったところから後ろだけを、前のデバイスがいま鳴らしている音から作り直す。
//! 弾いた鍵も、同じ決まりで作り直す。
//!
//! 作り直せないもの: いまもう離れている音は、分からない。だから、ホールドが持っていた音は戻らず、`arp_retrigger` の数え始めは、
//! いま鳴っている音のうち、いちばん新しいものから数える。
//!
//! # 上限
//!
//! 流れ 1 本 (クリップと弾いた鍵の合計) が鳴らし始める発音は、加工したあとの数で、1 フレームに [`PER_FRAME`] 個、[`WINDOW_FRAMES`] フレームの
//! 区切りごとに [`PER_WINDOW`] 個まで。区切りは、エンジンが書いたフレームの番号で決まる (ブロックの頭から数えると、ブロックの切り方で音が
//! 変わる)。入らなかった音は、[`crate::voices::Census::rejected`] に数える。消音は、いつも通す。

use aoto_core::{Beats, DeviceId, NoteId, SampleFrame};

use crate::live::{Group, Strike};
use crate::notes::{Arp, Maps, NoteChain, Tones};
use crate::plan::{ClipPlan, PlannedNote};
use crate::timeline::Timeline;
use crate::voices::{Pool, Source, Tuning, VOICES_PER_TRACK};

/// アルペジエーター 1 つが持てる音の数。
const FINGERS: usize = VOICES_PER_TRACK;
/// 1 フレームに鳴らし始める発音の数。
const PER_FRAME: usize = VOICES_PER_TRACK;
/// 発音の数を区切るフレーム数と、区切り 1 つに鳴らし始める発音の数。
const WINDOW_FRAMES: u64 = 128;
const PER_WINDOW: usize = PER_FRAME * 2;

/// 音の、もとの入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// クリップのノートの、発音 1 回。`index` は計画の中の添字、`on` は発音の拍 (クリップの頭からの tick)。
    Clip { id: NoteId, index: usize, on: u64 },
    /// 弾いた鍵 ([`Strike`])。
    Key { index: usize, tag: u64 },
}

impl Origin {
    const fn is_clip(&self) -> bool {
        matches!(self, Self::Clip { .. })
    }

    /// 音が時刻 `on` に来た。`last` は、クリップと弾いた鍵のそれぞれの、いちばん新しい時刻。
    fn renew(&self, last: &mut [i64; 2], on: i64) {
        let [clip, key] = last;
        let last = if self.is_clip() { clip } else { key };
        *last = on.max(*last);
    }

    /// `whose` の鍵か。
    const fn is_of(&self, whose: Group) -> bool {
        match self {
            Self::Clip { .. } => false,
            Self::Key { tag, .. } => whose.has(*tag),
        }
    }
}

/// 流れを通る音 1 つ。
#[derive(Debug, Clone, Copy)]
struct Note {
    origin: Origin,
    pitch: u8,
    velocity: u8,
    /// 高さの倍率 (弾いた鍵のベンド)。
    bend: f64,
}

/// 何が終わったら離れるか: もとの入力そのものか、前のアルペジエーターのステップ (番号) か。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Origin(Origin),
    Step(u64),
}

/// 音を、どう持っているか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grip {
    /// まだ離れていない。
    Down,
    /// 離れた。ホールドで、持ち続けている。
    Latched,
    /// 離れた。1 度読むまで、待っている。
    Up,
}

/// アルペジエーターが持っている音 1 つ。
#[derive(Debug, Clone, Copy)]
struct Held {
    note: Note,
    cause: Cause,
    /// 鳴り始めた時刻 (そのフレームの頭の tick) と、古い順の番号 ([`Player::sort`])。
    on: i64,
    order: u64,
    grip: Grip,
    /// ステップで、1 度は読んだか。
    read: bool,
    /// このフレームで来たばかりか。
    fresh: bool,
}

/// アルペジエーター 1 つの状態。大きさは決まっていて、制御側が計画と一緒に作る ([`crate::chain::Racks`])。
#[derive(Debug)]
struct Player {
    device: DeviceId,
    /// 持っている音 (鳴り始めた順。同じなら低いほうから)。
    held: Vec<Held>,
    order: u64,
    /// `fresh` の音が来たフレーム。
    arrived: Option<SampleFrame>,
    /// 途中から入れた音が来て、まだ行き渡らせていないか ([`Flow::begin`])。
    entering: bool,
    /// クリップと弾いた鍵のそれぞれから、いちばん新しい音が来た時刻。
    last: [i64; 2],
    /// 鳴らしている音 (後ろのデバイスを通す前) と、それが離れる時刻。
    out: Vec<Note>,
    off: Option<i64>,
    /// 鳴らしているステップの番号。
    serial: u64,
    /// 鳴らしているステップの頭。
    head: i64,
}

/// いま処理しているフレーム: 番号と、その頭と次のフレームの頭の時刻。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment {
    pub(crate) frame: SampleFrame,
    pub(crate) now: i64,
    pub(crate) next: i64,
}

impl Moment {
    pub(crate) fn of(clock: &Timeline, frame: SampleFrame) -> Self {
        Self {
            frame,
            now: signed(clock.beats_at(frame).ticks()),
            next: signed(clock.beats_at(frame.saturating_add(1)).ticks()),
        }
    }
}

/// 時刻 `tick` を含むフレームの頭の時刻。時計の起点より前なら、そのまま。
pub(crate) fn floored(clock: &Timeline, tick: i64) -> i64 {
    let Ok(beats) = u64::try_from(tick) else {
        return tick;
    };
    let frame = clock.frame_at(Beats::from_ticks(beats));
    signed(clock.beats_at(frame).ticks()).min(tick)
}

/// 符号つきの tick (時計は、ループで 0 より前にもなる)。
pub(crate) fn signed(ticks: u64) -> i64 {
    i64::try_from(ticks).unwrap_or(i64::MAX)
}

impl Player {
    /// 確保するのは、ここだけ。
    fn new(device: DeviceId) -> Self {
        Self {
            device,
            held: Vec::with_capacity(FINGERS),
            order: 0,
            arrived: None,
            entering: false,
            last: [i64::MIN; 2],
            out: Vec::with_capacity(FINGERS),
            off: None,
            serial: 0,
            head: 0,
        }
    }

    fn clear(&mut self) {
        self.held.clear();
        self.out.clear();
        self.off = None;
        self.arrived = None;
        self.entering = false;
        self.last = [i64::MIN; 2];
    }

    const fn is_idle(&self) -> bool {
        self.held.is_empty() && self.off.is_none()
    }

    /// 前のフレームまでに来た音を、押さえている音に加える。何も押さえていないところに来たのなら、離れて持ち続けていた音は、ここまで。
    fn turn(&mut self, frame: SampleFrame) {
        if self.arrived.is_some_and(|arrived| arrived < frame) {
            self.settle();
        }
    }

    fn settle(&mut self) {
        if self.arrived.take().is_none() {
            return;
        }
        let begins = self.held.iter().any(|own| own.fresh);
        if begins && !self.held.iter().any(|own| own.is_down() && !own.fresh) {
            for own in self.held.iter_mut().filter(|own| !own.fresh) {
                own.unlatch();
            }
            self.held.retain(|own| own.fresh || !own.read);
        }
        // 弾き直した高さは、離れて持ち続けていたほうを捨てる: ループで何度弾いても、持つ音は増えない。
        let fresh = self.held.iter().filter(|own| own.fresh);
        let again = fresh.fold(0u128, |all, own| all | 1 << (own.note.pitch & 127));
        self.held
            .retain(|own| !own.is_latched() || again >> (own.note.pitch & 127) & 1 == 0);
        for own in &mut self.held {
            if own.fresh {
                own.note.origin.renew(&mut self.last, own.on);
            }
            own.fresh = false;
        }
        self.sort();
    }

    /// 鳴り始めた順に並べ、その順に番号を振り直す。同じ時刻なら、低いほうから。
    fn sort(&mut self) {
        self.held
            .sort_unstable_by_key(|own| (own.on, own.note.pitch, own.order));
        for own in &mut self.held {
            own.order = self.order;
            self.order += 1;
        }
    }

    /// 音 `note` が鳴り始めた。
    fn add(&mut self, note: Note, cause: Cause, on: i64, frame: SampleFrame) {
        self.turn(frame);
        let own = Held {
            note,
            cause,
            on,
            order: self.order,
            grip: Grip::Down,
            read: false,
            fresh: true,
        };
        self.order += 1;
        self.arrived = Some(frame);
        if self.held.len() < FINGERS {
            self.held.push(own);
            return;
        }
        // 持てる数を超えたら、離れた音から、古い順に捨てる。詰め直さずに入れ替える: 並べるのは `settle`。
        let oldest = self.held.iter_mut().min_by_key(|own| Held::rank(own));
        if let Some(oldest) = oldest {
            *oldest = own;
        }
    }

    /// `cause` の音が離れた。
    fn release(&mut self, cause: Cause, hold: bool, frame: SampleFrame) {
        self.turn(frame);
        self.held.retain_mut(|own| {
            if own.cause != cause || !own.is_down() {
                return true;
            }
            own.grip = if hold { Grip::Latched } else { Grip::Up };
            !own.fresh && (hold || !own.read)
        });
    }

    /// `whose` に当てはまる入力から来た音を、鳴らしているものも、持ち続けているものも、その場で捨てる。
    fn drop(&mut self, whose: impl Fn(&Origin) -> bool) {
        self.held.retain(|own| !whose(&own.note.origin));
        self.out.retain(|own| !whose(&own.origin));
        if self.out.is_empty() {
            self.off = None;
        }
    }

    /// 次に何かが起きる時刻。
    fn next(&self, arp: &Arp, now: i64) -> Option<i64> {
        let head = (!self.held.is_empty()).then(|| arp.next_head(now));
        let waiting = self.held.iter().filter(|own| own.is_waiting());
        let expiry = waiting.map(|own| own.on.saturating_add(arp.step));
        expiry.chain(head).chain(self.off).min()
    }

    /// 持っている音から、頭が `head` のステップで鳴らす音を選んで `out` に入れる。選べたら真。
    fn choose(&mut self, arp: &Arp, head: i64, last: [i64; 2]) -> bool {
        let last = last.into_iter().max().unwrap_or(i64::MIN);
        let mut tones = Tones::EMPTY;
        for (own, from) in self.held.iter().zip(0..) {
            if own.on <= head {
                let note = own.note;
                tones.add(i32::from(note.pitch), note.velocity, from);
            }
        }
        let chosen = arp.choose(tones, head, last);
        self.out.clear();
        for tone in chosen.as_slice().iter().take(FINGERS) {
            if let Some(own) = self.held.get(usize::from(tone.from)) {
                self.out.push(Note {
                    pitch: tone.pitch,
                    velocity: tone.velocity,
                    ..own.note
                });
            }
        }
        if self.out.is_empty() {
            return false;
        }
        self.off = Some(head.saturating_add(arp.gate));
        self.serial += 1;
        self.head = head;
        true
    }

    /// 鳴らしていた音の、鳴る長さが終わった。
    fn end(&mut self) -> bool {
        self.out.clear();
        self.off.take().is_some()
    }

    /// フレーム `at` で起きること: 鳴っている音が離れたか、新しい音が鳴り始めたか。
    fn tick(&mut self, arp: &Arp, at: Moment) -> (bool, bool) {
        self.settle();
        let mut ended = self.off.is_some_and(|off| off < at.next) && self.end();
        let head = arp.next_head(at.now);
        let mut begun = false;
        if head < at.next {
            self.expire(arp, head);
            if !self.held.is_empty() {
                ended |= self.end();
                // 次のフレームまで鳴らない音は、鳴らさない。
                if at.next <= head.saturating_add(arp.gate) {
                    begun = self.choose(arp, head, self.last);
                }
                for own in &mut self.held {
                    own.read = true;
                }
                self.held.retain(|own| own.grip != Grip::Up);
            }
        }
        self.expire(arp, at.next - 1);
        (ended, begun)
    }

    /// 1 ステップのあいだ頭が来なかった、離れた音を捨てる。
    fn expire(&mut self, arp: &Arp, now: i64) {
        self.held
            .retain(|own| !own.is_waiting() || own.on.saturating_add(arp.step) > now);
    }

    /// 途中から入れた音があって、何も鳴らしていなければ、いまのステップの音を途中から鳴らす。鳴らしたら真。
    fn begin(&mut self, arp: &Arp, at: Moment) -> bool {
        if !std::mem::take(&mut self.entering) {
            return false;
        }
        let head = arp.head(at.now);
        if head == at.now {
            return false;
        }
        self.sort();
        let mut last = self.last;
        for own in self.held.iter_mut().filter(|own| own.on <= head) {
            own.note.origin.renew(&mut last, own.on);
            own.read |= own.fresh;
        }
        self.off.is_none()
            && at.next <= head.saturating_add(arp.gate)
            && self.choose(arp, head, last)
    }
}

impl Held {
    /// 離れたのに、まだ 1 度も読んでいないか。
    const fn is_waiting(&self) -> bool {
        matches!(self.grip, Grip::Up) && !self.read
    }

    /// 捨てる順。離れたものが先、同じなら古いほうが先。
    const fn rank(&self) -> u64 {
        self.order | (self.is_down() as u64) << 63
    }

    const fn is_down(&self) -> bool {
        matches!(self.grip, Grip::Down)
    }

    const fn is_latched(&self) -> bool {
        matches!(self.grip, Grip::Latched)
    }

    /// ホールドしていた音は、読むまで待つだけになる。
    fn unlatch(&mut self) {
        if self.is_latched() {
            self.grip = Grip::Up;
        }
    }
}

/// 鳴らし始めた発音の数。
#[derive(Debug, Clone, Copy, Default)]
struct Budget {
    frame: u64,
    in_frame: usize,
    window: u64,
    in_window: usize,
}

impl Budget {
    /// `frame` に、あといくつ鳴らし始められるか。
    fn left(&mut self, frame: SampleFrame) -> usize {
        let frame = frame.get();
        if self.frame != frame {
            (self.frame, self.in_frame) = (frame, 0);
        }
        let window = frame / WINDOW_FRAMES;
        if self.window != window {
            (self.window, self.in_window) = (window, 0);
        }
        let in_window = PER_WINDOW.saturating_sub(self.in_window);
        PER_FRAME.saturating_sub(self.in_frame).min(in_window)
    }

    const fn spend(&mut self, count: usize) {
        self.in_frame += count;
        self.in_window += count;
    }
}

/// 流れの出口: 発音の置き場。クリップから来た音は `pool`、弾いた鍵から来た音は `played` で鳴る。
pub(crate) struct Outlet<'a> {
    pub(crate) pool: &'a mut Pool,
    pub(crate) played: &'a mut Pool,
    pub(crate) source: &'a Source,
    pub(crate) tuning: &'a Tuning,
}

/// 鳴り始めた時刻 (流れの時計の、そのフレームの頭)、いま書くフレーム、途中から入れたなら、鳴り始めてからのフレーム数。
pub(crate) type Begun = (i64, SampleFrame, Option<u64>);

/// トラック 1 本の流れの状態。
#[derive(Debug)]
pub(crate) struct Flow {
    players: Vec<Player>,
    /// アルペジエーターの並びが変わっていれば、変わったところの番号。そこから後ろは、作り直す。
    changed: Option<usize>,
    budget: Budget,
}

/// 音 `notes` を加工したもの `tones` が、次のアルペジエーター (なければ音源) に届いた。
struct Arrival<'a> {
    notes: &'a [Note],
    tones: &'a Tones,
    cause: Cause,
    on: i64,
    frame: SampleFrame,
    /// 途中から入れたなら、鳴り始めてからのフレーム数。
    age: Option<u64>,
    /// 鳴る長さ (tick)。
    length: u64,
}

impl Arrival<'_> {
    fn land(&self, player: Option<&mut Player>, budget: &mut Budget, out: &mut Outlet<'_>) {
        let tones = self.tones.as_slice();
        let note_of = |from: u8| self.notes.get(usize::from(from));
        if let Some(player) = player {
            player.entering |= self.age.is_some() && !tones.is_empty();
            // 持てる数を超えるぶんは、どうせ捨てられる。
            let spare = tones.len().saturating_sub(FINGERS);
            for tone in tones.iter().skip(spare) {
                if let Some(note) = note_of(tone.from) {
                    let note = Note {
                        pitch: tone.pitch,
                        velocity: tone.velocity,
                        ..*note
                    };
                    player.add(note, self.cause, self.on, self.frame);
                }
            }
            return;
        }
        let left = budget.left(self.frame).min(tones.len());
        budget.spend(left);
        for (nth, tone) in tones.iter().enumerate() {
            let Some(note) = note_of(tone.from) else {
                continue;
            };
            let (pool, tag) = match note.origin {
                Origin::Clip { .. } => (&mut *out.pool, 0),
                Origin::Key { tag, .. } => (&mut *out.played, tag),
            };
            if nth < left {
                let sound = (out.source, out.tuning);
                let age = self.age.unwrap_or(0);
                pool.step((*tone, self.length), (tag, note.bend), sound, age);
            } else {
                pool.refuse(1);
            }
        }
    }
}

impl Flow {
    /// `chain` を通る流れの、まっさらな状態。確保する (制御側で呼ぶ)。
    pub(crate) fn new(chain: &NoteChain) -> Self {
        Self {
            players: chain.arps.iter().map(|part| Player::new(part.id)).collect(),
            changed: None,
            budget: Budget::default(),
        }
    }

    /// 同じトラックの前の流れ `old` から続ける: 前からの並びが同じアルペジエーターの状態は、そのまま引き継ぐ。
    /// 並びが変わったところから後ろは、前のデバイスが違うので、持っている音も違う ([`rebuild`](Self::rebuild) が作り直す)。
    pub(crate) fn follow(&mut self, old: &mut Self) {
        self.budget = old.budget;
        let mut same = 0;
        for (own, old) in self.players.iter_mut().zip(&mut old.players) {
            if own.device != old.device {
                break;
            }
            std::mem::swap(own, old);
            same += 1;
        }
        let changed = same < self.players.len() || same < old.players.len();
        self.changed = old.changed.into_iter().chain(changed.then_some(same)).min();
    }

    pub(crate) fn clear(&mut self) {
        self.players.iter_mut().for_each(Player::clear);
        self.changed = None;
    }

    /// アルペジエーターがあるか。
    pub(crate) const fn is_stepped(&self) -> bool {
        !self.players.is_empty()
    }

    /// 何も持っていず、何も鳴らしていないか。
    pub(crate) fn is_idle(&self) -> bool {
        self.players.iter().all(Player::is_idle)
    }

    /// どれかのアルペジエーターが、音を持っているか。
    pub(crate) fn is_holding(&self) -> bool {
        self.players.iter().any(|own| !own.held.is_empty())
    }

    /// 時計が `by` だけ跳んだ。鳴り始めてからの長さと、鳴り終わるまでの長さは変えない。
    pub(crate) fn shift(&mut self, by: i64) {
        for player in &mut self.players {
            player.last = player.last.map(|last| last.saturating_add(by));
            player.head = player.head.saturating_add(by);
            player.off = player.off.map(|off| off.saturating_add(by));
            for own in &mut player.held {
                own.on = own.on.saturating_add(by);
            }
        }
    }

    /// 音 1 つ `note` が、流れの頭に入る。
    fn enter(
        &mut self,
        chain: &NoteChain,
        note: Note,
        (on, frame, age): Begun,
        out: &mut Outlet<'_>,
    ) {
        let tones = chain.head.apply(Tones::one(note.pitch, note.velocity));
        let arrival = Arrival {
            notes: &[note],
            tones: &tones,
            cause: Cause::Origin(note.origin),
            on,
            frame,
            age,
            length: 0,
        };
        arrival.land(self.players.first_mut(), &mut self.budget, out);
    }

    /// 鍵 `strike` を押した。
    pub(crate) fn strike(
        &mut self,
        chain: &NoteChain,
        (strike, bend): (Strike, f64),
        (on, frame, age): Begun,
        out: &mut Outlet<'_>,
    ) {
        if chain.is_empty() {
            out.played
                .strike(strike, bend, (out.source, out.tuning), age.unwrap_or(0));
            return;
        }
        if !self.is_stepped() {
            let left = self.budget.left(frame);
            let tones = chain.head.apply(Tones::one(strike.pitch, strike.velocity));
            let (sound, age) = ((out.source, out.tuning), age.unwrap_or(0));
            let made = out
                .played
                .make_struck(strike, bend, (&tones, left), sound, age);
            self.budget.spend(made);
            return;
        }
        let note = Note {
            origin: Origin::Key {
                index: strike.index,
                tag: strike.tag,
            },
            pitch: strike.pitch,
            velocity: strike.velocity,
            bend,
        };
        self.enter(chain, note, (on, frame, age), out);
    }

    /// クリップの、添字 `index` のノート `note` が、拍 `on` で鳴り始めた。
    pub(crate) fn note_on(
        &mut self,
        chain: &NoteChain,
        (index, on, note): (usize, u64, &PlannedNote),
        (at, frame, age): Begun,
        out: &mut Outlet<'_>,
    ) {
        if self.is_stepped() {
            let note = Note {
                origin: Origin::Clip {
                    id: note.id,
                    index,
                    on,
                },
                pitch: note.pitch,
                velocity: note.velocity,
                bend: 1.0,
            };
            self.enter(chain, note, (at, frame, age), out);
            return;
        }
        let left = self.budget.left(frame);
        if left == 0 {
            out.pool.refuse(1);
            return;
        }
        let tones = chain.head.apply(Tones::one(note.pitch, note.velocity));
        let (sound, age) = ((out.source, out.tuning), age.unwrap_or(0));
        let made = out.pool.make((index, on), note, (&tones, left), sound, age);
        self.budget.spend(made);
    }

    /// 弾いた鍵が離れた。
    pub(crate) fn key_off(
        &mut self,
        chain: &NoteChain,
        (index, tag): (usize, u64),
        frame: SampleFrame,
    ) {
        self.release(chain, Origin::Key { index, tag }, frame);
    }

    fn release(&mut self, chain: &NoteChain, origin: Origin, frame: SampleFrame) {
        if let (Some(first), Some(part)) = (self.players.first_mut(), chain.arps.first()) {
            first.release(Cause::Origin(origin), part.arp.hold, frame);
        }
    }

    /// 1 つめのアルペジエーターが持っているクリップのノートのうち、`whose` (添字と、発音の拍) に当てはまるものが離れた。
    pub(crate) fn notes_off(
        &mut self,
        chain: &NoteChain,
        frame: SampleFrame,
        whose: impl Fn(usize, u64) -> bool,
    ) -> u64 {
        let (Some(first), Some(part)) = (self.players.first_mut(), chain.arps.first()) else {
            return 0;
        };
        first.turn(frame);
        let mut count = 0;
        while let Some(cause) = first.held.iter().find_map(|own| match own.cause {
            Cause::Origin(Origin::Clip { index, on, .. }) if own.is_down() && whose(index, on) => {
                Some(own.cause)
            }
            _ => None,
        }) {
            first.release(cause, part.arp.hold, frame);
            count += 1;
        }
        count
    }

    /// 弾いた鍵のうち、`whose` のものから来た音を、すべて捨てる。
    pub(crate) fn drop_keys(&mut self, whose: Group) {
        let players = self.players.iter_mut();
        players.for_each(|player| player.drop(|origin| origin.is_of(whose)));
    }

    /// クリップから来た音を、すべて捨てる。
    pub(crate) fn drop_clip(&mut self) {
        for player in &mut self.players {
            player.drop(Origin::is_clip);
            // 前のクリップの音の時刻は、入り直す先では意味を持たない。
            player.last[0] = i64::MIN;
        }
    }

    /// `whose` の鍵のベンドが変わった。
    pub(crate) fn bend(&mut self, whose: Group, bend: f64) {
        for player in &mut self.players {
            let held = player.held.iter_mut().map(|own| &mut own.note);
            for note in held.chain(&mut player.out) {
                if note.origin.is_of(whose) {
                    note.bend = bend;
                }
            }
        }
    }

    /// 計画が替わった。ホールドを切ったアルペジエーターは、離れた音を捨てる。`clip` のノートで、`position` (クリップの頭からの tick) では
    /// もう鳴っていないはずのもの (消した、動かした) は、離れたことにする。
    pub(crate) fn reconcile(
        &mut self,
        chain: &NoteChain,
        clip: Option<(&ClipPlan, u64)>,
        frame: SampleFrame,
    ) {
        for (player, part) in self.players.iter_mut().zip(&chain.arps) {
            if !part.arp.hold {
                player.held.retain(|own| !own.is_latched() || !own.read);
                player.held.iter_mut().for_each(Held::unlatch);
            }
        }
        let Some((clip, position)) = clip else {
            return;
        };
        let base = clip.first_base(position);
        let mut gone = [None; FINGERS];
        let held = self.players.first_mut().map(|first| &mut first.held);
        let held = held.into_iter().flatten().filter(|own| own.is_down());
        for (own, gone) in held.zip(&mut gone) {
            let Cause::Origin(Origin::Clip { id, .. }) = own.cause else {
                continue;
            };
            let found = clip
                .find(id)
                .and_then(|index| Some((index, clip.note(index)?)));
            match found.filter(|(_, note)| clip.is_sounding(note, position)) {
                // 添字は計画ごとに変わる。動いていれば、消音も動いた先の拍から。
                Some((index, note)) => {
                    let on = base.saturating_add(note.start);
                    own.cause = Cause::Origin(Origin::Clip { id, index, on });
                }
                None => *gone = Some(own.cause),
            }
        }
        for cause in gone.into_iter().flatten() {
            if let Cause::Origin(origin) = cause {
                self.release(chain, origin, frame);
            }
        }
    }

    /// アルペジエーターの並びが変わったところを取り出す。
    pub(crate) const fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }

    /// 並びの `from` 番めから後ろを作り直すために、その前のアルペジエーター (1 つ以上ある) がいま鳴らしている音を渡す。
    pub(crate) fn hand_over(
        &mut self,
        chain: &NoteChain,
        from: usize,
        (clock, frame): (&Timeline, SampleFrame),
        out: &mut Outlet<'_>,
    ) {
        let Some((before, rest)) = self.players.split_at_mut_checked(from) else {
            return;
        };
        let part = from.checked_sub(1).and_then(|at| chain.arps.get(at));
        let (Some(last), Some(part)) = (before.last(), part) else {
            return;
        };
        if last.off.is_some() {
            let age = clock.frames_since_tick(last.head, frame);
            let on = floored(clock, last.head);
            let step = (on, frame, Some(age));
            pass_on(
                last,
                &part.after,
                step,
                rest.first_mut(),
                &mut self.budget,
                out,
            );
        }
    }

    /// 途中から入れた音 ([`note_on`](Self::note_on) などに、過ぎたフレーム数をつけて渡したもの) を、前のアルペジエーターから順に行き渡らせる。
    pub(crate) fn begin(
        &mut self,
        chain: &NoteChain,
        (clock, frame): (&Timeline, SampleFrame),
        out: &mut Outlet<'_>,
    ) {
        let at = Moment::of(clock, frame);
        for (index, part) in chain.arps.iter().enumerate() {
            let Some((own, rest)) = split_from(&mut self.players, index) else {
                return;
            };
            if own.begin(&part.arp, at) {
                let age = clock.frames_since_tick(own.head, frame);
                let step = (floored(clock, own.head), frame, Some(age));
                pass_on(
                    own,
                    &part.after,
                    step,
                    rest.first_mut(),
                    &mut self.budget,
                    out,
                );
            }
        }
    }

    /// 時刻 `now` から、次に何かが起きる時刻。持っている音も、鳴らしている音もなければ `None`。
    pub(crate) fn next(&self, chain: &NoteChain, now: i64) -> Option<i64> {
        let players = self.players.iter().zip(&chain.arps);
        let next = players.filter_map(|(player, part)| player.next(&part.arp, now));
        next.min()
    }

    /// フレーム `at` で起きることを、前のアルペジエーターから順に起こす。起きた数を返す。
    pub(crate) fn tick(&mut self, chain: &NoteChain, at: Moment, out: &mut Outlet<'_>) -> u64 {
        let mut events = 0;
        for (index, part) in chain.arps.iter().enumerate() {
            let Some((own, rest)) = split_from(&mut self.players, index) else {
                break;
            };
            let before = own.serial;
            let (ended, begun) = own.tick(&part.arp, at);
            let behind = chain.arps.get(index + 1);
            if ended {
                events += 1;
                if let (Some(player), Some(part)) = (rest.first_mut(), behind) {
                    player.release(Cause::Step(before), part.arp.hold, at.frame);
                } else {
                    out.pool.end_step(out.tuning);
                    out.played.end_step(out.tuning);
                }
            }
            if begun {
                events += 1;
                let step = (at.now, at.frame, None);
                pass_on(
                    own,
                    &part.after,
                    step,
                    rest.first_mut(),
                    &mut self.budget,
                    out,
                );
            }
        }
        events
    }
}

/// `index` 番めと、その後ろ。
fn split_from(players: &mut [Player], index: usize) -> Option<(&mut Player, &mut [Player])> {
    players.get_mut(index..)?.split_first_mut()
}

/// `own` がいま鳴らしている音を、`after` に通して、次へ渡す。
fn pass_on(
    own: &Player,
    after: &Maps,
    (on, frame, age): Begun,
    next: Option<&mut Player>,
    budget: &mut Budget,
    out: &mut Outlet<'_>,
) {
    let mut tones = Tones::EMPTY;
    for (note, from) in own.out.iter().zip(0..) {
        tones.add(i32::from(note.pitch), note.velocity, from);
    }
    let arrival = Arrival {
        notes: &own.out,
        tones: &after.apply(tones),
        cause: Cause::Step(own.serial),
        on,
        frame,
        age,
        length: own
            .off
            .unwrap_or(own.head)
            .saturating_sub(own.head)
            .unsigned_abs(),
    };
    arrival.land(next, budget, out);
}

/// トラック 1 本で押さえている鍵 (弾いた順)。流れを作り直すときの、もとになる。
#[derive(Debug)]
pub(crate) struct Hand(Vec<Finger>);

/// 押さえている鍵 1 つ: 弾いた音、ベンド、弾いた時刻 (弾いた音の時計の tick)。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Finger {
    pub(crate) strike: Strike,
    pub(crate) bend: f64,
    pub(crate) on: i64,
}

impl Hand {
    /// 確保するのは、ここだけ。
    pub(crate) fn new() -> Self {
        Self(Vec::with_capacity(crate::live::KEYS))
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn fingers(&self) -> &[Finger] {
        &self.0
    }

    /// 鍵の表 ([`crate::live::Keys`]) が、押さえている鍵の数を [`crate::live::KEYS`] までに抑えている。
    pub(crate) fn press(&mut self, strike: Strike, bend: f64, on: i64) {
        if self.0.len() < self.0.capacity() {
            self.0.push(Finger { strike, bend, on });
        }
    }

    pub(crate) fn release(&mut self, tag: u64) {
        self.0.retain(|own| own.strike.tag != tag);
    }

    pub(crate) fn bend(&mut self, whose: Group, bend: f64) {
        for own in &mut self.0 {
            if whose.has(own.strike.tag) {
                own.bend = bend;
            }
        }
    }

    pub(crate) fn shift(&mut self, by: i64) {
        for own in &mut self.0 {
            own.on = own.on.saturating_add(by);
        }
    }
}
