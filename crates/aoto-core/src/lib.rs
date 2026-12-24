//! aoto のコア。GUI も CLI も、状態を変えるときは必ず [`Command`] を
//! [`Session::dispatch`] に渡す。これ以外に状態を変える経路は作らない。

mod command;
mod project;
mod session;
mod time;

pub use command::{Command, CommandError};
pub use project::{
    Clip, Distortion, Filter, Instrument, Note, Project, Scene, Track, MAX_CRUSH_BITS,
    MAX_CRUSH_RATE_HZ, MAX_CUTOFF_HZ, MAX_TRACKS, MIN_CRUSH_RATE_HZ, MIN_CUTOFF_HZ,
};
pub use session::Session;
pub use time::{
    BeatRange, Beats, BlockEvent, BlockEvents, BlockSegment, BlockSplit, Bpm, FrameRange, Grid,
    LoopRegion, SampleFrame, SampleRate, Seek, TempoChange, TempoClock, TempoMap, TimeError,
    TimeSignature, MAX_SAMPLE_RATE_HZ, MAX_TIME_SIGNATURE_DENOMINATOR,
    MAX_TIME_SIGNATURE_NUMERATOR, MIN_SAMPLE_RATE_HZ, TICKS_PER_BEAT,
};
