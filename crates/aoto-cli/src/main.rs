//! `aoto` CLI。サブコマンドは `aoto_core::Command` そのもの (flatten) なので、
//! コアにコマンドを足せば CLI にも必ず現れる。出力は常に JSON。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aoto_audiofile::{Format, WavWriter};
use aoto_core::{
    ClipRef, Command, CommandClass, Launch, Project, ProjectView, Revision, Runtime, SceneRef,
    TrackRef,
};
use aoto_engine::{render_blocks, Stats};
use aoto_ipc::{Request, Response};
use clap::{Parser, Subcommand};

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
    #[error("cannot reach the running aoto app at {}: {source}", path.display())]
    AppUnreachable {
        path: PathBuf,
        source: aoto_ipc::SendError,
    },
    /// 起動中のアプリがリクエストを通さなかった。
    #[error(transparent)]
    App(#[from] aoto_ipc::Failure),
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

fn render(
    project: &Project,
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
    if cli.expected_revision.is_some() && !matches!(cli.action, Action::Command(_)) {
        return Err(CliError::NothingToExpect);
    }
    let view = if cli.live {
        run_live(&cli.action, cli.expected_revision)?
    } else {
        run_file(&cli.project, &cli.action, cli.expected_revision)?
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
        let stats = render(&view.project, &runtime, out, *bars, *sample_rate, *format)?;
        return Ok(serde_json::to_string_pretty(&stats)?);
    }
    Ok(serde_json::to_string_pretty(&view)?)
}

/// プロジェクトファイルに対して実行する。
fn run_file(
    path: &Path,
    action: &Action,
    expected_revision: Option<Revision>,
) -> Result<ProjectView, CliError> {
    if matches!(
        action,
        Action::New | Action::Open { .. } | Action::Save { .. }
    ) {
        return Err(CliError::NeedsLive);
    }
    let Action::Command(command) = action else {
        return Ok(aoto_file::load_or_default(path)?.view());
    };
    // ファイルは再生の状態を持たない。実行しても何も残らないので、黙って成功させずに断る。
    match command.class() {
        CommandClass::Edit => {}
        CommandClass::Runtime => {
            return Err(CliError::PlaybackNeedsLive {
                name: subcommand_name(command),
            })
        }
    }
    // 読んでから保存し終えるまで、ファイルを排他する (同時に動いた別の aoto の変更を消さない)。
    aoto_file::edit(path, |session| {
        session.dispatch_expecting(command, expected_revision)?;
        Ok(session.view())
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

/// 起動中のアプリに送る依頼。
fn live_request(action: &Action, expected_revision: Option<Revision>) -> Result<Request, CliError> {
    Ok(match action {
        Action::Command(command) => Request::Dispatch {
            command: command.clone(),
            expected_revision,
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
fn run_live(action: &Action, expected_revision: Option<Revision>) -> Result<ProjectView, CliError> {
    let request = live_request(action, expected_revision)?;
    let path = aoto_ipc::socket_path();
    match aoto_ipc::send(&path, &request) {
        Ok(Response::Ok(view)) => Ok(view),
        Ok(Response::Error(failure)) => Err(CliError::App(failure)),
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
        live_request(&cli.action, cli.expected_revision).expect("request")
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
        let request = live_request(&parse(&["scene-launch", "1"]), None).expect("request");
        assert_eq!(
            request,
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
