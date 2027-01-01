//! サーバーの決まりを検査する: 上限を超えた入力は型つきのエラーで断る、黙っている接続がほかを待たせない、
//! ハンドラーは 1 度に 1 つ、どんなバイト列でも panic せず止まらない、止めたら何も残らない。
//!
//! 待ち時間はすべて [`DEADLINE`] で切ってあるので、サーバーが止まるとテストは待ち続けずに落ちる。

#![cfg(test)]

use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aoto_core::{Command, Session};
use aoto_ipc::strategies::dispatch;
use aoto_ipc::{
    call, send, serve, serve_with, Answer, DocumentId, Envelope, Expected, Failure, Greeting,
    Hello, InstanceId, Limits, Request, RequestClass, RequestId, Response, SendError, ServeError,
    Server, PROTOCOL_MADE, PROTOCOL_VERSION,
};
use proptest::collection::vec;
use proptest::prelude::*;

/// これより長く待たされたら、サーバーが止まっているとみなす。
const DEADLINE: Duration = Duration::from_secs(5);
/// 「時間切れにならないこと」を見るテストで使う、[`DEADLINE`] よりずっと長い時間。
const NEVER: Duration = Duration::from_secs(600);

const SHOW: &[u8] = br#"{"request":{"op":"show"}}"#;

struct Fixture {
    path: PathBuf,
    server: Server,
    state: Arc<State>,
    /// ソケットのあるフォルダ。`path` を渡した呼び手が持つときは、ない。
    held: Option<aoto_cases::Held>,
}

/// サーバーの後ろにあるもの (アプリの代わり)。サーバーを止めて起動し直しても、同じものを渡せる。
struct State {
    session: Mutex<Session>,
    /// いまの文書が、何番めか (`new` のたびに進む)。
    generation: AtomicUsize,
    /// ハンドラーが呼ばれた回数。
    calls: AtomicUsize,
    /// そのうち、読むだけでない依頼の回数。応答の通し番号には、これを入れる (呼ばれずに返った応答を見分けるため)。
    runs: AtomicUsize,
    /// いまハンドラーの中にいる数。
    inside: AtomicUsize,
    /// ハンドラーが 2 つ同時に動いたことがあるか。
    overlapped: AtomicBool,
}

impl State {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            session: Mutex::new(Session::demo()),
            generation: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            runs: AtomicUsize::new(0),
            inside: AtomicUsize::new(0),
            overlapped: AtomicBool::new(false),
        })
    }

    fn document(&self) -> DocumentId {
        nth_document(self.generation.load(Ordering::SeqCst))
    }

    /// 画面の「新規」と同じ: サーバーを通さずに、別の文書に替える。
    fn replace_document(&self) {
        *self.session.lock().expect("lock") = Session::default();
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    fn answer(&self, session: &Session) -> Answer {
        Answer {
            playhead: aoto_ipc::Playhead::AT_START,
            reductions: Vec::new(),
            long_sounds: aoto_ipc::LongSounds::default(),
            aftermath: aoto_core::Aftermath::default(),
            view: session.view(),
            path: None,
            dirty: false,
            document: self.document(),
            sequence: self.runs.load(Ordering::SeqCst) as u64,
            recovery: Vec::new(),
            recovery_bytes: 0,
            protection: aoto_ipc::Protection::Protected,
            recovered: None,
            not_reopened: None,
            audio: None,
            job: None,
            started: None,
            files: Box::default(),
        }
    }

    /// デモのプロジェクトを持つアプリの代わり。`open` は、渡された path をそのままエラー文にして返す
    /// (どのリクエストへの応答かを見分けるため)。`new` は、空のプロジェクトの、次の文書に替える。
    fn handle(&self, request: Request) -> Response {
        if self.inside.fetch_add(1, Ordering::SeqCst) != 0 {
            self.overlapped.store(true, Ordering::SeqCst);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        if request.class() != RequestClass::Read {
            self.runs.fetch_add(1, Ordering::SeqCst);
        }
        thread::yield_now();
        let mut s = self.session.lock().expect("lock");
        let rejected = |message: String| {
            Response::Error(Failure::Rejected {
                message,
                why: None,
                app: None,
            })
        };
        let response = match request {
            Request::Show => Response::ok(self.answer(&s)),
            Request::Dispatch {
                command,
                expected,
                gesture,
            } => match s.dispatch_with(&command, expected.revision, gesture.as_deref()) {
                Ok(()) => Response::ok(self.answer(&s)),
                Err(e) => rejected(e.to_string()),
            },
            Request::Batch {
                commands,
                expected,
                gesture,
            } => match s.transact(&commands, expected.revision, gesture.as_deref()) {
                Ok(()) => Response::ok(self.answer(&s)),
                Err(e) => rejected(e.to_string()),
            },
            Request::Touch { .. } => rejected("nothing plays in this test".to_owned()),
            Request::Open { path, .. } => rejected(path.display().to_string()),
            Request::New { .. } => {
                *s = Session::default();
                self.generation.fetch_add(1, Ordering::SeqCst);
                Response::ok(self.answer(&s))
            }
            Request::Save { .. } | Request::Recover { .. } | Request::RecoveryDiscard { .. } => {
                rejected("no files in this test".to_owned())
            }
            Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::Bounce { .. }
            | Request::ClipSlice { .. }
            | Request::TableCut { .. }
            | Request::MidiRead { .. }
            | Request::MidiExport { .. }
            | Request::MidiImport { .. }
            | Request::AssetLocate { .. }
            | Request::AssetVerify
            | Request::AssetUnused
            | Request::SampleOutline { .. }
            | Request::TableOutline { .. }
            | Request::ClipDetail { .. }
            | Request::ClipTempo { .. }
            | Request::LineDetail { .. }
            | Request::AssetPurge { .. }
            | Request::AssetRestore { .. }
            | Request::AssetCollect { .. } => rejected("no files in this test".to_owned()),
            Request::JobStatus { .. } | Request::JobCancel { .. } => {
                rejected("no jobs in this test".to_owned())
            }
            Request::RecordStart { .. }
            | Request::RecordStop { .. }
            | Request::SongRecordStart { .. }
            | Request::SongRecordStop { .. }
            | Request::SongRecordCancel { .. }
            | Request::TakeStatus { .. }
            | Request::TakeList
            | Request::TakeRecover { .. }
            | Request::TakeDiscard { .. } => rejected("no takes in this test".to_owned()),
            Request::PresetSave { .. }
            | Request::PresetList
            | Request::SoundFolders
            | Request::SoundSearch { .. }
            | Request::SoundOutline { .. }
            | Request::SoundTempo { .. }
            | Request::Export { .. }
            | Request::PresetLoad { .. }
            | Request::PresetRename { .. }
            | Request::PresetDelete { .. }
            | Request::LibrarySet { .. }
            | Request::Keys
            | Request::KeysSet { .. }
            | Request::KeysReset { .. }
            | Request::SoundFolderAdd { .. }
            | Request::SoundFolderRemove { .. }
            | Request::SoundScan { .. } => rejected("no library in this test".to_owned()),
            Request::Quit { .. } => rejected("this test never quits".to_owned()),
            Request::AudioStatus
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
            | Request::SoundPlay { .. }
            | Request::SoundStop
            | Request::MeterReset
            | Request::SoundPlaySet { .. } => rejected("no audio in this test".to_owned()),
        };
        self.inside.fetch_sub(1, Ordering::SeqCst);
        response
    }
}

/// このテストのサーバーが持つ、`n` 番めの文書の名前。
fn nth_document(n: usize) -> DocumentId {
    DocumentId::named(format!("the session of this test, document {n}").as_bytes())
}

/// 最初の文書の名前。
fn document() -> DocumentId {
    nth_document(0)
}

/// 手本: 依頼を 1 つずつ 1 度だけ実行した [`Session`]。
///
/// 手もとの表示には、送らない覚え書き (`Runtime` の `serde(skip)` の項目) も入っているので、受け取ったものとそのまま比べると、
/// 正しい応答でも食い違う。`Session` を外から見えなくして、比べるものは、応答と同じく JSON を通ったものしか取り出せないようにする。
mod oracle {
    use super::{document, Answer, Command, Response, Session};
    use aoto_core::{CommandError, ProjectView, Revision};

    pub struct Oracle(Session);

    impl Oracle {
        pub fn demo() -> Self {
            Self(Session::demo())
        }

        pub fn dispatch_with(
            &mut self,
            command: &Command,
            expected: Option<Revision>,
            gesture: Option<&str>,
        ) -> Result<(), CommandError> {
            self.0.dispatch_with(command, expected, gesture)
        }

        /// 最初の文書についての、届くはずの応答。通し番号は、それまでに実行した、読むだけでない依頼の数。
        pub fn answer(&self, sequence: usize) -> Answer {
            let sent = Response::ok(Answer {
                playhead: aoto_ipc::Playhead::AT_START,
                reductions: Vec::new(),
                long_sounds: aoto_ipc::LongSounds::default(),
                aftermath: aoto_core::Aftermath::default(),
                view: self.0.view(),
                path: None,
                dirty: false,
                document: document(),
                sequence: sequence as u64,
                recovery: Vec::new(),
                recovery_bytes: 0,
                protection: aoto_ipc::Protection::Protected,
                recovered: None,
                not_reopened: None,
                audio: None,
                job: None,
                started: None,
                files: Box::default(),
            });
            let line = serde_json::to_string(&sent).expect("json");
            match serde_json::from_str(&line).expect("json") {
                Response::Ok(received) => *received,
                Response::Error(failure) => panic!("{failure}"),
            }
        }

        /// 届くはずの表示。
        pub fn view(&self) -> ProjectView {
            self.answer(0).view
        }
    }
}
use oracle::Oracle;

fn socket() -> aoto_cases::Held {
    aoto_cases::Folder::new("server").holding("app.sock")
}

fn start(limits: Limits) -> Fixture {
    let socket = socket();
    let mut fixture = start_at(socket.to_path_buf(), limits, State::new());
    fixture.held = Some(socket);
    fixture
}

/// `path` で、`state` を後ろに持つサーバーを始める。
fn start_at(path: PathBuf, limits: Limits, state: Arc<State>) -> Fixture {
    let server = serve_with(&path, limits, {
        let state = Arc::clone(&state);
        move |request| state.handle(request)
    })
    .expect("serve");
    Fixture {
        path,
        server,
        state,
        held: None,
    }
}

impl Fixture {
    /// ハンドラーが呼ばれた回数。
    fn calls(&self) -> usize {
        self.state.calls.load(Ordering::SeqCst)
    }

    /// 読むだけでない依頼が実行された回数。
    fn runs(&self) -> usize {
        self.state.runs.load(Ordering::SeqCst)
    }

    /// 止める。スレッドが panic していたら落ちる。
    fn stop(self) {
        let started = Instant::now();
        self.server
            .shutdown()
            .expect("サーバーのスレッドが panic した");
        assert!(started.elapsed() < DEADLINE, "止まるのが遅い");
        assert!(
            !self.state.overlapped.load(Ordering::SeqCst),
            "ハンドラーが同時に 2 つ動いた"
        );
        assert!(!self.path.exists(), "ソケットファイルが残っている");
    }
}

/// 生のバイト列を送れるクライアント。
struct Client {
    reader: BufReader<UnixStream>,
    /// 版を交わしたときに、サーバーが名乗った名前。
    instance: Option<InstanceId>,
}

impl Client {
    /// 接続して、版を交わす。
    fn connect(fixture: &Fixture) -> Self {
        Self::connect_to(&fixture.path)
    }

    fn connect_to(path: &Path) -> Self {
        let mut client = Self::raw_to(path);
        client.line(&hello(PROTOCOL_VERSION));
        let greeting = client.text().expect("greeting");
        let Ok(Greeting::Hello(theirs)) = serde_json::from_str(&greeting) else {
            panic!("サーバーは、版で答えるはず: {greeting}");
        };
        assert_eq!(theirs.protocol, PROTOCOL_VERSION, "同じ版で答えるはず");
        assert!(theirs.instance.is_some(), "待ち受けの名前を名乗るはず");
        client.instance = theirs.instance;
        client
    }

    /// 接続するだけ。版は交わさない。
    fn raw(fixture: &Fixture) -> Self {
        Self::raw_to(&fixture.path)
    }

    fn raw_to(path: &Path) -> Self {
        let stream = UnixStream::connect(path).expect("connect");
        // サーバーがもう閉じていると設定できない (macOS) が、そのときは読み書きが待たずに戻る。
        let _ = stream.set_read_timeout(Some(DEADLINE));
        let _ = stream.set_write_timeout(Some(DEADLINE));
        Self {
            reader: BufReader::new(stream),
            instance: None,
        }
    }

    /// 1 行読む (改行は除く)。サーバーが接続を閉じていたら `None`。時間内に何も来なければ落ちる。
    fn text(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(line.trim_end_matches('\n').to_owned()),
            // 読まれなかった分を残してサーバーが閉じると、OS によってはこう見える。
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => None,
            Err(e) => panic!("サーバーが {DEADLINE:?} のあいだ応答も切断もしない: {e}"),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.reader.get_mut().write_all(bytes)
    }

    fn line(&mut self, bytes: &[u8]) {
        // 1 行と改行を、1 度の書き込みで送る。分けて書くと、長すぎる 1 行を読んだサーバーが、改行を待たずに断って
        // 閉じることがあり、そのあとの改行の書き込みが BrokenPipe で落ちる (どちらが先かは、時間しだい)。
        self.write(&[bytes, b"\n"].concat()).expect("write");
    }

    /// 応答を 1 行読む。サーバーが接続を閉じていたら `None`。時間内に何も来なければ落ちる。
    fn reply(&mut self) -> Option<Response> {
        let line = self.text()?;
        Some(serde_json::from_str(&line).expect("応答は Response の JSON"))
    }

    fn failure(&mut self) -> Failure {
        match self.reply() {
            Some(Response::Error(failure)) => failure,
            other => panic!("expected an error, got {other:?}"),
        }
    }

    fn expect_closed(&mut self) {
        assert_eq!(self.reply(), None, "サーバーは接続を閉じるはず");
    }
}

fn open(path: &str) -> Request {
    Request::Open {
        path: path.into(),
        expected: Expected::NOTHING,
    }
}

/// このビルドのクライアントが、最初に送る 1 行。
fn ours() -> Vec<u8> {
    serde_json::to_vec(&Greeting::Hello(Hello::ours(None))).expect("json")
}

/// 版を名乗る 1 行 (改行なし)。
fn hello(protocol: u32) -> Vec<u8> {
    serde_json::to_vec(&Greeting::Hello(Hello {
        protocol,
        made: None,
        instance: None,
    }))
    .expect("json")
}

/// 依頼を、新しい `id` の封筒に入れた 1 行 (改行なし)。
fn envelope(request: &Request) -> Vec<u8> {
    serde_json::to_vec(&Envelope::new(request.clone())).expect("json")
}

/// `id` を決めた封筒。
fn with_id(id: &str, request: &Request) -> Envelope {
    Envelope {
        id: Some(id.parse().expect("id")),
        retry: false,
        request: request.clone(),
    }
}

/// 同じ封筒に、送り直しの印を付けた 1 行 (改行なし)。
fn retry_of(envelope: &Envelope) -> Vec<u8> {
    let retry = Envelope {
        retry: true,
        ..envelope.clone()
    };
    serde_json::to_vec(&retry).expect("json")
}

fn tempo(bpm: f64) -> Request {
    Request::Dispatch {
        command: Command::TempoSet { bpm },
        expected: Expected::NOTHING,
        gesture: None,
    }
}

fn rejected(message: &str) -> Response {
    Response::Error(Failure::Rejected {
        message: message.to_owned(),
        why: None,
        app: None,
    })
}

// ---- これまでどおり動くこと ----

#[test]
fn commands_reach_the_running_session() {
    let fixture = start(Limits::default());
    let command = Command::ClipLaunch {
        track: 2.into(),
        scene: 3.into(),
    };
    let request = Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    };
    let Response::Ok(answer) = call(&fixture.path, &request).expect("send") else {
        panic!("expected ok");
    };
    let after = &answer.view;
    // 起動は再生の状態だけを変える。プロジェクトの revision は進まない。
    let bass = &after.project.tracks[1];
    assert_eq!(
        after.runtime.playing_clip(bass),
        bass.clips[2].as_ref(),
        "{:?}",
        after.runtime
    );
    assert_eq!(after.revision.get(), 0);
    assert_eq!(after.runtime.revision().get(), 1);
    let Response::Ok(shown) = call(&fixture.path, &Request::Show).expect("show") else {
        panic!("expected ok");
    };
    assert_eq!(shown.view, answer.view);
    fixture.stop();
}

#[test]
fn a_rejected_command_comes_back_as_a_typed_error() {
    let fixture = start(Limits::default());
    let bad = Request::Dispatch {
        command: Command::TrackRemove { track: 99.into() },
        expected: Expected::NOTHING,
        gesture: None,
    };
    assert_eq!(
        call(&fixture.path, &bad).expect("send"),
        rejected("track 99 does not exist")
    );
    assert!(matches!(
        call(&fixture.path, &Request::Show),
        Ok(Response::Ok(_))
    ));
    fixture.stop();
}

#[test]
fn a_second_server_on_the_same_socket_is_refused() {
    let fixture = start(Limits::default());
    let second = serve(&fixture.path, |_| rejected("unused"));
    assert!(
        matches!(&second, Err(ServeError::AlreadyRunning { path }) if *path == fixture.path),
        "{second:?}"
    );
    assert!(matches!(
        call(&fixture.path, &Request::Show),
        Ok(Response::Ok(_))
    ));
    fixture.stop();
}

#[test]
fn a_request_can_expect_a_revision_and_need_not_send_one() {
    let fixture = start(Limits::default());
    let path = &fixture.path;
    let dispatch = |expected: Option<u64>| Request::Dispatch {
        command: Command::TempoSet { bpm: 140.0 },
        expected: Expected {
            document: None,
            revision: expected.map(Into::into),
        },
        gesture: None,
    };
    // revision のない依頼は、これまでと同じ 1 行。
    let plain = r#"{"op":"dispatch","command":{"type":"tempo_set","bpm":140.0}}"#;
    assert_eq!(serde_json::to_string(&dispatch(None)).expect("json"), plain);
    assert_eq!(
        serde_json::from_str::<Request>(plain).expect("parse"),
        dispatch(None)
    );

    assert!(matches!(
        call(path, &dispatch(Some(0))),
        Ok(Response::Ok(view)) if view.view.revision.get() == 1
    ));
    let Ok(Response::Error(Failure::Rejected { message, .. })) = call(path, &dispatch(Some(0)))
    else {
        panic!("a stale request was accepted");
    };
    assert!(
        message.contains("revision 1") && message.contains("expected revision 0"),
        "{message}"
    );
    assert!(matches!(
        call(path, &Request::Show),
        Ok(Response::Ok(view)) if view.view.revision.get() == 1 && view.view.project.tempo_at_start() == 140.0
    ));
    fixture.stop();
}

/// CLI とアプリがいま送っている形。変えると、版の違う CLI とアプリが話せなくなる。
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "1 つのつながりの上の、続きのやりとり"
)]
fn the_wire_format_is_one_json_object_per_line() {
    let seen: DocumentId = "86b0e2ab0b7d0a25.3".parse().expect("document id");
    let requests = [
        (r#"{"op":"show"}"#, Request::Show),
        (
            r#"{"op":"new"}"#,
            Request::New {
                expected: Expected::NOTHING,
            },
        ),
        (r#"{"op":"open","path":"/a.aoto"}"#, open("/a.aoto")),
        (
            r#"{"op":"save","path":null}"#,
            Request::Save {
                path: None,
                overwrite: None,
                expected: Expected::NOTHING,
            },
        ),
        (
            r#"{"op":"dispatch","command":{"type":"track_remove","track":2}}"#,
            Request::Dispatch {
                command: Command::TrackRemove { track: 2.into() },
                expected: Expected::NOTHING,
                gesture: None,
            },
        ),
        // 前提は、依頼の項目と同じ階層に並ぶ。
        (
            r#"{"op":"dispatch","command":{"type":"undo"},"expected_document":"86b0e2ab0b7d0a25.3","expected_revision":7,"gesture":"g"}"#,
            Request::Dispatch {
                command: Command::Undo,
                expected: Expected::seen(seen, 7.into()),
                gesture: Some("g".to_owned()),
            },
        ),
        (
            r#"{"op":"new","expected_document":"86b0e2ab0b7d0a25.3"}"#,
            Request::New {
                expected: Expected {
                    document: Some(seen),
                    revision: None,
                },
            },
        ),
        (
            r#"{"op":"open","path":"/a.aoto","expected_revision":7}"#,
            Request::Open {
                path: "/a.aoto".into(),
                expected: Expected::revision(7.into()),
            },
        ),
        (
            r#"{"op":"save","path":"/a.aoto","expected_document":"86b0e2ab0b7d0a25.3","expected_revision":7}"#,
            Request::Save {
                path: Some("/a.aoto".into()),
                overwrite: None,
                expected: Expected::seen(seen, 7.into()),
            },
        ),
    ];
    for (text, request) in requests {
        assert_eq!(serde_json::to_string(&request).expect("json"), text);
        assert_eq!(serde_json::from_str::<Request>(text).expect(text), request);
    }

    let failures = [
        (
            r#"{"kind":"line_too_long","limit":8}"#,
            Failure::LineTooLong { limit: 8 },
        ),
        (
            r#"{"kind":"bad_request","message":"m"}"#,
            Failure::BadRequest {
                message: "m".to_owned(),
            },
        ),
        (r#"{"kind":"timeout"}"#, Failure::Timeout),
        (r#"{"kind":"busy"}"#, Failure::Busy),
        (
            r#"{"kind":"rejected","message":"m"}"#,
            Failure::Rejected {
                message: "m".to_owned(),
                why: None,
                app: None,
            },
        ),
        (
            r#"{"kind":"stale","message":"m"}"#,
            Failure::Stale {
                message: "m".to_owned(),
            },
        ),
        (
            r#"{"kind":"protocol_mismatch","server":4,"client":3}"#,
            Failure::ProtocolMismatch {
                server: 4,
                client: Some(3),
                server_made: None,
                client_made: None,
            },
        ),
        (
            r#"{"kind":"protocol_mismatch","server":4,"client":null}"#,
            Failure::ProtocolMismatch {
                server: 4,
                client: None,
                server_made: None,
                client_made: None,
            },
        ),
        (
            r#"{"kind":"already_done","succeeded":false,"failure":"stale"}"#,
            Failure::AlreadyDone {
                succeeded: false,
                failure: Some("stale".to_owned()),
                document: None,
                revision: None,
                sequence: None,
            },
        ),
        (
            r#"{"kind":"already_done","succeeded":true,"document":"86b0e2ab0b7d0a25.3","revision":7,"sequence":41}"#,
            Failure::AlreadyDone {
                succeeded: true,
                failure: None,
                document: Some(seen),
                revision: Some(7.into()),
                sequence: Some(41),
            },
        ),
        (
            r#"{"kind":"outcome_unknown","message":"m"}"#,
            Failure::OutcomeUnknown {
                message: "m".to_owned(),
            },
        ),
    ];
    for (text, failure) in failures {
        assert!(
            text.starts_with(&format!(r#"{{"kind":"{}""#, failure.kind())),
            "{text}"
        );
        let text = format!(r#"{{"error":{text}}}"#);
        let response = Response::Error(failure);
        assert_eq!(serde_json::to_string(&response).expect("json"), text);
        assert_eq!(
            serde_json::from_str::<Response>(&text).expect("json"),
            response
        );
    }
    let ok = serde_json::to_string(&Response::ok(Oracle::demo().answer(5))).expect("json");
    assert!(ok.starts_with(r#"{"ok":{"#), "{ok}");
    assert!(
        ok.ends_with(
            r#","path":null,"dirty":false,"document":"4ff92b72da108f6c.0","sequence":5,"playhead":{"beats":0.0,"position":{"bar":1,"beat":1,"tick":0},"rolling":false},"protection":{"state":"protected"}}}"#
        ),
        "{ok}"
    );
    assert!(!ok.contains('\n'), "応答は 1 行");

    // 版を交わす 1 行と、封筒。
    assert_eq!(hello(4), br#"{"hello":{"protocol":4}}"#);
    let greeting = Greeting::Error(Failure::Busy);
    assert_eq!(
        serde_json::to_string(&greeting).expect("json"),
        r#"{"error":{"kind":"busy"}}"#
    );
    let read = Envelope {
        id: None,
        retry: false,
        request: Request::Show,
    };
    assert_eq!(
        serde_json::to_string(&read).expect("json"),
        r#"{"request":{"op":"show"}}"#
    );
    assert_eq!(
        serde_json::from_str::<Envelope>(r#"{"request":{"op":"show"}}"#).expect("json"),
        read
    );
    let change = with_id("7f", &open("/a.aoto"));
    let text = r#"{"id":"7f","request":{"op":"open","path":"/a.aoto"}}"#;
    assert_eq!(serde_json::to_string(&change).expect("json"), text);
    assert_eq!(
        serde_json::from_str::<Envelope>(text).expect("json"),
        change
    );
    // 包むと、何かを変える依頼にだけ `id` が付く。付く `id` は毎回違う。
    assert_eq!(Envelope::new(Request::Show), read);
    let (a, b) = (Envelope::new(tempo(90.0)), Envelope::new(tempo(90.0)));
    assert!(a.id.is_some() && a.id != b.id, "{a:?} {b:?}");
}

// ---- 行の長さ ----

#[test]
fn a_line_of_exactly_the_limit_is_served_and_one_byte_more_is_rejected() {
    let limits = Limits {
        max_request_bytes: 1024,
        request_timeout: NEVER,
        ..Limits::default()
    };
    let fixture = start(limits);

    let mut exact = SHOW.to_vec();
    exact.resize(1024, b' ');
    let mut client = Client::connect(&fixture);
    client.line(&exact);
    assert!(matches!(client.reply(), Some(Response::Ok(_))));

    // 改行を待たずに断る (上限を 1 バイト超えた時点で、それ以上は読まない)。
    client.write(&[b' '; 1025]).expect("write");
    assert_eq!(client.failure(), Failure::LineTooLong { limit: 1024 });
    client.expect_closed();

    assert_eq!(fixture.calls(), 1);
    fixture.stop();
}

#[test]
fn an_endless_line_is_cut_off_instead_of_buffered() {
    const CHUNK: usize = 64 * 1024;
    const CHUNKS: usize = 1024;
    let limits = Limits {
        max_request_bytes: 4096,
        request_timeout: NEVER,
        ..Limits::default()
    };
    let fixture = start(limits);
    let mut client = Client::connect(&fixture);
    let mut writer = client.reader.get_ref().try_clone().expect("clone");

    // 改行のない 64 MiB。サーバーが読み続けるなら、最後まで書けてしまう。
    let flood = thread::spawn(move || {
        let chunk = vec![b'x'; CHUNK];
        (0..CHUNKS)
            .take_while(|_| writer.write_all(&chunk).is_ok())
            .count()
    });
    assert_eq!(client.failure(), Failure::LineTooLong { limit: 4096 });
    client.expect_closed();
    let written = flood.join().expect("flood");
    assert!(
        written < CHUNKS,
        "サーバーは上限を超えた入力を読み続けた ({written} チャンク)"
    );

    assert_eq!(fixture.calls(), 0);
    assert!(matches!(
        call(&fixture.path, &Request::Show),
        Ok(Response::Ok(_))
    ));
    fixture.stop();
}

// ---- 時間 ----

#[test]
fn a_line_that_never_ends_times_out() {
    let limits = Limits {
        request_timeout: Duration::from_millis(100),
        ..Limits::default()
    };
    let fixture = start(limits);

    // 何も送らない接続と、改行を送らない接続。版を交わす前でも、あとでも。
    let mut speechless = Client::raw(&fixture);
    let mut half_a_hello = Client::raw(&fixture);
    half_a_hello.write(br#"{"hello""#).expect("write");
    let mut silent = Client::connect(&fixture);
    let mut partial = Client::connect(&fixture);
    partial.write(SHOW).expect("write");
    for client in [
        &mut speechless,
        &mut half_a_hello,
        &mut silent,
        &mut partial,
    ] {
        assert_eq!(client.failure(), Failure::Timeout);
        client.expect_closed();
    }

    assert_eq!(fixture.calls(), 0);
    fixture.stop();
}

/// 読み取り 1 回ごとではなく、1 行全体に期限がある。
#[test]
fn trickling_bytes_does_not_extend_the_deadline() {
    let limits = Limits {
        request_timeout: Duration::from_millis(200),
        ..Limits::default()
    };
    let fixture = start(limits);
    let mut client = Client::connect(&fixture);
    let mut writer = client.reader.get_ref().try_clone().expect("clone");
    let done = Arc::new(AtomicBool::new(false));
    let trickle = thread::spawn({
        let done = Arc::clone(&done);
        move || {
            while !done.load(Ordering::SeqCst) && writer.write_all(b" ").is_ok() {
                thread::sleep(Duration::from_millis(10));
            }
        }
    });

    assert_eq!(client.failure(), Failure::Timeout);
    done.store(true, Ordering::SeqCst);
    trickle.join().expect("trickle");
    fixture.stop();
}

/// 応答を読まない相手を待ち続けない。
#[test]
fn a_client_that_never_reads_is_dropped() {
    let limits = Limits {
        request_timeout: NEVER,
        write_timeout: Duration::from_millis(100),
        max_requests_per_connection: usize::MAX,
        ..Limits::default()
    };
    let fixture = start(limits);
    let mut client = Client::connect(&fixture);
    // 応答がソケットのバッファーからあふれるまで送る。サーバーが切れば、書き込みが失敗する。
    let dropped =
        (0..1_000_000).any(|_| client.write(b"{\"request\":{\"op\":\"show\"}}\n").is_err());
    assert!(dropped, "サーバーは読まない相手を切らなかった");
    assert!(matches!(
        call(&fixture.path, &Request::Show),
        Ok(Response::Ok(_))
    ));
    fixture.stop();
}

// ---- 公平さ ----

#[test]
fn an_idle_client_does_not_make_the_next_one_wait() {
    let limits = Limits {
        request_timeout: NEVER,
        ..Limits::default()
    };
    let fixture = start(limits);

    // 先に接続して、黙っている (片方は行の途中で止まっている)。
    let _silent = Client::connect(&fixture);
    let mut slow = Client::connect(&fixture);
    slow.write(br#"{"id":"slow","request":{"op":"open","#)
        .expect("write");

    let started = Instant::now();
    assert_eq!(
        call(&fixture.path, &open("/quick")).expect("send"),
        rejected("/quick")
    );
    assert!(started.elapsed() < DEADLINE);

    // 遅い方も、続きを送れば答えが返る。
    slow.line(br#""path":"/slow"}}"#);
    assert_eq!(slow.reply(), Some(rejected("/slow")));

    // 黙ったままの接続が残っていても、止まる。
    fixture.stop();
}

#[test]
fn many_concurrent_clients_each_get_their_own_responses_and_requests_run_one_at_a_time() {
    const CLIENTS: usize = 32;
    const REQUESTS: usize = 25;
    let limits = Limits {
        max_connections: CLIENTS,
        max_requests_per_connection: REQUESTS,
        ..Limits::default()
    };
    let fixture = start(limits);
    let barrier = Barrier::new(CLIENTS);

    thread::scope(|scope| {
        for client in 0..CLIENTS {
            let (fixture, barrier) = (&fixture, &barrier);
            scope.spawn(move || {
                let mut connection = Client::connect(fixture);
                barrier.wait();
                for request in 0..REQUESTS {
                    let name = format!("/client-{client}/request-{request}");
                    connection.line(&envelope(&open(&name)));
                    assert_eq!(connection.reply(), Some(rejected(&name)));
                }
                // 決まった数だけ答えたら、サーバーの方から閉じる。
                connection.expect_closed();
            });
        }
    });

    assert_eq!(fixture.calls(), CLIENTS * REQUESTS);
    fixture.stop();
}

#[test]
fn connections_beyond_the_limit_are_refused_at_once_and_a_freed_place_is_reused() {
    let limits = Limits {
        max_connections: 2,
        request_timeout: NEVER,
        ..Limits::default()
    };
    let fixture = start(limits);
    let first = Client::connect(&fixture);
    let _second = Client::connect(&fixture);

    let mut third = Client::raw(&fixture);
    assert_eq!(third.failure(), Failure::Busy);
    third.expect_closed();
    assert_eq!(
        call(&fixture.path, &Request::Show).expect("send"),
        Response::Error(Failure::Busy)
    );

    // 1 つ閉じれば空く。サーバーが切断に気づくまでのあいだだけ busy が返る。
    drop(first);
    let started = Instant::now();
    while call(&fixture.path, &Request::Show).expect("send") == Response::Error(Failure::Busy) {
        assert!(started.elapsed() < DEADLINE, "閉じた接続の場所が空かない");
        thread::yield_now();
    }

    assert_eq!(fixture.calls(), 1);
    fixture.stop();
}

/// サーバーは断りを書いてすぐ閉じるので、クライアントの書き込みは間に合わないことがある。
/// それでも `send` は、届いている断りを返す。
#[test]
fn send_reports_the_refusal_even_when_the_server_closed_before_reading() {
    let limits = Limits {
        max_connections: 0,
        ..Limits::default()
    };
    let fixture = start(limits);
    for _ in 0..500 {
        assert_eq!(
            call(&fixture.path, &Request::Show).expect("send"),
            Response::Error(Failure::Busy)
        );
    }
    assert_eq!(fixture.calls(), 0);
    fixture.stop();
}

/// リクエストを書いてすぐ閉じる相手 (応答を待たない) のリクエストも、実行される。
#[test]
fn a_request_from_a_client_that_hangs_up_at_once_is_still_handled() {
    const CLIENTS: usize = 200;
    let fixture = start(Limits::default());
    for _ in 0..CLIENTS {
        let mut client = Client::connect(&fixture);
        client.line(SHOW);
        drop(client);
        // 次の接続の場所が空くのを待つ代わりに、応答を待つクライアントを 1 つはさむ。
        while call(&fixture.path, &open("/sync")).expect("send") == Response::Error(Failure::Busy) {
            thread::yield_now();
        }
    }
    let started = Instant::now();
    while fixture.calls() < CLIENTS * 2 {
        assert!(
            started.elapsed() < DEADLINE,
            "{} / {}",
            fixture.calls(),
            CLIENTS * 2
        );
        thread::yield_now();
    }
    fixture.stop();
}

// ---- 壊れた入力 ----

#[test]
fn malformed_lines_get_a_typed_error_and_the_connection_goes_on() {
    let fixture = start(Limits::default());
    let deep = "[".repeat(10_000);
    let long_id = format!(
        r#"{{"id":"{}","request":{{"op":"show"}}}}"#,
        "x".repeat(RequestId::MAX_BYTES + 1)
    );
    let lines: [&[u8]; 16] = [
        b"not json",
        b"",
        b"{}",
        b"null",
        br#"{"request":{"op":"no_such_op"}}"#,
        br#"{"id":"a","request":{"op":"dispatch","command":{"type":"track_remove","track":-1}}}"#,
        br#"{"request":{"op":"show"}} trailing"#,
        b"\xff\xfe\x00\x80",
        deep.as_bytes(),
        // 封筒に入っていない依頼。
        br#"{"op":"show"}"#,
        // 版を交わす 1 行は、最初の 1 度だけ。
        br#"{"hello":{"protocol":4}}"#,
        // `id` にできないもの。
        br#"{"id":"","request":{"op":"show"}}"#,
        br#"{"id":"a b","request":{"op":"show"}}"#,
        br#"{"id":7,"request":{"op":"show"}}"#,
        long_id.as_bytes(),
        // 前提として読めないもの。
        br#"{"id":"a","request":{"op":"new","expected_document":"mine"}}"#,
    ];
    let mut client = Client::connect(&fixture);
    for line in lines {
        client.line(line);
        let failure = client.failure();
        assert!(
            matches!(failure, Failure::BadRequest { .. }),
            "{:?} -> {failure:?}",
            String::from_utf8_lossy(line)
        );
    }
    assert_eq!(fixture.calls(), 0);

    client.line(SHOW);
    assert!(matches!(client.reply(), Some(Response::Ok(_))));
    fixture.stop();
}

/// 行の区切りと、通るリクエストの断片が混ざりやすいバイト列。
fn noise() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop_oneof![
        vec(any::<u8>(), 0..64),
        Just(b"\n".to_vec()),
        Just(SHOW.to_vec()),
        Just(
            br#"{"id":"n","request":{"op":"dispatch","command":{"type":"track_remove","track":"#
                .to_vec()
        ),
        Just(b"1}}}".to_vec()),
        Just(hello(PROTOCOL_VERSION)),
        (1_usize..600).prop_map(|length| vec![b'x'; length]),
        (1_usize..600).prop_map(|depth| b"[".repeat(depth)),
    ];
    vec(piece, 0..12).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// どんなバイト列を送っても、サーバーは panic せず、止まらず、応答は必ず `Response` として読める。
    #[test]
    fn arbitrary_bytes_never_panic_or_hang_the_server(
        bytes in noise(),
        half_close in prop::bool::weighted(0.95),
        greet in prop::bool::weighted(0.7),
    ) {
        const BUDGET: usize = 8;
        let limits = Limits {
            max_request_bytes: 256,
            max_requests_per_connection: BUDGET,
            request_timeout: Duration::from_millis(200),
            ..Limits::default()
        };
        let fixture = start(limits);
        // 版を交わしたあとにも、交わす前にも送る。
        let mut client = if greet { Client::connect(&fixture) } else { Client::raw(&fixture) };
        let mut writer = client.reader.get_ref().try_clone().expect("clone");
        let lines = bytes.split(|byte| *byte == b'\n').count();

        let replies = thread::scope(|scope| {
            scope.spawn(move || {
                // サーバーが先に閉じたら、書き込みは失敗してよい。
                let _ = writer.write_all(&bytes);
                if half_close {
                    let _ = writer.shutdown(Shutdown::Write);
                }
            });
            // 書き終えたことを知らせない相手は、時間切れで閉じられる。どちらでも必ず閉じる。
            std::iter::from_fn(|| client.text()).map(|line| {
                // 版への答えか、応答。
                let reply = serde_json::from_str::<Greeting>(&line).is_ok()
                    || serde_json::from_str::<Response>(&line).is_ok();
                assert!(reply, "読めない応答: {line}");
            }).count()
        });
        // 交わす前に送ったときは、版への答えが 1 行ぶん増えうる。
        let budget = BUDGET + usize::from(!greet);
        prop_assert!(replies <= lines.min(budget), "{replies} 個の応答 ({lines} 行)");

        // サーバーは生きている。機械が込んで依頼が時間切れになっただけなら (期限は 200 ミリ秒)、もう 1 度尋ねる (#177)。
        let patience = Instant::now() + Duration::from_secs(20);
        let answer = loop {
            match call(&fixture.path, &Request::Show) {
                Ok(Response::Error(Failure::Timeout)) if Instant::now() < patience => {}
                answer => break answer,
            }
        };
        prop_assert!(matches!(answer, Ok(Response::Ok(_))), "{answer:?}");
        fixture.stop();
    }
}

// ---- 止める ----

#[test]
fn shutdown_leaves_nothing_behind_and_the_socket_can_be_served_again() {
    let path = socket();
    let fixture = start_at(path.to_path_buf(), Limits::default(), State::new());
    fixture.stop();
    assert!(matches!(
        call(&path, &Request::Show),
        Err(SendError::Connect(_))
    ));

    let again = serve(&path, |_| rejected("second")).expect("serve again");
    assert_eq!(
        call(&path, &Request::Show).expect("send"),
        rejected("second")
    );
    // 手放すだけでも止まる。
    drop(again);
    assert!(matches!(
        call(&path, &Request::Show),
        Err(SendError::Connect(_))
    ));
    assert!(!path.exists());
}

// ---- 版を交わす ----

/// 何も実行されていないこと: ハンドラーは呼ばれず、プロジェクトは最初のまま。
fn assert_untouched(fixture: &Fixture) {
    assert_eq!(fixture.calls(), 0, "依頼が実行された");
    let Response::Ok(shown) = call(&fixture.path, &Request::Show).expect("show") else {
        panic!("expected ok");
    };
    assert_eq!(shown.view, Oracle::demo().view());
}

/// 版の違うクライアントは、古くても新しくても、依頼を読まれる前に断られる。
#[test]
fn a_client_of_another_version_is_refused_before_any_request_is_read() {
    let fixture = start(Limits::default());
    let change = envelope(&tempo(90.0));
    // 105 までは、手で番号を上げていたころの版。指紋どうしは、日時がないと、どちらが古いか分からない。
    for theirs in [0, 1, 105, PROTOCOL_VERSION ^ 1, u32::MAX] {
        let mut client = Client::raw(&fixture);
        // 版と依頼を、答えを待たずに続けて送ってくる相手でも。
        client.line(&hello(theirs));
        let _ = client.write(&change);
        let _ = client.write(b"\n");
        let failure = client.failure();
        assert_eq!(
            failure,
            Failure::ProtocolMismatch {
                server: PROTOCOL_VERSION,
                client: Some(theirs),
                server_made: PROTOCOL_MADE,
                client_made: None,
            }
        );
        // どちらが古いかを言う。
        let older = if theirs <= 105 {
            "the aoto command line is older than the app"
        } else {
            "which one is older cannot be told"
        };
        let message = failure.to_string();
        assert!(
            message.contains(older) && message.contains("nothing was carried out"),
            "{message}"
        );
        client.expect_closed();
    }
    assert_untouched(&fixture);
    fixture.stop();
}

/// 版を交わさないクライアント (これまでの CLI) が送る依頼は、実行されない。
#[test]
fn a_client_that_sends_a_request_without_a_handshake_is_refused_and_nothing_runs() {
    let fixture = start(Limits::default());
    let legacy = serde_json::to_vec(&tempo(90.0)).expect("json");
    // 版 3 までの CLI が送っていた 1 行。大きなバッチ (版の 1 行より長い) も、封筒だけ新しいものも、でたらめも。
    let mut long = br#"{"op":"batch","commands":["#.to_vec();
    long.extend(br#"{"type":"tempo_set","bpm":90.0},"#.repeat(2000));
    long.extend(br#"{"type":"tempo_set","bpm":91.0}]}"#);
    let enveloped = envelope(&tempo(90.0));
    for first in [
        &legacy[..],
        &long,
        &enveloped,
        br#"{"op":"new"}"#,
        b"hello",
        b"",
        br#"{"error":{"kind":"busy"}}"#,
    ] {
        let mut client = Client::raw(&fixture);
        // サーバーが先に閉じると、書き込みは途中で失敗してよい。
        let _ = client.write(first);
        let _ = client.write(b"\n");
        let failure = client.failure();
        assert_eq!(
            failure,
            Failure::ProtocolMismatch {
                server: PROTOCOL_VERSION,
                client: None,
                server_made: PROTOCOL_MADE,
                client_made: None,
            },
            "{:?}",
            String::from_utf8_lossy(first.get(..40).unwrap_or(first))
        );
        let message = failure.to_string();
        assert!(
            message.contains("the client is older than the app"),
            "{message}"
        );
        client.expect_closed();
    }
    assert_untouched(&fixture);
    fixture.stop();
}

/// アプリの代わりに、最初の 1 行に `greeting` と答えるだけの相手。返すのは、そのあとに届いた 1 行
/// (何も送らずにクライアントが閉じたら、空)。受け取ったら、答えずに閉じる。
fn after_greeting(greeting: &'static str, exchange: impl FnOnce(&std::path::Path)) -> Vec<u8> {
    let path = socket();
    let listener = std::os::unix::net::UnixListener::bind(&path).expect("bind");
    let received = thread::scope(|scope| {
        let app = scope.spawn(|| {
            let (stream, _) = listener.accept().expect("accept");
            stream.set_read_timeout(Some(DEADLINE)).expect("timeout");
            let mut reader = BufReader::new(stream);
            let mut first = String::new();
            reader.read_line(&mut first).expect("the hello line");
            assert_eq!(first.as_bytes(), [&ours()[..], b"\n"].concat());
            reader
                .get_mut()
                .write_all(format!("{greeting}\n").as_bytes())
                .expect("write");
            let mut rest = String::new();
            reader
                .read_line(&mut rest)
                .expect("a line, or the client hangs up");
            rest.into_bytes()
        });
        exchange(&path);
        app.join().expect("app")
    });
    received
}

/// 版の違うアプリには、クライアントの側でも依頼を送らない。
#[test]
fn the_client_sends_nothing_to_an_app_of_another_version() {
    let change = Envelope::new(tempo(90.0));
    // アプリが断ってくる (ふつうはこちら)。
    for (greeting, server) in [
        (
            r#"{"error":{"kind":"protocol_mismatch","server":3,"client":4}}"#,
            3,
        ),
        (
            r#"{"error":{"kind":"protocol_mismatch","server":9,"client":4}}"#,
            9,
        ),
    ] {
        let sent = after_greeting(greeting, |path| {
            let failure = Failure::ProtocolMismatch {
                server,
                client: Some(4),
                server_made: None,
                client_made: None,
            };
            assert_eq!(send(path, &change).expect("send"), Response::Error(failure));
        });
        assert_eq!(sent, b"", "断られたのに、依頼を送った");
    }
    // 断らずに別の版を名乗るアプリにも、送らない。
    for theirs in [105, PROTOCOL_VERSION ^ 1] {
        let greeting: &'static str = String::from_utf8(hello(theirs)).expect("utf-8").leak();
        let sent = after_greeting(greeting, |path| {
            let failure = Failure::ProtocolMismatch {
                server: theirs,
                client: Some(PROTOCOL_VERSION),
                server_made: None,
                client_made: PROTOCOL_MADE,
            };
            assert_eq!(send(path, &change).expect("send"), Response::Error(failure));
        });
        assert_eq!(sent, b"");
    }
    // 版を交わさない古いアプリ (版 3 まで) は、最初の 1 行を依頼として読もうとして、こう答える。
    for greeting in [
        r#"{"error":{"kind":"bad_request","message":"missing field `op` at line 1 column 24"}}"#,
        r#"{"ok":{}}"#,
        "what?",
    ] {
        let sent = after_greeting(greeting, |path| {
            let error = send(path, &change).expect_err("no handshake");
            assert!(matches!(error, SendError::NoHandshake), "{error}");
            let message = error.to_string();
            assert!(
                message.contains("it is older than this aoto command line")
                    && message.contains("Nothing was sent"),
                "{message}"
            );
        });
        assert_eq!(sent, b"", "{greeting}");
    }
    // 版が合えば、送る。
    let greeting: &'static str = String::from_utf8(hello(PROTOCOL_VERSION))
        .expect("utf-8")
        .leak();
    let sent = after_greeting(greeting, |path| {
        assert!(matches!(send(path, &change), Err(SendError::NoResponse)));
    });
    assert_eq!(
        sent,
        [&serde_json::to_vec(&change).expect("json")[..], b"\n"].concat()
    );
}

// ---- 依頼の id と、送り直し ----

#[test]
fn a_request_that_changes_something_needs_an_id_and_a_read_does_not() {
    let fixture = start(Limits::default());
    let mut client = Client::connect(&fixture);
    for request in [
        tempo(90.0),
        Request::Batch {
            commands: vec![Command::TempoSet { bpm: 90.0 }],
            expected: Expected::NOTHING,
            gesture: None,
        },
        Request::Dispatch {
            command: Command::SceneLaunch { scene: 1.into() },
            expected: Expected::NOTHING,
            gesture: None,
        },
        Request::New {
            expected: Expected::NOTHING,
        },
        open("/a.aoto"),
        Request::Save {
            path: None,
            overwrite: None,
            expected: Expected::NOTHING,
        },
    ] {
        assert_ne!(request.class(), RequestClass::Read);
        let bare = Envelope {
            id: None,
            retry: false,
            request,
        };
        client.line(&serde_json::to_vec(&bare).expect("json"));
        let Failure::BadRequest { message } = client.failure() else {
            panic!("{bare:?}: id のない依頼が通った");
        };
        assert!(
            message.contains("needs an \"id\"") && message.contains("nothing was carried out"),
            "{message}"
        );
    }
    assert_untouched(&fixture);
    client.line(SHOW);
    assert!(matches!(client.reply(), Some(Response::Ok(_))));
    fixture.stop();
}

#[test]
fn the_same_id_again_gets_the_recorded_response_and_runs_nothing() {
    let fixture = start(Limits::default());
    let ok = with_id("first", &tempo(90.0));
    let failed = with_id(
        "second",
        &Request::Dispatch {
            command: Command::TrackRemove { track: 99.into() },
            expected: Expected::NOTHING,
            gesture: None,
        },
    );
    let line = |envelope: &Envelope| serde_json::to_vec(envelope).expect("json");

    let mut client = Client::connect(&fixture);
    client.line(&line(&ok));
    let first = client.text().expect("response");
    assert!(first.contains(r#""tempo":90.0"#) && first.contains(r#""sequence":1,"#));
    client.line(&line(&failed));
    let second = client.text().expect("response");
    assert_eq!(
        second,
        r#"{"error":{"kind":"rejected","message":"track 99 does not exist"}}"#
    );
    assert_eq!(fixture.runs(), 2);

    // あいだに、ほかの依頼が状態を変える。
    assert!(matches!(
        call(&fixture.path, &tempo(120.0)),
        Ok(Response::Ok(_))
    ));
    assert_eq!(fixture.runs(), 3);

    // 同じ id の送り直しは、同じ接続でも別の接続でも、1 バイトも違わない前の応答。通らなかった依頼も同じ。
    let mut other = Client::connect(&fixture);
    for _ in 0..3 {
        for connection in [&mut client, &mut other] {
            connection.line(&line(&ok));
            assert_eq!(connection.text().as_deref(), Some(&*first));
            connection.line(&line(&failed));
            assert_eq!(connection.text().as_deref(), Some(&*second));
        }
    }
    assert_eq!(
        send(&fixture.path, &ok).expect("send"),
        serde_json::from_str(&first).expect("json")
    );
    assert_eq!(fixture.runs(), 3, "送り直しが実行された");

    // 同じ id で別の依頼を送ると、どちらも実行せずに断る。
    client.line(&line(&with_id("first", &tempo(91.0))));
    let Failure::BadRequest { message } = client.failure() else {
        panic!("別の依頼が、前の応答で答えられた");
    };
    assert!(
        message.contains("first") && message.contains("already used for a different request"),
        "{message}"
    );
    assert_eq!(fixture.runs(), 3);
    let Response::Ok(shown) = call(&fixture.path, &Request::Show).expect("show") else {
        panic!("expected ok");
    };
    assert_eq!(shown.view.project.tempo_at_start(), 120.0);
    fixture.stop();
}

/// 覚えておく量の上限を超えたら: 古い中身は捨てるが、結果は残り、実行はしない。古い `id` は忘れる。
/// 忘れた `id` でも、送り直しの印が付いていれば実行しない。
#[test]
fn what_is_remembered_is_bounded_and_says_so() {
    let fails = Request::Dispatch {
        command: Command::TrackRemove { track: 99.into() },
        expected: Expected::NOTHING,
        gesture: None,
    };
    // 通らなかった依頼 1 つの中身 (依頼と、応答の 1 行)。
    let small = serde_json::to_vec(&fails).expect("json").len()
        + serde_json::to_vec(&rejected("track 99 does not exist"))
            .expect("json")
            .len()
        + 1;
    let limits = Limits {
        max_recorded_requests: 4,
        // 通らなかった依頼の中身が 3 つ入る。プロジェクトの入った応答は、1 つも入らない。
        max_recorded_bytes: small * 3,
        max_requests_per_connection: usize::MAX,
        ..Limits::default()
    };
    let fixture = start(limits);
    let mut client = Client::connect(&fixture);
    let mut ask = |envelope: &[u8]| {
        client.line(envelope);
        client.reply().expect("response")
    };
    let line =
        |id: &str, request: &Request| serde_json::to_vec(&with_id(id, request)).expect("json");

    // 大きな応答は残らない。同じ id には、分かっていること (通った、どの文書の、どの revision・通し番号か) だけを答える。
    let Response::Ok(big) = ask(&line("big", &tempo(90.0))) else {
        panic!("expected ok");
    };
    let done = Failure::AlreadyDone {
        succeeded: true,
        failure: None,
        document: Some(document()),
        revision: Some(big.view.revision),
        sequence: Some(1),
    };
    assert_eq!(
        ask(&line("big", &tempo(90.0))),
        Response::Error(done.clone())
    );
    let message = done.to_string();
    assert!(
        message.contains("nothing was done again")
            && message.contains("it succeeded")
            && message.contains(&format!("document {}", document()))
            && message.contains("sequence 1"),
        "{message}"
    );
    assert_eq!(fixture.runs(), 1);

    // 小さな中身は 3 つまで残る。4 つめを覚えると、いちばん古い中身が捨てられる (結果は残る)。
    for id in ["a", "b", "c"] {
        assert_eq!(ask(&line(id, &fails)), rejected("track 99 does not exist"));
    }
    assert_eq!(ask(&line("a", &fails)), rejected("track 99 does not exist"));
    assert_eq!(ask(&line("d", &fails)), rejected("track 99 does not exist"));
    assert_eq!(fixture.runs(), 5);
    let failed = Failure::AlreadyDone {
        succeeded: false,
        failure: Some("rejected".to_owned()),
        document: None,
        revision: None,
        sequence: None,
    };
    assert_eq!(ask(&line("a", &fails)), Response::Error(failed.clone()));
    assert!(
        failed
            .to_string()
            .contains("it failed (rejected) and changed nothing"),
        "{failed}"
    );
    for id in ["b", "c", "d"] {
        assert_eq!(ask(&line(id, &fails)), rejected("track 99 does not exist"));
    }
    assert_eq!(fixture.runs(), 5, "覚えている id の依頼が実行された");

    // 通らなかった依頼の枠は 4 つ。5 つめで、いちばん古い a を忘れる。通った big は、別の列なので覚えている。
    assert_eq!(ask(&line("e", &fails)), rejected("track 99 does not exist"));
    assert_eq!(ask(&line("big", &tempo(90.0))), Response::Error(done));
    assert_eq!(fixture.runs(), 6);
    // 忘れた id でも、送り直しの印が付いていれば実行しない。答えは「結果は分からない」。
    let Response::Error(Failure::OutcomeUnknown { message }) =
        ask(&retry_of(&with_id("a", &fails)))
    else {
        panic!("忘れた id の送り直しに、結果を答えた");
    };
    assert!(message.contains("no record of request id a"), "{message}");
    assert_eq!(fixture.runs(), 6, "送り直しが実行された");
    // 印のない依頼は、最初の 1 通。忘れた id なら、新しい依頼として実行される。
    assert_eq!(ask(&line("a", &fails)), rejected("track 99 does not exist"));
    assert_eq!(fixture.runs(), 7);
    drop(client);
    fixture.stop();
}

/// レビュー (#84) の 2: 覚えている数を超えたあとの送り直しが、新しい依頼として実行された (ハンドラーが 1,026 回)。
/// 送り直しの印の付いた依頼は、覚えていてもいなくても、実行しない。
#[test]
fn a_request_marked_as_a_retry_is_never_run() {
    let limits = Limits {
        max_recorded_requests: 4,
        max_requests_per_connection: usize::MAX,
        ..Limits::default()
    };
    let fixture = start(limits);
    let mut client = Client::connect(&fixture);
    let change = with_id("the-change", &tempo(90.0));
    let first = serde_json::to_vec(&change).expect("json");
    let again = retry_of(&change);
    let unknown = |client: &mut Client, line: &[u8]| {
        client.line(line);
        let failure = client.failure();
        assert!(
            matches!(failure, Failure::OutcomeUnknown { .. }),
            "{failure:?}"
        );
        let message = failure.to_string();
        assert!(
            message.contains("whether it was carried out is unknown")
                && message.contains("not carried out a second time"),
            "{message}"
        );
    };

    // 最初の 1 通がまだ届いていない: 送り直しは実行されず、結果は分からない。
    unknown(&mut client, &again);
    assert_untouched(&fixture);
    // あとから届いた最初の 1 通は、1 度だけ実行される。そのあとの送り直しには、その応答を 1 バイトも変えずに返す。
    client.line(&first);
    let response = client.text().expect("response");
    assert!(response.contains(r#""tempo":90.0"#), "{response}");
    assert_eq!(fixture.runs(), 1);
    for _ in 0..3 {
        client.line(&again);
        assert_eq!(client.text().as_deref(), Some(&*response));
    }
    assert_eq!(fixture.runs(), 1);

    // 何かを変えた依頼を、覚えている数 (4) だけ通す。最初の id は忘れられる。
    for n in 0..4 {
        assert!(matches!(
            call(&fixture.path, &tempo(100.0 + f64::from(n))),
            Ok(Response::Ok(_))
        ));
    }
    assert_eq!(fixture.runs(), 5);
    unknown(&mut client, &again);
    assert_eq!(fixture.runs(), 5, "忘れた id の送り直しが実行された");
    let Response::Ok(shown) = call(&fixture.path, &Request::Show).expect("show") else {
        panic!("expected ok");
    };
    assert_eq!(shown.view.project.tempo_at_start(), 103.0);

    // id のない送り直しは、何を尋ねているのか分からない。読むだけの依頼でも実行しない。
    let calls = fixture.calls();
    client.line(br#"{"retry":true,"request":{"op":"show"}}"#);
    let Failure::BadRequest { message } = client.failure() else {
        panic!("id のない送り直しが通った");
    };
    assert!(message.contains("a retry needs the \"id\""), "{message}");
    assert_eq!(fixture.calls(), calls);
    drop(client);
    fixture.stop();
}

/// 枠を使うのは何か: 何かを変えた依頼は 1 つめの列の枠を、通らなかった依頼と id を付けた読むだけの依頼は 2 つめの列の枠を使う。
/// レビュー (#84) の再現 (変更のあとに、id を付けた show を 16 接続 × 64 件) では、変更の覚え書きが押し出されていた。
#[test]
fn refusals_and_reads_do_not_push_out_the_record_of_a_change() {
    const CONNECTIONS: usize = 40;
    let fixture = start(Limits::default());
    let change = with_id("the-change", &tempo(90.0));
    let mut client = Client::connect(&fixture);
    client.line(&serde_json::to_vec(&change).expect("json"));
    let response = client.text().expect("response");
    drop(client);

    let fails = Request::Dispatch {
        command: Command::TrackRemove { track: 99.into() },
        expected: Expected::NOTHING,
        gesture: None,
    };
    let limits = Limits::default();
    for connection in 0..CONNECTIONS {
        let mut client = Client::connect(&fixture);
        for n in 0..limits.max_requests_per_connection / 2 {
            client.line(
                &serde_json::to_vec(&with_id(&format!("show-{connection}-{n}"), &Request::Show))
                    .expect("json"),
            );
            assert!(matches!(client.reply(), Some(Response::Ok(_))));
            client.line(
                &serde_json::to_vec(&with_id(&format!("fail-{connection}-{n}"), &fails))
                    .expect("json"),
            );
            assert!(matches!(
                client.reply(),
                Some(Response::Error(Failure::Rejected { .. }))
            ));
        }
    }
    assert!(CONNECTIONS * limits.max_requests_per_connection > 2 * limits.max_recorded_requests);
    assert_eq!(
        fixture.runs(),
        1 + CONNECTIONS * limits.max_requests_per_connection / 2
    );

    // 変更は覚えている: 印があってもなくても、もう 1 度は実行されない。応答の中身は、そのあとの show の応答
    // (合わせて 4 MiB を超える) に押し出されたので、返るのは結果だけ。
    let runs = fixture.runs();
    let Response::Ok(changed) = serde_json::from_str(&response).expect("json") else {
        panic!("expected ok");
    };
    let mut client = Client::connect(&fixture);
    for line in [
        serde_json::to_vec(&change).expect("json"),
        retry_of(&change),
    ] {
        client.line(&line);
        assert_eq!(
            client.failure(),
            Failure::AlreadyDone {
                succeeded: true,
                failure: None,
                document: Some(document()),
                revision: Some(changed.view.revision),
                sequence: Some(1),
            }
        );
    }
    assert_eq!(
        fixture.runs(),
        runs,
        "覚えているはずの変更が、もう 1 度実行された"
    );
    // 何も変えなかった依頼のほうは、古いものから忘れている。
    client.line(&retry_of(&with_id("fail-0-0", &fails)));
    assert!(matches!(client.failure(), Failure::OutcomeUnknown { .. }));
    assert_eq!(fixture.runs(), runs);
    drop(client);
    fixture.stop();
}

/// 最初の 1 通を実行している最中に、同じ id の送り直しが届いても、2 度は実行されない。
/// 決めたこと: 送り直しは、最初の 1 通が終わるのを待って、その応答を受け取る。
#[test]
fn a_retry_that_arrives_while_the_first_attempt_is_running_waits_for_it_and_runs_nothing() {
    use std::sync::mpsc;
    // 止める場所は、このテストのハンドラーの中だけにある (サーバーには、止めるための仕掛けを入れていない)。
    let (entered, running) = mpsc::channel::<()>();
    let (release, released) = mpsc::channel::<()>();
    let state = State::new();
    let path = socket();
    let server = serve_with(&path, Limits::default(), {
        let state = Arc::clone(&state);
        let released = Mutex::new(released);
        let entered = Mutex::new(entered);
        move |request| {
            if request.class() != RequestClass::Read {
                entered.lock().expect("lock").send(()).expect("entered");
                released
                    .lock()
                    .expect("lock")
                    .recv_timeout(DEADLINE)
                    .expect("テストが、実行を先へ進めなかった");
            }
            state.handle(request)
        }
    })
    .expect("serve");
    let fixture = Fixture {
        path: path.to_path_buf(),
        server,
        state,
        held: Some(path),
    };

    let change = with_id("the-change", &tempo(90.0));
    let mut first = Client::connect(&fixture);
    first.line(&serde_json::to_vec(&change).expect("json"));
    running
        .recv_timeout(DEADLINE)
        .expect("最初の 1 通が実行されない");

    // 最初の 1 通は、いまハンドラーの中。そこへ、別の接続から送り直しが届く。
    let mut second = Client::connect(&fixture);
    second.line(&retry_of(&change));
    // もう 1 度ハンドラーに入ることはない (入れば、ここで知らせが届く)。
    assert!(
        running.recv_timeout(Duration::from_millis(300)).is_err(),
        "送り直しが実行された"
    );
    second
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(50)))
        .expect("timeout");
    let mut early = String::new();
    assert!(
        second.reader.read_line(&mut early).is_err() && early.is_empty(),
        "最初の 1 通が終わる前に、送り直しに答えた: {early}"
    );
    second
        .reader
        .get_ref()
        .set_read_timeout(Some(DEADLINE))
        .expect("timeout");

    release.send(()).expect("release");
    let response = first.text().expect("response");
    assert!(response.contains(r#""tempo":90.0"#), "{response}");
    assert_eq!(second.text().as_deref(), Some(&*response));
    assert!(running.try_recv().is_err(), "送り直しが実行された");
    assert_eq!(fixture.runs(), 1);
    drop((first, second));
    fixture.stop();
}

/// レビュー (#84) の 4: 版の 1 行と一緒に届いた依頼の 1 行は、長さの上限を超えていても実行された
/// (上限 16 バイトで再現。版のための先読みに改行まで入っていると、長さを見る前に 1 行として扱っていた)。
#[test]
fn a_line_that_arrives_together_with_the_hello_is_held_to_the_same_limit() {
    let change = serde_json::to_vec(&with_id("x", &tempo(90.0))).expect("json");
    for max in [16, SHOW.len(), change.len() - 1] {
        let limits = Limits {
            max_request_bytes: max,
            ..Limits::default()
        };
        let fixture = start(limits);
        let mut client = Client::raw(&fixture);
        // 1 度の書き込みで、版の 1 行と依頼の 1 行を続けて送る。
        let together = [&hello(PROTOCOL_VERSION)[..], b"\n", &change, b"\n"].concat();
        client.write(&together).expect("write");
        assert!(client.text().is_some_and(|line| line.contains("hello")));
        assert_eq!(client.failure(), Failure::LineTooLong { limit: max });
        client.expect_closed();
        assert_eq!(fixture.calls(), 0, "長すぎる 1 行が実行された");
        fixture.stop();
    }
    // 上限ちょうどの 1 行は、版と一緒に届いても通る。そのあとの、分けて届いた長い 1 行は断る。
    let fixture = start(Limits {
        max_request_bytes: SHOW.len(),
        ..Limits::default()
    });
    let mut client = Client::raw(&fixture);
    let together = [&hello(PROTOCOL_VERSION)[..], b"\n", SHOW, b"\n"].concat();
    client.write(&together).expect("write");
    assert!(client.text().is_some_and(|line| line.contains("hello")));
    assert!(matches!(client.reply(), Some(Response::Ok(_))));
    client.line(&change);
    assert_eq!(client.failure(), Failure::LineTooLong { limit: SHOW.len() });
    assert_eq!(fixture.runs(), 0);
    fixture.stop();
}

/// レビュー (#84): 封筒の階層に書いてしまった前提 (`expected_revision`) は、黙って無視されて、無条件に実行された。
/// 依頼に混ぜた別の版の `hello` も。封筒に知らない項目があれば、実行せずに断る。
#[test]
fn an_envelope_with_a_key_it_does_not_know_is_refused_and_nothing_runs() {
    let fixture = start(Limits::default());
    let mut client = Client::connect(&fixture);
    let request = serde_json::to_string(&tempo(90.0)).expect("json");
    for stray in [
        r#""expected_revision":99"#,
        r#""expected_document":"86b0e2ab0b7d0a25.3""#,
        r#""hello":{"protocol":3}"#,
        r#""gesture":"g""#,
        r#""retries":true"#,
    ] {
        for line in [
            format!(r#"{{"id":"x",{stray},"request":{request}}}"#),
            format!(r#"{{"id":"x","request":{request},{stray}}}"#),
            format!(r#"{{{stray},"request":{{"op":"show"}}}}"#),
        ] {
            client.line(line.as_bytes());
            let Failure::BadRequest { message } = client.failure() else {
                panic!("知らない項目のある封筒が通った: {line}");
            };
            assert!(message.contains("unknown field"), "{message}");
            assert!(
                serde_json::from_str::<Envelope>(&line).is_err(),
                "クライアントの側の型は読めてしまう: {line}"
            );
        }
    }
    assert_untouched(&fixture);
    // 正しい場所 (依頼の中) に書いた前提は、確かめられる。
    let placed = Request::Dispatch {
        command: Command::TempoSet { bpm: 90.0 },
        expected: Expected::revision(99.into()),
        gesture: None,
    };
    client.line(&serde_json::to_vec(&with_id("x", &placed)).expect("json"));
    assert!(matches!(client.failure(), Failure::Rejected { .. }));
    assert_eq!(fixture.runs(), 1);
    drop(client);
    fixture.stop();
}

/// レビュー (#84): 文書 A で id「1」の show → 新規 → 別のクライアントが同じ id の同じ行を送ると、A の中身がすべて返った。
/// 文書が替わったら、覚えている応答の中身は捨てて、結果 (通ったか、文書、revision、通し番号) だけを残す。
#[test]
fn a_reused_id_does_not_hand_out_the_content_of_a_document_that_was_replaced() {
    for replaced_by_the_window in [false, true] {
        let fixture = start(Limits::default());
        let read = serde_json::to_vec(&with_id("1", &Request::Show)).expect("json");
        let change = serde_json::to_vec(&with_id("2", &tempo(90.0))).expect("json");
        let mut a = Client::connect(&fixture);
        a.line(&read);
        let shown = a.text().expect("response");
        assert!(
            shown.contains(r#""tracks":[{"#),
            "デモの中身が入っているはず: {shown}"
        );
        a.line(&change);
        let Some(Response::Ok(changed)) = a.reply() else {
            panic!("expected ok");
        };
        // 替わる前は、同じ id の同じ行に、同じ応答。
        a.line(&read);
        assert_eq!(a.text().as_deref(), Some(&*shown));

        if replaced_by_the_window {
            // 画面の「新規」: サーバーを通らずに、文書が替わる。
            fixture.state.replace_document();
        } else {
            let new = Request::New {
                expected: Expected::NOTHING,
            };
            assert!(matches!(call(&fixture.path, &new), Ok(Response::Ok(_))));
        }

        let mut b = Client::connect(&fixture);
        b.line(&read);
        let answered = b.text().expect("response");
        assert!(
            !answered.contains("tracks") && !answered.contains("Kick"),
            "前の文書の中身が返った: {answered}"
        );
        assert_eq!(
            serde_json::from_str::<Response>(&answered).expect("json"),
            Response::Error(Failure::AlreadyDone {
                succeeded: true,
                failure: None,
                document: Some(nth_document(0)),
                revision: Some(Session::demo().revision()),
                sequence: Some(0),
            })
        );
        // 変更の結果も残っている: もう 1 度は実行されず、どの文書のどこまで進んだかが分かる。
        let runs = fixture.runs();
        for line in [change.clone(), retry_of(&with_id("2", &tempo(90.0)))] {
            b.line(&line);
            assert_eq!(
                b.failure(),
                Failure::AlreadyDone {
                    succeeded: true,
                    failure: None,
                    document: Some(nth_document(0)),
                    revision: Some(changed.view.revision),
                    sequence: Some(1),
                }
            );
        }
        assert_eq!(fixture.runs(), runs);
        // 替わったあとの文書は、ふつうに読める。
        let Response::Ok(now) = call(&fixture.path, &Request::Show).expect("show") else {
            panic!("expected ok");
        };
        assert_eq!(now.document, nth_document(1));
        drop((a, b));
        fixture.stop();
    }
}

/// 接続を切る場所 (手で送り直す性質テスト用)。
#[derive(Debug, Clone, Copy)]
enum Cut {
    /// 切らない。
    Nowhere,
    /// 依頼の 1 行を、この割合 (1/256 刻み) まで書いたところ。改行は書かない。
    WhileSending(u8),
    /// 依頼を書き終えたところ (応答は読まない)。
    BeforeTheResponse,
    /// 応答を、このバイト数まで読んだところ。
    WhileReceiving(usize),
}

/// 送らない覚え書き (録音の対象から外した世代) を手本が持っていても、応答と表示は手本どおり。
/// 覚え書きの有無だけで食い違う比べ方では落ちる。
#[test]
fn what_is_remembered_but_not_sent_does_not_count_as_a_difference() {
    let fixture = start(Limits::default());
    let mut oracle = Oracle::demo();
    let arm = Command::TrackSetArm {
        track: 1.into(),
        armed: true,
    };
    for (n, command) in [arm, Command::Undo].into_iter().enumerate() {
        oracle.dispatch_with(&command, None, None).expect("passes");
        let request = Request::Dispatch {
            command,
            expected: Expected::NOTHING,
            gesture: None,
        };
        let response = call(&fixture.path, &request).expect("call");
        assert_eq!(response, Response::ok(oracle.answer(n + 1)));
    }
    let Response::Ok(shown) = call(&fixture.path, &Request::Show).expect("show") else {
        panic!("expected ok");
    };
    assert_eq!(shown.view, oracle.view());
    fixture.stop();
}

fn cut() -> impl Strategy<Value = Cut> {
    prop_oneof![
        2 => Just(Cut::Nowhere),
        2 => any::<u8>().prop_map(Cut::WhileSending),
        3 => Just(Cut::BeforeTheResponse),
        3 => (0_usize..400).prop_map(Cut::WhileReceiving),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 接続がどこで切れても、同じ id の同じ 1 行をもう 1 度送れば、依頼はちょうど 1 度だけ実行され、
    /// 返ってくるのは、その 1 度の実行の応答 (覚えている数の内側での話)。手本は、依頼を 1 つずつ 1 度だけ実行した Session。
    #[test]
    fn a_request_resent_after_a_lost_connection_runs_exactly_once(
        steps in vec((dispatch(), cut()), 1..10),
    ) {
        use std::io::Read;
        let fixture = start(Limits::default());
        let mut oracle = Oracle::demo();
        let mut executed = 0;
        for (request, cut) in &steps {
            let envelope = Envelope::new(request.clone());
            let mut line = serde_json::to_vec(&envelope).expect("json");
            line.push(b'\n');
            if !matches!(cut, Cut::Nowhere) {
                let mut client = Client::connect(&fixture);
                match *cut {
                    Cut::Nowhere => {}
                    Cut::WhileSending(part) => {
                        let sent = (line.len() - 1) * usize::from(part) / 256;
                        client.write(&line[..sent]).expect("write");
                    }
                    Cut::BeforeTheResponse => client.write(&line).expect("write"),
                    Cut::WhileReceiving(bytes) => {
                        client.write(&line).expect("write");
                        // 応答が短ければ、最後 (改行) まで読んだところで切る。
                        let mut byte = [0];
                        for _ in 0..bytes {
                            client.reader.read_exact(&mut byte).expect("read");
                            if byte == *b"\n" {
                                break;
                            }
                        }
                    }
                }
                drop(client);
            }
            // 送り直し (切れていなければ、これが最初)。
            let response = send(&fixture.path, &envelope).expect("send");

            let Request::Dispatch { command, expected, gesture } = request else {
                panic!("dispatch() が作るのは dispatch だけ");
            };
            executed += 1;
            let expected_response =
                match oracle.dispatch_with(command, expected.revision, gesture.as_deref()) {
                    Ok(()) => Response::ok(oracle.answer(executed)),
                    Err(e) => rejected(&e.to_string()),
                };
            prop_assert_eq!(&response, &expected_response, "{:?} {:?}", cut, request);
            prop_assert_eq!(fixture.runs(), executed, "{:?} {:?}", cut, request);
            // もう 1 度送り直しても同じ。
            prop_assert_eq!(&send(&fixture.path, &envelope).expect("send"), &expected_response);
        }
        prop_assert_eq!(fixture.runs(), executed);
        let Response::Ok(shown) = call(&fixture.path, &Request::Show).expect("show") else {
            panic!("expected ok");
        };
        prop_assert_eq!(shown.view, oracle.view());
        fixture.stop();
    }
}

/// 手放すと、`path` で接続を待っているスレッドに、やめるよう知らせる。
struct StopOnDrop<'a> {
    stop: &'a AtomicBool,
    path: &'a std::path::Path,
}

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(self.path);
    }
}

/// アプリの代わりの相手が、接続 1 本でやること。
#[derive(Debug, Clone)]
struct Turn {
    /// 版の 1 行への答え (改行なし)。`None` なら、答えずに閉じる。
    greeting: Option<String>,
    /// 依頼の 1 行を受け取ったあとに書くバイト列 (改行も、書くならここに入れる)。書いたら閉じる。
    reply: &'static str,
}

/// 版が合い、`instance` と名乗る答え。
fn greets(instance: &str) -> String {
    format!(r#"{{"hello":{{"protocol":{PROTOCOL_VERSION},"instance":"{instance}"}}}}"#)
}

const ONE: &str = "00000000000000a1";
const OTHER: &str = "00000000000000b2";

/// 通った応答の 1 行。
fn ok_line() -> &'static str {
    let ok = serde_json::to_string(&Response::ok(Oracle::demo().answer(1))).expect("json");
    format!("{ok}\n").leak()
}

/// アプリの代わりに、接続ごとに `turns` のとおりに答える相手を立てて、`exchange` を実行する。
/// 返すのは、接続ごとの、版のあとに届いた 1 行 (改行は除く。何も届かなければ空)。`turns` より多い接続は、すぐ閉じる。
fn scripted(turns: &[Turn], exchange: impl FnOnce(&std::path::Path)) -> Vec<String> {
    let path = socket();
    let listener = std::os::unix::net::UnixListener::bind(&path).expect("bind");
    let stop = AtomicBool::new(false);
    let lines = thread::scope(|scope| {
        let app = scope.spawn(|| {
            let mut lines = Vec::new();
            for (index, stream) in listener.incoming().enumerate() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let stream = stream.expect("accept");
                stream.set_read_timeout(Some(DEADLINE)).expect("timeout");
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                reader.read_line(&mut line).expect("hello");
                assert_eq!(line.as_bytes(), [&ours()[..], b"\n"].concat());
                let Some(turn) = turns.get(index) else {
                    lines.push("(a connection that was not expected)".to_owned());
                    continue;
                };
                let Some(greeting) = &turn.greeting else {
                    lines.push(String::new());
                    continue;
                };
                reader
                    .get_mut()
                    .write_all(format!("{greeting}\n").as_bytes())
                    .expect("write");
                line.clear();
                reader
                    .read_line(&mut line)
                    .expect("a line, or the client hangs up");
                lines.push(line.trim_end_matches('\n').to_owned());
                let _ = reader.get_mut().write_all(turn.reply.as_bytes());
            }
            lines
        });
        // `exchange` の中で落ちても、待ち受けを止める (止めないと、テストが落ちずに待ち続ける)。
        let stopping = StopOnDrop {
            stop: &stop,
            path: &path,
        };
        exchange(&path);
        drop(stopping);
        app.join().expect("app")
    });
    lines
}

fn unknown_outcome(result: Result<Response, SendError>) -> String {
    match result {
        Ok(Response::Error(failure @ Failure::OutcomeUnknown { .. })) => failure.to_string(),
        other => panic!("「結果は分からない」のはず: {other:?}"),
    }
}

/// `call` は、応答を受け取る前に接続が切れたら、同じ id に送り直しの印を付けて、1 度だけ尋ねる。
#[test]
fn call_asks_again_once_with_the_same_id_marked_as_a_retry() {
    let lost = Turn {
        greeting: Some(greets(ONE)),
        reply: "",
    };
    let answers = Turn {
        greeting: Some(greets(ONE)),
        reply: ok_line(),
    };
    let envelope = |line: &String| serde_json::from_str::<Envelope>(line).expect("an envelope");

    // 1 度切れても、尋ね直して応答を受け取る。2 本めで送ったのは、同じ id の同じ依頼に、印を付けたもの。
    let lines = scripted(&[lost.clone(), answers.clone()], |path| {
        assert!(matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))));
    });
    assert_eq!(lines.len(), 2);
    let (first, second) = (envelope(&lines[0]), envelope(&lines[1]));
    assert!(first.id.is_some() && !first.retry, "{first:?}");
    assert_eq!(
        second,
        Envelope {
            retry: true,
            ..first
        }
    );

    // 尋ねるのは 1 度だけ。2 度切れたら「結果は分からない」。3 本めはつながない。
    let lines = scripted(&[lost.clone(), lost.clone(), answers.clone()], |path| {
        let message = unknown_outcome(call(path, &tempo(90.0)));
        assert!(message.contains("asking again failed too"), "{message}");
    });
    assert_eq!(lines.len(), 2);
    assert!(!envelope(&lines[0]).retry && envelope(&lines[1]).retry);

    // 読むだけの依頼は、そのままもう 1 度送る (id も印もない)。別々の依頼には、別々の id。
    let lines = scripted(
        &[
            lost.clone(),
            answers.clone(),
            answers.clone(),
            answers.clone(),
        ],
        |path| {
            assert!(matches!(call(path, &Request::Show), Ok(Response::Ok(_))));
            assert!(matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))));
            assert!(matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))));
        },
    );
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], lines[1]);
    assert_eq!(
        (envelope(&lines[0]).id, envelope(&lines[0]).retry),
        (None, false)
    );
    assert!(envelope(&lines[2]).id.is_some() && envelope(&lines[2]).id != envelope(&lines[3]).id);

    // 版を交わしている途中で切れたら、まだ何も送っていないので、つなぎ直して最初の 1 通を送る (印なし)。
    let silent = Turn {
        greeting: None,
        reply: "",
    };
    let lines = scripted(&[silent, answers], |path| {
        assert!(matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))));
    });
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], "");
    assert!(!envelope(&lines[1]).retry);
}

/// レビュー (#84) の 3: 応答の先頭 1 バイト `{` を書いて閉じる相手を「応答が読めない」として扱い、尋ね直さなかった
/// (手で実行し直すと、新しい id でもう 1 度実行される)。改行の前に切れた応答は、切れた接続。
#[test]
fn a_response_cut_short_is_a_broken_connection_and_a_complete_line_that_is_not_json_is_not() {
    let answers = Turn {
        greeting: Some(greets(ONE)),
        reply: ok_line(),
    };
    let whole = ok_line();
    for partial in ["{", r#"{"ok":{"project":"#, whole.trim_end_matches('\n')] {
        let cut_short = Turn {
            greeting: Some(greets(ONE)),
            reply: partial.to_owned().leak(),
        };
        // `send` は、途中で切れたことを、読めない応答とは別のものとして返す。
        let lines = scripted(std::slice::from_ref(&cut_short), |path| {
            let error = send(path, &Envelope::new(tempo(90.0))).expect_err("cut short");
            assert!(matches!(error, SendError::NoResponse), "{partial}: {error}");
        });
        assert_eq!(lines.len(), 1);
        // `call` は、同じ id に印を付けて尋ね直す。
        let lines = scripted(&[cut_short, answers.clone()], |path| {
            assert!(
                matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))),
                "{partial}"
            );
        });
        assert_eq!(lines.len(), 2, "{partial}");
        let first: Envelope = serde_json::from_str(&lines[0]).expect("an envelope");
        let second: Envelope = serde_json::from_str(&lines[1]).expect("an envelope");
        assert_eq!(
            second,
            Envelope {
                retry: true,
                ..first
            }
        );
    }
    // 改行までそろった 1 行が JSON として読めないのは、切れた接続ではない。尋ね直さない。
    for garbage in ["{\n", "what?\n", "{\"ok\":{}}\n"] {
        let garbled = Turn {
            greeting: Some(greets(ONE)),
            reply: garbage,
        };
        let lines = scripted(&[garbled, answers.clone()], |path| {
            let error = call(path, &tempo(90.0)).expect_err("garbage");
            assert!(
                matches!(error, SendError::BadResponse(_)),
                "{garbage}: {error}"
            );
        });
        assert_eq!(lines.len(), 1, "{garbage}");
    }
}

/// レビュー (#84) の 1 (クライアントの側): つなぎ直した相手が、最初の 1 通を送った待ち受けでなければ、送り直しを送らない。
/// 混んでいる・版が合わない、という断りを「最初の 1 通は通らなかった」とは読まない。
#[test]
fn call_does_not_ask_another_server_and_does_not_read_a_refusal_as_the_first_attempt_failing() {
    let lost = Turn {
        greeting: Some(greets(ONE)),
        reply: "",
    };
    // つなぎ直した相手が、別の名前を名乗る・名乗らない・断る・版を交わさない。どれも、2 本めには何も送らない。
    let mismatch = format!(
        r#"{{"error":{{"kind":"protocol_mismatch","server":{},"client":{PROTOCOL_VERSION}}}}}"#,
        PROTOCOL_VERSION ^ 1
    );
    for (greeting, says) in [
        (
            Some(greets(OTHER)),
            "is not the one the request was sent to",
        ),
        (
            Some(format!(r#"{{"hello":{{"protocol":{PROTOCOL_VERSION}}}}}"#)),
            "is not the one the request was sent to",
        ),
        (
            Some(r#"{"error":{"kind":"busy"}}"#.to_owned()),
            "the app is busy with other connections",
        ),
        (Some(mismatch), "the app speaks IPC protocol"),
        (Some("what?".to_owned()), "did not answer the handshake"),
        (None, "could not be reached again"),
    ] {
        let second = Turn {
            greeting: greeting.clone(),
            reply: ok_line(),
        };
        let lines = scripted(&[lost.clone(), second], |path| {
            let message = unknown_outcome(call(path, &tempo(90.0)));
            assert!(message.contains(says), "{greeting:?}: {message}");
            assert!(
                message.contains("not carried out a second time"),
                "{message}"
            );
        });
        assert_eq!(lines.len(), 2, "{greeting:?}");
        assert_eq!(lines[1], "", "{greeting:?}: 別の相手に、送り直しを送った");
    }
    // 最初の相手が名前を名乗らなかったときも、送り直さない。
    let nameless = Turn {
        greeting: Some(format!(r#"{{"hello":{{"protocol":{PROTOCOL_VERSION}}}}}"#)),
        reply: "",
    };
    let lines = scripted(&[nameless.clone(), nameless], |path| {
        unknown_outcome(call(path, &tempo(90.0)));
    });
    assert_eq!(lines[1], "");

    // 尋ね直しへの答えが、接続への断り (混んでいる、時間切れ、長すぎる、読めない) なら、最初の 1 通については何も分からない。
    for refusal in [
        "{\"error\":{\"kind\":\"busy\"}}\n",
        "{\"error\":{\"kind\":\"timeout\"}}\n",
        "{\"error\":{\"kind\":\"line_too_long\",\"limit\":8}}\n",
        "{\"error\":{\"kind\":\"bad_request\",\"message\":\"m\"}}\n",
        "{\"error\":{\"kind\":\"protocol_mismatch\",\"server\":9,\"client\":null}}\n",
    ] {
        let refuses = Turn {
            greeting: Some(greets(ONE)),
            reply: refusal,
        };
        scripted(&[lost.clone(), refuses], |path| {
            let message = unknown_outcome(call(path, &tempo(90.0)));
            assert!(
                message.contains("asking again was refused"),
                "{refusal}: {message}"
            );
        });
    }
    // 最初の 1 通についての答え (覚えていた断り、結果だけ、分からない) は、そのまま返す。
    for told in [
        Failure::Rejected {
            message: "m".to_owned(),
            why: None,
            app: None,
        },
        Failure::Stale {
            message: "m".to_owned(),
        },
        Failure::AlreadyDone {
            succeeded: true,
            failure: None,
            document: Some(document()),
            revision: Some(3.into()),
            sequence: Some(4),
        },
        Failure::OutcomeUnknown {
            message: "m".to_owned(),
        },
    ] {
        let reply: &'static str = format!(
            "{}\n",
            serde_json::to_string(&Response::Error(told.clone())).expect("json")
        )
        .leak();
        let tells = Turn {
            greeting: Some(greets(ONE)),
            reply,
        };
        scripted(&[lost.clone(), tells], |path| {
            assert_eq!(
                call(path, &tempo(90.0)).expect("call"),
                Response::Error(told.clone())
            );
        });
    }
}

// ---- 本物のサーバーと、途中で切れる中継 ----

/// 中継が、次の接続でやること。
struct Plan {
    cut: Break,
    /// 最初の 1 通がサーバーで片付いたあと、クライアントの側を閉じる前に呼ぶ。
    then: Option<Box<dyn FnOnce() + Send>>,
}

/// 中継が接続を切る場所。
#[derive(Debug, Clone, Copy)]
enum Break {
    /// 依頼の 1 行を、この割合 (1/256 刻み) までサーバーに渡したところ。最後の `}` と改行は渡らない。
    RequestPart(u8),
    /// 依頼の 1 行を、改行の手前までサーバーに渡したところ (サーバーは、そこまでを 1 行として実行する)。
    RequestWithoutTheNewline,
    /// 依頼は渡し、応答を、このバイト数だけクライアントに渡したところ (改行は渡さない)。
    Response(usize),
}

/// クライアントとサーバーのあいだに入る中継。ふだんは 1 行ずつそのまま渡す。[`Relay::next`] で決めたときだけ、
/// 次の接続を途中で切る。切るのは、最初の 1 通がサーバーで片付いた (実行されたか、読めずに断られた) あと。
struct Relay {
    path: aoto_cases::Held,
    /// 中継する先。
    target: Arc<Mutex<PathBuf>>,
    plan: Arc<Mutex<Option<Plan>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Relay {
    fn to(target: PathBuf) -> Self {
        let path = socket();
        let listener = std::os::unix::net::UnixListener::bind(&path).expect("bind");
        let target = Arc::new(Mutex::new(target));
        let plan = Arc::new(Mutex::new(None::<Plan>));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = thread::spawn({
            let (target, plan, stop) = (Arc::clone(&target), Arc::clone(&plan), Arc::clone(&stop));
            move || {
                for client in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(client) = client else { continue };
                    let plan = plan.lock().expect("lock").take();
                    let target = target.lock().expect("lock").clone();
                    // 中継できなければ、クライアントの側を閉じるだけ。
                    let _ = Self::carry(&client, &target, plan);
                }
            }
        });
        Self {
            path,
            target,
            plan,
            stop,
            thread: Some(thread),
        }
    }

    /// 次の接続を、`cut` で切る。
    fn next(&self, cut: Break, then: Option<Box<dyn FnOnce() + Send>>) {
        *self.plan.lock().expect("lock") = Some(Plan { cut, then });
    }

    /// 1 行読む。相手が閉じていたら `None`。
    fn line(from: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
        let mut line = Vec::new();
        from.read_until(b'\n', &mut line)?;
        Ok(line.ends_with(b"\n").then_some(line))
    }

    fn carry(client: &UnixStream, target: &std::path::Path, plan: Option<Plan>) -> io::Result<()> {
        use std::io::Read;
        let server = UnixStream::connect(target)?;
        for stream in [client, &server] {
            stream.set_read_timeout(Some(DEADLINE))?;
            stream.set_write_timeout(Some(DEADLINE))?;
        }
        let mut from_client = BufReader::new(client);
        let mut from_server = BufReader::new(&server);
        // 版の 1 行ずつ。
        let (mut to_server, mut to_client) = (&server, client);
        let Some(hello) = Self::line(&mut from_client)? else {
            return Ok(());
        };
        to_server.write_all(&hello)?;
        let Some(greeting) = Self::line(&mut from_server)? else {
            return Ok(());
        };
        to_client.write_all(&greeting)?;

        let Some(Plan { cut, then }) = plan else {
            while let Some(request) = Self::line(&mut from_client)? {
                to_server.write_all(&request)?;
                let Some(response) = Self::line(&mut from_server)? else {
                    break;
                };
                to_client.write_all(&response)?;
            }
            return Ok(());
        };
        let Some(request) = Self::line(&mut from_client)? else {
            return Ok(());
        };
        let whole = request.len() - 1;
        let mut delivered = Vec::new();
        match cut {
            Break::RequestPart(_) | Break::RequestWithoutTheNewline => {
                let sent = match cut {
                    Break::RequestPart(part) => whole * usize::from(part) / 256,
                    _ => whole,
                };
                to_server.write_all(&request[..sent])?;
                server.shutdown(Shutdown::Write)?;
                // サーバーが、届いた分を片付けて閉じるまで待つ。
                from_server.read_to_end(&mut Vec::new())?;
            }
            Break::Response(bytes) => {
                to_server.write_all(&request)?;
                let response = Self::line(&mut from_server)?.unwrap_or_default();
                delivered = response[..bytes.min(response.len().saturating_sub(1))].to_vec();
            }
        }
        if let Some(then) = then {
            then();
        }
        to_client.write_all(&delivered)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.path);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// レビュー (#84) の 1: 最初の 1 通がアプリ A で通り、応答が届く前に、同じ場所が別のアプリ B に替わった。
/// 自動の送り直しが B でも実行され、1 度の `call` で A と B のハンドラーが 1 回ずつ動いた。
#[test]
fn a_retry_never_runs_on_another_app_that_took_the_same_place() {
    let (a, b) = (start(Limits::default()), start(Limits::default()));
    let relay = Relay::to(a.path.clone());
    // B は、保存していない編集を持っている。
    assert!(matches!(call(&b.path, &tempo(77.0)), Ok(Response::Ok(_))));
    for request in [
        tempo(90.0),
        Request::New {
            expected: Expected::NOTHING,
        },
    ] {
        *relay.target.lock().expect("lock") = a.path.clone();
        let (a_runs, b_runs) = (a.runs(), b.runs());
        // A が応答を書いたところで、応答を捨てて、中継の先を B に替える。
        let switch = {
            let (target, b) = (Arc::clone(&relay.target), b.path.clone());
            move || *target.lock().expect("lock") = b
        };
        relay.next(Break::Response(0), Some(Box::new(switch)));
        let message = unknown_outcome(call(&relay.path, &request));
        assert!(
            message.contains("is not the one the request was sent to"),
            "{message}"
        );
        assert_eq!(a.runs(), a_runs + 1, "最初の 1 通は、A で 1 度だけ");
        assert_eq!(b.runs(), b_runs, "送り直しが、別のアプリで実行された");
    }
    // B の編集は、捨てられていない。
    let Response::Ok(shown) = call(&b.path, &Request::Show).expect("show") else {
        panic!("expected ok");
    };
    assert_eq!(shown.view.project.tempo_at_start(), 77.0);
    assert_eq!(shown.document, nth_document(0));
    drop(relay);
    a.stop();
    b.stop();
}

/// 起動し直したサーバーは、前の待ち受けとは別の名前を名乗る (覚えていた id は、もうない)。
#[test]
fn every_start_of_a_server_has_another_instance_id() {
    let state = State::new();
    let path = socket();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..8 {
        let fixture = start_at(path.to_path_buf(), Limits::default(), Arc::clone(&state));
        let (one, another) = (Client::connect(&fixture), Client::connect(&fixture));
        assert_eq!(one.instance, another.instance, "同じ待ち受けは、同じ名前");
        assert!(
            seen.insert(one.instance.expect("instance")),
            "名前が重なった"
        );
        drop((one, another));
        fixture.stop();
    }
}

/// 性質テストの 1 歩で起きること。
#[derive(Debug, Clone, Copy)]
enum Fault {
    /// 何も起きない。
    Nothing,
    /// 接続が、この場所で切れる。
    Broken(Break),
    /// 最初の 1 通が通ったあと、応答が届く前に、アプリが起動し直す (新しい待ち受けの名前)。
    Restarted,
    /// 最初の 1 通が通ったあと、応答が届く前に、覚えている数を超えるだけの依頼がほかから通る。
    Forgotten,
}

fn fault() -> impl Strategy<Value = Fault> {
    prop_oneof![
        2 => Just(Fault::Nothing),
        2 => any::<u8>().prop_map(|part| Fault::Broken(Break::RequestPart(part))),
        1 => Just(Fault::Broken(Break::RequestWithoutTheNewline)),
        2 => Just(Fault::Broken(Break::Response(0))),
        3 => (1_usize..400).prop_map(|bytes| Fault::Broken(Break::Response(bytes))),
        2 => Just(Fault::Restarted),
        2 => Just(Fault::Forgotten),
    ]
}

/// 覚えている数 (性質テストでは小さくする)。
const WINDOW: usize = 3;

proptest! {
    #![proptest_config(aoto_cases::usual(32))]

    /// 本物の `call` を、途中で切れる中継ごしに使う。依頼は、どこで何が起きても、多くて 1 度しか実行されず、
    /// `call` が返すのは、その 1 度の実行の応答か「結果は分からない」。「結果は分からない」でよいのは、
    /// 決めてある場合だけ: 依頼がサーバーに届ききらなかった (実行されていない)、アプリが起動し直した、
    /// 覚えている数を超えた (どちらも、実行されている)。手本は、依頼を 1 つずつ 1 度だけ実行した Session。
    #[test]
    fn call_through_a_breaking_connection_runs_each_request_at_most_once_and_says_unknown_only_where_it_must(
        steps in vec((dispatch(), fault()), 1..8),
    ) {
        let limits = Limits { max_recorded_requests: WINDOW, ..Limits::default() };
        let state = State::new();
        let held = socket();
        let path = held.to_path_buf();
        let app = Arc::new(Mutex::new(Some(start_at(path.clone(), limits, Arc::clone(&state)))));
        let relay = Relay::to(path.clone());
        let mut oracle = Oracle::demo();
        let mut runs = 0;
        let fails = Request::Dispatch {
            command: Command::TrackRemove { track: 99.into() },
            expected: Expected::NOTHING,
            gesture: None,
        };
        for (step, (request, fault)) in steps.iter().enumerate() {
            let Request::Dispatch { command, expected, gesture } = request else {
                panic!("dispatch() が作るのは dispatch だけ");
            };
            // この 1 歩で、依頼が実行されるか。`call` が結果を知るか。
            let (executed, known) = match *fault {
                Fault::Broken(Break::RequestPart(_)) => (false, false),
                Fault::Nothing
                | Fault::Broken(Break::RequestWithoutTheNewline | Break::Response(_)) => (true, true),
                Fault::Restarted | Fault::Forgotten => (true, false),
            };
            match *fault {
                Fault::Nothing => {}
                Fault::Broken(cut) => relay.next(cut, None),
                Fault::Restarted => {
                    let (app, path, state) = (Arc::clone(&app), path.clone(), Arc::clone(&state));
                    relay.next(Break::Response(0), Some(Box::new(move || {
                        let mut app = app.lock().expect("lock");
                        app.take().expect("running").stop();
                        *app = Some(start_at(path, limits, state));
                    })));
                }
                Fault::Forgotten => {
                    let (path, fails) = (path.clone(), fails.clone());
                    relay.next(Break::Response(0), Some(Box::new(move || {
                        // 通る依頼と通らない依頼を、それぞれ覚えている数だけ (どちらの列からも押し出す)。
                        for n in 0..WINDOW {
                            let bpm = 100.0 + (step * WINDOW + n) as f64;
                            assert!(matches!(call(&path, &tempo(bpm)), Ok(Response::Ok(_))));
                            assert!(matches!(call(&path, &fails), Ok(Response::Error(_))));
                        }
                    })));
                }
            }
            let response = call(&relay.path, request).expect("call");

            let mut expected_response = None;
            if executed {
                runs += 1;
                expected_response = Some(
                    match oracle.dispatch_with(command, expected.revision, gesture.as_deref()) {
                        Ok(()) => Response::ok(oracle.answer(runs)),
                        Err(e) => rejected(&e.to_string()),
                    },
                );
            }
            if matches!(fault, Fault::Forgotten) {
                for n in 0..WINDOW {
                    let bpm = 100.0 + (step * WINDOW + n) as f64;
                    oracle.dispatch_with(&Command::TempoSet { bpm }, None, None).expect("tempo");
                }
                runs += 2 * WINDOW;
            }
            if known {
                prop_assert_eq!(Some(&response), expected_response.as_ref(), "{:?} {:?}", fault, request);
            } else {
                prop_assert!(
                    matches!(response, Response::Error(Failure::OutcomeUnknown { .. })),
                    "{:?} {:?}: {:?}", fault, request, response
                );
            }
            prop_assert_eq!(state.runs.load(Ordering::SeqCst), runs, "{:?} {:?}", fault, request);
            let Response::Ok(shown) = call(&path, &Request::Show).expect("show") else {
                panic!("expected ok");
            };
            prop_assert_eq!(&shown.view, &oracle.view(), "{:?} {:?}", fault, request);
        }
        drop(relay);
        let app = app.lock().expect("lock").take().expect("running");
        app.stop();
    }
}

// ---- 終える前に、応答が届くのを待つ ----

/// 応答を書き終えたら知らせる待ち受け。知らせは、接続に書いたかどうかつきで、`written` に届く。
fn start_telling(
    limits: Limits,
    message: String,
) -> (aoto_cases::Held, Server, std::sync::mpsc::Receiver<bool>) {
    let path = socket();
    let (tell, written) = std::sync::mpsc::channel();
    let server = serve_with(&path, limits, move |_: Request| {
        let tell = tell.clone();
        aoto_ipc::Reply::new(Response::Error(Failure::Rejected {
            message: message.clone(),
            why: None,
            app: None,
        }))
        .then(move |complete| tell.send(complete).expect("tell"))
    })
    .expect("serve");
    (path, server, written)
}

/// レビュー (#93): 終える依頼の応答が、遅い読み手には途中までしか届かないまま、プロセスが終わり得た。
/// 知らせは、応答の最後のバイトを渡し終えてから、ちょうど 1 度。読み手が読み始めるまでは来ない。
#[test]
fn the_answer_is_reported_written_only_after_its_last_byte_was_handed_over() {
    let long = "x".repeat(8 * 1024 * 1024);
    let limits = Limits {
        write_timeout: NEVER,
        ..Limits::default()
    };
    let (path, server, written) = start_telling(limits, long.clone());
    let mut client = Client::connect_to(&path);
    client.line(SHOW);
    assert!(
        written.recv_timeout(Duration::from_millis(100)).is_err(),
        "読まれていない応答を、書き終えたと言った"
    );
    let reply = client.reply().expect("the whole answer");
    assert!(
        matches!(&reply, Response::Error(Failure::Rejected { message, .. }) if *message == long),
        "応答は、最後まで届く"
    );
    assert_eq!(written.recv_timeout(DEADLINE), Ok(true));
    server.shutdown().expect("shutdown");
    assert!(written.try_recv().is_err(), "知らせは 1 度だけ");
}

/// 読まない相手を待つのは、`Limits::write_timeout` まで。書き切れなかったことは、黙らずに知らせる。相手が消えたときも。
#[test]
fn an_answer_that_could_not_be_written_is_reported_as_such_within_the_write_limit() {
    let limits = Limits {
        write_timeout: Duration::from_millis(50),
        ..Limits::default()
    };
    let (path, server, written) = start_telling(limits, "x".repeat(8 * 1024 * 1024));
    let mut stalled = Client::connect_to(&path);
    stalled.line(SHOW);
    assert_eq!(written.recv_timeout(DEADLINE), Ok(false), "読まない相手");
    let mut gone = Client::connect_to(&path);
    gone.line(SHOW);
    drop(gone);
    assert_eq!(written.recv_timeout(DEADLINE), Ok(false), "消えた相手");
    server.shutdown().expect("shutdown");
    assert!(written.try_recv().is_err(), "知らせは、応答ごとに 1 度だけ");
}

#[test]
fn drain_waits_for_open_connections_and_gives_up_at_the_limit() {
    let fixture = start(Limits::default());
    assert!(
        fixture.server.drain(Duration::ZERO),
        "接続がなければ、待たずに true"
    );
    let mut client = Client::connect(&fixture);
    client.line(&envelope(&Request::Show));
    assert!(client.reply().is_some());
    // 応答を読んだクライアントが、まだ接続を閉じていない。
    assert!(
        !fixture.server.drain(Duration::from_millis(30)),
        "開いている接続があるあいだは、限りまで待って false"
    );
    let waited = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| fixture.server.drain(DEADLINE));
        drop(client);
        waiting.join().expect("join")
    });
    assert!(waited, "接続が閉じたら true");
    fixture.stop();
}
