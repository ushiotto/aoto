//! MIDI の入力の設定と状態。依頼 ([`crate::Request`] の `midi_*`) と、その答えの型。
//!
//! どの入力を使うかは、音声デバイスと同じアプリの設定 ([`crate::RequestClass::Settings`]): プロジェクトにも Undo にも入らない。
//! 弾いた音は、再生の状態にも入らない: 音声スレッドに届くだけで、文書も revision も変えない。
//!
//! 答えは [`crate::AudioReport`] の `midi`、断りは [`AudioRefusal`]。

use aoto_core::{MappedTo, MappingId, MidiMessage, MidiParser};
use serde::{Deserialize, Serialize};

use crate::audio::{AudioRefusal, AudioRefusalReason};

/// `midi_send` の 1 度に流せるバイト数の上限 (音符 85 個ぶん。1 度で、音声スレッドへの列をあふれさせない)。
pub const MAX_MIDI_SEND_BYTES: usize = 256;

/// どの入力を使うか。
///
/// JSON では `"all"` か `{"only":["…"]}` (空なら、どれも使わない)。CLI では `all`、`none`、入力の `id` の並び。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum MidiInputs {
    /// つながっているものをすべて。あとからつないだものも。
    #[default]
    All,
    /// これだけ。いなくなっても覚えていて、つなぎ直せばまた使う。
    Only(Vec<String>),
}

impl MidiInputs {
    /// `id` の入力を使うか。
    #[must_use]
    pub fn takes(&self, id: &str) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => ids.iter().any(|own| own == id),
        }
    }
}

/// 入力 1 つが、いまどうなっているか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum MidiPortState {
    /// 使っている。
    Open,
    /// つながっているが、使わない設定。
    Off,
    /// 使う設定だが、つながっていない。
    Missing,
    /// 使う設定だが、開けなかった (つなぎ直すか、設定し直すと、また試す)。
    Failed,
}

/// MIDI の入力 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MidiPort {
    /// `midi_set` に書く名前。つなぎ直しても変わらない。
    pub id: String,
    /// 人が読む名前。つながっていなければ `id` と同じ。
    pub name: String,
    pub state: MidiPortState,
    /// 開いてから届いたメッセージの数 (aoto が読むものだけ)。
    pub received: u32,
    /// 最後に届いたメッセージ。
    pub last: Option<MidiMessage>,
}

/// MIDI の入力の状態。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MidiStatus {
    /// この状態の番号。状態が変わるたびに大きくなる: 答えと知らせのどちらが新しいかは、これで決まる。
    pub serial: u32,
    pub inputs: MidiInputs,
    pub ports: Vec<MidiPort>,
    /// 音声スレッドへの列があふれて落としたイベントの数。落としたときは、鳴っている弾いた音をすべて離してある。
    pub lost: u32,
    /// 次に動いたつまみ・パッドを割り当てる先 (`midi_learn`)。待っていなければ `null`。
    pub learning: Option<MappedTo>,
    /// `learning` の待ちの番号。待ち始めるたびに進む: やめるときに `midi_learn` の `only` に添えると、別の誰かが待ち始めたものを
    /// 止めない。待っていなければ、最後の待ちの番号。
    pub learns: u32,
    /// つまみは動いたが、いまの値を通り過ぎるのを待っている割り当て: 通り過ぎるまで、値は動かない。
    pub waiting: Vec<MappingId>,
    /// アプリが追いつけずに捨てた、割り当てたパッドを押した回数。
    pub missed: u32,
    /// 入力の一覧を取れなかったときの、その理由。取れていれば `null`。
    pub unavailable: Option<String>,
}

/// `midi_send` のバイト列を読む。機器からの列と違って、読めないところが 1 つでもあれば、全体を断る。
///
/// # Errors
///
/// 空、長すぎる、aoto が使わない種類のメッセージ、途中で切れたメッセージ、ステータスのないデータ。
pub fn midi_messages(bytes: &[u8]) -> Result<Vec<MidiMessage>, AudioRefusal> {
    let refuse = |message: String| AudioRefusal {
        reason: AudioRefusalReason::BadMidi,
        message,
    };
    if bytes.is_empty() || bytes.len() > MAX_MIDI_SEND_BYTES {
        return Err(refuse(format!(
            "midi-send takes 1 to {MAX_MIDI_SEND_BYTES} bytes, not {}",
            bytes.len()
        )));
    }
    let mut parser = MidiParser::new();
    let mut messages = Vec::new();
    // ステータスを書いたのに、まだメッセージが 1 つもそろっていないか。
    let mut waiting = false;
    let mut started = false;
    for byte in bytes {
        let used = matches!(byte & 0xF0, 0x80 | 0x90 | 0xB0 | 0xE0);
        if *byte >= 0x80 {
            if waiting || parser.is_partial() {
                return Err(refuse(format!(
                    "the message before {byte:02X} is not complete"
                )));
            }
            if !used {
                return Err(refuse(format!(
                    "{byte:02X} does not start a message that aoto reads: use 8n (note off), \
                     9n (note on), Bn (control change) or En (pitch bend)"
                )));
            }
            (waiting, started) = (true, true);
        } else if !started {
            return Err(refuse(format!(
                "{byte:02X} is data without a status byte before it"
            )));
        }
        if let Some(message) = parser.feed(*byte) {
            messages.push(message);
            waiting = false;
        }
    }
    if waiting || parser.is_partial() {
        return Err(refuse("the last message is not complete".to_owned()));
    }
    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_to_send_are_read_whole_or_refused_whole() {
        let on = |key, velocity| MidiMessage::NoteOn {
            channel: 0,
            key,
            velocity,
        };
        assert_eq!(midi_messages(&[0x90, 60, 100]), Ok(vec![on(60, 100)]));
        assert_eq!(
            midi_messages(&[0x90, 60, 100, 62, 1]),
            Ok(vec![on(60, 100), on(62, 1)])
        );
        let long = [0x90].repeat(MAX_MIDI_SEND_BYTES + 1);
        for (bytes, says) in [
            (&[][..], "1 to 256 bytes, not 0"),
            (&long, "not 257"),
            (&[60, 100], "3C is data without"),
            (&[0x90], "last message is not complete"),
            (&[0x90, 60], "last message is not complete"),
            (&[0x90, 60, 0x80, 60, 0], "before 80 is not complete"),
            (&[0x90, 0x90, 60, 1], "before 90 is not complete"),
            (&[0x90, 60, 1, 0xC0, 1], "C0 does not start"),
            (&[0xF0, 1, 0xF7], "F0 does not start"),
            (&[0xF8], "F8 does not start"),
        ] {
            let refusal = midi_messages(bytes).expect_err(says);
            assert_eq!(refusal.reason, AudioRefusalReason::BadMidi);
            assert!(refusal.message.contains(says), "{}", refusal.message);
        }
        let most = [&[0x90][..], &[60, 1].repeat((MAX_MIDI_SEND_BYTES - 1) / 2)].concat();
        assert!(midi_messages(&most).is_ok());
    }

    #[test]
    fn the_choice_is_written_as_all_or_only() {
        for (inputs, json) in [
            (MidiInputs::All, "\"all\""),
            (MidiInputs::Only(vec!["7".to_owned()]), "{\"only\":[\"7\"]}"),
        ] {
            assert_eq!(serde_json::to_string(&inputs).expect("json"), json);
            assert_eq!(
                serde_json::from_str::<MidiInputs>(json).expect("read"),
                inputs
            );
        }
        assert!(MidiInputs::All.takes("7"));
        assert!(!MidiInputs::Only(Vec::new()).takes("7"));
        assert!(MidiInputs::Only(vec!["7".to_owned()]).takes("7"));
    }
}
