//! 値が決まりに合わない理由 ([`crate::CommandError::InvalidValue`])。
//!
//! 理由はデータで、英語の文は `Display` が書く。画面は、同じデータから日本語の文を作る (`apps/desktop/src/logic/refusals/value.ts`)。
//! 上限は、文の中だけで言う: 画面は、生成された表から読む。

use serde::{Deserialize, Serialize};

use crate::assets::{
    MAX_ASSETS, MAX_ASSET_BYTES, MAX_ASSET_CHANNELS, MAX_ASSET_NAME_BYTES, MAX_TABLE_CYCLES,
    SHORTEST_TABLE_FRAMES, TABLE_CYCLE_FRAMES,
};
use crate::follow::{MAX_FOLLOW_CHANCE, MAX_FOLLOW_COUNT};
use crate::history::MAX_GESTURE_BYTES;
use crate::ids::PlacementRef;
use crate::mapping::{MapSource, MAX_INPUT_BYTES, MAX_MAPPED_CC, MAX_MAPPINGS};
use crate::mixer::MixParam;
use crate::names::MAX_NAME_BYTES;
use crate::parameters::ParamValue;
use crate::project::{MAX_BPM, MAX_CLIP_BEATS, MAX_NOTES_PER_CLIP, MAX_TRACKS, MIN_BPM};
use crate::signatures::MAX_SIGNATURE_CHANGES;
use crate::song::{MAX_OFFSET_BEATS, MAX_PLACEMENTS, MIN_PLACEMENT};
use crate::tempos::{MAX_TEMPO_CHANGES, MIN_TEMPO_STRETCH};
use crate::time::{TimeError, TimeSignature, MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ};
use crate::transport::{
    MAX_COUNT_IN_BARS, MAX_METRONOME_DB, MAX_SONG_BEATS, MIN_LOOP_BEATS, MIN_METRONOME_DB,
};

/// フォローアクションの持ち主。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum FollowOf {
    Clip,
    Scene,
}

impl FollowOf {
    /// 間隔に使える単位。
    const fn units(self) -> &'static str {
        match self {
            Self::Clip => "loops, beats or bars",
            Self::Scene => "beats or bars",
        }
    }

    /// 設定をなくすコマンド。
    const fn clears(self) -> &'static str {
        match self {
            Self::Clip => "clip-clear-follow",
            Self::Scene => "scene-clear-follow",
        }
    }
}

/// 断られたノートが、どれのことか。番号の数え方が違う。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum NoteOf {
    /// クリップの中の番号。
    Clip,
    /// 足そうとした並びの中の番号。
    New,
    /// 写しの元の、クリップの中の番号。
    Copy,
}

impl NoteOf {
    const fn words(self) -> &'static str {
        match self {
            Self::Clip => "note",
            Self::New => "new note",
            Self::Copy => "the copy of note",
        }
    }
}

/// ウェーブテーブルになる、いちばん近い長さと、することを言う文。
fn nearest(below: Option<u64>, above: Option<u64>) -> String {
    let lengths: Vec<String> = [below, above]
        .into_iter()
        .flatten()
        .map(|own| own.to_string())
        .collect();
    let lengths = lengths.join(" or ");
    format!("Cut or pad it to {lengths} frames in another program, or cut waves out of it with `aoto table-cut`")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum ValueError {
    // ---- プロジェクトの数と、クリップとノート ----
    #[error("a project holds at most {MAX_TRACKS} tracks")]
    TooManyTracks,
    #[error("tempo must be between {MIN_BPM} and {MAX_BPM} BPM")]
    Tempo,
    /// `most` は、その中身のクリップの上限。
    #[error("the length of this clip must be above 0 and at most {most} beats")]
    ClipLength {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        most: f64,
    },
    #[error("a clip holds at most {MAX_NOTES_PER_CLIP} notes")]
    TooManyNotes,
    #[error("pitch must be 0-127")]
    Pitch,
    #[error("velocity must be 1-127")]
    Velocity,
    #[error("note start must be inside the clip")]
    NoteStart,
    #[error("note length must be above 0 and at most {MAX_CLIP_BEATS} beats")]
    NoteLength,
    /// 決まりに合わないノートが、どれか。
    #[error("{} {number}: {why}", note.words())]
    Note {
        note: NoteOf,
        number: usize,
        why: Box<ValueError>,
    },
    #[error("the amount must be between 0 and 1")]
    QuantizeAmount,

    // ---- 名前 ----
    #[error("a name can be at most {MAX_NAME_BYTES} bytes long, not {found}")]
    LongName { found: usize },
    /// 使えない字。`letter` は Unicode の番号。
    #[error("a name cannot contain control characters, line breaks or characters that turn the direction of the text (found U+{letter:04X})")]
    UnfitName { letter: u32 },

    // ---- 音 ----
    #[error("an asset name must be 1 to {MAX_ASSET_NAME_BYTES} bytes long")]
    AssetName,
    #[error("an asset must be 1 to {MAX_ASSET_BYTES} bytes, not {found}")]
    AssetBytes {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        found: u64,
    },
    #[error("an asset must have 1 to {MAX_ASSET_CHANNELS} channels, not {found}")]
    AssetChannels { found: u16 },
    #[error("the sample rate of an asset must be {MIN_SAMPLE_RATE_HZ} to {MAX_SAMPLE_RATE_HZ} Hz, not {found}")]
    AssetRate { found: u32 },
    #[error("an asset of {bytes} bytes cannot hold {frames} frames of {channels} channels")]
    AssetFrames {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        bytes: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        frames: u64,
        channels: u16,
    },
    /// ウェーブテーブルにならない長さ。`below` と `above` は、なる長さのうち、いちばん近いもの。
    #[error("a wavetable needs a file of 1 to {MAX_TABLE_CYCLES} cycles of {TABLE_CYCLE_FRAMES} frames each, or one single cycle of {SHORTEST_TABLE_FRAMES} frames or more, but this one has {found} frames. {}", nearest(*.below, *.above))]
    TableFrames {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        found: u64,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        below: Option<u64>,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        above: Option<u64>,
    },
    #[error("a project holds at most {MAX_ASSETS} assets")]
    TooManyAssets,
    #[error("a range of frames must start before it ends and end at {frames} or earlier, but it is {start} to {end}")]
    FrameRange {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        start: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        end: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        frames: u64,
    },
    #[error("the start must be a frame before {frames}, not {start}")]
    StartFrame {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        start: u64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        frames: u64,
    },

    // ---- エンベロープと手の動き ----
    #[error("{param} must be a number, found {found}")]
    MixNotANumber {
        param: MixParam,
        #[serde(with = "crate::found::value")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundValue"))]
        found: ParamValue,
    },
    #[error("a macro goes from 0 to 1, found {found}")]
    MacroShare {
        #[serde(with = "crate::found::value")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundValue"))]
        found: ParamValue,
    },
    #[error("command {command} does not turn a knob, so a hand cannot do it")]
    NotAKnob { command: usize },
    #[error("commands {first} and {second} turn the same knob; put all its moves on one command")]
    SameKnob { first: usize, second: usize },
    #[error("a move names command {command}, but there are {count}")]
    MoveOfNoCommand { command: usize, count: usize },
    #[error("a gesture key must be 1 to {MAX_GESTURE_BYTES} bytes long")]
    GestureKey,

    // ---- フォローアクション ----
    #[error("a follow action happens after 1 to {MAX_FOLLOW_COUNT} {}", of.units())]
    FollowCount { of: FollowOf },
    #[error("the chance of a follow action must be 0 to {MAX_FOLLOW_CHANCE}")]
    FollowChance,
    #[error("one of the two follow actions needs a chance above 0 ({} removes both)", of.clears())]
    NoFollowChance { of: FollowOf },

    // ---- MIDI の割り当て ----
    #[error("a MIDI channel must be 1 to 16, not {found}")]
    MidiChannel { found: u8 },
    #[error("the id of a MIDI input must be 1 to {MAX_INPUT_BYTES} bytes long")]
    MidiInput,
    #[error("only CC 0 to {MAX_MAPPED_CC} can be mapped, not {found}: the rest are channel mode messages")]
    MidiCc { found: u8 },
    #[error("a 14-bit control starts at CC 0 to 31, not {found}: the lower half arrives at the number 32 higher")]
    MidiPairedCc { found: u8 },
    #[error("a MIDI note must be 0 to 127, not {found}")]
    MidiNote { found: u8 },
    #[error("the range of this mapping must stay {}between {from} and {to}, found {found}", if *whole { "a whole number " } else { "" })]
    MapRange {
        whole: bool,
        #[serde(with = "crate::found::single")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        from: f32,
        #[serde(with = "crate::found::single")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        to: f32,
        #[serde(with = "crate::found::single")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        found: f32,
    },
    #[error("a note cannot set a value: map a CC to it, or map the note to an operation")]
    NoteSetsNoValue,
    #[error("a 14-bit control or a relative encoder only moves a value: map a plain CC or a note to the operation")]
    KnobPressesNothing,
    #[error("the mapping of a value needs a range")]
    MappingWithoutRange,
    #[error("the mapping of an operation has no range")]
    MappingWithRange,
    #[error("this target has no device")]
    TargetWithoutDevice,
    #[error("this target has no macro")]
    TargetWithoutMacro,
    #[error("{0} is already mapped to this target")]
    AlreadyMapped(MapSource),
    #[error("a project holds at most {MAX_MAPPINGS} MIDI mappings")]
    TooManyMappings,

    // ---- 曲 ----
    #[error("a placement must lie between 0 and {MAX_SONG_BEATS} beats")]
    PlacementRange,
    #[error("a placement must be at least {} beats long", MIN_PLACEMENT.to_f64())]
    ShortPlacement,
    #[error("a placement can start at most {MAX_OFFSET_BEATS} beats into its clip")]
    PlacementOffset,
    #[error("a project holds at most {MAX_PLACEMENTS} placements in its song, and this would make {found}")]
    TooManyPlacements { found: usize },
    /// 動かせない配置が、どれか。
    #[error("placement {placement}: {why}")]
    Placement {
        placement: PlacementRef,
        why: Misfit,
    },
    #[error("a performance names each track once, in the order of the song")]
    MixedPerformance,
    #[error(
        "the scene has no clips: give both --length and --rests to put it into the song as a rest"
    )]
    EmptyScene,
    #[error("a split must be inside the placement ({start} to {end} beats)")]
    Split {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        start: f64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        end: f64,
    },

    /// 両端のフェードが、配置に入りきらない。
    #[error(
        "the two fades ({rise} and {fall} beats) must fit into the {length} beats of the placement"
    )]
    FadesTooLong {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        rise: f64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        fall: f64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        length: f64,
    },
    #[error("give the length of a fade: --fade-in, --fade-out or both")]
    NoFadeNamed,
    #[error("the time to insert must be longer than 0 beats")]
    NoTimeToInsert,
    /// 時間を入れると、曲にあるものが、曲の終わりを越える。
    #[error(
        "something in the song would reach beat {end}: the song ends at {MAX_SONG_BEATS} beats"
    )]
    PastTheSong {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        end: f64,
    },

    // ---- 途中の拍子の変化 ----
    #[error(
        "the start of the song takes its signature from time-signature-set, not from a change"
    )]
    SignatureChangeAtStart,
    #[error("no signature change at beat {at}")]
    NoSignatureChange {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        at: f64,
    },
    #[error("another signature change is already at beat {at}: remove it first")]
    SignatureChangeThere {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        at: f64,
    },
    #[error("a song holds at most {MAX_SIGNATURE_CHANGES} signature changes")]
    TooManySignatureChanges,

    // ---- 途中のテンポの変化 ----
    #[error("the start of the song takes its tempo from tempo-set, not from a change")]
    TempoChangeAtStart,
    #[error("no tempo change at beat {at}")]
    NoTempoChange {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        at: f64,
    },
    #[error(
        "the tempo change at beat {at} is less than {least} beats after the one at beat {before} (beat 0 is the start of the song)",
        least = MIN_TEMPO_STRETCH.to_f64()
    )]
    TempoChangesTooClose {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        before: f64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        at: f64,
    },
    #[error("a song holds at most {MAX_TEMPO_CHANGES} tempo changes")]
    TooManyTempoChanges,

    // ---- 位置と範囲と、メトロノーム ----
    #[error("a position must be between 0 and {MAX_SONG_BEATS} beats")]
    Position,
    #[error("bars and beats count from 1 (the start is 1:1:0)")]
    BarsFromOne,
    #[error("a bar of {signature} has beats 1 to {}, not {found}", signature.numerator())]
    NoSuchBeat {
        signature: TimeSignature,
        found: u32,
    },
    #[error("a beat of {signature} has ticks 0 to {last}, not {found}")]
    NoSuchTick {
        signature: TimeSignature,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        last: u64,
        found: u32,
    },
    #[error("a range must lie between 0 and {MAX_SONG_BEATS} beats")]
    Range,
    #[error("a range must end after it starts")]
    BackwardsRange,
    #[error("a range must be at least {MIN_LOOP_BEATS} beats long")]
    ShortRange,
    #[error("the metronome level must be between {MIN_METRONOME_DB} and {MAX_METRONOME_DB} dB")]
    MetronomeLevel,
    #[error("the count-in is at most {MAX_COUNT_IN_BARS} bars (0 turns it off)")]
    CountIn,
    #[error(transparent)]
    Time(#[from] TimeError),
}

/// 選んだ配置を、まとめて動かせない理由。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum Misfit {
    #[error("it starts at beat {start}, so it cannot go {by} beats earlier")]
    TooEarly {
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        start: f64,
        #[serde(with = "crate::found::double")]
        #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
        by: f64,
    },
    #[error("there is no track that far to put it on")]
    NoTrack,
}
