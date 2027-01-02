//! 写し終えた音を、アプリの錠の外で置くこと。
//!
//! ```text
//! Work::prepare   写す                                        → Copied  (書きかけ)
//! Copied::placed  中身の名前を付ける。プロジェクトの隣に触る  → Finished (置いてある。まだ仮のもの)
//! App::commit     参照を足す。ディスクには触らない            → 残すか、取り下げるかを決める
//! Settled         答えを取り出すとき: 取り下げる、排他を外す
//! ```
//!
//! 置いてから参照を足すまでに、ほかの編集が同じ中身を指すことがある。だから、確定しないときも、仕事のあいだに文書が指しはじめた中身
//! ([`Named`]) は取り下げない。取り下げるものは、済むまで、指せない ([`Going`])。
//!
//! 置いたあとでフォルダごと動かされても、参照は足す: 足りない音として、答えに出る ([`aoto_ipc::AssetStatus`])。保存した曲でも、同じ。

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use aoto_core::{AssetId, Project};
use aoto_file::assets::{Away, Going, Placed, Ready};
use aoto_file::{Identity, LeftFile};
use aoto_ipc::JobId;

use crate::jobs::{AssetsOf, Disk, Finished, Prepared};
use crate::keeping::{Keeping, Shared};
use crate::Error;

/// 準備したものと、写し終えた音 `S`。
pub(crate) struct Made<S> {
    pub(crate) what: Prepared,
    /// 曲のフォルダに置くもの。置く先は、頼まれたときに決めた。
    pub(crate) sounds: Option<(AssetsOf, S)>,
}

impl<S> From<Prepared> for Made<S> {
    fn from(what: Prepared) -> Self {
        Self { what, sounds: None }
    }
}

/// 準備のうち、写し終えたところまで ([`crate::Work::prepare`])。音は、まだ書きかけ: 手放せば消える。
#[must_use = "placed して、返ったものを App::execute に渡すまで、仕事は終わらない"]
pub struct Copied {
    pub(crate) id: JobId,
    pub(crate) files: Disk,
    pub(crate) outcome: Result<Made<Ready<Disk>>, Error>,
}

impl Copied {
    /// 音を置く。中身は読み書きしないが、答えないドライブでは返らないので、アプリの錠の外で。
    pub fn placed(self) -> Finished {
        let Self { id, files, outcome } = self;
        let place = |made| Self::place(&files, made);
        let placed = catch_unwind(AssertUnwindSafe(|| outcome.and_then(place)));
        Finished {
            id,
            outcome: placed.unwrap_or(Err(Error::JobBroke)),
        }
    }

    fn place(files: &Disk, made: Made<Ready<Disk>>) -> Result<Made<Placed<Disk>>, Error> {
        let Made { what, sounds } = made;
        let sounds = match sounds {
            // 写しているあいだに、曲のフォルダごと動かされたかもしれない。開き直して比べる。
            Some((of, ready)) => {
                let folder = of.find(files)?;
                Some((of, ready.place(&folder)?))
            }
            None => None,
        };
        Ok(Made { what, sounds })
    }
}

/// 確定したか、しなかった仕事の音。手放すと、残すと決めなかったものを取り下げ、フォルダの排他と押さえを外す。アプリの錠を放してから
/// ([`crate::keeping::Leaving`])。
pub(crate) struct Settled {
    /// 参照を足した文書のフォルダ。仕事の押さえを外す前に、文書のものとして押さえる。
    holds: Option<(Shared, Disk)>,
    away: Option<Away>,
    placed: Placed<Disk>,
}

impl Settled {
    /// 参照を足した。残す。
    pub(crate) fn kept(
        (of, mut placed): (AssetsOf, Placed<Disk>),
        keeping: Option<&Keeping>,
        files: &Disk,
    ) -> Self {
        placed.keep();
        // 復旧した文書の押さえは、これから作る: そこで押さえる。
        let now = keeping.filter(|keeping| *keeping.of() == of);
        Self {
            holds: now.map(|keeping| (keeping.shared(), Arc::clone(files))),
            away: None,
            placed,
        }
    }

    /// 参照を足さなかった。`named` のものは残し、ほかは、取り下げる。取り下げ終えるまで、`going` に書いておく。
    pub(crate) fn dropped(
        (of, mut placed): (AssetsOf, Placed<Disk>),
        named: &Named,
        going: &Going,
    ) -> Self {
        let back = placed.spare(&named.since);
        Self {
            holds: None,
            away: (!back.is_empty()).then(|| going.begin(of.shown(), back)),
            placed,
        }
    }
}

impl Drop for Settled {
    fn drop(&mut self) {
        if let Some((shared, files)) = &self.holds {
            shared.look(&**files);
        }
        // 排他を外すのは、また指せるようになってから: 排他を待っていた次の取り込みが、片付いた音を指せない、とは断られないように。
        self.placed.take_back();
        self.away = None;
    }
}

/// 仕事のあいだに、文書が指しはじめた中身。文書がほかのものに替わっても、覚えている: 保存したファイルが、まだ指している。
///
/// 始まる前から指していたものは、入らない: ファイルのなかった音を戻す仕事をやめたら、前と同じ、ないまま。
#[derive(Default)]
pub(crate) struct Named {
    /// 始まる前からあったもの。
    before: BTreeSet<(AssetId, Identity)>,
    since: BTreeSet<Identity>,
}

impl Named {
    pub(crate) fn from(project: &Project) -> Self {
        Self {
            before: all(project).collect(),
            since: BTreeSet::new(),
        }
    }

    /// 編集が 1 つ通った。
    pub(crate) fn note(&mut self, project: &Project) {
        let new = all(project).filter(|own| !self.before.contains(own));
        self.since.extend(new.map(|(_, content)| content));
    }
}

fn all(project: &Project) -> impl Iterator<Item = (AssetId, Identity)> + '_ {
    let assets = project.assets.iter();
    assets.map(|own| (own.id, own.source.content))
}

/// 写せなかったもの。
pub(crate) fn left_of(sounds: Option<&mut (AssetsOf, Placed<Disk>)>) -> Vec<LeftFile> {
    sounds.map_or_else(Vec::new, |(_, placed)| placed.take_left())
}
