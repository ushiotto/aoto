//! トラックのデバイスチェーン: 音源 1 つと、そのあとに並ぶエフェクト。
//!
//! # チェーンの決まり
//!
//! - 先頭 (位置 1) は音源 ([`DeviceKind::Instrument`]) で、ちょうど 1 つ。挿せない・消せない・動かせない・バイパスできない。
//! - 2 番め以降はエフェクト。同じ種類をいくつ並べてもよい。音は並び順に通る。
//! - 1 トラックに [`MAX_DEVICES_PER_TRACK`] 個まで (エンジンが、状態の置き場をあらかじめ確保する数)。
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

use crate::ids::DeviceId;
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::project::{Distortion, Filter, Instrument, SameBits};

/// 1 トラックに置けるデバイスの数の上限 (音源を含む)。
///
/// 上限を書くのは、ここだけ。コマンドとファイルの検査 ([`ChainError::Full`])、その文面、エンジンが用意する置き場の数
/// (`aoto-engine` の `chain`) は、どれもこの定数 (と、そこから音源を除いた [`MAX_EFFECTS_PER_TRACK`]) から決まる。
pub const MAX_DEVICES_PER_TRACK: usize = 16;

/// 1 トラックに置けるエフェクトの数の上限 (チェーンから、先頭の音源を除いた数)。
pub const MAX_EFFECTS_PER_TRACK: usize = MAX_DEVICES_PER_TRACK - 1;

/// 新しいトラックのチェーン。版 4 までのエンジンが音を加工していた順。
pub const LEGACY_CHAIN: [DeviceKind; 5] = [
    DeviceKind::Instrument,
    DeviceKind::Drive,
    DeviceKind::Crush,
    DeviceKind::Filter,
    DeviceKind::Gain,
];

/// デバイスの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    /// 音源 (チェーンの先頭に 1 つ。挿せない)
    Instrument,
    /// 歪み (ウェーブフォルダー / ハードクリップ)
    Drive,
    /// ビットクラッシャー (サンプルレートとビット数を落とす)
    Crush,
    /// フィルター (ローパス / ハイパス / バンドパス)
    Filter,
    /// 音量
    Gain,
}

impl DeviceKind {
    /// すべての種類。
    pub const ALL: [Self; 5] = [
        Self::Instrument,
        Self::Drive,
        Self::Crush,
        Self::Filter,
        Self::Gain,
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
        }
    }

    /// この種類のデバイスが持つパラメータ。
    #[must_use]
    pub const fn params(self) -> &'static [ParamId] {
        match self {
            Self::Instrument => &[ParamId::Instrument],
            Self::Drive => &[ParamId::DriveDb, ParamId::Distortion],
            Self::Crush => &[ParamId::CrushBits, ParamId::CrushRateHz],
            Self::Filter => &[ParamId::Filter, ParamId::CutoffHz, ParamId::Resonance],
            Self::Gain => &[ParamId::GainDb],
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
        }
    }

    /// 新しく挿した `kind` のデバイスの設定値。どの値も、表の既定値 ([`crate::ParamDescriptor::default`])。
    #[must_use]
    pub fn default_of(kind: DeviceKind) -> Self {
        let mut settings = match kind {
            DeviceKind::Instrument => Self::Instrument {
                instrument: Instrument::Saw,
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
        };
        for param in kind.params() {
            settings.write(*param, param.descriptor().default);
        }
        settings
    }

    /// `param` の値。このデバイスにないパラメータなら `None`。
    #[must_use]
    pub fn get(&self, param: ParamId) -> Option<ParamValue> {
        match (self, param) {
            (Self::Instrument { instrument }, ParamId::Instrument) => Some((*instrument).into()),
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
            (
                Self::Instrument { .. }
                | Self::Drive { .. }
                | Self::Crush { .. }
                | Self::Filter { .. }
                | Self::Gain { .. },
                _,
            ) => None,
        }
    }

    /// `param` に `value` を書く。書けたら `true` (このデバイスのパラメータで、値の種類が合っているとき)。
    /// 範囲は見ない ([`DeviceSettings::set`] が見る)。
    fn write(&mut self, param: ParamId, value: ParamValue) -> bool {
        use ParamValue::Number;
        match (self, param, value) {
            (Self::Instrument { instrument }, ParamId::Instrument, ParamValue::Instrument(v)) => {
                *instrument = v;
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
    /// バイパス中は、音がこのデバイスを素通りする (状態は、止めたときのまま残る)。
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
    /// 音源 (位置 1) を、挿す・消す・動かす・バイパスする操作。
    #[error(
        "the instrument is always the first device of a track: it cannot be inserted, removed, moved or bypassed \
         (choose the sound with device-set-param <track> 1 instrument <saw|kick|hat>)"
    )]
    InstrumentIsFixed,
    #[error(
        "a track holds at most {MAX_DEVICES_PER_TRACK} devices (the instrument and {MAX_EFFECTS_PER_TRACK} effects): \
         remove a device before inserting another"
    )]
    Full,
    /// エフェクトを置けない位置。`last` は、いま置ける最後の位置。
    #[error(
        "an effect goes at position 2 to {last}, found {position} (position 1 is the instrument)"
    )]
    NoSuchPosition { position: usize, last: usize },
    /// チェーンが、音源から始まっていない (ファイルや履歴から来たトラック)。
    #[error("a device chain starts with exactly one instrument")]
    NoInstrument,
}

/// チェーン全体が決まりどおりか (コマンドを通らずに来たトラックのためのもの)。
///
/// # Errors
///
/// 音源から始まっていない、音源が 2 つある、多すぎる、値が範囲の外、のどれか。場所は、デバイスの番号 (1 始まり)。
pub(crate) fn check_chain(devices: &[Device]) -> Result<(), (usize, String)> {
    let Some((first, effects)) = devices.split_first() else {
        return Err((1, ChainError::NoInstrument.to_string()));
    };
    if first.kind() != DeviceKind::Instrument || first.bypassed {
        return Err((1, ChainError::NoInstrument.to_string()));
    }
    if devices.len() > MAX_DEVICES_PER_TRACK {
        return Err((MAX_DEVICES_PER_TRACK + 1, ChainError::Full.to_string()));
    }
    for (index, device) in devices.iter().enumerate() {
        if let Err(error) = device.settings.check() {
            return Err((index + 1, error.to_string()));
        }
    }
    match effects
        .iter()
        .position(|device| device.kind() == DeviceKind::Instrument)
    {
        Some(index) => Err((index + 2, ChainError::InstrumentIsFixed.to_string())),
        None => Ok(()),
    }
}
