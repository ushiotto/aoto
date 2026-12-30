//! 結果の書き出しと、終了コード。

use crate::error::CliError;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use std::io::Write;
use std::process::ExitCode;

/// 1 行書いて、書けたら `code` で終わる。書き込めなければ (パイプの先が閉じたなど) 失敗で終わる。
pub(crate) fn emit(mut to: impl Write, line: &str, code: ExitCode) -> ExitCode {
    match writeln!(to, "{line}") {
        Ok(()) => code,
        Err(_) => ExitCode::FAILURE,
    }
}

/// 終了コード。`aoto --help` の「終了コード」と同じ。
pub(crate) const EXIT_FAILED: u8 = 1;

/// 結果が分からない (`outcome_unknown`)。
pub(crate) const EXIT_OUTCOME_UNKNOWN: u8 = 3;

/// もう実行してある (`already_done`)。
pub(crate) const EXIT_ALREADY_DONE: u8 = 4;

/// 競合 (`conflict`)。
pub(crate) const EXIT_CONFLICT: u8 = 5;

/// 待ちきれなかった (`locked`)。
pub(crate) const EXIT_LOCKED: u8 = 6;

/// 実行されたが、ディスクへの書き出しを確かめられなかった (`not_durable`)。ほかの失敗と違って、状態は変わっている。
pub(crate) const EXIT_NOT_DURABLE: u8 = 7;

/// 仕事をやめた (`cancelled`)。
pub(crate) const EXIT_CANCELLED: u8 = 8;

/// 別の仕事が進んでいるので、始めなかった (`job_running`)。
pub(crate) const EXIT_JOB_RUNNING: u8 = 9;

/// 失敗を、標準エラーに書く 1 行 (JSON) と終了コードにする。
///
/// どの失敗にも `error` (文)。起動中のアプリが返した断りには `kind` (種類) も付く。「もう実行してある」には、
/// 分かっていること (`succeeded`、通らなかったならその種類 `failure`、通ったなら `document` / `revision` / `sequence`) が並ぶ。
pub(crate) fn failure_report(error: &CliError) -> (String, u8) {
    let mut report = serde_json::Map::new();
    report.insert("error".to_owned(), error.to_string().into());
    let mut code = EXIT_FAILED;
    if let CliError::AudioReverted(audio) = error {
        report.insert("kind".to_owned(), "audio_reverted".into());
        report.insert(
            "audio".to_owned(),
            serde_json::to_value(audio).unwrap_or_default(),
        );
    }
    if let CliError::NotLaid(_) = error {
        report.insert("kind".to_owned(), "not_laid".into());
    }
    if let CliError::App(failure) = error {
        // 断りの JSON は `{"kind": …, ほかの項目}`。文 (`message`) は `error` に入っているので、写さない。
        let known = serde_json::to_value(failure).unwrap_or_default();
        for (key, value) in known.as_object().into_iter().flatten() {
            if key != "message" {
                report.insert(key.clone(), value.clone());
            }
        }
        code = match failure {
            aoto_ipc::Failure::OutcomeUnknown { .. } => EXIT_OUTCOME_UNKNOWN,
            aoto_ipc::Failure::AlreadyDone { .. } => EXIT_ALREADY_DONE,
            aoto_ipc::Failure::LineTooLong { .. }
            | aoto_ipc::Failure::BadRequest { .. }
            | aoto_ipc::Failure::Timeout
            | aoto_ipc::Failure::Busy
            | aoto_ipc::Failure::Rejected { .. }
            | aoto_ipc::Failure::Stale { .. }
            | aoto_ipc::Failure::Unsaved { .. }
            | aoto_ipc::Failure::Quitting { .. }
            | aoto_ipc::Failure::NoSuchJob { .. }
            | aoto_ipc::Failure::Replaced { .. }
            | aoto_ipc::Failure::NotAnswering { .. }
            | aoto_ipc::Failure::SoundGone { .. }
            | aoto_ipc::Failure::NothingToSlice { .. }
            | aoto_ipc::Failure::TooManySlices { .. }
            | aoto_ipc::Failure::SoundChanged { .. }
            | aoto_ipc::Failure::SoundNotDownloaded { .. }
            | aoto_ipc::Failure::NotArmed { .. }
            | aoto_ipc::Failure::AlreadyRecording { .. }
            | aoto_ipc::Failure::NotRecording { .. }
            | aoto_ipc::Failure::TakeInUse { .. }
            | aoto_ipc::Failure::NoSuchTake { .. }
            | aoto_ipc::Failure::Audio { .. }
            | aoto_ipc::Failure::ProtocolMismatch { .. } => EXIT_FAILED,
            aoto_ipc::Failure::Conflict { .. } => EXIT_CONFLICT,
            aoto_ipc::Failure::Locked { .. } => EXIT_LOCKED,
            aoto_ipc::Failure::NotDurable { .. } => EXIT_NOT_DURABLE,
            aoto_ipc::Failure::Cancelled { .. } => EXIT_CANCELLED,
            aoto_ipc::Failure::JobRunning { .. } => EXIT_JOB_RUNNING,
        };
    }
    // プロジェクトファイルに対する依頼の断りも、起動中のアプリの断りと同じ種類・同じ終了コードにする。
    if let CliError::OnFile(refused) = error {
        let kind = if refused.is_conflict() {
            Some(("conflict", EXIT_CONFLICT))
        } else if refused.is_locked() {
            Some(("locked", EXIT_LOCKED))
        } else if refused.is_not_durable() {
            Some(("not_durable", EXIT_NOT_DURABLE))
        } else {
            None
        };
        if let Some((kind, exit)) = kind {
            report.insert("kind".to_owned(), kind.into());
            code = exit;
        }
    }
    (serde_json::Value::Object(report).to_string(), code)
}

/// `--seen` を書き忘れたら、どこで見るかを添える。
pub(crate) fn explained(mut error: clap::Error) -> clap::Error {
    let unseen = matches!(
        error.get(ContextKind::InvalidArg),
        Some(ContextValue::Strings(args)) if args.iter().any(|arg| arg.starts_with("--seen"))
    );
    if error.kind() == ErrorKind::MissingRequiredArgument && unseen {
        let tip = "先に aoto preset-list で見て、そのプリセットの \"seen\" を --seen に書く \
                   (そのあとで別のものに替わっていれば、断る)";
        error.insert(
            ContextKind::Suggested,
            ContextValue::StyledStrs(vec![tip.into()]),
        );
    }
    error
}
