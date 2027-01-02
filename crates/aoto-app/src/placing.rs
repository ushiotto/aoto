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
//! ([`Named`]) は取り下げない。取り下げるものは、済むまで、指せない ([`Going`])。置く途中で失敗したときも、決めるのは錠の中。
//!
//! 置いたあとでフォルダごと動かされても、参照は足す: 足りない音として、答えに出る ([`aoto_ipc::AssetStatus`])。保存した曲でも、同じ。

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use aoto_core::{AssetId, Project};
use aoto_file::assets::{Away, Going, Held, Placed, Ready};
use aoto_file::{Identity, LeftFile};
use aoto_ipc::JobId;

use crate::jobs::{AssetsOf, Disk, Finished, Prepared};
use crate::keeping::{Keeping, Shared};
use crate::Error;

/// 準備したものと、写し終えた音。
pub(crate) struct Made {
    pub(crate) what: Prepared,
    /// 曲のフォルダに置くもの。置く先は、頼まれたときに決めた。
    pub(crate) sounds: Option<(AssetsOf, Ready<Disk>)>,
}

impl From<Prepared> for Made {
    fn from(what: Prepared) -> Self {
        Self { what, sounds: None }
    }
}

/// 準備のうち、写し終えたところまで ([`crate::Work::prepare`])。音は、まだ書きかけ: 手放せば消える。
#[must_use = "placed して、返ったものを App::execute に渡すまで、仕事は終わらない"]
pub struct Copied {
    pub(crate) id: JobId,
    pub(crate) files: Disk,
    pub(crate) outcome: Result<Made, Error>,
}

impl Copied {
    /// 音を置く。中身は読み書きしないが、答えないドライブでは返らないので、アプリの錠の外で。
    pub fn placed(self) -> Finished {
        let Self { id, files, outcome } = self;
        let Made { what, sounds } = match outcome {
            Ok(made) => made,
            Err(error) => {
                return Finished {
                    id,
                    outcome: Err(error),
                    sounds: None,
                }
            }
        };
        let place = |own| catch_unwind(AssertUnwindSafe(|| place(&files, own)));
        let (sounds, done) = match sounds.map(place) {
            Some(Ok((sounds, done))) => (sounds, done),
            Some(Err(_)) => (None, Err(Error::JobBroke)),
            None => (None, Ok(())),
        };
        Finished {
            id,
            outcome: done.map(|()| what),
            sounds,
        }
    }
}

/// 音を置く。途中で失敗しても、そこまでに置いたものを返す。
fn place(files: &Disk, (of, ready): (AssetsOf, Ready<Disk>)) -> (Option<Laid>, Result<(), Error>) {
    // 写しているあいだに、曲のフォルダごと動かされたかもしれない。開き直して比べる。
    let folder = match of.find(files) {
        Ok(folder) => folder,
        Err(error) => return (None, Err(error.into())),
    };
    let (placed, done) = ready.lay(&folder);
    let laid = Laid {
        of,
        placed: Some(placed),
    };
    (Some(laid), done.map_err(Error::from))
}

/// 置いた音。残すか取り下げるかは、まだ決まっていない: 決めるのは、文書が何を指しているかの分かる、錠の中だけ ([`Settled`])。
///
/// 決めずに手放したら、残す (アプリがもうない、など)。どこからも使われていなければ、`asset-unused` に出る。
pub(crate) struct Laid {
    of: AssetsOf,
    placed: Option<Placed<Disk>>,
}

impl Laid {
    pub(crate) const fn of(&self) -> &AssetsOf {
        &self.of
    }

    /// 写せなかったもの。
    pub(crate) fn take_left(&mut self) -> Vec<LeftFile> {
        (self.placed.as_mut()).map_or_else(Vec::new, Placed::take_left)
    }
}

impl Drop for Laid {
    fn drop(&mut self) {
        if let Some(placed) = &mut self.placed {
            placed.keep();
        }
    }
}

/// 確定したか、しなかった仕事の音。手放すと、残すと決めなかったものを取り下げ、フォルダの排他と押さえを外す。アプリの錠を放してから
/// ([`crate::keeping::Leaving`])。
pub(crate) struct Settled {
    /// 参照を足した文書のフォルダと、仕事の押さえ。外さずに、文書のものにする。
    holds: Option<(Shared, Held)>,
    away: Option<Away>,
    placed: Option<Placed<Disk>>,
}

impl Settled {
    /// 参照を足した。残す。
    pub(crate) fn kept(mut laid: Laid, keeping: Option<&Keeping>) -> Self {
        let mut placed = laid.placed.take();
        if let Some(placed) = &mut placed {
            placed.keep();
        }
        // 復旧した文書の押さえは、これから作る: そこで押さえる。仕事の押さえは、渡す先がなければ `placed` に残す: ここは錠の中なので、
        // 手放さない。
        let now = keeping.filter(|keeping| *keeping.of() == laid.of);
        let holds = now.zip(placed.as_mut());
        Self {
            holds: holds.map(|(keeping, placed)| (keeping.shared(), placed.take_held())),
            away: None,
            placed,
        }
    }

    /// 参照を足さなかった。`named` のものは残し、ほかは、取り下げる。取り下げ終えるまで、`going` に書いておく。
    pub(crate) fn dropped(mut laid: Laid, named: &Named, going: &Going) -> Self {
        let mut placed = laid.placed.take();
        let back = placed.as_mut().map(|own| own.spare(&named.since));
        let back = back.unwrap_or_default();
        Self {
            holds: None,
            away: (!back.is_empty()).then(|| going.begin(laid.of.shown(), back)),
            placed,
        }
    }
}

impl Drop for Settled {
    fn drop(&mut self) {
        if let Some((shared, held)) = self.holds.take() {
            shared.kept().take_over(held);
        }
        // 排他を外すのは、また指せるようになってから: 排他を待っていた次の取り込みが、片付いた音を指せない、とは断られないように。
        if let Some(placed) = &mut self.placed {
            placed.take_back();
        }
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
