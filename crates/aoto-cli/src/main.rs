//! `aoto` CLI。サブコマンドは `aoto_core::Command` そのもの (flatten) なので、
//! コアにコマンドを足せば CLI にも必ず現れる。出力は常に JSON。
//!
//! 状態を読む・変える操作は、どれも 1 つの依頼 ([`Request`]) にして `aoto-app` に渡す:
//! ファイルモードは `aoto_app::execute_on_file`、`--live` は起動中のアプリ (その中の `aoto_app::App::execute`)。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aoto_audiofile::{Format, WavWriter};
use aoto_core::{
    ClipRef, Command, Launch, Project, ProjectView, Revision, Runtime, SceneRef, TrackRef,
};
use aoto_engine::{render_blocks, Stats};
use aoto_ipc::{Answer, Request, Response};
use clap::{Parser, Subcommand};

#[cfg(test)]
mod parity;

#[derive(Debug, Parser)]
#[command(
    name = "aoto",
    version,
    about = "aoto DAW command line",
    after_help = "TRACK / SCENE / NOTE は、1 始まりの番号 (show の並び順) か id:<n> (show の \"id\") で指す。\n\
        番号は並びが変わると別のものを指す。id は同じものを指し続け、消えたあとはエラーになる。\n\
        クリップを指す SCENE には clip:<n> (クリップの id) も書ける。"
)]
struct Cli {
    /// プロジェクトファイル (なければ空のプロジェクトとして作成)
    #[arg(long, global = true, default_value = "project.aoto")]
    project: PathBuf,
    /// プロジェクトファイルではなく、起動中の aoto アプリに対して実行する
    #[arg(long, global = true, conflicts_with = "project")]
    live: bool,
    /// プロジェクトがこの revision (show の "revision") のときだけコマンドを実行する。違えば何も変えずに失敗する
    #[arg(long, global = true, value_name = "REVISION")]
    expected_revision: Option<Revision>,
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, PartialEq, Clone, Copy, clap::ValueEnum)]
enum Encoding {
    F32,
    I24,
    I16,
}

#[derive(Debug, PartialEq, Subcommand)]
enum Action {
    /// 現在のプロジェクトを JSON で表示する (状態は変えない)
    Show,
    /// クリップを先頭から WAV (ステレオ) に書き出し、音量の要約を JSON で返す。
    /// 何を鳴らすかは --scene / --clip で指す (プロジェクトファイルは、何が鳴っているかを持たない)。
    /// --live で --scene も --clip も付けなければ、起動中のアプリでいま鳴っているものを書き出す
    Render {
        /// 出力先の .wav
        out: PathBuf,
        /// このシーンの行を鳴らす (scene-launch と同じ。その行にクリップがないトラックは鳴らない)
        #[arg(long, value_name = "SCENE")]
        scene: Option<SceneRef>,
        /// このクリップを鳴らす (clip-launch と同じ)。何度でも書ける。--scene のあとに適用する
        #[arg(long, num_args = 2, value_names = ["TRACK", "SCENE"], action = clap::ArgAction::Append)]
        clip: Vec<String>,
        /// 書き出す長さ (4/4 の小節数)
        #[arg(long, default_value_t = 4.0)]
        bars: f64,
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
        /// PCM (i24/i16) は範囲外をクリップする。統計は変換前の値
        #[arg(long, value_enum, default_value = "f32")]
        format: Encoding,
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
    /// プロジェクトファイルに対する依頼が通らなかった。
    #[error(transparent)]
    OnFile(aoto_app::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("render length must be above 0 and at most {MAX_RENDER_SECONDS} seconds")]
    RenderLength,
    #[error(transparent)]
    Wav(#[from] aoto_audiofile::Error),
    #[error("sample rate must be between {} and {}", SAMPLE_RATES.start(), SAMPLE_RATES.end())]
    SampleRate,
    #[error(
        "nothing to play: a project file does not store what is playing. \
         Say what to render with --scene <SCENE> and/or --clip <TRACK> <SCENE> (e.g. `aoto render out.wav --scene 1`)"
    )]
    NothingToPlay,
    #[error("--clip {track} {scene}: {source}")]
    ClipSelector {
        track: String,
        scene: String,
        source: aoto_core::InvalidSelector,
    },
    #[error(
        "{name} changes what is playing, and a project file does not store playback (nothing was changed). \
         To run it on the running app, add --live. To hear a project file, use \
         `aoto render <out.wav> --scene <SCENE>` or `--clip <TRACK> <SCENE>`"
    )]
    PlaybackNeedsLive { name: String },
    #[error(
        "new / open / save act on the running app: add --live (without it, every command already reads and writes --project)"
    )]
    NeedsLive,
    #[error(
        "--expected-revision goes with a command that changes the project (not with show, render, new, open or save)"
    )]
    NothingToExpect,
    #[error(
        "{} is the project that is being rendered: writing the audio there would replace it. Choose another output file",
        out.display()
    )]
    RenderOverProject { out: PathBuf },
    #[error("cannot reach the running aoto app at {}: {source}{}", path.display(), version_hint(source))]
    AppUnreachable {
        path: PathBuf,
        source: aoto_ipc::SendError,
    },
    /// 起動中のアプリがリクエストを通さなかった。
    #[error(transparent)]
    App(#[from] aoto_ipc::Failure),
}

/// アプリに届かなかった・応答が読めなかったときに、版の違いを疑ってもらう。
fn version_hint(source: &aoto_ipc::SendError) -> String {
    use aoto_ipc::SendError;
    match source {
        SendError::Connect(_) => format!(
            ". Is the app running? A different version of the app may be running: \
             this aoto speaks IPC protocol {} and only finds an app that speaks the same one",
            aoto_ipc::PROTOCOL_VERSION
        ),
        SendError::BadResponse(_) => {
            ". A different version of the app may be running. \
             The request may already have been carried out: look at the app before sending it again"
                .to_owned()
        }
        SendError::Io(_) | SendError::NoResponse => String::new(),
    }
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

/// `render` の --scene / --clip を、起動の並びにする (--scene が先)。
fn launches(scene: Option<SceneRef>, clip: &[String]) -> Result<Vec<Launch>, CliError> {
    let mut launches: Vec<Launch> = scene.map(Launch::Scene).into_iter().collect();
    // clap が 2 つずつ受け取っているので、端数は出ない。
    for pair in clip.as_chunks::<2>().0 {
        let [track, scene] = pair;
        let invalid = |source| CliError::ClipSelector {
            track: track.clone(),
            scene: scene.clone(),
            source,
        };
        launches.push(Launch::Clip {
            track: track.parse::<TrackRef>().map_err(invalid)?,
            scene: scene.parse::<ClipRef>().map_err(invalid)?,
        });
    }
    Ok(launches)
}

/// 2 つのパスが同じファイルを指すか。シンボリックリンクとハードリンクもたどる。
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let identity = |path: &Path| {
        std::fs::metadata(path)
            .ok()
            .map(|file| (file.dev(), file.ino()))
    };
    match (identity(a), identity(b)) {
        (Some(a), Some(b)) => a == b,
        // どちらかがまだない。同じ場所を指す名前かどうかだけを見る。
        _ => matches!(
            (std::path::absolute(a), std::path::absolute(b)),
            (Ok(a), Ok(b)) if a == b
        ),
    }
}

/// `source` は、`project` を読んだファイル (あれば)。そこには書き出さない。
fn render(
    project: &Project,
    source: Option<&Path>,
    runtime: &Runtime,
    out: &Path,
    bars: f64,
    sample_rate: u32,
    format: Encoding,
) -> Result<Stats, CliError> {
    let seconds = bars * 4.0 * 60.0 / project.tempo;
    if !seconds.is_finite() || seconds <= 0.0 || seconds > MAX_RENDER_SECONDS {
        return Err(CliError::RenderLength);
    }
    if !SAMPLE_RATES.contains(&sample_rate) {
        return Err(CliError::SampleRate);
    }
    let format = match format {
        Encoding::F32 => Format::F32,
        Encoding::I24 => Format::I24,
        Encoding::I16 => Format::I16,
    };
    // 出力先を空にする前に確かめる。
    if source.is_some_and(|source| same_file(out, source)) {
        return Err(CliError::RenderOverProject {
            out: out.to_owned(),
        });
    }
    let file = std::fs::File::create(out).map_err(CliError::io(out))?;
    let mut writer = WavWriter::new(file, 2, sample_rate, format)?;
    let stats = render_blocks(
        project,
        runtime,
        sample_rate,
        frame_count(seconds, sample_rate),
        |samples| writer.write(samples),
    )?;
    writer.finish()?;
    Ok(stats)
}

fn run(cli: &Cli) -> Result<String, CliError> {
    run_with(cli, &aoto_ipc::socket_path())
}

/// `socket` は、--live のときに起動中のアプリを探す場所。
fn run_with(cli: &Cli, socket: &Path) -> Result<String, CliError> {
    if cli.expected_revision.is_some() && !matches!(cli.action, Action::Command(_)) {
        return Err(CliError::NothingToExpect);
    }
    let request = request(&cli.action, cli.expected_revision);
    // `source` は、プロジェクトが入っているファイル。
    let (view, source) = if cli.live {
        let answer = run_live(socket, &absolute_paths(request)?)?;
        (answer.view, answer.path)
    } else {
        let view = run_file(&cli.project, &request)?;
        (view, Some(cli.project.clone()))
    };
    if let Action::Render {
        out,
        scene,
        clip,
        bars,
        sample_rate,
        format,
    } = &cli.action
    {
        let launches = launches(*scene, clip)?;
        let runtime = match (launches.is_empty(), cli.live) {
            // 起動中のアプリで、いま鳴っているもの。
            (true, true) => view.runtime,
            (true, false) => return Err(CliError::NothingToPlay),
            (false, _) => Runtime::launching(&view.project, &launches)?,
        };
        let stats = render(
            &view.project,
            source.as_deref(),
            &runtime,
            out,
            *bars,
            *sample_rate,
            *format,
        )?;
        return Ok(serde_json::to_string_pretty(&stats)?);
    }
    Ok(serde_json::to_string_pretty(&view)?)
}

/// 操作を、`aoto-app` に渡す依頼にする。`show` と `render` は、どちらも見せてもらうだけ。
fn request(action: &Action, expected_revision: Option<Revision>) -> Request {
    match action {
        Action::Command(command) => Request::Dispatch {
            command: command.clone(),
            expected_revision,
        },
        Action::Show | Action::Render { .. } => Request::Show,
        Action::New => Request::New,
        Action::Open { path } => Request::Open { path: path.clone() },
        Action::Save { path } => Request::Save { path: path.clone() },
    }
}

/// プロジェクトファイルに対して実行する。
fn run_file(path: &Path, request: &Request) -> Result<ProjectView, CliError> {
    aoto_app::execute_on_file(path, request).map_err(|error| match (error, request) {
        (aoto_app::Error::PlaybackNeedsApp, Request::Dispatch { command, .. }) => {
            CliError::PlaybackNeedsLive {
                name: subcommand_name(command),
            }
        }
        (aoto_app::Error::DocumentNeedsApp, _) => CliError::NeedsLive,
        (error, _) => CliError::OnFile(error),
    })
}

/// コマンドのサブコマンド名 (`clip-launch` など)。
fn subcommand_name(command: &Command) -> String {
    serde_json::to_value(command)
        .ok()
        .and_then(|json| Some(json.get("type")?.as_str()?.replace('_', "-")))
        .unwrap_or_default()
}

/// アプリは別の場所で動いているので、相対パスはここ (CLI を実行した場所) を基準に直して渡す。
fn absolute(path: &Path) -> Result<PathBuf, CliError> {
    std::path::absolute(path).map_err(CliError::io(path))
}

/// 起動中のアプリに送る形にする。
fn absolute_paths(request: Request) -> Result<Request, CliError> {
    Ok(match request {
        Request::Open { path } => Request::Open {
            path: absolute(&path)?,
        },
        Request::Save { path } => Request::Save {
            path: path.as_deref().map(absolute).transpose()?,
        },
        Request::Show | Request::Dispatch { .. } | Request::New => request,
    })
}

/// 起動中のアプリに対して実行する。画面と音にそのまま反映される。
fn run_live(socket: &Path, request: &Request) -> Result<Answer, CliError> {
    match aoto_ipc::send(socket, request) {
        Ok(Response::Ok(answer)) => Ok(answer),
        Ok(Response::Error(failure)) => Err(CliError::App(failure)),
        Err(source) => Err(CliError::AppUnreachable {
            path: socket.to_owned(),
            source,
        }),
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
        absolute_paths(request(&cli.action, cli.expected_revision)).expect("request")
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
                expected_revision: None,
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
            expected_revision: None,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["scene-add", "Drop"])).expect("scene");
        run(&cli(&["clip-set", "1", "1", "Riff"])).expect("clip");
        run(&cli(&["note-add", "1", "1", "41", "0", "2"])).expect("note");
        let wav_arg = wav.to_string_lossy().into_owned();
        let saved = std::fs::read(&project).expect("project");

        // ファイルは何が鳴っているかを持たないので、何を鳴らすかを言わない書き出しは断る。
        let error = run(&cli(&["render", &wav_arg, "--bars", "1"]))
            .expect_err("nothing to play")
            .to_string();
        assert!(
            error.contains("--scene <SCENE>") && error.contains("--clip <TRACK> <SCENE>"),
            "{error}"
        );
        assert!(!wav.exists());
        for bad in [
            &["--scene", "2"][..],
            &["--clip", "2", "1"],
            &["--clip", "1", "clip:999"],
            &["--clip", "x", "1"],
        ] {
            let args = [&["render", &wav_arg][..], bad].concat();
            assert!(run(&cli(&args)).is_err(), "{bad:?}");
            assert!(!wav.exists(), "{bad:?}");
        }

        let stats =
            run(&cli(&["render", &wav_arg, "--bars", "1", "--scene", "1"])).expect("render");
        let bytes = std::fs::read(&wav).expect("wav");
        // クリップを 1 つずつ指しても、ID で指しても、同じ音。書き出しはファイルを変えない。
        let clip = serde_json::from_str::<serde_json::Value>(&run(&cli(&["show"])).expect("show"))
            .expect("json")["tracks"][0]["clips"][0]["id"]
            .as_u64()
            .expect("clip id");
        for same in [
            &["--clip", "1", "1"][..],
            &["--clip", "1", &format!("clip:{clip}")],
            &["--scene", "id:2", "--clip", "id:1", "id:2"],
        ] {
            let args = [&["render", &wav_arg, "--bars", "1"][..], same].concat();
            assert_eq!(run(&cli(&args)).expect("render"), stats, "{same:?}");
            assert_eq!(std::fs::read(&wav).expect("wav"), bytes, "{same:?}");
        }
        assert_eq!(std::fs::read(&project).expect("project"), saved);
        for (format, bits) in [("f32", 32u16), ("i24", 24), ("i16", 16)] {
            let levels = run(&cli(&[
                "render", &wav_arg, "--bars", "1", "--scene", "1", "--format", format,
            ]))
            .unwrap();
            assert_eq!(levels, stats);
            let encoded = std::fs::read(&wav).unwrap();
            assert_eq!(&encoded[34..36], &bits.to_le_bytes());
            assert_eq!(encoded.len(), 44 + 96_000 * 2 * usize::from(bits / 8));
            if format == "f32" {
                assert!(encoded == bytes);
            }
        }
        let _ = std::fs::remove_file(&project);
        let _ = std::fs::remove_file(&wav);
        // 120 BPM の 1 小節 = 2 秒 = 96000 フレーム
        assert_eq!(bytes.len(), 44 + 96_000 * 8);
        assert_eq!(&bytes[..4], b"RIFF");
        assert!(
            stats.contains("\"frames\": 96000") && stats.contains("peak_db"),
            "{stats}"
        );
        assert!(!stats.contains("\"peak_db\": null"), "{stats}");
    }

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("aoto-{name}-{}", std::process::id()))
    }

    fn live(args: &[&str]) -> Cli {
        Cli {
            project: PathBuf::from("project.aoto"),
            live: true,
            expected_revision: None,
            action: parse(args),
        }
    }

    /// 起動中のアプリの代わり。どの依頼にも `answer` を返し、届いた依頼を覚える。
    struct MockApp {
        socket: PathBuf,
        requests: std::sync::Arc<std::sync::Mutex<Vec<Request>>>,
        _server: aoto_ipc::Server,
    }

    impl MockApp {
        fn answering(name: &str, answer: Answer) -> Self {
            let socket = temp(name).with_extension("sock");
            let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let server = aoto_ipc::serve(&socket, {
                let requests = std::sync::Arc::clone(&requests);
                move |request| {
                    requests.lock().expect("lock").push(request);
                    Response::Ok(answer.clone())
                }
            })
            .expect("serve");
            Self {
                socket,
                requests,
                _server: server,
            }
        }

        fn requests(&self) -> Vec<Request> {
            self.requests.lock().expect("lock").clone()
        }
    }

    // 独立レビュー (#77): `aoto --project x.aoto render x.aoto --scene 3` が成功し、
    // プロジェクトが履歴ごと WAV に置き換わっていた。
    #[test]
    fn render_never_writes_over_the_project_it_renders() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../aoto-file/tests/fixtures/v3-history.aoto");
        let dir = temp("render-over");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).expect("dir");
        let project = dir.join("song.aoto");
        std::fs::copy(&fixture, &project).expect("copy");
        let saved = std::fs::read(&project).expect("read");
        let symlink = dir.join("symlink.wav");
        std::os::unix::fs::symlink(&project, &symlink).expect("symlink");
        let hard_link = dir.join("hard-link.wav");
        std::fs::hard_link(&project, &hard_link).expect("hard link");
        let roundabout = dir.join("sub").join("..").join("song.aoto");
        let elsewhere = dir.join("out.wav");

        let app = MockApp::answering(
            "render-over",
            Answer {
                view: aoto_app::execute_on_file(&project, &Request::Show).expect("load"),
                path: Some(project.clone()),
            },
        );
        let render = |is_live: bool, out: &Path| {
            let out = out.to_string_lossy();
            let args = ["render", &*out, "--scene", "3", "--bars", "0.01"];
            let cli = if is_live {
                live(&args)
            } else {
                Cli {
                    project: project.clone(),
                    live: false,
                    expected_revision: None,
                    action: parse(&args),
                }
            };
            run_with(&cli, &app.socket)
        };
        for is_live in [false, true] {
            for out in [&project, &symlink, &hard_link, &roundabout] {
                let error = render(is_live, out)
                    .expect_err("プロジェクトの上に書き出しました")
                    .to_string();
                assert!(
                    error.contains("Choose another output file"),
                    "live {is_live}, {}: {error}",
                    out.display()
                );
                for file in [&project, &symlink, &hard_link] {
                    assert_eq!(
                        std::fs::read(file).expect("read"),
                        saved,
                        "live {is_live}: {} に書き出そうとして、{} が変わりました",
                        out.display(),
                        file.display()
                    );
                }
            }
            // ほかの場所へは書き出せる。プロジェクトは変わらない。
            render(is_live, &elsewhere).expect("render");
            assert_eq!(&std::fs::read(&elsewhere).expect("wav")[..4], b"RIFF");
            assert_eq!(std::fs::read(&project).expect("read"), saved);
        }
        // アプリには、見せてもらっただけ。
        assert!(app
            .requests()
            .iter()
            .all(|request| *request == Request::Show));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_launches_the_scene_first_and_then_each_clip_in_the_order_given() {
        // トラック 1 はシーン 1・2 に別々のクリップ、トラック 2 はシーン 1 だけ。
        const SETUP: [&[&str]; 10] = [
            &["track-add", "Bass"],
            &["track-add", "Lead"],
            &["scene-add", "A"],
            &["scene-add", "B"],
            &["clip-set", "1", "1", "a"],
            &["note-add", "1", "1", "41", "0", "2"],
            &["clip-set", "1", "2", "b"],
            &["note-add", "1", "2", "53", "0", "2"],
            &["clip-set", "2", "1", "c"],
            &["note-add", "2", "1", "60", "0", "2"],
        ];
        let project = temp("render-order").with_extension("aoto");
        let wav = temp("render-order").with_extension("wav");
        let _ = std::fs::remove_file(&project);
        let file = |args: &[&str]| Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            action: parse(args),
        };
        let mut session = aoto_core::Session::default();
        for args in SETUP {
            run(&file(args)).expect("setup");
            let Action::Command(command) = parse(args) else {
                panic!("{args:?}");
            };
            session.dispatch(&command).expect("setup");
        }
        let saved = std::fs::read(&project).expect("project");
        let wav_arg = wav.to_string_lossy().into_owned();
        let rendered = |cli: &dyn Fn(&[&str]) -> Cli, socket: &Path, selection: &[&str]| {
            let args = [&["render", &wav_arg, "--bars", "1"][..], selection].concat();
            run_with(&cli(&args), socket).unwrap_or_else(|error| panic!("{selection:?}: {error}"));
            std::fs::read(&wav).expect("wav")
        };
        let nowhere = temp("render-order-nowhere").with_extension("sock");
        let of = |selection: &[&str]| rendered(&file, &nowhere, selection);

        let scene_1 = of(&["--scene", "1"]);
        let scene_2 = of(&["--scene", "2"]);
        let bass_a = of(&["--clip", "1", "1"]);
        let lead = of(&["--clip", "2", "1"]);
        let distinct = [&scene_1, &scene_2, &bass_a, &lead];
        for (i, a) in distinct.iter().enumerate() {
            for b in distinct.iter().skip(i + 1) {
                assert_ne!(a, b, "別のものを鳴らしたのに、同じ音です");
            }
        }
        // シーン 2 の行にはトラック 1 のクリップしかない (トラック 2 は鳴らない)。
        assert_eq!(of(&["--clip", "1", "2"]), scene_2);
        // --clip は --scene のあと。書いた順には関係なく、そのトラックだけを置き換える。
        let b_and_lead = of(&["--clip", "1", "2", "--clip", "2", "1"]);
        assert_ne!(b_and_lead, scene_1);
        assert_ne!(b_and_lead, scene_2);
        assert_eq!(of(&["--scene", "1", "--clip", "1", "2"]), b_and_lead);
        assert_eq!(of(&["--clip", "1", "2", "--scene", "1"]), b_and_lead);
        assert_eq!(of(&["--scene", "2", "--clip", "2", "1"]), b_and_lead);
        // 同じトラックを 2 度指したら、あとのほう。
        assert_eq!(of(&["--clip", "1", "1", "--clip", "1", "2"]), scene_2);
        assert_eq!(of(&["--clip", "1", "2", "--clip", "1", "1"]), bass_a);
        assert_eq!(std::fs::read(&project).expect("project"), saved);

        // 起動中のアプリ (シーン 1 を再生中) に対して。
        session
            .dispatch(&Command::SceneLaunch { scene: 1.into() })
            .expect("launch");
        let app = MockApp::answering(
            "render-order",
            Answer {
                view: session.view(),
                path: None,
            },
        );
        let on_app = |selection: &[&str]| rendered(&live, &app.socket, selection);
        // 指さなければ、いま鳴っているもの。
        assert_eq!(on_app(&[]), scene_1);
        // 指せば、それだけ (いま鳴っているものに重ねない)。ファイルに対するのと同じ音。
        assert_eq!(on_app(&["--scene", "2"]), scene_2);
        assert_eq!(on_app(&["--clip", "2", "1"]), lead);
        assert_eq!(on_app(&["--scene", "1", "--clip", "1", "2"]), b_and_lead);
        // アプリの再生は変えない (見せてもらうだけ)。
        assert_eq!(app.requests(), vec![Request::Show; 4]);
        let _ = std::fs::remove_file(&project);
        let _ = std::fs::remove_file(&wav);
    }

    #[test]
    fn an_app_that_cannot_be_found_may_be_another_version() {
        let socket = temp("no-app").with_extension("sock");
        let _ = std::fs::remove_file(&socket);
        let error = run_with(&live(&["track-add", "Bass"]), &socket)
            .expect_err("no app")
            .to_string();
        for part in [
            "A different version of the app may be running",
            &format!("IPC protocol {}", aoto_ipc::PROTOCOL_VERSION),
            &*socket.to_string_lossy(),
        ] {
            assert!(error.contains(part), "{error:?} lacks {part:?}");
        }
    }

    /// `dir` より下の、説明とスクリプト (.md / .sh / .yml)。
    fn documents(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read dir") {
            let path = entry.expect("entry").path();
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            if path.is_dir() {
                let skipped = ["target", "node_modules", "dist"].contains(&&*name)
                    || (name.starts_with('.') && name != ".github");
                if !skipped {
                    documents(&path, found);
                }
            } else if ["md", "sh", "yml"]
                .iter()
                .any(|ext| path.extension().is_some_and(|e| e == *ext))
            {
                found.push(path);
            }
        }
    }

    /// 行に書かれた `aoto ... render ...` の例。`` `...` `` で囲んだものと、コードの行そのもの。
    /// `aoto render` とだけ書いたものは、名前を挙げただけなので除く。
    fn render_examples(line: &str) -> Vec<String> {
        let spans: Vec<&str> = if line.contains('`') {
            line.split('`').skip(1).step_by(2).collect()
        } else {
            vec![line]
        };
        spans
            .into_iter()
            .map(|span| span.split(" #").next().unwrap_or(span).trim())
            .filter(|span| {
                span.starts_with("aoto ")
                    && span.split_whitespace().any(|word| word == "render")
                    && *span != "aoto render"
            })
            .map(str::to_owned)
            .collect()
    }

    // 独立レビュー (#77): --scene / --clip が要るようになったあとも、README などに `aoto render out.wav` が残っていた。
    #[test]
    fn every_documented_render_line_says_what_to_play() {
        const FIX: &str = "ファイルに対する render は、何を鳴らすかを言わないと断られます。\
            例を `aoto render out.wav --scene 1` のように直してください \
            (置き換えてよい記号は <SCENE>・<TRACK>・<out.wav>)。";
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        documents(&root, &mut files);
        let mut with_examples = std::collections::BTreeSet::new();
        for file in files {
            let text = std::fs::read_to_string(&file).expect("read");
            let name = file
                .strip_prefix(&root)
                .expect("prefix")
                .to_string_lossy()
                .into_owned();
            for (number, line) in text.lines().enumerate() {
                for example in render_examples(line) {
                    let at = format!("{name}:{}: `{example}`", number + 1);
                    let words = example
                        .replace("<SCENE>", "1")
                        .replace("<TRACK>", "1")
                        .replace("<out.wav>", "out.wav");
                    let cli = Cli::try_parse_from(words.split_whitespace())
                        .unwrap_or_else(|error| panic!("{at} を CLI が読めません: {error}\n{FIX}"));
                    let Action::Render { scene, clip, .. } = &cli.action else {
                        panic!("{at} は render ではありません");
                    };
                    assert!(
                        cli.live || scene.is_some() || !clip.is_empty(),
                        "{at} は、何を鳴らすかを言っていません。\n{FIX}"
                    );
                    with_examples.insert(name.clone());
                }
            }
        }
        // 探し方が壊れて、何も見つけなくなっていないこと。
        for expected in [
            "CLAUDE.md",
            "README.md",
            ".github/pull_request_template.md",
            "scripts/check-pr-body.sh",
            "docs/development.md",
        ] {
            assert!(
                with_examples.contains(expected),
                "{expected} に render の例が見つかりません (見つけたのは {with_examples:?})"
            );
        }
    }

    #[test]
    fn playback_commands_are_refused_on_a_project_file_and_point_to_live_and_render() {
        let path = std::env::temp_dir().join(format!("aoto-playback-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cli = |args: &[&str]| Cli {
            project: path.clone(),
            live: false,
            expected_revision: None,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["scene-add", "Drop"])).expect("scene");
        run(&cli(&["clip-set", "1", "1", "Riff"])).expect("clip");
        let saved = std::fs::read(&path).expect("read");
        for args in [
            &["clip-launch", "1", "1"][..],
            &["scene-launch", "1"],
            &["track-stop", "1"],
            // 指したものがなくても、同じ理由で断る (ファイルを読む前に分かる)。
            &["scene-launch", "9"],
        ] {
            let error = run(&cli(args)).expect_err("refused").to_string();
            for part in [args[0], "--live", "aoto render", "--scene <SCENE>"] {
                assert!(error.contains(part), "{args:?}: {error:?} lacks {part:?}");
            }
            assert_eq!(std::fs::read(&path).expect("read"), saved, "{args:?}");
        }
        let _ = std::fs::remove_file(&path);

        // ファイルがまだなければ、作りもしない。
        assert!(run(&cli(&["scene-launch", "1"])).is_err());
        assert!(!path.exists());

        // --live なら、そのまま依頼になる。
        assert_eq!(
            request(&parse(&["scene-launch", "1"]), None),
            Request::Dispatch {
                command: Command::SceneLaunch { scene: 1.into() },
                expected_revision: None,
            }
        );
    }

    #[test]
    fn selectors_are_a_number_or_an_id() {
        let track: aoto_core::TrackRef = "id:7".parse().expect("track id");
        assert_eq!(
            parse(&["track-remove", "id:7"]),
            Action::Command(Command::TrackRemove { track })
        );
        assert_eq!(
            parse(&["note-move", "2", "clip:15", "id:20", "60", "1.5"]),
            Action::Command(Command::NoteMove {
                track: 2.into(),
                scene: "clip:15".parse().expect("clip id"),
                note: "id:20".parse().expect("note id"),
                pitch: 60,
                start: 1.5,
            })
        );
        for bad in [
            &["track-remove", "0x1"][..],
            &["track-remove", "clip:1"],
            &["scene-launch", "clip:1"],
            &["clip-launch", "1", "id:"],
        ] {
            let error = Cli::try_parse_from(std::iter::once("aoto").chain(bad.iter().copied()))
                .expect_err("accepted")
                .to_string();
            assert!(error.contains("id:<n>"), "{error}");
        }
    }

    #[test]
    fn show_exposes_ids_and_the_revision_and_commands_can_use_them() {
        let path = std::env::temp_dir().join(format!("aoto-ids-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let run_with = |revision: Option<&str>, args: &[&str]| {
            run(&Cli {
                project: path.clone(),
                live: false,
                expected_revision: revision.map(|r| r.parse().expect("revision")),
                action: parse(args),
            })
        };
        let shown =
            |text: String| -> serde_json::Value { serde_json::from_str(&text).expect("json") };
        run_with(None, &["track-add", "Kick"]).expect("add");
        run_with(None, &["track-add", "Bass"]).expect("add");
        let before = shown(run_with(None, &["show"]).expect("show"));
        assert_eq!(before["revision"], 2);
        let bass = before["tracks"][1]["id"].as_u64().expect("id");

        // 番号 1 を消すと Bass は番号 1 になるが、id はそのまま。
        run_with(Some("2"), &["track-remove", "1"]).expect("remove");
        let renamed =
            run_with(None, &["track-rename", &format!("id:{bass}"), "Sub"]).expect("rename");
        let after = shown(renamed);
        assert_eq!(after["revision"], 4);
        assert_eq!(after["tracks"][0]["name"], "Sub");
        assert_eq!(after["tracks"][0]["id"], bass);

        // 古い revision を前提にしたコマンドは、ファイルを書き換えない。
        let text = std::fs::read_to_string(&path).expect("read");
        let error = run_with(Some("2"), &["track-remove", "1"])
            .expect_err("stale")
            .to_string();
        assert!(
            error.contains("revision 4") && error.contains("expected revision 2"),
            "{error}"
        );
        let error = run_with(Some("4"), &["show"])
            .expect_err("show")
            .to_string();
        assert!(error.contains("--expected-revision"), "{error}");
        let unchanged = std::fs::read_to_string(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!(unchanged, text);
    }

    #[test]
    fn commands_persist_between_invocations() {
        let path = std::env::temp_dir().join(format!("aoto-test-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cli = |args: &[&str]| Cli {
            project: path.clone(),
            live: false,
            expected_revision: None,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["tempo-set", "174"])).expect("tempo");
        assert!(run(&cli(&["clip-set", "1", "1", "Riff"])).is_err());
        run(&cli(&["undo"])).expect("undo");
        let shown = run(&cli(&["show"])).expect("show");
        let _ = std::fs::remove_file(&path);
        assert!(
            shown.contains("\"Bass\"") && shown.contains("120.0"),
            "{shown}"
        );
    }
}
