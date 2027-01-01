//! トラック 1 つぶんの発音プール。決まりは [`super`] に書いてある。

use aoto_core::{Beats, ClipId, NoteId, MAX_NOTES_PER_CLIP, TICKS_PER_BEAT};

use super::analog::choir;
use super::moving::Moves;
use super::reel::Reel;
use super::sampler::PadStrike;
use super::source::{Bus, Fade, Onset, Paced, Source, Tuning, Voice};
use super::{Census, Patch, VOICES_PER_TRACK};
use crate::live::{Group, Strike, KEYS, TAPS};
use crate::notes::{Marks, Tone};
use crate::plan::{ClipPlan, PlannedNote};
use crate::scheduler::Offs;

/// 「ない」の印 (列のつなぎ、ノートを押さえている発音)。
const NONE: u8 = u8::MAX;

// 発音の番号を 8 bit で、鳴っている発音の集合を 64 bit の旗で持つ。
const _: () = assert!(
    VOICES_PER_TRACK <= 64,
    "発音の数が、鳴っている発音の旗 (64 bit) に入りません。voices/pool.rs の旗を広げてください"
);

/// 弾いた音の長さ (ハットの減り方だけに効く): 1/4 拍。鍵をいつ離すかは、弾いたときには分からない。
pub(crate) const PLAYED: PlannedNote = PlannedNote {
    id: NoteId::PLAYED,
    start: 0,
    end: TICKS_PER_BEAT / 4,
    pitch: 0,
    velocity: 0,
};

/// アルペジエーターのステップの音の添字。ノートの表のどこも指さない。
const STEP: usize = usize::MAX;

/// 発音が、何を待って離れるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// ノートそのもの。ノート 1 つに発音 1 つで、`holder` から引ける。
    Note,
    /// もとのノートから作った音 ([`crate::notes`])。ノート 1 つに、いくつもある。もとのノートと一緒に離れる。
    Made,
    /// アルペジエーターのステップの音。鳴る長さが終わるか、次のステップが来たら、まとめて離れる。
    Step,
}

/// 発音 1 つぶんの置き場。
#[derive(Debug, Clone)]
struct Slot {
    /// 鳴っている発音。空いていれば `None`。
    voice: Option<Voice>,
    /// 鍵を押さえているか (離したあとの余韻なら `false`)。
    held: bool,
    /// まだ 1 フレームも書いていないか。発音したフレームと再生位置を比べては決めない (位置は巻き戻る)。
    fresh: bool,
    cause: Cause,
    /// 押さえているノートの、計画の中の添字と ID。
    index: usize,
    note: Option<NoteId>,
    pitch: u8,
    velocity: u8,
    /// 発音した拍 (クリップの頭からの tick。何回めのループかを含む)。消音は、同じ拍で発音したものだけを離す。
    on: u64,
    /// 同じ列 (押さえている順、離した順) の前と後ろ。
    prev: u8,
    next: u8,
}

impl Slot {
    const FREE: Self = Self {
        voice: None,
        held: false,
        fresh: false,
        cause: Cause::Note,
        index: 0,
        note: None,
        pitch: 0,
        velocity: 0,
        on: 0,
        prev: NONE,
        next: NONE,
    };

    /// `clip` の鳴らし方で、鳴り続けられるか: オーディオクリップの発音は、同じ音のあるあいだだけ。
    fn follows(&self, clip: &ClipPlan) -> bool {
        match &self.voice {
            Some(Voice::Reel(reel)) => {
                let patch = clip.patch();
                let own = reel.patch().map(Patch::sample);
                patch.is_some_and(|patch| Some(patch.sample()) == own)
            }
            Some(_) | None => true,
        }
    }
}

/// 発音を、古い順につないだ列。
#[derive(Debug, Clone, Copy)]
struct Queue {
    head: u8,
    tail: u8,
}

impl Queue {
    const EMPTY: Self = Self {
        head: NONE,
        tail: NONE,
    };

    /// `index` を、いちばん新しいものとして足す。
    fn push(&mut self, slots: &mut [Slot], index: u8) {
        if let Some(slot) = slots.get_mut(usize::from(index)) {
            slot.prev = self.tail;
            slot.next = NONE;
        }
        match slots.get_mut(usize::from(self.tail)) {
            Some(last) => last.next = index,
            None => self.head = index,
        }
        self.tail = index;
    }

    /// `index` を抜く。
    fn unlink(&mut self, slots: &mut [Slot], index: u8) {
        let Some(slot) = slots.get(usize::from(index)) else {
            return;
        };
        let (prev, next) = (slot.prev, slot.next);
        match slots.get_mut(usize::from(prev)) {
            Some(before) => before.next = next,
            None => self.head = next,
        }
        match slots.get_mut(usize::from(next)) {
            Some(after) => after.prev = prev,
            None => self.tail = prev,
        }
    }
}

/// `onset` に発音していた音。0 フレーム前なら、いま発音する。
fn sprout(source: &Source, note: &PlannedNote, tuning: &Tuning, onset: Onset) -> Option<Voice> {
    match onset.age {
        None | Some(0) => Voice::start(source, note, tuning, onset.paced),
        Some(age) => Voice::resume(source, note, tuning, (age, onset.paced)),
    }
}

const fn bit(index: u8) -> u64 {
    1 << index
}

/// すべての置き場の旗。
const ALL: u64 = u64::MAX >> (64 - VOICES_PER_TRACK);

/// これから書くフレームで鳴り始めるパッドの音 (置き場は、クリップの音と弾いた音で 2 つ)。鳴り始めた順。
struct Hits {
    list: [Option<Hit>; 2 * VOICES_PER_TRACK],
    count: usize,
}

/// 鳴り始める音 1 つ: どのパッドの音で、どの置き場 (`keys` は、弾いた音のほうか) にいるか。
#[derive(Clone, Copy)]
struct Hit {
    strike: PadStrike,
    keys: bool,
    slot: u8,
}

impl Hits {
    /// `own` より後に鳴り始めるものが、それを止めるか。前から鳴っている音なら、どれでも。
    fn cut(&self, own: Hit, fresh: bool) -> bool {
        let list = self.list.iter().take(self.count).flatten();
        // 新しいほうから見て、自分に着くまで。
        let mut later = list
            .rev()
            .take_while(|hit| !fresh || (hit.keys, hit.slot) != (own.keys, own.slot));
        later.any(|hit| hit.strike.cuts(own.strike))
    }
}

/// これから書くフレームで鳴り始める音が、同じパッドか、同じ組のパッドの、前の音を止める。`clip` の音と、弾いた音 `keys` は、
/// 1 つのキット。書く直前に呼ぶ ([`super`] の「チョーク」)。
pub(crate) fn choke(clip: &mut Pool, keys: &mut Pool, tuning: &Tuning) {
    if !(clip.choking || keys.choking) {
        return;
    }
    let mut hits = Hits {
        list: [None; 2 * VOICES_PER_TRACK],
        count: 0,
    };
    clip.gather(false, &mut hits);
    keys.gather(true, &mut hits);
    join(clip, keys, &hits);
    clip.hush(false, &hits, tuning);
    keys.hush(true, &hits, tuning);
}

/// 鳴り始める音のうち、止められないものが、鳴っている隣のスライスの続きなら、引き継がせる。引き継がれた音は、そこで終わる。
fn join(clip: &mut Pool, keys: &mut Pool, hits: &Hits) {
    for hit in hits.list.iter().take(hits.count).flatten() {
        if hits.cut(*hit, true) {
            continue;
        }
        let own = if hit.keys { &mut *keys } else { &mut *clip };
        let slot = own.slots.get_mut(usize::from(hit.slot));
        // 自分の置き場から出しておくあいだは、相手に選ばれない。ふつうのキットは、ここで終わる: 前の音を探さない。
        let voice = slot.and_then(|slot| slot.voice.take_if(|voice| voice.starts_inside()));
        let Some(mut voice) = voice else {
            continue;
        };
        if !clip.hand_over(&mut voice) {
            keys.hand_over(&mut voice);
        }
        let own = if hit.keys { &mut *keys } else { &mut *clip };
        if let Some(slot) = own.slots.get_mut(usize::from(hit.slot)) {
            slot.voice = Some(voice);
        }
    }
}

/// トラック 1 つぶんの発音プール。確保するのは [`Pool::new`] だけ (制御側)。
#[derive(Debug)]
pub(crate) struct Pool {
    slots: Vec<Slot>,
    /// 横取りされて、消えていく途中の発音の置き場 ([`VOICES_PER_TRACK`] 個。発音の置き場とは別)。
    tails: Vec<Option<(Voice, Fade)>>,
    /// ノートの添字ごとの、そのノートを押さえている発音の番号 (いなければ [`NONE`])。
    holder: Vec<u8>,
    /// 押さえている発音 (発音した順) と、離した発音 (離した順)。
    held: Queue,
    released: Queue,
    /// 発音が鳴っている置き場 (`slots`) と、消えていく途中の発音がある置き場 (`tails`) の旗。
    voiced: u64,
    fading: u64,
    /// オーディオクリップの発音。鳴っているあいだは、置き場 (`slots`) のほうにある。
    reel: Option<Box<Reel>>,
    /// 押さえている発音のクリップ。
    clip: Option<ClipId>,
    /// もとのノートから作った音 ([`Cause::Made`]) を、押さえているかもしれないノートの添字。
    made: Marks,
    /// ステップの音 ([`Cause::Step`]) を、押さえているかもしれないか。
    stepping: bool,
    /// ドラムのパッドの発音が、まだ書いていないフレームで始まるか。
    choking: bool,
    census: Census,
    /// 発音を 1 つ見るたびに 1 つ数える (区切りごとの書き出し、計画との照らし合わせ)。
    work: u64,
}

impl Default for Pool {
    fn default() -> Self {
        Self::new()
    }
}

impl Pool {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::holding(MAX_NOTES_PER_CLIP)
    }

    /// 弾いた音 ([`crate::live`]) のためのプール。添字は鍵の表の場所、発音の拍の代わりは [`Strike::tag`]。
    pub(crate) fn played() -> Self {
        Self::holding(KEYS + TAPS)
    }

    /// `notes` 個のノートを押さえられるプール。
    fn holding(notes: usize) -> Self {
        Self {
            slots: vec![Slot::FREE; VOICES_PER_TRACK],
            tails: vec![None; VOICES_PER_TRACK],
            holder: vec![NONE; notes],
            held: Queue::EMPTY,
            released: Queue::EMPTY,
            voiced: 0,
            fading: 0,
            reel: Some(Box::default()),
            clip: None,
            made: Marks::new(notes),
            stepping: false,
            choking: false,
            census: Census::default(),
            work: 0,
        }
    }

    /// 鳴っているものが何もないか (余韻も、消えていく途中の発音も)。
    #[must_use]
    pub(crate) const fn is_idle(&self) -> bool {
        self.voiced | self.fading == 0
    }

    /// 数えたもの。`sounding` と `fading` は、いまの数。
    #[must_use]
    pub(crate) const fn census(&self) -> Census {
        let mut census = self.census;
        census.sounding = self.voiced.count_ones() as u64;
        census.fading = self.fading.count_ones() as u64;
        census
    }

    /// 押さえている発音の、クリップとノート (発音した順)。
    pub(crate) fn held(&self) -> impl Iterator<Item = (ClipId, NoteId)> + '_ {
        let mut at = self.held.head;
        let slots = std::iter::from_fn(move || {
            let slot = self.slots.get(usize::from(at))?;
            at = slot.next;
            Some(slot)
        });
        slots.filter_map(|slot| Some((self.clip?, slot.note?)))
    }

    /// 押さえている発音の、高さと強さ、もとのノート、発音の印 (弾いた音なら [`Strike::tag`])。発音した順。
    pub(crate) fn sounding(&self) -> impl Iterator<Item = (u8, u8, Option<NoteId>, u64)> + '_ {
        let mut at = self.held.head;
        std::iter::from_fn(move || {
            let slot = self.slots.get(usize::from(at))?;
            at = slot.next;
            Some((slot.pitch, slot.velocity, slot.note, slot.on))
        })
    }

    /// 数えた仕事を返して、0 に戻す。
    pub(crate) const fn take_work(&mut self) -> u64 {
        let work = self.work;
        self.work = 0;
        work
    }

    /// すべての発音を、その場で捨てる (余韻も)。どのクリップを鳴らしていたかも忘れる (何も鳴っていなくても)。
    pub(crate) fn clear(&mut self) {
        self.clip = None;
        if self.is_idle() {
            return;
        }
        let mut at = self.held.head;
        while let Some(slot) = self.slots.get(usize::from(at)) {
            at = slot.next;
            if let Some(holder) = self.holder.get_mut(slot.index) {
                *holder = NONE;
            }
        }
        self.census.cut += u64::from(self.voiced.count_ones());
        if self.reel.is_none() {
            let voices = self.slots.iter_mut().map(|slot| &mut slot.voice);
            let mut reels = voices.filter(|voice| matches!(voice, Some(Voice::Reel(_))));
            let voice = reels.next().and_then(Option::take);
            self.put_away(voice);
        }
        self.slots.fill(Slot::FREE);
        self.tails.fill(None);
        self.held = Queue::EMPTY;
        self.released = Queue::EMPTY;
        self.voiced = 0;
        self.fading = 0;
    }

    /// 押さえている発音を、すべて離す (余韻は鳴る)。どのクリップを鳴らしていたかも忘れる: 次に計画に合わせるとき、
    /// クリップに入り直したものとして、鳴っている途中のノートを途中から鳴らす。
    pub(crate) fn release_all(&mut self, tuning: &Tuning) {
        while self.held.head != NONE {
            self.release(self.held.head, tuning);
        }
        self.stop_released(tuning);
        self.clip = None;
    }

    /// 離したあとも鳴り続けている発音 (サンプラーのワンショット) を止める。鳴らしていたクリップが止まったか替わった。
    fn stop_released(&mut self, tuning: &Tuning) {
        let mut at = self.released.head;
        while let Some(slot) = self.slots.get_mut(usize::from(at)) {
            at = slot.next;
            if let Some(voice) = slot.voice.as_mut() {
                voice.stop(tuning);
            }
        }
    }

    /// 番号 `index` の、押さえている発音を離す。
    fn release(&mut self, index: u8, tuning: &Tuning) {
        let Some(slot) = self.slots.get_mut(usize::from(index)) else {
            return;
        };
        if !slot.held {
            return;
        }
        if slot.fresh {
            // まだ 1 フレームも鳴っていない (途中から鳴らし始めたフレームで、消音が来た)。余韻だけを鳴らさない。
            self.census.released += 1;
            self.finish(index);
            return;
        }
        slot.held = false;
        if let Some(voice) = slot.voice.as_mut() {
            voice.release(tuning);
        }
        if let Some(holder) = self.holder.get_mut(slot.index) {
            if *holder == index {
                *holder = NONE;
            }
        }
        self.held.unlink(&mut self.slots, index);
        self.released.push(&mut self.slots, index);
        self.census.released += 1;
    }

    /// 鳴り始める音を、`hits` に足す。
    fn gather(&mut self, keys: bool, hits: &mut Hits) {
        self.choking = false;
        let mut at = self.held.head;
        while let Some(slot) = self.slots.get(usize::from(at)) {
            let this = at;
            at = slot.next;
            self.work += 1;
            let strike = slot.voice.as_ref().and_then(Voice::pad);
            let place = hits.list.get_mut(hits.count);
            if let (Some(strike), Some(place), true) = (strike, place, slot.fresh) {
                *place = Some(Hit {
                    strike,
                    keys,
                    slot: this,
                });
                hits.count += 1;
            }
        }
    }

    /// もう鳴っている発音のうち、`next` がその続きになるものを、`next` に引き継いで終わらせる。引き継いだかを返す。
    fn hand_over(&mut self, next: &mut Voice) -> bool {
        let mut bits = self.voiced;
        while bits != 0 {
            let Ok(index) = u8::try_from(bits.trailing_zeros()) else {
                break;
            };
            bits &= bits - 1;
            self.work += 1;
            let slot = self.slots.get(usize::from(index));
            let slot = slot.filter(|slot| !slot.fresh);
            let before = slot.and_then(|slot| slot.voice.as_ref());
            if before.is_some_and(|before| next.follow(before)) {
                self.finish(index);
                return true;
            }
        }
        false
    }

    /// `hits` に止められる発音を、消す。まだ鳴っていないものは、鳴らさない。
    fn hush(&mut self, keys: bool, hits: &Hits, tuning: &Tuning) {
        let mut bits = self.voiced;
        while bits != 0 {
            let Ok(index) = u8::try_from(bits.trailing_zeros()) else {
                break;
            };
            bits &= bits - 1;
            self.work += 1;
            let cut = self.slots.get(usize::from(index)).is_some_and(|slot| {
                let strike = slot.voice.as_ref().and_then(Voice::pad);
                strike.is_some_and(|strike| {
                    let slot_of = Hit {
                        strike,
                        keys,
                        slot: index,
                    };
                    hits.cut(slot_of, slot.fresh)
                })
            });
            if !cut {
                continue;
            }
            self.release(index, tuning);
            let slot = self.slots.get_mut(usize::from(index));
            if let Some(voice) = slot.and_then(|slot| slot.voice.as_mut()) {
                voice.hush(tuning);
            }
        }
    }

    /// 番号 `index` の発音が鳴り終わった。置き場を空ける。
    fn finish(&mut self, index: u8) {
        let Some(slot) = self.slots.get_mut(usize::from(index)) else {
            return;
        };
        let held = slot.held;
        // 取り出すのは、しまっておくものだけ (`put_away`)。ほかは、その場で捨てる。
        let reel = slot.voice.take_if(|voice| matches!(voice, Voice::Reel(_)));
        slot.voice = None;
        slot.held = false;
        if held {
            if let Some(holder) = self.holder.get_mut(slot.index) {
                if *holder == index {
                    *holder = NONE;
                }
            }
            self.held.unlink(&mut self.slots, index);
        } else {
            self.released.unlink(&mut self.slots, index);
        }
        self.voiced &= !bit(index);
        if reel.is_some() {
            self.put_away(reel);
        }
        self.census.finished += 1;
    }

    /// 添字 `index` のノートのうち、拍 `on` で発音したものが消音する。それを押さえている発音がなければ
    /// (横取りされた、鳴り終わった、離して新しい回が鳴っている)、何もしない。
    pub(crate) fn note_off(&mut self, index: usize, on: u64, tuning: &Tuning) {
        let Some(holder) = self.holder.get(index).copied() else {
            return;
        };
        let slot = self.slots.get(usize::from(holder));
        if slot.is_some_and(|slot| slot.on == on) {
            self.release(holder, tuning);
        }
        if self.made.has(index) {
            // そのノートから作った音も、すべて (値やチェーンが変わる前に鳴り始めたものも)。
            let mut others = false;
            let of = |slot: &Slot| {
                let own = slot.cause == Cause::Made && slot.index == index;
                others |= own && slot.on != on;
                own && slot.on == on
            };
            self.unmake(of, tuning);
            self.made.set(index, others);
        }
    }

    /// ループの頭が `base` の回の、`offs` のノートが、その順に消音する。
    /// 押さえている発音を見て、入るものだけを離す: 1 つずつ [`note_off`](Self::note_off) したときと同じ
    /// (押さえていないノートの消音は、何もしない)。離した数を返す。
    pub(crate) fn note_offs(
        &mut self,
        clip: &ClipPlan,
        base: u64,
        offs: &Offs,
        tuning: &Tuning,
    ) -> u64 {
        let mut due = [((0u32, 0u64, 0usize), NONE); VOICES_PER_TRACK];
        let mut found = 0;
        let mut at = self.held.head;
        while let Some(slot) = self.slots.get(usize::from(at)) {
            let this = at;
            at = slot.next;
            self.work += 1;
            let holds = slot.cause == Cause::Made || self.holder.get(slot.index) == Some(&this);
            let Some(note) = clip.note(slot.index).filter(|_| holds) else {
                continue;
            };
            if let Some(turn) = clip.turn((slot.index, note, slot.on), base, offs) {
                if let Some(place) = due.get_mut(found) {
                    *place = (turn, this);
                    found += 1;
                }
            }
        }
        let due = due.get_mut(..found).unwrap_or_default();
        due.sort_unstable();
        for (_, slot) in due.iter() {
            self.release(*slot, tuning);
        }
        due.len() as u64
    }

    /// 同じフレームの発音を `count` 個 ([`VOICES_PER_TRACK`] の倍数) 飛ばした。同じフレームで、その前に
    /// [`VOICES_PER_TRACK`] 個の発音を当ててあり、あとに [`VOICES_PER_TRACK`] 個以上が続く。
    ///
    /// 置き場がすべて「このフレームで発音したばかり」なら、飛ばした発音は、どれも置き場を 1 つ入れ替えて、
    /// 鳴る前に入れ替えられる ([`VOICES_PER_TRACK`] 個で 1 周して、置き場の並びは元に戻る): 数えるだけでよい。
    /// そうでなければ、置き場は「消えていく発音の置き場がふさがっていて、鳴っている発音を横取りできない」状態で、
    /// 飛ばした発音は、どれも鳴らせない。
    pub(crate) fn note_ons_skipped(&mut self, count: usize) {
        let count = count as u64;
        let oldest = self.slots.get(usize::from(self.held.head));
        let all_fresh = self.voiced == ALL
            && self.released.head == NONE
            && oldest.is_some_and(|slot| slot.fresh);
        if all_fresh {
            self.census.started += count;
            self.census.stolen += count;
        } else {
            self.census.rejected += count;
        }
    }

    /// 新しい発音のための置き場を決める。空きがなければ横取りする。鳴らせなければ `None`。
    #[expect(
        clippy::inline_always,
        reason = "発音は大きいので、作ったものを置き場まで値で渡すと、そのたびに丸ごと写す (短いノートの洪水で、手間の 2 割)"
    )]
    #[inline(always)]
    fn allocate(&mut self, tuning: &Tuning) -> Option<u8> {
        let free = !self.voiced & ALL;
        if free != 0 {
            return u8::try_from(free.trailing_zeros()).ok();
        }
        let victim = if self.released.head == NONE {
            self.held.head
        } else {
            self.released.head
        };
        let slot = self.slots.get_mut(usize::from(victim))?;
        // まだ 1 フレームも鳴っていない発音と、鳴り終わった発音は、消すものがない。そのまま入れ替える。
        // 発音は大きい (いちばん大きい音源の大きさ) ので、置き場で見て、消していくときだけ動かす。
        if slot.fresh || slot.voice.as_ref()?.done() {
            slot.voice = None;
        } else {
            // 消えていく発音の置き場が、すべてふさがっている (1 ms のあいだに、鳴っている発音の横取りが
            // VOICES_PER_TRACK 回を超えた)。鳴っている音は切らない: 新しいノートを鳴らさない。
            let place = u8::try_from((!self.fading & ALL).trailing_zeros()).ok();
            let Some((place, tail)) =
                place.and_then(|place| Some((place, self.tails.get_mut(usize::from(place))?)))
            else {
                self.census.rejected += 1;
                return None;
            };
            let fade = Fade::over(tuning.fade_frames);
            *tail = slot.voice.take().map(|voice| (voice, fade));
            self.fading |= bit(place);
        }
        let held = slot.held;
        self.vacate(victim, held);
        Some(victim)
    }

    /// 番号 `index` の置き場の発音が、別の発音に替わる。押さえている列か、離した列から外す。
    fn vacate(&mut self, index: u8, held: bool) {
        let Some(slot) = self.slots.get_mut(usize::from(index)) else {
            return;
        };
        slot.held = false;
        if held {
            if let Some(holder) = self.holder.get_mut(slot.index) {
                if *holder == index {
                    *holder = NONE;
                }
            }
            self.held.unlink(&mut self.slots, index);
        } else {
            self.released.unlink(&mut self.slots, index);
        }
        self.voiced &= !bit(index);
        self.census.stolen += 1;
    }

    /// 添字 `index` のノート `note` が、次に書くフレームで発音する。`spare` は、発音の拍から、そのフレームの頭までの拍
    /// (1 フレームに満たない。オーディオクリップが使う)。
    pub(crate) fn note_on(
        &mut self,
        index: usize,
        note: &PlannedNote,
        (on, spare, paced): (u64, f64, Paced),
        source: &Source,
        tuning: &Tuning,
    ) {
        if let Source::Reel(patch) = source {
            if let Some(patch) = patch {
                self.enter(index, note, on, (patch, 0, spare), tuning);
            }
        } else if let Some(voice) = Voice::start(source, note, tuning, paced) {
            self.hold((index, Cause::Note), note, on, voice, tuning);
        }
    }

    /// 添字 `index` のノート `note` は、`age` フレーム前に発音していた。次に書くフレームで、途中から鳴らし始める。
    /// `spare` は、`age` に丸めた残り (拍。オーディオクリップが使う)。
    /// もう鳴り終わっているはずなら、鳴らさない。
    pub(crate) fn resume(
        &mut self,
        index: usize,
        note: &PlannedNote,
        on: u64,
        source: &Source,
        tuning: &Tuning,
        (age, spare, paced): (u64, f64, Paced),
    ) {
        if let Source::Reel(patch) = source {
            if let Some(patch) = patch {
                self.enter(index, note, on, (patch, age, spare), tuning);
            }
        } else if let Some(voice) = Voice::resume(source, note, tuning, (age, paced)) {
            self.hold((index, Cause::Note), note, on, voice, tuning);
        }
    }

    /// 鍵を、`onset` に弾いた。高さは、ノート番号の周波数の `bend` 倍。
    pub(crate) fn strike(
        &mut self,
        strike: Strike,
        bend: f64,
        (source, tuning): (&Source, &Tuning),
        onset: Onset,
    ) {
        let note = PlannedNote {
            pitch: strike.pitch,
            velocity: strike.velocity,
            ..PLAYED
        };
        if let Some(mut voice) = sprout(source, &note, tuning, onset) {
            voice.bend(note.pitch, bend, tuning);
            self.hold(
                (strike.index, Cause::Note),
                &note,
                strike.tag,
                voice,
                tuning,
            );
        }
    }

    /// ドラムのパッド `patch` を、強さ `velocity` で、次に書くフレームから鳴らす。離すのは、鍵と同じ [`note_off`](Self::note_off)。
    pub(crate) fn tap(
        &mut self,
        (index, tag): (usize, u64),
        patch: &Patch,
        velocity: u8,
        tuning: &Tuning,
    ) {
        let note = PlannedNote { velocity, ..PLAYED };
        if let Some(voice) = Voice::tapped(patch, &note, tuning) {
            self.hold((index, Cause::Note), &note, tag, voice, tuning);
        }
    }

    /// 添字 `index` のノート `note` (発音の拍は `on`) から作った音 `tones` を、次に書くフレームで鳴らす。`onset` が前なら、
    /// そこで発音していたものとして、途中から。同じノートが前に作った音を押さえていれば、先に離す。
    pub(crate) fn make(
        &mut self,
        (index, on): (usize, u64),
        note: &PlannedNote,
        tones: &[Tone],
        (source, tuning): (&Source, &Tuning),
        onset: Onset,
    ) {
        self.unmake(
            |slot| slot.cause != Cause::Step && slot.index == index,
            tuning,
        );
        for tone in tones {
            let note = tone.of(note);
            if let Some(voice) = sprout(source, &note, tuning, onset) {
                self.hold((index, Cause::Made), &note, on, voice, tuning);
            }
        }
    }

    /// `onset` に弾いた鍵から作った音 `tones` を鳴らす。高さは `bend` 倍。
    pub(crate) fn make_struck(
        &mut self,
        (index, tag): (usize, u64),
        bend: f64,
        tones: &[Tone],
        (source, tuning): (&Source, &Tuning),
        onset: Onset,
    ) {
        for tone in tones {
            let note = tone.of(&PLAYED);
            if let Some(mut voice) = sprout(source, &note, tuning, onset) {
                voice.bend(note.pitch, bend, tuning);
                self.hold((index, Cause::Made), &note, tag, voice, tuning);
            }
        }
    }

    /// アルペジエーターのステップの音 `tone` (鳴る長さは `length` tick) を鳴らす。離すのは [`end_step`](Self::end_step)。
    /// `id`・`tag`・`bend` は、もとのノートか鍵のもの (鍵のノートは [`NoteId::PLAYED`]、クリップの音の印とベンドは 0 と 1)。
    /// `onset` は [`make`](Self::make) と同じ。
    pub(crate) fn step(
        &mut self,
        (tone, length): (Tone, u64),
        (id, tag, bend): (NoteId, u64, f64),
        (source, tuning): (&Source, &Tuning),
        onset: Onset,
    ) {
        let note = tone.of(&PlannedNote {
            id,
            end: length,
            ..PLAYED
        });
        if let Some(mut voice) = sprout(source, &note, tuning, onset) {
            voice.bend(note.pitch, bend, tuning);
            self.hold((STEP, Cause::Step), &note, tag, voice, tuning);
            self.stepping = true;
        }
    }

    /// ステップの音を離す。
    pub(crate) fn end_step(&mut self, tuning: &Tuning) {
        if std::mem::take(&mut self.stepping) {
            self.unmake(|slot| slot.cause == Cause::Step, tuning);
        }
    }

    /// 弾いた音のステップのうち、`whose` のものを離す。
    pub(crate) fn drop_step(&mut self, whose: Group, tuning: &Tuning) {
        self.unmake(
            |slot| slot.cause == Cause::Step && whose.has(slot.on),
            tuning,
        );
    }

    /// 最後に合わせたクリップ。
    pub(crate) const fn clip(&self) -> Option<ClipId> {
        self.clip
    }

    /// `count` 個の音を、多すぎて鳴らさなかった。
    pub(crate) const fn refuse(&mut self, count: usize) {
        self.census.rejected += count as u64;
    }

    /// 押さえている発音のうち、`whose` に当てはまるものを離す。
    fn unmake(&mut self, mut whose: impl FnMut(&Slot) -> bool, tuning: &Tuning) {
        let mut at = self.held.head;
        while let Some(slot) = self.slots.get(usize::from(at)) {
            let this = at;
            at = slot.next;
            self.work += 1;
            if whose(slot) {
                self.release(this, tuning);
            }
        }
    }

    /// 曲のテンポが途中で変わった。押さえているオーディオクリップの音を、新しいテンポで続ける。`position` は、クリップの頭からの拍。
    pub(crate) fn keep_time(&mut self, position: f64, tuning: &Tuning) {
        let mut at = self.held.head;
        while let Some(slot) = self.slots.get_mut(usize::from(at)) {
            at = slot.next;
            if let Some(Voice::Reel(reel)) = slot.voice.as_mut() {
                reel.keep_time(position - Beats::from_ticks(slot.on).to_f64(), tuning);
            }
        }
    }

    /// 弾いた音のうち、`whose` のものの高さを変える (離したあとの余韻も)。
    pub(crate) fn bend(&mut self, whose: Group, bend: f64, tuning: &Tuning) {
        for slot in &mut self.slots {
            if let Some(voice) = slot.voice.as_mut() {
                if whose.has(slot.on) {
                    voice.bend(slot.pitch, bend, tuning);
                }
            }
        }
    }

    /// 弾いた音のうち、`whose` のもので、離したあとも鳴り続けているもの (サンプラーのワンショット) を止める。
    pub(crate) fn stop(&mut self, whose: Group, tuning: &Tuning) {
        let mut at = self.released.head;
        while let Some(slot) = self.slots.get_mut(usize::from(at)) {
            at = slot.next;
            if let Some(voice) = slot.voice.as_mut() {
                if whose.has(slot.on) {
                    voice.stop(tuning);
                }
            }
        }
    }

    /// `voice` を、添字 `index` のノート `note` を押さえている発音として置く。
    #[expect(
        clippy::inline_always,
        reason = "発音は大きいので、作ったものを置き場まで値で渡すと、そのたびに丸ごと写す (短いノートの洪水で、手間の 2 割)"
    )]
    #[inline(always)]
    fn hold(
        &mut self,
        (index, cause): (usize, Cause),
        note: &PlannedNote,
        on: u64,
        voice: Voice,
        tuning: &Tuning,
    ) {
        if cause == Cause::Note {
            self.release_holder(index, tuning);
        }
        if let Some(place) = self.allocate(tuning) {
            self.put(place, (index, cause), note, on, voice);
        }
    }

    /// 同じノートを押さえたままなら (前の回でも)、先に離す。
    fn release_holder(&mut self, index: usize, tuning: &Tuning) {
        if let Some(holder) = self.holder.get(index).copied() {
            self.release(holder, tuning);
        }
    }

    /// `voice` を、空いている置き場 `place` に置く。
    #[expect(
        clippy::inline_always,
        reason = "発音は大きいので、作ったものを置き場まで値で渡すと、そのたびに丸ごと写す (短いノートの洪水で、手間の 2 割)"
    )]
    #[inline(always)]
    fn put(
        &mut self,
        place: u8,
        (index, cause): (usize, Cause),
        note: &PlannedNote,
        on: u64,
        voice: Voice,
    ) {
        let Some(slot) = self.slots.get_mut(usize::from(place)) else {
            return;
        };
        slot.fresh = !voice.has_begun();
        self.choking |= voice.pad().is_some();
        slot.voice = Some(voice);
        slot.held = true;
        slot.index = index;
        slot.note = Some(note.id);
        slot.pitch = note.pitch;
        slot.velocity = note.velocity;
        slot.cause = cause;
        slot.on = on;
        match cause {
            Cause::Note => {
                if let Some(holder) = self.holder.get_mut(index) {
                    *holder = place;
                }
            }
            Cause::Made => self.made.set(index, true),
            Cause::Step => {}
        }
        self.held.push(&mut self.slots, place);
        self.voiced |= bit(place);
        self.census.started += 1;
    }

    /// 添字 `index` のノート `note` (クリップ全体) を、オーディオクリップの発音で、頭から `age` フレームめのところから鳴らす。
    /// 発音はトラックに 1 つ: まだ鳴っていれば、それが替わる ([`super::reel`] の「交代」)。
    fn enter(
        &mut self,
        index: usize,
        note: &PlannedNote,
        on: u64,
        (patch, age, spare): (&Patch, u64, f64),
        tuning: &Tuning,
    ) {
        self.release_holder(index, tuning);
        let (place, mut reel) = if let Some(reel) = self.reel.take() {
            let Some(place) = self.allocate(tuning) else {
                self.reel = Some(reel);
                return;
            };
            (place, reel)
        } else {
            let sounding = self.slots.iter_mut().zip(0u8..).find_map(|(slot, place)| {
                let voice = slot
                    .voice
                    .take_if(|voice| matches!(voice, Voice::Reel(_)))?;
                Some((place, slot.held, voice))
            });
            let Some((place, held, Voice::Reel(reel))) = sounding else {
                return;
            };
            self.vacate(place, held);
            (place, reel)
        };
        reel.turn_to(patch, (age, spare), tuning);
        self.put(place, (index, Cause::Note), note, on, Voice::Reel(reel));
    }

    /// 鳴り終わったオーディオクリップの発音を、次のためにしまう。音は手放す。
    fn put_away(&mut self, voice: Option<Voice>) {
        if let Some(Voice::Reel(mut reel)) = voice {
            *reel = Reel::default();
            self.reel = Some(reel);
        }
    }

    /// 計画が替わった。押さえている発音を、新しい計画 (`clip` は、このトラックで鳴らしているクリップ) に合わせる。
    /// `position` は、次に書くフレームの頭の拍 (tick)。
    ///
    /// 押さえている発音のノートが、同じクリップに (ID で) まだあり、`position` で鳴っているはずなら、鳴らし続ける
    /// (高さや長さが変わっていれば、進み方を合わせる)。そうでなければ (クリップを止めた・替えた、ノートを消した、
    /// ノートが再生位置の外へ動いた)、離す。発音し直すことはない: 動かしたノートがもう一度鳴るのは、
    /// 発音の拍が再生位置を通ったとき。
    ///
    /// `paced` は、クリップの頭からの tick の、そこのテンポ。曲のテンポが前の計画と同じなら `None`: ループを折り返したあとでは、曲の
    /// 位置から引き直すと、鳴り始めたところとは別のテンポになる。
    ///
    /// 返すのは、`clip` に入ったところか (前に合わせたときは、止まっていたか、別のクリップを鳴らしていた)。
    /// そのとき、呼ぶ側が、鳴っている途中のノートを途中から鳴らす ([`resume`](Self::resume))。
    pub(crate) fn reconcile(
        &mut self,
        clip: Option<&ClipPlan>,
        position: u64,
        tuning: &Tuning,
        paced: impl Fn(u64) -> Option<Paced>,
    ) -> bool {
        let same = clip.filter(|clip| Some(clip.id()) == self.clip);
        let base = same.map_or(0, |clip| clip.first_base(position));
        // 添字は計画ごとに変わるので、押さえているノートの表を、いちど消してから書き直す。
        let mut at = self.held.head;
        while let Some(slot) = self.slots.get(usize::from(at)) {
            at = slot.next;
            if let Some(holder) = self.holder.get_mut(slot.index) {
                *holder = NONE;
            }
        }
        let mut at = self.held.head;
        while let Some(slot) = self.slots.get_mut(usize::from(at)) {
            let (this, next) = (at, slot.next);
            at = next;
            self.work += 1;
            let found = same.and_then(|clip| {
                let id = slot.note?;
                // たいていは、同じ添字にいる。いなければ、ID で引く。
                let index = match clip.note(slot.index) {
                    Some(note) if note.id == id => slot.index,
                    Some(_) | None => clip.follow(id)?,
                };
                let note = clip.note(index)?;
                clip.is_sounding(note, position).then_some((index, *note))
            });
            let holder = found.and_then(|(index, _)| self.holder.get_mut(index));
            match (found, holder) {
                // ステップの音は、ノートではなく、鳴る長さで離れる。
                _ if slot.cause == Cause::Step && same.is_some() => {}
                // 作った音は、鳴り始めたときのまま。もとのノートについていく。
                (Some((index, note)), _) if slot.cause == Cause::Made => {
                    self.made.set(index, true);
                    slot.index = index;
                    slot.note = Some(note.id);
                    slot.on = base.saturating_add(note.start);
                }
                (Some((index, note)), Some(holder))
                    if *holder == NONE && same.is_some_and(|clip| slot.follows(clip)) =>
                {
                    *holder = this;
                    slot.index = index;
                    // 置いたノートなら、ここから文書の ID (音は、鳴り始めたときのまま)。
                    slot.note = Some(note.id);
                    // ノートが動いていれば、消音も動いた先の拍から数える。
                    slot.on = base.saturating_add(note.start);
                    slot.pitch = note.pitch;
                    if let Some(voice) = slot.voice.as_mut() {
                        voice.retune(&note, tuning, paced(slot.on));
                    }
                    if let (Some(Voice::Reel(reel)), Some(patch)) =
                        (slot.voice.as_mut(), same.and_then(ClipPlan::patch))
                    {
                        // クリップの頭からの拍 (`slot.on` は、この周の頭)。
                        let since = Beats::from_ticks(position.saturating_sub(slot.on));
                        reel.recut(patch, since.to_f64(), tuning);
                    }
                }
                _ => self.release(this, tuning),
            }
        }
        if same.is_none() && self.clip.is_some() {
            self.stop_released(tuning);
        }
        self.clip = clip.map(ClipPlan::id);
        // 音が届いたばかりか、別の音に替わったオーディオクリップには、いま入る (鳴っている周の発音は、いつも 1 つある)。
        let silent = |clip: &ClipPlan| clip.patch().is_some() && self.held.head == NONE;
        clip.is_some_and(|clip| same.is_none() || silent(clip))
    }

    /// 横に並べて鳴らす発音 (アナログ) の、次の `out` の長さだけのフレームを足す。順は [`render`](Self::render) と同じで、
    /// 鳴り終わった置き場は、そちらが空ける。返すものも同じ。
    fn sing(&mut self, out: &mut Bus<'_>) -> usize {
        // ほかの音源のトラックでは、鳴っているものを 1 度ずつ見るだけ。
        let marked = |bits: u64| (0..64_usize).filter(move |index| bits >> index & 1 == 1);
        let held = marked(self.voiced).any(|index: usize| {
            let voice = self.slots.get(index).and_then(|own| own.voice.as_ref());
            voice.is_some_and(Voice::is_analog)
        });
        let tail = marked(self.fading).any(|index: usize| {
            let voice = self.tails.get(index).and_then(|own| own.as_ref());
            voice.is_some_and(|(own, _)| own.is_analog())
        });
        if !held && !tail {
            return 0;
        }
        let held = self.slots.iter_mut().filter_map(|own| own.voice.as_mut());
        let tails = self.tails.iter_mut().flatten();
        let held = held.filter_map(|own| Some((own.analog()?, None)));
        let tails = tails.filter_map(|(own, fade)| Some((own.analog()?, Some(fade))));
        choir(
            held.chain(tails),
            out.moves.and_then(Moves::analog),
            out.mono,
        )
    }

    /// 鳴っている発音の、次の `out` の長さだけのフレームを、置き場の番号の順に `out` に足す (押さえている発音と余韻が先、
    /// 横取りされて消えていく発音が後)。鳴り終わった置き場は空ける。
    /// 返すのは、音を足したフレーム数 (最後の発音が鳴り終わるまで。まだ鳴っていれば `out` の長さ)。
    pub(crate) fn render(&mut self, out: &mut Bus<'_>) -> usize {
        let mut lived = self.sing(out);
        let mut bits = self.voiced;
        while bits != 0 {
            let Ok(index) = u8::try_from(bits.trailing_zeros()) else {
                break;
            };
            bits &= bits - 1;
            self.work += 1;
            let Some(slot) = self.slots.get_mut(usize::from(index)) else {
                continue;
            };
            let mut ended = false;
            if let Some(voice) = slot.voice.as_mut() {
                lived = lived.max(voice.render(out));
                self.work += voice.fading();
                ended = voice.done();
                slot.fresh &= out.is_empty();
            }
            if ended {
                self.finish(index);
            }
        }
        let mut bits = self.fading;
        while bits != 0 {
            let Ok(index) = u8::try_from(bits.trailing_zeros()) else {
                break;
            };
            bits &= bits - 1;
            self.work += 1;
            let Some(tail) = self.tails.get_mut(usize::from(index)) else {
                continue;
            };
            if let Some((voice, fade)) = tail.as_mut() {
                lived = lived.max(voice.render_fading(fade, out));
                if fade.is_over() || voice.done() {
                    *tail = None;
                    self.fading &= !bit(index);
                }
            }
        }
        lived
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{SampleRate, Session};

    use super::{ClipPlan, Paced, Pool, Source, Tuning};

    /// 消音は、同じ拍で発音したものだけを離す: 前の起動や、前の回の消音があとから来ても、新しい発音は鳴り続ける。
    /// いまのエンジンの呼ぶ順では起きないが、発音の見分け方の決まりなので、ここで確かめる。
    #[test]
    fn an_old_note_off_never_releases_a_newer_voice_of_the_same_note() {
        let session = Session::demo();
        let clip = session.project().tracks[0].clips[0].as_ref().expect("clip");
        let clip = ClipPlan::new(clip, 1);
        let note = *clip.note(0).expect("note");
        let tuning = Tuning::new(SampleRate::new(48_000).expect("rate"));
        let again = clip.length + note.start;
        let playing = || {
            let mut pool = Pool::new();
            pool.reconcile(Some(&clip), 0, &tuning, |_| None);
            pool.note_on(
                0,
                &note,
                (note.start, 0.0, Paced::NOW),
                &Source::Saw,
                &tuning,
            );
            pool.note_on(0, &note, (again, 0.0, Paced::NOW), &Source::Saw, &tuning);
            assert_eq!(pool.held().count(), 1);
            pool
        };

        let mut pool = playing();
        pool.note_off(0, note.start, &tuning);
        assert_eq!(pool.held().count(), 1, "前の回の消音");
        pool.note_off(0, again, &tuning);
        assert_eq!(pool.held().count(), 0);

        let mut pool = playing();
        let (first, last) = ((note.end, 0), (note.end, 0));
        let own = crate::scheduler::Offs::Long { first, last };
        assert_eq!(pool.note_offs(&clip, 0, &own, &tuning), 0);
        assert_eq!(pool.held().count(), 1, "前の回の、まとめた消音");
        assert_eq!(pool.note_offs(&clip, clip.length, &own, &tuning), 1);
        assert_eq!(pool.held().count(), 0);
    }
}
