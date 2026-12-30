//! MIDI ファイル (`.mid`) を読む依頼 ([`crate::Request::MidiRead`]・[`crate::Request::MidiImport`]) の答え。

use std::path::PathBuf;

use aoto_core::{SceneId, SceneRef, TrackId, TrackRef};
use serde::{Deserialize, Serialize};

/// [`crate::Request::MidiImport`] の頼み方。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct MidiOrder {
    pub path: PathBuf,
    /// ファイルの中のトラックの番号 (1 始まり。[`MidiTrack::number`])。
    pub from: usize,
    /// このチャンネル (1 始まり) のノートだけにする。省くと、すべて。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub channel: Option<u8>,
    /// クリップを置く、空のスロット。
    pub track: TrackRef,
    pub scene: SceneRef,
}

/// ノートのほかに、トラックに入っていたもの。クリップには入らない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum MidiExtra {
    Controller,
    PitchBend,
    Program,
    Pressure,
}

/// ノートをクリップに置くと、どうなるか。数は、どれもノートの数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MidiFit {
    /// 置けるノート。
    pub notes: usize,
    /// クリップの長さの上限より先で始まるので、落とすもの。
    pub late: usize,
    /// 長さが 0 なので、落とすもの。
    pub empty: usize,
    /// クリップの終わりで切るもの (`notes` にも入る)。
    pub cut: usize,
}

/// ノートのあるトラック 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MidiTrack {
    /// ファイルの中の番号 (1 始まり)。ノートのないトラックも数える。
    pub number: usize,
    /// 書いてあった名前。なければ、空。
    pub name: String,
    pub fit: MidiFit,
    /// 置いたときの、クリップの長さ (拍)。
    pub beats: f64,
    /// いちばん低いノートと、いちばん高いノート。
    pub low: u8,
    pub high: u8,
    /// ノートのあるチャンネル (1 始まり)。
    pub channels: Vec<u8>,
    pub extras: Vec<MidiExtra>,
}

/// `midi_read` の答え。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MidiListing {
    /// ノートのあるトラック。多すぎれば、はじめのほうだけ。
    pub tracks: Vec<MidiTrack>,
    /// `tracks` に出ていない、ノートのあるトラックの数。
    pub more: usize,
    /// はじめのテンポ (BPM) と、テンポの書かれている数。見せるだけで、プロジェクトのテンポは変えない。
    pub tempo: Option<f64>,
    pub tempos: usize,
    /// はじめの拍子 (分子と分母) と、拍子の書かれている数。見せるだけ。
    pub meter: Option<(u8, u32)>,
    pub meters: usize,
}

/// `midi_import` で置いたもの。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MidiPlaced {
    pub track: TrackId,
    pub scene: SceneId,
    pub fit: MidiFit,
    pub extras: Vec<MidiExtra>,
}
