//! 依頼が通らなかった理由。

use crate::bounces::BounceError;
use crate::exports::RenderError;
use crate::jobs::Stopped;
use crate::midi_export::MidiExportError;
use crate::midi_files::MidiFileError;
use crate::plays::HearError;
use crate::presets::Misfit;
use crate::several::SeveralError;
use crate::slices::SliceError;
use crate::table_cuts::TableCutError;
use crate::MAX_SEARCHES;
use aoto_core::{CommandError, TrackRef};
use aoto_file::library::LibraryError;
use aoto_file::sounds::SoundError;
use aoto_file::takes::TakeError;
use aoto_file::{FileError, Unloaded};
use aoto_ipc::{AudioRefusal, DiskRefusal, DocumentId, FileIdentity, JobId, JobKind};
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(doc)]
use crate::execute_on_file;

/// 依頼が通らなかった理由。
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error(transparent)]
    File(#[from] FileError),
    /// 再生のコマンドを、プロジェクトファイルに対して実行しようとした ([`execute_on_file`])。
    #[error("a project file does not store what is playing: playback needs the running app")]
    PlaybackNeedsApp,
    /// 新規・開く・保存、取り戻す・捨てる、終了を、プロジェクトファイルに対して実行しようとした ([`execute_on_file`])。
    #[error("new / open / save / recover / recovery-discard / record-start / record-stop / take-status / take-list / take-recover / take-discard / asset-unused / asset-purge / asset-restore / sample-outline / job-status / job-cancel / quit act on the running app, not on a project file")]
    DocumentNeedsApp,
    /// その名前の、前の起動が残した作業はない。
    #[error(
        "there is no unsaved work named {journal} from a previous run \
         (the ones that exist are listed as \"recovery\" by `aoto --live show`)"
    )]
    NoSuchJournal { journal: DocumentId },
    /// 頼んだあとに、画面が音を止めた。何も変えていない。
    #[error("the sound was stopped after this was asked for, so it was not started. Nothing was changed")]
    Silenced,
    /// あとから頼んだ同じ設定が、もう届いていた。何も変えていない。
    #[error("a newer change of the same settings had already arrived, so this older one was not made. Nothing was changed")]
    SettingOvertaken,
    /// 取り戻そうとした作業は、いまのファイルの中身から続くものではない。何も変えていない。
    #[error(
        "the unsaved work {journal} was done on {}, and that file has changed since (or is gone): \
         recovering it would not continue from what is in the file now. Nothing was changed. \
         To recover it anyway, add --force (`aoto --live recover {journal} --force`); \
         saving it over the file then needs `save --overwrite`. To drop it, `aoto --live recovery-discard {journal}`",
        path.display()
    )]
    JournalMismatch { journal: DocumentId, path: PathBuf },
    /// 取り戻そうとした作業のプロジェクトファイルを、見られない (ドライブかフォルダがない、答えない、など)。何も変えていない。
    #[error(
        "the unsaved work {journal} was done on {}, and that file cannot be looked at ({why}). Nothing was changed. \
         Bring the drive back and try again, or recover the work without looking at the file: \
         `aoto --live recover {journal} --force`, then save it somewhere else",
        path.display()
    )]
    ProjectNotRead {
        journal: DocumentId,
        path: PathBuf,
        why: DiskRefusal,
    },
    /// 取り戻そうとした作業を、記録として置き直せなかった (空きがない、など)。何も変えていない:
    /// 取り戻した作業が、書き留められないままいまの文書になることはない。
    #[error(
        "the unsaved work {journal} was not recovered, and nothing was changed: \
         it could not be journalled again ({problem})"
    )]
    NotJournalled {
        journal: DocumentId,
        problem: String,
    },
    /// 保存の `overwrite` に書かれたものが、指紋として読めない。
    #[error("overwrite: {0}")]
    InvalidIdentity(#[from] aoto_file::InvalidIdentity),
    /// 依頼が前提にした文書が、いまの文書と違う。何も変えていない。
    #[error(
        "this is document {actual}, but the request expected document {expected} \
         (another project was opened or created since it was read, or it was read somewhere else): \
         read the project again and retry"
    )]
    StaleDocument {
        expected: DocumentId,
        actual: DocumentId,
    },
    /// 開く・取り戻すファイルを錠の外で読んでいるあいだに、いまの文書が編集されたか、保存されたか、替わった。何も変えていない。
    #[error(
        "the project that is open was edited, saved or replaced while the file was still being read, so it was left as it \
         is and nothing was lost. To replace it after all, repeat the request"
    )]
    Overtaken,
    /// 保存していない変更があるのに、捨てると言わずにアプリを終えようとした。何も変えていない。
    #[error(
        "there are unsaved changes, so the app was not quit: save first (`aoto --live save [PATH]`), \
         or quit with --discard to throw them away"
    )]
    UnsavedChanges,
    /// 終える依頼が通ったあとに、何かを変える依頼か、もう 1 度の終了が届いた。何も変えていない。
    #[error("the app is quitting, so nothing was changed: start it again, then repeat this")]
    Quitting,
    /// 別の仕事が進んでいるので、始めなかった。何も変えていない。
    #[error(
        "aoto is already at a job ({}, job {job}){}, and does one such job at a time. Nothing was started. Editing, \
         playing and saving in place go on. Wait for the job, or cancel it (`aoto --live job-cancel`)",
        kind.name(), on_drives(places)
    )]
    JobRunning {
        job: JobId,
        kind: JobKind,
        /// 仕事が読み書きするところ。終わらないのなら、そのドライブが答えないのかもしれない。
        places: Vec<PathBuf>,
    },
    /// 仕事をやめた。参照も書きかけも残っていない。
    #[error("the job was stopped before it changed anything: {why}")]
    Cancelled { why: Stopped },
    /// 進んでいる仕事も、覚えている仕事もない。
    #[error("there is no such job (`aoto --live show` prints the running ones as \"job\", \"scan\", \"read\" and \"export\", and the last three are only cancelled by their id; only the last few finished ones are remembered)")]
    NoSuchJob,
    /// 波形の絵を頼まれたが、その音を読み込んでいない。
    #[error("the sound of asset id:{0} is not loaded, so there is no outline of it: only a sound that a sampler or an audio clip uses is loaded (`aoto --live show` prints its state under \"samples\")")]
    NoOutline(aoto_core::AssetId),
    /// クリップのテンポを尋ねられたが、その音を読み込んでいない。
    #[error("the sound of asset id:{0} is not loaded, so its tempo cannot be found (`aoto --live show` prints its state under \"samples\")")]
    NoSoundToHear(aoto_core::AssetId),
    /// 少しずつ読む音のテンポを聞いているあいだに、読めなくなった。
    #[error("{name} could not be read to the end, so its tempo is not known: {why}")]
    SoundNotHeard { name: String, why: Unloaded },
    /// 表の絵を頼まれたが、その表を読み込んでいない。
    #[error("no wavetable made from asset id:{0} is loaded, so there is no picture of it: only a file that a wavetable instrument plays is loaded, and \"samples\" of show says how far that is (with the form \"table\")")]
    NoTable(aoto_core::AssetId),
    /// 波形の絵を頼まれた範囲が、空か、音の外にある。
    #[error("there is nothing to draw or listen to from frame {start} to {end}: the sound has {frames} frames, and the end must be after the start")]
    NoSuchPart { start: u64, end: u64, frames: usize },
    #[error("an outline has 1 to {most} points, not {points}", most = aoto_ipc::MAX_OUTLINE_POINTS)]
    OutlinePoints { points: u16 },
    /// 仕事を始められなかった・仕事が途中で壊れた (aoto の誤り)。何も変えていない。
    #[error("the job could not be started ({0}). Nothing was changed. Restart the app")]
    NoWorker(String),
    #[error("the job stopped because of a bug in aoto. Nothing was changed")]
    JobBroke,
    /// 録音を頼まれたトラックが、録音待ちではない。
    #[error("track {track} is not armed: arm it first (`track-set-arm {track} true`), so that a recording never lands on a track by accident")]
    NotArmed { track: TrackRef },
    #[error("a recording is already under way (take {take}): stop it first (`aoto --live record-stop`). Nothing was changed")]
    AlreadyRecording { take: String },
    #[error("a performance is being recorded into the song: stop it first (`aoto --live song-record-stop`). Nothing was changed")]
    AlreadyRecordingTheSong,
    /// 録っている演奏は、曲の拍で覚えているので、下の時間を動かせない。
    #[error("a performance is being recorded into the song, so its time cannot be moved now: stop it first (`aoto --live song-record-stop`). Nothing was changed")]
    TimeUnderPerformance,
    /// 曲が、パンチの範囲をもう過ぎていて、戻らない。
    #[error("the song has passed the punch range and does not come back to it: nothing would be recorded. Move the song before its end (`aoto --live transport-seek`), or turn punch off (`aoto --live punch-set-enabled false`). Nothing was changed")]
    PunchIsOver,
    /// 弾いた音を入れる余地が、もうない。
    #[error("there is no room for another note: the clip or the project already holds as many as it can. Nothing was changed")]
    NoRoomForNotes,
    /// 音の録音に、格子を付けた。
    #[error("only played notes can be quantised, and this track records its audio input: leave --quantize out. Nothing was changed")]
    NothingToQuantize,
    #[error("nothing is being recorded")]
    NotRecording,
    /// 終えるよう頼まれた録音は、もう終わっていて、別の録音が進んでいる。
    #[error("take {take} is no longer being recorded. Another recording is under way (take {now}), and it goes on")]
    OtherRecording { take: String, now: String },
    /// 終える・捨てるよう頼まれた演奏は、もう終わっていて、別の演奏を録っている。
    #[error("performance {turn} is no longer being recorded. Another one is under way (performance {now}), and it goes on")]
    OtherPerformance { turn: u32, now: u32 },
    /// 書く先がないので、録音できない・テイクを扱えない。
    #[error("takes are kept in the folder for unsaved work, and it cannot be used ({0})")]
    NoTakes(String),
    #[error(transparent)]
    Take(#[from] TakeError),
    /// そのテイクは、いま書いている・入れている途中。
    #[error("take {take} is still being recorded or put into the project. Nothing was changed")]
    TakeInUse { take: String },
    /// 結果を尋ねられた録音を、知らない。
    #[error("aoto does not know a recording named {take}: it was discarded, or many were made after it, or the app was started again since. `aoto --live take-list` shows what is kept")]
    UnknownTake { take: String },
    #[error("take {take} has no sound in it: it was stopped before anything reached the disk")]
    EmptyTake { take: String },
    #[error("take {take} has no lap {lap}: {}. `aoto --live take-list` shows the laps", laps_known(*laps))]
    NoSuchLap { take: String, lap: u32, laps: u32 },
    /// ライブラリの場所を決められないので、プリセットを扱えない。
    #[error("the library cannot be used: {0}")]
    NoLibrary(String),
    #[error(transparent)]
    Library(LibraryError),
    /// 設定と索引の場所を決められないので、音のフォルダを扱えない。
    #[error("the sound folders cannot be used: {0}")]
    NoSounds(String),
    #[error(transparent)]
    Sounds(SoundError),
    /// 割り当ての場所を決められないので、キーを扱えない。
    #[error("the keys cannot be changed: {0}")]
    NoKeys(String),
    #[error(transparent)]
    Keys(aoto_file::KeyError),
    /// 音のフォルダを見る仕事が、もう進んでいる。何も変えていない。
    #[error(
        "aoto is already going through the sound folders (job {job}), and does that once at a time. Nothing was started. \
         Wait for it, or cancel it (`aoto --live job-cancel {job}`). Everything else goes on beside it"
    )]
    ScanRunning { job: JobId },
    /// 見つけた音を読む仕事に、新しい頼みが代わった。音にも、頼み方にも、悪いところはない。
    #[error(
        "a newer request for a sound took the place of this one. Nothing is wrong with the sound"
    )]
    ReadReplaced,
    /// 切るところを尋ねていたが、ほかの仕事が始まったので、場所を譲った。何も変えていない。
    #[error("another job was started, and a question about where to cut a sound gives way to it. Ask again when that job has ended")]
    QuestionGaveWay,
    /// 見つけた音の読み込みが、止まったまま進まない。何も変えていない。
    #[error(
        "the disk does not answer: aoto has been waiting for it to read a sound, and nothing arrives. \
         Until it answers, no sound can be looked at before it is imported (restarting the app helps too). \
         Everything else goes on"
    )]
    NotAnswering,
    /// 音の索引を読むのが、止まったまま進まない。何も変えていない。
    #[error(
        "the disk does not answer: aoto has been waiting for it to read its own list of the sounds, and nothing arrives. \
         Until it answers, no sound can be searched (restarting the app helps too). Everything else goes on"
    )]
    IndexNotAnswering,
    /// トラックの音を、新しいトラックにできなかった。
    #[error(transparent)]
    Bounce(#[from] BounceError),
    /// クリップを切れなかった。
    #[error(transparent)]
    Slice(#[from] SliceError),
    /// 音から表を切れなかった。
    #[error(transparent)]
    TableCut(#[from] TableCutError),
    /// いくつもの音声ファイルを、まとめて取り込めなかった。
    #[error(transparent)]
    Several(#[from] SeveralError),
    #[error(transparent)]
    MidiFile(#[from] MidiFileError),
    #[error(transparent)]
    MidiExport(#[from] MidiExportError),
    /// クリップの音の一部を聞けなかった。
    #[error(transparent)]
    Hear(#[from] HearError),
    /// 音を書き出せなかった。
    #[error(transparent)]
    Render(#[from] RenderError),
    /// 書き出しが、もう進んでいる。始めていない。
    #[error(
        "aoto is already writing audio (job {job}), and writes one file at a time. Nothing was started. \
         Wait for it, or cancel it (`aoto --live job-cancel {job}`)"
    )]
    ExportRunning { job: JobId },
    /// 探す頼みが、もうたくさん並んでいる。始めていない。
    #[error(
        "{MAX_SEARCHES} searches for sounds are waiting for their answers already. This one was not started. \
         Wait for one of them, and try again"
    )]
    ManySearches,
    /// 同じ場所への前の保存が、まだ済んでいない。始めていない。
    #[error(
        "the previous save to {} (job {job}) has not finished: its drive may not be answering. Nothing was started. \
         Wait for it, cancel it (`aoto --live job-cancel {job}`), or save somewhere else",
        path.display()
    )]
    SaveRunning { job: JobId, path: PathBuf },
    /// 返ってこない保存が、もうたくさん残っている。始めていない。
    #[error(
        "{count} saves are still waiting for a drive that does not answer. Nothing was started. \
         Bring the drive back, or disconnect it, and save again"
    )]
    SavesStuck { count: usize },
    /// 書く先か、開くファイルのディスクが答えない。始めていない。
    #[error(
        "the disk with {} does not answer, so nothing was done. Connect it again, or choose another place",
        path.display()
    )]
    PlaceNotAnswering { path: PathBuf },
    /// 別の場所への保存は書けたが、そのあいだに音が足されていて、それは写していない。文書は、前の場所のまま。
    #[error(
        "{} was written, but a sound was added to the project meanwhile, and it is not beside that file. \
         The project stays where it was: save it there again",
        path.display()
    )]
    SavedWithoutNewSounds { path: PathBuf },
    /// やめると言われたが、仕事はもう確定した。やめたことにはしない。
    #[error(
        "job {job} has already made its change and is about to end, so it was not cancelled. \
         `aoto --live job-status {job}` tells how it ended"
    )]
    TooLateToCancel { job: JobId },
    #[error("the preset {name:?} does not fit there: {why}. Nothing was changed")]
    PresetMisfit { name: String, why: Misfit },
    #[error("a preset holds one device or one rack: give --device or --rack, not both")]
    OnePart,
    /// 終わった仕事が通らなかった理由 (尋ねるたびに、同じものを返す)。
    #[error(transparent)]
    Job(Arc<Error>),
    /// 音声の依頼を、音を鳴らす側が断った (知らないデバイス、受け付けないレート、音声デバイスのない実行先)。
    #[error(transparent)]
    Audio(#[from] AudioRefusal),
}

impl Error {
    /// 理由そのもの (仕事の結果として包まれていれば、中のもの)。
    pub(crate) fn cause(&self) -> &Self {
        match self {
            Self::Job(cause) => cause.cause(),
            other => other,
        }
    }

    /// 依頼の前提 (文書か revision) が、いまと違ったのか。
    #[must_use]
    pub fn is_stale(&self) -> bool {
        matches!(
            self.cause(),
            Self::StaleDocument { .. }
                | Self::Command(CommandError::StaleRevision { .. })
                | Self::Sounds(SoundError::Moved)
        )
    }

    /// ディスクのファイルが、信じていた中身と違ったのか (保存の競合、いまのファイルのものではない記録)。
    #[must_use]
    pub fn is_conflict(&self) -> bool {
        match self.cause() {
            Self::File(FileError::Conflict { .. }) | Self::JournalMismatch { .. } => true,
            Self::File(error @ FileError::Displaced(_)) => error.written().is_none(),
            _ => false,
        }
    }

    /// **依頼は実行された**が、ディスクへの書き出しを確かめられなかったのか (保存の置き換えは済んだ・記録は消えた)。
    /// ほかの失敗と違って、状態は変わっている。同じ依頼を送り直すと、2 度実行することになる。
    #[must_use]
    pub fn is_not_durable(&self) -> bool {
        match self.cause() {
            Self::File(FileError::Recovery(error)) => {
                matches!(error, aoto_file::recovery::JournalError::NotDurable { .. })
            }
            Self::File(error) | Self::Keys(aoto_file::KeyError::File(error)) => {
                error.written().is_some()
            }
            Self::Take(TakeError::Unfinished { .. }) => true,
            Self::Library(error) => error.is_done(),
            Self::MidiExport(error) => error.is_written(),
            _ => false,
        }
    }

    /// 失敗したが、ファイルは置き換わっているなら、そこにある中身。
    pub(crate) fn written(&self) -> Option<aoto_file::Identity> {
        match self.cause() {
            Self::File(error) => error.written(),
            _ => None,
        }
    }

    /// 保存の競合で、そのときディスクにあった版の指紋 (確かめたうえで置き換えるときに、依頼に書くもの)。
    #[must_use]
    pub fn found(&self) -> Option<FileIdentity> {
        let found = match self.cause() {
            Self::File(FileError::Conflict { found, .. }) => *found,
            Self::File(FileError::Displaced(displaced)) => displaced.found,
            _ => None,
        };
        found.map(|found| FileIdentity {
            bytes: found.bytes(),
            sha256: found.sha256(),
        })
    }

    /// ほかの aoto がファイルを書き換えている最中で、待つ時間を過ぎたのか。
    #[must_use]
    pub fn is_locked(&self) -> bool {
        matches!(
            self.cause(),
            Self::File(FileError::Locked { .. })
                | Self::Keys(aoto_file::KeyError::File(FileError::Locked { .. }))
        )
    }
}

/// どの周ならあるか。
fn laps_known(laps: u32) -> String {
    match laps {
        0 => "its laps are not known, because the recording was cut off".to_owned(),
        1 => "it has only one".to_owned(),
        _ => format!("they are numbered 1 to {laps}"),
    }
}

/// 仕事が、どこのドライブを待っているかもしれないか。なければ、何も言わない。
fn on_drives(places: &[PathBuf]) -> String {
    let named: Vec<_> = places.iter().map(|at| at.display().to_string()).collect();
    if named.is_empty() {
        return String::new();
    }
    format!(
        ", which may be waiting for the drive of {}",
        named.join(" or ")
    )
}
