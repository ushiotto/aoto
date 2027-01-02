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
//! - 1 フレームの中の順: 離れた出来事 → 鳴り始めた出来事 → 1 つめのアルペジエーター (鳴る長さの終わり → ステップの頭) → 2 つめ → … 。
//!   だから、同じフレームで頭がそろえば、後ろは、前がいま出した音を選ぶ。
//! - 鳴り始めた音は、そのフレームを書く直前まで待ち ([`Flow::admit`])、まとめて入る。同じフレームのうちに離した鍵は、なかったことになる:
//!   持っている音を押し出さず、下の上限も使わない。
//!
//! 音はどれも、もとの入力 ([`Origin`]: どのクリップのノートか、どの入力のどのチャンネルのどの鍵か) を持ち続ける。入力がなくなった・チャンネルの音を
//! 止めた・曲げたときに変わるのは、そこから来た音だけ。
//!
//! # アルペジエーターが持つ音
//!
//! - ステップの頭で、持っている音をすべて読む。まだ 1 度も読んでいない音は、離れても、次の頭で 1 度読むまで持っておく。
//!   ただし、鳴り始めてから 1 ステップの長さが過ぎたら捨てる: 時計が途切れなければ、それまでに必ず頭が 1 度来る。来ないのは、頭を含まないループを
//!   回っているときだけで、そのときは鳴らない。
//! - ホールドなら、離れた音も持ち続ける。何も押さえていないところで次の音が鳴り始めたら、捨てる (まだ読んでいなければ、1 度読んでから)。
//!   同じ高さが弾き直されたときも、前のほうは捨てる。ホールドを切ったら、離れた音は捨てる。まだ読んでいなければ、ホールドのないときと同じに、
//!   次の頭で 1 度読んでから。
//! - 持てるのは [`FINGERS`] 個。超えたら、離れた音、その次に古い音から捨てる。古さは、鳴り始めたフレーム、同じなら [`Place`] の順で、
//!   続けて鳴らしてきても、途中から入っても、同じ音が残る。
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
//! 区切りごとに [`PER_WINDOW`] 個まで。1 つめのアルペジエーターに入る音も、別に数えて、同じ数まで。区切りは、エンジンが書いたフレームの番号で決まる
//! (ブロックの頭から数えると、ブロックの切り方で音が変わる)。同じフレームに来た音が残りの枠を超えたら、新しいほうが入る。
//!
//! 加工するのは、枠に入るノートだけ: 枠を超えるノートは、加工する前に断る。だから、鍵やノートがどれだけ重なっても、トラック 1 本が加工するノートは
//! 区切り 1 つに [`PER_WINDOW`] 個と、フレームごとに 1 つまで。それより前の仕事 (出来事を受け取る、消音を引く) は、1 つにつき一定。
//!
//! 入らなかった音は、[`crate::voices::Census::rejected`] に、加工したあとの数で数える (加工せずに断ったノートは [`NoteChain::width`] 個)。
//! 持てる数を超えて、あとのフレームで押し出された音は、数えない。消音は、いつも通す。

use aoto_core::{Beats, DeviceId, NoteId, SampleFrame, MAX_NOTES_PER_CLIP};

use crate::course::Course;
use crate::live::{Group, Strike, KEYS};
use crate::notes::{Arp, Maps, Marks, NoteChain, Tone, Tones};
use crate::plan::{ClipPlan, PlannedNote};
use crate::timeline::Timeline;
use crate::voices::{Onset, Pool, Source, Tuning, PLAYED, VOICES_PER_TRACK};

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

/// 同じフレームに来た音の、古い順: 弾いた鍵 (弾いた順)、クリップのノート (発音の拍、並び順)。1 つの音から作った音の中では、並んだ順。
type Place = (bool, u64, usize, usize);

impl Origin {
    /// 同じフレームに来た音の中での順 ([`Place`])。
    const fn place(&self) -> Place {
        match self {
            Self::Clip { index, on, .. } => (true, *on, *index, 0),
            Self::Key { tag, .. } => (false, *tag, 0, 0),
        }
    }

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

impl Cause {
    /// クリップの、添字 `index` のノートか。
    const fn is_note(&self, index: usize) -> bool {
        matches!(self, Self::Origin(Origin::Clip { index: own, .. }) if *own == index)
    }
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
    /// 鳴り始めた時刻 (そのフレームの頭の tick) と、同じ時刻の中での順。
    on: i64,
    place: Place,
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
    /// `fresh` の音が来たフレーム。
    arrived: Option<SampleFrame>,
    /// 途中から入れた音が来て、まだ行き渡らせていないか ([`Flow::begin`])。
    entering: bool,
    /// クリップと弾いた鍵のそれぞれから、いちばん新しい音が来た時刻。
    last: [i64; 2],
    /// クリップに入り直したフレーム ([`Flow::drop_clip`])。
    entered: Option<SampleFrame>,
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
            arrived: None,
            entering: false,
            last: [i64::MIN; 2],
            entered: None,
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
        self.entered = None;
    }

    const fn is_idle(&self) -> bool {
        self.held.is_empty() && self.off.is_none()
    }

    /// 前のフレームまでに来た音を、押さえている音に加える。何も押さえていないところに来たのなら、離れて持ち続けていた音は、ここまで。
    ///
    /// 来た音は、次に何かが起きるまで、ためておく。何を押さえていたところに来たのかは、来たフレームで決まるので、持っている音を変えるものは、
    /// どれも先にここを通る。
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
            // 捨てた音の時刻も、ここまで。途中から入った音は、それより前に鳴り始めていることがある。
            self.recount();
        }
        // 弾き直した高さは、離れて持ち続けていたほうを捨てる: ループで何度弾いても、持つ音は増えない。
        // 弾き直したほうは、もう離れていても残す (渡されたフレームで終わるステップ)。
        let fresh = self.held.iter().filter(|own| own.fresh);
        let again = fresh.fold(0u128, |all, own| all | 1 << (own.note.pitch & 127));
        self.held.retain(|own| {
            own.fresh || !own.is_latched() || again >> (own.note.pitch & 127) & 1 == 0
        });
        for own in &mut self.held {
            if own.fresh {
                own.note.origin.renew(&mut self.last, own.on);
            }
            own.fresh = false;
        }
        self.sort();
    }

    /// いちばん新しい音の時刻を、いま持っている音だけから数え直す。
    fn recount(&mut self) {
        self.last = [i64::MIN; 2];
        for own in self.held.iter().filter(|own| !own.fresh) {
            own.note.origin.renew(&mut self.last, own.on);
        }
    }

    /// 鳴り始めた順に並べる。同じ時刻なら、低いほうから。
    fn sort(&mut self) {
        self.held
            .sort_unstable_by_key(|own| (own.on, own.note.pitch, own.place));
    }

    /// 音 `note` が鳴り始めた。
    fn add(&mut self, note: Note, cause: Cause, (on, place): (i64, Place), frame: SampleFrame) {
        self.turn(frame);
        let own = Held {
            note,
            cause,
            on,
            place,
            grip: Grip::Down,
            read: false,
            fresh: true,
        };
        self.arrived = Some(frame);
        if self.held.len() < FINGERS {
            self.held.push(own);
            return;
        }
        // 持てる数を超えたら、いちばん先に捨てるものを捨てる (途中から入った音なら、それ自身のこともある)。詰め直さずに入れ替える:
        // 並べるのは `settle`。
        let first = self.held.iter_mut().min_by_key(|own| Held::rank(own));
        if let Some(first) = first.filter(|first| first.rank() < own.rank()) {
            *first = own;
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
            hold || !own.read
        });
        self.recount_if_entered(frame);
    }

    /// `whose` に当てはまる入力から来た音を、鳴らしているものも、持ち続けているものも、その場で捨てる。
    fn drop(&mut self, whose: impl Fn(&Origin) -> bool, frame: SampleFrame) {
        self.turn(frame);
        self.held.retain(|own| !whose(&own.note.origin));
        self.out.retain(|own| !whose(&own.origin));
        if self.out.is_empty() {
            self.off = None;
        }
        self.recount_if_entered(frame);
    }

    /// 入り直したフレームで離れた音は、入り直す前に離れたのと同じ: 並びの頭を決めない。入り直すのは、そのフレームで弾いたものより先のことがある
    /// (計画を受け取ったところ)。
    fn recount_if_entered(&mut self, frame: SampleFrame) {
        if self.entered == Some(frame) {
            self.recount();
        }
    }

    /// ホールドを切った。離れた音は捨てる。まだ読んでいなければ、読むまで待つだけになる。
    fn let_go(&mut self, frame: SampleFrame) {
        self.turn(frame);
        self.held.retain(|own| !own.is_latched() || !own.read);
        self.held.iter_mut().for_each(Held::unlatch);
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
    const fn rank(&self) -> (bool, i64, Place) {
        (self.is_down(), self.on, self.place)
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

/// 鳴り始めた時刻 (流れの時計の、そのフレームの頭)、いま書くフレーム、いつ鳴り始めたか。
pub(crate) type Begun = (i64, SampleFrame, Onset);

/// 次に書くフレームで鳴り始める音の時刻。流れに入るときに決まる。
pub(crate) const NEXT: i64 = i64::MAX;

/// 流れに入るのを待っている音 1 つ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entrant {
    pub(crate) origin: Origin,
    /// もとのノート。弾いた鍵なら、長さは仮のもの。
    pub(crate) planned: PlannedNote,
    pub(crate) bend: f64,
    /// 鳴り始めた時刻 (流れの時計の、そのフレームの頭。次に書くフレームなら [`NEXT`])。
    pub(crate) on: i64,
    /// いつ鳴り始めたか。`age` があるのは、途中から入れたものだけ。
    pub(crate) onset: Onset,
}

impl Entrant {
    /// 流れを通るときの形。
    const fn note(&self) -> Note {
        Note {
            origin: self.origin,
            pitch: self.planned.pitch,
            velocity: self.planned.velocity,
            bend: self.bend,
        }
    }

    fn tone(&self) -> Tones {
        Tones::one(self.planned.pitch, self.planned.velocity)
    }

    /// 加工した音 `tones` を、もとのノートか鍵が押さえている発音として鳴らす。
    fn make(&self, tones: &[Tone], out: &mut Outlet<'_>) {
        let (sound, onset) = ((out.source, out.tuning), self.onset);
        match self.origin {
            Origin::Clip { index, on, .. } => {
                out.pool
                    .make((index, on), &self.planned, tones, sound, onset);
            }
            Origin::Key { index, tag } => {
                out.played
                    .make_struck((index, tag), self.bend, tones, sound, onset);
            }
        }
    }

    /// 加工せずに、そのまま鳴らす。
    fn sound(&self, out: &mut Outlet<'_>) {
        let Onset { age, paced } = self.onset;
        match self.origin {
            Origin::Clip { index, on, .. } => {
                let (source, tuning) = (out.source, out.tuning);
                // 半端が要るのはオーディオクリップだけで、ここへは来ない: 音源のないトラックには、ノートのデバイスを置けない
                // (`aoto_core::ChainError::NoPlaceForNotes`)。
                out.pool.resume(
                    index,
                    &self.planned,
                    on,
                    source,
                    tuning,
                    (age.unwrap_or(0), 0.0, paced),
                );
            }
            Origin::Key { index, tag } => {
                let strike = Strike {
                    index,
                    tag,
                    pitch: self.planned.pitch,
                    velocity: self.planned.velocity,
                };
                let sound = (out.source, out.tuning);
                out.played.strike(strike, self.bend, sound, self.onset);
            }
        }
    }

    const fn rank(&self) -> (i64, Place) {
        (self.on, self.origin.place())
    }
}

/// トラック 1 本の流れの状態。
#[derive(Debug)]
pub(crate) struct Flow {
    players: Vec<Player>,
    /// 次に書くフレームで鳴り始める、クリップのノート (少なくとも、新しいほうから [`PER_FRAME`] 個)。弾いた鍵は [`Hand`] で待つ。
    waiting: Vec<Entrant>,
    /// [`admit`](Self::admit) の作業場 (ふだんは空)。
    batch: Vec<Entrant>,
    /// 1 つめのアルペジエーターが持っているかもしれない、クリップのノート。
    marks: Marks,
    /// アルペジエーターの並びが変わっていれば、変わったところの番号。そこから後ろは、作り直す。
    changed: Option<usize>,
    /// 1 つめのアルペジエーターに入る音と、鳴らし始める音の、残りの枠。
    intake: Budget,
    budget: Budget,
}

/// 音 `notes` を加工したもの `tones` が、次のアルペジエーター (なければ音源) に届いた。
struct Arrival<'a> {
    notes: &'a [Note],
    tones: &'a Tones,
    cause: Cause,
    on: i64,
    place: Place,
    frame: SampleFrame,
    onset: Onset,
    /// 鳴る長さ (tick)。
    length: u64,
}

impl Arrival<'_> {
    /// 新しいほうから `limit` 個を、次へ渡す。アルペジエーターなら `player` が持つ。
    fn land(
        &self,
        player: Option<&mut Player>,
        limit: usize,
        budget: &mut Budget,
        out: &mut Outlet<'_>,
    ) {
        let tones = newest(self.tones.as_slice(), limit);
        let note_of = |from: u8| self.notes.get(usize::from(from));
        if let Some(player) = player {
            player.entering |= self.onset.age.is_some() && !tones.is_empty();
            // 持てる数を超えるぶんは、どうせ捨てられる。
            for (tone, nth) in newest(tones, FINGERS).iter().zip(0..) {
                if let Some(note) = note_of(tone.from) {
                    let note = Note {
                        pitch: tone.pitch,
                        velocity: tone.velocity,
                        ..*note
                    };
                    let (late, at, index, _) = self.place;
                    let place = (late, at, index, nth);
                    player.add(note, self.cause, (self.on, place), self.frame);
                }
            }
            return;
        }
        let left = budget.left(self.frame).min(tones.len());
        budget.spend(left);
        out.pool.refuse(tones.len() - left);
        for tone in newest(tones, left) {
            let Some(note) = note_of(tone.from) else {
                continue;
            };
            let (pool, id, tag) = match note.origin {
                Origin::Clip { id, .. } => (&mut *out.pool, id, 0),
                Origin::Key { tag, .. } => (&mut *out.played, NoteId::PLAYED, tag),
            };
            let sound = (out.source, out.tuning);
            pool.step(
                (*tone, self.length),
                (id, tag, note.bend),
                sound,
                self.onset,
            );
        }
    }
}

/// `tones` の、新しいほうから `limit` 個 (並びはそのまま)。
fn newest(tones: &[Tone], limit: usize) -> &[Tone] {
    let spare = tones.len().saturating_sub(limit);
    tones.get(spare..).unwrap_or_default()
}

impl Flow {
    /// `chain` を通る流れの、まっさらな状態。確保する (制御側で呼ぶ)。
    pub(crate) fn new(chain: &NoteChain) -> Self {
        Self {
            players: chain.arps.iter().map(|part| Player::new(part.id)).collect(),
            waiting: Vec::with_capacity(PER_FRAME * 2),
            batch: Vec::with_capacity(PER_FRAME * 2 + KEYS),
            marks: Marks::new(MAX_NOTES_PER_CLIP),
            changed: None,
            intake: Budget::default(),
            budget: Budget::default(),
        }
    }

    /// 同じトラックの前の流れ `old` から続ける: 前からの並びが同じアルペジエーターの状態は、そのまま引き継ぐ。
    /// 並びが変わったところから後ろは、前のデバイスが違うので、持っている音も違う ([`rebuild`](Self::rebuild) が作り直す)。
    pub(crate) fn follow(&mut self, old: &mut Self) {
        (self.intake, self.budget) = (old.intake, old.budget);
        std::mem::swap(&mut self.waiting, &mut old.waiting);
        std::mem::swap(&mut self.marks, &mut old.marks);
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
        self.waiting.clear();
        self.changed = None;
        self.renumber();
    }

    /// 書くフレームの番号が飛んだ: 上限の区切りは、新しい番号で数え始める。
    pub(crate) fn renumber(&mut self) {
        // 来たフレームの番号も、もう比べられない。
        self.players.iter_mut().for_each(Player::settle);
        (self.intake, self.budget) = (Budget::default(), Budget::default());
    }

    /// アルペジエーターがあるか。
    pub(crate) const fn is_stepped(&self) -> bool {
        !self.players.is_empty()
    }

    /// 何も持っていず、何も鳴らしていないか。
    pub(crate) fn is_idle(&self) -> bool {
        self.waiting.is_empty() && self.players.iter().all(Player::is_idle)
    }

    /// 次に書くフレームで鳴り始める、クリップのノートがあるか。
    pub(crate) const fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// 次に書くフレーム `frame` で何かが起きるときに、いつも先に済ませること ([`Player::turn`]) を、いま済ませる。比べるため。
    #[cfg(test)]
    pub(crate) fn turn(&mut self, frame: SampleFrame) {
        self.players.iter_mut().for_each(|own| own.turn(frame));
    }

    /// 待っているノートを捨てる。あれば真: 途中から入れたあと、1 フレームも書かないうちに、計画か位置が変わった。いまの計画と位置から、入れ直す。
    pub(crate) fn forget_waiting(&mut self) -> bool {
        let any = self.is_waiting();
        self.waiting.clear();
        any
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
        for own in &mut self.waiting {
            if own.on != NEXT {
                own.on = own.on.saturating_add(by);
            }
        }
    }

    /// クリップのノート `own` が、次に書くフレームで鳴り始める。入るのは [`admit`](Self::admit) で。
    ///
    /// どのノートも 1 つは音になるので、新しいほうから [`PER_FRAME`] 個より古いものは、枠に入らない。2 倍たまるたびに、まとめて断る:
    /// 1 つあたりの仕事は、ならすと一定。
    pub(crate) fn wait(&mut self, chain: &NoteChain, own: Entrant, out: &mut Outlet<'_>) {
        self.waiting.push(own);
        if self.waiting.len() == PER_FRAME * 2 {
            self.waiting
                .select_nth_unstable_by_key(PER_FRAME, Entrant::rank);
            self.waiting.drain(..PER_FRAME);
            out.pool.refuse(PER_FRAME * chain.width());
        }
    }

    /// 次に書くフレーム `frame` で鳴り始める音を、古い順に流れに入れる。枠を超えたら、新しいほうが入る。`midway` なら、途中から入れる音だけを、
    /// 枠を数えずに入れる (アルペジエーターを作り直すとき)。
    pub(crate) fn admit(
        &mut self,
        chain: &NoteChain,
        (fingers, hand): (&Fingers, &mut Hand),
        (course, frame, midway): (Option<Course<'_>>, SampleFrame, bool),
        out: &mut Outlet<'_>,
    ) {
        let begins = course.map_or(0, |own| signed(own.clock.beats_at(frame).ticks()));
        let mut batch = std::mem::take(&mut self.batch);
        self.waiting.retain(|own| {
            let now = !midway || own.onset.age.is_some();
            if now {
                let on = own.on.min(begins);
                batch.push(Entrant { on, ..*own });
            }
            !now
        });
        hand.enter(fingers, (course, frame, midway), |own| batch.push(own));
        batch.sort_unstable_by_key(Entrant::rank);
        if chain.is_empty() {
            // ノートのデバイスが、このフレームでなくなった。
            for own in &batch {
                own.sound(out);
            }
        } else {
            self.enter_all(chain, &batch, (frame, midway), out);
        }
        batch.clear();
        self.batch = batch;
    }

    /// `batch` (古い順) のうち、枠に入るものを流れに入れる。
    fn enter_all(
        &mut self,
        chain: &NoteChain,
        batch: &[Entrant],
        (frame, midway): (SampleFrame, bool),
        out: &mut Outlet<'_>,
    ) {
        let stepped = self.is_stepped();
        let purse = if stepped {
            &mut self.intake
        } else {
            &mut self.budget
        };
        let allowed = if midway { FINGERS } else { purse.left(frame) };
        // 新しいほうから、枠が埋まるまで。
        let (mut left, mut first, mut spare) = (allowed, batch.len(), 0);
        for own in batch.iter().rev() {
            if left == 0 {
                break;
            }
            let count = chain.head.apply(own.tone()).as_slice().len();
            spare = count.saturating_sub(left);
            left -= count - spare;
            first -= 1;
        }
        if !midway {
            purse.spend(allowed - left);
        }
        out.pool.refuse(first * chain.width() + spare);
        for (own, nth) in batch.iter().skip(first).zip(0..) {
            let tones = chain.head.apply(own.tone());
            let skipped = if nth == 0 { spare } else { 0 };
            let limit = tones.as_slice().len() - skipped;
            if !stepped {
                own.make(newest(tones.as_slice(), limit), out);
                continue;
            }
            if let Origin::Clip { index, .. } = own.origin {
                self.marks.set(index, true);
            }
            let arrival = Arrival {
                notes: &[own.note()],
                tones: &tones,
                cause: Cause::Origin(own.origin),
                on: own.on,
                place: own.origin.place(),
                frame,
                onset: own.onset,
                length: 0,
            };
            arrival.land(self.players.first_mut(), limit, &mut self.budget, out);
        }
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

    /// クリップの、添字 `index` のノートのうち、拍 `on` で鳴り始めたものが離れた。持っていなければ、何もしない: 仕事は一定。
    pub(crate) fn note_off(
        &mut self,
        chain: &NoteChain,
        frame: SampleFrame,
        (index, on): (usize, u64),
    ) {
        if self.marks.has(index) {
            self.notes_off(chain, frame, |own, at| (own, at) == (index, on));
            let held = self.players.first().into_iter().flat_map(|own| &own.held);
            let mut held = held.filter(|own| own.is_down());
            let more = held.any(|own| own.cause.is_note(index));
            self.marks.set(index, more);
        }
    }

    /// 弾いた鍵のうち、`whose` のものから来た音を、すべて捨てる。
    pub(crate) fn drop_keys(&mut self, whose: Group, frame: SampleFrame) {
        let players = self.players.iter_mut();
        players.for_each(|player| player.drop(|origin| origin.is_of(whose), frame));
    }

    /// クリップから来た音を、すべて捨てる。クリップに入り直す (`enters`) なら、並びの頭は、いまも持っている鍵のうち、いちばん新しいものから
    /// 数え直す: もう離れて、持ってもいない鍵の時刻は、入り直す先では意味を持たない (止めていた長さで、並びが変わってしまう)。
    pub(crate) fn drop_clip(&mut self, frame: SampleFrame, enters: bool) {
        for player in &mut self.players {
            player.drop(Origin::is_clip, frame);
            // 前のクリップの音の時刻は、入り直す先では意味を持たない。
            player.last[0] = i64::MIN;
            if enters {
                player.entered = Some(frame);
                player.recount();
            }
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
                player.let_go(frame);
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
                .follow(id)
                .and_then(|index| Some((index, clip.note(index)?)));
            match found.filter(|(_, note)| clip.is_sounding(note, position)) {
                // 添字は計画ごとに変わる。動いていれば、消音も動いた先の拍から。
                Some((index, note)) => {
                    let on = base.saturating_add(note.start);
                    let id = note.id;
                    let origin = Origin::Clip { id, index, on };
                    self.marks.set(index, true);
                    (own.cause, own.note.origin) = (Cause::Origin(origin), origin);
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
        (course, frame): (Course<'_>, SampleFrame),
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
            let on = floored(course.clock, last.head);
            let step = (on, frame, course.onset(last.head, frame));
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

    /// 途中から入れた音 ([`admit`](Self::admit) の `midway`) を、前のアルペジエーターから順に行き渡らせる。
    pub(crate) fn begin(
        &mut self,
        chain: &NoteChain,
        (course, frame): (Course<'_>, SampleFrame),
        out: &mut Outlet<'_>,
    ) {
        let at = Moment::of(course.clock, frame);
        for (index, part) in chain.arps.iter().enumerate() {
            let Some((own, rest)) = split_from(&mut self.players, index) else {
                return;
            };
            if own.begin(&part.arp, at) {
                let on = floored(course.clock, own.head);
                let step = (on, frame, course.onset(own.head, frame));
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
    pub(crate) fn tick(
        &mut self,
        chain: &NoteChain,
        (course, at): (Course<'_>, Moment),
        out: &mut Outlet<'_>,
    ) -> u64 {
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
                let onset = Onset {
                    age: None,
                    paced: course.paced(own.head),
                };
                let step = (at.now, at.frame, onset);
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
    (on, frame, onset): Begun,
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
        place: (false, 0, 0, 0),
        frame,
        onset,
        length: own
            .off
            .unwrap_or(own.head)
            .saturating_sub(own.head)
            .unsigned_abs(),
    };
    arrival.land(next, usize::MAX, budget, out);
}

/// 押さえている鍵の、弾いた音・ベンド・時刻。鍵の表 ([`crate::live::Keys`]) と同じ場所に置く。どのトラックでも同じなので、1 つだけ持つ。
#[derive(Debug)]
pub(crate) struct Fingers([Option<Finger>; KEYS]);

/// 押さえている鍵 1 つ: 弾いた音、ベンド、弾いた時刻 (弾いた音の時計の tick)。
#[derive(Debug, Clone, Copy)]
struct Finger {
    strike: Strike,
    bend: f64,
    on: i64,
}

impl Fingers {
    pub(crate) const NONE: Self = Self([None; KEYS]);

    pub(crate) fn press(&mut self, strike: Strike, bend: f64, on: i64) {
        if let Some(place) = self.0.get_mut(strike.index) {
            *place = Some(Finger { strike, bend, on });
        }
    }

    pub(crate) fn bend(&mut self, whose: Group, bend: f64) {
        for own in self.0.iter_mut().flatten() {
            if whose.has(own.strike.tag) {
                own.bend = bend;
            }
        }
    }

    /// `hand` が押さえている鍵の、弾いた音と、ベンドの倍率。
    pub(crate) fn held_by(&self, hand: Hand) -> impl Iterator<Item = (Strike, f64)> + '_ {
        let own = self.0.iter().enumerate();
        let own = own.filter(move |(index, _)| hand.held >> index & 1 == 1);
        own.filter_map(|(_, own)| own.map(|own| (own.strike, own.bend)))
    }

    pub(crate) fn shift(&mut self, by: i64) {
        for own in self.0.iter_mut().flatten() {
            own.on = own.on.saturating_add(by);
        }
    }
}

/// トラック 1 本で押さえている鍵 ([`Fingers`] の場所の旗)。押す・離すの仕事は一定。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Hand {
    held: u64,
    /// まだ流れに入っていない鍵と、そのうち、途中から入れ直すもの。
    entering: u64,
    again: u64,
}

const _: () = assert!(
    KEYS <= 64,
    "鍵の数が、押さえている鍵の旗 (64 bit) に入りません。stream.rs の旗を広げてください"
);

impl Hand {
    pub(crate) const fn is_empty(self) -> bool {
        self.held == 0
    }

    /// まだ流れに入っていない鍵があるか。
    pub(crate) const fn is_entering(self) -> bool {
        self.entering != 0
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// 場所 `index` の鍵を押した。`enters` なら、次に書くフレームで流れに入る (ノートのデバイスのないトラックでは、弾いたときに鳴る)。
    pub(crate) fn press(&mut self, index: usize, enters: bool) {
        self.held |= 1 << index;
        self.entering |= u64::from(enters) << index;
    }

    /// 場所 `index` の鍵が離れた。流れに入っていた鍵なら、真。
    pub(crate) const fn release(&mut self, index: usize) -> bool {
        let entered = (self.held & (!self.entering | self.again)) >> index & 1 == 1;
        self.held &= !(1 << index);
        self.entering &= self.held;
        self.again &= self.held;
        entered
    }

    /// 流れに入っていた鍵を、次に書くフレームで、途中から入れ直す。
    pub(crate) const fn reenter(&mut self) {
        self.again |= self.held & !self.entering;
        self.entering = self.held;
    }

    /// まだ流れに入っていない鍵を、入れないことにする (押さえているのは変わらない)。
    pub(crate) const fn skip_entering(&mut self) {
        (self.entering, self.again) = (0, 0);
    }

    /// まだ流れに入っていない鍵を取り出す。`midway` なら、途中から入れ直すものだけ。
    fn enter(
        &mut self,
        fingers: &Fingers,
        (course, frame, midway): (Option<Course<'_>>, SampleFrame, bool),
        mut found: impl FnMut(Entrant),
    ) {
        let now = if midway { self.again } else { self.entering };
        for (index, own) in fingers.0.iter().enumerate() {
            let Some(own) = own.filter(|_| now >> index & 1 == 1) else {
                continue;
            };
            let again = course.filter(|_| self.again >> index & 1 == 1);
            found(Entrant {
                origin: Origin::Key {
                    index,
                    tag: own.strike.tag,
                },
                planned: PlannedNote {
                    pitch: own.strike.pitch,
                    velocity: own.strike.velocity,
                    ..PLAYED
                },
                bend: own.bend,
                on: own.on,
                onset: again.map_or(Onset::NOW, |course| course.onset(own.on, frame)),
            });
        }
        self.entering &= !now;
        self.again &= !now;
    }
}
