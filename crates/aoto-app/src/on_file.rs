//! プロジェクトファイルに対して、依頼を 1 つ実行する (CLI のファイルモード)。

mod rounds;

use crate::app::NO_RECOVERY_FOLDER;
use crate::document::{Document, ProjectFile};
use crate::jobs::Disk;
use crate::sound_side::Publish;
use crate::{App, Error};
use aoto_core::{CommandClass, ProjectView, Session};
use aoto_file::{Files, LOCK_WAIT};
use aoto_ipc::{AudioRefusal, Expected, Request, RequestClass, View};
use std::path::Path;
use std::sync::Arc;

/// プロジェクトファイル `path` に対して、依頼を 1 つ実行する ([`ProjectFile::execute`])。
///
/// # Errors
///
/// [`ProjectFile::execute`] と同じ。
pub fn execute_on_file(path: &Path, request: &Request) -> Result<ProjectView, Error> {
    ProjectFile::at(path).execute(request)
}

impl ProjectFile {
    /// このファイルに対して、依頼を 1 つ実行する (CLI のファイルモード)。
    /// ファイルがなければ、空のプロジェクトから始める。
    ///
    /// 文書の名前は、ファイルの場所から決まる ([`ProjectFile::document`])。依頼の前提 (`expected`) は、起動中のアプリと
    /// 同じように、何かを変える前に確かめる (ファイルを排他したあと、書く前)。
    ///
    /// 読むだけの依頼はファイルを変えない。編集は、読んで・[`App::execute`] で実行して・保存する。
    /// そのあいだファイルを排他するので、同時に動いた別の aoto の変更を消さない ([`aoto_file::edit`])。
    /// 音声ファイルを写す編集は、写し終えてから排他する (`on_file/rounds.rs`)。
    ///
    /// # Errors
    ///
    /// [`App::execute`] が失敗したとき、ファイルが読めない・書けないとき。
    /// 再生のコマンド ([`Error::PlaybackNeedsApp`]) と文書の操作 ([`Error::DocumentNeedsApp`]) は、
    /// ファイルに残るものがないので、実行せずに断る。どの場合も、ファイルは変わらない。
    pub fn execute(&self, request: &Request) -> Result<ProjectView, Error> {
        self.answer(request).map(|view| project_view(&view))
    }

    /// [`ProjectFile::execute`] と同じ。音声ファイルの状態も入った、アプリと同じ形の答えを返す
    /// (通し番号と復旧の項目は、ファイルには意味がない)。
    ///
    /// # Errors
    ///
    /// [`ProjectFile::execute`] と同じ。
    pub fn answer(&self, request: &Request) -> Result<View, Error> {
        self.answer_on(aoto_file::Disk, request)
    }

    /// [`ProjectFile::answer`] を、ファイルシステムの操作 (`files`) を決めて行う。
    ///
    /// # Errors
    ///
    /// [`ProjectFile::execute`] と同じ。
    pub fn answer_on(
        &self,
        files: impl Files + Send + Sync + 'static,
        request: &Request,
    ) -> Result<View, Error> {
        let files: Disk = Arc::new(files);
        let path = self.path();
        let run = |session: Session| -> Result<(Session, View), Error> {
            let mut app = self.app(&files, session);
            let view = app.execute(request)?;
            Ok((app.document.into_session(), view))
        };
        // 音声の依頼は、読むだけのものも、起動中のアプリが要る。プロジェクトファイルを読む前に断る
        // (ファイルが壊れていても、答えは同じ)。
        if matches!(
            request,
            Request::AudioStatus | Request::AudioDevices | Request::Meters | Request::MidiStatus
        ) {
            return Err(Error::Audio(AudioRefusal::needs_app()));
        }
        // どれが使われていないかは、起動中のアプリの、保存していない作業を見ないと決まらない。
        // 読み込んだ音を持つのも、起動中のアプリだけ。
        if matches!(
            request,
            Request::AssetUnused
                | Request::SampleOutline { .. }
                | Request::TableOutline { .. }
                | Request::JobStatus { .. }
                | Request::TakeStatus { .. }
                | Request::TakeList
        ) {
            return Err(Error::DocumentNeedsApp);
        }
        // キーの割り当ては、プロジェクトのことではない: プロジェクトファイルが壊れていても、替えられて、既定に戻せる。
        // プロジェクトを前提に名指したときだけ、それを確かめるために読む。
        if let Request::Keys
        | Request::KeysSet {
            expected: Expected::NOTHING,
            ..
        }
        | Request::KeysReset {
            expected: Expected::NOTHING,
            ..
        } = request
        {
            return Ok(run(Session::default())?.1);
        }
        match request.class() {
            // ライブラリの依頼は、プロジェクトを読むだけ。
            RequestClass::Read | RequestClass::Check | RequestClass::Library => {
                Ok(run(aoto_file::load_or_default(path)?)?.1)
            }
            RequestClass::Command(CommandClass::Edit) => {
                if let Some(view) = rounds::prepared_apart(self, &files, request)? {
                    return Ok(view);
                }
                aoto_file::edit_with(&*files, LOCK_WAIT, path, |session| {
                    let (edited, view) = run(std::mem::take(session))?;
                    *session = edited;
                    Ok(view)
                })
            }
            RequestClass::Command(CommandClass::Runtime) => Err(Error::PlaybackNeedsApp),
            RequestClass::Document => Err(Error::DocumentNeedsApp),
            RequestClass::Settings => Err(Error::Audio(AudioRefusal::needs_app())),
        }
    }
}

impl ProjectFile {
    /// このファイルの中身 `session` を開いた、依頼 1 つぶんのアプリ。
    fn app(&self, files: &Disk, session: Session) -> App {
        let document = Document::on_file(self, session);
        let app = App::opening(
            Arc::clone(files),
            document,
            NO_RECOVERY_FOLDER,
            Publish(|_: &Document| {}),
        );
        app.with_library(self.library())
            .with_sounds(self.sounds())
            .with_keys(self.keys())
    }
}

/// 表示のうち、プロジェクトと revision、再生の状態。
pub(crate) fn project_view(view: &View) -> ProjectView {
    ProjectView {
        revision: view.revision,
        project: aoto_core::Project::clone(&view.project),
        runtime: view.runtime.clone(),
        parameters: aoto_core::Catalog,
        mix_parameters: aoto_core::MixCatalog,
        clip_parameters: aoto_core::ClipCatalog,
    }
}
