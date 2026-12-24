//! どの依頼 ([`Request`]) も CLI から実行できること (「GUI でできる操作はすべて CLI でもできる」の CLI 側)。
//!
//! [`arguments`] が、依頼の variant 1 つ 1 つを CLI の書き方にする。`Request` や `Command` に variant を足すと、
//! そこがコンパイルできなくなる。依頼の並びを、その書き方で実際に実行し ([`Rig::step`])、1 つごとに次を確かめる:
//!
//! - CLI が読むと、元の依頼に戻る。
//! - `--live` は、アプリが `App::execute` でその依頼を直に実行したのと同じ状態・同じ答えになる。
//!   保存先は別々のフォルダで、ディスクに書いた中身も同じになる。
//! - ファイルモードは、読むだけ・編集なら起動中のアプリと同じ答えになり、再生と文書の操作なら断る。
//! - ファイルモードが書き換えているファイルは、どの依頼のあとも、起動中のアプリがいま保存したら書く中身と
//!   1 バイトも違わない (途中で中身をそろえ直さないので、履歴の食い違いは次の比較で見つかる)。
//! - 失敗した依頼の前後で、文書もディスクのファイルも変わらない。
//!
//! 実行する並びは 2 通り: variant をすべて 1 度は成功させる決まった表 ([`table`]) と、ランダムな並び。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use aoto_app::{App, Document};
use aoto_core::{
    CommandClass, DeviceKind, Distortion, Filter, Generation, Instrument, ParamId, Session,
};
use aoto_ipc::strategies::any_request;
use aoto_ipc::RequestClass;
use clap::{CommandFactory, ValueEnum};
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
            gesture,
        } => options(*expected_revision, gesture.as_deref())
            .chain(command_arguments(command))
            .collect(),
        Request::Batch {
            commands,
            expected_revision,
            gesture,
        } => options(*expected_revision, gesture.as_deref())
            .chain([
                "batch".to_owned(),
                serde_json::to_string(commands).expect("json"),
            ])
            .collect(),
        Request::New => words(&["new"]),
        Request::Open { path } => words(&["open", &path.to_string_lossy()]),
        Request::Save { path: None } => words(&["save"]),
        Request::Save { path: Some(path) } => words(&["save", &path.to_string_lossy()]),
    }
}

/// サブコマンドの前に置くオプション (`--expected-revision 12 --gesture drag`)。
fn options(
    expected_revision: Option<Revision>,
    gesture: Option<&str>,
) -> impl Iterator<Item = String> + use<'_> {
    let expected = expected_revision
        .into_iter()
        .flat_map(|revision| ["--expected-revision".to_owned(), revision.to_string()]);
    let gesture = gesture
        .into_iter()
        .flat_map(|key| ["--gesture".to_owned(), key.to_owned()]);
    expected.chain(gesture)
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
        Command::DeviceInsert {
            track,
            position,
            kind,
        } => ("device-insert", vec![s(track), s(position), value(kind)]),
        Command::DeviceRemove { track, device } => ("device-remove", vec![s(track), s(device)]),
        Command::DeviceMove {
            track,
            device,
            position,
        } => ("device-move", vec![s(track), s(device), s(position)]),
        Command::DeviceSetBypass {
            track,
            device,
            bypassed,
        } => ("device-set-bypass", vec![s(track), s(device), s(bypassed)]),
        Command::DeviceSetParam {
            track,
            device,
            param,
            value: to,
        } => (
            "device-set-param",
            vec![s(track), s(device), s(param), s(to)],
        ),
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

/// 文書の操作に出てくる場所の名前: 保存できる 2 つ、開けない中身のもの、フォルダがないもの。
/// 実行する側 ([`Side`]) ごとに、別のフォルダの中の場所になる。
const NAMES: [&str; 4] = ["a.aoto", "b.aoto", "garbage.aoto", "no-such-folder/c.aoto"];

/// どの側も最初に開く、デモのプロジェクト。
const SEED: &str = "seed.aoto";

/// ディスクにあるファイル (側のフォルダから見た名前) と、その中身。
type Files = BTreeMap<PathBuf, Vec<u8>>;

/// 依頼を実行する側 1 つぶんのフォルダ。開く・保存する場所は、側ごとに別のファイルになる
/// (同じファイルを順に使うと、片方が書き損ねても、もう片方が書いた中身で隠れる)。
struct Side {
    dir: PathBuf,
}

impl Side {
    fn new(dir: PathBuf) -> Self {
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("garbage.aoto"), "not json").expect("garbage");
        aoto_file::save(&dir.join(SEED), &Session::demo()).expect("seed");
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// 依頼の中の場所 (名前) を、この側のフォルダの中の場所にする。
    fn resolve(&self, request: &Request) -> Request {
        match request {
            Request::Open { path } => Request::Open {
                path: self.dir.join(path),
            },
            Request::Save { path } => Request::Save {
                path: path.as_deref().map(|path| self.dir.join(path)),
            },
            Request::Show | Request::Dispatch { .. } | Request::Batch { .. } | Request::New => {
                request.clone()
            }
        }
    }

    /// エラーの文や文書の場所を、どの側でも同じ書き方にする。
    fn neutral(&self, text: &str) -> String {
        text.replace(&*self.dir.to_string_lossy(), "<side>")
    }

    /// この側のフォルダの下にあるファイルすべて (lock ファイルも) と、その中身。
    fn files(&self) -> Files {
        fn walk(root: &Path, dir: &Path, found: &mut Files) {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, found);
                } else {
                    let name = path.strip_prefix(root).expect("inside").to_owned();
                    found.insert(name, std::fs::read(&path).expect("read"));
                }
            }
        }
        let mut found = Files::new();
        walk(&self.dir, &self.dir, &mut found);
        found
    }

    /// いまのファイルすべて。ただし、依頼の前 (`before`) にはなかった、`locked` の排他のためのファイルは数えない
    /// (失敗した依頼がディスクに残してよいのは、それだけ)。
    fn files_but_a_new_lock(&self, before: &Files, locked: &Path) -> Files {
        let name = locked.file_name().expect("file name").to_string_lossy();
        let lock = locked.with_file_name(format!(".{name}.lock"));
        let lock = lock.strip_prefix(&self.dir).expect("inside");
        let mut now = self.files();
        if !before.contains_key(lock) && now.get(lock).is_some_and(Vec::is_empty) {
            now.remove(lock);
        }
        now
    }
}

/// 文書の、どの側でも同じになるはずの中身 (場所は、側のフォルダから見たもの)。
type Snapshot = (Session, Generation, bool, Option<String>);

fn snapshot(side: &Side, document: &Document) -> Snapshot {
    (
        document.session().clone(),
        document.generation(),
        document.dirty(),
        document
            .path()
            .map(|path| side.neutral(&path.to_string_lossy())),
    )
}

/// 保存したら書かれる中身。
fn saved_form(session: &Session) -> Vec<u8> {
    aoto_file::format::encode(session)
        .expect("encode")
        .into_bytes()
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

const FIX: &str =
    "状態を変える経路は aoto_app::App::execute だけです。CLI (crates/aoto-cli/src/main.rs) は \
    依頼を作って aoto_app::execute_on_file か起動中のアプリに渡すだけにし、ここで見つかった違いは \
    crates/aoto-app か、CLI の書き方 (parity.rs の arguments) を直してください。";

/// 同じ依頼を 3 通りに実行する台: 起動中のアプリへの `aoto --live`、手本の `App::execute`、
/// プロジェクトファイルへの `aoto --project`。どれも同じ中身 (デモ) から始め、別々のフォルダを使う。
struct Rig {
    live: LiveApp,
    live_side: Side,
    direct: App,
    direct_side: Side,
    file_side: Side,
    /// ファイルモードが書き換えているプロジェクトファイル。アプリが別のプロジェクトに替わるたびに、別のファイルにする。
    file: PathBuf,
    files_used: usize,
    _workspace: Workspace,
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
        Self { dir }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn start() -> Self {
        let workspace = Workspace::new();
        let side = |name: &str| Side::new(workspace.dir.join(name));
        let (live_side, direct_side, file_side) = (side("live"), side("direct"), side("file"));
        let live = LiveApp::start(workspace.dir.join("app.sock"));
        let mut direct = App::new(Session::default(), |_| {});

        let open = Request::Open { path: SEED.into() };
        let on_live = arguments(&live_side.resolve(&open));
        run_with(&cli(&["--live"], &on_live), &live.socket).expect("open");
        direct.execute(&direct_side.resolve(&open)).expect("open");
        let mut rig = Self {
            live,
            live_side,
            direct,
            direct_side,
            file: file_side.path(SEED),
            file_side,
            files_used: 0,
            _workspace: workspace,
        };
        rig.follow(Some(&open));
        rig
    }

    /// アプリが別のプロジェクトに替わったので、ファイルモードも別のファイルで続ける。
    /// 開いたのなら、アプリが開いたファイルの写し。新規なら、まだないファイル (空のプロジェクトとして読まれる)。
    /// アプリのメモリの中身は写さない: そろえ直すと、ファイルモードが書き損ねた履歴が隠れる。
    fn follow(&mut self, opened: Option<&Request>) {
        self.files_used += 1;
        self.file = self
            .file_side
            .path(&format!("project-{}.aoto", self.files_used));
        if let Some(Request::Open { path }) = opened.map(|open| self.live_side.resolve(open)) {
            std::fs::copy(path, &self.file).expect("copy");
        }
    }

    /// ファイルモードのファイルの、いまの中身。まだなければ、空のプロジェクトを保存したときの中身。
    fn file_bytes(&self) -> Vec<u8> {
        std::fs::read(&self.file).unwrap_or_else(|_| saved_form(&Session::default()))
    }

    /// 依頼を 1 つ、3 通りに実行して比べる。返すのは、起動中のアプリで通ったかどうか。
    fn step(&mut self, request: &Request) -> Result<bool, TestCaseError> {
        let on_live = self.live_side.resolve(request);
        let arguments = arguments(&on_live);
        let on_app = cli(&["--live"], &arguments);

        // CLI が読むと、元の依頼に戻る。
        let read = super::request(&on_app, std::io::empty()).and_then(absolute_paths);
        prop_assert_eq!(read.expect("request"), on_live, "{:?}\n{}", arguments, FIX);

        // --live は、App::execute で直に実行したのと同じ。保存先は別々で、書いた中身は同じ。
        let before = (
            self.live.app().document().clone(),
            self.direct.document().clone(),
            self.live_side.files(),
        );
        let from_cli = run_with(&on_app, &self.live.socket)
            .map_err(|error| self.live_side.neutral(&error.to_string()));
        let on_direct = self.direct_side.resolve(request);
        let expected = match aoto_app::response(&self.direct.execute(&on_direct)) {
            Response::Ok(answer) => Ok(serde_json::to_string_pretty(&answer.view).expect("json")),
            Response::Error(failure) => Err(self.direct_side.neutral(&failure.to_string())),
        };
        prop_assert_eq!(&from_cli, &expected, "aoto --live {:?}\n{}", arguments, FIX);
        let on_live_now = self.live.app().document().clone();
        prop_assert_eq!(
            snapshot(&self.live_side, &on_live_now),
            snapshot(&self.direct_side, self.direct.document()),
            "aoto --live {:?}\n{}",
            arguments,
            FIX
        );
        let live_files = self.live_side.files();
        prop_assert_eq!(
            &live_files,
            &self.direct_side.files(),
            "aoto --live {:?}: ディスクに書いた中身が違います\n{}",
            arguments,
            FIX
        );
        if from_cli.is_err() {
            // 失敗した依頼は、文書もディスクも変えない。
            prop_assert_eq!(&on_live_now, &before.0, "aoto --live {:?}", arguments);
            prop_assert_eq!(self.direct.document(), &before.1, "{:?}", arguments);
            prop_assert_eq!(&live_files, &before.2, "aoto --live {:?}", arguments);
        }

        // ファイルモード。
        let file_arg = self.file.to_string_lossy().into_owned();
        let on_file = cli(
            &["--project", &file_arg],
            &self::arguments(&self.file_side.resolve(request)),
        );
        let disk = self.file_side.files();
        let from_file = run_with(&on_file, &self.live.socket)
            .map_err(|error| self.file_side.neutral(&error.to_string()));
        match request.class() {
            RequestClass::Read | RequestClass::Command(CommandClass::Edit) => {
                prop_assert_eq!(
                    from_file.as_deref().map(saved_part),
                    from_cli.as_deref().map(saved_part),
                    "aoto {:?}: ファイルに対する結果が、起動中のアプリに対する結果と違います\n{}",
                    arguments,
                    FIX
                );
            }
            RequestClass::Command(CommandClass::Runtime) | RequestClass::Document => {
                let error = from_file
                    .as_ref()
                    .expect_err("ファイルに対して実行できてしまいました");
                prop_assert!(error.contains("--live"), "{:?}: {}", arguments, error);
            }
        }
        if from_file.is_err() {
            // 失敗した依頼の前後で、ディスクは 1 バイトも変わらない (増えてよいのは、そのファイルの排他のためのファイルだけ)。
            prop_assert_eq!(
                self.file_side.files_but_a_new_lock(&disk, &self.file),
                disk,
                "aoto {:?}: 失敗したのに、ディスクのファイルが変わりました\n{}",
                arguments,
                FIX
            );
        }

        let passed = from_cli.is_ok();
        match request {
            Request::New if passed => self.follow(None),
            Request::Open { .. } if passed => self.follow(Some(request)),
            Request::Save { .. } if passed => {
                // 起動中のアプリが実際に書いたファイルも、ファイルモードのファイルと同じ中身。
                let saved = on_live_now.path().expect("saved somewhere");
                prop_assert_eq!(
                    std::fs::read(saved).expect("read"),
                    self.file_bytes(),
                    "aoto --live {:?}: 保存した中身が、ファイルモードで書いた中身と違います\n{}",
                    arguments,
                    FIX
                );
            }
            Request::Show
            | Request::Dispatch { .. }
            | Request::Batch { .. }
            | Request::New
            | Request::Open { .. }
            | Request::Save { .. } => {}
        }
        // どの依頼のあとも (編集の直後も、失敗した依頼のあとも)、ファイルモードのファイルは、
        // 起動中のアプリがいま保存したら書く中身と 1 バイトも違わない。
        prop_assert_eq!(
            String::from_utf8_lossy(&self.file_bytes()).into_owned(),
            String::from_utf8_lossy(&saved_form(on_live_now.session())).into_owned(),
            "aoto {:?}: ファイルモードが書いた中身 (履歴を含む) が、起動中のアプリの中身と違います\n{}",
            arguments,
            FIX
        );
        Ok(passed)
    }
}

/// 依頼の variant (CLI のサブコマンドの名前)。保存は、場所を言うかどうかで分ける。
/// 名前は「それ以外」の腕がない `match` ([`command_arguments`]) から来るので、variant を足すと名前も増える。
fn variant(request: &Request) -> String {
    match request {
        Request::Show => "show".to_owned(),
        Request::Dispatch { command, .. } => command_arguments(command).remove(0),
        Request::Batch { .. } => "batch".to_owned(),
        Request::New => "new".to_owned(),
        Request::Open { .. } => "open".to_owned(),
        Request::Save { path: None } => "save".to_owned(),
        Request::Save { path: Some(_) } => "save <path>".to_owned(),
    }
}

/// 決まった依頼の並びと、それぞれが通るかどうか。どの variant も 1 度は通り、失敗する依頼も挟まる。
/// 空のプロジェクトから始めて、トラック 1・シーン 1・そのクリップとノートを作りながら進む。
fn table() -> Vec<(Request, bool)> {
    fn last<T: ValueEnum>(values: &[T]) -> T {
        values.last().cloned().expect("a value")
    }
    let ok = |command| (dispatch(command), true);
    let no = |command| (dispatch(command), false);
    let (track, scene, clip, note) = (1.into(), 1.into(), 1.into(), 1.into());
    let save = |name: Option<&str>| Request::Save {
        path: name.map(PathBuf::from),
    };
    let open = |name: &str| Request::Open { path: name.into() };
    let bass = || Command::TrackAdd {
        name: "Bass".to_owned(),
    };
    let note_add = || Command::NoteAdd {
        track,
        scene: clip,
        pitch: 60,
        start: 0.0,
        length: 1.0,
        velocity: 100,
    };
    vec![
        (Request::New, true),
        (save(None), false),
        (Request::Show, true),
        ok(bass()),
        no(Command::Redo),
        ok(Command::TrackRename {
            track,
            name: "Sub".to_owned(),
        }),
        ok(Command::tune(track, ParamId::GainDb, -3.0)),
        ok(Command::tune(track, ParamId::DriveDb, 6.0)),
        ok(Command::tune(
            track,
            ParamId::Instrument,
            last(Instrument::value_variants()),
        )),
        ok(Command::tune(
            track,
            ParamId::Distortion,
            last(Distortion::value_variants()),
        )),
        ok(Command::tune(track, ParamId::CrushBits, 8)),
        ok(Command::tune(track, ParamId::CrushRateHz, 8000.0)),
        ok(Command::tune(
            track,
            ParamId::Filter,
            last(Filter::value_variants()),
        )),
        ok(Command::tune(track, ParamId::CutoffHz, 800.0)),
        ok(Command::tune(track, ParamId::Resonance, 0.5)),
        ok(Command::DeviceInsert {
            track,
            position: 2,
            kind: DeviceKind::Filter,
        }),
        ok(Command::DeviceMove {
            track,
            device: 2.into(),
            position: 6,
        }),
        ok(Command::DeviceSetBypass {
            track,
            device: 6.into(),
            bypassed: true,
        }),
        ok(Command::DeviceRemove {
            track,
            device: 6.into(),
        }),
        no(Command::DeviceRemove {
            track,
            device: 1.into(),
        }),
        ok(Command::SceneAdd {
            name: "Intro".to_owned(),
        }),
        ok(Command::ClipSet {
            track,
            scene,
            name: "A".to_owned(),
        }),
        ok(Command::ClipSetLength {
            track,
            scene: clip,
            beats: 8.0,
        }),
        ok(note_add()),
        ok(Command::NoteMove {
            track,
            scene: clip,
            note,
            pitch: 62,
            start: 1.0,
        }),
        ok(Command::NoteSetLength {
            track,
            scene: clip,
            note,
            length: 2.0,
        }),
        ok(Command::NoteSetVelocity {
            track,
            scene: clip,
            note,
            velocity: 90,
        }),
        ok(Command::NoteRemove {
            track,
            scene: clip,
            note,
        }),
        ok(note_add()),
        ok(Command::NotesClear { track, scene: clip }),
        ok(Command::ClipLaunch { track, scene: clip }),
        ok(Command::SceneLaunch { scene }),
        ok(Command::TrackStop { track }),
        no(Command::SceneLaunch { scene: 99.into() }),
        ok(Command::TempoSet { bpm: 140.0 }),
        (
            Request::Dispatch {
                command: Command::TempoSet { bpm: 150.0 },
                expected_revision: Some(0.into()),
                gesture: None,
            },
            false,
        ),
        ok(Command::Undo),
        ok(Command::Redo),
        // 同じ合言葉で続けた書き換えは 1 段にまとまり、Undo 1 回で両方戻る。
        (gesture(Command::TempoSet { bpm: 141.0 }, "tempo"), true),
        (gesture(Command::TempoSet { bpm: 142.0 }, "tempo"), true),
        ok(Command::Undo),
        (gesture(Command::Undo, "tempo"), false),
        (gesture(Command::TempoSet { bpm: 143.0 }, ""), false),
        // まとめて実行する。途中で通らないコマンドがあれば、何も変わらない。
        (
            batch(vec![
                Command::TempoSet { bpm: 144.0 },
                note_add(),
                Command::tune(track, ParamId::GainDb, -9.5),
            ]),
            true,
        ),
        (
            batch(vec![
                Command::TempoSet { bpm: 145.0 },
                Command::TrackRemove { track: 99.into() },
            ]),
            false,
        ),
        (batch(vec![Command::Undo]), false),
        (batch(Vec::new()), false),
        ok(Command::Undo),
        ok(Command::ClipClear { track, scene: clip }),
        ok(bass()),
        ok(Command::TrackRemove { track: 2.into() }),
        no(Command::TrackRemove { track: 99.into() }),
        (save(Some("a.aoto")), true),
        ok(Command::TempoSet { bpm: 150.0 }),
        (save(None), true),
        (save(Some("no-such-folder/c.aoto")), false),
        (open("missing.aoto"), false),
        (open("garbage.aoto"), false),
        (open("a.aoto"), true),
        // 開き直しても、履歴は続いている。
        ok(Command::Undo),
        (Request::New, true),
    ]
}

fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected_revision: None,
        gesture: None,
    }
}

fn gesture(command: Command, key: &str) -> Request {
    Request::Dispatch {
        command,
        expected_revision: None,
        gesture: Some(key.to_owned()),
    }
}

fn batch(commands: Vec<Command>) -> Request {
    Request::Batch {
        commands,
        expected_revision: None,
        gesture: None,
    }
}

#[test]
fn every_variant_runs_at_least_once_from_the_cli_with_the_same_bytes_on_disk() {
    let mut rig = Rig::start();
    let mut passed = BTreeSet::new();
    for (request, passes) in table() {
        let result = rig.step(&request);
        let outcome = result.unwrap_or_else(|error| panic!("{request:?}: {error}"));
        assert_eq!(
            outcome, passes,
            "{request:?}: 表 (parity.rs の table) の、通る・通らないと違います"
        );
        if outcome {
            passed.insert(variant(&request));
        }
    }
    // render は依頼ではない (`show` で見せてもらって、CLI が書き出す)。
    let every: BTreeSet<String> = Cli::command()
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        .filter(|name| name != "render")
        .chain(["save <path>".to_owned()])
        .collect();
    let missing: Vec<&String> = every.difference(&passed).collect();
    assert!(
        missing.is_empty(),
        "決まった表に、通る行がない variant があります: {missing:?}\n\
         crates/aoto-cli/src/parity.rs の table に、その依頼が通る行を足してください \
         (通るための準備の行も。表は上から順に実行されます)。"
    );
    assert_eq!(passed, every, "サブコマンドにない名前の行があります");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn every_request_runs_from_the_cli_like_the_executor_and_file_mode_agrees_with_the_running_app(
        requests in prop::collection::vec(
            any_request(NAMES.iter().map(PathBuf::from).collect()), 0..24
        ),
    ) {
        let mut rig = Rig::start();
        for request in &requests {
            rig.step(request)?;
        }
    }
}
