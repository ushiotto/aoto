//! トラックのデバイスチェーン: ノートを加工するデバイス、音源 1 つ、音を加工するデバイス (エフェクト)。
//!
//! # チェーンの決まり
//!
//! - チェーンは 3 つの部分 ([`ChainPart`]) が、この順に並ぶ: ノートを加工するデバイス → 音源 → エフェクト。どの種類がどの部分かは
//!   [`DeviceKind::part`] が決め、並びを崩す挿入・移動・ファイルは断る ([`check_order`] が、ただ 1 つの判定)。
//! - 音源 ([`DeviceKind::Instrument`]) は、ちょうど 1 つ。挿せない・消せない・動かせない・バイパスできない。位置は、前にある
//!   ノートのデバイスの数だけ後ろになる (なければ 1)。
//! - リターンとグループ ([`crate::TrackRole`]) のチェーンには、音源もノートのデバイスもなく、位置 1 からエフェクト。
//! - 同じ種類をいくつ並べてもよい。ノートも音も、並び順に通る。
//! - 1 トラックに [`MAX_DEVICES_PER_TRACK`] 個まで。超える挿入は、型のあるエラー ([`ChainError::Full`]) で断る。
//!   エンジンの状態の置き場は、いまチェーンにあるデバイスのぶんだけを、制御側が計画と一緒に確保する。
//!
//! デバイスは [`DeviceId`] を持つ。並べ替えても ID は変わらず、エンジンの状態 (フィルターなど) は ID についていく。
//!
//! # デバイスの種類は閉じている
//!
//! 種類は [`DeviceKind`]、設定値は [`DeviceSettings`] の variant。文字列で種類を表さない。
//! 種類を足すと、設定値の読み書き・既定値・エンジンの処理の `match` を書くまでコンパイルが通らない。
//!
//! # 古いトラックの音作り
//!
//! 版 4 までのトラックは、音源・歪み・ビットクラッシャー・フィルター・音量を項目として持っていた。
//! いまは、その順に並んだ 5 つのデバイス ([`LEGACY_CHAIN`]) で、新しいトラックもこのチェーンから始まる。

use serde::{Deserialize, Serialize};

use crate::choices::{
    AnalogFilter, AnalogWave, BandSwitch, Distortion, Filter, FmShape, Instrument, SampleMode,
    SatShape, WaveTable,
};
use crate::dynamics::Detector;
use crate::echo::{DelayMode, DelaySync};
use crate::ids::{AssetId, DeviceId, Host, TrackId};
use crate::note_devices::{ArpStyle, ScaleOutside, ScaleRoot, ScaleType};
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::project::SameBits;

/// 1 トラックに置けるデバイスの数の上限 (音源を含む)。
///
/// 上限を書くのは、ここだけ。コマンドとファイルの検査 ([`ChainError::Full`])、その文面、エンジンが 1 トラックに確保する置き場の上限
/// (`aoto-engine` の `plan`) は、どれもこの定数 (と、そこから音源を除いた [`MAX_EFFECTS_PER_TRACK`]) から決まる。
pub const MAX_DEVICES_PER_TRACK: usize = 16;

/// 1 トラックに置ける、音源のほかのデバイスの数の上限 (ノートのデバイスとエフェクトの合計)。
pub const MAX_EFFECTS_PER_TRACK: usize = MAX_DEVICES_PER_TRACK - 1;

/// プロジェクト全体に置ける、長い履歴を持つデバイス ([`DeviceKind::keeps_history`]) の数の上限。
///
/// エンジンは、この種類のデバイス 1 つにつき、2 秒あまりの音の置き場を確保する (`aoto-engine` の `chain::history`)。上限がなければ、
/// 64 トラック × 15 個で数 GB になる。64 本すべてにディレイを 1 つずつと、12 本のリターンすべてに残響を 2 つずつ置いて、まだ余る数。
/// 数だけで決め、サンプルレートを見ない: 同じファイルが、どの出力デバイスでも開ける。
///
/// コーラスの履歴は 22 ms と短いが、同じ置き場の仕組み (計画をまたいで 1 つ、並べ替えの枝) を使うので、同じ数に入れる。別の上限を
/// 作ると、断られたときに、何を減らせばよいのかが分かりにくい。
pub const MAX_HISTORY_DEVICES: usize = 96;

/// コードのデバイスが足せる音の数。
pub const MAX_CHORD_NOTES: usize = 6;

/// 新しいトラックのチェーン。版 4 までのエンジンが音を加工していた順。
pub const LEGACY_CHAIN: [DeviceKind; 5] = [
    DeviceKind::Instrument,
    DeviceKind::Drive,
    DeviceKind::Crush,
    DeviceKind::Filter,
    DeviceKind::Gain,
];

/// チェーンの 3 つの部分。並びは、この順。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ChainPart {
    /// ノートを加工するデバイス (音源の前)。
    Notes,
    /// 音源 (ちょうど 1 つ)。
    Instrument,
    /// 音を加工するデバイス (音源の後ろ)。
    Audio,
}

/// デバイスの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    /// 音源 (トラックに 1 つ。挿せない)
    Instrument,
    /// 歪み (ウェーブフォルダー / ハードクリップ)
    Drive,
    /// ビットクラッシャー (サンプルレートとビット数を落とす)
    Crush,
    /// フィルター (ローパス / ハイパス / バンドパス)
    Filter,
    /// 音量
    Gain,
    /// イコライザー (ローカット、ローシェルフ、ベル 2 つ、ハイシェルフ、ハイカット)
    Eq,
    /// サチュレーター (折り返し雑音を抑えた歪み。元の音と混ぜられる)。音が 38 フレーム遅れる (バイパス中も)。ほかのトラックとメトロノームも同じだけ遅らせて、そろえる
    Saturator,
    /// ディレイ (拍かミリ秒の間隔で繰り返すやまびこ。左右の行き来、100 % を超えるフィードバック)
    Delay,
    /// リバーブ (部屋の響き)
    Reverb,
    /// コーラス (ゆっくり揺れる短い遅れの声を、4 つまで重ねる)
    Chorus,
    /// コンプレッサー (大きい音を下げる。鍵は自分の入力か、device-set-key で選んだトラック)。音が 1.5 ms 遅れる (バイパス中も)
    Compressor,
    /// リミッター (どのサンプルも天井を超えない)。音が 1.5 ms 遅れる (バイパス中も)。はじめから挿してあることはない
    Limiter,
    /// スケール (ノートを移調して、スケールの音に合わせる)。音源の前に挿す
    Scale,
    /// コード (押さえた音に、6 つまで音を足す)。音源の前に挿す
    Chord,
    /// アルペジエーター (押さえている音を、拍に合わせて 1 つずつ鳴らす)。音源の前に挿す
    Arpeggiator,
}

impl DeviceKind {
    /// すべての種類。
    pub const ALL: [Self; 15] = [
        Self::Instrument,
        Self::Drive,
        Self::Crush,
        Self::Filter,
        Self::Gain,
        Self::Eq,
        Self::Saturator,
        Self::Delay,
        Self::Reverb,
        Self::Chorus,
        Self::Compressor,
        Self::Limiter,
        Self::Scale,
        Self::Chord,
        Self::Arpeggiator,
    ];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::Drive => "drive",
            Self::Crush => "crush",
            Self::Filter => "filter",
            Self::Gain => "gain",
            Self::Eq => "eq",
            Self::Saturator => "saturator",
            Self::Delay => "delay",
            Self::Reverb => "reverb",
            Self::Chorus => "chorus",
            Self::Compressor => "compressor",
            Self::Limiter => "limiter",
            Self::Scale => "scale",
            Self::Chord => "chord",
            Self::Arpeggiator => "arpeggiator",
        }
    }

    /// この種類のデバイスが持つパラメータ。
    #[must_use]
    pub const fn params(self) -> &'static [ParamId] {
        match self {
            Self::Instrument => INSTRUMENT_PARAMS,
            Self::Drive => &[ParamId::DriveDb, ParamId::Distortion],
            Self::Crush => &[ParamId::CrushBits, ParamId::CrushRateHz],
            Self::Filter => &[ParamId::Filter, ParamId::CutoffHz, ParamId::Resonance],
            Self::Gain => &[ParamId::GainDb],
            Self::Eq => EqSettings::PARAMS,
            Self::Saturator => &[
                ParamId::SatShape,
                ParamId::SatDriveDb,
                ParamId::SatOutputDb,
                ParamId::SatMix,
            ],
            Self::Delay => DelaySettings::PARAMS,
            Self::Reverb => ReverbSettings::PARAMS,
            Self::Chorus => ChorusSettings::PARAMS,
            Self::Compressor => CompressorSettings::PARAMS,
            Self::Limiter => LimiterSettings::PARAMS,
            Self::Scale => ScaleSettings::PARAMS,
            Self::Chord => ChordSettings::PARAMS,
            Self::Arpeggiator => ArpeggiatorSettings::PARAMS,
        }
    }

    /// チェーンのどの部分に入るか。
    #[must_use]
    pub const fn part(self) -> ChainPart {
        match self {
            Self::Scale | Self::Chord | Self::Arpeggiator => ChainPart::Notes,
            Self::Instrument => ChainPart::Instrument,
            Self::Drive
            | Self::Crush
            | Self::Filter
            | Self::Gain
            | Self::Eq
            | Self::Saturator
            | Self::Delay
            | Self::Reverb
            | Self::Chorus
            | Self::Compressor
            | Self::Limiter => ChainPart::Audio,
        }
    }

    /// 長い履歴を持つか (プロジェクトに [`MAX_HISTORY_DEVICES`] 個まで)。
    #[must_use]
    pub const fn keeps_history(self) -> bool {
        match self {
            Self::Delay | Self::Reverb | Self::Chorus => true,
            Self::Instrument
            | Self::Drive
            | Self::Crush
            | Self::Filter
            | Self::Gain
            | Self::Eq
            | Self::Saturator
            | Self::Compressor
            | Self::Limiter
            | Self::Scale
            | Self::Chord
            | Self::Arpeggiator => false,
        }
    }
}

impl std::fmt::Display for DeviceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// デバイスの設定値。variant が種類 ([`DeviceKind`]) を決める。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeviceSettings {
    Instrument {
        instrument: Instrument,
        /// サンプラーが鳴らすアセット (なければ鳴らない)。ほかの音源を選んでいるあいだも、覚えている。
        sample: Option<AssetId>,
        /// 立ち上がり・減り方・音量は、シンセ (FM、ウェーブテーブル、アナログ) でも使う。
        #[serde(flatten)]
        sampler: SamplerSettings,
        #[serde(flatten)]
        fm: FmSettings,
        #[serde(flatten)]
        wavetable: WavetableSettings,
        #[serde(flatten)]
        analog: AnalogSettings,
    },
    Drive {
        /// 歪みの入力ゲイン (dB)。0 で歪みなし。
        drive_db: f32,
        distortion: Distortion,
    },
    Crush {
        /// ビット数 (1..=16)。0 でオフ。
        crush_bits: u8,
        /// サンプルレート (Hz)。0 でオフ。
        crush_rate_hz: f32,
    },
    Filter {
        filter: Filter,
        cutoff_hz: f32,
        /// レゾナンス (0..=1)。
        resonance: f32,
    },
    Gain {
        gain_db: f32,
    },
    Eq(EqSettings),
    Saturator {
        sat_shape: SatShape,
        /// 歪ませる前のゲイン (dB)。
        sat_drive_db: f32,
        /// 歪ませたあとのゲイン (dB)。
        sat_output_db: f32,
        /// 歪ませた音の割合 (0..=1)。
        sat_mix: f32,
    },
    Delay(DelaySettings),
    Reverb(ReverbSettings),
    Chorus(ChorusSettings),
    Compressor {
        /// 大きさを測る音 (鍵) のトラック。なければ、自分に入ってくる音。測るのは、そのトラックのチェーンを出たところ
        /// (音量・パン・ミュート・ソロの前)。
        key: Option<TrackId>,
        #[serde(flatten)]
        compressor: CompressorSettings,
    },
    Limiter(LimiterSettings),
    Scale(ScaleSettings),
    Chord(ChordSettings),
    Arpeggiator(ArpeggiatorSettings),
}

/// 項目の多いデバイスの設定値を、項目とパラメータの対応 1 つから作る (型、`PARAMS`、読み、書き)。
/// 項目の名前は、JSON でも画面でも、パラメータの名前と同じ。
macro_rules! settings {
    ($(#[$doc:meta])* $name:ident $([$($before:ident)*])?; $($param:ident $field:ident: $type:ident $variant:ident,)*) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub struct $name {
            $(pub $field: $type,)*
        }

        impl $name {
            /// `[]` に書いたもの (この型の外にある項目) が先に並ぶ。
            pub(crate) const PARAMS: &'static [ParamId] = &[
                $($(ParamId::$before,)*)?
                $(ParamId::$param,)*
            ];
            /// 項目がそろっているだけの値。[`DeviceSettings::default_of`] が、表の既定値を書き込む。
            const BLANK: Self = Self { $($field: settings!(@blank $variant),)* };

            /// どの値も、表の既定値。
            #[must_use]
            pub fn initial() -> Self {
                let mut own = Self::BLANK;
                for param in Self::PARAMS {
                    own.write(*param, param.descriptor().default);
                }
                own
            }

            pub(crate) fn get(&self, param: ParamId) -> Option<ParamValue> {
                match param {
                    $(ParamId::$param => Some(ParamValue::$variant(self.$field)),)*
                    _ => None,
                }
            }

            pub(crate) fn write(&mut self, param: ParamId, value: ParamValue) -> bool {
                match (param, value) {
                    $((ParamId::$param, ParamValue::$variant(value)) => self.$field = value,)*
                    _ => return false,
                }
                true
            }
        }
    };
    (@blank Number) => { 0.0 };
    (@blank BandSwitch) => { BandSwitch::Disabled };
    (@blank DelaySync) => { DelaySync::Free };
    (@blank DelayMode) => { DelayMode::Stereo };
    (@blank Detector) => { Detector::Peak };
    (@blank FmShape) => { FmShape::Smooth };
    (@blank WaveTable) => { WaveTable::Shapes };
    (@blank AnalogWave) => { AnalogWave::Sawtooth };
    (@blank AnalogFilter) => { AnalogFilter::Lp12 };
    (@blank SampleMode) => { SampleMode::Gated };
    (@blank ScaleRoot) => { ScaleRoot::C };
    (@blank ScaleType) => { ScaleType::Chromatic };
    (@blank ScaleOutside) => { ScaleOutside::Nearest };
    (@blank ArpStyle) => { ArpStyle::Up };
}

settings! {
    /// サンプラーの設定値。音源がサンプラーでないあいだも、覚えている。
    SamplerSettings [Instrument];
    SmpStart smp_start: f32 Number,
    SmpEnd smp_end: f32 Number,
    SmpRoot smp_root: f32 Number,
    SmpFine smp_fine: f32 Number,
    SmpMode smp_mode: SampleMode SampleMode,
    SmpReverse smp_reverse: BandSwitch BandSwitch,
    SmpLoop smp_loop: BandSwitch BandSwitch,
    SmpLoopStart smp_loop_start: f32 Number,
    SmpLoopEnd smp_loop_end: f32 Number,
    SmpLoopFadeMs smp_loop_fade_ms: f32 Number,
    SmpAttackMs smp_attack_ms: f32 Number,
    SmpDecayMs smp_decay_ms: f32 Number,
    SmpSustain smp_sustain: f32 Number,
    SmpReleaseMs smp_release_ms: f32 Number,
    SmpGainDb smp_gain_db: f32 Number,
}

settings! {
    /// FM の設定値。音源が FM でないあいだも、覚えている。
    FmSettings;
    FmRatio fm_ratio: f32 Number,
    FmFine fm_fine: f32 Number,
    FmIndex fm_index: f32 Number,
    FmShape fm_shape: FmShape FmShape,
    FmAttackMs fm_attack_ms: f32 Number,
    FmDecayMs fm_decay_ms: f32 Number,
    FmSustain fm_sustain: f32 Number,
}

settings! {
    /// ウェーブテーブルの設定値。音源がウェーブテーブルでないあいだも、覚えている。
    WavetableSettings;
    WtTable wt_table: WaveTable WaveTable,
    WtPosition wt_position: f32 Number,
    WtWarp wt_warp: f32 Number,
    WtAmount wt_amount: f32 Number,
    WtAttackMs wt_attack_ms: f32 Number,
    WtDecayMs wt_decay_ms: f32 Number,
    WtSustain wt_sustain: f32 Number,
}

settings! {
    /// アナログシンセの設定値。音源がアナログでないあいだも、覚えている。
    AnalogSettings;
    AnWave1 an_wave1: AnalogWave AnalogWave,
    AnWave2 an_wave2: AnalogWave AnalogWave,
    AnLevel2 an_level2: f32 Number,
    AnSemi2 an_semi2: f32 Number,
    AnFine2 an_fine2: f32 Number,
    AnWidth an_width: f32 Number,
    AnSub an_sub: f32 Number,
    AnNoise an_noise: f32 Number,
    AnFilter an_filter: AnalogFilter AnalogFilter,
    AnCutoffHz an_cutoff_hz: f32 Number,
    AnResonance an_resonance: f32 Number,
    AnDriveDb an_drive_db: f32 Number,
    AnTrack an_track: f32 Number,
    AnAmount an_amount: f32 Number,
    AnAttackMs an_attack_ms: f32 Number,
    AnDecayMs an_decay_ms: f32 Number,
    AnSustain an_sustain: f32 Number,
}

const INSTRUMENT_PARAM_COUNT: usize = SamplerSettings::PARAMS.len()
    + FmSettings::PARAMS.len()
    + WavetableSettings::PARAMS.len()
    + AnalogSettings::PARAMS.len();

/// 音源のデバイスのパラメータ: サンプラーのもの (音源の種類が先頭) のあとに、FM、ウェーブテーブル、アナログのもの。
const INSTRUMENT_PARAMS: &[ParamId] = &joined([
    SamplerSettings::PARAMS,
    FmSettings::PARAMS,
    WavetableSettings::PARAMS,
    AnalogSettings::PARAMS,
]);

/// `lists` を順につなげる。長さが合わなければ、コンパイルが通らない (定数の中だけで使う)。
#[expect(
    clippy::indexing_slicing,
    reason = "定数の計算なので、はみ出せばコンパイルが通らない"
)]
const fn joined(lists: [&[ParamId]; 4]) -> [ParamId; INSTRUMENT_PARAM_COUNT] {
    let mut all = [ParamId::Instrument; INSTRUMENT_PARAM_COUNT];
    let (mut at, mut list) = (0, 0);
    while list < lists.len() {
        let mut own = 0;
        while own < lists[list].len() {
            all[at] = lists[list][own];
            at += 1;
            own += 1;
        }
        list += 1;
    }
    all
}

settings! {
    /// ドラムのパッド ([`crate::Pad`]) だけが持つ設定値。サンプラーと同じものは [`SamplerSettings`]。
    PadSettings;
    PadPan pad_pan: f32 Number,
    PadMute pad_mute: BandSwitch BandSwitch,
    PadChoke pad_choke: f32 Number,
}

settings! {
    /// EQ の設定値。バンドは低いほうから、ローカット、ローシェルフ、ベル 1、ベル 2、ハイシェルフ、ハイカット。
    EqSettings;
    EqLowCut eq_low_cut: BandSwitch BandSwitch,
    EqLowCutHz eq_low_cut_hz: f32 Number,
    EqLowCutQ eq_low_cut_q: f32 Number,
    EqLowShelf eq_low_shelf: BandSwitch BandSwitch,
    EqLowShelfHz eq_low_shelf_hz: f32 Number,
    EqLowShelfDb eq_low_shelf_db: f32 Number,
    EqLowShelfQ eq_low_shelf_q: f32 Number,
    EqBell1 eq_bell1: BandSwitch BandSwitch,
    EqBell1Hz eq_bell1_hz: f32 Number,
    EqBell1Db eq_bell1_db: f32 Number,
    EqBell1Q eq_bell1_q: f32 Number,
    EqBell2 eq_bell2: BandSwitch BandSwitch,
    EqBell2Hz eq_bell2_hz: f32 Number,
    EqBell2Db eq_bell2_db: f32 Number,
    EqBell2Q eq_bell2_q: f32 Number,
    EqHighShelf eq_high_shelf: BandSwitch BandSwitch,
    EqHighShelfHz eq_high_shelf_hz: f32 Number,
    EqHighShelfDb eq_high_shelf_db: f32 Number,
    EqHighShelfQ eq_high_shelf_q: f32 Number,
    EqHighCut eq_high_cut: BandSwitch BandSwitch,
    EqHighCutHz eq_high_cut_hz: f32 Number,
    EqHighCutQ eq_high_cut_q: f32 Number,
}

settings! {
    /// ディレイの設定値。
    DelaySettings;
    DelaySync delay_sync: DelaySync DelaySync,
    DelayTimeMs delay_time_ms: f32 Number,
    DelayOffsetMs delay_offset_ms: f32 Number,
    DelayMode delay_mode: DelayMode DelayMode,
    DelayFeedback delay_feedback: f32 Number,
    DelayLowCutHz delay_low_cut_hz: f32 Number,
    DelayHighCutHz delay_high_cut_hz: f32 Number,
    DelayMix delay_mix: f32 Number,
}

settings! {
    /// リバーブの設定値。
    ReverbSettings;
    ReverbSize reverb_size: f32 Number,
    ReverbDecayS reverb_decay_s: f32 Number,
    ReverbDamping reverb_damping: f32 Number,
    ReverbPreDelayMs reverb_pre_delay_ms: f32 Number,
    ReverbWidth reverb_width: f32 Number,
    ReverbMix reverb_mix: f32 Number,
}

settings! {
    /// コーラスの設定値。
    ChorusSettings;
    ChorusRateHz chorus_rate_hz: f32 Number,
    ChorusDepthMs chorus_depth_ms: f32 Number,
    ChorusVoices chorus_voices: f32 Number,
    ChorusSpread chorus_spread: f32 Number,
    ChorusDryBelowHz chorus_dry_below_hz: f32 Number,
    ChorusMix chorus_mix: f32 Number,
}

settings! {
    /// コンプレッサーの設定値 (鍵のほか)。
    CompressorSettings;
    CompThresholdDb comp_threshold_db: f32 Number,
    CompRatio comp_ratio: f32 Number,
    CompKneeDb comp_knee_db: f32 Number,
    CompAttackMs comp_attack_ms: f32 Number,
    CompReleaseMs comp_release_ms: f32 Number,
    CompLookaheadMs comp_lookahead_ms: f32 Number,
    CompDetector comp_detector: Detector Detector,
    CompLink comp_link: f32 Number,
    CompKeyLowCut comp_key_low_cut: BandSwitch BandSwitch,
    CompKeyLowCutHz comp_key_low_cut_hz: f32 Number,
    CompKeyHighCut comp_key_high_cut: BandSwitch BandSwitch,
    CompKeyHighCutHz comp_key_high_cut_hz: f32 Number,
    CompMakeupDb comp_makeup_db: f32 Number,
    CompMix comp_mix: f32 Number,
}

settings! {
    /// リミッターの設定値。
    LimiterSettings;
    LimInputDb lim_input_db: f32 Number,
    LimCeilingDb lim_ceiling_db: f32 Number,
    LimReleaseMs lim_release_ms: f32 Number,
}

settings! {
    /// スケールの設定値。
    ScaleSettings;
    ScaleTranspose scale_transpose: f32 Number,
    ScaleRoot scale_root: ScaleRoot ScaleRoot,
    ScaleType scale_type: ScaleType ScaleType,
    ScaleOutside scale_outside: ScaleOutside ScaleOutside,
}

settings! {
    /// コードの設定値。足す音 6 つの、半音の数と強さ。
    ChordSettings;
    Chord1 chord1: f32 Number,
    Chord1Vel chord1_vel: f32 Number,
    Chord2 chord2: f32 Number,
    Chord2Vel chord2_vel: f32 Number,
    Chord3 chord3: f32 Number,
    Chord3Vel chord3_vel: f32 Number,
    Chord4 chord4: f32 Number,
    Chord4Vel chord4_vel: f32 Number,
    Chord5 chord5: f32 Number,
    Chord5Vel chord5_vel: f32 Number,
    Chord6 chord6: f32 Number,
    Chord6Vel chord6_vel: f32 Number,
}

impl ChordSettings {
    /// 足す音: 半音の数と、強さに掛ける割合。画面の順。足さないもの (0) も含む。
    #[must_use]
    pub const fn added(&self) -> [(f32, f32); MAX_CHORD_NOTES] {
        [
            (self.chord1, self.chord1_vel),
            (self.chord2, self.chord2_vel),
            (self.chord3, self.chord3_vel),
            (self.chord4, self.chord4_vel),
            (self.chord5, self.chord5_vel),
            (self.chord6, self.chord6_vel),
        ]
    }
}

settings! {
    /// アルペジエーターの設定値。
    ArpeggiatorSettings;
    ArpRate arp_rate: DelaySync DelaySync,
    ArpStyle arp_style: ArpStyle ArpStyle,
    ArpGate arp_gate: f32 Number,
    ArpOctaves arp_octaves: f32 Number,
    ArpHold arp_hold: BandSwitch BandSwitch,
    ArpRetrigger arp_retrigger: BandSwitch BandSwitch,
    ArpSeed arp_seed: f32 Number,
}

/// 数を、ビット数 (0..=255 の整数) として読む。整数でなければ `None`。
fn whole_u8(number: f32) -> Option<u8> {
    (0..=u8::MAX).find(|whole| f32::from(*whole) == number)
}

impl DeviceSettings {
    #[must_use]
    pub const fn kind(&self) -> DeviceKind {
        match self {
            Self::Instrument { .. } => DeviceKind::Instrument,
            Self::Drive { .. } => DeviceKind::Drive,
            Self::Crush { .. } => DeviceKind::Crush,
            Self::Filter { .. } => DeviceKind::Filter,
            Self::Gain { .. } => DeviceKind::Gain,
            Self::Eq(_) => DeviceKind::Eq,
            Self::Saturator { .. } => DeviceKind::Saturator,
            Self::Delay(_) => DeviceKind::Delay,
            Self::Reverb(_) => DeviceKind::Reverb,
            Self::Chorus(_) => DeviceKind::Chorus,
            Self::Compressor { .. } => DeviceKind::Compressor,
            Self::Limiter(_) => DeviceKind::Limiter,
            Self::Scale(_) => DeviceKind::Scale,
            Self::Chord(_) => DeviceKind::Chord,
            Self::Arpeggiator(_) => DeviceKind::Arpeggiator,
        }
    }

    /// 新しく挿した `kind` のデバイスの設定値。どの値も、表の既定値 ([`crate::ParamDescriptor::default`])。
    #[must_use]
    pub fn default_of(kind: DeviceKind) -> Self {
        let mut settings = match kind {
            DeviceKind::Instrument => Self::Instrument {
                instrument: Instrument::Saw,
                sample: None,
                sampler: SamplerSettings::BLANK,
                fm: FmSettings::BLANK,
                wavetable: WavetableSettings::BLANK,
                analog: AnalogSettings::BLANK,
            },
            DeviceKind::Drive => Self::Drive {
                drive_db: 0.0,
                distortion: Distortion::Fold,
            },
            DeviceKind::Crush => Self::Crush {
                crush_bits: 0,
                crush_rate_hz: 0.0,
            },
            DeviceKind::Filter => Self::Filter {
                filter: Filter::Off,
                cutoff_hz: 0.0,
                resonance: 0.0,
            },
            DeviceKind::Gain => Self::Gain { gain_db: 0.0 },
            DeviceKind::Eq => Self::Eq(EqSettings::BLANK),
            DeviceKind::Saturator => Self::Saturator {
                sat_shape: SatShape::Tanh,
                sat_drive_db: 0.0,
                sat_output_db: 0.0,
                sat_mix: 0.0,
            },
            DeviceKind::Delay => Self::Delay(DelaySettings::BLANK),
            DeviceKind::Reverb => Self::Reverb(ReverbSettings::BLANK),
            DeviceKind::Chorus => Self::Chorus(ChorusSettings::BLANK),
            DeviceKind::Compressor => Self::Compressor {
                key: None,
                compressor: CompressorSettings::BLANK,
            },
            DeviceKind::Limiter => Self::Limiter(LimiterSettings::BLANK),
            DeviceKind::Scale => Self::Scale(ScaleSettings::BLANK),
            DeviceKind::Chord => Self::Chord(ChordSettings::BLANK),
            DeviceKind::Arpeggiator => Self::Arpeggiator(ArpeggiatorSettings::BLANK),
        };
        for param in kind.params() {
            settings.write(*param, param.descriptor().default);
        }
        settings
    }

    /// 音源が覚えている、サンプラーのアセット。
    #[must_use]
    pub const fn sample(&self) -> Option<AssetId> {
        match self {
            Self::Instrument { sample, .. } => *sample,
            Self::Drive { .. }
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain { .. }
            | Self::Eq(_)
            | Self::Delay(_)
            | Self::Reverb(_)
            | Self::Chorus(_)
            | Self::Compressor { .. }
            | Self::Limiter(_)
            | Self::Scale(_)
            | Self::Chord(_)
            | Self::Arpeggiator(_)
            | Self::Saturator { .. } => None,
        }
    }

    /// 鍵にしているトラック (自分の入力なら `None`)。
    #[must_use]
    pub const fn key(&self) -> Option<TrackId> {
        match self {
            Self::Compressor { key, .. } => *key,
            Self::Instrument { .. }
            | Self::Drive { .. }
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain { .. }
            | Self::Eq(_)
            | Self::Delay(_)
            | Self::Reverb(_)
            | Self::Chorus(_)
            | Self::Limiter(_)
            | Self::Scale(_)
            | Self::Chord(_)
            | Self::Arpeggiator(_)
            | Self::Saturator { .. } => None,
        }
    }

    /// [`Self::key`] の置き場所。鍵のないデバイスなら `None`。鍵を書き換えるところは、どれもここを通す: 鍵のあるデバイスが増えても、
    /// 複製・削除・取り消しのどれかだけが取り残されることはない。
    pub(crate) const fn key_mut(&mut self) -> Option<&mut Option<TrackId>> {
        match self {
            Self::Compressor { key, .. } => Some(key),
            Self::Instrument { .. }
            | Self::Drive { .. }
            | Self::Crush { .. }
            | Self::Filter { .. }
            | Self::Gain { .. }
            | Self::Eq(_)
            | Self::Delay(_)
            | Self::Reverb(_)
            | Self::Chorus(_)
            | Self::Limiter(_)
            | Self::Scale(_)
            | Self::Chord(_)
            | Self::Arpeggiator(_)
            | Self::Saturator { .. } => None,
        }
    }

    /// `param` の値。このデバイスにないパラメータなら `None`。
    #[must_use]
    pub fn get(&self, param: ParamId) -> Option<ParamValue> {
        match (self, param) {
            (Self::Instrument { instrument, .. }, ParamId::Instrument) => {
                Some((*instrument).into())
            }
            (
                Self::Instrument {
                    sampler,
                    fm,
                    wavetable,
                    analog,
                    ..
                },
                param,
            ) => {
                let own = sampler.get(param).or_else(|| fm.get(param));
                let own = own.or_else(|| wavetable.get(param));
                own.or_else(|| analog.get(param))
            }
            (Self::Drive { drive_db, .. }, ParamId::DriveDb) => Some((*drive_db).into()),
            (Self::Drive { distortion, .. }, ParamId::Distortion) => Some((*distortion).into()),
            (Self::Crush { crush_bits, .. }, ParamId::CrushBits) => Some((*crush_bits).into()),
            (Self::Crush { crush_rate_hz, .. }, ParamId::CrushRateHz) => {
                Some((*crush_rate_hz).into())
            }
            (Self::Filter { filter, .. }, ParamId::Filter) => Some((*filter).into()),
            (Self::Filter { cutoff_hz, .. }, ParamId::CutoffHz) => Some((*cutoff_hz).into()),
            (Self::Filter { resonance, .. }, ParamId::Resonance) => Some((*resonance).into()),
            (Self::Gain { gain_db }, ParamId::GainDb) => Some((*gain_db).into()),
            (Self::Eq(eq), param) => eq.get(param),
            (Self::Delay(delay), param) => delay.get(param),
            (Self::Reverb(reverb), param) => reverb.get(param),
            (Self::Chorus(chorus), param) => chorus.get(param),
            (Self::Compressor { compressor, .. }, param) => compressor.get(param),
            (Self::Limiter(limiter), param) => limiter.get(param),
            (Self::Scale(scale), param) => scale.get(param),
            (Self::Chord(chord), param) => chord.get(param),
            (Self::Arpeggiator(arp), param) => arp.get(param),
            (Self::Saturator { sat_shape, .. }, ParamId::SatShape) => Some((*sat_shape).into()),
            (Self::Saturator { sat_drive_db, .. }, ParamId::SatDriveDb) => {
                Some((*sat_drive_db).into())
            }
            (Self::Saturator { sat_output_db, .. }, ParamId::SatOutputDb) => {
                Some((*sat_output_db).into())
            }
            (Self::Saturator { sat_mix, .. }, ParamId::SatMix) => Some((*sat_mix).into()),
            (
                Self::Drive { .. }
                | Self::Crush { .. }
                | Self::Filter { .. }
                | Self::Gain { .. }
                | Self::Saturator { .. },
                _,
            ) => None,
        }
    }

    /// `param` に `value` を書く。書けたら `true` (このデバイスのパラメータで、値の種類が合っているとき)。
    /// 範囲は見ない ([`DeviceSettings::set`] が見る)。
    fn write(&mut self, param: ParamId, value: ParamValue) -> bool {
        use ParamValue::Number;
        match (self, param, value) {
            (
                Self::Instrument { instrument, .. },
                ParamId::Instrument,
                ParamValue::Instrument(v),
            ) => *instrument = v,
            (
                Self::Instrument {
                    sampler,
                    fm,
                    wavetable,
                    analog,
                    ..
                },
                param,
                value,
            ) => {
                return sampler.write(param, value)
                    || fm.write(param, value)
                    || wavetable.write(param, value)
                    || analog.write(param, value);
            }
            (Self::Drive { drive_db, .. }, ParamId::DriveDb, Number(v)) => *drive_db = v,
            (Self::Drive { distortion, .. }, ParamId::Distortion, ParamValue::Distortion(v)) => {
                *distortion = v;
            }
            (Self::Crush { crush_bits, .. }, ParamId::CrushBits, Number(v)) => {
                let Some(bits) = whole_u8(v) else {
                    return false;
                };
                *crush_bits = bits;
            }
            (Self::Crush { crush_rate_hz, .. }, ParamId::CrushRateHz, Number(v)) => {
                *crush_rate_hz = v;
            }
            (Self::Filter { filter, .. }, ParamId::Filter, ParamValue::Filter(v)) => *filter = v,
            (Self::Filter { cutoff_hz, .. }, ParamId::CutoffHz, Number(v)) => *cutoff_hz = v,
            (Self::Filter { resonance, .. }, ParamId::Resonance, Number(v)) => *resonance = v,
            (Self::Gain { gain_db }, ParamId::GainDb, Number(v)) => *gain_db = v,
            (Self::Eq(eq), param, value) => return eq.write(param, value),
            (Self::Delay(delay), param, value) => return delay.write(param, value),
            (Self::Reverb(reverb), param, value) => return reverb.write(param, value),
            (Self::Chorus(chorus), param, value) => return chorus.write(param, value),
            (Self::Compressor { compressor, .. }, param, value) => {
                return compressor.write(param, value);
            }
            (Self::Limiter(limiter), param, value) => return limiter.write(param, value),
            (Self::Scale(scale), param, value) => return scale.write(param, value),
            (Self::Chord(chord), param, value) => return chord.write(param, value),
            (Self::Arpeggiator(arp), param, value) => return arp.write(param, value),
            (Self::Saturator { sat_shape, .. }, ParamId::SatShape, ParamValue::SatShape(v)) => {
                *sat_shape = v;
            }
            (Self::Saturator { sat_drive_db, .. }, ParamId::SatDriveDb, Number(v)) => {
                *sat_drive_db = v;
            }
            (Self::Saturator { sat_output_db, .. }, ParamId::SatOutputDb, Number(v)) => {
                *sat_output_db = v;
            }
            (Self::Saturator { sat_mix, .. }, ParamId::SatMix, Number(v)) => *sat_mix = v,
            _ => return false,
        }
        true
    }

    /// `param` を `value` にする。値は、書かれたとおりに入る (0 の符号も)。
    ///
    /// # Errors
    ///
    /// このデバイスにないパラメータのとき、値が表の範囲 ([`crate::ParamDescriptor::check`]) に入らないとき。
    /// その場合、何も変わらない。
    pub fn set(&mut self, param: ParamId, value: ParamValue) -> Result<(), ParamError> {
        let device = self.kind();
        if self.get(param).is_none() {
            return Err(ParamError::NoSuchParam { device, param });
        }
        param.check(value)?;
        if self.write(param, value) {
            Ok(())
        } else {
            Err(ParamError::NoSuchParam { device, param })
        }
    }

    /// すべてのパラメータが、表の範囲に入っているか。
    ///
    /// # Errors
    ///
    /// 入っていない最初の 1 つ。
    pub fn check(&self) -> Result<(), ParamError> {
        let mut values = self.kind().params().iter();
        values.try_for_each(|param| self.get(*param).map_or(Ok(()), |value| param.check(value)))
    }
}

impl PartialEq for DeviceSettings {
    /// 小数をビットまで見る ([`SameBits`])。
    fn eq(&self, other: &Self) -> bool {
        let kind = self.kind();
        kind == other.kind()
            && self.sample() == other.sample()
            && self.key() == other.key()
            && kind
                .params()
                .iter()
                .all(|param| match (self.get(*param), other.get(*param)) {
                    (Some(mine), Some(theirs)) => mine.same_bits(&theirs),
                    _ => false,
                })
    }
}

/// チェーンの中のデバイス 1 つ。JSON では、`id`・`bypassed` と同じ階層に `kind` と設定値が並ぶ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Device {
    pub id: DeviceId,
    /// バイパス中は、音がこのデバイスを素通りする (遅れのあるデバイスは、同じだけ遅らせて通す)。
    pub bypassed: bool,
    #[serde(flatten)]
    pub settings: DeviceSettings,
}

impl Device {
    /// 既定値の `kind` のデバイス。
    #[must_use]
    pub fn new(id: DeviceId, kind: DeviceKind) -> Self {
        Self {
            id,
            bypassed: false,
            settings: DeviceSettings::default_of(kind),
        }
    }

    #[must_use]
    pub const fn kind(&self) -> DeviceKind {
        self.settings.kind()
    }
}

/// チェーンの決まりに反する操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChainError {
    /// 音源を、挿す・消す・動かす・バイパスする操作。
    #[error(
        "a track always has exactly one instrument: it cannot be inserted, removed, moved or bypassed \
         (choose the sound with device-set-param <track> <device> instrument <saw|kick|hat|sampler|drums|fm|wavetable|analog>)"
    )]
    InstrumentIsFixed,
    #[error(
        "a chain holds at most {MAX_EFFECTS_PER_TRACK} note devices and effects ({MAX_DEVICES_PER_TRACK} devices with the instrument of a track): \
         remove a device before inserting another"
    )]
    Full,
    /// 長い履歴を持つデバイスが、プロジェクト全体で多すぎる ([`MAX_HISTORY_DEVICES`])。
    #[error(
        "a project holds at most {MAX_HISTORY_DEVICES} delays, reverbs and choruses, because each keeps past sound in memory: \
         remove one before inserting another, or share one on a return (return-add, send-set)"
    )]
    TooManyHistories,
    /// エフェクトを置けない位置。`first` から `last` までが、いま置ける位置。
    #[error(
        "an effect goes at position {first} to {last}, found {position} (the effects of a track come after its instrument)"
    )]
    NoSuchPosition {
        position: usize,
        first: usize,
        last: usize,
    },
    /// ノートのデバイスを置けない位置。`first` から `last` までが、いま置ける位置。
    #[error(
        "a note device goes at position {first} to {last}, found {position} (note devices come before the instrument)"
    )]
    NoSuchNotePosition {
        position: usize,
        first: usize,
        last: usize,
    },
    /// 音源のないチェーン (オーディオトラック・リターン・グループ・マスター) に、ノートのデバイス。
    #[error("only a track with an instrument plays notes: an audio track, a return, a group or the master has no place for a note device")]
    NoPlaceForNotes,
    /// トラックのチェーンに、音源がない (ファイルや履歴から来たトラック)。
    #[error("the device chain of a track has exactly one instrument, not bypassed")]
    NoInstrument,
    /// 3 つの部分の順に並んでいない (ファイルや履歴から来たトラック)。
    #[error("a device chain is note devices, then the instrument, then effects")]
    OutOfOrder,
    /// リターンかグループかマスターのチェーンに、音源がある (ファイルや履歴から来たもの)。
    #[error("only a track has an instrument, not a return, a group or the master")]
    NoPlaceForInstrument,
}

/// `chains` (プロジェクトのすべてのチェーン) の、長い履歴を持つデバイスが、多すぎないか。
///
/// # Errors
///
/// 多すぎるとき。場所は、はじめて上限を超えたチェーンの持ち主。
pub(crate) fn check_histories<'a>(
    chains: impl IntoIterator<Item = (Host<usize>, &'a [Device])>,
) -> Result<(), (Host<usize>, ChainError)> {
    let mut count = 0;
    for (host, chain) in chains {
        let kinds = chain.iter().map(Device::kind);
        count += kinds.filter(|kind| kind.keeps_history()).count();
        if count > MAX_HISTORY_DEVICES {
            return Err((host, ChainError::TooManyHistories));
        }
    }
    Ok(())
}

/// `devices` のうち、`part` のデバイスが入れる位置 (0 始まり。`first` から `last` まで)。`devices` は、入れるデバイスを除いた並び。
/// 音源は動かせず、音源のないトラックにはノートのデバイスの場所がない。
///
/// # Errors
///
/// 上の 2 つのどちらか。
pub(crate) fn places(
    plays: bool,
    devices: &[Device],
    part: ChainPart,
) -> Result<(usize, usize), ChainError> {
    let before = |part: ChainPart| devices.partition_point(|own| own.kind().part() < part);
    match part {
        ChainPart::Instrument => Err(ChainError::InstrumentIsFixed),
        ChainPart::Notes if !plays => Err(ChainError::NoPlaceForNotes),
        ChainPart::Notes => Ok((0, before(ChainPart::Instrument))),
        ChainPart::Audio => Ok((before(ChainPart::Audio), devices.len())),
    }
}

/// `kind` のデバイスを、`devices` (そのデバイスを除いた並び) の位置 `position` (1 始まり) に入れてよいか。
///
/// # Errors
///
/// 入れると並びが崩れるとき、位置がないとき。
pub(crate) fn check_place(
    plays: bool,
    devices: &[Device],
    kind: DeviceKind,
    position: usize,
) -> Result<(), ChainError> {
    let part = kind.part();
    let (first, last) = places(plays, devices, part)?;
    let (first, last) = (first + 1, last + 1);
    if (first..=last).contains(&position) {
        return Ok(());
    }
    Err(match part {
        ChainPart::Notes => ChainError::NoSuchNotePosition {
            position,
            first,
            last,
        },
        ChainPart::Instrument | ChainPart::Audio => ChainError::NoSuchPosition {
            position,
            first,
            last,
        },
    })
}

/// もう 1 つ挿せるか。
///
/// # Errors
///
/// 上限 ([`MAX_EFFECTS_PER_TRACK`]) まであるとき。
pub(crate) fn check_room(devices: &[Device]) -> Result<(), ChainError> {
    let fixed = devices
        .iter()
        .filter(|own| own.kind() == DeviceKind::Instrument);
    if devices.len() - fixed.count() >= MAX_EFFECTS_PER_TRACK {
        return Err(ChainError::Full);
    }
    Ok(())
}

/// 並びが、チェーンの決まり (モジュール先頭) どおりか。
///
/// # Errors
///
/// 決まりに反するとき。場所は、はじめて反したデバイスの番号 (1 始まり)。
pub(crate) fn check_order(plays: bool, devices: &[Device]) -> Result<(), (usize, ChainError)> {
    let mut instruments = 0;
    let mut reached = ChainPart::Notes;
    for (number, device) in (1..).zip(devices) {
        let part = device.kind().part();
        let error = match part {
            ChainPart::Instrument if !plays => Some(ChainError::NoPlaceForInstrument),
            ChainPart::Notes if !plays => Some(ChainError::NoPlaceForNotes),
            ChainPart::Instrument if device.bypassed => Some(ChainError::NoInstrument),
            ChainPart::Instrument if instruments > 0 => Some(ChainError::InstrumentIsFixed),
            _ if part < reached => Some(ChainError::OutOfOrder),
            ChainPart::Audio if plays && instruments == 0 => {
                let later = devices
                    .iter()
                    .any(|own| own.kind() == DeviceKind::Instrument);
                Some(if later {
                    ChainError::OutOfOrder
                } else {
                    ChainError::NoInstrument
                })
            }
            _ => None,
        };
        if let Some(error) = error {
            return Err((number, error));
        }
        instruments += usize::from(part == ChainPart::Instrument);
        reached = part;
    }
    if plays && instruments == 0 {
        return Err((devices.len().max(1), ChainError::NoInstrument));
    }
    let most = MAX_EFFECTS_PER_TRACK + instruments;
    if devices.len() > most {
        return Err((most + 1, ChainError::Full));
    }
    Ok(())
}

/// チェーン全体が決まりどおりか (コマンドを通らずに来たトラックのためのもの)。
///
/// # Errors
///
/// 並びが崩れている、音源がない・2 つある、多すぎる、値が範囲の外、のどれか。場所は、デバイスの番号 (1 始まり)。
/// `plays` は、音源のあるチェーンか (トラックだけ)。
pub(crate) fn check_chain(plays: bool, devices: &[Device]) -> Result<(), (usize, String)> {
    check_order(plays, devices).map_err(|(number, error)| (number, error.to_string()))?;
    for (index, device) in devices.iter().enumerate() {
        if let Err(error) = device.settings.check() {
            return Err((index + 1, error.to_string()));
        }
    }
    Ok(())
}
