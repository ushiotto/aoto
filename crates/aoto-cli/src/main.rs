//! `aoto` CLI。サブコマンドは `aoto_core::Command` そのもの (flatten) なので、
//! コアにコマンドを足せば CLI にも必ず現れる。出力は常に JSON。

use std::io::Write;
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
const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error(transparent)]
    Command(#[from] aoto_core::CommandError),
    #[error(transparent)]
    File(#[from] aoto_file::FileError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("render length must be above 0 and at most {MAX_RENDER_SECONDS} seconds")]
    RenderLength,
    #[error("sample rate must be between {} and {}", SAMPLE_RATES.start(), SAMPLE_RATES.end())]
    SampleRate,
    #[error(
        "new / open / save act on the running app: add --live (without it, every command already reads and writes --project)"
    )]
    NeedsLive,
    #[error("cannot reach the running aoto app at {}: {source}", path.display())]
    AppUnreachable {
        path: PathBuf,
        source: std::io::Error,
    },
    /// 起動中のアプリが返したエラー文。
    #[error("{0}")]
    App(String),
}

impl CliError {
    fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}

/// 書き出すフレーム数。`seconds` は 0 より大きく [`MAX_RENDER_SECONDS`] 以下。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "呼び出し側が範囲を検査済みで、最大でも 600 秒 x 192 kHz = 1.2 億フレーム"
)]
fn frame_count(seconds: f64, sample_rate: u32) -> usize {
    (seconds * f64::from(sample_rate)).round() as usize
}

fn render(project: &Project, out: &Path, bars: f64, sample_rate: u32) -> Result<Stats, CliError> {
    let seconds = bars * 4.0 * 60.0 / project.tempo;
    if !seconds.is_finite() || seconds <= 0.0 || seconds > MAX_RENDER_SECONDS {
        return Err(CliError::RenderLength);
    }
    if !SAMPLE_RATES.contains(&sample_rate) {
        return Err(CliError::SampleRate);
    }
    let samples = render_offline(project, sample_rate, frame_count(seconds, sample_rate));
    std::fs::write(out, wav_bytes(&samples, sample_rate)?).map_err(CliError::io(out))?;
    Ok(analyze(&samples, sample_rate))
}

/// 32-bit float ステレオの WAV。0 dBFS を超えた値もそのまま残る。
fn wav_bytes(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, CliError> {
    // WAV はデータの大きさを 32 bit で持つ。
    let data_len = u32::try_from(samples.len() * 4).map_err(|_| CliError::RenderLength)?;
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
    Ok(b)
}

fn run(cli: &Cli) -> Result<String, CliError> {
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
        return Ok(serde_json::to_string_pretty(&stats)?);
    }
    Ok(serde_json::to_string_pretty(&project)?)
}

/// プロジェクトファイルに対して実行する。
fn run_file(path: &Path, action: &Action) -> Result<Project, CliError> {
    if matches!(
        action,
        Action::New | Action::Open { .. } | Action::Save { .. }
    ) {
        return Err(CliError::NeedsLive);
    }
    let mut session = aoto_file::load_or_default(path)?;
    if let Action::Command(command) = action {
        session.dispatch(command)?;
        aoto_file::save(path, &session)?;
    }
    Ok(session.into_project())
}

/// アプリは別の場所で動いているので、相対パスはここ (CLI を実行した場所) を基準に直して渡す。
fn absolute(path: &Path) -> Result<PathBuf, CliError> {
    std::path::absolute(path).map_err(CliError::io(path))
}

/// 起動中のアプリに送る依頼。
fn live_request(action: &Action) -> Result<Request, CliError> {
    Ok(match action {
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
    })
}

/// 起動中のアプリに対して実行する。画面と音にそのまま反映される。
fn run_live(action: &Action) -> Result<Project, CliError> {
    let request = live_request(action)?;
    let path = aoto_ipc::socket_path();
    match aoto_ipc::send(&path, &request) {
        Ok(Response::Ok(project)) => Ok(project),
        Ok(Response::Error(message)) => Err(CliError::App(message)),
        Err(source) => Err(CliError::AppUnreachable { path, source }),
    }
}

/// 1 行書いて、書けたら `code` で終わる。書き込めなければ (パイプの先が閉じたなど) 失敗で終わる。
fn emit(mut to: impl Write, line: &str, code: ExitCode) -> ExitCode {
    match writeln!(to, "{line}") {
        Ok(()) => code,
        Err(_) => ExitCode::FAILURE,
    }
}

fn main() -> ExitCode {
    match run(&Cli::parse()) {
        Ok(json) => emit(std::io::stdout(), &json, ExitCode::SUCCESS),
        Err(error) => {
            let line = serde_json::json!({ "error": error.to_string() }).to_string();
            emit(std::io::stderr(), &line, ExitCode::FAILURE)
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
            Action::Command(Command::ClipLaunch {
                track: 2.into(),
                scene: 3.into()
            })
        );
        assert_eq!(
            parse(&["track-set-gain", "1", "-6.5"]),
            Action::Command(Command::TrackSetGain {
                track: 1.into(),
                db: -6.5
            })
        );
        assert_eq!(
            parse(&["track-set-instrument", "2", "kick"]),
            Action::Command(Command::TrackSetInstrument {
                track: 2.into(),
                instrument: aoto_core::Instrument::Kick
            })
        );
        assert_eq!(
            parse(&["track-set-filter", "1", "highpass"]),
            Action::Command(Command::TrackSetFilter {
                track: 1.into(),
                filter: aoto_core::Filter::Highpass
            })
        );
        assert_eq!(parse(&["undo"]), Action::Command(Command::Undo));
    }

    /// ターミナルに貼り付けたときと同じように、シェル (`sh`) に行を語へ分けさせる。
    fn shell_words(line: &str) -> Vec<String> {
        let output = std::process::Command::new("sh")
            .args(["-c", &format!("printf '%s\\0' {line}")])
            .output()
            .expect("run sh");
        assert!(output.status.success(), "sh could not read: {line}");
        String::from_utf8(output.stdout)
            .expect("utf-8")
            .split_terminator('\0')
            .map(str::to_owned)
            .collect()
    }

    /// 画面の下に出る行 (apps/desktop/src/logic/cli.ts が作る) を、そのまま実行したときにアプリへ届く依頼。
    fn request_from_line(line: &str) -> Request {
        let words = shell_words(line);
        assert_eq!(
            words.first().map(String::as_str),
            Some("aoto"),
            "`aoto` で始まっていません: {line}"
        );
        let cli = Cli::try_parse_from(&words).unwrap_or_else(|error| {
            panic!(
                "画面に出る行を CLI が読めません: {line}\n{error}\n\
                 apps/desktop/src/logic/cli.ts の POSITIONALS (引数の並び) を \
                 crates/aoto-core/src/command.rs の項目の順に合わせ、\
                 apps/desktop で `npx vitest run -u src/logic/cli.test.ts` を実行してください。"
            )
        });
        assert!(
            cli.live,
            "--live がありません (プロジェクトファイルを書き換えてしまいます): {line}"
        );
        live_request(&cli.action).expect("request")
    }

    #[test]
    fn every_line_the_gui_shows_reproduces_its_request() {
        const FIX: &str = "apps/desktop/src/logic/cli.ts (行を作る関数) を直すか、\
            apps/desktop/src/logic/cli.test.ts の EXAMPLES に例を足して、\
            apps/desktop で `npx vitest run -u src/logic/cli.test.ts` を実行してください \
            (crates/aoto-cli/fixtures/gui-cli-lines.json が書き直されます)。";
        let entries: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../fixtures/gui-cli-lines.json")).expect("fixture");
        let mut seen = std::collections::BTreeSet::new();
        for entry in entries {
            let line = entry["line"].as_str().expect("line");
            let request: Request = serde_json::from_value(entry["request"].clone())
                .unwrap_or_else(|error| panic!("{line}: 依頼として読めません: {error}\n{FIX}"));
            assert_eq!(
                request_from_line(line),
                request,
                "画面に出る行を実行しても、画面の操作と同じ依頼になりません: {line}\n{FIX}"
            );
            let name = match &entry["request"]["command"]["type"] {
                serde_json::Value::String(kind) => kind.replace('_', "-"),
                _ => entry["request"]["op"].as_str().expect("op").to_owned(),
            };
            seen.insert(name);
        }
        // render は画面に無い (書き出すだけで、アプリの状態を変えない)。
        let missing: Vec<String> = Cli::command()
            .get_subcommands()
            .map(|sub| sub.get_name().to_owned())
            .filter(|name| name != "render" && !seen.contains(name))
            .collect();
        assert!(
            missing.is_empty(),
            "画面に出る行の例が無いサブコマンドがあります: {missing:?}\n{FIX}"
        );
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
            let error = run(&cli).expect_err("needs --live").to_string();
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
