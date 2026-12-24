use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError, Route};
use crate::ids::{IdAllocator, Revision, MAX_COUNTER};
use crate::project::{InvalidProject, Location, Project};
use crate::runtime::Runtime;

/// Undo と Redo を合わせた履歴の上限。
pub const MAX_HISTORY: usize = 200;

/// プロジェクトと Undo/Redo 履歴、それに再生の状態 ([`Runtime`])。
///
/// 保存ファイルの中身は、ここから再生の状態を除いたもの。再生の状態は JSON に書かれず、
/// 読んだ直後のセッションでは何も鳴っていない。Undo の履歴に入るのもプロジェクトだけ。
///
/// プロジェクトも再生の状態も、外から読めるだけで、書き換えられない。変えるには [`Session::dispatch`] を通す。
///
/// 新しいセッションは、空 ([`Session::default`]) かデモ ([`Session::demo`]) から始める。
/// すでにあるセッションのプロジェクトから、別のセッションを作り直す手段はない。作り直すと、
/// 次に配る ID と revision が巻き戻り、消えたものの ID をもう一度配ってしまうため。
/// セッションを写すには `clone`、ファイルを介すなら `aoto-file` (カウンタごと保存される) を使う。
///
/// ```compile_fail,E0599
/// let session = aoto_core::Session::demo();
/// let rebuilt = aoto_core::Session::new(session.project().clone());
/// ```
///
/// ```compile_fail,E0599
/// let project = aoto_core::Session::demo().into_project();
/// ```
///
/// ```
/// let session = aoto_core::Session::demo();
/// let copy = session.clone();
/// assert_eq!(copy.project(), &aoto_core::Project::demo());
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    revision: Revision,
    /// 次に配る ID。履歴の外にあるので、Undo しても戻らない (消えたものの ID を、別のものが使うことはない)。
    next_id: IdAllocator,
    /// 再生の状態。保存しない (読んだセッションは、何も鳴っていない状態から始まる)。
    #[serde(skip)]
    runtime: Runtime,
}

impl Default for Session {
    /// 空のプロジェクト。履歴は空、revision は 0、ID は 1 から配る。
    fn default() -> Self {
        Self::starting_from(Project::default())
    }
}

/// ある時点のプロジェクトと、その revision、再生の状態。`show` やコマンドの結果として返すもの。
/// JSON では、プロジェクトの項目と同じ階層に `revision` と `runtime` が並ぶ。
///
/// 2 つの表示のどちらが新しいかは、`revision` が大きいほう、同じなら `runtime.revision` が大きいほう
/// ([`Runtime`] の「revision」)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProjectView {
    pub revision: Revision,
    #[serde(flatten)]
    pub project: Project,
    /// 何が鳴っているか。
    pub runtime: Runtime,
}

impl Session {
    /// 画面確認用のデモプロジェクト ([`Project::demo`]) から始める。履歴は空、revision は 0。
    #[must_use]
    pub fn demo() -> Self {
        Self::starting_from(Project::demo())
    }

    /// まだどのセッションにも属していない `project` から始める。ID は、`project` にあるものの続きから配る。
    fn starting_from(project: Project) -> Self {
        let next_id = IdAllocator::after(project.max_id());
        Self {
            project,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: Revision::default(),
            next_id,
            runtime: Runtime::default(),
        }
    }

    /// いまのプロジェクト。
    #[must_use]
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// いまの再生の状態 (何が鳴っているか)。
    #[must_use]
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// いまのプロジェクトの revision。
    ///
    /// 成功した編集 ([`crate::CommandClass::Edit`]) 1 つごとに 1 増える。失敗したコマンドでは変わらない。
    /// 再生のコマンド (起動・停止) では変わらない: プロジェクトを変えないので。そちらは
    /// [`Runtime::revision`] が数える。
    /// Undo / Redo も成功した編集なので、中身が前と同じに戻っても revision は戻らずに増える。
    /// revision は「中身の名前」ではなく「何番めに見えた状態か」で、大きいほうが必ず新しい。
    /// ファイルにも保存されるので、開き直しても続きから数える。
    #[must_use]
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// いまのプロジェクトと revision、再生の状態の写し。
    #[must_use]
    pub fn view(&self) -> ProjectView {
        ProjectView {
            revision: self.revision,
            project: self.project.clone(),
            runtime: self.runtime.clone(),
        }
    }

    /// カウンタ (revision と、次に配る ID) が、コマンドで到達できる範囲にあるか。
    ///
    /// # Errors
    ///
    /// 上限 ([`MAX_COUNTER`]) を超えているとき。
    pub fn validate_counters(&self) -> Result<(), InvalidProject> {
        let whole = |problem: String| InvalidProject {
            location: Location::Project,
            problem,
        };
        if self.revision.get() > MAX_COUNTER {
            return Err(whole(format!(
                "the revision is {}, but it can be at most {MAX_COUNTER}",
                self.revision
            )));
        }
        let next = self.next_id.next();
        if !(1..=MAX_COUNTER + 1).contains(&next) {
            return Err(whole(format!(
                "the next id is {next}, but it must be between 1 and {}",
                MAX_COUNTER + 1
            )));
        }
        Ok(())
    }

    /// `project` (いまのプロジェクトか、履歴の中の 1 つ) の ID が、すべてこのセッションが配ったものか。
    ///
    /// # Errors
    ///
    /// まだ配っていない ID (次に配る ID 以上のもの) を持っているとき。そのまま使うと、あとで同じ ID を配ってしまう。
    pub fn validate_ids_of(&self, project: &Project) -> Result<(), InvalidProject> {
        let next = self.next_id.next();
        match project.max_id().filter(|max| *max >= next) {
            Some(max) => Err(InvalidProject {
                location: Location::Project,
                problem: format!(
                    "it uses id {max}, but the next id to hand out is {next}: ids at or above it are not in use yet"
                ),
            }),
            None => Ok(()),
        }
    }

    /// Undo で戻れる状態 (古い順)。
    #[must_use]
    pub fn undo_history(&self) -> &[Project] {
        &self.undo
    }

    /// Redo で進める状態 (最後に取り消したものが末尾)。
    #[must_use]
    pub fn redo_history(&self) -> &[Project] {
        &self.redo
    }

    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// コマンドを実行する。
    ///
    /// 編集 ([`crate::CommandClass::Edit`]) はプロジェクトを変え、Undo の履歴に残り、revision を進める。
    /// 再生 ([`crate::CommandClass::Runtime`]) は再生の状態だけを変える。プロジェクトも履歴も revision も変わらない。
    ///
    /// プロジェクトが変わると (Undo / Redo を含む)、もうないクリップを鳴らしていたトラックは止まる。
    /// プロジェクトが変わったことで、新しく鳴り出すことはない。
    ///
    /// # Errors
    ///
    /// 指したものが存在しない、値が範囲外、戻す履歴がない、などのとき。その場合、状態は一切変わらない。
    pub fn dispatch(&mut self, command: &Command) -> Result<(), CommandError> {
        self.dispatch_expecting(command, None)
    }

    /// コマンドを実行する。`expected_revision` があれば、いまのプロジェクトの revision がそれと同じときだけ実行する。
    ///
    /// 画面や外のプログラムは、自分が見ていた状態の revision を添えることで、
    /// 「見ていない変更のあとの状態」にコマンドを当ててしまうことを防げる。
    /// 再生のコマンドでも同じ (番号で指したクリップが、見ていたものと同じであることを確かめられる)。
    ///
    /// # Errors
    ///
    /// revision が違うとき ([`CommandError::StaleRevision`])、[`Session::dispatch`] が失敗するとき。
    /// その場合、状態は一切変わらない。
    pub fn dispatch_expecting(
        &mut self,
        command: &Command,
        expected_revision: Option<Revision>,
    ) -> Result<(), CommandError> {
        if let Some(expected) = expected_revision.filter(|expected| *expected != self.revision) {
            return Err(CommandError::StaleRevision {
                expected,
                actual: self.revision,
            });
        }
        match command.route() {
            Route::Runtime(runtime) => self.runtime.apply(&self.project, runtime),
            Route::Edit(edit) => self.edit(edit),
            Route::Undo => self.undo(),
            Route::Redo => self.redo(),
        }
    }

    fn edit(&mut self, edit: &Command) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        let mut next = self.project.clone();
        let mut next_id = self.next_id;
        next.apply(edit, &mut next_id)?;
        self.next_id = next_id;
        self.undo.push(std::mem::replace(&mut self.project, next));
        self.redo.clear();
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        self.project_changed(revision);
        Ok(())
    }

    fn undo(&mut self) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        let prev = self.undo.pop().ok_or(CommandError::NothingToUndo)?;
        self.redo.push(std::mem::replace(&mut self.project, prev));
        self.project_changed(revision);
        Ok(())
    }

    fn redo(&mut self) -> Result<(), CommandError> {
        let revision = self.revision.next()?;
        let next = self.redo.pop().ok_or(CommandError::NothingToRedo)?;
        self.undo.push(std::mem::replace(&mut self.project, next));
        self.project_changed(revision);
        Ok(())
    }

    /// プロジェクトを替えたあとに必ず通る。revision を進め、もうないクリップを鳴らしていたトラックを止める。
    fn project_changed(&mut self, revision: Revision) {
        self.revision = revision;
        self.runtime.reconcile(&self.project);
    }
}
