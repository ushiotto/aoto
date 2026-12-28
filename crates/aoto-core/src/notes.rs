//! 1 つのクリップの、いくつものノートをまとめて直す編集 (`notes-move` など)。
//!
//! どれも、ノートの指し方 ([`NotesRef`]) を実行前の状態で 1 度だけ読み、ノート 1 つずつの変更 ([`Change::Note`] など) を
//! クリップの並び順に並べる。1 つでも通らなければ、全体を断る: 端で止めると、ノートどうしの間隔が変わってしまう。

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{ClipRef, InvalidSelector, NoteId, NoteRef, Ref, TrackRef};
use crate::project::{check_note, Clip, Note, Project};

/// 1 つのクリップの中の、ノートの指し方: 番号か ID の並び、またはすべて。
///
/// JSON では `[1, {"id": 17}]` か `"all"`、CLI では `1,id:17` か `all`。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, as = "NotesForm"))]
pub enum NotesRef {
    All,
    These(Vec<NoteRef>),
}

/// [`NotesRef`] の、JSON での形。
#[derive(Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    untagged,
    expecting = "a list of notes (1-based numbers or {\"id\": <n>}), or \"all\""
)]
enum NotesForm {
    All(#[cfg_attr(feature = "ts", ts(type = "\"all\""))] AllWord),
    These(Vec<NoteRef>),
}

#[derive(Deserialize)]
enum AllWord {
    #[serde(rename = "all")]
    All,
}

impl<'de> Deserialize<'de> for NotesRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match NotesForm::deserialize(deserializer)? {
            NotesForm::All(AllWord::All) => Self::All,
            NotesForm::These(notes) => Self::These(notes),
        })
    }
}

impl Serialize for NotesRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::All => serializer.serialize_str("all"),
            Self::These(notes) => notes.serialize(serializer),
        }
    }
}

impl fmt::Display for NotesRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => f.write_str("all"),
            Self::These(notes) => {
                let words: Vec<String> = notes.iter().map(ToString::to_string).collect();
                f.write_str(&words.join(","))
            }
        }
    }
}

impl FromStr for NotesRef {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "all" {
            return Ok(Self::All);
        }
        if text.is_empty() {
            return Ok(Self::These(Vec::new())); // 書けるが、実行すると断られる ([`CommandError::NoNotesNamed`])。
        }
        let notes: Result<Vec<NoteRef>, _> = text.split(',').map(str::parse).collect();
        notes.map(Self::These).map_err(|_| {
            let forms = "notes as 1-based numbers or id:<n> separated by commas, or all";
            InvalidSelector::expected(forms, text)
        })
    }
}

/// コマンドが名指ししたノート: トラック、クリップ、その中のノート。
type Named<'a> = (TrackRef, ClipRef, &'a NotesRef);

/// `value` に `by` を足したもの。`u8` を出る値は、どの範囲の検査も通らない 255 にする。
fn offset(value: u8, by: i16) -> u8 {
    u8::try_from(i32::from(value) + i32::from(by)).unwrap_or(u8::MAX)
}

/// `note` を、`beats` 拍と `pitch` 半音だけずらしたもの。
pub(crate) fn shifted(note: &Note, beats: f64, pitch: i16) -> Note {
    Note {
        pitch: offset(note.pitch, pitch),
        start: note.start + beats,
        ..note.clone()
    }
}

/// `note` の強さを `by` だけ変えたもの。
pub(crate) fn louder(note: &Note, by: i16) -> Note {
    Note {
        velocity: offset(note.velocity, by),
        ..note.clone()
    }
}

/// `note` が置けるか。断るときは、どのノートかも言う。
fn check(note: &Note, clip: &Clip, named: impl FnOnce() -> String) -> Result<(), CommandError> {
    check_note(note, clip.length_beats).map_err(|error| match error {
        CommandError::InvalidValue(problem) => {
            CommandError::InvalidValue(format!("{}: {problem}", named()))
        }
        other => other,
    })
}

impl NotesRef {
    /// 指しているノートの位置 (0 始まり)。クリップの並び順。ID は 1 度だけ作る表で引き、ノートの数だけ並びを探すことはしない。
    fn resolve(
        &self,
        notes: &[Note],
        (track, scene): (TrackRef, ClipRef),
    ) -> Result<Vec<usize>, CommandError> {
        let named = match self {
            Self::All if notes.is_empty() => {
                return Err(CommandError::NothingToEdit { track, scene });
            }
            Self::All => return Ok((0..notes.len()).collect()),
            Self::These(named) if named.is_empty() => return Err(CommandError::NoNotesNamed),
            Self::These(named) => named,
        };
        let by_id: HashMap<NoteId, usize> = if named.iter().any(|own| matches!(own, Ref::Id { .. }))
        {
            let ids = notes.iter().map(|note| note.id);
            ids.zip(0..).collect()
        } else {
            HashMap::new()
        };
        let mut chosen = vec![false; notes.len()];
        for own in named {
            let index = match own {
                Ref::Position(number) => number.checked_sub(1),
                Ref::Id { id } => by_id.get(id).copied(),
            };
            let taken = index.and_then(|index| chosen.get_mut(index));
            let taken = taken.ok_or(CommandError::NoSuchNote(*own))?;
            if std::mem::replace(taken, true) {
                return Err(CommandError::NoteNamedTwice(*own));
            }
        }
        let chosen = chosen.into_iter().enumerate();
        Ok(chosen
            .filter_map(|(index, own)| own.then_some(index))
            .collect())
    }
}

impl Project {
    /// `notes` のそれぞれを `edit` の答えに替える変更。
    pub(crate) fn notes_edited(
        &self,
        (track, scene, notes): Named<'_>,
        edit: impl Fn(&Note) -> Note,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, clip, own) = self.notes_position(track, scene)?;
        let chosen = notes.resolve(own, (track, scene))?.into_iter();
        let chosen = chosen.filter_map(|index| Some((index + 1, own.get(index)?)));
        chosen
            .map(|(number, before)| {
                let after = edit(before);
                check(&after, clip, || format!("note {number}"))?;
                Ok(Change::Note {
                    track: track_index + 1,
                    at,
                    note: number,
                    before: before.clone(),
                    after,
                })
            })
            .collect()
    }

    /// `notes` を消す変更。うしろから消すので、番号は、消すまで変わらない。
    pub(crate) fn notes_removed(
        &self,
        (track, scene, notes): Named<'_>,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, _, own) = self.notes_position(track, scene)?;
        let chosen = notes.resolve(own, (track, scene))?.into_iter().rev();
        let chosen = chosen.filter_map(|index| Some((index + 1, own.get(index)?)));
        Ok(chosen
            .map(|(note, value)| Change::NoteRemoved {
                track: track_index + 1,
                at,
                note,
                value: value.clone(),
            })
            .collect())
    }
}
