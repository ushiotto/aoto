//! 読み込んだプロジェクトファイルの検査。
//!
//! ファイルは [`aoto_core::Command`] を通らずに入ってくるので、コマンドでは作れない中身
//! (範囲外の値、シーン数と合わないスロット、いまの状態に合わない履歴、2 度使われた ID、まだ配っていない ID など) をここで断る。
//! 値の範囲そのものは `aoto-core` が持っていて ([`aoto_core::Project::validate`])、ここには書かない。

use aoto_core::{HistoryPlace, InvalidProject, Session};

/// プロジェクトファイルの大きさの上限 (バイト)。これより大きいファイルは読まないし、書かない。
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// プロジェクトファイルとして受け付けられない理由。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InvalidFile {
    #[error("the file is {bytes} bytes, but a project file holds at most {MAX_FILE_BYTES} bytes")]
    TooLarge { bytes: u64 },
    /// いまのプロジェクトが、コマンドでは作れない状態。
    #[error("not a valid aoto project: current project: {problem}")]
    Project { problem: InvalidProject },
    /// 履歴が、コマンドでは作れないもの。`place` は、どの段か (番号は 1 始まりで、ファイルに並んでいる順)。
    #[error("not a valid aoto project: {place}: {problem}")]
    History {
        place: HistoryPlace,
        problem: String,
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

/// いまのプロジェクトと、Undo / Redo の履歴を検査する。
///
/// 履歴は変更の並びなので、端から端まで実際に適用して確かめる ([`Session::validate_history`]):
/// Undo / Redo でたどり着けるどの状態も、コマンドで作れる状態であること。
/// 履歴の大きさは見ない: 上限 ([`aoto_core::HISTORY_BYTE_BUDGET`]) を超えていても、次の編集で古い段から捨てられるだけ
/// (ファイル全体の大きさは [`MAX_FILE_BYTES`] が止める)。
///
/// # Errors
///
/// いまのプロジェクトが [`aoto_core::Project::validate`] を通らないとき、
/// revision や次に配る ID が範囲の外のとき、まだ配っていない ID を使っているとき、
/// 履歴の変更がその時点の状態に合わないとき、適用した結果がコマンドでは作れない値になるとき、
/// 履歴の途中で ID の指すものが替わっているとき。
pub fn validate(session: &Session) -> Result<(), InvalidFile> {
    session
        .validate_counters()
        .and_then(|()| session.project().validate())
        .and_then(|()| session.validate_ids_of(session.project()))
        .map_err(|problem| InvalidFile::Project { problem })?;
    session
        .validate_history()
        .map_err(|error| InvalidFile::History {
            place: error.place,
            problem: error.problem,
        })
}
