//! デバイスのパラメータの選択肢 (音源の種類、フィルターの形など)。

use serde::{Deserialize, Serialize};

/// トラックの音源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Instrument {
    /// ノコギリ波シンセ
    #[default]
    Saw,
    /// キック。ノートの高さが基音になる
    Kick,
    /// ハイハット。ノートが長いほど開いた音になる
    Hat,
    /// サンプラー。トラックに選んだ音声ファイル (track-set-sample) を、ノートの高さに合わせた速さで鳴らす
    Sampler,
    /// ドラム。ノートごとに、別の音声ファイルを鳴らすパッド (pad-add) を並べる
    Drums,
    /// FM シンセ。サイン波の位相を、もう 1 つの波で揺らす (fm_* と、smp_ で始まる立ち上がり・減り方・音量)
    Fm,
    /// ウェーブテーブルシンセ。並んだ波形のあいだを動く (wt_* と、smp_ で始まる立ち上がり・減り方・音量)
    Wavetable,
    /// アナログシンセ。オシレーター 2 つと、動くフィルター (an_* と、smp_ で始まる立ち上がり・減り方・音量)
    Analog,
}

/// サンプラーの鳴らし方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum SampleMode {
    /// 鍵を離すと、リリースの長さで消える
    #[default]
    Gated,
    /// 鍵を離しても、区間の終わりまで鳴る
    OneShot,
}

impl SampleMode {
    pub const ALL: [Self; 2] = [Self::Gated, Self::OneShot];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gated => "gated",
            Self::OneShot => "one_shot",
        }
    }
}

/// FM の、変調する波の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum FmShape {
    /// サイン波
    #[default]
    Smooth,
    /// 矩形波。位相が、深さの分だけ行ったり来たり飛ぶ
    Square,
}

impl FmShape {
    pub const ALL: [Self; 2] = [Self::Smooth, Self::Square];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Square => "square",
        }
    }
}

/// ウェーブテーブルの表。どれも、aoto が式で作る、少しずつ変わる 16 の波形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum WaveTable {
    /// サイン → 三角 → ノコギリ → 矩形
    #[default]
    Shapes,
    /// 奇数の倍音だけが、下から順に開く
    Hollow,
    /// 1 周期の中で、ノコギリが 1 回から 9 回まで折り返す (ハードシンク)
    Sync,
    /// 声のような山が、母音から母音へ移る
    Vowel,
    /// 階段が、細かい段から 2 段まで粗くなる
    Steps,
    /// 櫛の歯のように離れた倍音が、上へ動く
    Comb,
    /// 隣り合う高い倍音の群れ。うなるような金属の音
    Clang,
    /// 雑音を 1 周期に切ったもの
    Static,
}

impl WaveTable {
    pub const ALL: [Self; 8] = [
        Self::Shapes,
        Self::Hollow,
        Self::Sync,
        Self::Vowel,
        Self::Steps,
        Self::Comb,
        Self::Clang,
        Self::Static,
    ];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shapes => "shapes",
            Self::Hollow => "hollow",
            Self::Sync => "sync",
            Self::Vowel => "vowel",
            Self::Steps => "steps",
            Self::Comb => "comb",
            Self::Clang => "clang",
            Self::Static => "static",
        }
    }
}

/// アナログシンセのオシレーターの波。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum AnalogWave {
    /// ノコギリ波
    #[default]
    Sawtooth,
    /// 矩形波。幅は `an_width`
    Pulse,
    /// 三角波。`an_width` で、頂点が前後へ寄る
    Triangle,
    /// サイン波
    SineWave,
}

impl AnalogWave {
    pub const ALL: [Self; 4] = [Self::Sawtooth, Self::Pulse, Self::Triangle, Self::SineWave];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sawtooth => "sawtooth",
            Self::Pulse => "pulse",
            Self::Triangle => "triangle",
            Self::SineWave => "sine_wave",
        }
    }
}

/// アナログシンセのフィルターの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum AnalogFilter {
    /// 高い音を削る (12 dB/oct)
    #[default]
    Lp12,
    /// カットオフのまわりだけを残す
    Bp12,
    /// 低い音を削る (12 dB/oct)
    Hp12,
    /// 高い音を削る (24 dB/oct)。`an_drive_db` で歪み、レゾナンスを上げきると、自分で鳴り出す
    Ladder,
}

impl AnalogFilter {
    pub const ALL: [Self; 4] = [Self::Lp12, Self::Bp12, Self::Hp12, Self::Ladder];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lp12 => "lp12",
            Self::Bp12 => "bp12",
            Self::Hp12 => "hp12",
            Self::Ladder => "ladder",
        }
    }
}

/// 歪みの種類。強さは `drive_db`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Distortion {
    /// ウェーブフォルダー (はみ出した分を折り返す)
    #[default]
    Fold,
    /// ハードクリップ (±1 で切る)
    Clip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    Off,
    Lowpass,
    Highpass,
    Bandpass,
}

/// 使うか (EQ のバンド、サンプラーのループと逆再生)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum BandSwitch {
    #[default]
    Disabled,
    Enabled,
}

/// サチュレーターの歪みの形。どれも 0 では 0 を出し、そこでの傾きは 1 (小さい音は、そのまま通る)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum SatShape {
    /// なめらかに ±1 へ近づく (奇数倍音)
    #[default]
    Tanh,
    /// ±1 で平らに切る (角の立った奇数倍音)
    Hard,
    /// 正弦で折り返す。押し込むほど何度も折り返す (金属的な倍音)
    Sine,
    /// 上は +1、下は -0.5 で頭打ちになる (偶数倍音。大きい音では直流も出る)
    Diode,
}

impl BandSwitch {
    pub const ALL: [Self; 2] = [Self::Disabled, Self::Enabled];

    #[must_use]
    pub const fn is_on(self) -> bool {
        matches!(self, Self::Enabled)
    }

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Enabled => "enabled",
        }
    }
}

impl SatShape {
    pub const ALL: [Self; 4] = [Self::Tanh, Self::Hard, Self::Sine, Self::Diode];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tanh => "tanh",
            Self::Hard => "hard",
            Self::Sine => "sine",
            Self::Diode => "diode",
        }
    }
}

impl Instrument {
    pub const ALL: [Self; 8] = [
        Self::Saw,
        Self::Kick,
        Self::Hat,
        Self::Sampler,
        Self::Drums,
        Self::Fm,
        Self::Wavetable,
        Self::Analog,
    ];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Saw => "saw",
            Self::Kick => "kick",
            Self::Hat => "hat",
            Self::Sampler => "sampler",
            Self::Drums => "drums",
            Self::Fm => "fm",
            Self::Wavetable => "wavetable",
            Self::Analog => "analog",
        }
    }
}

impl Distortion {
    pub const ALL: [Self; 2] = [Self::Fold, Self::Clip];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fold => "fold",
            Self::Clip => "clip",
        }
    }
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::Off, Self::Lowpass, Self::Highpass, Self::Bandpass];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Lowpass => "lowpass",
            Self::Highpass => "highpass",
            Self::Bandpass => "bandpass",
        }
    }
}
