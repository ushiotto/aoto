//! 曲のテンポと拍子。どちらも、**どこの**テンポか、どこの拍子かを言わないと聞けない。
//!
//! いまは曲に 1 つずつだが、途中で変わるようになる (#306)。そのとき、位置を言わずに 1 つの値を使っていたところは、黙って
//! 間違える: 頭から鳴らしたときと、途中から鳴らしたときで、音が違う。だから、計画は [`SongTime`] だけを持ち、値を直に持たない。
//!
//! 例外は [`Tempo::of_the_whole_song`] だけ。テンポが途中で変わると正しくなくなる計算が使うもので、変えられるようになる前に、
//! 使うところと一緒に消す。

use crate::project::Project;
use crate::time::{Beats, Bpm, Grid, TimeSignature, TICKS_PER_BEAT};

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

    /// `project` の曲。コアの外でプロジェクトのテンポと拍子を読む口は、ここと、
    /// 名前で「曲の頭の」と言うもの ([`Project::tempo_at_start`]、[`Project::signature_at_start`]) だけ。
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

impl Project {
    /// 曲のテンポと拍子。
    #[must_use]
    pub fn time(&self) -> SongTime {
        SongTime::of(self)
    }

    /// 曲の頭のテンポ。曲のどこかを鳴らすのに使ってはいけない: 位置を言って [`Project::time`] に聞く。
    /// 使ってよいのは、曲の頭そのもの (曲の頭に書くテンポ) と、曲に置かれていないもの (スロットのクリップの長さなど) だけ。
    #[must_use]
    pub const fn tempo_at_start(&self) -> f64 {
        self.tempo
    }

    /// 曲のどこでも同じテンポ。[`Tempo::of_the_whole_song`] と同じ例外で、同じときに消す。[`Bpm`] に丸める前の値なので、書き出す長さが
    /// 1 フレームもずれない。
    #[must_use]
    pub const fn tempo_of_the_whole_song(&self) -> f64 {
        self.tempo
    }

    /// 曲の頭の拍子。使ってよいところは、[`Project::tempo_at_start`] と同じ。
    #[must_use]
    pub const fn signature_at_start(&self) -> TimeSignature {
        self.transport.time_signature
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
    /// 決めているもの (クリップの索引、線の急なところ、拍に合わせたディレイ) と、曲の長さ、書き出し、バウンス、切れるクリップの警告。
    #[must_use]
    pub const fn of_the_whole_song(&self) -> Bpm {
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

    /// `bar` 番め (0 から) の小節の頭と、その拍子。
    #[must_use]
    pub const fn bar(&self, bar: u64) -> (Beats, TimeSignature) {
        let signature = self.signature;
        let start = bar.saturating_mul(signature.bar().ticks());
        (Beats::from_ticks(start), signature)
    }

    /// `position` を含む小節の番号 (0 から) と、その頭と、拍子。
    #[must_use]
    pub const fn bar_of(&self, position: Beats) -> (u64, Beats, TimeSignature) {
        let signature = self.at(position);
        let bar = position.ticks() / signature.bar().ticks();
        let start = bar * signature.bar().ticks();
        (bar, Beats::from_ticks(start), signature)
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
