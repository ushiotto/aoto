//! デバイスのパラメータの選択肢 (音源の種類、フィルターの形など) と、その型を一覧から作る `choices!`。

use serde::{Deserialize, Serialize};

use crate::parameters::ParamValue;

/// 選択肢 1 種類の一覧から、型・名前・表に並べる値を作る。はじめに書いたものが、既定の選択肢。
///
/// 作った型は、`crate::parameters` の `param_values!` に並べて、パラメータの値 ([`ParamValue`]) にする。
macro_rules! choices {
    (
        $(#[$doc:meta])* $name:ident;
        $(#[$first_line:meta])* $first:ident $first_text:literal,
        $($(#[$line:meta])* $variant:ident $text:literal,)*
    ) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub enum $name {
            $(#[$first_line])*
            #[default]
            #[serde(rename = $first_text)]
            $first,
            $($(#[$line])* #[serde(rename = $text)] $variant,)*
        }

        impl $name {
            /// 書いた順 (画面とヘルプに並ぶ順)。
            pub const ALL: [Self; [$first_text, $($text),*].len()] =
                [Self::$first, $(Self::$variant),*];
            pub(crate) const FIRST: Self = Self::$first;
            pub(crate) const VALUES: &'static [ParamValue] =
                &[ParamValue::$name(Self::$first), $(ParamValue::$name(Self::$variant)),*];

            /// JSON と CLI での名前。
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    Self::$first => $first_text,
                    $(Self::$variant => $text,)*
                }
            }
        }
    };
}
pub(crate) use choices;

choices! {
    /// トラックの音源。
    Instrument;
    /// ノコギリ波シンセ
    Saw "saw",
    /// キック。ノートの高さが基音になる
    Kick "kick",
    /// ハイハット。ノートが長いほど開いた音になる
    Hat "hat",
    /// サンプラー。トラックに選んだ音声ファイル (track-set-sample) を、ノートの高さに合わせた速さで鳴らす
    Sampler "sampler",
    /// ドラム。ノートごとに、別の音声ファイルを鳴らすパッド (pad-add) を並べる
    Drums "drums",
    /// FM シンセ。サイン波の位相を、もう 1 つの波で揺らす (fm_* と、smp_ で始まる立ち上がり・減り方・音量)
    Fm "fm",
    /// ウェーブテーブルシンセ。並んだ波形のあいだを動く (wt_* と、smp_ で始まる立ち上がり・減り方・音量)
    Wavetable "wavetable",
    /// アナログシンセ。オシレーター 2 つと、動くフィルター (an_* と、smp_ で始まる立ち上がり・減り方・音量)
    Analog "analog",
}

choices! {
    /// サンプラーの鳴らし方。
    SampleMode;
    /// 鍵を離すと、リリースの長さで消える
    Gated "gated",
    /// 鍵を離しても、区間の終わりまで鳴る
    OneShot "one_shot",
}

choices! {
    /// FM の、変調する波の形。
    FmShape;
    /// サイン波
    Smooth "smooth",
    /// 矩形波。位相が、深さの分だけ行ったり来たり飛ぶ
    Square "square",
}

choices! {
    /// ウェーブテーブルの表。`own` のほかは、aoto が式で作る、少しずつ変わる 16 の波形。
    WaveTable;
    /// サイン → 三角 → ノコギリ → 矩形
    Shapes "shapes",
    /// 奇数の倍音だけが、下から順に開く
    Hollow "hollow",
    /// 1 周期の中で、ノコギリが 1 回から 9 回まで折り返す (ハードシンク)
    Sync "sync",
    /// 声のような山が、母音から母音へ移る
    Vowel "vowel",
    /// 階段が、細かい段から 2 段まで粗くなる
    Steps "steps",
    /// 櫛の歯のように離れた倍音が、上へ動く
    Comb "comb",
    /// 隣り合う高い倍音の群れ。うなるような金属の音
    Clang "clang",
    /// 雑音を 1 周期に切ったもの
    Static "static",
    /// トラックに選んだ音声ファイル (track-set-table) を、2,048 フレームずつの波形に切ったもの
    Own "own",
}

impl WaveTable {
    /// aoto が式で作るもの (`own` のほか、すべて)。
    pub const BUILT: &'static [Self] = match &Self::ALL {
        [built @ .., Self::Own] => built,
        _ => &[],
    };
}

choices! {
    /// アナログシンセのオシレーターの波。
    AnalogWave;
    /// ノコギリ波
    Sawtooth "sawtooth",
    /// 矩形波。幅は `an_width`
    Pulse "pulse",
    /// 三角波。`an_width` で、頂点が前後へ寄る
    Triangle "triangle",
    /// サイン波
    SineWave "sine_wave",
}

choices! {
    /// アナログシンセのフィルターの形。
    AnalogFilter;
    /// 高い音を削る (12 dB/oct)
    Lp12 "lp12",
    /// カットオフのまわりだけを残す
    Bp12 "bp12",
    /// 低い音を削る (12 dB/oct)
    Hp12 "hp12",
    /// 高い音を削る (24 dB/oct)。`an_drive_db` で歪み、レゾナンスを上げきると、自分で鳴り出す
    Ladder "ladder",
}

choices! {
    /// 歪みの種類。強さは `drive_db`。
    Distortion;
    /// ウェーブフォルダー (はみ出した分を折り返す)
    Fold "fold",
    /// ハードクリップ (±1 で切る)
    Clip "clip",
}

choices! {
    Filter;
    Off "off",
    Lowpass "lowpass",
    Highpass "highpass",
    Bandpass "bandpass",
}

choices! {
    /// 使うか (EQ のバンド、サンプラーのループと逆再生)。
    BandSwitch;
    Disabled "disabled",
    Enabled "enabled",
}

impl BandSwitch {
    #[must_use]
    pub const fn is_on(self) -> bool {
        matches!(self, Self::Enabled)
    }
}

choices! {
    /// サチュレーターの歪みの形。どれも 0 では 0 を出し、そこでの傾きは 1 (小さい音は、そのまま通る)。
    SatShape;
    /// なめらかに ±1 へ近づく (奇数倍音)
    Tanh "tanh",
    /// ±1 で平らに切る (角の立った奇数倍音)
    Hard "hard",
    /// 正弦で折り返す。押し込むほど何度も折り返す (金属的な倍音)
    Sine "sine",
    /// 上は +1、下は -0.5 で頭打ちになる (偶数倍音。大きい音では直流も出る)
    Diode "diode",
}
