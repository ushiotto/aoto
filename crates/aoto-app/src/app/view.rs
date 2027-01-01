//! いまの状態を見せる。

use crate::document::Document;
use crate::jobs::Running;
use crate::keeping::Keeping;
use crate::later::Later;
use crate::recovery::Recovery;
use crate::sounds::Going;
use crate::App;
use aoto_ipc::{
    Job, JobId, Playhead, PlayheadChange, Protection, RecordingChange, Request, ResultOf, View,
};

use crate::Error;
use crate::{AssetWork, Withheld};
use aoto_core::{ClipRef, HostRef, LineTargetRef, TrackRef};
use std::sync::Arc;

impl App {
    /// 進んでいる仕事と、その進み具合。
    #[must_use]
    pub fn job(&self) -> Option<Job> {
        self.jobs.running.as_ref().map(Running::shown)
    }

    /// 並んで進んでいる、音のフォルダを見る仕事。
    #[must_use]
    pub fn scan(&self) -> Option<Job> {
        self.scans.running.as_ref().map(Going::shown)
    }

    /// いまの録音と、最後に終わった録音の結果。[`App::view`] に入っているものと同じ。
    #[must_use]
    pub fn recording(&self) -> RecordingChange {
        RecordingChange {
            document: self.document.id(),
            sequence: self.sequence,
            recording: self.recordings.shown(),
            take: self.recordings.newest().cloned().map(Box::new),
        }
    }

    /// 録音しているか、録り終えたものを入れている途中か。アプリ本体が、終える前に待つのに使う。
    #[must_use]
    pub fn is_recording(&self) -> bool {
        self.recordings.live().is_some()
    }

    /// 進んでいる仕事が、どの依頼のものか。録音の終わりのように、アプリが自分で始めた仕事にもある。
    #[must_use]
    pub fn job_request(&self) -> Option<(JobId, &Request)> {
        let running = self.jobs.running.as_ref()?;
        Some((running.id, &running.request))
    }

    /// いまの文書 (読むだけ)。
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// 保存していない編集が、いま復旧用の記録に書き留められているか ([`View::protection`])。
    ///
    /// 書き留められなくなったら (空きがない、など)、[`Protection::Degraded`] になり、記録が働いていると確かめ直せるまで
    /// (いまの状態を、記録として新しく書き、ディスクに届かせるまで) 戻らない。
    #[must_use]
    pub fn protection(&self) -> Protection {
        match &self.recovery {
            Ok(recovery) => recovery.protection(),
            Err(reason) => Protection::Off {
                reason: reason.clone(),
            },
        }
    }

    /// いまの再生位置と、それがどの状態のものか。アプリ本体が、答えのあとで位置を訂正するのに使う。
    #[must_use]
    pub fn playhead(&self) -> PlayheadChange {
        let session = self.document.session();
        PlayheadChange {
            document: self.document.id(),
            sequence: self.sequence,
            playhead: Playhead {
                writing: self.writing(),
                ..Playhead::of(
                    session.project(),
                    session.runtime(),
                    self.sound.playhead(&self.document),
                )
            },
        }
    }

    /// 画面が描くのに必要なものの写し。使っている音声ファイルを、ここで見る。
    #[must_use]
    pub fn view(&self) -> View {
        let mut view = self.bare_view();
        let later = Later {
            look: self.assets_to_look_at(),
            picture: None,
        };
        let looked = later.done(&view.project);
        view.fill(looked);
        view
    }

    /// `view` を、だれも頼んでいない変化の知らせにする ([`Withheld::as_news`])。
    ///
    /// 知らせは、取り出されるまでに、いくつもたまる (つまみを回しているあいだ)。同じ音を使うものは、開いたフォルダも、見ることも、
    /// 1 つを分け合う: たまった数が、開いているファイルの数や、見る回数にならない。
    pub(crate) fn news(&mut self, view: View) -> Withheld<View> {
        let assets = &view.project.assets;
        let place = self.keeping.as_ref().map(Keeping::shared);
        let waiting = self.waiting_look.take();
        let waiting = waiting.and_then(|(look, of)| Some((look.upgrade()?, of)));
        let waiting =
            waiting.filter(|(look, of)| look.serves(place.as_ref()) && of.assets == *assets);
        let look = waiting.map(|(look, _)| look);
        let look = look.or_else(|| self.assets_to_look_at());
        self.waiting_look =
            (look.as_ref()).map(|look| (Arc::downgrade(look), view.project.shared()));
        let later = Later {
            look,
            picture: None,
        };
        Withheld::new(view, None, Some(later), std::mem::take(&mut self.parting))
    }

    /// [`App::view`] から、錠を放してから分かるもの ([`aoto_ipc::Looked`]) を除いたもの。アプリの中では、こちらを使う:
    /// 答えを取り出すところが、足りないものを入れる。
    pub(crate) fn bare_view(&self) -> View {
        let session = self.document.session();
        let samples = (self.library).states(session.project(), self.document.samples());
        // 位置とスロットも、書き出しが鳴らす再生の状態も、1 度だけ読んだ同じ報告から作る。セッションは進めない (読むだけ)。
        let heard = self.sound.playhead(&self.document);
        let runtime = heard.as_ref().map_or_else(
            || session.runtime().clone(),
            |heard| session.runtime_as_of(&heard.launches),
        );
        View {
            document: self.document.id(),
            sequence: self.sequence,
            project: session.project().clone().into(),
            revision: session.revision(),
            playhead: Playhead {
                writing: self.writing(),
                ..Playhead::of(session.project(), &runtime, heard)
            },
            reductions: self.sound.reductions(&self.document),
            long_sounds: self.sound.long_sounds(),
            aftermath: session.aftermath().clone(),
            runtime,
            path: self
                .document
                .path()
                .map(|path| path.to_string_lossy().into_owned()),
            dirty: self.dirty(),
            recovery: self.recovery.as_ref().map_or_else(
                |_| Vec::new(),
                |recovery| recovery.recoverable(self.document.path()),
            ),
            recovery_bytes: self.recovery.as_ref().map_or(0, Recovery::pending_bytes),
            protection: self.protection(),
            recovered: self.document.recovered().cloned(),
            not_reopened: self.document.not_reopened().cloned(),
            audio: None,
            sample_outline: None,
            table_outline: None,
            clip_tempo: None,
            clip_detail: None,
            line_detail: None,
            asset_help: None,
            asset_folder: None,
            assets: Vec::new(),
            samples,
            left_behind: None,
            imported: None,
            imported_together: None,
            asset_report: None,
            refused_routes: session.project().refused_routes(),
            refused_keys: session.project().refused_keys(),
            refused_adds: session.project().refused_adds(),
            job: self.job(),
            scan: self.scan(),
            read: self.read(),
            export: self.export(),
            saving: self.saving(),
            exported: None,
            bounced: None,
            sliced: None,
            table_cut: None,
            midi_listing: None,
            midi_placed: None,
            midi_written: None,
            started: None,
            result_of: None,
            song_recording: self.performing.shown(),
            song_recorded: self.performing.last().cloned().map(Box::new),
            note_recording: self.notes.shown(),
            note_recorded: self.notes.last().cloned().map(Box::new),
            recording: self.recordings.shown(),
            take: self.recordings.newest().cloned().map(Box::new),
            takes: None,
            presets: None,
            sounds: None,
            keys: None,
        }
    }

    /// いま終わった仕事の結果が、どの文書の、どの状態のものか。
    pub(crate) fn result_of(&self) -> ResultOf {
        let path = self.document.path();
        ResultOf {
            document: self.document.id(),
            path: path.map(|path| path.to_string_lossy().into_owned()),
            revision: self.document.session().revision(),
        }
    }

    /// 答え `view` を、そのあとで変わった文書に合わせる。依頼そのものの結果は、そのまま。
    pub(crate) fn after(&self, view: View) -> View {
        View {
            audio: view.audio,
            left_behind: view.left_behind,
            imported: view.imported,
            imported_together: view.imported_together,
            asset_report: view.asset_report,
            result_of: view.result_of,
            started: view.started,
            job: view.job,
            sample_outline: view.sample_outline,
            table_outline: view.table_outline,
            clip_detail: view.clip_detail,
            line_detail: view.line_detail,
            takes: view.takes,
            presets: view.presets,
            sounds: view.sounds,
            keys: view.keys,
            scan: view.scan,
            read: view.read,
            export: view.export,
            exported: view.exported,
            bounced: view.bounced,
            sliced: view.sliced,
            table_cut: view.table_cut,
            midi_listing: view.midi_listing,
            midi_placed: view.midi_placed,
            midi_written: view.midi_written,
            ..self.bare_view()
        }
    }

    /// [`Request::ClipDetail`]
    pub(crate) fn clip_detail(
        &mut self,
        request: &Request,
        track: TrackRef,
        scene: ClipRef,
    ) -> Result<View, Error> {
        let (_, clip) = self.document.session().project().clip(track, scene)?;
        let detail = Box::new(clip.clone());
        Ok(View {
            clip_detail: Some(detail),
            ..self.passed(request, None, &AssetWork::default())
        })
    }

    /// [`Request::LineDetail`]
    pub(crate) fn line_detail(
        &mut self,
        request: &Request,
        track: HostRef,
        target: LineTargetRef,
    ) -> Result<View, Error> {
        let project = self.document.session().project();
        let (track, line) = project.song_line(track, target)?;
        let detail = Box::new(aoto_ipc::LineDetail {
            track,
            line: line.clone(),
        });
        Ok(View {
            line_detail: Some(detail),
            ..self.passed(request, None, &AssetWork::default())
        })
    }
}
