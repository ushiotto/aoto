//! サーバーの決まりを検査する: 上限を超えた入力は型つきのエラーで断る、黙っている接続がほかを待たせない、
//! ハンドラーは 1 度に 1 つ、どんなバイト列でも panic せず止まらない、止めたら何も残らない。
//!
//! 待ち時間はすべて [`DEADLINE`] で切ってあるので、サーバーが止まるとテストは待ち続けずに落ちる。

#![cfg(test)]

use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aoto_core::{Command, Session};
use aoto_ipc::strategies::dispatch;
use aoto_ipc::{
    call, send, serve, serve_with, Answer, DocumentId, Envelope, Expected, Failure, Greeting,
    Hello, Limits, Request, RequestClass, RequestId, Response, SendError, ServeError, Server,
    PROTOCOL_VERSION,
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
    /// ハンドラーが呼ばれた回数。
    calls: Arc<AtomicUsize>,
    /// ハンドラーが 2 つ同時に動いたことがあるか。
    overlapped: Arc<AtomicBool>,
}

/// このテストのサーバーが持つ文書の名前 (文書は 1 つだけで、替わらない)。
fn document() -> DocumentId {
    DocumentId::named(b"the session of this test")
}

/// 応答。通し番号には、ハンドラーが呼ばれた回数を入れる (呼ばれずに返った応答を見分けるため)。
fn answer(session: &Session, sequence: usize) -> Answer {
    Answer {
        view: session.view(),
        path: None,
        document: document(),
        sequence: sequence as u64,
    }
}

fn socket() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("aoto-{}-{n}.sock", std::process::id()))
}

/// デモのプロジェクトを持つサーバー。`open` は、渡された path をそのままエラー文にして返す
/// (どのリクエストへの応答かを見分けるため)。
fn start(limits: Limits) -> Fixture {
    let path = socket();
    let calls = Arc::new(AtomicUsize::new(0));
    let overlapped = Arc::new(AtomicBool::new(false));
    let session = Mutex::new(Session::demo());
    let inside = AtomicUsize::new(0);
    let server = serve_with(&path, limits, {
        let calls = Arc::clone(&calls);
        let overlapped = Arc::clone(&overlapped);
        move |request| {
            if inside.fetch_add(1, Ordering::SeqCst) != 0 {
                overlapped.store(true, Ordering::SeqCst);
            }
            let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
            thread::yield_now();
            let mut s = session.lock().expect("lock");
            let rejected = |message: String| Response::Error(Failure::Rejected { message });
            let response = match request {
                Request::Show => Response::Ok(answer(&s, call)),
                Request::Dispatch {
                    command,
                    expected,
                    gesture,
                } => match s.dispatch_with(&command, expected.revision, gesture.as_deref()) {
                    Ok(()) => Response::Ok(answer(&s, call)),
                    Err(e) => rejected(e.to_string()),
                },
                Request::Batch {
                    commands,
                    expected,
                    gesture,
                } => match s.transact(&commands, expected.revision, gesture.as_deref()) {
                    Ok(()) => Response::Ok(answer(&s, call)),
                    Err(e) => rejected(e.to_string()),
                },
                Request::Open { path, .. } => rejected(path.display().to_string()),
                Request::New { .. } | Request::Save { .. } => {
                    rejected("no files in this test".to_owned())
                }
            };
            inside.fetch_sub(1, Ordering::SeqCst);
            response
        }
    })
    .expect("serve");
    Fixture {
        path,
        server,
        calls,
        overlapped,
    }
}

impl Fixture {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// 止める。スレッドが panic していたら落ちる。
    fn stop(self) {
        let started = Instant::now();
        self.server
            .shutdown()
            .expect("サーバーのスレッドが panic した");
        assert!(started.elapsed() < DEADLINE, "止まるのが遅い");
        assert!(
            !self.overlapped.load(Ordering::SeqCst),
            "ハンドラーが同時に 2 つ動いた"
        );
        assert!(!self.path.exists(), "ソケットファイルが残っている");
    }
}

/// 生のバイト列を送れるクライアント。
struct Client {
    reader: BufReader<UnixStream>,
}

impl Client {
    /// 接続して、版を交わす。
    fn connect(fixture: &Fixture) -> Self {
        let mut client = Self::raw(fixture);
        client.line(&hello(PROTOCOL_VERSION));
        assert_eq!(
            client.text().as_deref(),
            Some(&*String::from_utf8_lossy(&hello(PROTOCOL_VERSION))),
            "サーバーは、同じ版で答えるはず"
        );
        client
    }

    /// 接続するだけ。版は交わさない。
    fn raw(fixture: &Fixture) -> Self {
        let stream = UnixStream::connect(&fixture.path).expect("connect");
        // サーバーがもう閉じていると設定できない (macOS) が、そのときは読み書きが待たずに戻る。
        let _ = stream.set_read_timeout(Some(DEADLINE));
        let _ = stream.set_write_timeout(Some(DEADLINE));
        Self {
            reader: BufReader::new(stream),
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
        self.write(bytes).expect("write");
        self.write(b"\n").expect("write");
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

/// 版を名乗る 1 行 (改行なし)。
fn hello(protocol: u32) -> Vec<u8> {
    serde_json::to_vec(&Greeting::Hello(Hello { protocol })).expect("json")
}

/// 依頼を、新しい `id` の封筒に入れた 1 行 (改行なし)。
fn envelope(request: &Request) -> Vec<u8> {
    serde_json::to_vec(&Envelope::new(request.clone())).expect("json")
}

/// `id` を決めた封筒。
fn with_id(id: &str, request: &Request) -> Envelope {
    Envelope {
        id: Some(id.parse().expect("id")),
        request: request.clone(),
    }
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
    let Ok(Response::Error(Failure::Rejected { message })) = call(path, &dispatch(Some(0))) else {
        panic!("a stale request was accepted");
    };
    assert!(
        message.contains("revision 1") && message.contains("expected revision 0"),
        "{message}"
    );
    assert!(matches!(
        call(path, &Request::Show),
        Ok(Response::Ok(view)) if view.view.revision.get() == 1 && view.view.project.tempo == 140.0
    ));
    fixture.stop();
}

/// CLI とアプリがいま送っている形。変えると、版の違う CLI とアプリが話せなくなる。
#[test]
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
            },
        ),
        (
            r#"{"kind":"protocol_mismatch","server":4,"client":null}"#,
            Failure::ProtocolMismatch {
                server: 4,
                client: None,
            },
        ),
        (
            r#"{"kind":"already_done","succeeded":true}"#,
            Failure::AlreadyDone { succeeded: true },
        ),
    ];
    for (text, failure) in failures {
        let text = format!(r#"{{"error":{text}}}"#);
        let response = Response::Error(failure);
        assert_eq!(serde_json::to_string(&response).expect("json"), text);
        assert_eq!(
            serde_json::from_str::<Response>(&text).expect("json"),
            response
        );
    }
    let ok = serde_json::to_string(&Response::Ok(answer(&Session::demo(), 5))).expect("json");
    assert!(ok.starts_with(r#"{"ok":{"#), "{ok}");
    assert!(
        ok.ends_with(r#","path":null,"document":"c1df27fc78cc0eb9.0","sequence":5}}"#),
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
    #![proptest_config(ProptestConfig::with_cases(256))]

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

        prop_assert!(matches!(call(&fixture.path, &Request::Show), Ok(Response::Ok(_))));
        fixture.stop();
    }
}

// ---- 止める ----

#[test]
fn shutdown_leaves_nothing_behind_and_the_socket_can_be_served_again() {
    let fixture = start(Limits::default());
    let path = fixture.path.clone();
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
    assert_eq!(shown.view, Session::demo().view());
}

/// 版の違うクライアントは、古くても新しくても、依頼を読まれる前に断られる。
#[test]
fn a_client_of_another_version_is_refused_before_any_request_is_read() {
    let fixture = start(Limits::default());
    let change = envelope(&tempo(90.0));
    for theirs in [0, 1, PROTOCOL_VERSION - 1, PROTOCOL_VERSION + 1, u32::MAX] {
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
            }
        );
        // どちらが古いかを言う。
        let older = if theirs < PROTOCOL_VERSION {
            "the aoto command line is older than the app"
        } else {
            "the app is older than the aoto command line"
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
            assert_eq!(
                first.as_bytes(),
                [&hello(PROTOCOL_VERSION)[..], b"\n"].concat()
            );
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
    let _ = std::fs::remove_file(&path);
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
            };
            assert_eq!(send(path, &change).expect("send"), Response::Error(failure));
        });
        assert_eq!(sent, b"", "断られたのに、依頼を送った");
    }
    // 断らずに別の版を名乗るアプリにも、送らない。
    for theirs in [PROTOCOL_VERSION - 1, PROTOCOL_VERSION + 1] {
        let greeting: &'static str = String::from_utf8(hello(theirs)).expect("utf-8").leak();
        let sent = after_greeting(greeting, |path| {
            let failure = Failure::ProtocolMismatch {
                server: theirs,
                client: Some(PROTOCOL_VERSION),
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
            expected: Expected::NOTHING,
        },
    ] {
        assert_ne!(request.class(), RequestClass::Read);
        let bare = Envelope { id: None, request };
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
    assert!(first.contains(r#""tempo":90.0"#) && first.ends_with(r#""sequence":1}}"#));
    client.line(&line(&failed));
    let second = client.text().expect("response");
    assert_eq!(
        second,
        r#"{"error":{"kind":"rejected","message":"track 99 does not exist"}}"#
    );
    assert_eq!(fixture.calls(), 2);

    // あいだに、ほかの依頼が状態を変える。
    assert!(matches!(
        call(&fixture.path, &tempo(120.0)),
        Ok(Response::Ok(_))
    ));
    assert_eq!(fixture.calls(), 3);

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
    assert_eq!(fixture.calls(), 3, "送り直しが実行された");

    // 同じ id で別の依頼を送ると、どちらも実行せずに断る。
    client.line(&line(&with_id("first", &tempo(91.0))));
    let Failure::BadRequest { message } = client.failure() else {
        panic!("別の依頼が、前の応答で答えられた");
    };
    assert!(
        message.contains("first") && message.contains("already used for a different request"),
        "{message}"
    );
    assert_eq!(fixture.calls(), 3);
    let Response::Ok(shown) = call(&fixture.path, &Request::Show).expect("show") else {
        panic!("expected ok");
    };
    assert_eq!(shown.view.project.tempo, 120.0);
    fixture.stop();
}

/// 覚えておく量の上限を超えたら: 古い応答は捨てるが実行はしない。古い id は忘れて、新しい依頼として実行する。
#[test]
fn what_is_remembered_is_bounded_and_says_so() {
    let small = serde_json::to_vec(&rejected("track 99 does not exist"))
        .expect("json")
        .len()
        + 1;
    let limits = Limits {
        max_recorded_requests: 4,
        // 通らなかった依頼の応答が 3 つ入る。プロジェクトの入った応答は、1 つも入らない。
        max_recorded_bytes: small * 3,
        max_requests_per_connection: usize::MAX,
        ..Limits::default()
    };
    let fixture = start(limits);
    let mut client = Client::connect(&fixture);
    let fails = Request::Dispatch {
        command: Command::TrackRemove { track: 99.into() },
        expected: Expected::NOTHING,
        gesture: None,
    };
    let mut ask = |id: &str, request: &Request| {
        client.line(&serde_json::to_vec(&with_id(id, request)).expect("json"));
        client.reply().expect("response")
    };

    // 大きな応答は残らない。送り直しには、通ったことだけを答える。
    assert!(matches!(ask("big", &tempo(90.0)), Response::Ok(_)));
    let done = Failure::AlreadyDone { succeeded: true };
    assert_eq!(ask("big", &tempo(90.0)), Response::Error(done.clone()));
    assert!(
        done.to_string().contains("nothing was done again"),
        "{done}"
    );
    assert_eq!(fixture.calls(), 1);

    // 小さな応答は 3 つまで残る。4 つめを覚えると、いちばん古い応答が捨てられる (id は残る)。
    for id in ["a", "b", "c"] {
        assert_eq!(ask(id, &fails), rejected("track 99 does not exist"));
    }
    assert_eq!(fixture.calls(), 4);
    // ここまでで覚えている id は 4 つ (big, a, b, c)。
    assert_eq!(ask("a", &fails), rejected("track 99 does not exist"));
    assert_eq!(ask("d", &fails), rejected("track 99 does not exist"));
    assert_eq!(fixture.calls(), 5);
    // big は忘れられた (5 つめで押し出された)。a の応答は捨てられたが、id は覚えている。
    assert_eq!(
        ask("a", &fails),
        Response::Error(Failure::AlreadyDone { succeeded: false })
    );
    for id in ["b", "c", "d"] {
        assert_eq!(ask(id, &fails), rejected("track 99 does not exist"));
    }
    assert_eq!(fixture.calls(), 5, "覚えている id の送り直しが実行された");
    // 忘れた id は、新しい依頼として実行される。
    assert!(matches!(ask("big", &tempo(90.0)), Response::Ok(_)));
    assert_eq!(fixture.calls(), 6);
    drop(client);
    fixture.stop();
}

/// 接続を切る場所。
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

fn cut() -> impl Strategy<Value = Cut> {
    prop_oneof![
        2 => Just(Cut::Nowhere),
        2 => any::<u8>().prop_map(Cut::WhileSending),
        3 => Just(Cut::BeforeTheResponse),
        3 => (0_usize..400).prop_map(Cut::WhileReceiving),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 接続がどこで切れても、同じ id で送り直せば、依頼はちょうど 1 度だけ実行され、
    /// 返ってくるのは、その 1 度の実行の応答。手本は、依頼を 1 つずつ 1 度だけ実行した Session。
    #[test]
    fn a_request_resent_after_a_lost_connection_runs_exactly_once(
        steps in vec((dispatch(), cut()), 1..10),
    ) {
        use std::io::Read;
        let fixture = start(Limits::default());
        let mut oracle = Session::demo();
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
                    Ok(()) => Response::Ok(answer(&oracle, executed)),
                    Err(e) => rejected(&e.to_string()),
                };
            prop_assert_eq!(&response, &expected_response, "{:?} {:?}", cut, request);
            prop_assert_eq!(fixture.calls(), executed, "{:?} {:?}", cut, request);
            // もう 1 度送り直しても同じ。
            prop_assert_eq!(&send(&fixture.path, &envelope).expect("send"), &expected_response);
        }
        prop_assert_eq!(fixture.calls(), executed);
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

/// `call` は、応答を受け取る前に接続が切れたら、同じ id で 1 度だけ送り直す。
#[test]
fn call_resends_once_with_the_same_id_when_the_connection_breaks() {
    use std::io::Read;
    // 最初の `breaks` 本の接続では、依頼を受け取ったところで切る相手。届いた依頼の行を返す。
    fn flaky(breaks: usize, exchange: impl FnOnce(&std::path::Path)) -> Vec<String> {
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
                    let mut reader = BufReader::new(stream.expect("accept"));
                    let mut line = String::new();
                    reader.read_line(&mut line).expect("hello");
                    let greeting = [&hello(PROTOCOL_VERSION)[..], b"\n"].concat();
                    reader.get_mut().write_all(&greeting).expect("write");
                    line.clear();
                    reader.read_line(&mut line).expect("request");
                    lines.push(line);
                    if index >= breaks {
                        let ok =
                            serde_json::to_string(&Response::Ok(answer(&Session::demo(), index)));
                        let _ = reader
                            .get_mut()
                            .write_all(format!("{}\n", ok.expect("json")).as_bytes());
                        let _ = reader.read_to_end(&mut Vec::new());
                    }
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
        let _ = std::fs::remove_file(&path);
        lines
    }
    let id_of = |line: &String| {
        serde_json::from_str::<Envelope>(line)
            .expect("an envelope")
            .id
    };

    // 1 度切れても、送り直しが届く。2 本の接続で送ったのは、同じ id の同じ 1 行。
    let lines = flaky(1, |path| {
        assert!(matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))));
    });
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], lines[1]);
    assert!(id_of(&lines[0]).is_some());

    // 送り直しは 1 度だけ。2 度切れたら、失敗を返す。
    let lines = flaky(2, |path| {
        assert!(matches!(
            call(path, &tempo(90.0)),
            Err(SendError::NoResponse | SendError::Io(_))
        ));
    });
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], lines[1]);

    // 読むだけの依頼も送り直す (id はない)。別々の依頼には、別々の id。
    let lines = flaky(1, |path| {
        assert!(matches!(call(path, &Request::Show), Ok(Response::Ok(_))));
        assert!(matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))));
        assert!(matches!(call(path, &tempo(90.0)), Ok(Response::Ok(_))));
    });
    assert_eq!(lines.len(), 4);
    assert_eq!(id_of(&lines[0]), None);
    assert_eq!(lines[0], lines[1]);
    assert!(id_of(&lines[2]).is_some() && id_of(&lines[2]) != id_of(&lines[3]));
}
