//! [`App`] のすること。1 つのファイルが、1 つの話。項目は [`App`] の宣言 (`lib.rs`) にある。

pub(crate) mod assets;
mod commit;
mod disk;
mod edits;
mod hear;
mod request;
mod setup;
mod shelves;
mod takes;
mod view;
mod work;

pub(crate) use assets::{asset_state, without_folder};
pub(crate) use hear::LoadRun;
pub(crate) use request::Reply;
pub(crate) use setup::{NO_KEYS, NO_LIBRARY, NO_RECOVERY_FOLDER, NO_SOUNDS};
pub(crate) use shelves::looked;

#[cfg(doc)]
use crate::App;
