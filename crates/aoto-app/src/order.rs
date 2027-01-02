//! [`App::execute`] に渡せるもの。

use crate::ahead::Fetched;
use crate::exports::Exported;
use crate::jobs::Finished;
use crate::reads::ReadDone;
use crate::recording::Recorded;
use crate::saves::Stored;
use crate::searches::Searched;
use crate::sounds::Scanned;
use aoto_ipc::Request;

#[cfg(doc)]
use crate::{App, Loaded};

/// [`App::execute`] に渡すもの: 依頼、準備の終わった仕事 ([`Finished`])、読み込んだ音 ([`Loaded`])、終わった録音 ([`Recorded`])。どれも、そのまま渡せる。
pub struct Order<'r>(pub(crate) Asked<'r>);

pub(crate) enum Asked<'r> {
    Request(&'r Request),
    /// 依頼と、そのために錠の外で読んでおいたもの。
    Fetched(&'r Request, Box<Fetched>),
    /// 依頼と、パッドを押した時刻。
    Pressed(&'r Request, u64),
    Finished(Box<Finished>),
    Scanned(Scanned),
    Read(ReadDone),
    Searched(Searched),
    Exported(Exported),
    Stored(Box<Stored>),
    Recorded(Box<Recorded>),
}

impl<'r> Order<'r> {
    /// 依頼に、錠の外で読んでおいたもの ([`crate::App::ahead`]) を添える。なければ、依頼だけ。
    #[must_use]
    pub fn with(request: &'r Request, fetched: Option<Fetched>) -> Self {
        Self(match fetched {
            Some(fetched) => Asked::Fetched(request, Box::new(fetched)),
            None => Asked::Request(request),
        })
    }

    /// 割り当てたパッドを、時刻 `at` (ホストの時計、ナノ秒) に押した依頼。同じ依頼をそのまま渡すのと、起動の境界の決まり方だけが
    /// 違う (`aoto_engine::launch` の「パッドで押した依頼」)。
    #[must_use]
    pub const fn pressed(request: &'r Request, at: u64) -> Self {
        Self(Asked::Pressed(request, at))
    }
}

impl<'r> From<&'r Request> for Order<'r> {
    fn from(request: &'r Request) -> Self {
        Self(Asked::Request(request))
    }
}

impl From<Scanned> for Order<'_> {
    fn from(scanned: Scanned) -> Self {
        Self(Asked::Scanned(scanned))
    }
}

impl From<Searched> for Order<'_> {
    fn from(searched: Searched) -> Self {
        Self(Asked::Searched(searched))
    }
}

impl From<Exported> for Order<'_> {
    fn from(exported: Exported) -> Self {
        Self(Asked::Exported(exported))
    }
}

impl From<Stored> for Order<'_> {
    fn from(stored: Stored) -> Self {
        Self(Asked::Stored(Box::new(stored)))
    }
}

impl From<ReadDone> for Order<'_> {
    fn from(done: ReadDone) -> Self {
        Self(Asked::Read(done))
    }
}

impl From<Finished> for Order<'_> {
    fn from(finished: Finished) -> Self {
        Self(Asked::Finished(Box::new(finished)))
    }
}

impl From<Recorded> for Order<'_> {
    fn from(recorded: Recorded) -> Self {
        Self(Asked::Recorded(Box::new(recorded)))
    }
}
