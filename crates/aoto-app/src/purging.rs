//! 使われていない音を片付ける仕事の、2 度めの準備。
//!
//! ```text
//! 準備 (1)   使われていないものを、中身まで読んで確かめる
//! 錠の中     いま指されているものを数え直し、片付けるものを決めて、書き付ける ([`Going`])。ディスクには触らない
//! 準備 (2)   フォルダを独り占めして、隔離に移す ([`PutAway::run`])
//! 確定       何を移したかを答える
//! ```
//!
//! 読むのも移すのも、答えないドライブでは返らないので、錠の外で。2 つに分かれるのは、何が使われていないかが、参照がもう増えないところでしか
//! 決まらないから: 決めてから移し終えるまで、片付けるものを指す編集は断る ([`aoto_core::Session::bar`])。
//!
//! [`Going`]: aoto_file::assets::Going

use std::path::{Path, PathBuf};
use std::sync::Arc;

use aoto_file::assets::{self, Away, References, Survey, Task, Unused};
use aoto_file::Progress;
use aoto_ipc::View;

use crate::app::assets::references;
use crate::jobs::{AssetsOf, Disk, Finished, Plan, Prepared, Running, Work, COMMIT_WAIT};
use crate::keeping::{Leaving, Shared};
use crate::{App, Error};

/// 1 度めの準備: 使われていない音を、中身まで読んで確かめる。`purging` (いまの押さえ) がなければ、並べるだけで、ここで済む。
pub(crate) fn survey(
    task: Task<'_, Disk>,
    place: &AssetsOf,
    (project, references): (Option<&Path>, References),
    purging: Option<Shared>,
) -> Result<Prepared, Error> {
    let files = Arc::clone(&task.files);
    let folder = place.find(&files)?;
    let references = match project {
        Some(path) => aoto_file::references_of(&files, path, references)?,
        None => references,
    };
    let Some(own) = purging else {
        let survey = assets::prepare_survey(task, &folder, &references.keep, false)?;
        // 読んでいるあいだに、フォルダごと動かされたかもしれない。開き直して比べる。
        let now = place.find(&files)?;
        let unused = survey.list(&now, &references.keep)?;
        return Ok(Prepared::Unused(Box::new(unused)));
    };
    let mut lent = own.kept().lend();
    assets::may_purge(&files, &folder, &mut lent.held, &references)?;
    drop(lent);
    let survey = assets::prepare_survey(task, &folder, &references.keep, true)?;
    Ok(Prepared::Survey(survey))
}

/// 片付けるもの。決めたあとなので、そのあいだは、どの編集も指せない。
pub(crate) struct PutAway {
    survey: Survey<Disk>,
    folder: AssetsOf,
    /// 保存してあるプロジェクト。そのファイルが指すものも、使われている。
    project: Option<PathBuf>,
    /// 決めたときに、指されていたもの。
    references: References,
    held: Shared,
    /// 手放すと、また指せる。
    _away: Away,
}

impl PutAway {
    pub(crate) fn run(self, files: &Disk, progress: &Progress) -> Result<Unused, Error> {
        let mut lent = self.held.kept().lend();
        // 指されているものは、もう数えた。プロジェクトファイルが指すものは、独り占めしてから足す。
        let references = || Ok::<_, Error>(self.references);
        let held = &mut lent.held;
        if let Some(path) = &self.project {
            let limits = (COMMIT_WAIT, progress);
            return aoto_file::purge_assets(self.survey, limits, path, held, references);
        }
        let folder = self.folder.find(files)?;
        self.survey.purge(&folder, progress, held, references)
    }
}

/// 準備の終わった仕事の、次にすること。
pub(crate) enum Onward {
    /// 確定する。
    Commit(Box<Finished>),
    /// もう 1 度、準備がある。
    Again(Box<Work>),
}

impl App {
    /// 片付けるものを確かめ終えた仕事なら、片付けるものを決めて、移す準備を作る。ほかの仕事は、そのまま。
    pub(crate) fn onward(&mut self, running: &Running, mut finished: Finished) -> Onward {
        if running.stopped.is_some() {
            return Onward::Commit(Box::new(finished));
        }
        let survey = match finished.outcome {
            Ok(Prepared::Survey(survey)) => survey,
            outcome => {
                finished.outcome = outcome;
                return Onward::Commit(Box::new(finished));
            }
        };
        match self.put_away(survey) {
            Ok(away) => Onward::Again(Box::new(Work {
                id: finished.id,
                files: self.files.lent(),
                progress: Arc::clone(&running.progress),
                plan: Plan::PutAway(Box::new(away)),
            })),
            Err(error) => {
                finished.outcome = Err(error);
                Onward::Commit(Box::new(finished))
            }
        }
    }

    /// `survey` が見つけたもののうち、いまどこからも指されていないものを、片付けるものと決める。
    fn put_away(&mut self, survey: Survey<Disk>) -> Result<PutAway, Error> {
        let references = references(&self.document, &self.recovery, &self.saves);
        let known = references.and_then(|own| Ok((own, self.keeping()?.shared())));
        let (references, held) = match known {
            Ok(known) => known,
            Err(error) => {
                // 排他を外すのも、ドライブに触る。錠を放してから。
                let survey = Box::new(Prepared::Survey(survey));
                self.leaving.push(Leaving::Prepared(survey));
                return Err(error);
            }
        };
        let folder = self.assets_of();
        let leaving = survey.leaving(&references.keep);
        Ok(PutAway {
            survey,
            project: self.document.path().map(ToOwned::to_owned),
            references,
            held,
            _away: self.going.begin(folder.shown(), leaving),
            folder,
        })
    }

    /// もう 1 度の準備 `work` を、進める先に渡す。名前は変わらない: 頼んだ者には、1 つの仕事のまま。返すのは、まだ済んでいない答え。
    pub(crate) fn go_on(&mut self, running: Running, work: Work) -> Result<View, Error> {
        let id = running.id;
        let worker = self.jobs.worker.as_mut();
        let worker = worker.ok_or_else(|| Error::NoWorker("it is gone".to_owned()))?;
        worker.start(work).map_err(Error::NoWorker)?;
        self.jobs.running = Some(running);
        Ok(View {
            started: Some(id),
            ..self.bare_view()
        })
    }
}
