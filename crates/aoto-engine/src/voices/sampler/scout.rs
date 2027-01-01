//! 発音より先を見て、要る塊があるかを確かめる。

use super::super::tape::Pieces;
use super::{Cycle, Head, Sampler, Seam, ONE};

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

    pub(in crate::voices) fn advance(&mut self, voice: &Sampler) {
        if !self.0.ended {
            self.0.advance(&voice.patch, voice.kernel);
        }
    }
}
