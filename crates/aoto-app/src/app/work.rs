//! 仕事を始めることと、進んでいる仕事の世話。

use crate::bounces;
use crate::bounces::Bouncing;
use crate::jobs::{Commit, Line, Plan, Running, Stopped, Work};
use crate::midi_files::MidiWant;
use crate::slices::Slicing;
use crate::{App, AssetWork, AudioAsk, Begun, Error};
use aoto_file::Progress;
use aoto_ipc::{BounceOrder, JobId, JobKind, Request, SliceOrder, SliceReport, View};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

impl App {
    /// 仕事を始められるか: 前提がいまと合っていて、ほかの仕事が進んでいないか。
    pub(crate) fn may_begin(&self, expected: aoto_ipc::Expected) -> Result<(), Error> {
        self.document.expect(expected)?;
        match &self.jobs.running {
            Some(running) => Err(Error::JobRunning { job: running.id }),
            None => Ok(()),
        }
    }

    /// 仕事を始める。進める先があれば渡し、なければ、ここで準備して確定する。
    /// 呼ぶのは、[`App::may_begin`] で確かめたあと。
    pub(crate) fn begin(
        &mut self,
        request: &Request,
        commit: Commit,
        plan: Plan,
    ) -> Result<Begun, Error> {
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let work = Work {
            id,
            files: Arc::clone(&self.files),
            progress: Arc::clone(&progress),
            plan,
        };
        let running = Running {
            id,
            request: request.clone(),
            commit,
            progress,
            document: self.document.id(),
            path: self.document.path().map(Path::to_owned),
            stopped: None,
        };
        if let Some(worker) = &mut self.jobs.worker {
            worker.start(work).map_err(Error::NoWorker)?;
            self.jobs.named(id);
            self.jobs.running = Some(running);
            return Ok(Begun::Started(id));
        }
        self.jobs.named(id);
        let finished = work.run();
        self.commit(running, finished)
            .map(|work| Begun::Done(Box::new(work)))
    }

    /// MIDI ファイルを読む仕事を始める。
    pub(crate) fn read_midi(
        &mut self,
        request: &Request,
        path: &Path,
        commit: Commit,
        want: MidiWant,
    ) -> Result<Begun, Error> {
        let (path, meter) = (
            path.to_owned(),
            self.document.session().project().transport.time_signature,
        );
        self.begin(request, commit, Plan::Midi { path, want, meter })
    }

    /// トラックの音を書き出して、新しいオーディオトラックにする仕事を始める。足せないと分かっているときは、鳴らさない。
    pub(crate) fn bounce(
        &mut self,
        request: &Request,
        order: &BounceOrder,
    ) -> Result<Begun, Error> {
        let rate = order.sample_rate.or_else(|| {
            let report = self.sound.audio(AudioAsk::Status, &self.document).ok()?;
            Some(report.status.stream?.sample_rate)
        });
        let session = self.document.session();
        let bouncing = Bouncing::of(session, order, rate.unwrap_or(bounces::DEFAULT_RATE))?;
        let performance = bouncing.perform(session.project(), |own| self.sounds_of(own))?;
        let plan = Plan::Bounce {
            folder: self.asset_folder()?,
            performance: Box::new(performance),
        };
        self.begin(request, Commit::Bounce(Box::new(bouncing)), plan)
    }

    /// オーディオクリップを切って、ドラムのトラックを足す (`dry_run` なら、切れ目を答えるだけ)。
    pub(crate) fn slice(&mut self, order: &SliceOrder) -> Result<SliceReport, Error> {
        let samples = self.document.samples();
        let hits = |source: &_| samples.get(source).map(|sound| sound.onsets());
        let slicing = Slicing::of(self.document.session(), order, hits)?;
        if order.dry_run {
            return Ok(slicing.report(None));
        }
        self.edit_together(slicing.commands())?;
        Ok(slicing.report(Some(self.document.session().project())))
    }

    /// ほかの仕事と並んで進む、文書を変えない仕事が終わった。結果を覚えて答える。
    pub(crate) fn beside_done(
        &mut self,
        line: Line,
        request: &Request,
        name: (JobId, JobKind, Arc<Progress>),
        outcome: Result<AssetWork, Error>,
    ) -> Result<View, Error> {
        match outcome {
            Ok(work) => {
                let work = AssetWork {
                    of: Some(Box::new(self.result_of())),
                    ..work
                };
                self.jobs.remember(line, name, Ok(work.clone()));
                Ok(self.passed(request, None, &work))
            }
            Err(error) => {
                let error = Arc::new(error);
                self.jobs.remember(line, name, Err(Arc::clone(&error)));
                Err(Error::Job(error))
            }
        }
    }

    /// 並んで進む、読む仕事と探す仕事を見回る。アプリ本体が、時間を決めて呼ぶ。`now` は、起動してからの時間 (戻らない時計)。
    ///
    /// 止まったままのスレッドを待っている頼みは、ここで終わる。返すのは、前に呼んでから、スレッドが返る前に答えた頼みと、その答え:
    /// 始めた側に伝える。
    pub fn tend_lanes(&mut self, now: Duration) -> Vec<(JobId, Error)> {
        let mut ended = self.reads.tend(&mut self.jobs, now, Error::NotAnswering);
        ended.extend((self.searches).tend(&mut self.jobs, now, Error::IndexNotAnswering));
        // 書き出しは、止まったとみなさない: 音を作るあいだも、何 GB も書き出し切るあいだも、ディスクは長く答えない。
        ended.extend(self.exports.told());
        ended
    }

    /// 見回りのあいだに答えた頼みと、その答えを、いま取り出す。スレッドも、次の見回りも待たない (終えるとき)。
    pub fn answered_lanes(&mut self) -> Vec<(JobId, Error)> {
        let mut ended = self.reads.told();
        ended.extend(self.searches.told());
        ended.extend(self.exports.told());
        ended
    }

    /// 進んでいる仕事が、頼まれたときの文書と場所のものでなくなっていたら、やめる。どの依頼のあとにも呼ぶ。
    pub(crate) fn stop_if_overtaken(&mut self) {
        if self.quitting {
            let quitting = || Error::Cancelled {
                why: Stopped::Quitting,
            };
            self.reads.end_all(&mut self.jobs, quitting());
            self.searches.end_all(&mut self.jobs, quitting());
            self.exports.end_all(&mut self.jobs, quitting());
        }
        let (document, quitting) = (&self.document, self.quitting);
        // 音のフォルダを見る仕事は、文書とは関わりなく進む。やめるのは、アプリを終えるときだけ。
        if let Some(going) = self.scans.running.as_mut().filter(|_| quitting) {
            going.stop(Stopped::Quitting);
        }
        let Some(running) = &mut self.jobs.running else {
            return;
        };
        let project = document.session().project();
        let edited = match &running.commit {
            Commit::Recover { replacing, .. } => {
                (document.session().revision() != *replacing).then_some(Stopped::Edited)
            }
            Commit::Import { landing } => landing.overtaken(project),
            Commit::Several(landings) => landings.overtaken(project),
            Commit::Bounce(bouncing) => bouncing.overtaken(project),
            Commit::Take {
                slot: (track, scene),
                ..
            } => {
                let empty = project.empty_audio_slot((*track).into(), (*scene).into());
                empty.is_err().then_some(Stopped::SlotLost)
            }
            Commit::MidiImport(track, scene) => {
                let empty = project.empty_note_slot((*track).into(), (*scene).into());
                empty.is_err().then_some(Stopped::SlotLost)
            }
            Commit::Preset { spot, .. } => spot.overtaken(project),
            _ => None,
        };
        let why = if quitting {
            Stopped::Quitting
        } else if matches!(
            running.commit,
            Commit::ListTakes | Commit::Library | Commit::Sounds | Commit::MidiExport
        ) {
            // 文書のことではない (MIDI ファイルには、頼まれたときのものを書く)。
            return;
        } else if document.id() != running.document {
            Stopped::Replaced
        } else if document.path() != running.path.as_deref() {
            Stopped::Moved
        } else if let Some(why) = edited {
            why
        } else {
            return;
        };
        running.stop(why);
    }
}
