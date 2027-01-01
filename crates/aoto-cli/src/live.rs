//! 起動中のアプリに頼み、仕事や録音の終わりまで見る。

use crate::error::CliError;
use aoto_ipc::{
    Answer, AssetAnswer, Failure, Job, JobId, JobState, RecordState, Request, Response, TakeFate,
};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// 起動中のアプリに対して実行する。画面と音にそのまま反映される。
/// 実行されうるのは、最初に送った 1 通だけ。応答が届く前に接続が切れたら、同じ `id` で 1 度だけ尋ね直し、
/// それでも分からなければ「結果は分からない」で終わる (`aoto_ipc::call`)。
///
/// 依頼が仕事を始めたら (音声ファイルの取り込みなど)、終わるまで尋ね続け、その結果を、依頼への答えとして返す。
/// 仕事の名前と、そのあいだの進み具合を `progress` に渡す。途中で止められても (Ctrl-C)、仕事は進む。
pub(crate) fn run_live(
    socket: &Path,
    request: &Request,
    progress: &mut dyn FnMut(Progress),
) -> Result<Answer, CliError> {
    let ask = |request: &Request| match aoto_ipc::call(socket, request) {
        Ok(Response::Ok(answer)) => Ok(*answer),
        Ok(Response::Error(failure)) => Err(CliError::App(failure)),
        Err(source) => Err(CliError::AppUnreachable {
            elsewhere: match source {
                aoto_ipc::SendError::Connect(_) => aoto_ipc::elsewhere(socket),
                _ => Vec::new(),
            },
            path: socket.to_owned(),
            source,
        }),
    };
    let answer = ask(request)?;
    // 録音は、頼んだだけでは始まりも終わりもしない。結果が出るまで待つ。
    match request {
        Request::RecordStart { slot, .. } if starts_notes(&answer, slot) => return Ok(answer),
        Request::RecordStart { .. } => return follow_take(&ask, answer, progress, Until::Begun),
        Request::RecordStop { take, .. } => {
            return follow_stop(&ask, answer, take.as_deref(), progress);
        }
        Request::SongRecordStop { .. } => return laid(answer),
        _ => {}
    }
    let Some(job) = answer.started else {
        return Ok(answer);
    };
    progress(Progress::Begun(job));
    let mut pause = FIRST_POLL;
    loop {
        std::thread::sleep(pause);
        pause = pause.saturating_mul(2).min(POLL);
        let answer = match ask(&Request::JobStatus { job }) {
            // 混んでいるだけ。仕事のことは、また尋ねる。
            Err(CliError::App(Failure::Busy | Failure::Timeout)) => continue,
            Err(CliError::App(Failure::NoSuchJob { .. }) | CliError::AppUnreachable { .. }) => {
                progress(Progress::Over);
                return Err(CliError::App(Failure::OutcomeUnknown {
                    message: format!(
                        "the app stopped answering about job {job}, which this command started \
                         (the app may have quit). Whether it finished is unknown"
                    ),
                }));
            }
            answer => answer,
        };
        match answer {
            Ok(answer) => {
                let Some(line) = still_going(&answer, job) else {
                    progress(Progress::Over);
                    // 書き出すものは、仕事にならない依頼と同じ形。
                    return Ok(answer.of_finished_job());
                };
                progress(Progress::Going(&line));
            }
            Err(error) => {
                progress(Progress::Over);
                return Err(error);
            }
        }
    }
}

/// 仕事 `job` がまだ進んでいれば、その進み具合の行。音のフォルダを調べる仕事と、見つけた音を読む仕事は、ほかの仕事と並んで進む。
pub(crate) fn still_going(answer: &Answer, job: JobId) -> Option<String> {
    let AssetAnswer {
        scan,
        read,
        export,
        saving,
        ..
    } = &*answer.files;
    if let Some(own) = saving.as_ref().filter(|own| own.job == job) {
        return Some(format!("save: still writing to {}", own.path));
    }
    let beside = [scan, read, export].into_iter().flatten();
    (answer.job.as_deref().into_iter())
        .chain(beside)
        .find(|now| now.id == job && now.state != JobState::Done)
        .map(progress_line)
}

/// `record-start` の答え `answer` が、弾いた音の録音を始めたものか。入力の録音が、ほかのトラックで進んでいることもある。
pub(crate) fn starts_notes(answer: &Answer, slot: &aoto_ipc::SlotRef) -> bool {
    let track = answer.view.project.track(slot.track);
    let live = answer.files.note_recording.as_ref();
    live.is_some_and(|own| track.is_ok_and(|track| track.id == own.track))
}

/// `record-stop` で終えるよう頼んだもの (`wanted` か、書いていなければ、進んでいるすべて) が、クリップになるまで待つ。
pub(crate) fn follow_stop(
    ask: &dyn Fn(&Request) -> Result<Answer, CliError>,
    answer: Answer,
    wanted: Option<&str>,
    progress: &mut dyn FnMut(Progress),
) -> Result<Answer, CliError> {
    let asked = |take: &String| wanted.is_none_or(|wanted| wanted == take);
    let played = answer.files.note_recording.as_ref().map(|own| &own.take);
    let input = answer.files.recording.as_ref().map(|own| &own.take);
    let input = input.is_some_and(asked);
    let Some(take) = played.filter(|take| asked(take)).cloned() else {
        return follow_take(ask, answer, progress, Until::Settled);
    };
    let notes = follow_notes(ask, answer.clone(), &take, progress);
    if !input {
        return notes;
    }
    // どちらかがしくじっても、両方の終わりを見てから言う。
    let input = follow_take(ask, answer, progress, Until::Settled);
    notes.and(input)
}

/// 弾いた音の録音 `take` が終わって、クリップになるまで待つ。
pub(crate) fn follow_notes(
    ask: &dyn Fn(&Request) -> Result<Answer, CliError>,
    mut answer: Answer,
    take: &str,
    progress: &mut dyn FnMut(Progress),
) -> Result<Answer, CliError> {
    loop {
        if let Some(result) = answer
            .files
            .note_recorded
            .as_ref()
            .filter(|it| it.take == take)
        {
            progress(Progress::Over);
            return match result.problem.clone() {
                Some(problem) => Err(CliError::NotLaid(problem)),
                None => Ok(answer),
            };
        }
        progress(Progress::Going("record: recording until the next boundary"));
        std::thread::sleep(POLL);
        let status = Request::TakeStatus {
            take: take.to_owned(),
        };
        answer = match ask(&status) {
            Err(CliError::App(Failure::Busy | Failure::Timeout)) => continue,
            Err(CliError::AppUnreachable { .. } | CliError::App(Failure::NoSuchTake { .. })) => {
                progress(Progress::Over);
                return Err(CliError::App(Failure::OutcomeUnknown {
                    message: format!(
                        "how recording {take} ended is unknown: the app stopped answering, or has \
                         recorded again since. Notes that were placed are in the project"
                    ),
                }));
            }
            other => other?,
        };
    }
}

/// 録音の、どこまで待つか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Until {
    /// 入力が届き始めるまで (`record-start`)。届かずに終わったら、失敗。
    Begun,
    /// 行き先が決まるまで (`record-stop`)。
    Settled,
}

/// 録音 `answer.recording` が、`until` まで進むのを待つ。入力を使えずに終わったら、その断りにする。
/// 途中で止められても (Ctrl-C)、録音は進む。
///
/// 演奏を曲に並べた答え。並べられなかったら、失敗にする。
pub(crate) fn laid(answer: Answer) -> Result<Answer, CliError> {
    let result = answer.files.song_recorded.as_ref();
    match result.and_then(|result| result.problem.clone()) {
        Some(problem) => Err(CliError::NotLaid(problem)),
        None => Ok(answer),
    }
}

/// 結果は、いつもテイクの名前で尋ねる。ほかの人が次の録音を始めていても、別の録音の結果を返さない。アプリがその名前を忘れていたら、
/// 結果は分からない。
pub(crate) fn follow_take(
    ask: &dyn Fn(&Request) -> Result<Answer, CliError>,
    mut answer: Answer,
    progress: &mut dyn FnMut(Progress),
    until: Until,
) -> Result<Answer, CliError> {
    let Some(take) = (answer.files.recording.as_ref()).map(|recording| recording.take.clone())
    else {
        return Ok(answer);
    };
    loop {
        if let Some(result) = answer.files.take.as_ref().filter(|it| it.take == take) {
            progress(Progress::Over);
            return match (&result.fate, &result.refusal) {
                (_, Some(refusal)) if result.frames == 0 => Err(CliError::App(Failure::Audio {
                    reason: refusal.reason,
                    message: refusal.message.clone(),
                })),
                (TakeFate::Nothing, _) if until == Until::Begun => {
                    Err(CliError::App(Failure::Cancelled {
                        message: format!("recording {take} was stopped before it began"),
                        app: None,
                    }))
                }
                _ => Ok(answer),
            };
        }
        let now = answer.files.recording.as_ref();
        if let Some(now) = now.filter(|now| now.take == take) {
            let begun = matches!(now.state, RecordState::Waiting | RecordState::Recording);
            if begun && until == Until::Begun {
                progress(Progress::Over);
                return Ok(answer);
            }
            progress(Progress::Going(match now.state {
                RecordState::Opening => {
                    "record: opening the input (macOS may be asking for permission)"
                }
                RecordState::Waiting => "record: waiting to start",
                RecordState::Recording => "record: recording until the next boundary",
                RecordState::Finishing => "record: writing the rest",
                RecordState::Publishing => "record: putting it into the project",
            }));
        }
        std::thread::sleep(POLL);
        let status = Request::TakeStatus { take: take.clone() };
        answer = loop {
            let why = match ask(&status) {
                Err(CliError::App(Failure::Busy | Failure::Timeout)) => {
                    std::thread::sleep(POLL);
                    continue;
                }
                Err(CliError::AppUnreachable { .. }) => {
                    "the app stopped answering (it may have quit)"
                }
                Err(CliError::App(Failure::NoSuchTake { .. })) => {
                    "the app does not know it any more"
                }
                answer => break answer?,
            };
            progress(Progress::Over);
            return Err(CliError::App(Failure::OutcomeUnknown {
                message: format!(
                    "how recording {take} ended is unknown: {why}. If anything was recorded and not \
                     thrown away, it is kept: `aoto --live take-list`"
                ),
            }));
        };
    }
}

/// 仕事の結果を尋ねる間隔。すぐに終わるものを待たせないよう、短いところから延ばす。
pub(crate) const FIRST_POLL: Duration = Duration::from_millis(10);

pub(crate) const POLL: Duration = Duration::from_millis(200);

/// 待っているあいだに、端末に出すこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Progress<'a> {
    /// 仕事が始まった。
    Begun(JobId),
    /// 進み具合の行。前の行を書き換える。
    Going(&'a str),
    /// 終わった。進み具合の行を消す。
    Over,
}

impl Progress<'_> {
    /// 端末に書くもの。始まった仕事の行だけは残る: 途中で止めた人が、その行で、あとから結果を読める (#120)。
    pub(crate) fn text(self) -> String {
        match self {
            Self::Begun(job) => format!(
                "job {job} goes on in the app even if this command is stopped. \
                 To read its result later: aoto --live job-status {job}\n"
            ),
            Self::Going(line) => format!("\r\x1b[K{line}"),
            Self::Over => "\r\x1b[K".to_owned(),
        }
    }
}

/// 進み具合を、標準エラーに書く (端末のときだけ: ファイルやパイプに書くのは、これまでどおりエラーの JSON だけ)。
pub(crate) fn show_progress(progress: Progress) {
    use std::io::IsTerminal as _;
    let mut to = std::io::stderr();
    if to.is_terminal() {
        // 書けなくても、仕事には関わらない。
        let _ = write!(to, "{}", progress.text()).and_then(|()| to.flush());
    }
}

/// 進み具合の 1 行 (`import 42% (450 / 1024 MiB)`)。
pub(crate) fn progress_line(job: &Job) -> String {
    const MIB: u64 = 1024 * 1024;
    let name = job.kind.name();
    let done = job.done_bytes / MIB;
    match (job.state, job.total_bytes) {
        (JobState::Cancelling, _) => format!("{name}: cancelling"),
        (_, None) => match job.found {
            Some(found) => format!("{name}: {found} sounds"),
            None => name.to_owned(),
        },
        (_, Some(total)) => {
            let percent = job.done_bytes.saturating_mul(100) / total.max(1);
            format!("{name} {percent}% ({done} / {} MiB)", total / MIB)
        }
    }
}
