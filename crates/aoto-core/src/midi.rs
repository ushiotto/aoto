//! MIDI の生のバイト列を読む。機器から届いた列も、`aoto --live midi-send` が流す列も、ここを通る。
//!
//! 読むのは [`MidiParser::feed`]: 1 バイトずつ受け取り、メッセージがそろうたびに 1 つ返す。確保しない。どんなバイト列でも、
//! 止まらず、範囲の外の値を返さない (`tests/midi.rs`)。
//!
//! - **ランニングステータス**: 同じ種類のメッセージが続くとき、ステータスは省ける。システムのメッセージ (`F0`〜`F7`) で忘れる。
//! - **velocity 0 の発音は、消音。**
//! - **リアルタイムのバイト (`F8`〜`FF`)** は、メッセージの途中にも、エクスクルーシブの途中にも入る。読み飛ばし、前後には影響しない。
//! - **途中で切れたメッセージ** (そろう前に次のステータスが来た) は捨てる。残りのデータを、次のメッセージに混ぜない。
//! - **使わないもの** (プログラムチェンジ、アフタータッチ、エクスクルーシブ、システムのメッセージ、持ち主のないデータ) は、
//!   長さどおりに読み飛ばす。

use serde::{Deserialize, Serialize};

/// 読んだメッセージ 1 つ。`channel` は 0〜15、ほかは 0〜127。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MidiMessage {
    /// 発音。`velocity` は 1 以上。
    NoteOn { channel: u8, key: u8, velocity: u8 },
    /// 消音 (velocity 0 の発音も)。
    NoteOff { channel: u8, key: u8 },
    /// コントロールチェンジ (つまみ、ペダル)。
    Control {
        channel: u8,
        controller: u8,
        value: u8,
    },
    /// ピッチベンド。0 が真ん中で、-8192〜8191。
    Bend { channel: u8, value: i16 },
}

/// ピッチベンドの真ん中 (14 bit の値)。
const BEND_CENTRE: i16 = 8192;

/// いま読んでいるもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// 持ち主のないデータを読み飛ばしている (まだステータスがない、エクスクルーシブの中、システムのメッセージの中)。
    Nothing,
    /// このステータス (`80`〜`EF`) のデータ。
    Channel(u8),
}

/// 1 つの入力の、読みかけの状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiParser {
    reading: Reading,
    /// 2 バイトのメッセージの、先に届いた 1 バイト。
    first: Option<u8>,
}

impl Default for MidiParser {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiParser {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            reading: Reading::Nothing,
            first: None,
        }
    }

    /// メッセージの途中か (続きのデータを待っている)。
    #[must_use]
    pub const fn is_partial(&self) -> bool {
        self.first.is_some()
    }

    /// 次の 1 バイトを読む。メッセージがそろえば返す。
    pub fn feed(&mut self, byte: u8) -> Option<MidiMessage> {
        match byte {
            0xF8..=0xFF => None,
            0xF0..=0xF7 => {
                *self = Self::new();
                None
            }
            0x80..=0xEF => {
                self.reading = Reading::Channel(byte);
                self.first = None;
                None
            }
            0x00..=0x7F => self.data(byte),
        }
    }

    fn data(&mut self, byte: u8) -> Option<MidiMessage> {
        let Reading::Channel(status) = self.reading else {
            return None;
        };
        let (kind, channel) = (status & 0xF0, status & 0x0F);
        if matches!(kind, 0xC0 | 0xD0) {
            // データが 1 バイトのもの (プログラムチェンジ、チャンネル全体のアフタータッチ)。使わない。
            return None;
        }
        let Some(first) = self.first.take() else {
            self.first = Some(byte);
            return None;
        };
        match kind {
            0x80 => Some(MidiMessage::NoteOff {
                channel,
                key: first,
            }),
            0x90 if byte == 0 => Some(MidiMessage::NoteOff {
                channel,
                key: first,
            }),
            0x90 => Some(MidiMessage::NoteOn {
                channel,
                key: first,
                velocity: byte,
            }),
            0xB0 => Some(MidiMessage::Control {
                channel,
                controller: first,
                value: byte,
            }),
            0xE0 => Some(MidiMessage::Bend {
                channel,
                value: (i16::from(byte) << 7 | i16::from(first)) - BEND_CENTRE,
            }),
            _ => None,
        }
    }
}
