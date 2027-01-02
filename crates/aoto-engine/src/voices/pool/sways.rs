//! 発音プールが、発音 1 つずつの揺れ ([`crate::voices::sway`]) を持つところ。
//!
//! 揺れは、発音そのものの中には入れない: 揺れないノートの発音と横取りが、揺れのぶんだけ大きなものを写すことになる。発音と同じ番号の
//! 置き場に置き、揺れているかどうかを旗で持つ。

use super::{bit, Pool};
use crate::voices::source::Onset;
use crate::voices::sway::{Birth, Sway, Sweep, Tide};
use crate::voices::VOICES_PER_TRACK;

/// 発音ごとの揺れ ([`crate::voices::sway`]) の置き場。前半が鳴っている発音、後半が消えていく発音のもの。
#[derive(Debug)]
pub(super) struct Sways {
    list: Vec<Sway>,
    /// 揺れている発音と、計画かテンポが替わったので確かめ直すもの (鳴っている発音、消えていく発音) の旗。
    live: [u64; 2],
    stale: [u64; 2],
    /// このプールが書いたフレーム数。
    pub(super) now: i64,
    /// いまのテンポで、1 フレームに進む拍。
    pace: f64,
}

/// 発音 1 つの揺れの置き場。揺れていなければ、空。
pub(super) struct Seat<'a>(Option<&'a mut Sway>);

impl<'a> Seat<'a> {
    pub(super) fn sweep(
        self,
        tide: Option<Tide<'a>>,
        birth: &Birth,
        now: i64,
    ) -> Option<Sweep<'a>> {
        let (own, tide) = self.0.zip(tide)?;
        Some(Sweep::new(own, tide.swings, birth.head(now, tide.pace)))
    }
}

impl Sways {
    pub(super) fn new() -> Self {
        Self {
            list: vec![Sway::IDLE; 2 * VOICES_PER_TRACK],
            live: [0; 2],
            stale: [0; 2],
            now: 0,
            pace: 0.0,
        }
    }

    const fn unsettle(&mut self) {
        self.stale = self.live;
    }

    pub(super) const fn pass(&mut self, frames: usize) {
        self.now = self.now.saturating_add_unsigned(frames as u64);
    }

    pub(super) fn birth(&self, onset: Onset) -> Birth {
        Birth::of(self.now, self.pace, (onset.age.unwrap_or(0), onset.gone))
    }

    /// 置き場 `index` に、新しい発音が入った。
    pub(super) const fn forget(&mut self, index: u8) {
        let [live, _] = &mut self.live;
        *live &= !bit(index);
    }

    /// 置き場 `from` の発音が、消えていく発音の置き場 `to` へ移った。
    pub(super) fn hand_down(&mut self, from: u8, to: u8) {
        for flags in [&mut self.live, &mut self.stale] {
            let [held, tails] = flags;
            *tails = *tails & !bit(to) | u64::from(*held >> from & 1 == 1) << to;
        }
        let (held, tails) = self.list.split_at_mut(VOICES_PER_TRACK);
        let places = held
            .get(usize::from(from))
            .zip(tails.get_mut(usize::from(to)));
        if let (Some((own, place)), [_, tails]) = (places, self.live) {
            if tails & bit(to) != 0 {
                *place = *own;
            }
        }
    }

    /// 鳴っている発音の置き場と、消えていく発音の置き場。
    pub(super) fn split<'a>(
        &'a mut self,
        tide: Option<Tide<'a>>,
    ) -> (
        impl Iterator<Item = Seat<'a>>,
        impl Iterator<Item = Seat<'a>>,
    ) {
        let live = self.live.map(|own| tide.map_or(0, |_| own));
        let (held, tails) = self.list.split_at_mut(VOICES_PER_TRACK);
        let seats = |list: &'a mut [Sway], live: u64| {
            let places = list.iter_mut().enumerate();
            places.map(move |(at, own)| Seat((live >> at & 1 == 1).then_some(own)))
        };
        let [mine, theirs] = live;
        (seats(held, mine), seats(tails, theirs))
    }

    /// `side` (0 が鳴っている発音、1 が消えていく発音) の、置き場 `index` の発音の揺れ。
    pub(super) fn of<'a>(
        &'a mut self,
        side: usize,
        index: u8,
        tide: Option<Tide<'a>>,
        birth: &Birth,
        now: i64,
    ) -> Option<Sweep<'a>> {
        let live = self.live.get(side).is_some_and(|own| own & bit(index) != 0);
        let own = self
            .list
            .get_mut(side * VOICES_PER_TRACK + usize::from(index));
        Seat(own.filter(|_| live)).sweep(tide, birth, now)
    }

    /// 発音 1 つの揺れを、`tide` に合わせる。`fresh` は、まだ 1 フレームも書いていないか。
    fn ready(&mut self, (side, index): (usize, u8), tide: Tide<'_>, birth: &Birth, fresh: bool) {
        let (Some(live), Some(stale), Some(own)) = (
            self.live.get_mut(side),
            self.stale.get_mut(side),
            self.list
                .get_mut(side * VOICES_PER_TRACK + usize::from(index)),
        ) else {
            return;
        };
        let (swings, head) = (tide.swings, birth.head(self.now, tide.pace));
        if *live & bit(index) == 0 {
            if swings.is_still() {
                return;
            }
            if fresh {
                own.begin(swings, &head);
            } else {
                own.rest(swings, &head);
                own.meet(swings, &head);
            }
        } else if *stale & bit(index) != 0 {
            if fresh {
                own.begin(swings, &head);
            } else {
                own.meet(swings, &head);
            }
        }
        *live |= bit(index);
        *stale &= !bit(index);
        if swings.is_still() && own.is_over(&head) {
            *live &= !bit(index);
        }
    }
}

impl Pool {
    /// 1 フレームに進む拍が `pace` になった。鳴っている発音の頭から、いままでに進んだ拍は変わらない。
    pub(super) fn keep_pace(&mut self, pace: f64) {
        let before = self.sways.pace;
        if before.to_bits() == pace.to_bits() {
            return;
        }
        let now = self.sways.now;
        for slot in self.slots.iter_mut().filter(|own| own.voice.is_some()) {
            slot.birth.retime(now, (before, pace));
        }
        for (_, _, birth) in self.tails.iter_mut().flatten() {
            birth.retime(now, (before, pace));
        }
        self.sways.pace = pace;
        self.sways.unsettle();
    }

    /// 計画が替わった: ノートの LFO も、替わっているかもしれない。
    pub(crate) const fn unsettle(&mut self) {
        self.sways.unsettle();
    }

    /// 発音のどれかが、`tide` で揺れるか (これから鳴り始めるものも、消した LFO の揺れを戻している途中のものも)。
    pub(crate) fn sways_with(&self, tide: Option<Tide<'_>>) -> bool {
        let [held, tails] = self.sways.live;
        let left = held & self.voiced | tails & self.fading != 0;
        tide.is_some_and(|own| left || !own.swings.is_still())
    }

    /// 次に書くフレームの前に、発音ごとの揺れをそろえる。
    pub(super) fn ready(&mut self, tide: Option<Tide<'_>>) {
        let Some(tide) = tide else {
            return;
        };
        self.keep_pace(tide.pace);
        if !self.sways_with(Some(tide)) {
            return;
        }
        for (index, slot) in (0..).zip(&self.slots) {
            if slot.voice.is_some() {
                self.sways.ready((0, index), tide, &slot.birth, slot.fresh);
            }
        }
        for (index, tail) in (0..).zip(&self.tails) {
            if let Some((_, _, birth)) = tail {
                self.sways.ready((1, index), tide, birth, false);
            }
        }
    }
}
