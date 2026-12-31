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

use crate::assets::AssetSlot;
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

/// 設定値の項目 1 つ。型 (数か、選択肢のどれか) が、入る値の種類を決める。
pub(crate) trait Held: Sized {
    /// 項目がそろっているだけの値。すぐに、表の既定値を書き込む。
    const BLANK: Self;

    /// `value` を入れる。種類が合わなければ、何もせずに `false`。範囲は見ない。
    fn put(&mut self, value: ParamValue) -> bool;
}

impl Held for f32 {
    const BLANK: Self = 0.0;

    fn put(&mut self, value: ParamValue) -> bool {
        value.number().map(|number| *self = number).is_some()
    }
}

/// 整数でなければ、入らない。
impl Held for u8 {
    const BLANK: Self = 0;

    fn put(&mut self, value: ParamValue) -> bool {
        let whole = value
            .number()
            .and_then(|number| (0..=Self::MAX).find(|whole| f32::from(*whole) == number));
        whole.map(|whole| *self = whole).is_some()
    }
}

/// パラメータの並び `lists` の、長さの合計。
const fn total(mut lists: &[&[ParamId]]) -> usize {
    let mut sum = 0;
    while let [first, rest @ ..] = lists {
        sum += first.len();
        lists = rest;
    }
    sum
}

/// `lists` を順につなげる。`N` が [`total`] でなければ、コンパイルが通らない (定数の中だけで使う)。
#[expect(
    clippy::indexing_slicing,
    reason = "定数の計算なので、はみ出せばコンパイルが通らない"
)]
const fn joined<const N: usize>(mut lists: &[&[ParamId]]) -> [ParamId; N] {
    let mut all = [ParamId::Instrument; N];
    let mut at = 0;
    while let [first, rest @ ..] = lists {
        let mut own = 0;
        while own < first.len() {
            all[at] = first[own];
            at += 1;
            own += 1;
        }
        lists = rest;
    }
    all
}

/// デバイスの種類 1 つの、長い履歴を持つか。
macro_rules! keeps {
    (long) => {
        true
    };
    (none) => {
        false
    };
}

/// デバイスの表から、種類 ([`DeviceKind`]) と設定値 ([`DeviceSettings`])、その対応をすべて作る。
///
/// 1 行は: 説明、型での名前、JSON と CLI での名前、画面での名前、チェーンの部分、長い履歴を持つか、設定値。
/// 設定値は、項目をまとめた型 1 つ `(EqSettings)` か、その場に書く `{ [値] [asset 音: 場所] [track 鍵] [まとめた型] }`。
/// 項目の名前は、JSON でも画面でも、パラメータの名前と同じ。
macro_rules! devices {
    ($(
        $(#[$doc:meta])*
        $kind:ident $name:literal $label:literal $part:ident history:$history:ident
        $(($whole:ident))?
        $({
            [$($(#[$field_doc:meta])* $param:ident $field:ident: $type:ident,)*]
            [$($(#[$asset_doc:meta])* asset $asset:ident: $slot:ident,)*]
            [$($(#[$track_doc:meta])* track $track:ident)?]
            [$($(#[$group_doc:meta])* $group:ident: $group_type:ident,)*]
        })?,
    )*) => {
        /// デバイスの種類。
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        #[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
        pub enum DeviceKind {
            $($(#[$doc])* #[serde(rename = $name)] #[cfg_attr(feature = "cli", value(name = $name))] $kind,)*
        }

        impl DeviceKind {
            /// すべての種類。
            pub const ALL: [Self; [$($name),*].len()] = [$(Self::$kind),*];

            /// JSON と CLI での名前。
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$kind => $name,)*
                }
            }

            /// 画面での名前。
            #[must_use]
            pub const fn label(self) -> &'static str {
                match self {
                    $(Self::$kind => $label,)*
                }
            }

            /// この種類のデバイスが持つパラメータ。
            #[must_use]
            pub const fn params(self) -> &'static [ParamId] {
                match self {
                    $(Self::$kind => {
                        const LISTS: &[&[ParamId]] = &[
                            $($whole::PARAMS,)?
                            $(&[$(ParamId::$param),*], $($group_type::PARAMS,)*)?
                        ];
                        const OWN: &[ParamId] = &joined::<{ total(LISTS) }>(LISTS);
                        OWN
                    })*
                }
            }

            /// チェーンのどの部分に入るか。
            #[must_use]
            pub const fn part(self) -> ChainPart {
                match self {
                    $(Self::$kind => ChainPart::$part,)*
                }
            }

            /// 長い履歴を持つか (プロジェクトに [`MAX_HISTORY_DEVICES`] 個まで)。
            #[must_use]
            pub const fn keeps_history(self) -> bool {
                match self {
                    $(Self::$kind => keeps!($history),)*
                }
            }
        }

        /// デバイスの設定値。variant が種類 ([`DeviceKind`]) を決める。
        #[derive(Debug, Clone, Copy, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        #[serde(tag = "kind")]
        pub enum DeviceSettings {
            $(
                #[serde(rename = $name)]
                $kind $(($whole))? $({
                    $($(#[$field_doc])* $field: $type,)*
                    $($(#[$asset_doc])* $asset: Option<AssetId>,)*
                    $($(#[$track_doc])* $track: Option<TrackId>,)?
                    $($(#[$group_doc])* #[serde(flatten)] $group: $group_type,)*
                })?,
            )*
        }

        impl DeviceSettings {
            #[must_use]
            pub const fn kind(&self) -> DeviceKind {
                match self {
                    $(Self::$kind { .. } => DeviceKind::$kind,)*
                }
            }

            /// 新しく挿した `kind` のデバイスの設定値。どの値も、表の既定値 ([`crate::ParamDescriptor::default`])。
            #[must_use]
            pub fn default_of(kind: DeviceKind) -> Self {
                let mut settings = match kind {
                    $(DeviceKind::$kind => Self::$kind $(($whole::BLANK))? $({
                        $($field: <$type as Held>::BLANK,)*
                        $($asset: None,)*
                        $($track: None,)?
                        $($group: $group_type::BLANK,)*
                    })?,)*
                };
                for param in kind.params() {
                    settings.write(*param, param.descriptor().default);
                }
                settings
            }

            /// `slot` に覚えているアセット。選んでいない音源のものも。
            #[must_use]
            pub const fn asset(&self, slot: AssetSlot) -> Option<AssetId> {
                match (self, slot) {
                    $($($((Self::$kind { $asset, .. }, AssetSlot::$slot) => *$asset,)*)?)*
                    _ => None,
                }
            }

            /// [`Self::asset`] の置き場所。その場所のないデバイスなら `None`。
            pub(crate) const fn asset_mut(&mut self, slot: AssetSlot) -> Option<&mut Option<AssetId>> {
                match (self, slot) {
                    $($($((Self::$kind { $asset, .. }, AssetSlot::$slot) => Some($asset),)*)?)*
                    _ => None,
                }
            }

            /// 鍵にしているトラック (自分の入力なら `None`)。
            #[must_use]
            pub const fn key(&self) -> Option<TrackId> {
                match self {
                    $($($(Self::$kind { $track, .. } => *$track,)?)?)*
                    _ => None,
                }
            }

            /// [`Self::key`] の置き場所。鍵のないデバイスなら `None`。鍵を書き換えるところは、どれもここを通す: 鍵のあるデバイスが増えても、
            /// 複製・削除・取り消しのどれかだけが取り残されることはない。
            pub(crate) const fn key_mut(&mut self) -> Option<&mut Option<TrackId>> {
                match self {
                    $($($(Self::$kind { $track, .. } => Some($track),)?)?)*
                    _ => None,
                }
            }

            /// `param` の値。このデバイスにないパラメータなら `None`。
            #[must_use]
            pub fn get(&self, param: ParamId) -> Option<ParamValue> {
                match self {
                    $($(Self::$kind(own) => $whole::get(own, param),)?)*
                    $($(Self::$kind { $($field,)* $($group,)* .. } => match param {
                        $(ParamId::$param => Some((*$field).into()),)*
                        _ => None$(.or_else(|| $group.get(param)))*,
                    },)?)*
                }
            }

            /// `param` に `value` を書く。書けたら `true` (このデバイスのパラメータで、値の種類が合っているとき)。
            /// 範囲は見ない ([`DeviceSettings::set`] が見る)。
            fn write(&mut self, param: ParamId, value: ParamValue) -> bool {
                match self {
                    $($(Self::$kind(own) => $whole::write(own, param, value),)?)*
                    $($(Self::$kind { $($field,)* $($group,)* .. } => match param {
                        $(ParamId::$param => $field.put(value),)*
                        _ => false $(|| $group.write(param, value))*,
                    },)?)*
                }
            }
        }
    };
}

devices! {
    /// 音源 (トラックに 1 つ。挿せない)
    Instrument "instrument" "Source" Instrument history:none {
        [Instrument instrument: Instrument,]
        [
            /// サンプラーが鳴らすアセット (なければ鳴らない)。ほかの音源を選んでいるあいだも、覚えている。
            asset sample: Sample,
            /// ウェーブテーブルの表 `own` にするアセット (なければ鳴らない)。ほかの表や音源を選んでいるあいだも、覚えている。
            asset table: Table,
        ]
        []
        [
            /// 立ち上がり・減り方・音量は、シンセ (FM、ウェーブテーブル、アナログ) でも使う。
            sampler: SamplerSettings,
            fm: FmSettings,
            wavetable: WavetableSettings,
            analog: AnalogSettings,
        ]
    },

    /// 歪み (ウェーブフォルダー / ハードクリップ)
    Drive "drive" "Drive" Audio history:none {
        [
            /// 歪みの入力ゲイン (dB)。0 で歪みなし。
            DriveDb drive_db: f32,
            Distortion distortion: Distortion,
        ] [] [] []
    },

    /// ビットクラッシャー (サンプルレートとビット数を落とす)
    Crush "crush" "Crush" Audio history:none {
        [
            /// ビット数 (1..=16)。0 でオフ。
            CrushBits crush_bits: u8,
            /// サンプルレート (Hz)。0 でオフ。
            CrushRateHz crush_rate_hz: f32,
        ] [] [] []
    },

    /// フィルター (ローパス / ハイパス / バンドパス)
    Filter "filter" "Filter" Audio history:none {
        [
            Filter filter: Filter,
            CutoffHz cutoff_hz: f32,
            /// レゾナンス (0..=1)。
            Resonance resonance: f32,
        ] [] [] []
    },

    /// 音量
    Gain "gain" "Gain" Audio history:none {
        [GainDb gain_db: f32,] [] [] []
    },

    /// イコライザー (ローカット、ローシェルフ、ベル 2 つ、ハイシェルフ、ハイカット)
    Eq "eq" "EQ" Audio history:none (EqSettings),

    /// サチュレーター (折り返し雑音を抑えた歪み。元の音と混ぜられる)。音が 38 フレーム遅れる (バイパス中も)。ほかのトラックとメトロノームも同じだけ遅らせて、そろえる
    Saturator "saturator" "Saturator" Audio history:none {
        [
            SatShape sat_shape: SatShape,
            /// 歪ませる前のゲイン (dB)。
            SatDriveDb sat_drive_db: f32,
            /// 歪ませたあとのゲイン (dB)。
            SatOutputDb sat_output_db: f32,
            /// 歪ませた音の割合 (0..=1)。
            SatMix sat_mix: f32,
        ] [] [] []
    },

    /// ディレイ (拍かミリ秒の間隔で繰り返すやまびこ。左右の行き来、100 % を超えるフィードバック)
    Delay "delay" "Delay" Audio history:long (DelaySettings),

    /// リバーブ (部屋の響き)
    Reverb "reverb" "Reverb" Audio history:long (ReverbSettings),

    /// コーラス (ゆっくり揺れる短い遅れの声を、4 つまで重ねる)
    Chorus "chorus" "Chorus" Audio history:long (ChorusSettings),

    /// コンプレッサー (大きい音を下げる。鍵は自分の入力か、device-set-key で選んだトラック)。音が 1.5 ms 遅れる (バイパス中も)
    Compressor "compressor" "Compressor" Audio history:none {
        []
        []
        [
            /// 大きさを測る音 (鍵) のトラック。なければ、自分に入ってくる音。測るのは、そのトラックのチェーンを出たところ
            /// (音量・パン・ミュート・ソロの前)。
            track key
        ]
        [compressor: CompressorSettings,]
    },

    /// リミッター (どのサンプルも天井を超えない)。音が 1.5 ms 遅れる (バイパス中も)。はじめから挿してあることはない
    Limiter "limiter" "Limiter" Audio history:none (LimiterSettings),

    /// スケール (ノートを移調して、スケールの音に合わせる)。音源の前に挿す
    Scale "scale" "Scale" Notes history:none (ScaleSettings),

    /// コード (押さえた音に、6 つまで音を足す)。音源の前に挿す
    Chord "chord" "Chord" Notes history:none (ChordSettings),

    /// アルペジエーター (押さえている音を、拍に合わせて 1 つずつ鳴らす)。音源の前に挿す
    Arpeggiator "arpeggiator" "Arpeggiator" Notes history:none (ArpeggiatorSettings),
}

impl std::fmt::Display for DeviceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// 項目の多いデバイスの設定値を、項目とパラメータの対応 1 つから作る (型、`PARAMS`、読み、書き)。
/// 項目の名前は、JSON でも画面でも、パラメータの名前と同じ。
macro_rules! settings {
    ($(#[$doc:meta])* $name:ident; $($param:ident $field:ident: $type:ident,)*) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub struct $name {
            $(pub $field: $type,)*
        }

        impl $name {
            pub(crate) const PARAMS: &'static [ParamId] = &[$(ParamId::$param,)*];
            /// 項目がそろっているだけの値。[`DeviceSettings::default_of`] が、表の既定値を書き込む。
            const BLANK: Self = Self { $($field: <$type as Held>::BLANK,)* };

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
                    $(ParamId::$param => Some(self.$field.into()),)*
                    _ => None,
                }
            }

            pub(crate) fn write(&mut self, param: ParamId, value: ParamValue) -> bool {
                match param {
                    $(ParamId::$param => self.$field.put(value),)*
                    _ => false,
                }
            }
        }
    };
}

settings! {
    /// サンプラーの設定値。音源がサンプラーでないあいだも、覚えている。
    SamplerSettings;
    SmpStart smp_start: f32,
    SmpEnd smp_end: f32,
    SmpRoot smp_root: f32,
    SmpFine smp_fine: f32,
    SmpMode smp_mode: SampleMode,
    SmpReverse smp_reverse: BandSwitch,
    SmpLoop smp_loop: BandSwitch,
    SmpLoopStart smp_loop_start: f32,
    SmpLoopEnd smp_loop_end: f32,
    SmpLoopFadeMs smp_loop_fade_ms: f32,
    SmpAttackMs smp_attack_ms: f32,
    SmpDecayMs smp_decay_ms: f32,
    SmpSustain smp_sustain: f32,
    SmpReleaseMs smp_release_ms: f32,
    SmpGainDb smp_gain_db: f32,
}

settings! {
    /// FM の設定値。音源が FM でないあいだも、覚えている。
    FmSettings;
    FmRatio fm_ratio: f32,
    FmFine fm_fine: f32,
    FmIndex fm_index: f32,
    FmShape fm_shape: FmShape,
    FmAttackMs fm_attack_ms: f32,
    FmDecayMs fm_decay_ms: f32,
    FmSustain fm_sustain: f32,
}

settings! {
    /// ウェーブテーブルの設定値。音源がウェーブテーブルでないあいだも、覚えている。
    WavetableSettings;
    WtTable wt_table: WaveTable,
    WtPosition wt_position: f32,
    WtWarp wt_warp: f32,
    WtAmount wt_amount: f32,
    WtAttackMs wt_attack_ms: f32,
    WtDecayMs wt_decay_ms: f32,
    WtSustain wt_sustain: f32,
}

settings! {
    /// アナログシンセの設定値。音源がアナログでないあいだも、覚えている。
    AnalogSettings;
    AnWave1 an_wave1: AnalogWave,
    AnWave2 an_wave2: AnalogWave,
    AnLevel2 an_level2: f32,
    AnSemi2 an_semi2: f32,
    AnFine2 an_fine2: f32,
    AnWidth an_width: f32,
    AnSub an_sub: f32,
    AnNoise an_noise: f32,
    AnFilter an_filter: AnalogFilter,
    AnCutoffHz an_cutoff_hz: f32,
    AnResonance an_resonance: f32,
    AnDriveDb an_drive_db: f32,
    AnTrack an_track: f32,
    AnAmount an_amount: f32,
    AnAttackMs an_attack_ms: f32,
    AnDecayMs an_decay_ms: f32,
    AnSustain an_sustain: f32,
}

settings! {
    /// ドラムのパッド ([`crate::Pad`]) だけが持つ設定値。サンプラーと同じものは [`SamplerSettings`]。
    PadSettings;
    PadPan pad_pan: f32,
    PadMute pad_mute: BandSwitch,
    PadChoke pad_choke: f32,
}

settings! {
    /// EQ の設定値。バンドは低いほうから、ローカット、ローシェルフ、ベル 1、ベル 2、ハイシェルフ、ハイカット。
    EqSettings;
    EqLowCut eq_low_cut: BandSwitch,
    EqLowCutHz eq_low_cut_hz: f32,
    EqLowCutQ eq_low_cut_q: f32,
    EqLowShelf eq_low_shelf: BandSwitch,
    EqLowShelfHz eq_low_shelf_hz: f32,
    EqLowShelfDb eq_low_shelf_db: f32,
    EqLowShelfQ eq_low_shelf_q: f32,
    EqBell1 eq_bell1: BandSwitch,
    EqBell1Hz eq_bell1_hz: f32,
    EqBell1Db eq_bell1_db: f32,
    EqBell1Q eq_bell1_q: f32,
    EqBell2 eq_bell2: BandSwitch,
    EqBell2Hz eq_bell2_hz: f32,
    EqBell2Db eq_bell2_db: f32,
    EqBell2Q eq_bell2_q: f32,
    EqHighShelf eq_high_shelf: BandSwitch,
    EqHighShelfHz eq_high_shelf_hz: f32,
    EqHighShelfDb eq_high_shelf_db: f32,
    EqHighShelfQ eq_high_shelf_q: f32,
    EqHighCut eq_high_cut: BandSwitch,
    EqHighCutHz eq_high_cut_hz: f32,
    EqHighCutQ eq_high_cut_q: f32,
}

settings! {
    /// ディレイの設定値。
    DelaySettings;
    DelaySync delay_sync: DelaySync,
    DelayTimeMs delay_time_ms: f32,
    DelayOffsetMs delay_offset_ms: f32,
    DelayMode delay_mode: DelayMode,
    DelayFeedback delay_feedback: f32,
    DelayLowCutHz delay_low_cut_hz: f32,
    DelayHighCutHz delay_high_cut_hz: f32,
    DelayMix delay_mix: f32,
}

settings! {
    /// リバーブの設定値。
    ReverbSettings;
    ReverbSize reverb_size: f32,
    ReverbDecayS reverb_decay_s: f32,
    ReverbDamping reverb_damping: f32,
    ReverbPreDelayMs reverb_pre_delay_ms: f32,
    ReverbWidth reverb_width: f32,
    ReverbMix reverb_mix: f32,
}

settings! {
    /// コーラスの設定値。
    ChorusSettings;
    ChorusRateHz chorus_rate_hz: f32,
    ChorusDepthMs chorus_depth_ms: f32,
    ChorusVoices chorus_voices: f32,
    ChorusSpread chorus_spread: f32,
    ChorusDryBelowHz chorus_dry_below_hz: f32,
    ChorusMix chorus_mix: f32,
}

settings! {
    /// コンプレッサーの設定値 (鍵のほか)。
    CompressorSettings;
    CompThresholdDb comp_threshold_db: f32,
    CompRatio comp_ratio: f32,
    CompKneeDb comp_knee_db: f32,
    CompAttackMs comp_attack_ms: f32,
    CompReleaseMs comp_release_ms: f32,
    CompLookaheadMs comp_lookahead_ms: f32,
    CompDetector comp_detector: Detector,
    CompLink comp_link: f32,
    CompKeyLowCut comp_key_low_cut: BandSwitch,
    CompKeyLowCutHz comp_key_low_cut_hz: f32,
    CompKeyHighCut comp_key_high_cut: BandSwitch,
    CompKeyHighCutHz comp_key_high_cut_hz: f32,
    CompMakeupDb comp_makeup_db: f32,
    CompMix comp_mix: f32,
}

settings! {
    /// リミッターの設定値。
    LimiterSettings;
    LimInputDb lim_input_db: f32,
    LimCeilingDb lim_ceiling_db: f32,
    LimReleaseMs lim_release_ms: f32,
}

settings! {
    /// スケールの設定値。
    ScaleSettings;
    ScaleTranspose scale_transpose: f32,
    ScaleRoot scale_root: ScaleRoot,
    ScaleType scale_type: ScaleType,
    ScaleOutside scale_outside: ScaleOutside,
}

settings! {
    /// コードの設定値。足す音 6 つの、半音の数と強さ。
    ChordSettings;
    Chord1 chord1: f32,
    Chord1Vel chord1_vel: f32,
    Chord2 chord2: f32,
    Chord2Vel chord2_vel: f32,
    Chord3 chord3: f32,
    Chord3Vel chord3_vel: f32,
    Chord4 chord4: f32,
    Chord4Vel chord4_vel: f32,
    Chord5 chord5: f32,
    Chord5Vel chord5_vel: f32,
    Chord6 chord6: f32,
    Chord6Vel chord6_vel: f32,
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
    ArpRate arp_rate: DelaySync,
    ArpStyle arp_style: ArpStyle,
    ArpGate arp_gate: f32,
    ArpOctaves arp_octaves: f32,
    ArpHold arp_hold: BandSwitch,
    ArpRetrigger arp_retrigger: BandSwitch,
    ArpSeed arp_seed: f32,
}

impl DeviceSettings {
    /// 覚えているアセットすべてと、その場所。
    pub fn assets(&self) -> impl Iterator<Item = (AssetSlot, AssetId)> + '_ {
        AssetSlot::ALL
            .into_iter()
            .filter_map(|slot| Some((slot, self.asset(slot)?)))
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
            && (AssetSlot::ALL.iter()).all(|slot| self.asset(*slot) == other.asset(*slot))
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum ChainError {
    /// 音源を、挿す・消す・動かす・バイパスする操作。
    #[error(
        "a track always has exactly one instrument: it cannot be inserted, removed, moved or bypassed \
         (choose the sound with device-set-param <track> <device> instrument <{}>)",
        Instrument::ALL.map(Instrument::name).join("|")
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
