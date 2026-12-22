use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::project::Project;

const MAX_HISTORY: usize = 200;

/// プロジェクトと Undo/Redo 履歴。保存ファイルの中身もこの形。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Session {
    pub project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl Session {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// コマンドを実行する。失敗した場合、状態は一切変わらない。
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
