//! 断りの見本: [`CommandError`] と、その中の理由の、すべての種類を 1 つずつ。
//!
//! 種類が足りなければ、`refusals.rs` の `there_is_a_sample_of_every_reason` が落ちる。小数は、どれも JSON の数にならない
//! 値にする (`every_sample_holds_the_numbers_json_cannot_write`)。

use aoto_core::{
    ChainError, ClipParam, ClipParamError, CommandError, DeviceKind, EnvelopeError, FollowOf, Host,
    LfoError, LfoRate, Location, Misfit, MixError, MixParam, NoRackChain, NoteOf, PadError,
    ParamError, ParamId, ParamValue, RackError, RoutingError, Supply, TimeError, TimeSignature,
    TrackRole, ValueError, WarpError,
};
use aoto_ipc::{
    AppReason, AudioRefusalReason, DiskRefusal, JobKind, KeyFault, KeyFixed, KeyHolder,
    PresetPlace, SampleStatus, StopReason,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

fn json<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("a sample")
}

/// 番号か ID。
fn number<T: DeserializeOwned>(value: u64) -> T {
    json(json!(value))
}

/// すべての見本。
pub fn all() -> Vec<CommandError> {
    let mut all = own();
    all.extend(pad_errors().into_iter().map(CommandError::Pad));
    all.extend(param_errors().into_iter().map(CommandError::InvalidParam));
    all.push(CommandError::InvalidMix(MixError {
        param: MixParam::Pan,
        allowed: "-1 to 1".to_owned(),
        found: f32::NAN,
    }));
    all.extend(routing_errors().into_iter().map(CommandError::Routing));
    all.push(CommandError::InvalidClipParam(ClipParamError {
        param: ClipParam::Fine,
        allowed: "-100 to 100".to_owned(),
        found: f32::INFINITY,
    }));
    all.extend(warp_errors().into_iter().map(CommandError::Warp));
    all.extend(envelope_errors().into_iter().map(CommandError::Envelope));
    all.extend(lfo_errors().into_iter().map(CommandError::Lfo));
    all.extend(chain_errors().into_iter().map(CommandError::Chain));
    all.extend(rack_errors().into_iter().map(CommandError::Rack));
    all.extend(value_errors().into_iter().map(CommandError::InvalidValue));
    let inside = all.iter().map(|own| CommandError::InBatch {
        position: 2,
        source: Box::new(own.clone()),
    });
    let inside: Vec<_> = inside.collect();
    all.extend(inside);
    all
}

fn own() -> Vec<CommandError> {
    vec![
        CommandError::NoSuchTrack(number(1)),
        CommandError::NoSuchScene(number(2)),
        CommandError::NoSuchClip {
            track: number(1),
            clip: number(2),
        },
        CommandError::NoSuchPlacement {
            track: number(1),
            placement: json(json!({"clip": 7})),
        },
        CommandError::InTheSong {
            track: number(1),
            clip: number(2),
        },
        CommandError::NoPlacementsNamed,
        CommandError::EmptySong,
        CommandError::PlacementNamedTwice(json(json!({"clip": 7}))),
        CommandError::NotInTheSong(json(json!({"clip": 7}))),
        CommandError::TooManyParts { found: 3 },
        CommandError::NoSuchNote(json(json!({"id": 9}))),
        CommandError::NoNotesNamed,
        CommandError::NothingToEdit {
            track: number(1),
            scene: number(2),
        },
        CommandError::NoteNamedTwice(json(json!({"id": 9}))),
        CommandError::EmptySlot {
            track: number(1),
            scene: number(2),
        },
        CommandError::NoSuchDevice {
            track: json(json!("master")),
            device: number(3),
        },
        CommandError::NoSuchPad {
            track: number(1),
            pad: number(4),
        },
        CommandError::NoSuchAsset(number(5)),
        CommandError::NoSuchMapping(number(6)),
        CommandError::SoundLeaving {
            name: "kick.wav".to_owned(),
        },
        CommandError::AssetInUse {
            asset: number(11),
            by: Location::Device {
                track: Host::Master,
                device: 2,
            },
        },
        CommandError::NoClips {
            track: number(1),
            role: TrackRole::Return,
        },
        CommandError::NoInstrument { track: number(1) },
        CommandError::NeedsInstrumentTrack { track: number(1) },
        CommandError::NeedsAudioTrack { track: number(1) },
        CommandError::NothingToMonitor { track: number(1) },
        CommandError::SlotTaken {
            track: number(1),
            scene: number(2),
        },
        CommandError::NoSuchTrackPlace {
            position: 3,
            last: 3,
        },
        CommandError::NoSuchScenePlace {
            position: 3,
            last: 3,
        },
        CommandError::NoEmptySlotBelow {
            track: number(1),
            scene: number(2),
        },
        CommandError::NotANoteClip {
            track: number(1),
            scene: number(2),
        },
        CommandError::NotAnAudioClip {
            track: number(1),
            scene: number(2),
        },
        CommandError::NoSuchLfo {
            track: number(1),
            lfo: number(1),
        },
        CommandError::NoSuchRack {
            track: json(json!("master")),
            rack: number(1),
        },
        CommandError::NoSuchRackChain {
            track: json(json!("master")),
            rack: number(1),
            chain: number(2),
        },
        CommandError::NoSuchMacro {
            track: json(json!("master")),
            r#macro: json(json!({"rack": 1, "macro": 2})),
        },
        CommandError::StaleRevision {
            expected: number(8),
            actual: number(8),
        },
        CommandError::Exhausted(Supply::Ids),
        CommandError::NotAnEdit,
        CommandError::EmptyBatch,
        CommandError::GestureNeedsEdit,
        CommandError::BrokenHistory("what is wrong".to_owned()),
        CommandError::TooManyLaunches {
            track: number(11),
            limit: 3,
        },
        CommandError::NothingToUndo,
        CommandError::NothingToRedo,
    ]
}

fn chain_errors() -> Vec<ChainError> {
    vec![
        ChainError::InstrumentIsFixed,
        ChainError::Full,
        ChainError::TooManyHistories,
        ChainError::NoSuchPosition {
            position: 3,
            first: 3,
            last: 3,
        },
        ChainError::NoSuchNotePosition {
            position: 3,
            first: 3,
            last: 3,
        },
        ChainError::NoPlaceForNotes,
        ChainError::NoInstrument,
        ChainError::OutOfOrder,
        ChainError::NoPlaceForInstrument,
    ]
}

fn envelope_errors() -> Vec<EnvelopeError> {
    vec![
        EnvelopeError::NotAutomatable {
            param: ParamId::DriveDb,
        },
        EnvelopeError::OnlyHolds {
            param: ParamId::DriveDb,
        },
        EnvelopeError::LineToOff {
            param: ParamId::DriveDb,
        },
        EnvelopeError::NoPoints,
        EnvelopeError::TooManyPoints { found: 3 },
        EnvelopeError::TooManyEnvelopes { found: 3 },
        EnvelopeError::OutOfTime {
            found: f64::INFINITY,
            last: f64::INFINITY,
        },
        EnvelopeError::OutOfOrder {
            found: f64::INFINITY,
            after: f64::INFINITY,
        },
        EnvelopeError::BendOutOfRange {
            found: f64::INFINITY,
        },
        EnvelopeError::NoEnvelope {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        EnvelopeError::OnMaster,
        EnvelopeError::NotOnMaster {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        EnvelopeError::NoSuchPoint { point: 3, count: 3 },
        EnvelopeError::NoSuchTarget {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        EnvelopeError::Twice {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        EnvelopeError::Unsorted {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
    ]
}

fn lfo_errors() -> Vec<LfoError> {
    vec![
        LfoError::Rate {
            rate: LfoRate::Hz(f64::NAN),
        },
        LfoError::Phase { found: f32::NAN },
        LfoError::Depth { found: f32::NAN },
        LfoError::NotLinear {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        LfoError::NotOfNotes {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        LfoError::NoNotes,
        LfoError::TooMany { found: 3 },
        LfoError::TooManyTargets { found: 3 },
        LfoError::NoTarget {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        LfoError::NoSuchTarget {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
        LfoError::Unsorted {
            target: json(json!({"type": "track_mix", "param": "pan"})),
        },
    ]
}

fn pad_errors() -> Vec<PadError> {
    vec![
        PadError::TooMany,
        PadError::Note { pad: number(11) },
        PadError::Strength { pad: number(11) },
        PadError::LongName { pad: number(11) },
        PadError::Value {
            pad: number(11),
            param: ParamId::DriveDb,
        },
        PadError::Taken {
            pad: number(11),
            note: 36,
            low: 36,
            high: 36,
        },
        PadError::Disordered { pad: number(11) },
        PadError::NoChain { pad: number(11) },
        PadError::OtherRack {
            problem: NoRackChain::NoRack,
        },
        PadError::NoInstrument,
    ]
}

fn param_errors() -> Vec<ParamError> {
    vec![
        ParamError::OutOfRange {
            param: ParamId::DriveDb,
            allowed: "what is wrong".to_owned(),
            found: f32::NAN,
        },
        ParamError::NotANumber {
            param: ParamId::DriveDb,
            allowed: "what is wrong".to_owned(),
        },
        ParamError::NotAnInteger {
            param: ParamId::DriveDb,
            allowed: "what is wrong".to_owned(),
            found: f32::NAN,
        },
        ParamError::NotAChoice {
            param: ParamId::DriveDb,
            allowed: "what is wrong".to_owned(),
            found: ParamValue::Number(f32::NAN),
        },
        ParamError::NoSuchParam {
            device: DeviceKind::Compressor,
            param: ParamId::DriveDb,
        },
        ParamError::NotOfAPad {
            param: ParamId::DriveDb,
        },
    ]
}

fn rack_errors() -> Vec<RackError> {
    vec![
        RackError::Keyed {
            rack: number(11),
            device: number(11),
        },
        RackError::NotAnEffect {
            rack: number(11),
            device: number(11),
        },
        RackError::NoSuchDevice {
            rack: number(11),
            device: number(11),
        },
        RackError::Twice {
            rack: number(11),
            device: number(11),
        },
        RackError::Apart {
            rack: number(11),
            device: number(11),
        },
        RackError::Empty { rack: number(11) },
        RackError::Gain { chain: number(11) },
        RackError::TooManyRacks,
        RackError::TooManyChains { rack: number(11) },
        RackError::LongName { chain: number(11) },
        RackError::RackInRack {
            inside: number(11),
            position: 3,
            before: 3,
            after: 3,
        },
        RackError::Inside {
            rack: number(11),
            position: 3,
            before: 3,
            after: 3,
        },
        RackError::Leaves {
            rack: number(11),
            device: number(11),
            first: 3,
            last: 3,
        },
        RackError::Disordered { rack: number(11) },
        RackError::Backwards,
        RackError::Grouped {
            rack: number(11),
            device: number(11),
        },
        RackError::NotGrouped { device: number(11) },
        RackError::KeyedAlready { device: number(11) },
        RackError::Parallel {
            rack: number(11),
            chains: 3,
        },
        RackError::NotAtUnity { rack: number(11) },
        RackError::Silenced { rack: number(11) },
        RackError::OnlyChain {
            rack: number(11),
            chain: number(11),
        },
        RackError::Bypassed { rack: number(11) },
        RackError::TooManyLines {
            rack: number(11),
            found: 40,
        },
        RackError::LastDevices {
            rack: number(11),
            chain: number(11),
        },
        RackError::Beyond {
            chain: number(11),
            position: 3,
            first: 3,
            last: 3,
        },
        RackError::LastOut {
            rack: number(11),
            device: number(11),
        },
        RackError::TooManyMacros { rack: number(11) },
        RackError::TooManyMacroTargets { id: number(11) },
        RackError::LongMacroName { id: number(11) },
        RackError::MacroValue { id: number(11) },
        RackError::MacroOutside {
            rack: number(11),
            id: number(11),
            device: number(11),
        },
        RackError::MacroParam {
            id: number(11),
            device: number(11),
            param: ParamId::DriveDb,
        },
        RackError::MacroNotLinear {
            id: number(11),
            param: ParamId::DriveDb,
        },
        RackError::MacroRange {
            id: number(11),
            param: ParamId::DriveDb,
        },
        RackError::MacroNotMapped {
            id: number(11),
            device: number(11),
            param: ParamId::DriveDb,
        },
        RackError::MacroUnsorted { id: number(11) },
        RackError::MacroContested {
            device: number(11),
            param: ParamId::DriveDb,
        },
    ]
}

fn routing_errors() -> Vec<RoutingError> {
    let mut all = vec![
        RoutingError::NotAGroup(number(11)),
        RoutingError::NotAReturn(number(11)),
        RoutingError::ReturnIntoGroup,
        RoutingError::Loop(number(11)),
        RoutingError::TooDeep,
        RoutingError::TooManyReturns,
        RoutingError::Unordered(number(11)),
        RoutingError::NoSuchSend {
            from: number(11),
            to: number(11),
        },
        RoutingError::NoKey(DeviceKind::Compressor),
        RoutingError::NoSuchKey(number(11)),
        RoutingError::TooManyKeys,
    ];
    all.push(RoutingError::Level(MixError {
        param: MixParam::Pan,
        allowed: "-1 to 1".to_owned(),
        found: f32::NAN,
    }));
    all.extend(rack_errors().into_iter().map(RoutingError::Rack));
    all
}

fn warp_errors() -> Vec<WarpError> {
    vec![
        WarpError::NoTempo,
        WarpError::TooFewMarkers,
        WarpError::TooManyMarkers { found: 3 },
        WarpError::NoSuchMarker {
            marker: 3,
            count: 3,
        },
        WarpError::OutOfSound {
            found: 48_000,
            frames: 48_000,
        },
        WarpError::OutOfTime {
            found: f64::INFINITY,
        },
        WarpError::OutOfOrder {
            frame: 48_000,
            beat: f64::INFINITY,
            after_frame: 48_000,
            after_beat: f64::INFINITY,
        },
        WarpError::TempoOutOfRange {
            from: 48_000,
            to: 48_000,
            found: f64::INFINITY,
        },
        WarpError::SlopeOutOfRange {
            from: 48_000,
            to: 48_000,
            found: f64::INFINITY,
        },
        WarpError::NoBars {
            found: f64::INFINITY,
        },
    ]
}

fn value_errors() -> Vec<ValueError> {
    let mut all = plain_value_errors();
    all.extend(measured_value_errors());
    all.extend(
        [
            TimeError::BpmOutOfRange,
            TimeError::SampleRateOutOfRange,
            TimeError::InvalidTimeSignature,
            TimeError::BeatsOutOfRange,
            TimeError::TempoChangesOutOfOrder,
            TimeError::ReversedRange,
            TimeError::EmptyLoop,
        ]
        .map(ValueError::Time),
    );
    all.extend(
        [NoteOf::Clip, NoteOf::New, NoteOf::Copy].map(|note| ValueError::Note {
            note,
            number: 3,
            why: Box::new(ValueError::Pitch),
        }),
    );
    all
}

fn plain_value_errors() -> Vec<ValueError> {
    vec![
        ValueError::TooManyTracks,
        ValueError::Tempo,
        ValueError::ClipLength {
            most: f64::INFINITY,
        },
        ValueError::TooManyNotes,
        ValueError::Pitch,
        ValueError::Velocity,
        ValueError::NoteStart,
        ValueError::NoteLength,
        ValueError::QuantizeAmount,
        ValueError::AssetName,
        ValueError::TooManyAssets,
        ValueError::GestureKey,
        ValueError::FollowChance,
        ValueError::MidiInput,
        ValueError::NoteSetsNoValue,
        ValueError::KnobPressesNothing,
        ValueError::MappingWithoutRange,
        ValueError::MappingWithRange,
        ValueError::TargetWithoutDevice,
        ValueError::TargetWithoutMacro,
        ValueError::TooManyMappings,
        ValueError::PlacementRange,
        ValueError::ShortPlacement,
        ValueError::PlacementOffset,
        ValueError::MixedPerformance,
        ValueError::EmptyScene,
        ValueError::Position,
        ValueError::BarsFromOne,
        ValueError::Range,
        ValueError::BackwardsRange,
        ValueError::ShortRange,
        ValueError::MetronomeLevel,
        ValueError::CountIn,
    ]
}

fn measured_value_errors() -> Vec<ValueError> {
    let signature = TimeSignature::default();
    vec![
        ValueError::LongName { found: 300 },
        ValueError::UnfitName { letter: 0x202E },
        ValueError::AssetBytes { found: 0 },
        ValueError::AssetChannels { found: 9 },
        ValueError::AssetRate { found: 1 },
        ValueError::TableFrames {
            found: 48_000,
            below: Some(47_104),
            above: Some(49_152),
        },
        ValueError::TableFrames {
            found: 9,
            below: None,
            above: Some(16),
        },
        ValueError::AssetFrames {
            bytes: 4,
            frames: 100,
            channels: 2,
        },
        ValueError::FrameRange {
            start: 9,
            end: 3,
            frames: 100,
        },
        ValueError::StartFrame {
            start: 100,
            frames: 100,
        },
        ValueError::MixNotANumber {
            param: MixParam::Pan,
            found: ParamValue::Number(f32::NAN),
        },
        ValueError::MacroShare {
            found: ParamValue::Number(f32::INFINITY),
        },
        ValueError::NotAKnob { command: 1 },
        ValueError::SameKnob {
            first: 1,
            second: 2,
        },
        ValueError::MoveOfNoCommand {
            command: 3,
            count: 2,
        },
        ValueError::FollowCount { of: FollowOf::Clip },
        ValueError::FollowCount {
            of: FollowOf::Scene,
        },
        ValueError::NoFollowChance { of: FollowOf::Clip },
        ValueError::NoFollowChance {
            of: FollowOf::Scene,
        },
        ValueError::MidiChannel { found: 17 },
        ValueError::MidiCc { found: 121 },
        ValueError::MidiPairedCc { found: 32 },
        ValueError::MidiNote { found: 200 },
        ValueError::MapRange {
            whole: true,
            from: f32::NAN,
            to: f32::NAN,
            found: f32::NAN,
        },
        ValueError::AlreadyMapped(json(json!({
            "input": null, "channel": 1, "control": { "cc": 74 }
        }))),
        ValueError::TooManyPlacements { found: 3 },
        ValueError::Placement {
            placement: json(json!({ "clip": 7 })),
            why: Misfit::TooEarly {
                start: f64::NAN,
                by: f64::INFINITY,
            },
        },
        ValueError::Placement {
            placement: json(json!({ "clip": 7 })),
            why: Misfit::NoTrack,
        },
        ValueError::NoTimeToInsert,
        ValueError::PastTheSong { end: f64::INFINITY },
        ValueError::SignatureChangeAtStart,
        ValueError::NoSignatureChange { at: f64::NAN },
        ValueError::SignatureChangeThere { at: f64::INFINITY },
        ValueError::TooManySignatureChanges,
        ValueError::TempoChangeAtStart,
        ValueError::NoTempoChange { at: f64::NAN },
        ValueError::TempoChangesTooClose {
            before: f64::NAN,
            at: f64::INFINITY,
        },
        ValueError::TooManyTempoChanges,
        ValueError::FadesTooLong {
            rise: f64::NAN,
            fall: f64::NAN,
            length: f64::NAN,
        },
        ValueError::NoFadeNamed,
        ValueError::Split {
            start: f64::NAN,
            end: f64::NAN,
        },
        ValueError::NoSuchBeat {
            signature,
            found: 9,
        },
        ValueError::NoSuchTick {
            signature,
            last: 239,
            found: 300,
        },
    ]
}

/// 値で枝分かれしない、アプリの断りの理由。
fn plain_of_the_app() -> Vec<AppReason> {
    let path = || "/Users/me/Sounds/kick.wav".to_owned();
    vec![
        AppReason::NotAFile { path: path() },
        AppReason::UnsupportedSound { path: path() },
        AppReason::BrokenSound { path: path() },
        AppReason::SoundOutOfRange { path: path() },
        AppReason::LargeFile {
            path: path(),
            most: 1024 * 1024 * 1024,
        },
        AppReason::NewerProject { path: path() },
        AppReason::NotAProject { path: path() },
        AppReason::ManagedPlace { path: path() },
        AppReason::ForeignFile { path: path() },
        AppReason::OverProject,
        AppReason::NoRoom {
            needed: 2_000_000_000,
            free: 1_000_000,
        },
        AppReason::ChangedMeanwhile { path: path() },
        AppReason::FileBusy { path: path() },
        AppReason::FolderExists { path: path() },
        AppReason::StemsNeedFolder,
        AppReason::LongExport {
            seconds: 30_000.0,
            most: 22_369.6,
        },
        AppReason::EmptyRange,
        AppReason::UnreadableMidi { path: path() },
        AppReason::TooManyMidiNotes { found: 5_000 },
        AppReason::MidiTempoOutside {
            beat: 96.5,
            bpm: 12.5,
            count: 3,
        },
        AppReason::TooManyMidiTempos {
            found: 980,
            others: 40,
        },
        AppReason::LongMidiTempos,
        AppReason::NoNoteToWrite,
        AppReason::LongMidi,
        AppReason::LongRest,
        AppReason::SilentBounce,
        AppReason::SilentCut,
        AppReason::ShortCut {
            frames: 300,
            needed: 2_048,
        },
        AppReason::LongBounce {
            turns: 8,
            beats: 2_048.0,
        },
        AppReason::UnreadSounds {
            names: "kick.wav, snare.wav".to_owned(),
        },
        AppReason::IsKey,
        AppReason::LongLine { points: 9_000 },
        AppReason::NoMemory,
        AppReason::NoScene,
        AppReason::NoHits,
        AppReason::FadesInTheWay {
            param: ClipParam::FadeInMs,
        },
        AppReason::ShortLoop,
        AppReason::LongSound,
        AppReason::NotLoaded,
        AppReason::StreamedSound,
        AppReason::PresetTaken {
            name: "Warm".to_owned(),
        },
        AppReason::BadPresetName,
        AppReason::NewerPreset {
            name: "Warm".to_owned(),
        },
        AppReason::BrokenPreset {
            name: "Warm".to_owned(),
        },
        AppReason::PresetNotAsSeen {
            name: "Warm".to_owned(),
        },
        AppReason::NoSuchPreset {
            name: "Warm".to_owned(),
        },
        AppReason::PadSound {
            pads: "C1, D1".to_owned(),
        },
        AppReason::FolderListed { path: path() },
        AppReason::FolderNested {
            path: path(),
            other: "/Users/me/Sounds/Kits".to_owned(),
        },
        AppReason::TooManyFolders { most: 64 },
        AppReason::NotAFolder { path: path() },
        AppReason::OwnPlace {
            folder: "/Users/me/Sounds".to_owned(),
        },
        AppReason::Silenced,
        AppReason::SettingOvertaken,
        AppReason::Overtaken,
        AppReason::PunchIsOver,
        AppReason::NoRoomForNotes,
        AppReason::EmptyTake,
        AppReason::NoSuchLap { lap: 9, laps: 4 },
        AppReason::TakePlaced,
        taken(vec![held("複製", None)]),
        taken(vec![held("保存", None), held("全部選ぶ", None)]),
        taken(vec![held("選択を動かす", Some(KeyFixed::Direction))]),
        AppReason::KeyReserved {
            key: "cmd+z".to_owned(),
        },
        fixed(KeyFixed::Direction),
        fixed(KeyFixed::Menu),
        fixed(KeyFixed::Dialog),
        bad_key("hyper", KeyFault::Unknown),
        bad_key("ctrl+s", KeyFault::Control),
        bad_key("alt+s", KeyFault::OptionWithCharacter),
        bad_key("shift+1", KeyFault::ShiftWithSign),
        AppReason::KeysUnreadable { path: path() },
    ]
}

fn taken(holders: Vec<KeyHolder>) -> AppReason {
    AppReason::KeyTaken {
        key: "cmd+d".to_owned(),
        holders,
    }
}

fn held(label: &str, fixed: Option<KeyFixed>) -> KeyHolder {
    KeyHolder {
        operation: "an_operation".to_owned(),
        label: label.to_owned(),
        area: "grid".to_owned(),
        fixed,
    }
}

fn fixed(why: KeyFixed) -> AppReason {
    AppReason::KeyIsFixed {
        operation: "cancel".to_owned(),
        why,
    }
}

fn bad_key(text: &str, why: KeyFault) -> AppReason {
    AppReason::BadKey {
        text: text.to_owned(),
        why,
    }
}

/// アプリの断りの理由の、すべての種類。
pub fn of_the_app() -> Vec<AppReason> {
    let path = || "/Users/me/Sounds/kick.wav".to_owned();
    let mut all = plain_of_the_app();
    let disk = [
        DiskRefusal::Forbidden,
        DiskRefusal::NotAllowed,
        DiskRefusal::Full,
        DiskRefusal::Gone,
        DiskRefusal::ReadOnly,
        DiskRefusal::NotAnswering,
        DiskRefusal::Other,
    ];
    all.extend(disk.map(|why| AppReason::Disk { path: path(), why }));
    all.extend(disk.map(|why| AppReason::ProjectNotRead { path: path(), why }));
    all.extend([
        AppReason::SaveRunning { path: path() },
        AppReason::SavesStuck { count: 4 },
        AppReason::JobRunning {
            kind: JobKind::Import,
            places: Vec::new(),
        },
        AppReason::JobRunning {
            kind: JobKind::Import,
            places: vec![path()],
        },
        AppReason::JobRunning {
            kind: JobKind::Import,
            places: vec![path(), path()],
        },
        AppReason::PlaceNotAnswering { path: path() },
        AppReason::SavedWithoutNewSounds { path: path() },
    ]);
    let states = [
        SampleStatus::Missing,
        SampleStatus::Damaged,
        SampleStatus::Unreadable,
        SampleStatus::NoMemory,
    ];
    all.extend(states.map(|why| AppReason::SoundNotRead {
        name: "kick.wav".to_owned(),
        why,
    }));
    all.extend(states.map(|why| AppReason::SoundNotHeard {
        name: "kick.wav".to_owned(),
        why,
    }));
    let audio = [
        AudioRefusalReason::NeedsApp,
        AudioRefusalReason::EmptyChange,
        AudioRefusalReason::UnknownDevice,
        AudioRefusalReason::NoDevice,
        AudioRefusalReason::UnsupportedSampleRate,
        AudioRefusalReason::UnsupportedBuffer,
        AudioRefusalReason::UnsupportedPair,
        AudioRefusalReason::DevicesUnavailable,
        AudioRefusalReason::MetersBusy,
        AudioRefusalReason::OpenFailed,
        AudioRefusalReason::UnknownMidiInput,
        AudioRefusalReason::MidiUnavailable,
        AudioRefusalReason::BadMidi,
        AudioRefusalReason::NotPlaying,
        AudioRefusalReason::InputBusy,
        AudioRefusalReason::UnsupportedInput,
        AudioRefusalReason::BadOffset,
        AudioRefusalReason::PermissionDenied,
        AudioRefusalReason::InputLost,
        AudioRefusalReason::Precondition,
        AudioRefusalReason::StaleListen,
        AudioRefusalReason::Recording,
        AudioRefusalReason::SoundNotAnswering,
        AudioRefusalReason::BadLevel,
        AudioRefusalReason::PadSilent,
    ];
    all.extend(audio.map(|why| AppReason::Audio { why }));
    let stops = [
        StopReason::ProjectReplaced,
        StopReason::ProjectMoved,
        StopReason::ProjectEdited,
        StopReason::AssetChanged,
        StopReason::SlotLost,
        StopReason::TrackLost,
        StopReason::SamplerChanged,
        StopReason::SourceEdited,
        StopReason::SceneLost,
        StopReason::PadLost,
        StopReason::PadTaken,
        StopReason::TracksFull,
        StopReason::ChainChanged,
        StopReason::Quitting,
    ];
    all.extend(stops.map(|why| AppReason::Stopped { why }));
    let places = [
        PresetPlace::NoInstrumentHere,
        PresetPlace::NeedsInstrument,
        PresetPlace::InstrumentIsFixed,
        PresetPlace::OtherPart,
        PresetPlace::WholeRack,
        PresetPlace::NotARack,
    ];
    all.extend(places.map(|why| AppReason::PresetMisfit {
        name: "Warm".to_owned(),
        why,
    }));
    all.extend(
        [
            None,
            Some(Box::new(AppReason::BrokenSound { path: path() })),
        ]
        .map(|first| AppReason::SeveralRefused {
            of: 3,
            refused: 2,
            first,
        }),
    );
    all
}
