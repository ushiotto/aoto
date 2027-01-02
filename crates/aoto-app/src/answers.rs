//! 結果を、CLI と画面に返す形にする。

use crate::exports::RenderError;
use crate::on_file::project_view;
use crate::presets::Misfit;
use crate::reasons;
use crate::slices::SliceError;
use crate::Error;
use aoto_core::CommandError;
use aoto_file::takes::TakeError;
use aoto_file::{AssetError, FileError};
use aoto_ipc::{Answer, AssetAnswer, Failure, Refusal, Response, View};

#[cfg(doc)]
use crate::App;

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
            long_sounds: view.long_sounds.clone(),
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
        Failure::JobRunning {
            message,
            app: reasons::of(error).map(Box::new),
        }
    } else if matches!(error, Error::Cancelled { .. }) {
        Failure::Cancelled {
            message,
            app: reasons::of(error).map(Box::new),
        }
    } else if matches!(error, Error::ReadReplaced | Error::QuestionGaveWay) {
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
        Error::AlreadyRecording { .. }
            | Error::AlreadyRecordingTheSong
            | Error::TimeUnderPerformance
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
            why: reason(error).map(|why| Box::new(why.clone())),
            app: reasons::of(error).map(Box::new),
        }
    }
}

/// 断ったのがコマンドなら、その理由。プリセットや書き出しの断りに包まれていても、理由は同じもの。
fn reason(error: &Error) -> Option<&CommandError> {
    match error {
        Error::Command(why)
        | Error::PresetMisfit {
            why: Misfit::Refused(why),
            ..
        }
        | Error::Render(RenderError::Position(why)) => Some(why),
        _ => None,
    }
}

/// [`App::execute`] が通らなかった理由を、画面に返す断りにする。種類は、CLI への応答 ([`response`]) と同じ。
#[must_use]
pub fn refusal(error: &Error) -> Refusal {
    Refusal::from(&failure(error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aoto_core::ChainError;
    use std::sync::Arc;

    /// 画面が日本語で言えるように、包まれた理由も届く。英語の文は、包んだほうのもの。
    #[test]
    fn the_reason_of_a_command_arrives_from_inside_another_refusal() {
        let why = CommandError::from(ChainError::Full);
        let preset = Error::PresetMisfit {
            name: "Warm".to_owned(),
            why: Misfit::Refused(why.clone()),
        };
        let render = Error::Job(Arc::new(RenderError::Position(why.clone()).into()));
        for error in [Error::Command(why.clone()), preset, render] {
            let refusal = refusal(&error);
            assert_eq!(refusal.message, error.to_string());
            assert_eq!(refusal.why.as_deref(), Some(&why), "{error}");
        }
        let other = Error::PresetMisfit {
            name: "Warm".to_owned(),
            why: Misfit::TwoPlaces,
        };
        assert_eq!(refusal(&other).why, None);
    }
}
