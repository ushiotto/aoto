use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::ids::{IdAllocator, Revision, MAX_COUNTER};
use crate::project::{InvalidProject, Location, Project};

/// Undo と Redo を合わせた履歴の上限。
pub const MAX_HISTORY: usize = 200;

/// プロジェクトと Undo/Redo 履歴。保存ファイルの中身もこの形。
///
/// プロジェクトは外から読めるだけで、書き換えられない。変えるには [`Session::dispatch`] を通す。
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
}

impl Default for Session {
    /// 空のプロジェクト。履歴は空、revision は 0、ID は 1 から配る。
    fn default() -> Self {
        Self::starting_from(Project::default())
    }
}

/// ある時点のプロジェクトと、その revision。`show` やコマンドの結果として返すもの。
/// JSON では、プロジェクトの項目と同じ階層に `revision` が並ぶ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProjectView {
    pub revision: Revision,
    #[serde(flatten)]
    pub project: Project,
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
        }
    }

    /// いまのプロジェクト。
    #[must_use]
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// いまの revision。
    ///
    /// 成功した [`Session::dispatch`] 1 つごとに 1 増える。失敗したコマンドでは変わらない。
    /// Undo / Redo も成功したコマンドなので、中身が前と同じに戻っても revision は戻らずに増える。
    /// revision は「中身の名前」ではなく「何番めに見えた状態か」で、大きいほうが必ず新しい。
    /// ファイルにも保存されるので、開き直しても続きから数える。
    #[must_use]
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// いまのプロジェクトと revision の写し。
    #[must_use]
    pub fn view(&self) -> ProjectView {
        ProjectView {
            revision: self.revision,
            project: self.project.clone(),
        }
    }

    /// すべてのトラックの再生を止める。ファイルを開いた直後に鳴り出さないようにするためのもの。
    /// 編集ではないので、Undo の履歴には残らない。開いたばかりで、この revision の状態はまだ誰も見ていないので、
    /// revision も変えない。
    pub fn stop_all(&mut self) {
        self.project.stop_all();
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
    /// # Errors
    ///
    /// 指したものが存在しない、値が範囲外、戻す履歴がない、などのとき。その場合、状態は一切変わらない。
    pub fn dispatch(&mut self, command: &Command) -> Result<(), CommandError> {
        self.dispatch_expecting(command, None)
    }

    /// コマンドを実行する。`expected_revision` があれば、いまの revision がそれと同じときだけ実行する。
    ///
    /// 画面や外のプログラムは、自分が見ていた状態の revision を添えることで、
    /// 「見ていない変更のあとの状態」にコマンドを当ててしまうことを防げる。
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
        let revision = self.revision.next()?;
        match command {
            Command::Undo => {
                let prev = self.undo.pop().ok_or(CommandError::NothingToUndo)?;
                self.redo.push(std::mem::replace(&mut self.project, prev));
            }
            Command::Redo => {
                let next = self.redo.pop().ok_or(CommandError::NothingToRedo)?;
                self.undo.push(std::mem::replace(&mut self.project, next));
            }
            edit => {
                let mut next = self.project.clone();
                let mut next_id = self.next_id;
                next.apply(edit, &mut next_id)?;
                self.next_id = next_id;
                self.undo.push(std::mem::replace(&mut self.project, next));
                self.redo.clear();
                if self.undo.len() > MAX_HISTORY {
                    self.undo.remove(0);
                }
            }
        }
        self.revision = revision;
        Ok(())
    }
}
