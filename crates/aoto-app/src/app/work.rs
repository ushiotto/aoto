//! 仕事を始めることと、進んでいる仕事の世話。

use crate::bounces::Bouncing;
use crate::imports::Landing;
use crate::jobs::{Commit, Line, Plan, Running, Stopped, Work};
use crate::midi_files::MidiWant;
use crate::placing::Named;
use crate::purging::Onward;
use crate::samples::is_streamed;
use crate::slices::{SliceError, Slicing};
use crate::table_cuts::{CutFrom, TableCutting};
use crate::{bounces, App, AssetWork, AudioAsk, Begun, Error};
use aoto_file::sounds::Token;
use aoto_file::Progress;
use aoto_ipc::ImportTarget;
use aoto_ipc::{
    BounceOrder, JobId, JobKind, Request, SliceOrder, SliceReport, TableCutOrder, TableSource, View,
};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::app::request::Reply;
use aoto_ipc::MidiOrder;

impl App {
    /// 仕事を始められるか: 前提がいまと合っていて、ほかの仕事が進んでいないか。
    pub(crate) fn may_begin(&self, expected: aoto_ipc::Expected) -> Result<(), Error> {
        self.document.expect(expected)?;
        match self.jobs.busy() {
            Some(running) => Err(Error::JobRunning {
                job: running.id,
                kind: running.commit.kind(),
                places: running.places(),
            }),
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
            files: self.files.lent(),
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
            named: Named::from(self.document.session().project()),
            stopped: None,
        };
        if let Some(worker) = &mut self.jobs.worker {
            worker.start(work).map_err(Error::NoWorker)?;
            self.jobs.named(id);
            self.jobs.take_place(running);
            return Ok(Begun::Started(id));
        }
        self.jobs.named(id);
        let finished = match self.onward(&running, work.run()) {
            Onward::Commit(finished) => *finished,
            Onward::Again(work) => work.run(),
        };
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
            self.document.session().project().signature_at_start(),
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
            folder: self.asset_place()?,
            performance: Box::new(performance),
        };
        self.begin(request, Commit::Bounce(Box::new(bouncing)), plan)
    }

    /// 音から波形を切って、トラックの表にする仕事を始める (`dry_run` なら、切るところを答えるだけ)。
    pub(crate) fn cut_table(
        &mut self,
        request: &Request,
        order: &TableCutOrder,
    ) -> Result<Begun, Error> {
        let project = self.document.session().project();
        let into = ImportTarget::Table { track: order.track };
        let landing = Landing::of(project, Some(&into), Path::new(""))?;
        let from = match &order.source {
            TableSource::Asset { asset } => {
                let source = project.asset(*asset)?.source.clone();
                CutFrom::Asset(self.asset_place()?, Box::new(source))
            }
            TableSource::File { path, seen } => {
                let seen = seen.as_ref().map(|seen| Token::from(seen.0.as_str()));
                CutFrom::File(path.clone(), seen)
            }
        };
        let (landing, into) = if order.dry_run {
            (None, None)
        } else {
            project.check_room_for_asset()?;
            (Some(landing), Some(self.asset_place()?))
        };
        let cutting = TableCutting {
            from,
            into,
            order: order.clone(),
        };
        self.begin(
            request,
            Commit::TableCut(landing),
            Plan::TableCut(Box::new(cutting)),
        )
    }

    /// オーディオクリップを切って、ドラムのトラックを足す (`dry_run` なら、切れ目を答えるだけ)。
    pub(crate) fn slice(&mut self, order: &SliceOrder) -> Result<SliceReport, Error> {
        let samples = self.document.samples();
        let project = self.document.session().project();
        let clip = project
            .clip(order.track, aoto_core::ClipRef::Scene(order.scene))
            .ok();
        let sound = clip.and_then(|(_, clip)| project.asset(clip.audio()?.asset.into()).ok());
        let budget = self.library.budget();
        if sound.is_some_and(|own| is_streamed(project, budget, &own.source.content)) {
            return Err(SliceError::Streamed.into());
        }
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
        ended.extend(self.saves.told());
        ended
    }

    /// 見回りのあいだに答えた頼みと、その答えを、いま取り出す。スレッドも、次の見回りも待たない (終えるとき)。
    pub fn answered_lanes(&mut self) -> Vec<(JobId, Error)> {
        let mut ended = self.reads.told();
        ended.extend(self.searches.told());
        ended.extend(self.exports.told());
        ended.extend(self.saves.told());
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
            Commit::Import { landing } | Commit::TableCut(Some(landing)) => {
                landing.overtaken(project)
            }
            Commit::Several(landings) => landings.overtaken(project),
            Commit::Bounce(bouncing) => bouncing.overtaken(project),
            Commit::Take {
                slot: (track, scene),
                ..
            } => {
                let empty = project.empty_audio_slot((*track).into(), (*scene).into());
                empty.is_err().then_some(Stopped::SlotLost)
            }
            Commit::MidiImport {
                slot: (track, scene),
                ..
            } => {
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

    /// [`Request::JobStatus`]
    pub(crate) fn job_status(&mut self, request: &Request, job: JobId) -> Result<Reply, Error> {
        let running = [
            self.job(),
            self.scan(),
            self.read(),
            self.export(),
            self.searches.find(job),
            self.saves.find(job),
        ];
        if running.iter().flatten().all(|running| running.id != job) {
            let (job, work) = self.jobs.result(job).ok_or(Error::NoSuchJob)??;
            let view = self.passed(request, None, &work);
            let job = Some(job);
            return Ok(Reply::from(match job.as_ref().map(|job| job.kind) {
                Some(JobKind::Scan) => View { scan: job, ..view },
                Some(JobKind::Outline | JobKind::Tempo) => View { read: job, ..view },
                Some(JobKind::Export) => View {
                    export: job,
                    ..view
                },
                _ => View { job, ..view },
            }));
        }
        if let Some(own) = self.searches.find(job).or_else(|| self.saves.find(job)) {
            let job = Some(own);
            return Ok(Reply::from(View {
                job,
                ..self.passed(request, None, &AssetWork::default())
            }));
        }
        Ok(Reply::Done)
    }

    /// [`Request::JobCancel`]
    pub(crate) fn job_cancel(&mut self, job: Option<JobId>) -> Result<(), Error> {
        if self.cancel_save(job)? {
            return Ok(());
        }
        let (jobs, reads, searches) = (&mut self.jobs, &mut self.reads, &mut self.searches);
        let exports = &mut self.exports;
        if reads.cancel(jobs, job)? || searches.cancel(jobs, job)? || exports.cancel(jobs, job)? {
            return Ok(());
        }
        let running = self.jobs.running.as_mut();
        let running = running.filter(|running| job.is_none_or(|job| job == running.id));
        // 名前がなければ、並んで進んでいるほうは、やめない: 何をやめるのか、頼んだ人が知らないかもしれない。
        let scan = self.scans.running.as_mut();
        let scan = scan.filter(|going| job == Some(going.id));
        let (job, stopping) = match (running, scan) {
            (Some(running), _) => (running.id, running.stop(Stopped::Asked)),
            (None, Some(going)) => (going.id, going.stop(Stopped::Asked)),
            (None, None) => return Err(Error::NoSuchJob),
        };
        if stopping {
            Ok(())
        } else {
            Err(Error::TooLateToCancel { job })
        }
    }

    /// [`Request::ClipSlice`]
    pub(crate) fn clip_slice(&mut self, order: &SliceOrder) -> Result<Begun, Error> {
        let report = self.slice(order)?;
        Ok(Begun::Done(Box::new(AssetWork {
            sliced: Some(Box::new(report)),
            ..AssetWork::default()
        })))
    }

    /// [`Request::MidiImport`]
    pub(crate) fn midi_import(
        &mut self,
        request: &Request,
        order: &MidiOrder,
    ) -> Result<Begun, Error> {
        let project = self.document.session().project();
        let slot = project.empty_note_slot(order.track, order.scene)?;
        // 小節で言われた位置は、頼まれたときの拍子で決める: 読んでいるあいだの編集では、動かない。
        let at = order.tempos_at.map(|at| at.resolve(&project.meter()));
        let tempos_at = at.transpose()?;
        let want = MidiWant::Clip(order.from, order.channel, tempos_at.is_some());
        let commit = Commit::MidiImport { slot, tempos_at };
        self.read_midi(request, &order.path, commit, want)
    }
}
