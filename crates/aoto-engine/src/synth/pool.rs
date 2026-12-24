//! 固定容量の発音プール。

use super::event::EventQueue;
use super::{NoteKey, NoteOn, Voice};

/// [`VoicePool::process`] が受け取るイベント。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SynthEvent {
    NoteOn {
        key: NoteKey,
        note: NoteOn,
    },
    NoteOff {
        key: NoteKey,
    },
    /// 押さえているノートをすべて離す (余韻は鳴る)。
    AllNotesOff,
    /// 設定の変更。`id` の意味は呼ぶ側が決める。
    Param {
        id: u32,
        value: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotState {
    Free,
    /// 押さえている。
    Held,
    /// 離した (余韻)。
    Released,
}

#[derive(Debug)]
struct Slot<V> {
    voice: V,
    state: SlotState,
    key: NoteKey,
    /// 発音した順番と、離した順番 ([`VoicePool::order`] の値)。
    started: u64,
    released: u64,
}

/// 発音を `capacity` 個まで同時に鳴らすプール。確保するのは [`VoicePool::new`] だけ。
///
/// 1 フレームの手間は、鳴っている発音の数に比例する (クリップのノート数にはよらない)。
///
/// # 発音の割り当て
///
/// 1. 同じ [`NoteKey`] を押さえたままなら、先にそれを離す (余韻に回る)。
/// 2. 空いている発音のうち、番号のいちばん小さいものを使う。
/// 3. 空きがなければ横取りする ([`VoicePool::steals`] が 1 増える)。余韻に入っている発音のうち、
///    いちばん先に離したもの。余韻のものがなければ、いちばん先に発音したもの。
///
/// 横取りされた発音はその場で止まり、新しいノートを先頭から鳴らす。
/// どれを選ぶかは発音と消音の順番だけで決まる (音量や時刻の小数を比べない) ので、ブロックの切り方によらない。
#[derive(Debug)]
pub struct VoicePool<V> {
    slots: Vec<Slot<V>>,
    /// 鳴っている発音の番号。小さい順に並べておく (足し合わせる順番をいつも同じにするため)。
    active: Vec<usize>,
    /// 発音と消音のたびに 1 増える。
    order: u64,
    steals: u64,
    last_pitch: Option<f64>,
}

impl<V: Voice> VoicePool<V> {
    /// `capacity` 個の発音を `make` で作る。
    pub fn new(capacity: usize, mut make: impl FnMut() -> V) -> Self {
        let free = NoteKey { channel: 0, id: 0 };
        Self {
            slots: (0..capacity)
                .map(|_| Slot {
                    voice: make(),
                    state: SlotState::Free,
                    key: free,
                    started: 0,
                    released: 0,
                })
                .collect(),
            active: Vec::with_capacity(capacity),
            order: 0,
            steals: 0,
            last_pitch: None,
        }
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// 鳴っている発音の数 (余韻を含む)。容量を超えない。
    #[must_use]
    pub fn active_voices(&self) -> usize {
        self.active
            .iter()
            .filter(|index| {
                self.slots
                    .get(**index)
                    .is_some_and(|slot| slot.voice.is_active())
            })
            .count()
    }

    /// 横取りした回数 (診断用)。容量が足りているかの目安になる。
    #[must_use]
    pub fn steals(&self) -> u64 {
        self.steals
    }

    /// 鳴り終わった発音を空きに戻す。
    fn sweep(&mut self) {
        let slots = &mut self.slots;
        self.active.retain(|index| {
            let Some(slot) = slots.get_mut(*index) else {
                return false;
            };
            if !slot.voice.is_active() {
                slot.state = SlotState::Free;
            }
            slot.state != SlotState::Free
        });
    }

    fn next_order(&mut self) -> u64 {
        self.order += 1;
        self.order
    }

    /// 使う発音の番号を決める。横取りなら `true` もつける。
    fn allocate(&self) -> Option<(usize, bool)> {
        if let Some(free) = self
            .slots
            .iter()
            .position(|slot| slot.state == SlotState::Free)
        {
            return Some((free, false));
        }
        let oldest = |state: SlotState| {
            self.slots
                .iter()
                .enumerate()
                .filter(move |(_, slot)| slot.state == state)
        };
        oldest(SlotState::Released)
            .min_by_key(|(_, slot)| slot.released)
            .or_else(|| oldest(SlotState::Held).min_by_key(|(_, slot)| slot.started))
            .map(|(index, _)| (index, true))
    }

    /// ノートを鳴らし始める。容量が 0 のプールでは何もしない。
    pub fn note_on(&mut self, key: NoteKey, note: &NoteOn) {
        self.sweep();
        self.note_off(key);
        let Some((index, stolen)) = self.allocate() else {
            return;
        };
        let started = self.next_order();
        let previous_pitch = self.last_pitch.replace(note.pitch);
        let Some(slot) = self.slots.get_mut(index) else {
            return;
        };
        slot.voice.note_on(note, previous_pitch);
        slot.state = SlotState::Held;
        slot.key = key;
        slot.started = started;
        if stolen {
            self.steals += 1;
        } else {
            let at = self.active.partition_point(|other| *other < index);
            self.active.insert(at, index);
        }
    }

    /// ノートを離す。押さえていない (もう離した、横取りされた) なら何もしない。
    pub fn note_off(&mut self, key: NoteKey) {
        let released = self.next_order();
        for slot in &mut self.slots {
            if slot.state == SlotState::Held && slot.key == key {
                slot.state = SlotState::Released;
                slot.released = released;
                slot.voice.note_off();
            }
        }
    }

    /// 押さえているノートをすべて離す (余韻は鳴る)。
    pub fn all_notes_off(&mut self) {
        let released = self.next_order();
        for slot in &mut self.slots {
            if slot.state == SlotState::Held {
                slot.state = SlotState::Released;
                slot.released = released;
                slot.voice.note_off();
            }
        }
    }

    /// 余韻も含めて、すべての発音をその場で止める (再生を止めたときなど)。横取りの回数は残る。
    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.state = SlotState::Free;
        }
        self.active.clear();
        self.last_pitch = None;
    }

    /// 鳴っている発音の次の `out.len()` フレームを `out` に足す。
    pub fn render(&mut self, params: &V::Params, out: &mut [f64]) {
        for index in &self.active {
            let Some(slot) = self.slots.get_mut(*index) else {
                continue;
            };
            for sample in out.iter_mut() {
                if !slot.voice.is_active() {
                    break;
                }
                *sample += slot.voice.tick(params);
            }
        }
        self.sweep();
    }

    /// 待ち行列のイベントを反映しながら、次の `out.len()` フレームを `out` に足す。
    ///
    /// イベントはそのフレームちょうどで効く (ブロックをイベントの位置で区切って処理する)。
    /// [`SynthEvent::Param`] は `on_param` に渡すので、そこで `params` を書き換える。
    pub fn process(
        &mut self,
        queue: &mut EventQueue<SynthEvent>,
        params: &mut V::Params,
        out: &mut [f64],
        mut on_param: impl FnMut(&mut V::Params, u32, f64),
    ) {
        queue.process(out.len(), |range, events| {
            for scheduled in events {
                match scheduled.event {
                    SynthEvent::NoteOn { key, note } => self.note_on(key, &note),
                    SynthEvent::NoteOff { key } => self.note_off(key),
                    SynthEvent::AllNotesOff => self.all_notes_off(),
                    SynthEvent::Param { id, value } => on_param(params, id, value),
                }
            }
            if let Some(segment) = out.get_mut(range) {
                self.render(params, segment);
            }
        });
    }
}
