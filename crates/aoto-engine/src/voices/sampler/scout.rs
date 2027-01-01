//! 発音より先を見て、要る塊があるかを確かめる。

use std::collections::BTreeSet;

use super::super::kernel::Kernels;
use super::super::tape::{place_of, to_next, Pieces, Sound};
use super::{step_of, Cycle, Head, Patch, Sampler, Seam, ONE};
use crate::larder::Place;

/// いちどに頼む塊の数: いま読んでいるものと、その先。4 オクターブ上 (16 倍) で読んでも、0.1 秒より先まで。
const AHEAD: usize = 4;

/// 発音より先のところの、読む位置 ([`super::super::gate`])。
#[derive(Debug, Clone)]
pub(in crate::voices) struct Scout(pub(super) Head);

impl Scout {
    /// ここを読むのに要る塊が、すべてあるか。鳴り終わっていれば、何も要らない。
    pub(in crate::voices) fn is_there(&self, voice: &Sampler, tape: &Pieces<'_>) -> bool {
        let Head {
            at, wrapped, ended, ..
        } = self.0;
        if ended {
            return true;
        }
        let patch = &voice.patch;
        let has = |at: u64| tape.has(patch.in_file(at.cast_signed()) >> 32);
        has(at)
            && match patch.cycle {
                None
                | Some(Cycle {
                    seam: Seam::Dip, ..
                }) => true,
                Some(Cycle {
                    start,
                    end,
                    seam: Seam::Cross(fade),
                }) => end.saturating_sub(at) >= fade || has((at + start).saturating_sub(end)),
                // 折り返しの近くでは、補間が、ループの両端を読む。
                Some(Cycle {
                    start,
                    end,
                    seam: Seam::Exact,
                }) => {
                    let reach = voice.kernel.half() as u64 * ONE;
                    let near = end.saturating_sub(at) <= reach
                        || (wrapped && at.saturating_sub(start) <= reach);
                    !near || (has(start) && has(end - ONE))
                }
            }
    }

    /// いまの塊から先、読む順に [`AHEAD`] 個の塊を、`tape` に頼む。
    pub(in crate::voices) fn ask(&self, voice: &Sampler, tape: &Pieces<'_>) {
        self.onward(&voice.patch, AHEAD, |frame, due| tape.want(frame, due));
    }

    /// いまの塊から先、読む順に `count` 個の塊の、読み始めるファイルのフレームと、そこまでの出力のフレーム数。折り返すなら、つなぎに読む
    /// ところから。
    fn onward(&self, patch: &Patch, count: usize, mut each: impl FnMut(i64, u64)) {
        let Head {
            at, step, ended, ..
        } = self.0;
        if ended {
            return;
        }
        let (end, back) = match patch.cycle {
            Some(Cycle { start, end, seam }) => {
                let fade = if let Seam::Cross(fade) = seam {
                    fade
                } else {
                    0
                };
                (end, Some((start.saturating_sub(fade), fade)))
            }
            None => (patch.length, None),
        };
        let (mut place, mut far) = (at, 0);
        for _ in 0..count {
            let frame = patch.in_file(place.cast_signed()) >> 32;
            each(frame, far / step);
            let next = place.saturating_add(to_next(frame));
            (place, far) = match back {
                _ if next < end => (next, far.saturating_add(next - place)),
                // 重ねるところは、折り返しより手前で読み始める。
                Some((back, fade)) => {
                    let until = end.saturating_sub(place).saturating_sub(fade);
                    (back, far.saturating_add(until))
                }
                None => return,
            };
        }
    }

    /// ここから `frames` フレームのうち、塊がなくて鳴らせない数。
    pub(in crate::voices) fn missing(
        mut self,
        voice: &Sampler,
        tape: &Pieces<'_>,
        frames: usize,
    ) -> u64 {
        let mut missing = 0;
        for _ in 0..frames {
            missing += u64::from(!self.is_there(voice, tape));
            self.advance(voice);
        }
        missing
    }

    pub(in crate::voices) fn advance(&mut self, voice: &Sampler) {
        if !self.0.ended {
            self.0.advance(&voice.patch, voice.kernel);
        }
    }
}

impl Patch {
    /// クリップを、鳴り始めて `age` フレームめのところから鳴らすときに、頼んでいては間に合わない塊: そこで読む塊と次の塊、
    /// それと、ループの頭のもの。
    pub(crate) fn openings(&self, age: u64, places: &mut BTreeSet<Place>) {
        let Sound::Pieces(sound) = &self.sound else {
            return;
        };
        let (step, kernels) = (step_of(self.speed), Kernels::shared());
        let Some(kernel) = kernels.at(self.speed) else {
            return;
        };
        let far = u128::from(self.skip) + u128::from(step) * u128::from(age);
        let mut open = |far| {
            let scout = Scout(Head::at(self, kernel, step, far));
            scout.onward(self, 2, |frame, _| {
                let sound = *sound.key();
                let piece = place_of(frame);
                places.extend(piece.map(|piece| Place { sound, piece }));
            });
        };
        open(far);
        if let Some(Cycle { start, seam, .. }) = self.cycle {
            let fade = if let Seam::Cross(fade) = seam {
                fade
            } else {
                0
            };
            open(u128::from(start.saturating_sub(fade)));
        }
    }
}
