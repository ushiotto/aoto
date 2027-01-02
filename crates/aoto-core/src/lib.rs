//! aoto のコア。GUI も CLI も、状態を変えるときは必ず [`Command`] を
//! [`Session::dispatch`] に渡す。これ以外に状態を変える経路は作らない。
//!
//! 状態は 2 つに分かれている: 保存されて Undo で戻る [`Project`] (文書) と、保存されない [`Runtime`] (再生)。
//! どのコマンドがどちらを変えるかは [`Command::class`] が決める。

mod aftermath;
mod assets;
mod audio_clip;
mod bounce;
mod chain_copy;
mod change;
mod choices;
mod command;
mod curve;
mod devices;
mod difference;
mod dynamics;
mod echo;
mod envelope;
mod exits;
mod fades;
mod families;
pub mod follow;
mod found;
mod history;
mod identity;
mod ids;
mod launch;
mod lfo;
mod macros;
mod mapping;
mod midi;
mod mixer;
mod moving;
mod name_tempo;
mod names;
mod note_devices;
mod note_transform;
mod noted;
mod notes;
mod opened;
mod overrides;
mod pad_plan;
mod pads;
mod parameters;
mod performed;
mod placements;
mod points;
mod project;
mod rack_plan;
mod racks;
mod routing;
mod runtime;
mod scene_follow;
mod session;
mod signatures;
mod song;
mod song_time;
#[cfg(feature = "proptest")]
pub mod strategies;
mod stroke;
mod take;
mod target;
mod tempos;
mod time;
mod time_edit;
mod track_places;
mod transport;
mod value_error;
mod warp;

pub use aftermath::Aftermath;
pub use assets::{
    asset_file_name, Asset, AssetSlot, AssetSource, Need, MAX_ASSETS, MAX_ASSET_BYTES,
    MAX_ASSET_CHANNELS, MAX_ASSET_NAME_BYTES, MAX_TABLE_CYCLES, SHORTEST_TABLE_FRAMES,
    TABLE_CYCLE_FRAMES,
};
pub use audio_clip::{
    cut_clips, whole_beats, AudioClip, AudioSpans, ClipCatalog, ClipParam, ClipParamDescriptor,
    ClipParamError, CutClip, FrameSpan, MAX_ASSET_FRAMES,
};
pub use chain_copy::StayedTargets;
pub use choices::{
    AnalogFilter, AnalogWave, BandSwitch, Distortion, Filter, FmShape, Instrument, SampleMode,
    SatShape, WaveTable,
};
pub use command::{family, Command, CommandClass, CommandError, Family, Supply};
pub use curve::Bend;
pub use devices::{
    AnalogSettings, ArpeggiatorSettings, ChainError, ChainPart, ChordSettings, ChorusSettings,
    CompressorSettings, DelaySettings, Device, DeviceKind, DeviceSettings, EqSettings, FmSettings,
    LimiterSettings, PadSettings, ReverbSettings, SamplerSettings, ScaleSettings,
    WavetableSettings, LEGACY_CHAIN, MAX_CHORD_NOTES, MAX_DEVICES_PER_TRACK, MAX_EFFECTS_PER_TRACK,
    MAX_HISTORY_DEVICES,
};
pub use dynamics::{Detector, MAX_KEYED_DEVICES, MAX_LOOKAHEAD_MS};
pub use echo::{DelayMode, DelaySync};
pub use envelope::{
    driven_values, line_to, value_on, DrivenValue, DroppedEnvelope, Envelope, EnvelopeError,
    EnvelopePoint, PointShape, MAX_ENVELOPES_PER_CLIP, MAX_ENVELOPE_POINTS,
};
pub use exits::ChainHearing;
pub use fades::Fades;
pub use follow::{
    FollowAction, FollowDeed, FollowUnit, MAX_FOLLOW_CHANCE, MAX_FOLLOW_COUNT, MIN_FOLLOW,
};
pub use history::{HistoryPlace, InvalidHistory, Position, HISTORY_BYTE_BUDGET, MAX_GESTURE_BYTES};
pub use identity::{Identity, InvalidIdentity};
pub use ids::{
    AssetId, AssetRef, ChainPlace, ClipId, ClipRef, DeviceId, DeviceRef, Generation, Host, HostRef,
    InvalidSelector, LfoId, LfoRef, LineHome, LineHomeRef, MacroId, MacroRef, MappingId,
    MappingRef, NoteId, NoteRef, PadId, PadRef, ParamHome, PlacementRef, RackChainId, RackChainRef,
    RackId, RackRef, Ref, Revision, SceneId, SceneRef, TrackId, TrackRef, MAX_COUNTER,
};
pub use launch::{
    ClipLaunchSettings, ClipOrigin, EmptySlots, LaunchMode, LaunchQuantize, LaunchSettings,
};
pub use lfo::{
    Lfo, LfoError, LfoRate, LfoShape, LfoStart, LfoTarget, LFO_BEATS, LFO_HZ, MAX_LFOS_PER_TRACK,
    MAX_LFO_TARGETS,
};
pub use macros::{
    DroppedMacroTarget, Macro, MacroTarget, MAX_MACROS_PER_RACK, MAX_MACRO_NAME_BYTES,
    MAX_MACRO_TARGETS,
};
pub use mapping::{
    control_of, share_of, share_of_pair, DroppedMapping, MapControl, MapRange, MapSource,
    MapTarget, MapTargetRef, MappedTo, Mapping, MAX_INPUT_BYTES, MAX_MAPPED_CC, MAX_MAPPINGS,
    PRESSED_FROM,
};
pub use midi::{MidiMessage, MidiParser};
pub use mixer::{Master, MixCatalog, MixDescriptor, MixError, MixParam, Monitor, Strip};
pub use moving::{Moment, Movers};
pub use names::{tidy_name, MAX_NAME_BYTES};
pub use note_devices::{ArpStyle, ScaleOutside, ScaleRoot, ScaleType};
pub use note_transform::NoteTransform;
pub use noted::{Noted, NotedAt};
pub use notes::{NewNote, NotesRef, QuantizeGrid};
pub use opened::{aims, mover, opened, opened_to, turned_by_lines, OpenLine};
pub use overrides::{Hand, Override, ResumeScope, Sounding, Through};
pub use pad_plan::{check_pad_plans, PadPlan};
pub use pads::{
    check_pad_chains, check_pads, NoRackChain, Pad, PadCount, PadError, MAX_PADS_PER_TRACK,
    MAX_PAD_NAME_BYTES,
};
pub use parameters::{
    Automation, Catalog, InvalidParamValue, PadUse, ParamDescriptor, ParamError, ParamId,
    ParamValue, Range, Scaling, Smoothing, Unit, MAX_CHORUS_DEPTH_MS, MAX_CHORUS_VOICES,
    MAX_DELAY_MS, MAX_DELAY_OFFSET_MS, MAX_PRE_DELAY_MS, MIN_ARP_GATE,
};
pub use performed::{Laying, Performed, PerformedClip, PerformedStretch};
pub use placements::PlacementsRef;
pub use project::{
    check_velocity, Clip, ClipContent, InvalidProject, Location, Note, Project, ProjectFields,
    Scene, Track, MAX_AUDIO_CLIP_BEATS, MAX_BPM, MAX_CLIP_BEATS, MAX_NOTES_PER_CLIP, MAX_TRACKS,
    MIN_BPM,
};
pub use rack_plan::{check_plan, MacroAim, MacroPlan, RackLane, RackPlan};
pub use racks::{
    check_racks, rack_behind_the_source, rack_with, Rack, RackChain, RackError, Room,
    MAX_CHAINS_PER_RACK, MAX_CHAIN_NAME_BYTES, MAX_RACKS_PER_HOST,
};
pub use routing::{
    Heard, RefusedAdd, RefusedKeys, RefusedRoutes, RefusedTargets, RoutingError, TrackRole,
    TrackSend, MAX_GROUP_DEPTH, MAX_RETURNS,
};
pub use runtime::{
    ActiveReport, ActiveRow, LaneReport, Launch, LaunchAction, LaunchReport, LaunchRequest,
    Playing, RowReport, RowRequest, RowState, Runtime, SlotPhase, SlotState, SourceKind,
    TrackSource, DEFAULT_FOLLOW_SEED, MAX_PENDING_LAUNCHES,
};
pub use scene_follow::{SceneDeed, SceneFollow, SceneFollowUnit, MIN_SCENE_FOLLOW};
pub use session::{Drawn, ProjectView, Session};
pub use signatures::{ShortBar, MAX_SIGNATURE_CHANGES};
pub use song::{Placement, MAX_OFFSET_BEATS, MAX_PARTS, MAX_PLACEMENTS, MIN_PLACEMENT};
pub use song_time::{Meter, Pulse, SignatureChange, SongTime, Tempo};
pub use stroke::{along_the_song, merged, Passage, Stroke, Written, STEP};
pub use take::{GapReason, RecordEdge, TakeEnd, TakeGap, TakeSummary, TakeTurn};
pub use target::{
    Automated, EnvelopeTarget, EnvelopeTargetRef, LineTarget, LineTargetRef, NoMacro,
};
pub use tempos::{MAX_TEMPO_CHANGES, MIN_TEMPO_STRETCH};
pub use time::{
    BeatPosition, BeatRange, Beats, BeatsFrom, BlockEvent, BlockEvents, BlockSegment, BlockSplit,
    Bpm, FrameRange, Grid, LoopRegion, SampleFrame, SampleRate, Seek, TempoChange, TempoClock,
    TempoMap, TimeError, TimeSignature, Turned, MAX_SAMPLE_RATE_HZ, MAX_TIME_SIGNATURE_DENOMINATOR,
    MAX_TIME_SIGNATURE_NUMERATOR, MIN_CLIP_LOOP, MIN_SAMPLE_RATE_HZ, TICKS_PER_BEAT,
};
pub use time_edit::RemovedTime;
pub use transport::{
    BarBeatTick, InvalidPosition, Metronome, PunchWindow, SongPosition, Span, TransportSettings,
    TransportState, DEFAULT_METRONOME_DB, MAX_COUNT_IN_BARS, MAX_METRONOME_DB, MAX_SONG_BEATS,
    MIN_LOOP_BEATS, MIN_METRONOME_DB, POSITION_TICKS_PER_BEAT,
};
pub use value_error::{FollowOf, Misfit, NoteOf, ValueError};
pub use warp::{
    Warp, WarpError, WarpMarker, WarpMarkers, WarpMode, WarpScale, MAX_WARP_BEATS,
    MAX_WARP_MARKERS, WARP_TEMPOS,
};
