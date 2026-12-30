//! 置き場の受け渡し ([`Racks`])。

use std::cell::Cell;

use super::Chain;
use crate::envelope::Score;
use crate::lfo::SongClock;
use crate::route::Cue;
use crate::stream::Flow;

/// 計画 1 つぶんの、エフェクトの置き場 (トラックの並び順。最後がマスター)。制御側が計画と一緒に作り、エンジンが 1 度だけ受け取る。
///
/// 計画は借りて読むだけなので ([`crate::Engine::render`])、受け渡しは [`Cell`] でする (音声スレッドが計画を借りているあいだ、
/// 制御側は同じ計画に触らない。`Cell` は、2 つのスレッドから同時に見ることを、型で禁じる)。
pub(crate) struct Racks(Cell<Rack>);

struct Rack {
    /// まだ、どのエンジンも受け取っていないか。偽なら、`chains` はエンジンがそれまで使っていた置き場で、
    /// 計画と一緒に解放されるのを待っている。
    fresh: bool,
    chains: Vec<Chain>,
    /// 鍵の置き場 (計画の、鍵のあるデバイスの順)。
    cues: Vec<Cue>,
    /// ノートを加工するデバイスの状態 (トラックの並び順)。
    flows: Vec<Flow>,
    /// エンベロープの時計 (トラックの並び順)。
    scores: Vec<Score>,
    /// 曲の時計 (エンジンに 1 つ)。
    clock: SongClock,
}

/// 受け渡しする置き場: エフェクト、鍵、ノートの加工、エンベロープの時計、曲の時計。
pub(crate) type Housing = (Vec<Chain>, Vec<Cue>, Vec<Flow>, Vec<Score>, SongClock);

impl Racks {
    pub(crate) fn new((chains, cues, flows, scores, clock): Housing) -> Self {
        Self(Cell::new(Rack {
            fresh: true,
            chains,
            cues,
            flows,
            scores,
            clock,
        }))
    }

    /// 置き場を受け取る。確保も解放もしない。もう受け取られていれば `None`。
    pub(crate) fn take(&self) -> Option<Housing> {
        // 空の `Vec` は、何も確保していない。
        let rack = self.0.replace(Rack {
            fresh: false,
            chains: Vec::new(),
            cues: Vec::new(),
            flows: Vec::new(),
            scores: Vec::new(),
            clock: SongClock::none(),
        });
        if rack.fresh {
            Some((rack.chains, rack.cues, rack.flows, rack.scores, rack.clock))
        } else {
            self.0.set(rack);
            None
        }
    }

    /// 使い終わった置き場を、計画に預ける ([`Racks::take`] のあとに 1 度だけ)。解放は、計画を解放する側がする。
    pub(crate) fn give_back(&self, (chains, cues, flows, scores, clock): Housing) {
        self.0.set(Rack {
            fresh: false,
            chains,
            cues,
            flows,
            scores,
            clock,
        });
    }
}

impl std::fmt::Debug for Racks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Racks")
    }
}
