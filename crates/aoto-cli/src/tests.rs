//! CLI のテスト。どの依頼も CLI から実行できることは [`crate::parity`]。

mod files;
mod help;
mod keys;
mod lines;
mod live;
mod render;
mod render_song;

use crate::args::file::FileAction;
use crate::args::help::command;
use crate::args::{request, Action};
use crate::error::CliError;
use crate::live::{follow_stop, follow_take, laid, Progress, Until};
use crate::report::{failure_report, EXIT_FAILED, EXIT_OUTCOME_UNKNOWN};
use crate::run::{absolute_paths, run, run_in, Homes};
use crate::Cli;
use aoto_audiofile::{Format, WavWriter};
use aoto_core::ParamId;
use aoto_core::{ClipParam, Command, MixParam};
use aoto_ipc::{Answer, DocumentId, Expected, Failure, FileIdentity, RecordState, Request};
use clap::{CommandFactory, Parser};
use std::path::{Path, PathBuf};

/// ライブラリは持たせない: テストが、利用者の本物のフォルダに触ることはない。
pub(crate) fn run_with(cli: &Cli, socket: &Path) -> Result<String, CliError> {
    let nowhere = || "this is a test".to_owned();
    let homes = Homes {
        library: Err(nowhere()),
        sounds: Err(nowhere()),
        keys: Err(nowhere()),
    };
    run_in(cli, socket, homes)
}

pub(crate) fn parse(args: &[&str]) -> Action {
    Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
        .expect("parse")
        .action
}

/// 子プロセスを作ることと、フォルダを押さえること (使われていない音声ファイルの隔離、録音のテイク) を、重ねない。
///
/// 子プロセスは、作られてから exec までのあいだ、このプロセスが開いているものをすべて持つ。フォルダの押さえ (`flock`) も
/// そのひとつなので、重なると、隔離は「ほかの aoto が開いている」、録音は「テイクはまだ書いている途中」と断られる。アプリと CLI は子プロセスを作らない。
pub(crate) fn without_children() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// ターミナルに貼り付けたときと同じように、シェル (`bash`。`$'…'` は zsh と同じに読む) に行を語へ分けさせる。
pub(crate) fn shell_words(line: &str) -> Vec<String> {
    let _alone = without_children();
    let output = std::process::Command::new("bash")
        .args(["-c", &format!("printf '%s\\0' {line}")])
        .output()
        .expect("run bash");
    assert!(output.status.success(), "bash could not read: {line}");
    String::from_utf8(output.stdout)
        .expect("utf-8")
        .split_terminator('\0')
        .map(str::to_owned)
        .collect()
}

/// 画面の下に出る行 (apps/desktop/src/logic/cli.ts が作る) を、そのまま実行したときにアプリへ届く依頼。
pub(crate) fn request_from_line(line: &str) -> Request {
    let words = shell_words(line);
    assert_eq!(
        words.first().map(String::as_str),
        Some("aoto"),
        "`aoto` で始まっていません: {line}"
    );
    let cli = Cli::try_parse_from(&words).unwrap_or_else(|error| {
        panic!(
            "画面に出る行を CLI が読めません: {line}\n{error}\n\
             引数の並びは生成された表 (apps/desktop/src/bindings/COMMANDS.ts) から来ます。scripts/gen-types.sh を実行し、\
             引数 1 つの書き方が違うなら apps/desktop/src/logic/cli.ts を直して、\
             apps/desktop で `npx vitest run src/logic/cli.test.ts -u` を実行してください。"
        )
    });
    assert!(
        cli.live,
        "--live がありません (プロジェクトファイルを書き換えてしまいます): {line}"
    );
    absolute_paths(request(&cli, std::io::empty()).expect("request")).expect("request")
}

pub(crate) fn temp(name: &str) -> aoto_cases::Folder {
    aoto_cases::Folder::new(name)
}

pub(crate) fn live(args: &[&str]) -> Cli {
    Cli {
        project: PathBuf::from("project.aoto"),
        live: true,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    }
}

/// `project` を開いた、本物のアプリ (音声デバイスは持たない)。
pub(crate) fn app_with(name: &str, project: &Path) -> crate::parity::LiveApp {
    let app = crate::parity::LiveApp::start(temp(name).with_extension("sock"));
    let open = Request::Open {
        path: project.to_owned(),
        expected: Expected::NOTHING,
    };
    app.app.lock().expect("lock").execute(&open).expect("open");
    app
}

/// `dir` より下の、説明とスクリプト (.md / .sh / .yml)。
pub(crate) fn documents(dir: &Path, found: &mut Vec<PathBuf>) {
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

/// `aoto` に続く語から、依頼を作る (`input` は標準入力)。
pub(crate) fn request_of(args: &[&str], input: &str) -> Result<Request, String> {
    let cli = Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
        .map_err(|error| error.to_string())?;
    request(&cli, input.as_bytes()).map_err(|error| error.to_string())
}
