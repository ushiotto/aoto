//! サーバーが受け取りに使うメモリの上限を、実際に確保された量で確かめる。
//!
//! 上限いっぱいの 1 行をゆっくり送る接続が、接続の数の上限まで同時に来ても、
//!
//! - サーバーが確保するメモリは、`docs/architecture.md` に書いた上限
//!   (`max_connections * reserved_bytes_per_connection + shared_request_bytes`) に収まる。
//! - そのあいだも、ほかのクライアントの依頼には、すぐ答える。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけで、
//! クライアントの側は、はじめに 1 度だけ確保したバイト列を使い回す。

#![cfg(test)]

use std::alloc::System;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use aoto_core::Session;
use aoto_ipc::{
    call, serve_with, Answer, DocumentId, Failure, Limits, Request, Response, PROTOCOL_VERSION,
};
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

/// これより長く待たされたら、サーバーが止まっているとみなす。
const DEADLINE: Duration = Duration::from_secs(5);
/// はじめに 1 つずつ送って、サーバーに持たせておく行の数。分け合う分に、まるごと入る。
const HELD: usize = 3;
/// 行のバッファのほかに、サーバーとこのテストが使ってよい量 (スレッド、小さな応答、チャンネルなど)。
const SLACK: usize = 512 * 1024;

fn connect(path: &Path) -> BufReader<UnixStream> {
    let stream = UnixStream::connect(path).expect("connect");
    let _ = stream.set_read_timeout(Some(DEADLINE));
    let _ = stream.set_write_timeout(Some(DEADLINE));
    let mut reader = BufReader::with_capacity(256, stream);
    let hello = format!("{{\"hello\":{{\"protocol\":{PROTOCOL_VERSION}}}}}\n");
    reader.get_mut().write_all(hello.as_bytes()).expect("hello");
    let mut greeting = String::new();
    reader.read_line(&mut greeting).expect("greeting");
    assert!(
        greeting.starts_with(&format!("{{\"hello\":{{\"protocol\":{PROTOCOL_VERSION},")),
        "{greeting}"
    );
    reader
}

/// 接続に届いた応答。
#[derive(Debug, Clone, PartialEq)]
enum Reply {
    /// まだ何も届いていない (サーバーは、この接続の行を受け取っている途中)。
    Nothing,
    /// 届いている途中。
    Partial(Vec<u8>),
    /// 届いて、サーバーが接続を閉じた。
    Closed(Vec<u8>),
}

/// どの接続も待たずに読んで巡回し、応答が最後まで届いた (サーバーが閉じた) 接続が `enough` 本になるまで待つ。
/// まだ届いていない (`WouldBlock`) 接続は、次の巡回でまた読む。途中まで届いた分は、接続ごとにためておく。
fn refusals(clients: &mut [BufReader<UnixStream>], enough: usize) -> Vec<Reply> {
    for client in clients.iter() {
        client.get_ref().set_nonblocking(true).expect("nonblocking");
    }
    let mut replies = vec![Reply::Nothing; clients.len()];
    let started = Instant::now();
    loop {
        for (client, reply) in clients.iter_mut().zip(&mut replies) {
            let received = match reply {
                Reply::Closed(_) => continue,
                Reply::Nothing => Vec::new(),
                Reply::Partial(received) => std::mem::take(received),
            };
            *reply = read_more(client, received);
        }
        let closed = replies
            .iter()
            .filter(|reply| matches!(reply, Reply::Closed(_)))
            .count();
        if closed >= enough {
            return replies;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "busy で断られて閉じた接続が少なすぎます ({closed} / {enough}): {replies:?}"
        );
        thread::yield_now();
    }
}

/// いま届いている分だけを読み足す。
fn read_more(client: &mut BufReader<UnixStream>, mut received: Vec<u8>) -> Reply {
    let mut chunk = [0; 256];
    loop {
        match client.read(&mut chunk) {
            // 応答のあとの切断。何も届かないうちに閉じたのなら、それは応答ではない (呼び手が、空の応答として落とす)。
            Ok(0) => return Reply::Closed(received),
            Ok(read) => received.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                return if received.is_empty() {
                    Reply::Nothing
                } else {
                    Reply::Partial(received)
                };
            }
            // サーバーが、こちらの送りかけの行を読み残したまま閉じた。OS によっては、切断が「相手が切った」として届く
            // (Linux)。届いた分の読み取りは、そこで終わり。
            Err(error) if error.kind() == ErrorKind::ConnectionReset => {
                return Reply::Closed(received);
            }
            Err(error) => panic!("応答を読めません: {error}"),
        }
    }
}

#[test]
fn slow_clients_sending_maximal_lines_stay_within_the_stated_memory_and_others_are_still_served() {
    let limits = Limits {
        // ゆっくりな接続が、テストのあいだ時間切れにならないように。
        request_timeout: Duration::from_secs(120),
        ..Limits::default()
    };
    let bound =
        limits.max_connections * limits.reserved_bytes_per_connection + limits.shared_request_bytes;
    // 既定の上限では、受け取りに使うのは 5 MiB まで。1 行の上限 × 接続の数 (16 MiB) より、ずっと小さい。
    assert_eq!(bound, 5 * 1024 * 1024);
    assert_eq!(
        limits.max_request_bytes * limits.max_connections,
        16 * 1024 * 1024
    );
    // 上限いっぱいの 1 行は、ほかに大きな行がなければ必ず受け取れる。
    assert!(
        limits.reserved_bytes_per_connection + limits.shared_request_bytes
            > limits.max_request_bytes
    );

    let path = std::env::temp_dir().join(format!("aoto-memory-{}.sock", std::process::id()));
    let calls = AtomicUsize::new(0);
    let calls = &*Box::leak(Box::new(calls));
    let view = Session::default().view();
    let server = serve_with(&path, limits, move |_| {
        calls.fetch_add(1, Ordering::SeqCst);
        Response::ok(Answer {
            playhead: aoto_ipc::Playhead::AT_START,
            reductions: Vec::new(),
            dropped_envelopes: Vec::new(),
            dropped_macro_targets: Vec::new(),
            stayed_targets: Vec::new(),
            view: view.clone(),
            path: None,
            dirty: false,
            document: DocumentId::named(b""),
            sequence: 0,
            recovery: Vec::new(),
            recovery_bytes: 0,
            protection: aoto_ipc::Protection::Protected,
            recovered: None,
            audio: None,
            job: None,
            started: None,
            files: Box::default(),
        })
    })
    .expect("serve");

    // 上限いっぱいの 1 行 (改行なし)。JSON ではないので、届いても実行はされない。
    let line = vec![b'x'; limits.max_request_bytes];
    // 1 つは、ほかのクライアントのために空けておく。
    let slow = limits.max_connections - 1;
    let mut clients: Vec<BufReader<UnixStream>> = (0..slow).map(|_| connect(&path)).collect();
    // 上限いっぱいの 1 行を受け取った接続が、分け合う分から借りる量。
    let borrowed_by_one = limits.max_request_bytes - limits.reserved_bytes_per_connection;
    assert!(HELD * borrowed_by_one <= limits.shared_request_bytes);

    let before = HEAP.allocated();
    let peak_before = HEAP.max_allocated();
    // はじめの 3 つは、1 つずつ送る。サーバーが、その行のバッファを借り切るまで待つ: 借り切った接続は、
    // 行の最後まで受け取れる (もう借り足さない) ので、あとの接続と取り合っても、必ず受け取ってもらえる。
    // 書き込みが返っただけでは、カーネルに渡っただけで、サーバーが読んだとは言えない。だから、サーバーの勘定を見る。
    let (first, rest) = clients.split_at(HELD);
    for (index, client) in first.iter().enumerate() {
        client.get_ref().write_all(&line).expect("the line fits");
        let started = Instant::now();
        while server.borrowed_request_bytes() < (index + 1) * borrowed_by_one {
            assert!(
                started.elapsed() < DEADLINE,
                "{} 本めの行を、サーバーが受け取りません (借りている量 {})",
                index + 1,
                server.borrowed_request_bytes()
            );
            thread::yield_now();
        }
    }
    let held = HELD;
    assert!(server.borrowed_request_bytes() >= held * borrowed_by_one);

    // 残りの接続は、同時に 1 行をまるごと送ろうとする。分け合う分の残りには 1 行ぶんしかないので、
    // ほとんどが断られる。サーバーが読むのをやめた接続では、書き込みが途中で止まる。
    thread::scope(|scope| {
        let writers: Vec<_> = rest
            .iter()
            .map(|client| {
                let mut stream = client.get_ref();
                let line = &line;
                scope.spawn(move || stream.write_all(line).is_ok())
            })
            .collect();

        // そのあいだも、小さな依頼には答える (接続ごとの取り分に収まる)。
        let started = Instant::now();
        for _ in 0..20 {
            // 直前の接続の場所が空くまでのあいだだけ、busy が返ることがある。
            while call(&path, &Request::Show).expect("call") == Response::Error(Failure::Busy) {
                assert!(started.elapsed() < DEADLINE, "場所が空かない");
                thread::yield_now();
            }
        }
        assert!(
            started.elapsed() < DEADLINE,
            "ほかのクライアントが待たされた"
        );

        for writer in writers {
            // 受け取ってもらえたか、断られたか。どちらでも、書き込みは終わる (止まったままにならない)。
            let _accepted: bool = writer.join().expect("writer");
        }
    });
    // はじめの 3 つは、取り合いのあいだも、借りたまま持っている。
    assert!(
        server.borrowed_request_bytes() >= held * borrowed_by_one,
        "受け取ってもらえた行が、取り合いのあいだに手放されました"
    );
    // 断られた接続には busy が届いて、閉じる。受け取ってもらえた接続は、まだ行の途中で、何も届かない。
    // 残りの 12 本のうち、受け取ってもらえるのは多くて 1 本 (分け合う分の残りは、1 行ぶん)。
    //
    // 書き込みが終わったことは、サーバーが断り終えたことを意味しない (断りは、あとから届く)。だから、時間を決めて
    // 1 度ずつ読むのではなく、接続を持ったまま、待たない読み方で巡回する: 接続ごとに届いた分をためて、
    // 完全な busy (1 行と、そのあとの切断) が要る数だけそろうまで、共通の期限のなかで待つ。
    let competing = slow - held;
    let refused = refusals(&mut clients, competing - 1);
    for (index, reply) in refused.iter().enumerate() {
        match reply {
            Reply::Nothing => {}
            Reply::Partial(bytes) | Reply::Closed(bytes) => assert!(
                index >= held,
                "受け取ってもらえた {index} 本めに、応答が届きました: {}",
                String::from_utf8_lossy(bytes)
            ),
        }
        // 最後まで届いた応答は、busy の 1 行だけ。
        if let Reply::Closed(bytes) = reply {
            let text = std::str::from_utf8(bytes).expect("utf-8");
            assert!(text.ends_with('\n') && text.lines().count() == 1, "{text}");
            assert_eq!(
                serde_json::from_str::<Response>(text).expect("json"),
                Response::Error(Failure::Busy)
            );
        }
    }
    let peak = HEAP.max_allocated();
    let grown = peak.saturating_sub(before);
    assert!(
        peak > peak_before,
        "このテストより前のほうが多く確保していたので、量を測れていません"
    );
    assert!(
        grown <= bound + SLACK,
        "サーバーが {grown} バイトを確保しました。上限は {bound} バイト (+ {SLACK})。\n\
         受け取りのバッファは、大きくする前に server.rs の Room に数えてもらってください"
    );
    // 測れていること: 分け合う分 (4 MiB) には、上限いっぱいの行が 4 つ近く入っているはず。
    assert!(
        grown >= 3 * limits.max_request_bytes,
        "{grown} バイトしか確保されていません。行が届いていないようです"
    );
    // 受け取りを終えれば、メモリは返る。断られた接続の場所も空いている。
    drop(clients);
    let started = Instant::now();
    while HEAP.allocated() > before + SLACK {
        assert!(
            started.elapsed() < DEADLINE,
            "接続が閉じたのに、{} バイトが残っています",
            HEAP.allocated().saturating_sub(before)
        );
        thread::yield_now();
    }
    assert_eq!(calls.load(Ordering::SeqCst), 20);
    server.shutdown().expect("shutdown");
}
