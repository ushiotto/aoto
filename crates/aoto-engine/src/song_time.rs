//! 曲のテンポと拍子。どちらも、**どこの**テンポか、どこの拍子かを言わないと聞けない。
//!
//! いまは曲に 1 つずつだが、途中で変わるようになる (#306)。そのとき、位置を言わずに 1 つの値を使っていたところは、黙って
//! 間違える: 頭から鳴らしたときと、途中から鳴らしたときで、音が違う。だから、計画は [`SongTime`] だけを持ち、値を直に持たない。
//!
//! 例外は [`Tempo::of_the_whole_song`] だけ。テンポが途中で変わると正しくなくなる計算が使うもので、変えられるようになる前に、
//! 使うところと一緒に消す。

use aoto_core::{Beats, Bpm, Grid, Project, TimeSignature, TICKS_PER_BEAT};

/// 曲のテンポと拍子。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongTime {
    tempo: Tempo,
    meter: Meter,
}

impl SongTime {
    /// 途中で変わらない曲。
    #[must_use]
    pub const fn constant(bpm: Bpm, signature: TimeSignature) -> Self {
        Self {
            tempo: Tempo { bpm },
            meter: Meter::constant(signature),
        }
    }

    /// `project` の曲。エンジンがプロジェクトのテンポと拍子を読むのは、ここだけ。
    #[must_use]
    pub fn of(project: &Project) -> Self {
        Self::constant(
            Bpm::clamped(project.tempo),
            project.transport.time_signature,
        )
    }

    #[must_use]
    pub const fn tempo(&self) -> &Tempo {
        &self.tempo
    }

    #[must_use]
    pub const fn meter(&self) -> &Meter {
        &self.meter
    }
}

/// 曲のテンポ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tempo {
    bpm: Bpm,
}

impl Tempo {
    /// 拍 `position` から先のテンポ。
    #[must_use]
    pub const fn at(&self, _position: Beats) -> Bpm {
        self.bpm
    }

    /// 曲のどこでも同じテンポ。曲の途中で変えられるようになる前に、消す (#306): 使っているのは、拍の長さを計画を作るときに
    /// 決めているもの (クリップの索引、線の急なところ、拍に合わせたディレイ) と、曲の長さ。
    pub(crate) const fn of_the_whole_song(&self) -> Bpm {
        self.bpm
    }
}

/// メトロノームが鳴らす拍 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pulse {
    pub at: Beats,
    /// 小節の頭か。
    pub accent: bool,
}

/// 曲の拍子。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meter {
    signature: TimeSignature,
}

impl Meter {
    /// 途中で変わらない拍子。
    #[must_use]
    pub const fn constant(signature: TimeSignature) -> Self {
        Self { signature }
    }

    /// 拍 `position` を含む小節の拍子。
    #[must_use]
    pub const fn at(&self, _position: Beats) -> TimeSignature {
        self.signature
    }

    /// `position` と同じか、その後で最初の、`grid` の境界。
    #[must_use]
    pub const fn at_or_after(&self, grid: Grid, position: Beats) -> Beats {
        grid.at_or_after(position, self.at(position))
    }

    /// `position` と同じか、その前で最後の、`grid` の境界。
    #[must_use]
    pub const fn at_or_before(&self, grid: Grid, position: Beats) -> Beats {
        grid.at_or_before(position, self.at(position))
    }

    /// `position` と同じか、その後で最初の、分母の音符の頭。
    #[must_use]
    pub const fn pulse_at_or_after(&self, position: Beats) -> Pulse {
        let signature = self.at(position);
        let unit = signature.beat_unit().ticks();
        let at = position.ticks().div_ceil(unit).saturating_mul(unit);
        Pulse {
            at: Beats::from_ticks(at),
            accent: at.is_multiple_of(signature.bar().ticks()),
        }
    }

    /// `target` から曲を始める前に、`bars` 小節を数える長さ。`target` の拍子で数える。
    #[must_use]
    pub const fn count_in(&self, bars: u8, target: Beats) -> Beats {
        let bar = self.at(target).bar().ticks();
        Beats::from_ticks(bar.saturating_mul(bars as u64))
    }
}

// 数えている長さは u8 の小節まで: どの拍子でも、あふれない。
const _: () = assert!(TICKS_PER_BEAT * 4 * 64 < u64::MAX / 256);
