//! Standard MIDI File (形式 0・1、PPQ)。チャンネルは 0〜15。
//! トラック名は文字コードを仮定せず、バイト列のまま保つ。
mod reader;
#[cfg(test)]
mod tests;
mod writer;

pub use reader::{read, MAX_BYTES};
use std::collections::{BTreeMap, VecDeque};
pub use writer::write;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("unsupported MIDI format or SMPTE division")]
    Unsupported,
    #[error("invalid MIDI data")]
    Invalid,
    #[error("truncated MIDI data")]
    Truncated,
    #[error("MIDI size or time exceeds limit")]
    TooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Single,
    Parallel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiFile {
    pub format: Format,
    pub ppq: u16,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub events: Vec<Event>,
    /// End of Track の絶対位置。末尾の休符も含む。
    pub end_tick: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub tick: u64,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    NoteOn {
        channel: u8,
        key: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        key: u8,
        velocity: u8,
    },
    /// ノート以外のチャンネルメッセージ。C・D はデータが 1 バイト。
    Channel {
        status: u8,
        first: u8,
        second: Option<u8>,
    },
    /// 四分音符あたりのマイクロ秒。
    Tempo(u32),
    TimeSignature(TimeSignature),
    TrackName(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeSignature {
    pub numerator: u8,
    pub denominator_power: u8,
    pub clocks_per_click: u8,
    pub thirty_seconds_per_quarter: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    pub start_tick: u64,
    pub length_ticks: u64,
    pub key: u8,
    pub velocity: u8,
    pub channel: u8,
}

impl Track {
    /// 発音順に返す。対応のないオフは無視し、オフのない音は末尾で閉じる。
    #[must_use]
    pub fn notes(&self) -> Vec<Note> {
        let mut pending: BTreeMap<_, VecDeque<usize>> = BTreeMap::new();
        let mut notes = Vec::<Note>::new();
        for event in &self.events {
            match event.kind {
                Kind::NoteOff { channel, key, .. }
                | Kind::NoteOn {
                    channel,
                    key,
                    velocity: 0,
                } => {
                    if let Some(note) = pending
                        .get_mut(&(channel, key))
                        .and_then(VecDeque::pop_front)
                        .and_then(|i| notes.get_mut(i))
                    {
                        note.length_ticks = event.tick.saturating_sub(note.start_tick);
                    }
                }
                Kind::NoteOn {
                    channel,
                    key,
                    velocity,
                } => {
                    pending
                        .entry((channel, key))
                        .or_default()
                        .push_back(notes.len());
                    notes.push(Note {
                        start_tick: event.tick,
                        length_ticks: self.end_tick.saturating_sub(event.tick),
                        key,
                        velocity,
                        channel,
                    });
                }
                _ => {}
            }
        }
        notes
    }
}

impl MidiFile {
    fn changes<T>(&self, select: impl Fn(&Kind) -> Option<T>) -> BTreeMap<u64, T> {
        self.tracks
            .iter()
            .flat_map(|t| &t.events)
            .filter_map(|e| Some((e.tick, select(&e.kind)?)))
            .collect()
    }
    /// 明示された変更だけを返す。同じ tick ではトラック順・記録順で最後の値を採る。
    #[must_use]
    pub fn tempo_map(&self) -> BTreeMap<u64, u32> {
        self.changes(|k| {
            if let Kind::Tempo(t) = k {
                Some(*t)
            } else {
                None
            }
        })
    }
    /// 拍子の変更。重複時はテンポと同じ規則。
    #[must_use]
    pub fn time_signature_map(&self) -> BTreeMap<u64, TimeSignature> {
        self.changes(|k| {
            if let Kind::TimeSignature(t) = k {
                Some(*t)
            } else {
                None
            }
        })
    }
}

/// 絶対位置を四捨五入する。長さは変換後の終点から始点を引いて求める。
/// # Errors
/// 分解能が 0、または変換結果が u64 を超えると失敗する。
pub fn rescale_tick(tick: u64, from: u64, to: u64) -> Result<u64, Error> {
    if from == 0 || to == 0 {
        return Err(Error::Invalid);
    }
    let scaled = u128::from(tick) * u128::from(to) + u128::from(from / 2);
    u64::try_from(scaled / u128::from(from)).map_err(|_| Error::TooLarge)
}

fn validate(format: Format, count: u16, ppq: u16) -> Result<(), Error> {
    if ppq >= 0x8000 {
        return Err(Error::Unsupported);
    }
    if count == 0 || ppq == 0 || (format == Format::Single && count != 1) {
        return Err(Error::Invalid);
    }
    Ok(())
}
