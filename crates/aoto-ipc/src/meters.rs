//! メーター: 起動中のアプリがいま出している音の大きさ ([`crate::Request::Meters`] への答え)。

use aoto_core::{Project, TrackId};
use serde::{Deserialize, Serialize};

/// 測っている場所 1 つの、直近 0.4 秒の音の大きさ (`[左, 右]`)。
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Meter {
    /// ピーク (dBFS)。0 を超えることがある (止めない)。無音は null。
    pub peak_db: [Option<f32>; 2],
    /// RMS (dBFS)。無音は null。
    pub rms_db: [Option<f32>; 2],
    /// 0 dB を超えたサンプルの数。音声の流れを開いてから、増えるだけ。
    #[cfg_attr(feature = "ts", ts(as = "f64"))]
    pub samples_over_0db: u64,
}

/// トラック 1 つのメーター。測る場所は、ストリップ (音量・パン・ミュート / ソロ) を出たあと。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TrackMeter {
    pub id: TrackId,
    pub meter: Meter,
}

/// すべてのトラック (並び順) と、マスター (最後の出力) のメーター。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Meters {
    pub tracks: Vec<TrackMeter>,
    pub master: Meter,
}

impl Meter {
    /// 1.0 を 0 dB とする大きさから。
    #[must_use]
    pub fn from_amplitude(peak: [f32; 2], rms: [f32; 2], samples_over_0db: u64) -> Self {
        let db = |side: f32| (side > 0.0).then(|| 20.0 * side.log10());
        Self {
            peak_db: peak.map(db),
            rms_db: rms.map(db),
            samples_over_0db,
        }
    }
}

impl Meters {
    /// `project` のすべてのトラックを、`meter` で引いたもの。
    #[must_use]
    pub fn of(project: &Project, meter: impl Fn(TrackId) -> Meter, master: Meter) -> Self {
        let tracks = project.tracks.iter().map(|track| TrackMeter {
            id: track.id,
            meter: meter(track.id),
        });
        Self {
            tracks: tracks.collect(),
            master,
        }
    }
}
