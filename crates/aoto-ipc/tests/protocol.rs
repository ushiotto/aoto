//! アプリと CLI が交わす JSON の形と、その版 ([`aoto_ipc::PROTOCOL_VERSION`]) を結びつける。
//!
//! 形の指紋 (`tests/protocol.fingerprint`) は、Rust から生成した TypeScript の型 (`apps/desktop/src/bindings`。
//! `Request` と、応答に入る `ProjectView` から届く型すべて) と、TypeScript にならない `Response` / `Failure` の
//! 見本の JSON から作る。版を上げずに形を変えると、ここで落ちる。

#![cfg(test)]

use std::path::{Path, PathBuf};

use aoto_core::{Command, Session};
use aoto_ipc::{
    default_socket_name, default_socket_path, Answer, DocumentId, Envelope, Expected, Failure,
    Greeting, Hello, Request, Response, PROTOCOL_VERSION,
};

const FINGERPRINT: &str = "tests/protocol.fingerprint";

/// どの `Failure` も見本に入れる。variant を足すとここがコンパイルできなくなるので、`failures` にも足す。
fn index(failure: &Failure) -> usize {
    match failure {
        Failure::LineTooLong { .. } => 0,
        Failure::BadRequest { .. } => 1,
        Failure::Timeout => 2,
        Failure::Busy => 3,
        Failure::Rejected { .. } => 4,
        Failure::Stale { .. } => 5,
        Failure::ProtocolMismatch { .. } => 6,
        Failure::AlreadyDone { .. } => 7,
    }
}

fn failures() -> Vec<Failure> {
    let message = String::new;
    vec![
        Failure::LineTooLong { limit: 0 },
        Failure::BadRequest { message: message() },
        Failure::Timeout,
        Failure::Busy,
        Failure::Rejected { message: message() },
        Failure::Stale { message: message() },
        Failure::ProtocolMismatch {
            server: 0,
            client: None,
        },
        Failure::AlreadyDone { succeeded: false },
    ]
}

/// 応答と依頼の見本。中身は空のプロジェクト (デモの中身を変えても、形は変わらない)。
fn samples() -> Vec<String> {
    let failures = failures();
    assert_eq!(
        failures.iter().map(index).collect::<Vec<_>>(),
        (0..failures.len()).collect::<Vec<_>>()
    );
    let answer = |path: Option<&str>| {
        Response::Ok(Answer {
            view: Session::default().view(),
            path: path.map(PathBuf::from),
            document: DocumentId::named(b""),
            sequence: 0,
        })
    };
    let expected = Expected::seen(DocumentId::named(b""), 0.into());
    let requests = [
        Request::Show,
        Request::Dispatch {
            command: Command::Undo,
            expected: Expected::NOTHING,
            gesture: None,
        },
        Request::Dispatch {
            command: Command::Undo,
            expected,
            gesture: Some(String::new()),
        },
        Request::Batch {
            commands: vec![Command::Undo],
            expected: Expected::NOTHING,
            gesture: None,
        },
        Request::Batch {
            commands: Vec::new(),
            expected,
            gesture: Some(String::new()),
        },
        Request::New { expected },
        Request::Open {
            path: PathBuf::new(),
            expected,
        },
        Request::Save {
            path: None,
            expected,
        },
    ];
    // 接続の最初の 1 行と、依頼を包む封筒。
    let frames = [
        serde_json::to_string(&Greeting::Hello(Hello { protocol: 0 })).expect("json"),
        serde_json::to_string(&Envelope {
            id: None,
            request: Request::Show,
        })
        .expect("json"),
        serde_json::to_string(&Envelope {
            id: Some("0".parse().expect("id")),
            request: Request::Show,
        })
        .expect("json"),
    ];
    [answer(None), answer(Some("a.aoto"))]
        .into_iter()
        .chain(failures.into_iter().map(Response::Error))
        .map(|response| serde_json::to_string(&response).expect("json"))
        .chain(
            requests
                .iter()
                .map(|request| serde_json::to_string(request).expect("json")),
        )
        .chain(frames)
        .collect()
}

/// 生成された型の、コメント以外の行 (説明を書き直しても、形は変わらない)。
fn bindings() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/bindings");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ts"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "{} に型がありません", dir.display());
    let mut lines = Vec::new();
    for file in files {
        lines.push(
            file.file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned(),
        );
        let text = std::fs::read_to_string(&file).expect("read");
        lines.extend(
            text.lines()
                .map(str::trim)
                .filter(|line| {
                    !(line.is_empty()
                        || line.starts_with("//")
                        || line.starts_with("/*")
                        || line.starts_with('*'))
                })
                .map(str::to_owned),
        );
    }
    lines
}

/// FNV-1a (64 ビット)。
fn fingerprint() -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for line in bindings().into_iter().chain(samples()) {
        for byte in line.bytes().chain(*b"\n") {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

fn record(version: u32, fingerprint: &str) -> String {
    format!("version {version}\nfingerprint {fingerprint}\n")
}

#[test]
fn the_wire_shape_does_not_change_without_a_new_protocol_version() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FINGERPRINT);
    let recorded = std::fs::read_to_string(&path).unwrap_or_default();
    let now = record(PROTOCOL_VERSION, &fingerprint());
    if recorded == now {
        return;
    }
    let same_version = recorded
        .lines()
        .next()
        .is_some_and(|line| line == format!("version {PROTOCOL_VERSION}"));
    assert!(
        !same_version,
        "アプリと CLI が交わす JSON の形が変わりました。bump PROTOCOL_VERSION:\n\
         1. crates/aoto-ipc/src/lib.rs の PROTOCOL_VERSION を 1 上げる \
         (古い CLI と新しいアプリが、互いを見つけられなくなります。上げないと、\
         依頼が実行されたあとで応答が読めずに失敗します)\n\
         2. scripts/update-protocol.sh を実行し、{FINGERPRINT} をコミットする\n\
         (apps/desktop/src/bindings が古いだけなら、先に scripts/gen-types.sh)\n\
         記録:\n{recorded}いま:\n{now}"
    );
    if std::env::var_os("AOTO_UPDATE_PROTOCOL").is_some() {
        std::fs::write(&path, &now).expect("write");
        return;
    }
    panic!(
        "PROTOCOL_VERSION を変えたら、scripts/update-protocol.sh を実行して \
         {FINGERPRINT} をコミットしてください。\n記録:\n{recorded}いま:\n{now}"
    );
}

#[test]
fn the_default_socket_name_changes_with_the_protocol_version() {
    assert_eq!(
        default_socket_path()
            .file_name()
            .and_then(|name| name.to_str()),
        Some(default_socket_name(PROTOCOL_VERSION).as_str())
    );
    // 版 1 (PROTOCOL_VERSION ができる前) のアプリと CLI は `aoto.sock` を使う。
    let mut names = vec!["aoto.sock".to_owned()];
    names.extend(
        (PROTOCOL_VERSION.saturating_sub(2)..=PROTOCOL_VERSION + 2).map(default_socket_name),
    );
    let distinct: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(distinct.len(), names.len(), "{names:?}");
}
