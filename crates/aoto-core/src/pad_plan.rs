//! プロジェクトの外 (プリセット) にある、ドラムのパッド 1 枚。ID がなく、音は外が別に持つ。
//!
//! 決まりは、プロジェクトの表と同じ 1 つの関数 ([`check_pads`]) が見る。

use crate::ids::{IdAllocator, PadId, Raw as _};
use crate::pads::{check_pads, Pad, PadError};
use crate::parameters::{ParamError, ParamId, ParamValue};

/// ID の代わり。表に並べるとき ([`check_pad_plans`]) に、番号に替わる。
fn no_id() -> PadId {
    PadId::from_raw(1)
}

/// ID のないパッド。
#[derive(Debug, Clone, PartialEq)]
pub struct PadPlan {
    /// 名前から鳴らし方の値まで。ID は意味を持たず、音と、名指しするチェーンは、いつもない。
    pad: Pad,
}

impl PadPlan {
    /// `note` の、強さ `low`〜`high` のパッド。鳴らし方の値は、足したばかりのパッドと同じ。
    #[must_use]
    pub fn new(name: String, note: u8, strengths: (u8, u8)) -> Self {
        Self {
            pad: Pad::fresh(no_id(), name, note, strengths),
        }
    }

    /// プロジェクトの `pad`。音は入らない。
    #[must_use]
    pub fn of(pad: &Pad) -> Self {
        let pad = Pad {
            id: no_id(),
            sample: None,
            chain: None,
            ..pad.clone()
        };
        Self { pad }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.pad.name
    }

    #[must_use]
    pub const fn note(&self) -> u8 {
        self.pad.note
    }

    /// 鳴る強さの範囲 (両端を含む)。
    #[must_use]
    pub const fn strengths(&self) -> (u8, u8) {
        (self.pad.low, self.pad.high)
    }

    /// `param` の値。パッドにないパラメータなら `None`。
    #[must_use]
    pub fn get(&self, param: ParamId) -> Option<ParamValue> {
        self.pad.get(param)
    }

    /// `param` を `value` にする。
    ///
    /// # Errors
    ///
    /// [`Pad::set`] と同じ。
    pub fn set(&mut self, param: ParamId, value: ParamValue) -> Result<(), ParamError> {
        self.pad.set(param, value)
    }
}

/// 表 `plans` が、プロジェクトのパッドの決まりどおりか。理由の中の ID は、表の番号 (1 始まり)。
///
/// # Errors
///
/// [`check_pads`] と同じ。
pub fn check_pad_plans<'a>(plans: impl Iterator<Item = &'a PadPlan>) -> Result<(), PadError> {
    let mut ids = IdAllocator::after(None);
    let numbered = plans.map(|plan| {
        let id = ids.allocate().map_err(|_| PadError::TooMany)?;
        Ok(Pad {
            id,
            ..plan.pad.clone()
        })
    });
    check_pads(true, &numbered.collect::<Result<Vec<_>, _>>()?)
}
