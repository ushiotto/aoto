//! 1 つのクリップの、いくつものノートをまとめて直す編集 (`notes-move` など)。
//!
//! どれも、ノートの指し方 ([`NotesRef`]) を実行前の状態で 1 度だけ読み、ノート 1 つずつの変更 ([`Change::Note`] など) を
//! クリップの並び順に並べる。1 つでも通らなければ、全体を断る: 端で止めると、ノートどうしの間隔が変わってしまう。

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::change::Change;
use crate::command::{default_velocity, CommandError};
use crate::ids::{ClipRef, IdAllocator, InvalidSelector, NoteId, NoteRef, Ref, TrackRef};
use crate::note_transform::{Extent, NoteTransform};
use crate::project::{check_note, check_note_count, Clip, Note, Project, MAX_CLIP_BEATS};
use crate::time::{Beats, TICKS_PER_BEAT};
use crate::value_error::{NoteOf, ValueError};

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

/// 足すノート 1 つ (`notes-add`)。ID は、足すときに振る。CLI では `<音程>:<始まり>:<長さ>[:<強さ>]`。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct NewNote {
    /// MIDI ノート番号 (0..=127)
    pub pitch: u8,
    /// クリップ先頭からの位置 (拍)
    pub start: f64,
    /// 長さ (拍)
    pub length: f64,
    /// 1..=127。省くと 100
    #[serde(default = "default_velocity")]
    pub velocity: u8,
}

impl NewNote {
    /// `note` の中身 (ID のほか)。
    #[must_use]
    pub const fn like(note: &Note) -> Self {
        Self {
            pitch: note.pitch,
            start: note.start,
            length: note.length,
            velocity: note.velocity,
        }
    }

    /// ID が `id` のノート。
    #[must_use]
    pub const fn with_id(self, id: NoteId) -> Note {
        Note {
            id,
            pitch: self.pitch,
            start: self.start,
            length: self.length,
            velocity: self.velocity,
            stem: None,
        }
    }
}

impl fmt::Display for NewNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            pitch,
            start,
            length,
            velocity,
        } = self;
        write!(f, "{pitch}:{start}:{length}:{velocity}")
    }
}

impl FromStr for NewNote {
    type Err = InvalidSelector;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || {
            let forms = "a note as <pitch>:<start>:<length> or <pitch>:<start>:<length>:<velocity>";
            InvalidSelector::expected(forms, text)
        };
        let words: Vec<&str> = text.split(':').collect();
        let (pitch, start, length, velocity) = match words.as_slice() {
            [pitch, start, length] => (pitch, start, length, None),
            [pitch, start, length, velocity] => (pitch, start, length, Some(velocity)),
            _ => return Err(wrong()),
        };
        Ok(Self {
            pitch: pitch.parse().map_err(|_| wrong())?,
            start: start.parse().map_err(|_| wrong())?,
            length: length.parse().map_err(|_| wrong())?,
            velocity: velocity.map_or(Ok(default_velocity()), |own| {
                own.parse().map_err(|_| wrong())
            })?,
        })
    }
}

/// 格子の一覧から、選択肢の型と名前と、刻みを作る。刻みは「1 拍のいくつぶんの、いくつ」で、tick で割り切れないものはコンパイルできない。
macro_rules! quantize_grids {
    ($($variant:ident $name:literal $beats:literal / $parts:literal,)*) => {
        /// `notes-quantize` の格子。名前は音符の長さで、`t` は 3 連符 (`1/8t` は 1 拍に 3 つ)。
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        #[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
        pub enum QuantizeGrid {
            $(
                #[serde(rename = $name)]
                #[cfg_attr(feature = "cli", value(name = $name))]
                $variant,
            )*
        }

        impl QuantizeGrid {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// JSON と CLI での名前。
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }

            /// 格子の間隔 (拍)。画面の表 (`QUANTIZE_GRIDS.ts`) が読む。
            #[must_use]
            pub fn beats(self) -> f64 {
                Beats::from_ticks(self.step()).to_f64()
            }

            /// 刻み (tick)。端数はない。
            const fn step(self) -> u64 {
                match self {
                    $(Self::$variant => {
                        const { assert!((TICKS_PER_BEAT * $beats).is_multiple_of($parts)) };
                        TICKS_PER_BEAT * $beats / $parts
                    })*
                }
            }
        }
    };
}

quantize_grids! {
    Whole "1/1" 4 / 1,
    Half "1/2" 2 / 1,
    Quarter "1/4" 1 / 1,
    Eighth "1/8" 1 / 2,
    Sixteenth "1/16" 1 / 4,
    ThirtySecond "1/32" 1 / 8,
    HalfTriplet "1/2t" 4 / 3,
    QuarterTriplet "1/4t" 2 / 3,
    EighthTriplet "1/8t" 1 / 3,
    SixteenthTriplet "1/16t" 1 / 6,
    ThirtySecondTriplet "1/32t" 1 / 12,
}

impl fmt::Display for QuantizeGrid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// クオンタイズのしかた。
#[derive(Clone, Copy)]
pub(crate) struct Quantize {
    pub(crate) grid: QuantizeGrid,
    pub(crate) amount: f64,
    pub(crate) ends: bool,
}

impl Quantize {
    fn check(self) -> Result<(), CommandError> {
        if (0.0..=1.0).contains(&self.amount) {
            return Ok(());
        }
        Err(ValueError::QuantizeAmount.into())
    }

    /// `beats` にいちばん近い線 (tick)。ちょうど真ん中なら、うしろの線。
    fn line(self, beats: f64) -> Result<u64, CommandError> {
        let step = self.grid.step();
        let ticks = Beats::from_f64(beats).map_err(ValueError::from)?;
        Ok((ticks.ticks() + step / 2) / step * step)
    }

    /// `from` から `to` へ、量のぶんだけ。1 なら `to` そのもの、0 なら `from` のまま (ビットまで)。
    fn toward(self, from: f64, to: f64) -> f64 {
        if self.amount >= 1.0 {
            to
        } else if self.amount <= 0.0 {
            from
        } else {
            (from + (to - from) * self.amount).clamp(from.min(to), from.max(to))
        }
    }

    /// `note` を格子に寄せたもの。始まりは、クリップの中の線にだけ寄せる。終わりも寄せるなら、始まりの次の線より前にはしない
    /// (終わりは、いまと同じくクリップを越えてよい)。
    fn apply(self, note: &Note, clip_beats: f64) -> Result<Note, CommandError> {
        let step = self.grid.step();
        let beats = |line: u64| Beats::from_ticks(line).to_f64();
        let mut start = self.line(note.start)?;
        if beats(start) >= clip_beats {
            // 始まりはクリップの中にあるので、越えるのは、いちばん近い線が終わりから先にあるときだけ: 1 つ手前は中にある。
            start = start.saturating_sub(step);
        }
        let length = if self.ends {
            let end = self.line(note.start + note.length)?.max(start + step);
            self.toward(note.length, beats(end - start).min(MAX_CLIP_BEATS))
        } else {
            note.length
        };
        Ok(Note {
            start: self.toward(note.start, beats(start)),
            length,
            ..note.clone()
        })
    }
}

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
fn check(note: &Note, clip: &Clip, (of, number): (NoteOf, usize)) -> Result<(), CommandError> {
    check_note(note, clip.length_beats).map_err(|error| match error {
        CommandError::InvalidValue(why) => ValueError::Note {
            note: of,
            number,
            why: Box::new(why),
        }
        .into(),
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
        notes: Named<'_>,
        edit: impl Fn(&Note) -> Note,
    ) -> Result<Vec<Change>, CommandError> {
        self.notes_replaced(notes, |note, _| Ok(edit(note)))
    }

    /// `notes` を格子に寄せる変更。
    pub(crate) fn notes_quantized(
        &self,
        notes: Named<'_>,
        quantize: Quantize,
    ) -> Result<Vec<Change>, CommandError> {
        quantize.check()?;
        self.notes_replaced(notes, |note, clip| quantize.apply(note, clip.length_beats))
    }

    /// `notes` の形を `how` のとおりに変える変更。
    pub(crate) fn notes_transformed(
        &self,
        notes: Named<'_>,
        how: NoteTransform,
    ) -> Result<Vec<Change>, CommandError> {
        let (track, scene, named) = notes;
        let (_, _, _, own) = self.notes_position(track, scene)?;
        let chosen = named.resolve(own, (track, scene))?.into_iter();
        let extent = Extent::of(chosen.filter_map(|index| own.get(index)))?;
        self.notes_replaced(notes, |note, _| extent.turned(note, how))
    }

    fn notes_replaced(
        &self,
        (track, scene, notes): Named<'_>,
        edit: impl Fn(&Note, &Clip) -> Result<Note, CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, clip, own) = self.notes_position(track, scene)?;
        let chosen = notes.resolve(own, (track, scene))?;
        let chosen = chosen
            .into_iter()
            .filter_map(|index| Some((index + 1, own.get(index)?)));
        chosen
            .map(|(number, before)| {
                let after = edit(before, clip)?;
                check(&after, clip, (NoteOf::Clip, number))?;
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

    /// `notes` を `beats` 拍と `pitch` 半音だけずらした写しを、新しい ID で末尾に足す変更。
    pub(crate) fn notes_copied(
        &self,
        (track, scene, notes): Named<'_>,
        (beats, pitch): (f64, i16),
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (_, _, _, own) = self.notes_position(track, scene)?;
        let chosen = notes.resolve(own, (track, scene))?.into_iter();
        let copies = chosen.filter_map(|index| {
            let copy = shifted(own.get(index)?, beats, pitch);
            Some((index + 1, NewNote::like(&copy)))
        });
        self.notes_appended((track, scene), NoteOf::Copy, copies.collect(), ids)
    }

    /// `notes` を、書いた順に末尾に足す変更。
    pub(crate) fn notes_added(
        &self,
        at: (TrackRef, ClipRef),
        notes: &[NewNote],
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        if notes.is_empty() {
            return Err(CommandError::NoNotesNamed);
        }
        let new = (1..).zip(notes.iter().copied());
        self.notes_appended(at, NoteOf::New, new.collect(), ids)
    }

    /// `new` (断るときに言う番号と、中身) を、新しい ID で末尾に足す変更。
    fn notes_appended(
        &self,
        (track, scene): (TrackRef, ClipRef),
        of: NoteOf,
        new: Vec<(usize, NewNote)>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_index, at, clip, own) = self.notes_position(track, scene)?;
        check_note_count(own.len() + new.len())?;
        let new = new.into_iter().zip(own.len() + 1..);
        new.map(|((number, value), note)| {
            let value = value.with_id(ids.allocate()?);
            check(&value, clip, (of, number))?;
            Ok(Change::NoteAdded {
                track: track_index + 1,
                at,
                note,
                value,
            })
        })
        .collect()
    }
}
