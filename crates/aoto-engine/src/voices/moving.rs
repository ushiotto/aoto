//! 音源の値のうち、鳴っているノートの音も変えるもの ([`Dials`]) を、エンベロープ・曲の線・LFO・つまみが動かす。
//!
//! 値はトラックに 1 つで、そのトラックのどの発音も (余韻も、弾いた音も)、同じフレームでは同じ値を聞く。つなぎも 1 つ: 発音は自分では
//! つながず、トラックがフレームごとに書いた値 ([`Moves`]) を読む。だから、発音がいくつあっても、値を動かす手間は変わらない。
//! 途中で始まったノートは、動いている途中の値から始まる。
//!
//! 音源はチェーンの頭にあるので、時計は遅らせずに読む。読み方とつなぎ方は、チェーンのデバイスの値と同じ ([`Cursor`]、[`Smoothed`])。
//!
//! 何も動いていなければ、何も書かない: 発音は、最後に聞いた値 (なければ、ノートを始めたときのつまみの値) のまま鳴る。

use std::ops::Range;

use aoto_core::{Automated, DeviceId, ParamId, ParamValue, SampleRate, Track};

use super::source::Source;
use crate::chain::Smoothed;
use crate::envelope::{glide, Cursor, Drive, Pace, Page, TrackLanes, RUN, SHORTEST};
use crate::lfo::TrackMods;
use crate::strip::step;

/// 音源 1 つの、動く値の数の上限。
pub(crate) const MAX_DIALS: usize = 3;

/// FM の動く値。[`Moves`] の中も、この順。
const OF_FM: [ParamId; MAX_DIALS] = [ParamId::FmRatio, ParamId::FmFine, ParamId::FmIndex];

/// 動く値 1 つの、つまみの値と、追う速さ。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dial {
    param: ParamId,
    stored: f32,
    pace: Pace,
}

/// 計画の中の、トラックの音源の動く値。動く値のない音源では空。
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Dials {
    device: Option<DeviceId>,
    own: Vec<Dial>,
    /// どれかを指す線か LFO があるか。
    driven: bool,
}

impl Dials {
    pub(crate) fn of(
        track: &Track,
        source: &Source,
        (lanes, mods): (&TrackLanes, &TrackMods),
        rate: SampleRate,
    ) -> Self {
        let params: &[ParamId] = match source {
            Source::Fm(_) => &OF_FM,
            _ => &[],
        };
        let Some(device) = track.source().filter(|_| !params.is_empty()) else {
            return Self::default();
        };
        let target = |param| Automated::DeviceParam {
            device: device.id,
            param,
        };
        let dial = |param: &ParamId| {
            Some(Dial {
                param: *param,
                stored: device.settings.get(*param).and_then(ParamValue::number)?,
                pace: Pace::of(target(*param), rate),
            })
        };
        let moves = |param: &ParamId| {
            let own = target(*param);
            lanes.targets().contains(&own) || mods.find(own).is_some()
        };
        Self {
            device: Some(device.id),
            own: params.iter().filter_map(dial).collect(),
            driven: params.iter().any(moves),
        }
    }
}

/// 動く値 1 つの、いまの値と、線を読むところ。
#[derive(Debug, Clone, Copy)]
struct Hand {
    param: ParamId,
    value: Smoothed,
    cursor: Cursor,
}

/// トラック 1 つの、音源の動く値の状態。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moving {
    device: Option<DeviceId>,
    hands: [Option<Hand>; MAX_DIALS],
    /// 鳴り始めているか。まだなら、次に書くフレームは、つなぎなしで、つまみか線の値から始まる。
    live: bool,
}

impl Moving {
    pub(crate) const FREE: Self = Self {
        device: None,
        hands: [None; MAX_DIALS],
        live: false,
    };

    /// 鳴り終わった。次に鳴るときは、そのときの値から始まる。
    pub(crate) const fn clear(&mut self) {
        self.live = false;
    }

    /// 計画が替わった: 動かされていない値は、`dials` のつまみへ向かう。`silent` (鳴っている発音がない) なら、すぐにその値になる。
    /// 同じ計画なら、何も変えない。
    pub(crate) fn settle(&mut self, dials: &Dials, silent: bool) {
        let device = dials.device.filter(|_| {
            let hands = self.hands.iter().flatten().map(|hand| hand.param);
            hands.eq(dials.own.iter().map(|dial| dial.param))
        });
        if device.is_none() || device != self.device {
            let mut own = dials.own.iter();
            self.device = dials.device;
            self.live = false;
            self.hands = std::array::from_fn(|_| {
                let (dial, device) = own.next().zip(dials.device)?;
                let param = dial.param;
                Some(Hand {
                    param,
                    value: Smoothed::at(dial.stored),
                    cursor: Cursor::new(Automated::DeviceParam { device, param }),
                })
            });
            return;
        }
        for (hand, dial) in self.hands.iter_mut().flatten().zip(&dials.own) {
            if !hand.cursor.is_driven() {
                let frames = if silent { 0 } else { dial.pace.ramp };
                hand.value.aim(dial.stored, frames);
            }
        }
    }

    /// ブロックの `len` フレームの値を `trails` に書く。動いているものがなければ、書かずに `None`。
    pub(crate) fn write<'a>(
        &mut self,
        dials: &Dials,
        drive: Option<&Drive<'_>>,
        trails: &'a mut Trails,
        len: usize,
    ) -> Option<Moves<'a>> {
        let mut fresh = !std::mem::replace(&mut self.live, true);
        if fresh {
            for (hand, dial) in self.hands.iter_mut().flatten().zip(&dials.own) {
                hand.value.snap(dial.stored);
                hand.cursor.reset();
            }
        }
        let drive = drive.filter(|_| dials.driven);
        let moves = |hand: &Hand| hand.cursor.is_driven() || hand.value.ramping();
        if dials.own.is_empty() || (drive.is_none() && !self.hands.iter().flatten().any(moves)) {
            return None;
        }
        let mut at = 0;
        while at < len {
            // まだ何も通していないフレームは、1 フレームだけ、つなぎなしで読む。
            let count = if fresh { 1 } else { (len - at).min(RUN) };
            let mut page = Page::blank();
            let together = drive.filter(|_| count >= SHORTEST);
            if let Some(drive) = together {
                page.open(drive, at, 0, count);
            }
            let hands = self.hands.iter_mut().flatten().zip(&dials.own);
            for ((hand, dial), trail) in hands.zip(&mut trails.0) {
                let trail = trail.get_mut(at..at + count).unwrap_or_default();
                let (value, cursor) = (&mut hand.value, &mut hand.cursor);
                if let Some(drive) = together {
                    let place = (drive, &mut page);
                    glide(value, cursor, place, dial.stored, Some(&dial.pace), trail);
                    continue;
                }
                for (index, place) in trail.iter_mut().enumerate() {
                    let from = (drive.copied(), at + index, 0);
                    step(value, cursor, from, (dial.stored, false, fresh), &dial.pace);
                    *place = value.current();
                }
            }
            at += count;
            fresh = false;
        }
        Some(trails.moves(len))
    }
}

/// 動く値の、ブロックのフレームごとの値を書くところ。
pub(crate) struct Trails([Vec<f64>; MAX_DIALS]);

impl Trails {
    /// `frames` フレームまでのブロックのための置き場。確保する。
    pub(crate) fn new(frames: usize) -> Self {
        Self(std::array::from_fn(|_| vec![0.0; frames]))
    }

    /// FM の値として読む: 高さの比に、細かいずれをかけておく。
    fn moves(&mut self, len: usize) -> Moves<'_> {
        let [ratio, fine, index] = &mut self.0;
        let mut last = (0.0_f64, 1.0);
        for (ratio, cents) in ratio.iter_mut().zip(fine.iter()).take(len) {
            if cents.to_bits() != last.0.to_bits() {
                last = (*cents, detune(*cents));
            }
            *ratio *= last.1;
        }
        Moves {
            ratio: ratio.get(..len).unwrap_or_default(),
            index: index.get(..len).unwrap_or_default(),
        }
    }
}

/// `cents` (100 で半音) のずれの、高さの比。
pub(super) fn detune(cents: f64) -> f64 {
    (cents / 1_200.0).exp2()
}

/// 動いている値の、フレームごとの値。発音が読む。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moves<'a> {
    /// FM の、変調する波の高さの比 (細かいずれも入っている)。
    pub(super) ratio: &'a [f64],
    /// FM の、変調の深さ。
    pub(super) index: &'a [f64],
}

impl Moves<'_> {
    pub(crate) fn part(self, range: Range<usize>) -> Self {
        Self {
            ratio: self.ratio.get(range.clone()).unwrap_or_default(),
            index: self.index.get(range).unwrap_or_default(),
        }
    }
}
