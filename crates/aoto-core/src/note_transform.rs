//! いくつものノートを、時間と高さの形として変える (`notes-transform`): 2 倍・半分・逆順・上下の反転。
//!
//! 軸は、選んだノートだけから決まる。だから、反対の変え方をもう 1 度送れば、もとに戻る。
//!
//! - 2 倍と半分は、いちばん前の始まりを動かさない。そこから先が、伸びるか縮む。
//! - 逆順は、いちばん前の始まりから、いちばん後ろの終わりまでの中で返す。前後の端は変わらない。
//! - 反転は、いちばん高い音といちばん低い音を入れ替える。音域は変わらず、0-127 の外には出ない。
//!
//! 時間は整数の tick で計算し、足し引きを重ねても丸めが積もらない。

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::project::Note;
use crate::time::Beats;
use crate::value_error::ValueError;

/// `notes-transform` の変え方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum NoteTransform {
    /// 始まりと長さを 2 倍にする (いちばん前の始まりは動かない)
    Double,
    /// 始まりと長さを半分にする (いちばん前の始まりは動かない)
    Halve,
    /// 前後を逆にする (いちばん前の始まりと、いちばん後ろの終わりのあいだで)
    Reverse,
    /// 高さを上下に返す (いちばん高い音と、いちばん低い音のあいだで)
    Invert,
}

impl NoteTransform {
    pub const ALL: [Self; 4] = [Self::Double, Self::Halve, Self::Reverse, Self::Invert];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Double => "double",
            Self::Halve => "halve",
            Self::Reverse => "reverse",
            Self::Invert => "invert",
        }
    }
}

impl std::fmt::Display for NoteTransform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// `note` の始まりと長さ (tick)。1 tick に満たない長さも、1 tick に数える。
fn time_of(note: &Note) -> Result<(u64, u64), CommandError> {
    let ticks = |beats| Ok::<_, ValueError>(Beats::from_f64(beats)?.ticks());
    Ok((ticks(note.start)?, ticks(note.length)?.max(1)))
}

/// `ticks` を拍にする。もとの `beats` と同じ tick なら、`beats` をビットまでそのままにする。
fn beats_at(ticks: u64, (was, beats): (u64, f64)) -> f64 {
    if ticks == was {
        beats
    } else {
        Beats::from_ticks(ticks).to_f64()
    }
}

/// 選んだノートが占めるところ。変えるときの軸になる。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Extent {
    /// いちばん前の始まりと、いちばん後ろの終わり (tick)。
    time: (u64, u64),
    /// いちばん低い音と、いちばん高い音。
    pitch: (u8, u8),
}

impl Extent {
    pub(crate) fn of<'a>(notes: impl Iterator<Item = &'a Note>) -> Result<Self, CommandError> {
        let mut extent = Self {
            time: (u64::MAX, 0),
            pitch: (u8::MAX, 0),
        };
        for note in notes {
            let (start, length) = time_of(note)?;
            let (first, last) = extent.time;
            extent.time = (first.min(start), last.max(start + length));
            let (low, high) = extent.pitch;
            extent.pitch = (low.min(note.pitch), high.max(note.pitch));
        }
        Ok(extent)
    }

    /// このところの中の `note` を、`how` のとおりに変えたもの。範囲に収まるかは見ない。
    pub(crate) fn turned(self, note: &Note, how: NoteTransform) -> Result<Note, CommandError> {
        let ((first, last), (low, high)) = (self.time, self.pitch);
        let (was, held) = time_of(note)?;
        let from_first = was.saturating_sub(first);
        let (start, length) = match how {
            NoteTransform::Double => (first + from_first * 2, held * 2),
            // 半分にできない tick は、大きいほうへ寄せる。長さは 0 にならない。
            NoteTransform::Halve => (first + from_first.div_ceil(2), held.div_ceil(2)),
            NoteTransform::Reverse => (first + last.saturating_sub(was + held), held),
            NoteTransform::Invert => {
                return Ok(Note {
                    pitch: low + high.saturating_sub(note.pitch),
                    ..note.clone()
                });
            }
        };
        Ok(Note {
            start: beats_at(start, (was, note.start)),
            length: beats_at(length, (held, note.length)),
            ..note.clone()
        })
    }
}
