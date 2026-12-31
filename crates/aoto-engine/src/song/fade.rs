//! 配置の両端のフェードの大きさ ([`aoto_core::Fades`])。
//!
//! フレームの頭の拍だけで決まる。だから、ブロックの切り方にも、どこから鳴らし始めたかにもよらず、途中でテンポが変わっても、曲の同じところで
//! 同じ大きさになる。

use aoto_core::{Beats, Fades, SampleFrame};

use crate::timeline::Timeline;

/// フェードのある配置 1 つの、曲の上の範囲と、両端の長さ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Slope {
    start: Beats,
    end: Beats,
    fades: Fades,
}

impl Slope {
    /// フェードがなければ、ない: フェードのない配置は、大きさを計算しない。
    pub(crate) fn of(start: Beats, end: Beats, fades: Fades) -> Option<Self> {
        (!fades.is_none()).then_some(Self { start, end, fades })
    }

    /// 拍 `beat` での大きさ (0 から 1)。
    pub(crate) fn gain(&self, beat: Beats) -> f64 {
        let part = |far: Beats, over: Beats| {
            if far < over {
                far.ticks() as f64 / over.ticks() as f64
            } else {
                1.0
            }
        };
        let since = beat.checked_sub(self.start).unwrap_or(Beats::ZERO);
        let until = self.end.checked_sub(beat).unwrap_or(Beats::ZERO);
        // 2 つは重ならないので、どちらかはいつも 1。
        part(since, self.fades.rise) * part(until, self.fades.fall)
    }

    /// `from` から `to` まで、ずっといつもの大きさか。
    fn is_flat(&self, from: Beats, to: Beats) -> bool {
        from >= self.start.saturating_add(self.fades.rise)
            && to.saturating_add(self.fades.fall) <= self.end
    }
}

/// これから書くところの、曲の時計と、鳴らしている配置のフェード。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fading<'a> {
    pub(crate) clock: &'a Timeline,
    /// 次に書くフレーム。
    pub(crate) frame: SampleFrame,
    pub(crate) slope: Option<Slope>,
}

impl Fading<'_> {
    /// `frames` フレーム先。
    pub(crate) fn later(self, frames: usize) -> Self {
        Self {
            frame: self.frame.saturating_add(frames as u64),
            ..self
        }
    }

    pub(crate) fn beat(&self) -> Beats {
        self.clock.beats_at(self.frame)
    }

    pub(crate) fn beats(&self) -> impl Iterator<Item = Beats> + '_ {
        self.clock.beats_from(self.frame)
    }

    /// `frames` フレームのあいだ、ずっといつもの大きさか。
    pub(crate) fn is_flat(&self, frames: usize) -> bool {
        self.slope
            .is_none_or(|slope| slope.is_flat(self.beat(), self.later(frames).beat()))
    }
}
