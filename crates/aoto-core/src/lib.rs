//! aoto のコア。GUI も CLI も、状態を変えるときは必ず [`Command`] を
//! [`Session::dispatch`] に渡す。これ以外に状態を変える経路は作らない。

mod command;
mod project;
mod session;
#[cfg(feature = "proptest")]
pub mod strategies;

pub use command::{Command, CommandError};
pub use project::{
    Clip, Distortion, Filter, Instrument, InvalidProject, Location, Note, Project, Scene, Track,
    MAX_BPM, MAX_CLIP_BEATS, MAX_CRUSH_BITS, MAX_CRUSH_RATE_HZ, MAX_CUTOFF_HZ, MAX_DRIVE_DB,
    MAX_GAIN_DB, MAX_NOTES_PER_CLIP, MAX_TRACKS, MIN_BPM, MIN_CRUSH_RATE_HZ, MIN_CUTOFF_HZ,
    MIN_GAIN_DB,
};
pub use session::{Session, MAX_HISTORY};
