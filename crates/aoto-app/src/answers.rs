//! 結果を、CLI と画面に返す形にする。

use crate::on_file::project_view;
use crate::slices::SliceError;
use crate::Error;
use aoto_file::takes::TakeError;
use aoto_file::{AssetError, FileError};
use aoto_ipc::{Answer, AssetAnswer, Failure, Refusal, Response, View};

/// [`App::execute`] の結果を、CLI に返す応答にする。
#[must_use]
pub fn response(result: &Result<View, Error>) -> Response {
    answer(result.as_ref())
}

/// [`response`] と同じ。表示を別の形で持っているもの (アプリ本体) が使う。
#[must_use]
pub fn answer(result: Result<&View, &Error>) -> Response {
    match result {
        Ok(view) => Response::ok(Answer {
            view: project_view(view),
            path: view.path.as_deref().map(std::path::PathBuf::from),
            dirty: view.dirty,
            document: view.document,
            sequence: view.sequence,
            playhead: view.playhead.clone(),
            reductions: view.reductions.clone(),
            aftermath: view.aftermath.clone(),
            recovery: view.recovery.clone(),
            recovery_bytes: view.recovery_bytes,
            protection: view.protection.clone(),
            recovered: view.recovered.clone(),
            not_reopened: view.not_reopened.clone().map(Box::new),
            audio: view.audio.clone().map(Box::new),
            job: view.job.clone().map(Box::new),
            started: view.started,
            files: Box::new(AssetAnswer::from(view)),
        }),
        Err(error) => Response::Error(failure(error)),
    }
}

/// 通らなかった理由を、CLI にも画面にも同じ種類で伝える形にする。
pub(crate) fn failure(error: &Error) -> Failure {
    let message = error.to_string();
    let error = error.cause();
    if let Error::Audio(refusal) = error {
        Failure::Audio {
            reason: refusal.reason,
            message,
        }
    } else if error.is_stale() {
        Failure::Stale { message }
    } else if error.is_conflict() {
        Failure::Conflict {
            message,
            found: error.found(),
        }
    } else if error.is_not_durable() {
        Failure::NotDurable { message }
    } else if error.is_locked() {
        Failure::Locked { message }
    } else if matches!(error, Error::UnsavedChanges) {
        Failure::Unsaved { message }
    } else if matches!(error, Error::Quitting) {
        Failure::Quitting { message }
    } else if matches!(
        error,
        Error::JobRunning { .. }
            | Error::ScanRunning { .. }
            | Error::ManySearches
            | Error::ExportRunning { .. }
    ) {
        Failure::JobRunning { message }
    } else if matches!(error, Error::Cancelled { .. }) {
        Failure::Cancelled { message }
    } else if matches!(error, Error::ReadReplaced) {
        Failure::Replaced { message }
    } else if matches!(error, Error::NotAnswering | Error::IndexNotAnswering) {
        Failure::NotAnswering { message }
    } else if let Error::File(FileError::Asset(AssetError::SoundGone { .. })) = error {
        Failure::SoundGone { message }
    } else if let Error::File(FileError::Asset(AssetError::SoundChanged { .. })) = error {
        Failure::SoundChanged { message }
    } else if let Error::File(FileError::Asset(AssetError::SoundNotDownloaded { .. })) = error {
        Failure::SoundNotDownloaded { message }
    } else if let Error::Slice(SliceError::OneHit | SliceError::NoHitsInFile) = error {
        Failure::NothingToSlice { message }
    } else if let Error::Slice(SliceError::TooManyInFile { .. }) = error {
        Failure::TooManySlices { message }
    } else if matches!(error, Error::NoSuchJob) {
        Failure::NoSuchJob { message }
    } else if matches!(error, Error::NotArmed { .. }) {
        Failure::NotArmed { message }
    } else if matches!(
        error,
        Error::AlreadyRecording { .. } | Error::AlreadyRecordingTheSong
    ) {
        Failure::AlreadyRecording { message }
    } else if matches!(
        error,
        Error::NotRecording | Error::OtherRecording { .. } | Error::OtherPerformance { .. }
    ) {
        Failure::NotRecording { message }
    } else if matches!(
        error,
        Error::TakeInUse { .. } | Error::Take(TakeError::Busy { .. })
    ) {
        Failure::TakeInUse { message }
    } else if matches!(
        error,
        Error::UnknownTake { .. } | Error::Take(TakeError::NoSuchTake { .. })
    ) {
        Failure::NoSuchTake { message }
    } else {
        Failure::Rejected {
            message,
            why: match error {
                Error::Command(why) => Some(Box::new(why.clone())),
                _ => None,
            },
        }
    }
}

/// [`App::execute`] が通らなかった理由を、画面に返す断りにする。種類は、CLI への応答 ([`response`]) と同じ。
#[must_use]
pub fn refusal(error: &Error) -> Refusal {
    Refusal::from(&failure(error))
}
