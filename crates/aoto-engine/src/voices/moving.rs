//! 音源の値のうち、鳴っているノートの音も変えるもの ([`Dials`]) を、エンベロープ・曲の線・LFO・つまみが動かす。
//!
//! 値はトラックに 1 つで、そのトラックのどの発音も (余韻も、弾いた音も)、同じフレームでは同じ値を聞く。つなぎも 1 つ: 発音は自分では
//! つながず、トラックがフレームごとに書いた値 ([`Moves`]) を読む。だから、発音がいくつあっても、値を動かす手間は変わらない。
//! 途中で始まったノートは、動いている途中の値から始まる。
//!
//! 音源はチェーンの頭にあるので、時計は遅らせずに読む。読み方とつなぎ方は、チェーンのデバイスの値と同じ ([`Cursor`]、[`Smoothed`])。
//!
//! ノートの頭から始まる LFO だけは、別: 発音が、ここで書いた値に、自分の揺れを足して聞く ([`super::sway`])。そのあいだは、値が動いて
//! いなくても書く。
//!
//! 何も動いていなければ、何も書かない: 発音は、最後に聞いた値 (なければ、ノートを始めたときのつまみの値) のまま鳴る。

use std::ops::Range;

use aoto_core::{Automated, DeviceId, ParamId, ParamValue, SampleRate, Track};

use super::amp::BATCH;
use super::source::Source;
use super::sway::{Swell, Swings, Tide};
use crate::chain::Smoothed;
use crate::envelope::{glide, Cursor, Drive, Pace, Page, TrackLanes, RUN, SHORTEST};
use crate::lfo::TrackMods;
use crate::strip::step;

/// 音源 1 つの、動く値の数の上限。
pub(crate) const MAX_DIALS: usize = 3;

/// FM の動く値。[`Moves`] の中も、この順。
const OF_FM: [ParamId; MAX_DIALS] = [ParamId::FmRatio, ParamId::FmFine, ParamId::FmIndex];

/// ウェーブテーブルの動く値。[`Waving`] の中も、この順。
const OF_WAVETABLE: [ParamId; 2] = [ParamId::WtPosition, ParamId::WtWarp];

/// アナログシンセの動く値。[`Shaping`] の中も、この順。
const OF_ANALOG: [ParamId; MAX_DIALS] =
    [ParamId::AnWidth, ParamId::AnCutoffHz, ParamId::AnResonance];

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
    /// どれかを指す線か、トラックの時計で回る LFO があるか。
    driven: bool,
    /// ノートの頭から始まる LFO。動く値のない音源では `None`。
    swings: Option<Swings>,
}

impl Dials {
    /// 発音が聞く、ノートの頭から始まる LFO。`pace` は、いま 1 フレームに進む拍。
    pub(crate) fn tide(&self, pace: f64) -> Option<Tide<'_>> {
        let swings = self.swings.as_ref()?;
        Some(Tide { swings, pace })
    }

    pub(crate) fn of(
        track: &Track,
        source: &Source,
        (lanes, mods): (&TrackLanes, &TrackMods),
        rate: SampleRate,
    ) -> Self {
        let params: &[ParamId] = match source {
            Source::Fm(_) => &OF_FM,
            Source::Wavetable(_) => &OF_WAVETABLE,
            Source::Analog(_) => &OF_ANALOG,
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
            swings: Some(Swings::of(
                &track.lfos,
                params.iter().copied().map(target),
                rate,
            )),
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

    /// ブロックの `len` フレームの値を `trails` に書く。動いているものがなく、発音が自分で揺れてもいない (`swaying`) なら、書かずに `None`。
    pub(crate) fn write<'a>(
        &mut self,
        dials: &Dials,
        (drive, swaying): (Option<&Drive<'_>>, bool),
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
        let still = drive.is_none() && !self.hands.iter().flatten().any(moves);
        let first = dials.own.first()?.param;
        if still && !swaying {
            return None;
        }
        if still {
            for (hand, trail) in self.hands.iter().flatten().zip(&mut trails.0) {
                let trail = trail.get_mut(..len).unwrap_or_default();
                trail.fill(hand.value.current());
            }
            return Some(trails.moves(first, len));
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
        Some(trails.moves(first, len))
    }
}

/// 動く値の、ブロックのフレームごとの値を書くところ。うしろは、FM の、細かいずれまで掛けた比。
pub(crate) struct Trails([Vec<f64>; MAX_DIALS], Vec<f64>);

impl Trails {
    /// `frames` フレームまでのブロックのための置き場。確保する。
    pub(crate) fn new(frames: usize) -> Self {
        Self(
            std::array::from_fn(|_| vec![0.0; frames]),
            vec![0.0; frames],
        )
    }

    /// `first` から始まる値を持つ音源の値として読む。
    fn moves(&mut self, first: ParamId, len: usize) -> Moves<'_> {
        if first == ParamId::WtPosition {
            let [position, warp, _] = &self.0;
            return Moves::Wavetable(Waving {
                position: position.get(..len).unwrap_or_default(),
                warp: warp.get(..len).unwrap_or_default(),
            });
        }
        if first == ParamId::AnWidth {
            let [width, cutoff, resonance] = &self.0;
            return Moves::Analog(Shaping {
                width: width.get(..len).unwrap_or_default(),
                cutoff: cutoff.get(..len).unwrap_or_default(),
                resonance: resonance.get(..len).unwrap_or_default(),
            });
        }
        Moves::Fm(self.bending(len))
    }

    /// FM の値として読む: 高さの比に、細かいずれをかけておく。
    fn bending(&mut self, len: usize) -> Bending<'_> {
        let Self([plain, fine, index], bent) = self;
        let mut last = (0.0_f64, 1.0);
        let places = bent.iter_mut().zip(plain.iter()).zip(fine.iter());
        for ((bent, plain), cents) in places.take(len) {
            if cents.to_bits() != last.0.to_bits() {
                last = (*cents, detune(*cents));
            }
            *bent = *plain * last.1;
        }
        Bending {
            ratio: bent.get(..len).unwrap_or_default(),
            index: index.get(..len).unwrap_or_default(),
            plain: plain.get(..len).unwrap_or_default(),
            fine: fine.get(..len).unwrap_or_default(),
        }
    }
}

/// `cents` (100 で半音) のずれの、高さの比。
pub(super) fn detune(cents: f64) -> f64 {
    (cents / 1_200.0).exp2()
}

/// [`detune`] を、発音ごとに、フレームごとに求めるための多項式。つまみの範囲 (±100) での誤差は 1e-12 より小さい。分岐がないので、
/// まとめて計算できる。
#[inline]
fn slight(cents: f64) -> f64 {
    let x = cents * (std::f64::consts::LN_2 / 1_200.0);
    let rest = [1.0 / 120.0, 1.0 / 24.0, 1.0 / 6.0, 0.5, 1.0, 1.0];
    rest.into_iter().fold(1.0 / 720.0, |sum, own| sum * x + own)
}

/// 揺れた値を、発音 1 つのために書くところ。
pub(super) type Own = [[f64; BATCH]; MAX_DIALS];

/// 動いている値の、フレームごとの値。発音が読む。音源を替えた直後は、前の音源の発音がまだ鳴っているので、
/// どの音源の値かを区別する: 前の音源の発音は、最後に聞いた値のまま鳴る。
#[derive(Debug, Clone, Copy)]
pub(crate) enum Moves<'a> {
    Fm(Bending<'a>),
    Wavetable(Waving<'a>),
    Analog(Shaping<'a>),
}

impl<'a> Moves<'a> {
    pub(crate) fn part(self, range: Range<usize>) -> Self {
        match self {
            Self::Fm(own) => Self::Fm(own.part(range)),
            Self::Wavetable(own) => Self::Wavetable(own.part(range)),
            Self::Analog(own) => Self::Analog(own.part(range)),
        }
    }

    pub(super) const fn fm(self) -> Option<Bending<'a>> {
        match self {
            Self::Fm(own) => Some(own),
            Self::Wavetable(_) | Self::Analog(_) => None,
        }
    }

    pub(super) const fn wavetable(self) -> Option<Waving<'a>> {
        match self {
            Self::Wavetable(own) => Some(own),
            Self::Fm(_) | Self::Analog(_) => None,
        }
    }

    pub(super) const fn analog(self) -> Option<Shaping<'a>> {
        match self {
            Self::Analog(own) => Some(own),
            Self::Fm(_) | Self::Wavetable(_) => None,
        }
    }
}

/// アナログシンセの、フレームごとの値。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shaping<'a> {
    pub(super) width: &'a [f64],
    pub(super) cutoff: &'a [f64],
    pub(super) resonance: &'a [f64],
}

impl<'a> Shaping<'a> {
    /// 発音 1 つの揺れ `swell` を足す。[`BATCH`] フレームまで。
    pub(super) fn swung<'b>(self, swell: &Swell<'_>, own: &'b mut Own) -> Shaping<'b>
    where
        'a: 'b,
    {
        let count = self.width.len();
        let [width, cutoff, resonance] = own;
        swell.lean(0, self.width, width);
        swell.lean(1, self.cutoff, cutoff);
        swell.lean(2, self.resonance, resonance);
        Shaping {
            width: width.get(..count).unwrap_or_default(),
            cutoff: cutoff.get(..count).unwrap_or_default(),
            resonance: resonance.get(..count).unwrap_or_default(),
        }
    }

    pub(super) fn part(self, range: Range<usize>) -> Self {
        Self {
            width: self.width.get(range.clone()).unwrap_or_default(),
            cutoff: self.cutoff.get(range.clone()).unwrap_or_default(),
            resonance: self.resonance.get(range).unwrap_or_default(),
        }
    }
}

/// ウェーブテーブルの、フレームごとの値。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Waving<'a> {
    pub(super) position: &'a [f64],
    pub(super) warp: &'a [f64],
}

impl<'a> Waving<'a> {
    /// [`Shaping::swung`] と同じ。
    pub(super) fn swung<'b>(self, swell: &Swell<'_>, own: &'b mut Own) -> Waving<'b>
    where
        'a: 'b,
    {
        let count = self.position.len();
        let [position, warp, _] = own;
        swell.lean(0, self.position, position);
        swell.lean(1, self.warp, warp);
        Waving {
            position: position.get(..count).unwrap_or_default(),
            warp: warp.get(..count).unwrap_or_default(),
        }
    }

    pub(super) fn part(self, range: Range<usize>) -> Self {
        Self {
            position: self.position.get(range.clone()).unwrap_or_default(),
            warp: self.warp.get(range).unwrap_or_default(),
        }
    }
}

/// FM の、フレームごとの値。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bending<'a> {
    /// FM の、変調する波の高さの比 (細かいずれも入っている)。
    pub(super) ratio: &'a [f64],
    /// FM の、変調の深さ。
    pub(super) index: &'a [f64],
    /// `ratio` のもと: 細かいずれの入っていない比と、細かいずれ。
    pub(super) plain: &'a [f64],
    pub(super) fine: &'a [f64],
}

impl<'a> Bending<'a> {
    /// [`Shaping::swung`] と同じ。
    pub(super) fn swung<'b>(self, swell: &Swell<'_>, own: &'b mut Own) -> Bending<'b>
    where
        'a: 'b,
    {
        let count = self.index.len();
        let [ratio, fine, index] = own;
        swell.lean(2, self.index, index);
        // 揺れていないところは、トラックのどの発音とも同じ、ちょうどの比を聞く。
        let bent = swell.reach(0).max(swell.reach(1)).min(count);
        if bent > 0 {
            swell.lean(0, self.plain, ratio);
            swell.lean(1, self.fine, fine);
            for (ratio, fine) in ratio.iter_mut().zip(fine.iter()) {
                *ratio *= slight(*fine);
            }
        }
        for (own, heard) in ratio.iter_mut().zip(self.ratio).skip(bent) {
            *own = *heard;
        }
        Bending {
            ratio: ratio.get(..count).unwrap_or_default(),
            index: index.get(..count).unwrap_or_default(),
            ..self
        }
    }

    pub(super) fn part(self, range: Range<usize>) -> Self {
        Self {
            ratio: self.ratio.get(range.clone()).unwrap_or_default(),
            index: self.index.get(range.clone()).unwrap_or_default(),
            plain: self.plain.get(range.clone()).unwrap_or_default(),
            fine: self.fine.get(range).unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{Automation, Command, DeviceKind, Instrument, ParamId, Session};
    use aoto_pcm::Samples;

    use super::*;

    const RATE: SampleRate = SampleRate::clamped(48_000);

    fn session() -> Session {
        let mut own = Session::default();
        for command in [
            Command::TrackAdd { name: "a".into() },
            Command::tune(1, ParamId::Instrument, Instrument::Fm),
        ] {
            own.dispatch(&command).expect("fm");
        }
        own
    }

    fn dials(own: &Session) -> Dials {
        let track = &own.project().tracks[0];
        let source = Source::of(own.project(), track, &Samples::default(), RATE);
        let (lanes, mods) = (TrackLanes::default(), TrackMods::of(&track.lfos, RATE));
        Dials::of(track, &source, (&lanes, &mods), RATE)
    }

    fn index(moving: &mut Moving, dials: &Dials, frames: usize) -> Option<Vec<f64>> {
        let mut trails = Trails::new(512);
        let moves = moving.write(dials, (None, false), &mut trails, frames)?;
        Some(moves.fm().expect("fm").index.to_vec())
    }

    /// 表が「鳴っている音も動く」と言う音源の値は、どれも、ここにある。
    #[test]
    fn every_value_the_table_lets_move_is_here() {
        let own = DeviceKind::Instrument.params().iter().copied();
        let moves = own.filter(|own| own.descriptor().automation != Automation::Never);
        assert_eq!(
            moves.collect::<Vec<_>>(),
            [&OF_FM[..], &OF_WAVETABLE, &OF_ANALOG].concat()
        );
    }

    /// 発音ごとの細かいずれの多項式は、つまみの範囲のどこでも、定義と同じ。
    #[test]
    fn the_slight_detune_is_the_detune() {
        for step in -1_000..=1_000 {
            let cents = f64::from(step) / 10.0;
            let apart = slight(cents) / detune(cents) - 1.0;
            assert!(apart.abs() < 1e-12, "{cents}: {apart}");
        }
    }

    /// つまみは、書いてある時間をかけて、まっすぐ動く。着いたら、もう書かない。
    #[test]
    fn a_turned_knob_takes_its_time_and_then_rests() {
        let mut own = session();
        let mut moving = Moving::FREE;
        moving.settle(&dials(&own), true);
        assert_eq!(index(&mut moving, &dials(&own), 100), None);
        own.dispatch(&Command::tune(1, ParamId::FmIndex, 26.0))
            .expect("index");
        let turned = dials(&own);
        moving.settle(&turned, false);
        // 2 から 26 へ、240 フレームで。
        let told: Vec<f64> = (1..=300)
            .map(|at| 2.0 + 0.1 * f64::from(at.min(240)))
            .collect();
        let heard = index(&mut moving, &turned, 300).expect("moving");
        assert!(heard
            .iter()
            .zip(&told)
            .all(|(own, told)| (own - told).abs() < 1e-9));
        assert_eq!(heard[239].to_bits(), 26.0_f64.to_bits());
        assert_eq!(index(&mut moving, &turned, 100), None);
    }

    /// 鳴っているものがなければ、つまみの値へは、すぐに着く。同じ計画がもう 1 度来ても、つなぎは早まらない。
    #[test]
    fn a_silent_track_arrives_at_once_but_an_equal_plan_hurries_nothing() {
        let mut own = session();
        let before = dials(&own);
        own.dispatch(&Command::tune(1, ParamId::FmIndex, 26.0))
            .expect("index");
        let turned = dials(&own);
        let begun = || {
            let mut moving = Moving::FREE;
            moving.settle(&before, true);
            index(&mut moving, &before, 10);
            moving
        };
        let mut silent = begun();
        silent.settle(&turned, true);
        assert_eq!(index(&mut silent, &turned, 10), None);
        let mut sounding = begun();
        sounding.settle(&turned, false);
        let mut again = sounding;
        again.settle(&turned, true);
        assert_eq!(
            index(&mut again, &turned, 300),
            index(&mut sounding, &turned, 300)
        );
    }
}
