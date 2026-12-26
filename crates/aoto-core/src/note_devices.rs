//! ノートを加工するデバイス ([`crate::DeviceKind::Scale`]、[`crate::DeviceKind::Chord`]、[`crate::DeviceKind::Arpeggiator`]) の選択肢。

use serde::{Deserialize, Serialize};

use crate::parameters::ParamValue;

/// 選択肢の一覧から、型・名前・表に並べる値を作る。
macro_rules! choices {
    ($(#[$doc:meta])* $name:ident; $($(#[$line:meta])* $variant:ident $text:literal,)*) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub enum $name {
            $($(#[$line])* #[serde(rename = $text)] $variant,)*
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];
            pub(crate) const VALUES: &'static [ParamValue] = &[$(ParamValue::$name(Self::$variant),)*];

            /// JSON と CLI での名前。
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)*
                }
            }
        }
    };
}

choices! {
    /// スケールの主音。並びは、C から半音ずつ。
    ScaleRoot;
    C "c",
    CSharp "c#",
    D "d",
    DSharp "d#",
    E "e",
    F "f",
    FSharp "f#",
    G "g",
    GSharp "g#",
    A "a",
    ASharp "a#",
    B "b",
}

impl ScaleRoot {
    /// C から数えた半音の数 (0〜11)。
    #[must_use]
    pub const fn semitones(self) -> u8 {
        self as u8
    }
}

choices! {
    /// スケールの種類。
    ScaleType;
    /// 12 音すべて (移調だけに使う)
    Chromatic "chromatic",
    Major "major",
    Minor "minor",
    HarmonicMinor "harmonic_minor",
    MelodicMinor "melodic_minor",
    Dorian "dorian",
    Phrygian "phrygian",
    Lydian "lydian",
    Mixolydian "mixolydian",
    Locrian "locrian",
    MajorPentatonic "major_pentatonic",
    MinorPentatonic "minor_pentatonic",
    Blues "blues",
    WholeTone "whole_tone",
}

impl ScaleType {
    /// 主音から数えた、スケールの中の音 (半音。小さい順)。
    #[must_use]
    pub const fn degrees(self) -> &'static [u8] {
        match self {
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Self::MajorPentatonic => &[0, 2, 4, 7, 9],
            Self::MinorPentatonic => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
            Self::WholeTone => &[0, 2, 4, 6, 8, 10],
        }
    }
}

choices! {
    /// スケールの外の音をどうするか。
    ScaleOutside;
    /// いちばん近いスケールの音へ動かす (同じ近さなら低いほう)
    Nearest "nearest",
    /// 鳴らさない
    Drop "drop",
}

choices! {
    /// アルペジエーターが、押さえている音をたどる順。
    ArpStyle;
    /// 低い音から
    Up "up",
    /// 高い音から
    Down "down",
    /// 上って下りる (端の音は 1 度ずつ)
    UpDown "up_down",
    /// 弾いた順
    Played "played",
    /// すべてを同時に
    Chord "chord",
    /// 種とステップの番号で決まるくじ (同じ種なら、いつも同じ並び)
    Random "random",
}
