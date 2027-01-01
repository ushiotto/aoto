//! MIDI ファイル (`.mid`) を読む依頼 ([`crate::Request::MidiRead`]・[`crate::Request::MidiImport`]) と、
//! 書く依頼 ([`crate::Request::MidiExport`]) の、頼み方と答え。

use std::path::PathBuf;

use aoto_core::{ClipRef, SceneId, SceneRef, TrackId, TrackRef};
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
    /// ファイルの途中でテンポの変わる数。プロジェクトには入れていない: 曲のテンポは、`tempo-change-set` で変える。
    pub tempo_changes: usize,
}

/// [`crate::Request::MidiExport`] の頼み方。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct MidiExportOrder {
    /// 書き出す先。あれば、置き換える。
    pub out: PathBuf,
    pub what: MidiWhat,
}

/// 何を書くか。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MidiWhat {
    /// クリップの 1 周。
    Clip { track: TrackRef, scene: ClipRef },
    /// 曲。ノートのあるトラックを 1 本ずつ。
    Song,
}

/// `midi_export` で書いたものの数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MidiWritten {
    /// ノートのあるトラック。
    pub tracks: usize,
    pub notes: usize,
    /// 同じ高さの、もっと長いノートの中で終わるノート (`notes` にも入る)。どちらの終わりなのかを、ファイルには書けないので、
    /// 読む側では、長さが入れ替わる。
    pub nested: usize,
    /// 書かなかった、オーディオのクリップ。
    pub sounds: usize,
    /// 書かなかった、エンベロープと、曲の時間の線。
    pub envelopes: usize,
}
