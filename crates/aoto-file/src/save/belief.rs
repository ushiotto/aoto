//! 保存する側が信じていた版と、ディスクにある版を比べる。

use super::{Place, Seen};
use crate::progress::{Part, Progress};
use crate::{FileError, Files, Identity};

/// 保存する側が、いまディスクにあると信じている中身。保存は、排他の中でこれを確かめてから書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Belief {
    /// その場所に、ファイルはない (新しい場所への保存)。
    Absent,
    /// その場所に、この中身のファイルがある (読んだとき・前に保存したときの指紋)。
    Holds(Identity),
    /// 信じていることはない。排他を取ってから見つけた版を (なければ、何もないところに) 置き換える。
    /// アプリは使わない (上書きは、置き換える版の指紋を添えて [`Belief::Holds`] で頼む)。
    Unchecked,
}

/// ディスクにあったものが、信じていた中身と、どう違ったか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Conflict {
    /// 別の中身になっている (読んだあとで、ほかの誰かが保存した)。
    #[error("the file was changed since it was read (another aoto, or another program, saved it in between)")]
    Changed,
    /// なくなっている。
    #[error("the file was removed or moved since it was read")]
    Vanished,
    /// ないはずの場所に、ファイルがある。
    #[error("there is already a file, and it is not the one this project was read from")]
    Exists,
}

impl Belief {
    /// いま `place` にあるもの (`found`) が信じていた中身と違えば、断る。`writing` は、これから書く中身。
    fn hold(self, place: &Place, found: Option<Seen>, writing: Identity) -> Result<(), FileError> {
        let found = found.map(|seen| seen.identity);
        self.check(found, writing)
            .map_err(|reason| place.conflict(reason, found))
    }

    /// `found` (いまディスクにある中身。なければ `None`) が、信じていた中身と合うか。
    /// これから書く中身 (`writing`) と同じものがもうあるなら、誰の変更も消さないので、合うものとして通す。
    fn check(self, found: Option<Identity>, writing: Identity) -> Result<(), Conflict> {
        if found == Some(writing) {
            return Ok(());
        }
        match (self, found) {
            (Self::Unchecked, _) | (Self::Absent, None) => Ok(()),
            (Self::Holds(believed), Some(found)) if believed == found => Ok(()),
            (Self::Absent, Some(_)) => Err(Conflict::Exists),
            (Self::Holds(_), Some(_)) => Err(Conflict::Changed),
            (Self::Holds(_), None) => Err(Conflict::Vanished),
        }
    }
}

/// 保存先を、長い準備のあいだに比べた結果 ([`crate::prepare_target`])。確定は、これがないとできない。
///
/// 比べたときの見た目のままなら、確定は、保存先を読まない。変わっていれば、上限まで読み直して、もう 1 度比べる。
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub(crate) belief: Belief,
    pub(crate) seen: Option<Seen>,
}

impl Target {
    /// 保存先にあると信じている中身。
    #[must_use]
    pub const fn belief(&self) -> Belief {
        self.belief
    }

    /// `place` にあるものを読み、`belief` と違えば断る。`writing` は、これから書く中身。
    pub(crate) fn compare(
        files: &(impl Files + ?Sized),
        place: &Place,
        belief: Belief,
        known: Option<Seen>,
        writing: Identity,
        part: &Part<'_>,
    ) -> Result<(Self, Option<u32>), FileError> {
        let found = place.see(files, part, known)?;
        let (seen, mode) = found.unzip();
        belief.hold(place, seen, writing)?;
        Ok((Self { belief, seen }, mode))
    }

    /// `place` にあるものを読み、`belief` のままなら返す。違えば `None`。
    pub(crate) fn unchanged(
        files: &(impl Files + ?Sized),
        place: &Place,
        belief: Belief,
    ) -> Result<Option<Self>, FileError> {
        let progress = Progress::default();
        let seen = place.see(files, &progress.part(0), None)?;
        let seen = seen.map(|(seen, _)| seen);
        let same = match (belief, seen) {
            (Belief::Unchecked, _) | (Belief::Absent, None) => true,
            (Belief::Holds(believed), Some(found)) => believed == found.identity,
            (Belief::Absent, Some(_)) | (Belief::Holds(_), None) => false,
        };
        Ok(same.then_some(Self { belief, seen }))
    }
}
