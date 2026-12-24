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
    Greeting, Hello, Refusal, Request, Response, View, PROTOCOL_VERSION,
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
        Failure::OutcomeUnknown { .. } => 8,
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
        Failure::AlreadyDone {
            succeeded: false,
            failure: None,
            document: None,
            revision: None,
            sequence: None,
        },
        Failure::AlreadyDone {
            succeeded: true,
            failure: Some(String::new()),
            document: Some(DocumentId::named(b"")),
            revision: Some(0.into()),
            sequence: Some(0),
        },
        Failure::OutcomeUnknown { message: message() },
    ]
}

/// 応答と依頼の見本。中身は空のプロジェクト (デモの中身を変えても、形は変わらない)。
fn samples() -> Vec<String> {
    let failures = failures();
    // どの variant も、少なくとも 1 つ。
    let mut kinds: Vec<usize> = failures.iter().map(index).collect();
    kinds.dedup();
    assert_eq!(kinds, (0..=8).collect::<Vec<_>>());
    // `Failure::kind` は、JSON の `kind` と同じ名前。
    for failure in &failures {
        let json = serde_json::to_value(failure).expect("json");
        assert_eq!(json["kind"], failure.kind(), "{failure:?}");
        // 画面への断り (`Refusal`) の `kind` も、同じ名前 (画面と CLI が、同じ断りを同じ名前で見分ける)。
        let refusal = serde_json::to_value(Refusal::from(failure)).expect("json");
        assert_eq!(refusal["kind"], json["kind"], "{failure:?}");
        assert_eq!(refusal["message"], failure.to_string(), "{failure:?}");
    }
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
        serde_json::to_string(&Greeting::Hello(Hello::client(0))).expect("json"),
        r#"{"hello":{"protocol":0,"instance":"0000000000000001"}}"#.to_owned(),
        serde_json::to_string(&Envelope {
            id: None,
            retry: false,
            request: Request::Show,
        })
        .expect("json"),
        serde_json::to_string(&Envelope {
            id: Some("0".parse().expect("id")),
            retry: true,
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

/// 記録と、いまの形を比べた結果。
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// 記録のとおり。
    Unchanged,
    /// 版は同じなのに、形が変わった。版を上げる。
    BumpTheVersion,
    /// 版が変わった (記録がまだない場合も)。記録を書き直す。
    RecordTheNewVersion,
}

/// `recorded` は記録のファイルの中身。`version` と `fingerprint` は、いまのもの。
fn compare(recorded: &str, version: u32, fingerprint: &str) -> Verdict {
    if recorded == record(version, fingerprint) {
        return Verdict::Unchanged;
    }
    let same_version = recorded
        .lines()
        .next()
        .is_some_and(|line| line == format!("version {version}"));
    if same_version {
        Verdict::BumpTheVersion
    } else {
        Verdict::RecordTheNewVersion
    }
}

#[test]
fn the_wire_shape_does_not_change_without_a_new_protocol_version() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FINGERPRINT);
    let recorded = std::fs::read_to_string(&path).unwrap_or_default();
    let now = record(PROTOCOL_VERSION, &fingerprint());
    match compare(&recorded, PROTOCOL_VERSION, &fingerprint()) {
        Verdict::Unchanged => {}
        Verdict::BumpTheVersion => panic!(
            "アプリと CLI が交わす JSON の形が変わりました。bump PROTOCOL_VERSION:\n\
             1. crates/aoto-ipc/src/lib.rs の PROTOCOL_VERSION を 1 上げる \
             (古い CLI と新しいアプリが、互いを見つけられなくなります。上げないと、\
             依頼が実行されたあとで応答が読めずに失敗します)\n\
             2. scripts/update-protocol.sh を実行し、{FINGERPRINT} をコミットする\n\
             (apps/desktop/src/bindings が古いだけなら、先に scripts/gen-types.sh)\n\
             記録:\n{recorded}いま:\n{now}"
        ),
        Verdict::RecordTheNewVersion => {
            if std::env::var_os("AOTO_UPDATE_PROTOCOL").is_some() {
                std::fs::write(&path, &now).expect("write");
                return;
            }
            panic!(
                "PROTOCOL_VERSION を変えたら、scripts/update-protocol.sh を実行して \
                 {FINGERPRINT} をコミットしてください。\n記録:\n{recorded}いま:\n{now}"
            );
        }
    }
}

/// 上の検査の 3 つの分かれ道。レビュー (#84): 「同じ版のまま形が変わった」の道は、どのテストも通っていなかった
/// (版を戻す変異は、記録の書き直しを求める道で落ちる)。
#[test]
fn a_changed_shape_under_the_same_version_asks_for_a_bump_and_a_new_version_asks_for_a_new_record()
{
    let recorded = record(7, "00000000000000aa");
    assert_eq!(
        compare(&recorded, 7, "00000000000000aa"),
        Verdict::Unchanged
    );
    // 形だけが変わった: 記録を書き直させない。版を上げさせる。
    assert_eq!(
        compare(&recorded, 7, "00000000000000bb"),
        Verdict::BumpTheVersion
    );
    // 版を上げた (形が同じでも違っても)・下げた・記録がない・記録が壊れている: 記録を書き直す。
    for (recorded, version) in [
        (recorded.as_str(), 8),
        (recorded.as_str(), 6),
        ("", 7),
        ("fingerprint 00000000000000aa\n", 7),
        ("version 70\nfingerprint 00000000000000aa\n", 7),
    ] {
        for fingerprint in ["00000000000000aa", "00000000000000bb"] {
            assert_eq!(
                compare(recorded, version, fingerprint),
                Verdict::RecordTheNewVersion,
                "{recorded:?} {version}"
            );
        }
    }
    // いまの記録は、いまの版のもの (形を変えたら、上のテストが「版を上げる」で落ちる)。
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FINGERPRINT);
    let recorded = std::fs::read_to_string(path).expect("the fingerprint file");
    assert_ne!(
        compare(&recorded, PROTOCOL_VERSION, "a shape that is not this one"),
        Verdict::RecordTheNewVersion,
        "記録が、いまの版のものではありません: scripts/update-protocol.sh"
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

/// 画面に渡す通し番号は、JSON では 10 進の文字列。JavaScript の数は 2⁵³ を超えると 1 つずつ数えられないので、
/// 数として渡すと、大きい番号どうしが同じに見える。文字列なら `u64` の端まで 1 つも落とさない。
#[test]
fn the_sequence_number_reaches_the_window_as_exact_decimal_text() {
    let view = |sequence: u64| View {
        document: DocumentId::named(b""),
        sequence,
        project: Session::default().project().clone(),
        revision: 0.into(),
        runtime: Session::default().runtime().clone(),
        path: None,
        dirty: false,
    };
    for sequence in [0, 1, 9_007_199_254_740_992, 9_007_199_254_740_993, u64::MAX] {
        let json = serde_json::to_value(view(sequence)).expect("json");
        assert_eq!(json["sequence"], sequence.to_string());
        let back: View = serde_json::from_value(json).expect("view");
        assert_eq!(back.sequence, sequence);
    }
    // 同じ番号は、同じ文字列だけ (画面は文字列を比べる)。数や、別の書き方は読まない。
    for other in [
        serde_json::json!(7),
        serde_json::json!("07"),
        serde_json::json!("+7"),
        serde_json::json!("-1"),
        serde_json::json!("18446744073709551616"),
        serde_json::json!(""),
    ] {
        let mut json = serde_json::to_value(view(7)).expect("json");
        json["sequence"] = other.clone();
        assert!(serde_json::from_value::<View>(json).is_err(), "{other}");
    }
}
