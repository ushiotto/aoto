//! どの依頼 ([`Request`]) も CLI から実行できること (「GUI でできる操作はすべて CLI でもできる」の CLI 側)。
//!
//! [`arguments`] が、依頼の variant 1 つ 1 つを CLI の書き方にする。`Request` や `Command` に variant を足すと、
//! そこがコンパイルできなくなる。ランダムな依頼の並びを、その書き方で実際に実行し、次を確かめる:
//!
//! - CLI が読むと、元の依頼に戻る。
//! - `--live` は、アプリが `App::execute` でその依頼を直に実行したのと同じ状態・同じ答えになる。
//! - ファイルモードは、読むだけ・編集なら起動中のアプリと同じ答えになり、再生と文書の操作なら何も変えずに断る。

use std::sync::{Arc, Mutex, MutexGuard};

use aoto_app::App;
use aoto_core::{CommandClass, Session};
use aoto_ipc::strategies::any_request;
use aoto_ipc::RequestClass;
use clap::ValueEnum;
use proptest::prelude::*;

use super::*;

/// 依頼を、それを実行する CLI の引数にする。「それ以外」の腕を書かない:
/// variant を足したら、CLI での書き方をここに足す (CLI に無ければ、`Action` にサブコマンドを足す)。
fn arguments(request: &Request) -> Vec<String> {
    let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
    match request {
        Request::Show => words(&["show"]),
        Request::Dispatch {
            command,
            expected_revision,
        } => expected_revision
            .iter()
            .flat_map(|revision| ["--expected-revision".to_owned(), revision.to_string()])
            .chain(command_arguments(command))
            .collect(),
        Request::New => words(&["new"]),
        Request::Open { path } => words(&["open", &path.to_string_lossy()]),
        Request::Save { path: None } => words(&["save"]),
        Request::Save { path: Some(path) } => words(&["save", &path.to_string_lossy()]),
    }
}

/// enum の値の、CLI での名前。
fn value(choice: &impl ValueEnum) -> String {
    choice
        .to_possible_value()
        .expect("no value is skipped")
        .get_name()
        .to_owned()
}

/// 引数 1 つの、CLI での書き方。
fn s(value: &impl ToString) -> String {
    value.to_string()
}

/// コマンドを、サブコマンドと引数にする。引数の順は `crates/aoto-core/src/command.rs` の項目の順。
fn command_arguments(command: &Command) -> Vec<String> {
    let (name, values): (&str, Vec<String>) = match command {
        Command::TrackAdd { name } => ("track-add", vec![name.clone()]),
        Command::TrackRemove { track } => ("track-remove", vec![s(track)]),
        Command::TrackRename { track, name } => ("track-rename", vec![s(track), name.clone()]),
        Command::TrackSetGain { track, db } => ("track-set-gain", vec![s(track), s(db)]),
        Command::TrackSetDrive { track, db } => ("track-set-drive", vec![s(track), s(db)]),
        Command::TrackSetInstrument { track, instrument } => {
            ("track-set-instrument", vec![s(track), value(instrument)])
        }
        Command::TrackSetDistortion { track, distortion } => {
            ("track-set-distortion", vec![s(track), value(distortion)])
        }
        Command::TrackSetCrushBits { track, bits } => {
            ("track-set-crush-bits", vec![s(track), s(bits)])
        }
        Command::TrackSetCrushRate { track, hz } => ("track-set-crush-rate", vec![s(track), s(hz)]),
        Command::TrackSetFilter { track, filter } => {
            ("track-set-filter", vec![s(track), value(filter)])
        }
        Command::TrackSetCutoff { track, hz } => ("track-set-cutoff", vec![s(track), s(hz)]),
        Command::TrackSetResonance { track, amount } => {
            ("track-set-resonance", vec![s(track), s(amount)])
        }
        Command::TrackStop { track } => ("track-stop", vec![s(track)]),
        Command::SceneAdd { name } => ("scene-add", vec![name.clone()]),
        Command::SceneLaunch { scene } => ("scene-launch", vec![s(scene)]),
        Command::ClipSet { track, scene, name } => {
            ("clip-set", vec![s(track), s(scene), name.clone()])
        }
        Command::ClipClear { track, scene } => ("clip-clear", vec![s(track), s(scene)]),
        Command::ClipSetLength {
            track,
            scene,
            beats,
        } => ("clip-set-length", vec![s(track), s(scene), s(beats)]),
        Command::NoteAdd {
            track,
            scene,
            pitch,
            start,
            length,
            velocity,
        } => (
            "note-add",
            vec![
                s(track),
                s(scene),
                s(pitch),
                s(start),
                s(length),
                s(velocity),
            ],
        ),
        Command::NoteRemove { track, scene, note } => {
            ("note-remove", vec![s(track), s(scene), s(note)])
        }
        Command::NoteMove {
            track,
            scene,
            note,
            pitch,
            start,
        } => (
            "note-move",
            vec![s(track), s(scene), s(note), s(pitch), s(start)],
        ),
        Command::NoteSetLength {
            track,
            scene,
            note,
            length,
        } => (
            "note-set-length",
            vec![s(track), s(scene), s(note), s(length)],
        ),
        Command::NoteSetVelocity {
            track,
            scene,
            note,
            velocity,
        } => (
            "note-set-velocity",
            vec![s(track), s(scene), s(note), s(velocity)],
        ),
        Command::NotesClear { track, scene } => ("notes-clear", vec![s(track), s(scene)]),
        Command::ClipLaunch { track, scene } => ("clip-launch", vec![s(track), s(scene)]),
        Command::TempoSet { bpm } => ("tempo-set", vec![s(bpm)]),
        Command::Undo => ("undo", vec![]),
        Command::Redo => ("redo", vec![]),
    };
    // `-` で始まる引数 (負の数) がオプションと読まれないよう、その前に `--` を置く (画面の下に出る行と同じ)。
    let separator = values.iter().any(|value| value.starts_with('-'));
    std::iter::once(name.to_owned())
        .chain(separator.then(|| "--".to_owned()))
        .chain(values)
        .collect()
}

/// 起動中のアプリの代わり。アプリ本体 (`apps/desktop/src-tauri` の `serve_cli`) と同じつなぎ方で、
/// 届いた依頼を `App::execute` に渡す。ウィンドウも音声デバイスも持たない。
struct LiveApp {
    socket: PathBuf,
    app: Arc<Mutex<App>>,
    _server: aoto_ipc::Server,
}

impl LiveApp {
    fn start(socket: PathBuf) -> Self {
        let app = Arc::new(Mutex::new(App::new(Session::default(), |_| {})));
        let server = aoto_ipc::serve(&socket, {
            let app = Arc::clone(&app);
            move |request| {
                let result = app.lock().expect("lock").execute(&request);
                aoto_app::response(&result)
            }
        })
        .expect("serve");
        Self {
            socket,
            app,
            _server: server,
        }
    }

    fn app(&self) -> MutexGuard<'_, App> {
        self.app.lock().expect("lock")
    }
}

/// テスト 1 回ぶんの作業フォルダ。
struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aoto-cli-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("garbage.aoto"), "not json").expect("garbage");
        Self { dir }
    }

    /// 文書の操作に出てくる場所: 保存できる 2 つ、開けない中身のもの、フォルダがないもの。
    fn paths(&self) -> Vec<PathBuf> {
        ["a.aoto", "b.aoto", "garbage.aoto", "no-such-folder/c.aoto"]
            .iter()
            .map(|name| self.dir.join(name))
            .collect()
    }

    /// 生成器に渡す、作業フォルダを決める前の名前。
    fn placeholders() -> Vec<PathBuf> {
        (0..4)
            .map(|index| PathBuf::from(index.to_string()))
            .collect()
    }

    /// 依頼の中の仮の名前を、この作業フォルダの場所にする。
    fn resolve(&self, request: Request) -> Request {
        let real = |placeholder: &Path| {
            let index: usize = placeholder
                .to_str()
                .and_then(|name| name.parse().ok())
                .expect("placeholder");
            self.paths()[index].clone()
        };
        match request {
            Request::Open { path } => Request::Open { path: real(&path) },
            Request::Save { path } => Request::Save {
                path: path.as_deref().map(real),
            },
            Request::Show | Request::Dispatch { .. } | Request::New => request,
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn cli(target: &[&str], arguments: &[String]) -> Cli {
    let words = std::iter::once("aoto")
        .chain(target.iter().copied())
        .chain(arguments.iter().map(String::as_str));
    Cli::try_parse_from(words).unwrap_or_else(|error| {
        panic!(
            "CLI が読めない書き方です: {arguments:?}\n{error}\n\
             crates/aoto-cli/src/parity.rs の arguments / command_arguments を、CLI の書き方に合わせてください。"
        )
    })
}

/// CLI の出力から、プロジェクトと revision だけを取り出す (再生の状態は、起動中のアプリにしかない)。
fn saved_part(output: &str) -> serde_json::Value {
    let mut json: serde_json::Value = serde_json::from_str(output).expect("json");
    json["runtime"].take();
    json
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn every_request_runs_from_the_cli_like_the_executor_and_file_mode_agrees_with_the_running_app(
        requests in prop::collection::vec(any_request(Workspace::placeholders()), 0..24),
    ) {
        const FIX: &str = "状態を変える経路は aoto_app::App::execute だけです。CLI (crates/aoto-cli/src/main.rs) は \
            依頼を作って aoto_app::execute_on_file か起動中のアプリに渡すだけにし、ここで見つかった違いは \
            crates/aoto-app か、CLI の書き方 (parity.rs の arguments) を直してください。";
        let workspace = Workspace::new();
        let file = workspace.dir.join("file.aoto");
        let seed = workspace.dir.join("seed.aoto");
        let file_arg = file.to_string_lossy().into_owned();
        aoto_file::save(&seed, &Session::demo()).expect("seed");
        std::fs::copy(&seed, &file).expect("copy");

        // 起動中のアプリ、それと同じ依頼を直に実行する手本、プロジェクトファイルを、同じ中身から始める。
        let live = LiveApp::start(workspace.dir.join("app.sock"));
        let mut direct = App::new(Session::default(), |_| {});
        let open = Request::Open { path: seed.clone() };
        run_with(&cli(&["--live"], &arguments(&open)), &live.socket).expect("open");
        direct.execute(&open).expect("open");

        for request in requests.into_iter().map(|request| workspace.resolve(request)) {
            let arguments = arguments(&request);
            let on_app = cli(&["--live"], &arguments);
            let on_file = cli(&["--project", &file_arg], &arguments);

            // CLI が読むと、元の依頼に戻る。
            let read = absolute_paths(super::request(&on_app.action, on_app.expected_revision));
            prop_assert_eq!(read.expect("request"), request.clone(), "{:?}\n{}", arguments, FIX);

            // --live は、App::execute で直に実行したのと同じ。
            let from_cli = run_with(&on_app, &live.socket).map_err(|error| error.to_string());
            let expected = match aoto_app::response(&direct.execute(&request)) {
                Response::Ok(answer) => {
                    Ok(serde_json::to_string_pretty(&answer.view).expect("json"))
                }
                Response::Error(failure) => Err(failure.to_string()),
            };
            prop_assert_eq!(&from_cli, &expected, "aoto --live {:?}\n{}", arguments, FIX);
            let on_live = live.app().document().clone();
            prop_assert_eq!(
                &on_live, direct.document(), "aoto --live {:?}\n{}", arguments, FIX
            );

            // ファイルモード。
            let before = std::fs::read(&file).expect("read");
            let from_file = run_with(&on_file, &live.socket).map_err(|error| error.to_string());
            match request.class() {
                RequestClass::Read | RequestClass::Command(CommandClass::Edit) => {
                    prop_assert_eq!(
                        from_file.as_deref().map(saved_part),
                        from_cli.as_deref().map(saved_part),
                        "aoto {:?}: ファイルに対する結果が、起動中のアプリに対する結果と違います\n{}",
                        arguments, FIX
                    );
                }
                RequestClass::Command(CommandClass::Runtime) | RequestClass::Document => {
                    let error = from_file.expect_err("ファイルに対して実行できてしまいました");
                    prop_assert!(error.contains("--live"), "{:?}: {}", arguments, error);
                    prop_assert_eq!(std::fs::read(&file).expect("read"), before, "{:?}", arguments);
                }
            }
            if request.class() == RequestClass::Document && from_cli.is_ok() {
                // アプリが別のプロジェクトに替わったら、ファイルのほうも同じ中身にして続ける。
                aoto_file::save(&file, live.app().document().session()).expect("sync");
            }
        }

        // 最後にアプリを保存すると、ファイルモードで書き続けたファイルと同じ中身になる。
        let saved = workspace.dir.join("live.aoto");
        let save = Request::Save { path: Some(saved.clone()) };
        run_with(&cli(&["--live"], &arguments(&save)), &live.socket).expect("save");
        prop_assert_eq!(
            std::fs::read_to_string(&saved).expect("read"),
            std::fs::read_to_string(&file).expect("read"),
            "{}", FIX
        );
    }
}
