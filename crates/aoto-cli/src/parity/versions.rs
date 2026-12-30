//! 版・送り直しを、CLI から本物のアプリ (`App`) まで通して確かめる。

use super::*;

use std::io::{BufRead, BufReader};

use std::os::unix::net::{UnixListener, UnixStream};

/// 版の違うクライアントも、版を交わさないクライアント (版 3 までの CLI) も、アプリの何も変えられない。
#[test]
fn a_client_of_another_version_or_without_a_handshake_changes_nothing_in_the_app() {
    use aoto_ipc::{Failure, PROTOCOL_MADE, PROTOCOL_VERSION};
    let workspace = Workspace::new();
    let (live, file) = live_app_with_a_saved_project(&workspace);
    let before = (state(&live), std::fs::read(&file).expect("read"));
    // どれも、版 3 の CLI なら通っていた依頼。
    let requests = [
        r#"{"op":"dispatch","command":{"type":"tempo_set","bpm":61.0}}"#.to_owned(),
        r#"{"op":"dispatch","command":{"type":"tempo_set","bpm":62.0},"expected_revision":1}"#
            .to_owned(),
        r#"{"op":"new"}"#.to_owned(),
        r#"{"op":"save","path":null}"#.to_owned(),
        format!(r#"{{"id":"a","request":{{"op":"save","path":{file:?}}}}}"#),
    ];
    let hellos = [None, Some(105), Some(PROTOCOL_VERSION ^ 1), Some(1)];
    for request in &requests {
        for hello in hellos {
            let stream = UnixStream::connect(&live.socket).expect("connect");
            let mut reader = BufReader::new(&stream);
            let mut sent = hello.map_or_else(String::new, |protocol| {
                format!("{{\"hello\":{{\"protocol\":{protocol}}}}}\n")
            });
            sent.push_str(request);
            sent.push('\n');
            // アプリが先に閉じると、書き込みは途中で失敗してよい。
            let _ = (&stream).write_all(sent.as_bytes());
            let mut reply = String::new();
            reader.read_line(&mut reply).expect("a reply");
            assert_eq!(
                serde_json::from_str::<Response>(&reply).expect("json"),
                Response::Error(Failure::ProtocolMismatch {
                    server: PROTOCOL_VERSION,
                    client: hello,
                    server_made: PROTOCOL_MADE,
                    client_made: None,
                }),
                "{hello:?} {request}"
            );
            reply.clear();
            assert_eq!(reader.read_line(&mut reply).unwrap_or(0), 0, "閉じるはず");
            assert_eq!(
                (state(&live), std::fs::read(&file).expect("read")),
                before,
                "{hello:?} {request}: 版の合わない依頼が、アプリを変えました"
            );
        }
    }
}

/// 最初の 1 行に `greeting` と答えるだけの相手に対して、CLI を実行する。返すのは、CLI の結果と、そのあとに相手へ届いた行。
pub(crate) fn against_an_app_that_greets(
    greeting: &str,
    arguments: &[&str],
) -> (Result<String, String>, String) {
    let workspace = Workspace::new();
    let socket = workspace.dir.join("other.sock");
    let listener = UnixListener::bind(&socket).expect("bind");
    std::thread::scope(|scope| {
        let app = scope.spawn(|| {
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).expect("hello");
            (&stream)
                .write_all(format!("{greeting}\n").as_bytes())
                .expect("write");
            line.clear();
            reader.read_line(&mut line).expect("a line, or the end");
            line
        });
        let result = run_with(&cli(&["--live"], &words(arguments)), &socket)
            .map_err(|error| error.to_string());
        (result, app.join().expect("app"))
    })
}

/// 版が合わないとき、CLI は依頼を送らず、どちらが古いかを言う。
#[test]
fn the_cli_sends_nothing_to_an_app_of_another_version_and_says_which_side_is_older() {
    use aoto_ipc::PROTOCOL_VERSION as OURS;
    // 相手は、別の形を話すビルド: 日時の新しいもの・古いもの・分からないもの。
    let other = OURS ^ 1;
    let refused = |server: u32, made: &str| {
        format!(
            r#"{{"error":{{"kind":"protocol_mismatch","server":{server},"client":{OURS}{made}}}}}"#
        )
    };
    let app_is_newer = "the aoto command line is older than the app";
    let app_is_older = "the app is older than the aoto command line";
    let cases = [
        (refused(other, r#","server_made":2,"client_made":1"#), app_is_newer),
        (refused(other, r#","server_made":1,"client_made":2"#), app_is_older),
        (refused(other, ""), "which one is older cannot be told"),
        // 手で番号を上げていたころのアプリ (日時を言わない)。
        (refused(105, ""), app_is_older),
        (r#"{"hello":{"protocol":105}}"#.to_owned(), app_is_older),
        // 版を交わさないアプリ (版 3 まで) は、版の 1 行を依頼として読もうとして、こう答える。
        (
            r#"{"error":{"kind":"bad_request","message":"missing field `op` at line 1 column 24"}}"#.to_owned(),
            "it is older than this aoto command line",
        ),
    ];
    let ours = aoto_ipc::protocol_name(OURS);
    for (greeting, older) in cases {
        for arguments in [&["tempo-set", "61"][..], &["new"], &["show"]] {
            let (result, sent) = against_an_app_that_greets(&greeting, arguments);
            let error = result.expect_err("版が合わないのに通った");
            assert!(error.contains(older), "{greeting}: {error}");
            assert!(
                error.contains(&format!("IPC protocol {ours}"))
                    || error.contains(&format!("speaks {ours}")),
                "{greeting}: {error}"
            );
            assert_eq!(sent, "", "{greeting}: 依頼を送った");
        }
    }
}

/// 自分の版の場所に誰もいなくても、同じフォルダで別の版のアプリが動いていれば、その全部と、どちらが古いかを言う。
/// そのアプリには、版を名乗るだけで、依頼は送らない。
#[test]
fn the_cli_names_every_app_of_another_version_and_sends_it_no_request() {
    use aoto_ipc::{default_socket_name, PROTOCOL_VERSION as OURS};
    let workspace = Workspace::new();
    let others = [(105, ""), (OURS ^ 1, r#","server_made":1,"client_made":2"#)];
    let listeners = others.map(|(version, _)| {
        UnixListener::bind(workspace.dir.join(default_socket_name(version))).expect("bind")
    });
    let own = workspace.dir.join(default_socket_name(OURS));
    std::thread::scope(|scope| {
        let apps: Vec<_> = others.iter().zip(&listeners).map(|((version, made), listener)| {
            scope.spawn(move || {
                let (stream, _) = listener.accept().expect("accept");
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).expect("hello");
                writeln!(&stream, r#"{{"error":{{"kind":"protocol_mismatch","server":{version},"client":{OURS}{made}}}}}"#)
                    .expect("write");
                line.clear();
                reader.read_line(&mut line).expect("the end");
                line
            })
        }).collect();
        let error = run_with(&cli(&["--live"], &words(&["new"])), &own)
            .expect_err("no app of this version")
            .to_string();
        for app in apps {
            assert_eq!(app.join().expect("app"), "", "依頼を送った");
        }
        for (version, _) in others {
            assert!(error.contains(&default_socket_name(version)), "{error}");
        }
        let older = error
            .matches("the app is older than the aoto command line")
            .count();
        assert_eq!(older, 2, "{error}");
    });
}

/// 手放すと、`socket` で接続を待っているスレッドに、やめるよう知らせる。
pub(crate) struct StopOnDrop<'a> {
    pub(crate) stop: &'a std::sync::atomic::AtomicBool,
    pub(crate) socket: &'a Path,
}

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = UnixStream::connect(self.socket);
    }
}

/// アプリの手前で中継する。ただし、最初の `lost` 本の接続では、依頼への応答を CLI に渡さずに切る
/// (アプリは実行し終えている)。`exchange` には、中継のソケットの場所を渡す。
pub(crate) fn through_a_relay_that_loses_responses(
    upstream: &Path,
    lost: usize,
    exchange: impl FnOnce(&Path),
) {
    through_a_relay_that_loses_responses_and_then(upstream, lost, &|| {}, exchange);
}

/// [`through_a_relay_that_loses_responses`] と同じ。応答を捨てるたびに、CLI の側を切る前に `then` を呼ぶ。
pub(crate) fn through_a_relay_that_loses_responses_and_then(
    upstream: &Path,
    lost: usize,
    then: &(dyn Fn() + Sync),
    exchange: impl FnOnce(&Path),
) {
    let workspace = Workspace::new();
    let socket = workspace.dir.join("relay.sock");
    let listener = UnixListener::bind(&socket).expect("bind");
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for (index, client) in listener.incoming().enumerate() {
                if stop.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let client = client.expect("accept");
                let app = UnixStream::connect(upstream).expect("connect");
                let (mut from_client, mut from_app) =
                    (BufReader::new(&client), BufReader::new(&app));
                // 1 行めは版、2 行めが依頼。
                for line_number in 0.. {
                    let mut line = String::new();
                    if from_client.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    (&app).write_all(line.as_bytes()).expect("forward");
                    let mut reply = String::new();
                    from_app.read_line(&mut reply).expect("reply");
                    if index < lost && line_number == 1 {
                        then();
                        break;
                    }
                    let _ = (&client).write_all(reply.as_bytes());
                }
            }
        });
        // `exchange` の中で落ちても、中継を止める (止めないと、テストが落ちずに待ち続ける)。
        let stopping = StopOnDrop {
            stop: &stop,
            socket: &socket,
        };
        exchange(&socket);
        drop(stopping);
    });
}

/// レビュー (#79): アプリは実行してから応答を書くので、その前に接続が切れると、CLI には通ったかどうかが分からない。
/// CLI は同じ id で送り直し、アプリは 2 度めを実行せずに、最初の応答を返す。
#[test]
fn a_command_whose_response_was_lost_is_resent_and_runs_once() {
    let workspace = Workspace::new();
    let (live, _file) = live_app_with_a_saved_project(&workspace);
    for arguments in [
        // 2 度実行されると結果が変わるもの。
        &["track-add", "Lead"][..],
        &["scene-add", "Break"],
        &["undo"],
        &["scene-launch", "1"],
        &["batch", r#"[{"type":"track_add","name":"Pad"}]"#],
        &["new"],
        // 通らないものも、同じ断りが 1 度だけ。
        &["track-remove", "99"],
    ] {
        let (_, revision, before) = state(&live);
        let mut output = None;
        through_a_relay_that_loses_responses(&live.socket, 1, |relay| {
            output = Some(run_with(&cli(&["--live"], &words(arguments)), relay));
        });
        let (_, revision_now, after) = state(&live);
        match output.expect("ran") {
            Ok(output) => {
                // 実行は 1 度だけ。返ってきたのは、その 1 度の結果。
                assert_eq!(after.sequence, before.sequence + 1, "{arguments:?}");
                let json: serde_json::Value = serde_json::from_str(&output).expect("json");
                assert_eq!(json["sequence"], after.sequence, "{arguments:?}");
                assert_eq!(json["revision"], revision_now.get(), "{arguments:?}");
                assert_eq!(
                    json["document"],
                    after.document.to_string(),
                    "{arguments:?}"
                );
                assert!(revision_now.get() <= revision.get() + 1 || arguments == ["new"]);
            }
            Err(error) => {
                assert_eq!(arguments, ["track-remove", "99"], "{error}");
                assert_eq!(error.to_string(), "track 99 does not exist");
                assert_eq!(after, before);
            }
        }
    }
    // 尋ね直すのは 1 度だけ。2 度切れたら「結果は分からない」で終わる (実行は 1 度)。
    let (_, _, before) = state(&live);
    through_a_relay_that_loses_responses(&live.socket, 2, |relay| {
        let error = run_with(&cli(&["--live"], &words(&["track-add", "Sub"])), relay)
            .expect_err("2 度切れた");
        let (text, code) = failure_report(&error);
        assert_eq!(code, 3, "{text}");
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(report["kind"], "outcome_unknown", "{text}");
        let message = report["error"].as_str().expect("error");
        assert!(
            message.contains("whether it was carried out is unknown")
                && message.contains("aoto --live show"),
            "{message}"
        );
    });
    assert_eq!(state(&live).2.sequence, before.sequence + 1);
}

/// レビュー (#84) の 1: 最初の 1 通が通ったあと、応答が届く前にアプリが待ち受けを始め直すと、覚えていた id はなくなる。
/// CLI は、始め直したアプリに送り直しを送らず (送れば、もう 1 度実行される)、「結果は分からない」を種類つきで言って、
/// 終了コード 3 で終わる。
#[test]
fn when_the_app_started_listening_again_the_cli_says_the_outcome_is_unknown_and_nothing_runs_twice()
{
    let workspace = Workspace::new();
    let (live, _file) = live_app_with_a_saved_project(&workspace);
    let socket = live.socket.clone();
    let app = Arc::clone(&live.app);
    let live = Mutex::new(Some(live));
    let view = || app.lock().expect("lock").view();
    for arguments in [&["track-add", "Sub"][..], &["new"], &["track-remove", "99"]] {
        let before = view();
        let again = || {
            let mut live = live.lock().expect("lock");
            *live = live.take().map(LiveApp::listening_again);
        };
        let mut output = None;
        through_a_relay_that_loses_responses_and_then(&socket, 1, &again, |relay| {
            output = Some(run_with(&cli(&["--live"], &words(arguments)), relay));
        });
        let error = output.expect("ran").expect_err("結果は分からないはず");
        let (text, code) = failure_report(&error);
        assert_eq!(code, 3, "{arguments:?}: {text}");
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(report["kind"], "outcome_unknown", "{text}");
        assert!(
            report["error"]
                .as_str()
                .is_some_and(|error| error.contains("is not the one the request was sent to")),
            "{text}"
        );
        // 実行は、最初の 1 通の 1 度だけ (通らない依頼は、0 度)。
        let ran = u64::from(arguments != ["track-remove", "99"]);
        assert_eq!(view().sequence, before.sequence + ran, "{arguments:?}");
    }
}

/// 最初の 1 通が通ったあと、応答が届く前に文書が替わると (画面の「新規」)、アプリは応答の中身を捨てていて、
/// 結果だけを覚えている。CLI は、種類 (`already_done`) と分かっていること (通ったか、文書、revision、通し番号) を
/// 標準エラーに書いて、終了コード 4 で終わる。
#[test]
fn a_result_that_is_no_longer_kept_is_reported_with_its_kind_and_what_is_known() {
    let workspace = Workspace::new();
    let (live, _file) = live_app_with_a_saved_project(&workspace);
    let (_, _, before) = state(&live);
    let replace = || {
        let new = Request::New {
            expected: Expected::NOTHING,
        };
        live.app().execute(&new).expect("new");
    };
    let mut output = None;
    through_a_relay_that_loses_responses_and_then(&live.socket, 1, &replace, |relay| {
        output = Some(run_with(
            &cli(&["--live"], &words(&["track-add", "Sub"])),
            relay,
        ));
    });
    let error = output.expect("ran").expect_err("中身は残っていないはず");
    let (text, code) = failure_report(&error);
    assert_eq!(code, 4, "{text}");
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        report,
        serde_json::json!({
            "error": error.to_string(),
            "kind": "already_done",
            "succeeded": true,
            "document": before.document.to_string(),
            "revision": before.revision.get() + 1,
            "sequence": before.sequence + 1,
        }),
        "{text}"
    );
    assert!(
        error.to_string().contains("nothing was done again"),
        "{error}"
    );
    // 実行は、最初の 1 通と、画面の「新規」だけ。
    assert_eq!(state(&live).2.sequence, before.sequence + 2);

    // ほかの失敗は、終了コード 1。アプリが返した断りには、種類が付く。
    let stale = run_with(
        &cli(&["--live", "--expected-revision", "999"], &words(&["undo"])),
        &live.socket,
    )
    .expect_err("stale");
    let (text, code) = failure_report(&stale);
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        (code, &report["kind"]),
        (1, &serde_json::json!("stale")),
        "{text}"
    );
    assert_eq!(
        report.as_object().map(serde_json::Map::len),
        Some(2),
        "{text}"
    );
    let usage = run_with(&cli(&[], &words(&["new"])), &live.socket).expect_err("needs --live");
    let (text, code) = failure_report(&usage);
    assert_eq!(
        (code, text),
        (
            1,
            serde_json::json!({ "error": usage.to_string() }).to_string()
        )
    );
}

/// `aoto --help` が、終了コードと、ファイルの文書の名前が場所だけを表すことを言う。
#[test]
fn the_help_states_the_exit_codes_and_what_a_file_document_id_identifies() {
    use clap::CommandFactory;
    let help = Cli::command().render_long_help().to_string();
    for said in [
        "終了コード",
        "3  (--live) 結果が分からない (\"kind\":\"outcome_unknown\")",
        "4  (--live) もう実行してある (\"kind\":\"already_done\")",
        "5  競合 (\"kind\":\"conflict\")",
        "6  待ちきれなかった (\"kind\":\"locked\")",
        // 待つ長さは、実際に待つ長さ (aoto_file::LOCK_WAIT) と同じことを言う。
        &format!("{} 秒待っても", aoto_file::LOCK_WAIT.as_secs()),
        "save --overwrite sha256:<found の sha256>:<found の bytes>",
        "recover --force",
        "7  実行されたが、ディスクへの書き出しを確かめられなかった (\"kind\":\"not_durable\")",
        "8  (--live) 仕事をやめた (\"kind\":\"cancelled\")",
        "9  (--live) 別の仕事が進んでいるので、始めなかった (\"kind\":\"job_running\")",
        "同じコマンドをもう 1 度実行しない",
        "名前が表すのは、ファイルの場所だけ",
    ] {
        assert!(help.contains(said), "{said}\n{help}");
    }
}
