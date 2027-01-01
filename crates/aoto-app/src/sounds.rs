//! 利用者の音のフォルダ: 頼まれたことを、3 つの仕事のどれかにする。
//!
//! ```text
//! 設定と索引だけを見るもの ([`Act`]: 並べる・探す・外す)          ふつうの仕事 ([`crate::jobs`])。すぐに終わる
//! 利用者のフォルダを見るもの ([`Look`]: 調べる・足す)               それ専用の仕事 ([`Scan`])。ふつうの仕事と並んで進む
//! 見つけた音 1 つを読むもの (波形の絵)                             また別の仕事 ([`crate::reads`])。調べているあいだも進む
//! ```
//!
//! # なぜ、別の仕事なのか
//!
//! 大きい・遅いディスクを調べるのは、何分もかかる。答えないディスクでは、OS の呼び出しから戻らず、やめる合図も届かない。
//! そのあいだに保存・取り込み・探すことを断らないよう、[`crate::jobs`] の「1 度に 1 つ」とは別に、1 つだけ進める。
//!
//! 並べてよいのは、文書も音声ファイルも要らず、変えもしないから。[`Scan`] は、そのどちらも持っていない: 渡すのは
//! [`SoundHome`] だけで、書くのは設定と索引だけ (どちらも、準備の中で 1 度に置き換わる)。文書を変える確定 ([`crate::Finished`]) には、
//! なりようがない: 型が違う。終えるときも待たない: 途中で止まっても、残るのは前の索引。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use aoto_core::Bpm;
use aoto_file::assets::Task;
use aoto_file::sounds::{
    Folder, FolderState, IndexState, Overview, Page, Problem, Query, Sound, SoundError, SoundHome,
    Tally,
};
use aoto_file::{Progress, LOCK_WAIT};
use aoto_ipc::{
    DiskRefusal, Job, JobId, JobKind, JobState, Request, SoundCount, SoundCursor, SoundEntry,
    SoundFolder, SoundFolderState, SoundIndex, SoundLeftOut, SoundOutline, SoundPage, SoundProblem,
    SoundQuery, SoundReport, SoundSeen, SoundShape, SoundSkip, SoundTempo, TempoEstimate,
    TempoMatch,
};

use crate::jobs::{Disk, Stopped};
use crate::{tempos, Error};

/// 設定と索引を読むだけの頼み。利用者のフォルダには触らず、何も書かない。
pub(crate) enum Seek {
    Folders,
    Sounds(Query),
}

impl Seek {
    pub(crate) fn run(&self, home: &SoundHome, progress: &Progress) -> Result<SoundReport, Error> {
        let (page, overview) = match self {
            Self::Folders => (None, home.overview()?),
            Self::Sounds(query) => {
                let (page, overview) = home.search(query, progress)?;
                (Some(page), overview)
            }
        };
        settled(progress)?;
        Ok(SoundReport {
            page: page.map(shown_page),
            ..report(overview)
        })
    }
}

/// 見るフォルダから `path` を外す。変えるのは aoto の設定だけ。
pub(crate) fn remove(
    home: &SoundHome,
    task: &Task<'_, Disk>,
    path: &Path,
) -> Result<SoundReport, Error> {
    let overview = home.remove(task, path)?;
    settled(task.progress)?;
    Ok(report(overview))
}

/// 答えが決まった。このあとで「やめる」と言われても、やめたことにはしない。
fn settled(progress: &Progress) -> Result<(), Error> {
    if progress.commit() {
        Ok(())
    } else {
        Err(SoundError::Cancelled.into())
    }
}

/// 利用者のフォルダに触る頼み。
pub(crate) enum Look {
    Scan,
    Add(PathBuf),
}

/// 音のフォルダを見る仕事を進める先。アプリ本体が、ふつうの仕事 ([`crate::Worker`]) とは別のスレッドを 1 つ持ってつなぐ
/// ([`crate::App::with_scanner`])。
///
/// 受け取った仕事を [`Scan::run`] し、返ったものを、同じ `App` の [`crate::App::execute`] に渡す。
/// [`Scanner::start`] は `execute` の中から呼ばれるので、待たず、`App` に戻らない。
pub trait Scanner: Send {
    /// 仕事を渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。仕事は始まらなかったことになる。
    fn start(&mut self, scan: Scan) -> Result<(), String>;
}

/// 進める側 (もう片方の口) に渡すだけ ([`crate::Worker`] と同じ)。
impl Scanner for Sender<Scan> {
    fn start(&mut self, scan: Scan) -> Result<(), String> {
        self.send(scan).map_err(|error| error.to_string())
    }
}

/// 始まった、音のフォルダを見る仕事の、長い部分。
#[must_use = "run して、返ったものを App::execute に渡すまで、仕事は終わらない"]
pub struct Scan {
    pub(crate) id: JobId,
    pub(crate) files: Disk,
    pub(crate) progress: Arc<Progress>,
    pub(crate) home: SoundHome,
    pub(crate) look: Look,
}

/// 終わった、音のフォルダを見る仕事。
#[must_use = "App::execute に渡すまで、仕事は終わらない"]
pub struct Scanned {
    pub(crate) id: JobId,
    pub(crate) outcome: Result<Box<SoundReport>, Error>,
}

impl Scanned {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }
}

impl Scan {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }

    /// 見る。長くかかりうるし、答えないディスクでは戻らないこともある。`App` には触らない。
    /// 中で panic しても、失敗した仕事として返る。
    pub fn run(self) -> Scanned {
        let Self {
            id,
            files,
            progress,
            home,
            look,
        } = self;
        let task = Task {
            files,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| look.run(&home, &task)));
        let outcome = outcome.unwrap_or(Err(Error::JobBroke));
        Scanned {
            id,
            outcome: outcome.map(Box::new),
        }
    }
}

impl Look {
    fn run(self, home: &SoundHome, task: &Task<'_, Disk>) -> Result<SoundReport, Error> {
        let (opened, overview) = match self {
            Self::Scan => {
                let (opened, overview) = home.scan(task)?;
                (Some(opened), overview)
            }
            Self::Add(path) => (None, home.add(task, &path)?.1),
        };
        Ok(SoundReport {
            opened,
            ..report(overview)
        })
    }
}

/// 見つけた音 `path` を終わりまで読んで、波形の絵にする。
pub(crate) fn outline(
    home: &SoundHome,
    task: &Task<'_, Disk>,
    path: &Path,
    seen: SoundSeen,
) -> Result<SoundReport, Error> {
    let (outline, overview) = home.outline(task, path, &seen.0.as_str().into())?;
    let (channels, sample_rate, frames) = outline.shape;
    let outline = SoundOutline {
        path: path.to_string_lossy().into_owned(),
        seen,
        shape: SoundShape {
            channels,
            sample_rate,
            frames,
        },
        points: outline.points,
        not_kept: outline.not_kept,
    };
    Ok(SoundReport {
        outline: Some(outline),
        ..report(overview)
    })
}

/// 見つけた音 `path` を終わりまで読んで、テンポを推定する。
pub(crate) fn tempo(
    home: &SoundHome,
    task: &Task<'_, Disk>,
    path: &Path,
    seen: SoundSeen,
) -> Result<SoundReport, Error> {
    let (found, overview) = home.tempo(task, path, &seen.0.as_str().into())?;
    let (channels, sample_rate, frames) = found.shape;
    let estimate = tempos::estimate(found.beat);
    let named_bpm = named_bpm(path);
    let beside_name = match (named_bpm, estimate) {
        (Some(named), TempoEstimate::Known { bpm, .. }) => Some(TempoMatch::of(named, bpm)),
        _ => None,
    };
    let tempo = SoundTempo {
        path: path.to_string_lossy().into_owned(),
        seen,
        shape: SoundShape {
            channels,
            sample_rate,
            frames,
        },
        named_bpm,
        estimate,
        beside_name,
        not_kept: found.not_kept,
    };
    Ok(SoundReport {
        tempo: Some(tempo),
        ..report(overview)
    })
}

/// 音のファイルの名前に書いてあるテンポ。フォルダの名前は見ない。
fn named_bpm(path: &Path) -> Option<Bpm> {
    Bpm::in_file_name(&path.file_name()?.to_string_lossy())
}

/// 進んでいる、音のフォルダを見る仕事。
pub(crate) struct Going {
    pub(crate) id: JobId,
    pub(crate) request: Request,
    pub(crate) progress: Arc<Progress>,
    pub(crate) stopped: Option<Stopped>,
}

impl Going {
    /// やめる。最初の理由だけが残る。返すのは、やめられたか: もう確定していれば、何も変えない。
    pub(crate) fn stop(&mut self, why: Stopped) -> bool {
        let stopping = self.progress.cancel();
        if stopping {
            self.stopped.get_or_insert(why);
        }
        stopping
    }

    pub(crate) fn shown(&self) -> Job {
        let state = match self.stopped {
            Some(_) => JobState::Cancelling,
            None => JobState::Running,
        };
        crate::jobs::shown(self.id, JobKind::Scan, state, &self.progress)
    }
}

/// 音のフォルダを見る仕事の世話。進むのは 1 つだけ。
#[derive(Default)]
pub(crate) struct Scans {
    pub(crate) running: Option<Going>,
    /// 進める先。なければ、依頼の中で続けて行う。
    pub(crate) scanner: Option<Box<dyn Scanner>>,
}

/// 依頼の探し方を、探す側の形にする。
pub(crate) fn query(query: &SoundQuery, limit: Option<u32>, after: Option<&SoundCursor>) -> Query {
    Query {
        words: query.words.clone(),
        min_seconds: query.min_seconds,
        max_seconds: query.max_seconds,
        rate: query.sample_rate,
        channels: query.channels,
        limit: limit.map(|limit| usize::try_from(limit).unwrap_or(usize::MAX)),
        after: after.map(|after| after.0.clone()),
    }
}

fn report(overview: Overview) -> SoundReport {
    SoundReport {
        folders: overview.folders.into_iter().map(folder).collect(),
        index: match overview.index {
            IndexState::Ready(sounds) => SoundIndex::Ready {
                sounds: sounds as u64,
            },
            IndexState::Missing => SoundIndex::Missing,
            IndexState::Damaged(problem) => SoundIndex::Damaged { problem },
            IndexState::OtherVersion => SoundIndex::OtherVersion,
        },
        opened: None,
        page: None,
        outline: None,
        tempo: None,
    }
}

fn folder(folder: Folder) -> SoundFolder {
    let mut why = None;
    let (state, problem, tally) = match folder.state {
        FolderState::Unscanned => (SoundFolderState::Unscanned, None, None),
        FolderState::Scanned(tally) => (SoundFolderState::Scanned, None, Some(tally)),
        FolderState::Missing(unread, tally) => {
            why = unread
                .code
                .map(|code| DiskRefusal::from(&std::io::Error::from_raw_os_error(code)));
            (SoundFolderState::Missing, Some(unread.text), Some(tally))
        }
    };
    SoundFolder {
        path: folder.path.to_string_lossy().into_owned(),
        state,
        problem,
        why,
        found: tally.map(count),
    }
}

fn count(tally: Tally) -> SoundCount {
    let left_out = [
        (SoundSkip::OtherAudio, tally.other_audio),
        (SoundSkip::Link, tally.links),
        (SoundSkip::Hidden, tally.hidden),
        (SoundSkip::Package, tally.packages),
        (SoundSkip::NotDownloaded, tally.not_downloaded),
        (SoundSkip::OtherVolume, tally.volumes),
        (SoundSkip::Own, tally.own),
        (SoundSkip::BadName, tally.unnamed),
        (SoundSkip::TooDeep, tally.too_deep),
        (SoundSkip::Unreadable, tally.unreadable),
        (SoundSkip::OverLimit, tally.omitted),
        (SoundSkip::CutShort, u64::from(tally.cut_short)),
    ];
    let left_out = left_out.into_iter().filter(|(_, count)| *count > 0);
    SoundCount {
        sounds: tally.files,
        unusable: tally.unusable,
        gave_up: tally.gave_up,
        left_out: left_out
            .map(|(why, count)| SoundLeftOut { why, count })
            .collect(),
        unreadable: tally.unreadable_first,
    }
}

fn shown_page(page: Page) -> SoundPage {
    SoundPage {
        sounds: page.sounds.into_iter().map(entry).collect(),
        matched: page.matched as u64,
        next: page.next.map(SoundCursor),
    }
}

fn entry(sound: Sound) -> SoundEntry {
    let shape = sound
        .shape
        .map(|(channels, sample_rate, frames)| SoundShape {
            channels,
            sample_rate,
            frames,
        });
    SoundEntry {
        named_bpm: named_bpm(&sound.path),
        path: sound.path.to_string_lossy().into_owned(),
        folder: sound.folder.to_string_lossy().into_owned(),
        seen: SoundSeen(sound.seen.as_str().to_owned()),
        bytes: sound.bytes,
        shape: shape.ok(),
        problem: shape.err().map(|problem| match problem {
            Problem::Broken => SoundProblem::Broken,
            Problem::Unsupported => SoundProblem::Unsupported,
            Problem::OutOfRange => SoundProblem::OutOfRange,
            Problem::Unreadable => SoundProblem::Unreadable,
            Problem::GaveUp => SoundProblem::GaveUp,
        }),
        missing: sound.missing,
    }
}

impl From<SoundError> for Error {
    fn from(error: SoundError) -> Self {
        match error {
            SoundError::File(error) => Self::File(error),
            SoundError::Cancelled => Self::Cancelled {
                why: Stopped::Asked,
            },
            other => Self::Sounds(other),
        }
    }
}
