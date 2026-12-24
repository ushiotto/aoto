//! 読み込んだプロジェクトファイルの検査。
//!
//! ファイルは [`aoto_core::Command`] を通らずに入ってくるので、コマンドでは作れない中身
//! (範囲外の値、シーン数と合わないスロット、長すぎる履歴、2 度使われた ID、まだ配っていない ID など) をここで断る。
//! 値の範囲そのものは `aoto-core` が持っていて ([`Project::validate`])、ここには書かない。

use aoto_core::{InvalidProject, Project, Session, MAX_HISTORY};

/// プロジェクトファイルの大きさの上限 (バイト)。これより大きいファイルは読まないし、書かない。
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// ファイルの中の、どのプロジェクトか。番号は 1 始まりで、ファイルに並んでいる順。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snapshot {
    Current,
    Undo(usize),
    Redo(usize),
}

impl std::fmt::Display for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Current => write!(f, "current project"),
            Self::Undo(n) => write!(f, "undo history entry {n}"),
            Self::Redo(n) => write!(f, "redo history entry {n}"),
        }
    }
}

/// プロジェクトファイルとして受け付けられない理由。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InvalidFile {
    #[error("the file is {bytes} bytes, but a project file holds at most {MAX_FILE_BYTES} bytes")]
    TooLarge { bytes: u64 },
    #[error(
        "not a valid aoto project: the undo and redo history hold {undo} + {redo} entries, but at most {MAX_HISTORY} in total are allowed"
    )]
    HistoryTooDeep { undo: usize, redo: usize },
    #[error("not a valid aoto project: {snapshot}: {problem}")]
    Project {
        snapshot: Snapshot,
        problem: InvalidProject,
    },
}

/// ファイルの大きさが上限に収まっているか。
///
/// # Errors
///
/// [`MAX_FILE_BYTES`] を超えるとき。
pub fn check_size(bytes: u64) -> Result<(), InvalidFile> {
    if bytes > MAX_FILE_BYTES {
        return Err(InvalidFile::TooLarge { bytes });
    }
    Ok(())
}

/// いまのプロジェクトと、Undo / Redo 履歴のすべてのプロジェクトを検査する。
///
/// # Errors
///
/// 履歴がコマンドで作れる長さ ([`MAX_HISTORY`]) を超えるとき、
/// どれかのプロジェクトが [`Project::validate`] を通らないとき、
/// revision や次に配る ID が範囲の外のとき、どれかのプロジェクトがまだ配っていない ID を使っているとき。
pub fn validate(session: &Session) -> Result<(), InvalidFile> {
    let (undo, redo) = (session.undo_history(), session.redo_history());
    if undo.len() + redo.len() > MAX_HISTORY {
        return Err(InvalidFile::HistoryTooDeep {
            undo: undo.len(),
            redo: redo.len(),
        });
    }
    let check = |snapshot: Snapshot, project: &Project| {
        project
            .validate()
            .and_then(|()| session.validate_ids_of(project))
            .map_err(|problem| InvalidFile::Project { snapshot, problem })
    };
    session
        .validate_counters()
        .map_err(|problem| InvalidFile::Project {
            snapshot: Snapshot::Current,
            problem,
        })?;
    check(Snapshot::Current, session.project())?;
    for (index, project) in undo.iter().enumerate() {
        check(Snapshot::Undo(index + 1), project)?;
    }
    for (index, project) in redo.iter().enumerate() {
        check(Snapshot::Redo(index + 1), project)?;
    }
    Ok(())
}
