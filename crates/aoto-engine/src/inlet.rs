//! トラックに、ほかのトラックから入ってくる音を集めるところ (リターンとグループの入り口)。

use aoto_core::Host;

use crate::chain::Frame;
use crate::{route, CHUNK_FRAMES};

#[cfg(doc)]
use crate::Engine;

/// トラック 1 つに、ほかのトラックから入ってくる音 (ブロック 1 つぶん)。
pub(crate) struct Inlet {
    /// 入ってきた音の和 (`CHUNK_FRAMES` ぶん。使っていないところは 0)。
    sum: Vec<Frame>,
    /// ここまで入ってきた (無音でも、出どころが鳴っているあいだは入ってきている)。0 なら、何も入ってこない。
    pub(crate) fed: usize,
    /// このブロックのあとも続くか。
    steady: bool,
    /// `sum` に足したか。
    heard: bool,
    /// 入ってくる音が、このブロックの頭で、何フレーム前から鳴っているか (いちばん古いもの)。
    pub(crate) since: u32,
}

impl Inlet {
    pub(crate) fn new() -> Self {
        Self {
            sum: vec![[0.0; 2]; CHUNK_FRAMES],
            fed: 0,
            steady: false,
            heard: false,
            since: 0,
        }
    }

    /// 出どころ 1 つが、`frames` フレームめまで鳴っている。`steady` なら、このあとも続く。
    /// 道が閉じていても、出どころが無音でも言う: いつ余韻だけになるかが、ブロックの切り方によらない。
    pub(crate) fn expect(&mut self, frames: usize, steady: bool, since: u32) {
        self.fed = self.fed.max(frames);
        if frames > 0 {
            self.since = self.since.max(since);
        }
        self.steady |= steady;
    }

    pub(crate) fn add(&mut self, frames: &[Frame]) {
        self.heard = true;
        for (sum, frame) in self.sum.iter_mut().zip(frames) {
            sum[0] += frame[0];
            sum[1] += frame[1];
        }
    }

    /// 入ってきた音を、読まずに捨てる。
    pub(crate) fn forget(&mut self) {
        if self.heard {
            self.sum.fill([0.0; 2]);
        }
        (self.fed, self.steady, self.heard, self.since) = (0, false, false, 0);
    }

    /// 入ってきた音を `out` に写し、空に戻す。返すのは、[`Engine::render_span`] の `(fed, steady, heard)`。
    pub(crate) fn drain(&mut self, out: &mut [Frame]) -> (usize, bool, bool) {
        let taken = (self.fed, self.steady, self.heard);
        if let Some(sum) = self.sum.get_mut(..out.len()) {
            out.copy_from_slice(sum);
            if self.heard {
                sum.fill([0.0; 2]);
            }
        }
        (self.fed, self.steady, self.heard, self.since) = (0, false, false, 0);
        taken
    }
}

/// 道 `to` の先に、`fed` フレームめまで (`steady` なら、そのあとも) 音が来ると伝える。`since` は、その音が何フレーム前から鳴っているか。
/// `mixed` は、マスターのぶん。
pub(crate) fn expect(
    inlets: &mut [Inlet],
    mixed: &mut (usize, bool),
    to: &route::EdgePlan,
    ((fed, steady), since): ((usize, bool), u32),
) {
    match to.feeds() {
        Some(Host::Track(at)) => {
            if let Some(next) = inlets.get_mut(at) {
                next.expect(fed, steady, since);
            }
        }
        Some(Host::Master) => *mixed = (mixed.0.max(fed), mixed.1 | steady),
        None => {}
    }
}
