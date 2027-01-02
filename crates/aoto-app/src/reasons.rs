//! 断ったエラーから、画面が日本語で言うためのデータ ([`AppReason`]) を選ぶ。
//!
//! エラーの enum は、どれも `_` を使わずに並べる (clippy が見る): 種類を足すと、画面で言うものか、そうでないかを選ぶまで、コンパイルが通らない。
//! 言わない (`None`) のは、
//!
//! - ほかの形で届くもの (コマンドの理由、`FailureKind` に自分の種類があるもの)、
//! - 画面からは起こせないもの (画面が先に止めるか、その選び方がない)、
//! - 運が悪いときだけのもの (ディスクが壊れた、同時に別の aoto が触った、aoto の誤り)。英語の文が、そのまま出る。

// 種類を「それ以外」にまとめると、足した種類が、選ばれないまま英語の文になる。
#![deny(clippy::wildcard_enum_match_arm)]

use std::path::Path;

use aoto_file::presets::PresetError;
use aoto_file::recovery::JournalError;
use aoto_file::sounds::SoundError;
use aoto_file::takes::TakeError;
use aoto_file::ExportError;
use aoto_file::{AssetError, FileError, FormatError, LibraryError};
use aoto_ipc::{AppReason, DiskRefusal, PresetPlace, StopReason};

use crate::bounces::BounceError;
use crate::exports::RenderError;
use crate::midi_export::MidiExportError;
use crate::midi_files::MidiFileError;
use crate::presets::Misfit;
use crate::samples::status_of;
use crate::slices::SliceError;
use crate::table_cuts::TableCutError;
use crate::{Error, Stopped};

fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn disk(path: &Path, source: &std::io::Error) -> AppReason {
    AppReason::Disk {
        path: shown(path),
        why: DiskRefusal::from(source),
    }
}

/// 画面が言う理由。言わないものなら `None`。
pub(crate) fn of(error: &Error) -> Option<AppReason> {
    match error {
        Error::File(error) => file(error),
        Error::Take(error) => take(error),
        Error::Library(error) => library(error),
        Error::Sounds(error) => sounds(error),
        Error::Keys(error) => crate::keys::reason(error, file),
        Error::Bounce(error) => bounce(error),
        Error::Slice(error) => slice(error),
        Error::TableCut(error) => table_cut(error),
        Error::MidiFile(error) => midi_file(error),
        Error::MidiExport(error) => midi_export(error),
        Error::Render(error) => render(error),
        Error::PresetMisfit { name, why } => Some(AppReason::PresetMisfit {
            name: name.clone(),
            why: place(why)?,
        }),
        Error::SoundNotHeard { name, why } => Some(AppReason::SoundNotHeard {
            name: name.clone(),
            why: status_of(*why),
        }),
        Error::SaveRunning { path, .. } => Some(AppReason::SaveRunning { path: shown(path) }),
        Error::SavesStuck { count } => Some(AppReason::SavesStuck { count: *count }),
        Error::PlaceNotAnswering { path } => Some(AppReason::PlaceNotAnswering {
            path: path.to_string_lossy().into_owned(),
        }),
        Error::SavedWithoutNewSounds { path } => {
            Some(AppReason::SavedWithoutNewSounds { path: shown(path) })
        }
        Error::ProjectNotRead { path, why, .. } => Some(AppReason::ProjectNotRead {
            path: shown(path),
            why: *why,
        }),
        Error::Silenced => Some(AppReason::Silenced),
        Error::SettingOvertaken => Some(AppReason::SettingOvertaken),
        Error::Overtaken => Some(AppReason::Overtaken),
        Error::PunchIsOver => Some(AppReason::PunchIsOver),
        Error::EmptyTake { .. } => Some(AppReason::EmptyTake),
        Error::NoSuchLap { lap, laps, .. } => Some(AppReason::NoSuchLap {
            lap: *lap,
            laps: *laps,
        }),
        Error::NoRoomForNotes => Some(AppReason::NoRoomForNotes),
        Error::JobRunning { kind, places, .. } => Some(AppReason::JobRunning {
            kind: *kind,
            places: places.iter().map(|path| shown(path)).collect(),
        }),
        Error::Cancelled { why } => stopped(*why),
        Error::Job(error) => of(error),
        // ほかの形で届く。
        Error::Command(_)
        | Error::Audio(_)
        | Error::JournalMismatch { .. }
        | Error::StaleDocument { .. }
        | Error::UnsavedChanges
        | Error::Quitting
        | Error::ScanRunning { .. }
        | Error::ExportRunning { .. }
        | Error::ManySearches
        | Error::ReadReplaced
        | Error::QuestionGaveWay
        | Error::NotAnswering
        | Error::IndexNotAnswering
        | Error::NoSuchJob
        | Error::NotArmed { .. }
        | Error::AlreadyRecording { .. }
        | Error::AlreadyRecordingTheSong
        | Error::TimeUnderPerformance
        | Error::NotRecording
        | Error::OtherRecording { .. }
        | Error::OtherPerformance { .. }
        | Error::TakeInUse { .. }
        | Error::UnknownTake { .. }
        // 画面からは起こせない。
        | Error::PlaybackNeedsApp
        | Error::NothingToQuantize
        | Error::DocumentNeedsApp
        | Error::InvalidIdentity(_)
        | Error::NoOutline(_)
        | Error::NoTable(_)
        | Error::NoSoundToHear(_)
        | Error::NoSuchPart { .. }
        | Error::OutlinePoints { .. }
        | Error::OnePart
        | Error::Several(_)
        | Error::Hear(_)
        // 運が悪いときだけ。
        | Error::NoSuchJournal { .. }
        | Error::NotJournalled { .. }
        | Error::NoWorker(_)
        | Error::JobBroke
        | Error::NoTakes(_)
        | Error::NoLibrary(_)
        | Error::NoSounds(_)
        | Error::NoKeys(_)
        | Error::TooLateToCancel { .. } => None,
    }
}

fn file(error: &FileError) -> Option<AppReason> {
    match error {
        FileError::Io { path, source } | FileError::Recovery(JournalError::Io { path, source }) => {
            Some(disk(path, source))
        }
        FileError::Format { path, source } => Some(match source {
            FormatError::Newer { .. } => AppReason::NewerProject { path: shown(path) },
            FormatError::Json(_)
            | FormatError::NotAnObject
            | FormatError::WrongFormat { .. }
            | FormatError::BadVersion { .. }
            | FormatError::NoPayload
            | FormatError::Shape(_)
            | FormatError::UnknownField { .. }
            | FormatError::MissingField { .. }
            | FormatError::OldShape { .. }
            | FormatError::OldInvalid { .. } => AppReason::NotAProject { path: shown(path) },
        }),
        FileError::Invalid { path, .. } => Some(AppReason::NotAProject { path: shown(path) }),
        FileError::Managed { path } => Some(AppReason::ManagedPlace { path: shown(path) }),
        FileError::Foreign { path, .. } => Some(AppReason::ForeignFile { path: shown(path) }),
        FileError::Asset(error) => asset(error),
        FileError::Conflict { .. }
        | FileError::Locked { .. }
        | FileError::NotDurable { .. }
        | FileError::Displaced(_)
        | FileError::NotAFileName { .. }
        | FileError::NoFileYet
        | FileError::Encode(_)
        | FileError::Recovery(
            JournalError::Damaged { .. }
            | JournalError::TooLarge { .. }
            | JournalError::NotDurable { .. }
            | JournalError::Replay { .. }
            | JournalError::Encode(_),
        ) => None,
    }
}

fn asset(error: &AssetError) -> Option<AppReason> {
    Some(match error {
        AssetError::NotAFile { path } => AppReason::NotAFile { path: shown(path) },
        AssetError::Unsupported { path } => AppReason::UnsupportedSound { path: shown(path) },
        AssetError::Broken { path } => AppReason::BrokenSound { path: shown(path) },
        AssetError::OutOfRange { path, .. } => AppReason::SoundOutOfRange { path: shown(path) },
        AssetError::TooLarge { path, .. } => AppReason::LargeFile {
            path: shown(path),
            most: aoto_core::MAX_ASSET_BYTES,
        },
        AssetError::OverLimit { path, most, .. } => AppReason::LargeFile {
            path: shown(path),
            most: *most,
        },
        AssetError::Several { of, refused } => AppReason::SeveralRefused {
            of: *of,
            refused: refused.len(),
            first: refused.first().and_then(file).map(Box::new),
        },
        // 自分の種類がある。
        AssetError::SoundGone { .. }
        | AssetError::SoundChanged { .. }
        | AssetError::SoundNotDownloaded { .. }
        // 運が悪いときだけ。
        | AssetError::SourceChanged { .. }
        | AssetError::Different { .. }
        | AssetError::NoFolder
        | AssetError::NotPurged { .. }
        | AssetError::DestinationChanged { .. }
        | AssetError::FolderChanged { .. }
        | AssetError::MoreAssets
        | AssetError::NoSound { .. }
        | AssetError::NoQuarantine { .. } => return None,
    })
}

fn take(error: &TakeError) -> Option<AppReason> {
    match error {
        TakeError::Io { path, source } => Some(disk(path, source)),
        TakeError::AlreadyPublished { .. } => Some(AppReason::TakePlaced),
        TakeError::NoSuchTake { .. }
        | TakeError::Busy { .. }
        | TakeError::Damaged { .. }
        | TakeError::Abandoned { .. }
        | TakeError::Foreign { .. }
        | TakeError::Unfinished { .. } => None,
    }
}

fn library(error: &LibraryError) -> Option<AppReason> {
    Some(match error {
        LibraryError::BadName { .. } => AppReason::BadPresetName,
        LibraryError::NoSuchPreset { name } => AppReason::NoSuchPreset { name: name.clone() },
        LibraryError::Taken { found, .. } => AppReason::PresetTaken {
            name: found.clone(),
        },
        LibraryError::NotAsSeen { name } => AppReason::PresetNotAsSeen { name: name.clone() },
        LibraryError::Unusable { name, source } => match source {
            PresetError::Newer(_) => AppReason::NewerPreset { name: name.clone() },
            PresetError::Broken(_)
            | PresetError::Value(_)
            | PresetError::Lfo(_)
            | PresetError::Rack(_)
            | PresetError::Pads(_) => AppReason::BrokenPreset { name: name.clone() },
        },
        LibraryError::PadSound { pads, .. } => AppReason::PadSound { pads: pads.clone() },
        LibraryError::NotAFolder { path } => AppReason::NotAFolder { path: shown(path) },
        LibraryError::File(error) => return file(error),
        LibraryError::Factory { .. }
        | LibraryError::SameName { .. }
        | LibraryError::NotFlushed { .. }
        | LibraryError::Forced
        | LibraryError::Setting { .. }
        | LibraryError::Cancelled => return None,
    })
}

fn sounds(error: &SoundError) -> Option<AppReason> {
    Some(match error {
        SoundError::NotAFolder { path, .. } => AppReason::NotAFolder { path: shown(path) },
        SoundError::Listed { path } => AppReason::FolderListed { path: shown(path) },
        SoundError::Nested { path, other } => AppReason::FolderNested {
            path: shown(path),
            other: shown(other),
        },
        SoundError::TooMany => AppReason::TooManyFolders {
            most: aoto_file::sounds::MAX_FOLDERS,
        },
        SoundError::OwnPlace { folder, .. } => AppReason::OwnPlace {
            folder: shown(folder),
        },
        SoundError::File(error) => return file(error),
        SoundError::Setting { .. }
        | SoundError::NotListed { .. }
        | SoundError::BadSearch(_)
        | SoundError::NotOurs { .. }
        | SoundError::Overtaken
        | SoundError::Moved
        | SoundError::Cancelled => return None,
    })
}

fn bounce(error: &BounceError) -> Option<AppReason> {
    Some(match error {
        BounceError::NoScene => AppReason::NoScene,
        // 数でないものは、JSON で行って戻れない。
        BounceError::TooLong { turns, beats } if beats.is_finite() => AppReason::LongBounce {
            turns: *turns,
            beats: *beats,
        },
        BounceError::LongLine { points } => AppReason::LongLine { points: *points },
        BounceError::IsKey { .. } => AppReason::IsKey,
        BounceError::Unready { names } => AppReason::UnreadSounds {
            names: names.clone(),
        },
        BounceError::Silent => AppReason::SilentBounce,
        BounceError::NoMemory => AppReason::NoMemory,
        BounceError::TooLong { .. }
        | BounceError::NoClips { .. }
        | BounceError::EmptySong
        | BounceError::Turns { .. }
        | BounceError::SampleRate => return None,
    })
}

fn slice(error: &SliceError) -> Option<AppReason> {
    Some(match error {
        SliceError::NoHits => AppReason::NoHits,
        SliceError::Fades { param, .. } => AppReason::FadesInTheWay { param: *param },
        SliceError::TooManyNotes => AppReason::ShortLoop,
        SliceError::Inexact { .. } => AppReason::LongSound,
        SliceError::NotLoaded => AppReason::NotLoaded,
        SliceError::Streamed => AppReason::StreamedSound,
        SliceError::NoSound
        | SliceError::Silent
        | SliceError::TooMany { .. }
        | SliceError::OneHit
        | SliceError::NoHitsInFile
        | SliceError::TooManyInFile { .. }
        | SliceError::NoFrames
        | SliceError::Grid { .. }
        | SliceError::Outside { .. } => return None,
    })
}

fn table_cut(error: &TableCutError) -> Option<AppReason> {
    Some(match error {
        TableCutError::Silent => AppReason::SilentCut,
        TableCutError::Short { frames, needed } => AppReason::ShortCut {
            frames: *frames,
            needed: *needed,
        },
        TableCutError::Unready { name } => AppReason::UnreadSounds {
            names: name.clone(),
        },
        TableCutError::NoMemory => AppReason::NoMemory,
        TableCutError::Waves { .. } | TableCutError::Length { .. } | TableCutError::Fade { .. } => {
            return None
        }
    })
}

pub(crate) fn midi_file(error: &MidiFileError) -> Option<AppReason> {
    match error {
        MidiFileError::Unreadable { path, source } => match source {
            aoto_midifile::Error::Io(source) => Some(disk(path, source)),
            aoto_midifile::Error::Unsupported
            | aoto_midifile::Error::Invalid
            | aoto_midifile::Error::Truncated
            | aoto_midifile::Error::TooLarge => {
                Some(AppReason::UnreadableMidi { path: shown(path) })
            }
        },
        MidiFileError::TooManyNotes { found } => {
            Some(AppReason::TooManyMidiNotes { found: *found })
        }
        MidiFileError::TempoOutside { beat, bpm, count } => Some(AppReason::MidiTempoOutside {
            beat: *beat,
            bpm: *bpm,
            count: *count,
        }),
        MidiFileError::TooManyTempos { found, others } => Some(AppReason::TooManyMidiTempos {
            found: *found,
            others: *others,
        }),
        MidiFileError::LongTempos => Some(AppReason::LongMidiTempos),
        MidiFileError::NoSuchTrack { .. } | MidiFileError::NoNotes { .. } => None,
    }
}

fn midi_export(error: &MidiExportError) -> Option<AppReason> {
    match error {
        MidiExportError::Nothing => Some(AppReason::NoNoteToWrite),
        MidiExportError::TooMany => Some(AppReason::LongMidi),
        MidiExportError::LongRest => Some(AppReason::LongRest),
        MidiExportError::Io { path, source } => Some(disk(path, source)),
        MidiExportError::File(error) => export(error),
        MidiExportError::NoNotes | MidiExportError::Unwritable(_) => None,
    }
}

fn render(error: &RenderError) -> Option<AppReason> {
    match error {
        RenderError::EmptyRange { .. } => Some(AppReason::EmptyRange),
        RenderError::TooLong { seconds, most } if seconds.is_finite() => {
            Some(AppReason::LongExport {
                seconds: *seconds,
                most: *most,
            })
        }
        RenderError::StemsNeedFolder { .. } => Some(AppReason::StemsNeedFolder),
        RenderError::File(error) => export(error),
        RenderError::SoundNotRead { name, why } => Some(AppReason::SoundNotRead {
            name: name.clone(),
            why: status_of(*why),
        }),
        RenderError::TooLong { .. }
        | RenderError::SoundLate { .. }
        | RenderError::Position(_)
        | RenderError::Length
        | RenderError::Tail
        | RenderError::EmptySong
        | RenderError::NothingLaunched
        | RenderError::Peak
        | RenderError::Lufs
        | RenderError::TruePeak
        | RenderError::FloatDither
        | RenderError::SampleRate
        | RenderError::Wav(_) => None,
    }
}

fn export(error: &ExportError) -> Option<AppReason> {
    Some(match error {
        ExportError::File(error) => return file(error),
        ExportError::OverProject { .. } => AppReason::OverProject,
        ExportError::Busy { path } => AppReason::FileBusy { path: shown(path) },
        ExportError::Changed { path } => AppReason::ChangedMeanwhile { path: shown(path) },
        ExportError::NoRoom { needed, free, .. } => AppReason::NoRoom {
            needed: *needed,
            free: *free,
        },
        ExportError::Exists { path } => AppReason::FolderExists { path: shown(path) },
        ExportError::NotDurable { .. } | ExportError::Cancelled => return None,
    })
}

fn place(why: &Misfit) -> Option<PresetPlace> {
    Some(match why {
        Misfit::NoInstrumentHere => PresetPlace::NoInstrumentHere,
        Misfit::NeedsInstrument => PresetPlace::NeedsInstrument,
        Misfit::InstrumentIsFixed => PresetPlace::InstrumentIsFixed,
        Misfit::OtherPart => PresetPlace::OtherPart,
        Misfit::WholeRack => PresetPlace::WholeRack,
        Misfit::NotARack => PresetPlace::NotARack,
        // コマンドの理由として届く (`answers.rs`)。
        Misfit::Refused(_)
        // 画面からは起こせない。
        | Misfit::WholeChain
        | Misfit::TwoPlaces => return None,
    })
}

fn stopped(why: Stopped) -> Option<AppReason> {
    let why = match why {
        Stopped::Asked => return None,
        Stopped::Replaced => StopReason::ProjectReplaced,
        Stopped::Moved => StopReason::ProjectMoved,
        Stopped::Edited => StopReason::ProjectEdited,
        Stopped::Retargeted => StopReason::AssetChanged,
        Stopped::SlotLost => StopReason::SlotLost,
        Stopped::TrackLost => StopReason::TrackLost,
        Stopped::SamplerChanged => StopReason::SamplerChanged,
        Stopped::SourceEdited => StopReason::SourceEdited,
        Stopped::SceneLost => StopReason::SceneLost,
        Stopped::PadLost => StopReason::PadLost,
        Stopped::PadTaken => StopReason::PadTaken,
        Stopped::TracksFull => StopReason::TracksFull,
        Stopped::ChainChanged => StopReason::ChainChanged,
        Stopped::Quitting => StopReason::Quitting,
    };
    Some(AppReason::Stopped { why })
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::*;

    fn refused(kind: io::ErrorKind) -> FileError {
        FileError::Io {
            path: PathBuf::from("/s/a.wav"),
            source: io::Error::from(kind),
        }
    }

    fn on_disk(why: DiskRefusal) -> AppReason {
        AppReason::Disk {
            path: "/s/a.wav".to_owned(),
            why,
        }
    }

    #[test]
    fn what_the_disk_refused_is_told_apart_without_reading_a_sentence() {
        let kinds = [
            (io::ErrorKind::PermissionDenied, DiskRefusal::Forbidden),
            (io::ErrorKind::StorageFull, DiskRefusal::Full),
            (io::ErrorKind::NotFound, DiskRefusal::Gone),
            (io::ErrorKind::ReadOnlyFilesystem, DiskRefusal::ReadOnly),
            (io::ErrorKind::Interrupted, DiskRefusal::Other),
        ];
        for (kind, why) in kinds {
            assert_eq!(
                of(&Error::File(refused(kind))),
                Some(on_disk(why)),
                "{kind:?}"
            );
        }
        // `ErrorKind` は同じでも、することが違う: アクセス権 (13) と、プライバシーの設定やロック (1)。
        let codes = [(13, DiskRefusal::Forbidden), (1, DiskRefusal::NotAllowed)];
        for (code, why) in codes {
            let source = io::Error::from_raw_os_error(code);
            assert_eq!(DiskRefusal::from(&source), why, "{code}");
        }
    }

    #[test]
    fn a_reason_arrives_from_inside_the_errors_around_it() {
        let gone = || refused(io::ErrorKind::NotFound);
        let export = RenderError::File(ExportError::File(gone()));
        for error in [
            Error::Job(Arc::new(Error::File(gone()))),
            Error::Render(export),
            Error::Library(LibraryError::File(gone())),
            Error::MidiFile(MidiFileError::Unreadable {
                path: PathBuf::from("/s/a.wav"),
                source: io::Error::from(io::ErrorKind::NotFound).into(),
            }),
        ] {
            assert_eq!(of(&error), Some(on_disk(DiskRefusal::Gone)), "{error}");
        }
        let several = FileError::Asset(AssetError::Several {
            of: 3,
            refused: vec![gone()],
        });
        let first = Some(Box::new(on_disk(DiskRefusal::Gone)));
        assert_eq!(
            of(&Error::File(several)),
            Some(AppReason::SeveralRefused {
                of: 3,
                refused: 1,
                first
            })
        );
    }
}
