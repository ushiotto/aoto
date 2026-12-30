//! 短いループを、何周ぶんか並べた写し。
//!
//! ループの終わりの次が、頭のフレームになるつなぎ方 ([`super::sampler::Seam::Exact`]) では、補間のタップは、ループを何周もまたぐ。
//! 発音が 1 フレームごとに並べ直すと、48 フレームのループは、ふつうの読み方の 8 倍かかる (#427)。並べる中身はいつも同じなので、制御側で 1 度だけ
//! 並べておく。読む値は、並べ直す読み方 (`Patch::read_through`) と 1 ビットも違わない: 写しがなくても、鳴る音は同じ。
//!
//! 貸し方と手放し方は、ワープの写しと同じ ([`super::map`]): 最後に手放すのは、いつも制御側。

use std::collections::BTreeMap;
use std::sync::Arc;

use aoto_pcm::{Sample, PAD_FRAMES};

use super::kernel::Kernel;
use crate::chain::Frame;

/// 写しを作る、いちばん長いループ (フレーム)。これより長ければ、折り返しの近くを読むのは、周のごく一部だけ。
pub(super) const LONGEST: usize = 4_096;
/// 1 つの制御側が貸す写しの、大きさの合計の上限 (バイト)。上限の数のパッドがどれも上限の長さなら 147 MB になる
/// (64 トラック × 64 枚 × 35 KB) ので、先に来たものから、ここまで。入らないループは、並べ直して読む。
pub(super) const CEILING: usize = 16 << 20;

/// 発音が読む写し。
#[derive(Debug, Clone, Default)]
pub(super) struct Ring(Option<Arc<Turns>>);

/// どの写しでも、鳴る音は同じ ([`Patch`](super::Patch) の、音と区間とループから決まる)。だから、比べない。
impl PartialEq for Ring {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug)]
struct Turns {
    /// 写したもとの音。持っているあいだ、[`Turn::sound`] の番地が、別の音のものになることはない。
    _sample: Sample,
    /// 1 周のフレーム数。
    around: i64,
    /// 左 (モノラルなら、それだけ) と右。鳴る向きに、1 周と、いちばん広い窓の長さ。
    left: Vec<f32>,
    right: Option<Vec<f32>>,
}

/// どのループか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Turn {
    /// 音の番地。
    sound: usize,
    /// 鳴る向きに見て、ループの頭のファイルのフレームと、1 周のフレーム数。
    pub(super) first: i64,
    pub(super) around: usize,
    pub(super) reverse: bool,
}

impl Turn {
    pub(super) fn of(sample: &Sample, first: i64, around: usize, reverse: bool) -> Self {
        Self {
            sound: std::ptr::from_ref::<aoto_pcm::Pcm>(sample).addr(),
            first,
            around,
            reverse,
        }
    }

    /// 1 つの列の長さ。
    const fn length(self) -> usize {
        self.around + 2 * PAD_FRAMES
    }
}

impl Ring {
    /// ループの頭から数えて `first` 番めのフレームからの窓を、`fraction` のところで読む。写しがなければ `None`。
    #[inline]
    pub(super) fn read(&self, kernel: &Kernel, fraction: u32, first: i64) -> Option<Frame> {
        let turns = self.0.as_deref()?;
        let first = usize::try_from(first.rem_euclid(turns.around)).ok()?;
        let window = first..first + 2 * kernel.half();
        let left = kernel.read(fraction, turns.left.get(window.clone())?);
        let right = match &turns.right {
            Some(right) => kernel.read(fraction, right.get(window)?),
            None => left,
        };
        Some([left, right])
    }
}

/// 貸した写しすべて。
#[derive(Debug)]
pub(super) struct Rings {
    lent: BTreeMap<Turn, Arc<Turns>>,
    bytes: usize,
    ceiling: usize,
}

impl Default for Rings {
    fn default() -> Self {
        Self::with_ceiling(CEILING)
    }
}

impl Rings {
    /// `turn` の写し。もう貸してあれば、同じもの。長すぎるか、上限に入らなければ、空。`copy` は、1 つの列の 1 周を書く。
    pub(super) fn lend(
        &mut self,
        sample: &Sample,
        turn: Turn,
        copy: impl Fn(&[f32], &mut [f32]),
    ) -> Ring {
        if turn.around == 0 || turn.around > LONGEST {
            return Ring::default();
        }
        if let Some(lent) = self.lent.get(&turn) {
            return Ring(Some(Arc::clone(lent)));
        }
        let (left, right) = sample.padded();
        let bytes = turn.length() * size_of::<f32>() * if right.is_some() { 2 } else { 1 };
        let Ok(around) = i64::try_from(turn.around) else {
            return Ring::default();
        };
        if self.bytes + bytes > self.ceiling {
            return Ring::default();
        }
        let turned = |samples: &[f32]| -> Vec<f32> {
            let mut once = vec![0.0; turn.around];
            copy(samples, &mut once);
            once.iter().copied().cycle().take(turn.length()).collect()
        };
        let turns = Arc::new(Turns {
            _sample: sample.clone(),
            around,
            left: turned(left),
            right: right.map(turned),
        });
        self.bytes += bytes;
        self.lent.insert(turn, Arc::clone(&turns));
        Ring(Some(turns))
    }

    /// 誰も借りていない写しを手放す。
    pub(super) fn sweep(&mut self) {
        self.lent.retain(|_, lent| Arc::strong_count(lent) > 1);
        let bytes = |turns: &Arc<Turns>| {
            let values = turns.left.len() + turns.right.as_ref().map_or(0, Vec::len);
            values * size_of::<f32>()
        };
        self.bytes = self.lent.values().map(bytes).sum();
    }

    pub(super) const fn with_ceiling(ceiling: usize) -> Self {
        Self {
            lent: BTreeMap::new(),
            bytes: 0,
            ceiling,
        }
    }

    #[cfg(test)]
    pub(super) fn held(&self) -> (usize, usize) {
        (self.lent.len(), self.bytes)
    }
}

impl Drop for Rings {
    fn drop(&mut self) {
        super::map::leave_behind(std::mem::take(&mut self.lent).into_values());
    }
}

#[cfg(test)]
mod tests {
    use super::super::guide::tests::sample;
    use super::{Ring, Rings, Turn, CEILING, LONGEST};

    fn made(ring: &Ring) -> bool {
        ring.0.is_some()
    }

    /// 上限を超えるループは写さず、上限に入る短いものは、そのあとでも写す。手放せば、また入る。
    #[test]
    fn copies_never_take_more_than_the_ceiling() {
        let sound = sample(&vec![0.5; 9_000], Some(&vec![0.25; 9_000]));
        let mut rings = Rings::with_ceiling(100_000);
        let mut lend = |first, around| {
            let turn = Turn::of(&sound, first, around, false);
            rings.lend(&sound, turn, |_, out| out.fill(1.0))
        };
        // 1 つ (4,096 + 384) × 2 × 4 = 35,840 バイト。
        let kept = [lend(0, LONGEST), lend(1, LONGEST)];
        assert!(kept.iter().all(made));
        assert!(!made(&lend(2, LONGEST)), "入らない");
        assert!(made(&lend(0, LONGEST)), "もう貸してあるもの");
        assert!(!made(&lend(0, LONGEST + 1)), "長すぎる");
        assert!(!made(&lend(0, 0)));
        let short = lend(3, 48);
        assert!(made(&short), "短いものは、まだ入る");
        assert_eq!(rings.held(), (3, 2 * 35_840 + (48 + 384) * 8));
        drop(kept);
        rings.sweep();
        assert_eq!(rings.held(), (1, (48 + 384) * 8));
        assert_eq!(Rings::default().ceiling, CEILING);
    }
}
