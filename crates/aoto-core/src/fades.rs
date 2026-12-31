//! 曲の配置の、両端のフェード。
//!
//! 音の配置だけが持つ (ノートの配置には付けられない)。長さは曲の上の拍で、ならすのは配置 1 つに 1 度: くり返すクリップでも、周ごとには
//! 効かない。大きさは拍についてまっすぐ (振幅で、真ん中が -6 dB)。どう鳴らすかは `aoto-engine/src/song/fade.rs`。
//!
//! # 決まり
//!
//! - **2 つは重ならない**: 足して、配置の長さまで。
//! - **フェードは端に付く。** 端を動かせば (`arrange-trim`) 一緒に動き、2 つが入りきらなくなれば、同じ割合で縮む ([`Fades::fitting`])。
//!   動かす・写すと、長さはそのまま。
//! - **切られた端には、残らない。** 分けた・上書きされた境のフェードは 0 で、もとの端のものは、残った長さに縮む。だから、フェードの途中で
//!   切ると、残りの音も変わる。

use crate::change::Change;
use crate::command::CommandError;
use crate::ids::{ClipRef, IdAllocator, PlacementRef, TrackRef};
use crate::project::Project;
use crate::song::{Placement, SongPlace};
use crate::time::Beats;
use crate::value_error::ValueError;

/// 配置の両端のフェードの長さ (拍)。0 なら、ない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fades {
    /// 始まりから、いつもの大きさになるまで。
    pub rise: Beats,
    /// 小さくなり始めてから、終わりまで。
    pub fall: Beats,
}

impl Fades {
    #[must_use]
    pub fn is_none(self) -> bool {
        self == Self::default()
    }

    /// 長さ `length` の配置に収めたもの。入りきらなければ、同じ割合で縮める。
    pub(crate) fn fitting(self, length: Beats) -> Self {
        let (rise, both, length) = (
            u128::from(self.rise.ticks()),
            u128::from(self.rise.ticks()) + u128::from(self.fall.ticks()),
            length.ticks(),
        );
        if both <= u128::from(length) {
            return self;
        }
        // `rise <= both` なので、商は `length` まで。
        let rise = u64::try_from(u128::from(length) * rise / both).unwrap_or(length);
        Self {
            rise: Beats::from_ticks(rise),
            fall: Beats::from_ticks(length - rise),
        }
    }

    /// 長さ `length` の配置に、収まっているか。
    pub(crate) fn check(self, length: Beats) -> Result<(), CommandError> {
        if self.rise.saturating_add(self.fall) <= length {
            return Ok(());
        }
        Err(ValueError::FadesTooLong {
            rise: self.rise.to_f64(),
            fall: self.fall.to_f64(),
            length: length.to_f64(),
        }
        .into())
    }
}

/// ファイルに書かないか ([`Placement::fade_in`])。
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde が、項目への参照を渡す"
)]
pub(crate) fn is_zero(fade: &Beats) -> bool {
    *fade == Beats::ZERO
}

impl Placement {
    /// 両端のフェード。
    #[must_use]
    pub const fn fades(&self) -> Fades {
        Fades {
            rise: self.fade_in,
            fall: self.fade_out,
        }
    }

    /// `fades` を、長さに収めて付けたもの。
    pub(crate) fn faded(self, fades: Fades) -> Self {
        let Fades { rise, fall } = fades.fitting(self.length());
        Self {
            fade_in: rise,
            fade_out: fall,
            ..self
        }
    }
}

impl SongPlace {
    pub(crate) const fn fades(&self) -> Fades {
        Fades {
            rise: self.fade_in,
            fall: self.fade_out,
        }
    }
}

impl Project {
    /// 配置のフェードを替える変更。省いたほうは、いまのまま。
    pub(crate) fn arrange_fade(
        &self,
        (track, placement): (TrackRef, PlacementRef),
        (rise, fall): (Option<Beats>, Option<Beats>),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, found) = self.placed(track, placement)?;
        if found.clip.audio().is_none() {
            let scene = ClipRef::from(found.clip.id);
            return Err(CommandError::NotAnAudioClip { track, scene });
        }
        if rise.is_none() && fall.is_none() {
            return Err(ValueError::NoFadeNamed.into());
        }
        let from = found.place(own.id);
        let to = SongPlace {
            fade_in: rise.unwrap_or(from.fade_in),
            fade_out: fall.unwrap_or(from.fade_out),
            ..from
        };
        self.relocated(&[(found, from, to)], ids)
    }
}
