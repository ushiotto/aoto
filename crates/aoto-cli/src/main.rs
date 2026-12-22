//! `aoto` CLI。サブコマンドは `aoto_core::Command` そのもの (flatten) なので、
//! コアにコマンドを足せば CLI にも必ず現れる。出力は常に JSON。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aoto_core::{Command, Project};
use aoto_engine::{analyze, render_offline, Stats};
use aoto_ipc::{Request, Response};
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "aoto", version, about = "aoto DAW command line")]
struct Cli {
    /// プロジェクトファイル (なければ空のプロジェクトとして作成)
    #[arg(long, global = true, default_value = "project.aoto")]
    project: PathBuf,
    /// プロジェクトファイルではなく、起動中の aoto アプリに対して実行する
    #[arg(long, global = true, conflicts_with = "project")]
    live: bool,
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, PartialEq, Subcommand)]
enum Action {
    /// 現在のプロジェクトを JSON で表示する (状態は変えない)
    Show,
    /// 再生中のクリップを先頭から WAV (32-bit float ステレオ) に書き出し、音量の要約を JSON で返す
    Render {
        /// 出力先の .wav
        out: PathBuf,
        /// 書き出す長さ (4/4 の小節数)
        #[arg(long, default_value_t = 4.0)]
        bars: f64,
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
    },
    /// (--live のみ) 起動中のアプリを空のプロジェクトにする。保存していない変更は捨てる
    New,
    /// (--live のみ) 起動中のアプリでプロジェクトファイルを開く。保存していない変更は捨てる
    Open {
        /// 開く .aoto
        path: PathBuf,
    },
    /// (--live のみ) 起動中のアプリのプロジェクトを保存する
    Save {
        /// 保存先の .aoto。省略すると、いま開いているファイルに上書きする
        path: Option<PathBuf>,
    },
    #[command(flatten)]
    Command(Command),
}

const MAX_RENDER_SECONDS: f64 = 600.0;

fn render(project: &Project, out: &Path, bars: f64, sample_rate: u32) -> Result<Stats, String> {
    let seconds = bars * 4.0 * 60.0 / project.tempo;
    if !seconds.is_finite() || seconds <= 0.0 || seconds > MAX_RENDER_SECONDS {
        return Err(format!(
            "render length must be above 0 and at most {MAX_RENDER_SECONDS} seconds"
        ));
    }
    if !(8_000..=192_000).contains(&sample_rate) {
        return Err("sample rate must be between 8000 and 192000".to_owned());
    }
    let frames = (seconds * f64::from(sample_rate)).round() as usize;
    let samples = render_offline(project, sample_rate, frames);
    std::fs::write(out, wav_bytes(&samples, sample_rate))
        .map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(analyze(&samples, sample_rate))
}

/// 32-bit float ステレオの WAV。0 dBFS を超えた値もそのまま残る。
fn wav_bytes(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 4) as u32;
    let mut b = Vec::with_capacity(44 + samples.len() * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    b.extend_from_slice(&2u16.to_le_bytes()); // channels
    b.extend_from_slice(&sample_rate.to_le_bytes());
    b.extend_from_slice(&(sample_rate * 8).to_le_bytes()); // bytes per second
    b.extend_from_slice(&8u16.to_le_bytes()); // bytes per frame
    b.extend_from_slice(&32u16.to_le_bytes()); // bits per sample
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

fn run(cli: &Cli) -> Result<String, String> {
    let project = if cli.live {
        run_live(&cli.action)?
    } else {
        run_file(&cli.project, &cli.action)?
    };
    if let Action::Render {
        out,
        bars,
        sample_rate,
    } = &cli.action
    {
        let stats = render(&project, out, *bars, *sample_rate)?;
        return serde_json::to_string_pretty(&stats).map_err(|e| e.to_string());
    }
    serde_json::to_string_pretty(&project).map_err(|e| e.to_string())
}

/// プロジェクトファイルに対して実行する。
fn run_file(path: &Path, action: &Action) -> Result<Project, String> {
    if matches!(
        action,
        Action::New | Action::Open { .. } | Action::Save { .. }
    ) {
        return Err(
            "new / open / save act on the running app: add --live (without it, every command already reads and writes --project)"
                .to_owned(),
        );
    }
    let mut session = aoto_file::load_or_default(path)?;
    if let Action::Command(command) = action {
        session.dispatch(command).map_err(|e| e.to_string())?;
        aoto_file::save(path, &session)?;
    }
    Ok(session.project)
}

/// アプリは別の場所で動いているので、相対パスはここ (CLI を実行した場所) を基準に直して渡す。
fn absolute(path: &Path) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// 起動中のアプリに対して実行する。画面と音にそのまま反映される。
fn run_live(action: &Action) -> Result<Project, String> {
    let request = match action {
        Action::Command(command) => Request::Dispatch {
            command: command.clone(),
        },
        Action::Show | Action::Render { .. } => Request::Show,
        Action::New => Request::New,
        Action::Open { path } => Request::Open {
            path: absolute(path)?,
        },
        Action::Save { path } => Request::Save {
            path: path.as_deref().map(absolute).transpose()?,
        },
    };
    let path = aoto_ipc::socket_path();
    match aoto_ipc::send(&path, &request) {
        Ok(Response::Ok(project)) => Ok(project),
        Ok(Response::Error(message)) => Err(message),
        Err(e) => Err(format!(
            "cannot reach the running aoto app at {}: {e}",
            path.display()
        )),
    }
}

fn main() -> ExitCode {
    match run(&Cli::parse()) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{}", serde_json::json!({ "error": message }));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Action {
        Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
            .expect("parse")
            .action
    }

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn subcommands_map_to_core_commands() {
        assert_eq!(
            parse(&["clip-launch", "2", "3"]),
            Action::Command(Command::ClipLaunch { track: 2, scene: 3 })
        );
        assert_eq!(
            parse(&["track-set-gain", "1", "-6.5"]),
            Action::Command(Command::TrackSetGain { track: 1, db: -6.5 })
        );
        assert_eq!(
            parse(&["track-set-instrument", "2", "kick"]),
            Action::Command(Command::TrackSetInstrument {
                track: 2,
                instrument: aoto_core::Instrument::Kick
            })
        );
        assert_eq!(
            parse(&["track-set-filter", "1", "highpass"]),
            Action::Command(Command::TrackSetFilter {
                track: 1,
                filter: aoto_core::Filter::Highpass
            })
        );
        assert_eq!(parse(&["undo"]), Action::Command(Command::Undo));
    }

    #[test]
    fn file_actions_need_the_running_app() {
        assert_eq!(parse(&["save"]), Action::Save { path: None });
        assert_eq!(
            parse(&["open", "song.aoto"]),
            Action::Open {
                path: PathBuf::from("song.aoto")
            }
        );
        let path = std::env::temp_dir().join(format!("aoto-nolive-{}.aoto", std::process::id()));
        for args in [&["new"][..], &["save", "x.aoto"], &["open", "x.aoto"]] {
            let cli = Cli {
                project: path.clone(),
                live: false,
                action: parse(args),
            };
            let error = run(&cli).expect_err("needs --live");
            assert!(error.contains("--live"), "{error}");
        }
        assert!(!path.exists());
    }

    #[test]
    fn render_writes_a_float_wav_and_reports_levels() {
        let dir = std::env::temp_dir();
        let project = dir.join(format!("aoto-render-{}.aoto", std::process::id()));
        let wav = dir.join(format!("aoto-render-{}.wav", std::process::id()));
        let _ = std::fs::remove_file(&project);
        let cli = |args: &[&str]| Cli {
            project: project.clone(),
            live: false,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["scene-add", "Drop"])).expect("scene");
        run(&cli(&["clip-set", "1", "1", "Riff"])).expect("clip");
        run(&cli(&["note-add", "1", "1", "41", "0", "2"])).expect("note");
        run(&cli(&["clip-launch", "1", "1"])).expect("launch");
        let wav_arg = wav.to_string_lossy().into_owned();
        let stats = run(&cli(&["render", &wav_arg, "--bars", "1"])).expect("render");
        let bytes = std::fs::read(&wav).expect("wav");
        let _ = std::fs::remove_file(&project);
        let _ = std::fs::remove_file(&wav);
        // 120 BPM の 1 小節 = 2 秒 = 96000 フレーム
        assert_eq!(bytes.len(), 44 + 96_000 * 8);
        assert_eq!(&bytes[..4], b"RIFF");
        assert!(
            stats.contains("\"frames\": 96000") && stats.contains("peak_db"),
            "{stats}"
        );
    }

    #[test]
    fn commands_persist_between_invocations() {
        let path = std::env::temp_dir().join(format!("aoto-test-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cli = |args: &[&str]| Cli {
            project: path.clone(),
            live: false,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["tempo-set", "174"])).expect("tempo");
        assert!(run(&cli(&["clip-launch", "1", "1"])).is_err());
        run(&cli(&["undo"])).expect("undo");
        let shown = run(&cli(&["show"])).expect("show");
        let _ = std::fs::remove_file(&path);
        assert!(
            shown.contains("\"Bass\"") && shown.contains("120.0"),
            "{shown}"
        );
    }
}
