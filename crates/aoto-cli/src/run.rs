//! 読んだ行を実行する。ファイルモードは、ここで終わる。

use crate::args::request;
use crate::error::CliError;
use crate::live::{run_live, show_progress};
use crate::Cli;
use aoto_app::{KeyHome, LibraryHome, SoundHome};
use aoto_core::{Catalog, Command, ProjectView};
use aoto_ipc::{ExportOrder, MidiExportOrder, MidiOrder, Request, SeveralOrder, Shown};
use aoto_ipc::{TableCutOrder, TableSource};
use std::path::{Path, PathBuf};

pub(crate) fn run(cli: &Cli) -> Result<String, CliError> {
    let home = || std::env::var_os("HOME");
    let homes = Homes {
        library: LibraryHome::from_env(std::env::var_os("AOTO_LIBRARY"), home()),
        sounds: SoundHome::from_env(std::env::var_os("AOTO_SOUNDS"), home()),
        keys: KeyHome::from_env(std::env::var_os("AOTO_KEYS"), home()),
    };
    run_in(cli, &aoto_ipc::socket_path(), homes)
}

/// ファイルモードで使う、プロジェクトの外にあるものの場所。
pub(crate) struct Homes {
    pub(crate) library: Result<LibraryHome, String>,
    pub(crate) sounds: Result<SoundHome, String>,
    pub(crate) keys: Result<KeyHome, String>,
}

/// `socket` は、--live のときに起動中のアプリを探す場所。
pub(crate) fn run_in(cli: &Cli, socket: &Path, homes: Homes) -> Result<String, CliError> {
    let request = request(cli, std::io::stdin().lock())?;
    // ファイルモードでは、場所を 1 度だけ決める。読むのも、書くのも、文書の名前も、そこから。
    let file = aoto_app::ProjectFile::at(&cli.project)
        .with_library(homes.library)
        .with_sounds(homes.sounds)
        .with_keys(homes.keys);
    let shown = if cli.live {
        let answer = run_live(socket, &absolute_paths(request)?, &mut show_progress)?;
        if let Some(audio) = answer.audio {
            // 受け付けられたのに開けなかった設定は、成功として返さない (設定は変わっていない)。
            if audio.outcome == Some(aoto_ipc::AudioOutcome::Reverted) {
                return Err(CliError::AudioReverted(audio));
            }
            return Ok(serde_json::to_string_pretty(&audio)?);
        }
        Shown::from(answer)
    } else {
        let answer = run_file(&file, &request)?;
        let files = aoto_ipc::AssetAnswer::from(&answer);
        Shown {
            playhead: aoto_ipc::Playhead::of(&answer.project, &answer.runtime, None),
            reductions: Vec::new(),
            long_sounds: aoto_ipc::LongSounds::default(),
            aftermath: answer.aftermath,
            view: ProjectView {
                revision: answer.revision,
                project: answer.project.into_project(),
                runtime: answer.runtime,
                parameters: Catalog,
                mix_parameters: aoto_core::MixCatalog,
                clip_parameters: aoto_core::ClipCatalog,
            },
            document: file.document(),
            open: None,
            sequence: None,
            recovery: Vec::new(),
            recovery_bytes: 0,
            protection: None,
            recovered: None,
            not_reopened: None,
            job: None,
            files,
        }
    };
    if let Some(report) = &shown.files.keys {
        return Ok(serde_json::to_string_pretty(report)?);
    }
    if let Some(report) = &shown.files.exported {
        return Ok(serde_json::to_string_pretty(report)?);
    }
    Ok(serde_json::to_string_pretty(&Answered::of(shown))?)
}

/// コマンドと `show` の結果。
#[derive(serde::Serialize)]
pub(crate) struct Answered {
    #[serde(flatten)]
    pub(crate) shown: Shown,
    /// 音が鳴りきる前に、頭へ戻るオーディオクリップ。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) cut_clips: Vec<aoto_core::CutClip>,
    /// 鳴らすことになっているクリップのエンベロープか、曲の線が動かす値と、いま鳴っている値と、そのあいだ聞こえない、つまみの値。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) driven: Vec<Driven>,
}

/// 線が動かしている値 1 つ。
#[derive(serde::Serialize)]
pub(crate) struct Driven {
    #[serde(flatten)]
    own: aoto_core::DrivenValue,
    /// いま鳴っている値。画面のつまみが見せるもの ([`aoto_ipc::MovingChange`]) と同じ。どこが鳴っているか分からなければ (ファイル、
    /// 音声がまだ 1 度も鳴っていない、位置の変更を待っている)、項目ごと出ない。
    #[serde(skip_serializing_if = "Option::is_none")]
    heard: Option<aoto_core::ParamValue>,
}

impl Answered {
    pub(crate) fn of(shown: Shown) -> Self {
        let cut_clips = aoto_core::cut_clips(&shown.view.project);
        let playhead = &shown.playhead;
        let driven = aoto_core::driven_values(
            &shown.view.project,
            playhead.sounding(&shown.view.project),
            |track| playhead.is_on_the_song(track),
            &playhead.overrides,
        );
        let moving = playhead.moving(&shown.view.project);
        let heard = |own: &aoto_core::DrivenValue| (moving.as_ref())?(own.track, own.target);
        let driven = driven.into_iter().map(|own| Driven {
            heard: heard(&own),
            own,
        });
        let driven = driven.collect();
        drop(moving);
        Self {
            shown,
            cut_clips,
            driven,
        }
    }
}

/// プロジェクトファイルに対して実行する。
pub(crate) fn run_file(
    file: &aoto_app::ProjectFile,
    request: &Request,
) -> Result<aoto_ipc::View, CliError> {
    file.answer(request)
        .map_err(|error| match (error, request) {
            (aoto_app::Error::PlaybackNeedsApp, Request::Touch { .. }) => {
                CliError::PlaybackNeedsLive {
                    name: "touch".to_owned(),
                }
            }
            (aoto_app::Error::PlaybackNeedsApp, Request::Dispatch { command, .. }) => {
                CliError::PlaybackNeedsLive {
                    name: subcommand_name(command),
                }
            }
            (aoto_app::Error::DocumentNeedsApp, _) => CliError::NeedsLive,
            (aoto_app::Error::Audio(_), _) => CliError::AudioNeedsLive,
            (error, _) => CliError::OnFile(error),
        })
}

/// コマンドのサブコマンド名 (`clip-launch` など)。
pub(crate) fn subcommand_name(command: &Command) -> String {
    serde_json::to_value(command)
        .ok()
        .and_then(|json| Some(json.get("type")?.as_str()?.replace('_', "-")))
        .unwrap_or_default()
}

/// アプリは別の場所で動いているので、相対パスはここ (CLI を実行した場所) を基準に直して渡す。
pub(crate) fn absolute(path: &Path) -> Result<PathBuf, CliError> {
    std::path::absolute(path).map_err(CliError::io(path))
}

/// 表に切る音の場所を、起動中のアプリに送る形にする。
fn absolute_source(source: TableSource) -> Result<TableSource, CliError> {
    Ok(match source {
        TableSource::File { path, seen } => TableSource::File {
            path: absolute(&path)?,
            seen,
        },
        asset @ TableSource::Asset { .. } => asset,
    })
}

/// 起動中のアプリに送る形にする。
pub(crate) fn absolute_paths(request: Request) -> Result<Request, CliError> {
    Ok(match request {
        Request::Open { path, expected } => Request::Open {
            path: absolute(&path)?,
            expected,
        },
        Request::Save {
            path,
            overwrite,
            expected,
        } => Request::Save {
            path: path.as_deref().map(absolute).transpose()?,
            overwrite,
            expected,
        },
        Request::AssetImport {
            path,
            into,
            seen,
            expected,
        } => Request::AssetImport {
            path: absolute(&path)?,
            into,
            seen,
            expected,
        },
        Request::TableCut { order, expected } => Request::TableCut {
            order: TableCutOrder {
                source: absolute_source(order.source)?,
                ..order
            },
            expected,
        },
        Request::Export { order } => Request::Export {
            order: ExportOrder {
                out: absolute(&order.out)?,
                ..order
            },
        },
        Request::AssetCollect { folder, expected } => Request::AssetCollect {
            folder: absolute(&folder)?,
            expected,
        },
        Request::AssetLocate {
            asset,
            path,
            replace,
            expected,
        } => Request::AssetLocate {
            asset,
            path: absolute(&path)?,
            replace,
            expected,
        },
        Request::SoundPlay { path, seen, over } => Request::SoundPlay {
            path: absolute(&path)?,
            seen,
            over,
        },
        Request::MidiRead { path } => Request::MidiRead {
            path: absolute(&path)?,
        },
        Request::MidiExport { order } => Request::MidiExport {
            order: MidiExportOrder {
                out: absolute(&order.out)?,
                ..order
            },
        },
        Request::AssetsImport { order, expected } => {
            let files = order.files.iter().map(|path| absolute(path));
            Request::AssetsImport {
                order: SeveralOrder {
                    files: files.collect::<Result<_, _>>()?,
                    ..order
                },
                expected,
            }
        }
        Request::MidiImport { order, expected } => Request::MidiImport {
            order: MidiOrder {
                path: absolute(&order.path)?,
                ..order
            },
            expected,
        },
        Request::Show
        | Request::JobStatus { .. }
        | Request::JobCancel { .. }
        | Request::AssetVerify
        | Request::Bounce { .. }
        | Request::ClipSlice { .. }
        | Request::AssetUnused
        | Request::SampleOutline { .. }
        | Request::TableOutline { .. }
        | Request::ClipDetail { .. }
        | Request::ClipTempo { .. }
        | Request::LineDetail { .. }
        | Request::AssetPurge { .. }
        | Request::AssetRestore { .. }
        | Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::Touch { .. }
        | Request::New { .. }
        | Request::Quit { .. }
        | Request::Recover { .. }
        | Request::RecoveryDiscard { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::Meters
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. }
        | Request::MidiStatus
        | Request::MidiSet { .. }
        | Request::MidiSend { .. }
        | Request::MidiLearn { .. }
        | Request::PadPlay { .. }
        | Request::ClipHear { .. }
        | Request::MonitorListen { .. }
        | Request::RecordStart { .. }
        | Request::RecordStop { .. }
        | Request::SongRecordStart { .. }
        | Request::SongRecordStop { .. }
        | Request::SongRecordCancel { .. }
        | Request::TakeStatus { .. }
        | Request::TakeList
        | Request::TakeRecover { .. }
        | Request::TakeDiscard { .. }
        | Request::PresetSave { .. }
        | Request::PresetList
        | Request::PresetLoad { .. }
        | Request::PresetRename { .. }
        | Request::PresetDelete { .. }
        | Request::LibrarySet { .. }
        | Request::Keys
        | Request::KeysSet { .. }
        | Request::KeysReset { .. }
        | Request::SoundFolders
        | Request::SoundFolderAdd { .. }
        | Request::SoundFolderRemove { .. }
        | Request::SoundScan { .. }
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. }
        | Request::SoundTempo { .. }
        | Request::SoundStop
        | Request::MeterReset
        | Request::SoundPlaySet { .. } => request,
    })
}
