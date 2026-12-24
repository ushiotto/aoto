use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::project::Project;

/// Undo と Redo を合わせた履歴の上限。
pub const MAX_HISTORY: usize = 200;

/// プロジェクトと Undo/Redo 履歴。保存ファイルの中身もこの形。
///
/// プロジェクトは外から読めるだけで、書き換えられない。変えるには [`Session::dispatch`] を通す。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Session {
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl Session {
    #[must_use]
    pub fn new(project: Project) -> Self {
        Self {
            project,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// いまのプロジェクト。
    #[must_use]
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// 履歴を捨てて、いまのプロジェクトだけを取り出す。
    #[must_use]
    pub fn into_project(self) -> Project {
        self.project
    }

    /// すべてのトラックの再生を止める。ファイルを開いた直後に鳴り出さないようにするためのもの。
    /// 編集ではないので、Undo の履歴には残らない。
    pub fn stop_all(&mut self) {
        self.project.stop_all();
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
    /// 番号が存在しない、値が範囲外、戻す履歴がない、などのとき。その場合、状態は一切変わらない。
    pub fn dispatch(&mut self, command: &Command) -> Result<(), CommandError> {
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
                next.apply(edit)?;
                self.undo.push(std::mem::replace(&mut self.project, next));
                self.redo.clear();
                if self.undo.len() > MAX_HISTORY {
                    self.undo.remove(0);
                }
            }
        }
        Ok(())
    }
}
