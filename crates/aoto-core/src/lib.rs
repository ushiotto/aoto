//! aoto のコア。GUI も CLI も、状態を変えるときは必ず [`Command`] を
//! [`Session::dispatch`] に渡す。これ以外に状態を変える経路は作らない。

mod command;
mod project;
mod session;

pub use command::{Command, CommandError};
pub use project::{Clip, Note, Project, Scene, Track};
pub use session::Session;
