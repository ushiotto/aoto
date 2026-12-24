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
use aoto_ipc::{
    send, serve, serve_with, Answer, Failure, Limits, Request, Response, SendError, ServeError,
    Server,
};
use proptest::collection::vec;
use proptest::prelude::*;

/// これより長く待たされたら、サーバーが止まっているとみなす。
const DEADLINE: Duration = Duration::from_secs(5);
/// 「時間切れにならないこと」を見るテストで使う、[`DEADLINE`] よりずっと長い時間。
const NEVER: Duration = Duration::from_secs(600);

const SHOW: &[u8] = br#"{"op":"show"}"#;

struct Fixture {
    path: PathBuf,
    server: Server,
    /// ハンドラーが呼ばれた回数。
    calls: Arc<AtomicUsize>,
    /// ハンドラーが 2 つ同時に動いたことがあるか。
    overlapped: Arc<AtomicBool>,
}

fn answer(session: &Session) -> Answer {
    Answer {
        view: session.view(),
        path: None,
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
            calls.fetch_add(1, Ordering::SeqCst);
            thread::yield_now();
            let mut s = session.lock().expect("lock");
            let rejected = |message: String| Response::Error(Failure::Rejected { message });
            let response = match request {
                Request::Show => Response::Ok(answer(&s)),
                Request::Dispatch {
                    command,
                    expected_revision,
                    gesture,
                } => match s.dispatch_with(&command, expected_revision, gesture.as_deref()) {
                    Ok(()) => Response::Ok(answer(&s)),
                    Err(e) => rejected(e.to_string()),
                },
                Request::Batch {
                    commands,
                    expected_revision,
                    gesture,
                } => match s.transact(&commands, expected_revision, gesture.as_deref()) {
                    Ok(()) => Response::Ok(answer(&s)),
                    Err(e) => rejected(e.to_string()),
                },
                Request::Open { path } => rejected(path.display().to_string()),
                Request::New | Request::Save { .. } => rejected("no files in this test".to_owned()),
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
    fn connect(fixture: &Fixture) -> Self {
        let stream = UnixStream::connect(&fixture.path).expect("connect");
        // サーバーがもう閉じていると設定できない (macOS) が、そのときは読み書きが待たずに戻る。
        let _ = stream.set_read_timeout(Some(DEADLINE));
        let _ = stream.set_write_timeout(Some(DEADLINE));
        Self {
            reader: BufReader::new(stream),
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
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(serde_json::from_str(&line).expect("応答は Response の JSON")),
            // 読まれなかった分を残してサーバーが閉じると、OS によってはこう見える。
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => None,
            Err(e) => panic!("サーバーが {DEADLINE:?} のあいだ応答も切断もしない: {e}"),
        }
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
    Request::Open { path: path.into() }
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
        expected_revision: None,
        gesture: None,
    };
    let Response::Ok(answer) = send(&fixture.path, &request).expect("send") else {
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
    assert_eq!(
        send(&fixture.path, &Request::Show).expect("show"),
        Response::Ok(answer.clone())
    );
    fixture.stop();
}

#[test]
fn a_rejected_command_comes_back_as_a_typed_error() {
    let fixture = start(Limits::default());
    let bad = Request::Dispatch {
        command: Command::TrackRemove { track: 99.into() },
        expected_revision: None,
        gesture: None,
    };
    assert_eq!(
        send(&fixture.path, &bad).expect("send"),
        rejected("track 99 does not exist")
    );
    assert!(matches!(
        send(&fixture.path, &Request::Show),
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
        send(&fixture.path, &Request::Show),
        Ok(Response::Ok(_))
    ));
    fixture.stop();
}

#[test]
fn a_request_can_expect_a_revision_and_old_clients_need_not_send_one() {
    let fixture = start(Limits::default());
    let path = &fixture.path;
    let dispatch = |expected: Option<u64>| Request::Dispatch {
        command: Command::TempoSet { bpm: 140.0 },
        expected_revision: expected.map(Into::into),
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
        send(path, &dispatch(Some(0))),
        Ok(Response::Ok(view)) if view.view.revision.get() == 1
    ));
    let Ok(Response::Error(Failure::Rejected { message })) = send(path, &dispatch(Some(0))) else {
        panic!("a stale request was accepted");
    };
    assert!(
        message.contains("revision 1") && message.contains("expected revision 0"),
        "{message}"
    );
    assert!(matches!(
        send(path, &Request::Show),
        Ok(Response::Ok(view)) if view.view.revision.get() == 1 && view.view.project.tempo == 140.0
    ));
    fixture.stop();
}

/// CLI とアプリがいま送っている形。変えると、版の違う CLI とアプリが話せなくなる。
#[test]
fn the_wire_format_is_one_json_object_per_line() {
    let requests = [
        (r#"{"op":"show"}"#, Request::Show),
        (r#"{"op":"new"}"#, Request::New),
        (r#"{"op":"open","path":"/a.aoto"}"#, open("/a.aoto")),
        (r#"{"op":"save","path":null}"#, Request::Save { path: None }),
        (
            r#"{"op":"dispatch","command":{"type":"track_remove","track":2}}"#,
            Request::Dispatch {
                command: Command::TrackRemove { track: 2.into() },
                expected_revision: None,
                gesture: None,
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
    let ok = serde_json::to_string(&Response::Ok(answer(&Session::demo()))).expect("json");
    assert!(ok.starts_with(r#"{"ok":{"#), "{ok}");
    assert!(!ok.contains('\n'), "応答は 1 行");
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
        send(&fixture.path, &Request::Show),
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

    // 何も送らない接続と、改行を送らない接続。
    let mut silent = Client::connect(&fixture);
    let mut partial = Client::connect(&fixture);
    partial.write(SHOW).expect("write");
    for client in [&mut silent, &mut partial] {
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
    let dropped = (0..1_000_000).any(|_| client.write(b"{\"op\":\"show\"}\n").is_err());
    assert!(dropped, "サーバーは読まない相手を切らなかった");
    assert!(matches!(
        send(&fixture.path, &Request::Show),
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
    slow.write(br#"{"op":"open","#).expect("write");

    let started = Instant::now();
    assert_eq!(
        send(&fixture.path, &open("/quick")).expect("send"),
        rejected("/quick")
    );
    assert!(started.elapsed() < DEADLINE);

    // 遅い方も、続きを送れば答えが返る。
    slow.line(br#""path":"/slow"}"#);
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
                    let text = serde_json::to_vec(&open(&name)).expect("json");
                    connection.line(&text);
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

    let mut third = Client::connect(&fixture);
    assert_eq!(third.failure(), Failure::Busy);
    third.expect_closed();
    assert_eq!(
        send(&fixture.path, &Request::Show).expect("send"),
        Response::Error(Failure::Busy)
    );

    // 1 つ閉じれば空く。サーバーが切断に気づくまでのあいだだけ busy が返る。
    drop(first);
    let started = Instant::now();
    while send(&fixture.path, &Request::Show).expect("send") == Response::Error(Failure::Busy) {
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
            send(&fixture.path, &Request::Show).expect("send"),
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
        while send(&fixture.path, &open("/sync")).expect("send") == Response::Error(Failure::Busy) {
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
    let lines: [&[u8]; 9] = [
        b"not json",
        b"",
        b"{}",
        b"null",
        br#"{"op":"no_such_op"}"#,
        br#"{"op":"dispatch","command":{"type":"track_remove","track":-1}}"#,
        br#"{"op":"show"} trailing"#,
        b"\xff\xfe\x00\x80",
        deep.as_bytes(),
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
        Just(br#"{"op":"dispatch","command":{"type":"track_remove","track":"#.to_vec()),
        Just(b"1}}".to_vec()),
        (1_usize..600).prop_map(|length| vec![b'x'; length]),
        (1_usize..600).prop_map(|depth| b"[".repeat(depth)),
    ];
    vec(piece, 0..12).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// どんなバイト列を送っても、サーバーは panic せず、止まらず、応答は必ず `Response` として読める。
    #[test]
    fn arbitrary_bytes_never_panic_or_hang_the_server(bytes in noise(), half_close in prop::bool::weighted(0.95)) {
        const BUDGET: usize = 8;
        let limits = Limits {
            max_request_bytes: 256,
            max_requests_per_connection: BUDGET,
            request_timeout: Duration::from_millis(200),
            ..Limits::default()
        };
        let fixture = start(limits);
        let mut client = Client::connect(&fixture);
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
            std::iter::from_fn(|| client.reply()).count()
        });
        prop_assert!(replies <= lines.min(BUDGET), "{replies} 個の応答 ({lines} 行)");

        prop_assert!(matches!(send(&fixture.path, &Request::Show), Ok(Response::Ok(_))));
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
        send(&path, &Request::Show),
        Err(SendError::Connect(_))
    ));

    let again = serve(&path, |_| rejected("second")).expect("serve again");
    assert_eq!(
        send(&path, &Request::Show).expect("send"),
        rejected("second")
    );
    // 手放すだけでも止まる。
    drop(again);
    assert!(matches!(
        send(&path, &Request::Show),
        Err(SendError::Connect(_))
    ));
    assert!(!path.exists());
}
