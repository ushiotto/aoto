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
use std::io::{BufRead, BufReader, Read, Write};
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
        Response::Ok(Answer {
            view: view.clone(),
            path: None,
            document: DocumentId::named(b""),
            sequence: 0,
            recovery: Vec::new(),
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
    // 断られた接続には busy が届いていて、閉じている。受け取ってもらえた接続は、まだ行の途中。
    let mut busy = 0;
    for (index, client) in clients.iter_mut().enumerate() {
        let _ = client
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(50)));
        let mut reply = String::new();
        if client.read_line(&mut reply).is_ok_and(|read| read > 0) {
            assert!(
                index >= held,
                "受け取ってもらえた {index} 本めが断られました"
            );
            assert_eq!(
                serde_json::from_str::<Response>(&reply).expect("json"),
                Response::Error(Failure::Busy)
            );
            assert_eq!(client.read(&mut [0]).unwrap_or(0), 0, "busy のあとは閉じる");
            busy += 1;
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
    // 残りの 12 本のうち、受け取ってもらえるのは多くて 1 本 (分け合う分の残りは、1 行ぶん)。
    let competing = slow - held;
    assert!(
        busy >= competing - 1,
        "busy で断られた接続が少なすぎます ({busy} / {competing})"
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
