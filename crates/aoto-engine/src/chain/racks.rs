//! 置き場の受け渡し ([`Racks`])。

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::Chain;
use crate::envelope::Score;
use crate::lfo::SongClock;
use crate::route::Cue;
use crate::stream::Flow;

/// 計画 1 つぶんの、エフェクトの置き場 (トラックの並び順。最後がマスター)。制御側が計画と一緒に作り、エンジンが 1 度だけ受け取る。
///
/// 計画は借りて読むだけなので ([`crate::Engine::render`])、受け渡しは [`Cell`] でする (音声スレッドが計画を借りているあいだ、
/// 制御側は同じ計画に触らない。`Cell` は、2 つのスレッドから同時に見ることを、型で禁じる)。
pub(crate) struct Racks {
    rack: Cell<Rack>,
    home: Home,
}

/// エンジン 1 つの印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Resident(u64);

/// 次のエンジンの印。0 は、どのエンジンのものでもない ([`Home`])。
static NEXT_RESIDENT: AtomicU64 = AtomicU64::new(1);

impl Resident {
    pub(crate) fn next() -> Self {
        Self(NEXT_RESIDENT.fetch_add(1, Ordering::Relaxed))
    }
}

/// 長い履歴を分け合う計画 (1 つの [`super::Tanks`] のもの) を、どのエンジンが鳴らすか。はじめに受け取ったエンジンに決まり、変わらない:
/// 別のエンジンが鳴らすと、互いの履歴を書き換える。
#[derive(Debug, Clone, Default)]
pub(crate) struct Home(Arc<AtomicU64>);

impl Home {
    /// `engine` が住む。もう別のエンジンが住んでいれば偽。待たない。
    fn admits(&self, Resident(engine): Resident) -> bool {
        let settled = Ordering::Relaxed;
        match self.0.compare_exchange(0, engine, settled, settled) {
            Ok(_) => true,
            Err(before) => before == engine,
        }
    }
}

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
    pub(crate) fn new(home: Home, (chains, cues, flows, scores, clock): Housing) -> Self {
        let rack = Cell::new(Rack {
            fresh: true,
            chains,
            cues,
            flows,
            scores,
            clock,
        });
        Self { rack, home }
    }

    /// `engine` が、置き場を受け取る。確保も解放もしない。もう受け取られているか、同じ履歴を別のエンジンが鳴らしていれば `None`。
    pub(crate) fn take(&self, engine: Resident) -> Option<Housing> {
        if !self.home.admits(engine) {
            return None;
        }
        // 空の `Vec` は、何も確保していない。
        let rack = self.rack.replace(Rack {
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
            self.rack.set(rack);
            None
        }
    }

    /// 使い終わった置き場を、計画に預ける ([`Racks::take`] のあとに 1 度だけ)。解放は、計画を解放する側がする。
    pub(crate) fn give_back(&self, (chains, cues, flows, scores, clock): Housing) {
        self.rack.set(Rack {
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
