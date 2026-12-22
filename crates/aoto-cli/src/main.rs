//! `aoto` CLI。サブコマンドは `aoto_core::Command` そのもの (flatten) なので、
//! コアにコマンドを足せば CLI にも必ず現れる。出力は常に JSON。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aoto_core::{Command, Session};
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "aoto", version, about = "aoto DAW command line")]
struct Cli {
    /// プロジェクトファイル (なければ空のプロジェクトとして作成)
    #[arg(long, global = true, default_value = "project.aoto")]
    project: PathBuf,
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, PartialEq, Subcommand)]
enum Action {
    /// 現在のプロジェクトを JSON で表示する (状態は変えない)
    Show,
    #[command(flatten)]
    Command(Command),
}

fn load(path: &Path) -> Result<Session, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Session::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn run(cli: &Cli) -> Result<String, String> {
    let mut session = load(&cli.project)?;
    if let Action::Command(command) = &cli.action {
        session.dispatch(command).map_err(|e| e.to_string())?;
        let text = serde_json::to_string(&session).map_err(|e| e.to_string())?;
        std::fs::write(&cli.project, text)
            .map_err(|e| format!("{}: {e}", cli.project.display()))?;
    }
    serde_json::to_string_pretty(&session.project).map_err(|e| e.to_string())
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
        assert_eq!(parse(&["undo"]), Action::Command(Command::Undo));
    }

    #[test]
    fn commands_persist_between_invocations() {
        let path = std::env::temp_dir().join(format!("aoto-test-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cli = |args: &[&str]| Cli {
            project: path.clone(),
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
