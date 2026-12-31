//! 大きな応答を、たくさんの接続が同時に受け取りかけているときに、サーバーが使うメモリを、実際に確保された量で確かめる。
//!
//! 応答の 1 行の大きさは、プロジェクトの大きさで決まる (この通信の上限では決まらない)。その大きさを R として、
//! サーバーが応答のために持つのは、`docs/architecture.md` に書いたとおり:
//!
//! - 書きかけの応答: 接続ごとに 1 つ (`max_connections` 個まで)。
//! - 覚えている応答: 書きかけのものと同じバイト列を分け合う。書き終えたあとも残るのは `max_recorded_bytes` まで。
//! - 作っている最中の応答: 実行係が 1 つずつ作るので、同時に 1 つ。型と JSON を合わせて、一時的に 4 × R まで。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use aoto_ipc::{serve_with, Failure, Limits, Response, PROTOCOL_VERSION};
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

/// これより長く待たされたら、サーバーが止まっているとみなす。
const DEADLINE: Duration = Duration::from_secs(5);
/// 応答のほかに、サーバーとこのテストが使ってよい量 (スレッド、受け取りのバッファ、チャンネルなど)。
const SLACK: usize = 512 * 1024;
/// 応答 1 つの大きさ (およそ)。
const RESPONSE: usize = 1024 * 1024;

fn connect(path: &Path) -> BufReader<UnixStream> {
    let stream = UnixStream::connect(path).expect("connect");
    let _ = stream.set_read_timeout(Some(DEADLINE));
    let _ = stream.set_write_timeout(Some(DEADLINE));
    let mut reader = BufReader::with_capacity(256, stream);
    let hello = format!("{{\"hello\":{{\"protocol\":{PROTOCOL_VERSION}}}}}\n");
    reader.get_mut().write_all(hello.as_bytes()).expect("hello");
    let mut greeting = String::new();
    reader.read_line(&mut greeting).expect("greeting");
    assert!(greeting.contains("\"instance\""), "{greeting}");
    reader
}

#[test]
fn large_responses_held_by_every_connection_at_once_stay_within_the_stated_memory() {
    let limits = Limits {
        // 読まない接続が、テストのあいだ切られないように。
        write_timeout: Duration::from_secs(120),
        request_timeout: Duration::from_secs(120),
        ..Limits::default()
    };
    // 1 つは空けておく (止めるときの接続のため)。
    let held = limits.max_connections - 1;
    // 書きかけの応答 (接続ごとに 1 つ) と、作っている最中の 1 つ (一時的に 4 倍まで)。
    // 覚えている応答は、書きかけのものと同じバイト列なので、ここでは増えない。
    let bound = (held + 4) * RESPONSE;
    assert!(held * RESPONSE > 3 * limits.max_recorded_bytes);

    let path = aoto_cases::Folder::new("memory-responses").holding("app.sock");
    let calls: &AtomicUsize = Box::leak(Box::new(AtomicUsize::new(0)));
    let server = serve_with(&path, limits, move |_| {
        let call = calls.fetch_add(1, Ordering::SeqCst);
        // 接続ごとに別の、大きな応答。
        let mut message = format!("{call}:");
        message.reserve_exact(RESPONSE);
        message.extend(std::iter::repeat_n('x', RESPONSE - message.len()));
        Response::Error(Failure::Rejected {
            message,
            why: None,
            app: None,
        })
    })
    .expect("serve");

    let mut clients: Vec<BufReader<UnixStream>> = (0..held).map(|_| connect(&path)).collect();
    let before = HEAP.allocated();
    let peak_before = HEAP.max_allocated();
    // どの接続も、依頼を送って、応答を読まない。サーバーは、応答を書きかけたまま持ち続ける。
    for (n, client) in clients.iter_mut().enumerate() {
        let line = format!("{{\"id\":\"big-{n}\",\"request\":{{\"op\":\"new\"}}}}\n");
        client.get_mut().write_all(line.as_bytes()).expect("write");
    }
    let started = Instant::now();
    while calls.load(Ordering::SeqCst) < held {
        assert!(started.elapsed() < DEADLINE, "依頼が実行されない");
        thread::yield_now();
    }
    // 最後の応答が、書きかけになるまで。
    thread::sleep(Duration::from_millis(200));
    let holding = HEAP.allocated().saturating_sub(before);
    let peak = HEAP.max_allocated();
    let grown = peak.saturating_sub(before);
    assert!(
        peak > peak_before,
        "このテストより前のほうが多く確保していたので、量を測れていません"
    );
    assert!(
        grown <= bound + SLACK,
        "サーバーが {grown} バイトを確保しました。上限は {bound} バイト (+ {SLACK})。\n\
         応答の 1 行は、接続と覚え書きで同じバイト列 (Arc) を分け合い、作るのは実行係が 1 つずつにしてください"
    );
    // 測れていること: どの接続の応答も、まだ書きかけで残っている。
    assert!(
        holding >= held * RESPONSE,
        "{holding} バイトしか残っていません。応答が同時に保持されていないようです"
    );
    assert!(holding <= held * RESPONSE + SLACK, "{holding}");

    // 読めば、どの接続にも、自分の応答がまるごと届く。
    let mut seen = std::collections::BTreeSet::new();
    for client in &mut clients {
        let mut reply = String::new();
        client.read_line(&mut reply).expect("response");
        assert!(
            reply.len() > RESPONSE && reply.ends_with("\"}}\n"),
            "{}",
            reply.len()
        );
        let number: String = reply
            .trim_start_matches(r#"{"error":{"kind":"rejected","message":""#)
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        seen.insert(number.parse::<usize>().expect("the number of the call"));
    }
    assert_eq!(seen, (0..held).collect());

    // 書き終えたあとに残るのは、覚えている応答 (`max_recorded_bytes` まで) だけ。
    drop(clients);
    let started = Instant::now();
    while HEAP.allocated() > before + limits.max_recorded_bytes + SLACK {
        assert!(
            started.elapsed() < DEADLINE,
            "接続が閉じたのに、{} バイトが残っています",
            HEAP.allocated().saturating_sub(before)
        );
        thread::yield_now();
    }
    assert!(
        HEAP.allocated() >= before + 2 * RESPONSE,
        "覚えている応答が残っていません"
    );
    server.shutdown().expect("shutdown");
}
