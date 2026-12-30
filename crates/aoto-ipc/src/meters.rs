//! メーター: 起動中のアプリがいま出している音の大きさ ([`crate::Request::Meters`] への答え)。

use aoto_core::{DeviceId, DeviceKind, Project, TrackId};
use serde::{Deserialize, Serialize};

use crate::PreviewMeter;

/// 測っている場所 1 つの、直近 0.4 秒 (長くて 0.45 秒) の音の大きさ (`[左, 右]`)。
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Meter {
    /// ピーク (dBFS)。0 を超えることがある (止めない)。無音は null。
    pub peak_db: [Option<f32>; 2],
    /// RMS (dBFS)。無音は null。
    pub rms_db: [Option<f32>; 2],
    /// 0 dB を超えたサンプルの数。同じ音声の流れが同じ文書を鳴らしているあいだ、増えるだけ
    /// (トラックを消すと、そのトラックの数は捨てる)。
    #[cfg_attr(feature = "ts", ts(as = "f64"))]
    pub samples_over_0db: u64,
    /// 数でない値 (NaN) か無限大になったサンプルの数。0 でなければ、エンジンの誤り。ピーク・RMS・`samples_over_0db` には
    /// 入らない。`samples_over_0db` と同じく、増えるだけ。
    #[cfg_attr(feature = "ts", ts(as = "f64"))]
    pub samples_not_finite: u64,
}

/// トラック 1 つのメーター。測る場所は、ストリップ (音量・パン・ミュート / ソロ) を出たあと。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TrackMeter {
    pub id: TrackId,
    pub meter: Meter,
}

/// コンプレッサーかリミッター 1 つが、いま下げている量。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Reduction {
    pub device: DeviceId,
    /// 直近 0.05 秒から 0.1 秒に、出口の音がいちばん大きく下がった量 (dB。0 以上)。メイクアップは数えず、元の音を混ぜていれば、
    /// そのぶん小さい。下げていないか、鳴っていなければ 0。
    pub reduction_db: f32,
    /// 鍵のトラックの音が着くのを待って、デバイスの遅れ (1.5 ms) に足しているフレーム数。
    pub key_wait_frames: u32,
}

impl Reduction {
    /// `project` のすべてのコンプレッサーとリミッター (トラックの順、チェーンの順) を、`reading` (下げた量と、鍵を待つフレーム数) で引いたもの。
    #[must_use]
    pub fn all(project: &Project, reading: impl Fn(DeviceId) -> (f32, u32)) -> Vec<Self> {
        let devices = project.tracks.iter().flat_map(|track| &track.devices);
        let reducing = devices.filter(|device| match device.kind() {
            DeviceKind::Compressor | DeviceKind::Limiter => true,
            DeviceKind::Instrument
            | DeviceKind::Drive
            | DeviceKind::Crush
            | DeviceKind::Filter
            | DeviceKind::Gain
            | DeviceKind::Eq
            | DeviceKind::Saturator
            | DeviceKind::Delay
            | DeviceKind::Reverb
            | DeviceKind::Chorus
            | DeviceKind::Scale
            | DeviceKind::Chord
            | DeviceKind::Arpeggiator => false,
        });
        reducing
            .map(|device| {
                let (reduction_db, key_wait_frames) = reading(device.id);
                Self {
                    device: device.id,
                    reduction_db,
                    key_wait_frames,
                }
            })
            .collect()
    }
}

/// 鳴らしながら測った、マスターの聞こえる大きさ (ITU-R BS.1770-4) と、サンプルのあいだまで見たピーク。
///
/// 測る場所は、マスターのメーターと同じ (リミッターのあと、メトロノームの前)。0.1 秒ごとに進む。測れなければ null。
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LiveLoudness {
    /// 直近 0.4 秒の大きさ (LUFS)。
    pub momentary_lufs: Option<f32>,
    /// 直近 3 秒の大きさ (LUFS)。
    pub short_term_lufs: Option<f32>,
    /// 再生を始めてから (か、[`crate::Request::MeterReset`] から) の、全体の大きさ (LUFS)。書き出しの `lufs` と同じ測り方。
    /// ループの折り返しと頭出しでは、測り直さない。
    pub integrated_lufs: Option<f32>,
    /// 同じあいだのピーク (dBTP)。0 を超えることがある (止めない)。
    pub true_peak_db: Option<f32>,
    /// 同じあいだに、測れなかった音の長さ (ミリ秒。少なくとも)。0 でなければ、上の 2 つは、鳴った音の一部からのもの。
    pub missing_ms: u32,
}

/// すべてのトラック (並び順) と、マスター (最後の出力) のメーター。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Meters {
    pub tracks: Vec<TrackMeter>,
    pub master: Meter,
    /// マスターの聞こえる大きさ。音声の流れが、この文書を鳴らして測ったものがあるあいだだけあり、なければ項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub loudness: Option<LiveLoudness>,
    /// すべてのコンプレッサーとリミッターが、いま下げている量。
    pub reductions: Vec<Reduction>,
    /// 録音の入力に届いている音 (録るチャンネルだけ。モノラルなら左だけ)。入力が届いているあいだだけあり、なければ項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub input: Option<Meter>,
    /// 鳴っている試し聞き。マスターには入らない。鳴っていなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub preview: Option<PreviewMeter>,
}

impl Meter {
    /// 1.0 を 0 dB とする大きさから。
    #[must_use]
    pub fn from_amplitude(
        peak: [f32; 2],
        rms: [f32; 2],
        samples_over_0db: u64,
        samples_not_finite: u64,
    ) -> Self {
        let db = |side: f32| (side > 0.0).then(|| 20.0 * side.log10());
        Self {
            peak_db: peak.map(db),
            rms_db: rms.map(db),
            samples_over_0db,
            samples_not_finite,
        }
    }
}

impl Meters {
    /// `project` のすべてのトラックを、`meter` で引いたもの。
    #[must_use]
    pub fn of(
        project: &Project,
        meter: impl Fn(TrackId) -> Meter,
        master: Meter,
        reduction: impl Fn(DeviceId) -> (f32, u32),
        input: Option<Meter>,
    ) -> Self {
        let tracks = project.tracks.iter().map(|track| TrackMeter {
            id: track.id,
            meter: meter(track.id),
        });
        Self {
            tracks: tracks.collect(),
            master,
            loudness: None,
            reductions: Reduction::all(project, reduction),
            input,
            preview: None,
        }
    }
}
