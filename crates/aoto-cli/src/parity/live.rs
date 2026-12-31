//! 起動中のアプリと、保存・前提。

use super::*;

/// 起動中のアプリの代わり ([`LiveApp`]) を、保存済みのプロジェクトを開いた状態で始める。返すのは、そのファイルも。
pub(crate) fn live_app_with_a_saved_project(workspace: &Workspace) -> (LiveApp, PathBuf) {
    let live = LiveApp::start(workspace.dir.join("app.sock"));
    let file = workspace.dir.join("song.aoto");
    aoto_file::save(&file, &Session::demo(), aoto_file::Belief::Unchecked).expect("save");
    let open = ["open".to_owned(), file.to_string_lossy().into_owned()];
    run_with(&cli(&["--live"], &open), &live.socket).expect("open");
    let edit = ["tempo-set".to_owned(), "99".to_owned()];
    run_with(&cli(&["--live"], &edit), &live.socket).expect("edit");
    (live, file)
}

/// アプリの状態のうち、依頼が変えうるものすべて: 保存したら書かれる中身、revision、表示 (通し番号と文書の名前を含む)。
pub(crate) fn state(live: &LiveApp) -> (Vec<u8>, Revision, aoto_ipc::View) {
    let app = live.app();
    let session = app.document().session();
    (saved_form(session), session.revision(), app.view())
}

/// 起動中のアプリが開いているファイルを、ファイルモードの `aoto` が書き換えたあとの `--live save` は、
/// 終了コード 5 (`"kind":"conflict"`) で断られ、何も変えない。断りにある指紋 (`found`) を `--overwrite` に書けば通る。
#[test]
fn a_live_save_over_a_file_edited_in_between_exits_with_the_conflict_code_until_told_to_overwrite()
{
    let workspace = Workspace::new();
    let (live, file) = live_app_with_a_saved_project(&workspace);
    let file_arg = file.to_string_lossy().into_owned();
    let run = |target: &[&str], arguments: &[&str]| {
        run_with(&cli(target, &words(arguments)), &live.socket)
    };
    run(&["--project", &file_arg], &["tempo-set", "130"]).expect("the other writer");
    run(&["--live"], &["tempo-set", "140"]).expect("the app");
    let (before, on_disk) = (state(&live), std::fs::read(&file).expect("read"));

    let refused = run(&["--live"], &["save"]).expect_err("conflict");
    let (text, code) = failure_report(&refused);
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        (code, &report["kind"]),
        (5, &serde_json::json!("conflict")),
        "{text}"
    );
    assert_eq!(state(&live), before, "断られた保存は、アプリの何も変えない");
    assert_eq!(std::fs::read(&file).expect("read"), on_disk);

    // 断りの JSON の `found` が、そのときディスクにあった版。エラーの文には、そのまま書ける形で出ている。
    let found: FileIdentity = serde_json::from_value(report["found"].clone()).expect("found");
    let token = found.to_string();
    assert!(
        report["error"]
            .as_str()
            .expect("error")
            .contains(&format!("--overwrite {token}")),
        "{text}"
    );
    // 別の版の指紋では、置き換えない。
    let another = format!("sha256:{}:{}", "0".repeat(64), found.bytes);
    let refused = run(&["--live"], &["save", "--overwrite", &another]).expect_err("conflict");
    assert_eq!(failure_report(&refused).1, 5);
    assert_eq!(std::fs::read(&file).expect("read"), on_disk);
    run(&["--live"], &["save", "--overwrite", &token]).expect("on purpose");
    let saved = aoto_file::load(&file).expect("load");
    assert!((saved.project().tempo_at_start() - 140.0).abs() < f64::EPSILON);
    // 置き換えは済んだが、書き出しを確かめられなかった依頼は、起動中のアプリのものも、ファイルに対するものも、
    // 終了コード 7 (`"kind":"not_durable"`): 「通らなかった」(1) と、機械が見分けられる。
    let on_file = CliError::OnFile(aoto_app::Error::File(aoto_file::FileError::NotDurable {
        path: file.clone(),
        written: aoto_file::identity_at(&file)
            .expect("read")
            .expect("a file"),
        source: std::io::ErrorKind::StorageFull.into(),
    }));
    let live_one = CliError::App(aoto_ipc::Failure::NotDurable {
        message: "replaced".to_owned(),
    });
    for not_durable in [on_file, live_one] {
        let (text, code) = failure_report(&not_durable);
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(
            (code, &report["kind"]),
            (7, &serde_json::json!("not_durable")),
            "{text}"
        );
    }
    // 待ちきれなかった依頼は、ファイルに対しても、終了コード 6 (`"kind":"locked"`)。
    let locked = CliError::OnFile(aoto_app::Error::File(aoto_file::FileError::Locked {
        path: file.clone(),
        waited: aoto_file::LOCK_WAIT,
    }));
    let (text, code) = failure_report(&locked);
    let report: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(
        (code, &report["kind"]),
        (6, &serde_json::json!("locked")),
        "{text}"
    );
}

/// `show` が書き出す "document" と "revision" を、そのまま前提に書ける。起動中のアプリでも、プロジェクトファイルでも。
#[test]
fn what_show_prints_can_be_expected_by_the_next_command_on_the_app_and_on_a_file() {
    let workspace = Workspace::new();
    let (live, file) = live_app_with_a_saved_project(&workspace);
    let other = workspace.dir.join("other.aoto");
    std::fs::copy(&file, &other).expect("copy");
    let file_arg = file.to_string_lossy().into_owned();
    let other_arg = other.to_string_lossy().into_owned();
    let targets: [&[&str]; 2] = [&["--live"], &["--project", &file_arg]];
    for target in targets {
        let run = |arguments: &[&str]| {
            run_with(&cli(target, &words(arguments)), &live.socket).map_err(|e| e.to_string())
        };
        let shown =
            |output: String| -> serde_json::Value { serde_json::from_str(&output).expect("json") };
        let seen = shown(run(&["show"]).expect("show"));
        let document = seen["document"].as_str().expect("a document").to_owned();
        let revision = seen["revision"].to_string();
        let on_what_i_saw = |rest: &[&str]| -> Vec<String> {
            let seen = [
                "--expected-document",
                &document,
                "--expected-revision",
                &revision,
            ];
            words(&[&seen[..], rest].concat())
        };
        let run_seen = |rest: &[&str]| {
            run_with(&cli(target, &on_what_i_saw(rest)), &live.socket).map_err(|e| e.to_string())
        };
        // 見たままなら通る。答えにも、同じ文書の名前が入っている。
        let edited = shown(run_seen(&["tempo-set", "101"]).expect("edit"));
        assert_eq!(edited["document"], seen["document"], "{target:?}");
        // 見たあとに変わっていれば、通らない。何も変わらない。
        let before = (state(&live), workspace_files(&workspace));
        let error = run_seen(&["tempo-set", "102"]).expect_err("stale revision");
        assert!(error.contains("expected revision"), "{error}");
        // 別の文書を見ていたのなら、revision が合っていても通らない。
        let elsewhere = aoto_app::file_document(&other).to_string();
        let now = edited["revision"].to_string();
        for stale in [
            &["--expected-document", &elsewhere, "tempo-set", "103"][..],
            &[
                "--expected-document",
                &elsewhere,
                "--expected-revision",
                &now,
                "tempo-set",
                "103",
            ],
            &[
                "--expected-document",
                &elsewhere,
                "batch",
                r#"[{"type":"tempo_set","bpm":103}]"#,
            ],
            &["--expected-document", &elsewhere, "undo"],
        ] {
            let error = run(stale).expect_err("stale document");
            assert!(
                error.contains(&format!("expected document {elsewhere}"))
                    && error.contains(&format!("this is document {document}")),
                "{target:?} {stale:?}: {error}"
            );
        }
        assert_eq!(
            (state(&live), workspace_files(&workspace)),
            before,
            "{target:?}"
        );
        // 読むだけの操作には付けられない。文書の名前として読めないものは、形を言って断る。
        for reads in [&["show"][..], &["render", "out.wav", "--scene", "1"]] {
            let error = run(&[&["--expected-document", &document][..], reads].concat())
                .expect_err("nothing to expect");
            assert!(error.contains("--expected-document"), "{error}");
        }
        let unreadable = Cli::try_parse_from(["aoto", "--expected-document", "mine", "undo"])
            .expect_err("not a document id")
            .to_string();
        assert!(
            unreadable.contains("copy the \"document\" that show prints"),
            "{unreadable}"
        );
    }

    // 起動中のアプリ: 見たあとに「新規」が挟まると、別の文書も revision 0 から始まる (レビュー #79 で再現したもの)。
    let run = |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &live.socket).map_err(|e| e.to_string())
    };
    run(&["new"]).expect("new");
    let seen: serde_json::Value =
        serde_json::from_str(&run(&["show"]).expect("show")).expect("json");
    assert_eq!(seen["revision"], 0);
    let document = seen["document"].as_str().expect("a document").to_owned();
    run(&["new"]).expect("new");
    let before = state(&live);
    for refused in [
        &["tempo-set", "61"][..],
        &["batch", r#"[{"type":"tempo_set","bpm":61}]"#],
        // 見ていない文書は、捨てないし、保存もしない。
        &["new"],
        &["open", &other_arg],
        &["save", &other_arg],
    ] {
        let expecting = ["--expected-document", &document, "--expected-revision", "0"];
        let error = run(&[&expecting[..], refused].concat()).expect_err("another document");
        assert!(
            error.contains(&format!("expected document {document}")),
            "{refused:?}: {error}"
        );
        assert_eq!(state(&live), before, "{refused:?}");
    }
    // revision だけを前提にすると、通ってしまう。
    run(&["--expected-revision", "0", "tempo-set", "61"])
        .expect("the revision alone is not enough");
    // 文書を前提にした新規・開く・保存は、見たままなら通る。ファイルに対しては、--live が要ると言って断る。
    let now: serde_json::Value =
        serde_json::from_str(&run(&["show"]).expect("show")).expect("json");
    let document = now["document"].as_str().expect("a document").to_owned();
    // 保存先には、もうファイルがある。置き換えるのは、いまそこにある版。
    let there = aoto_file::identity_at(&other)
        .expect("read")
        .expect("a file")
        .token();
    run(&[
        "--expected-document",
        &document,
        "--expected-revision",
        "1",
        "save",
        "--overwrite",
        &there,
        &other_arg,
    ])
    .expect("save");
    run(&[
        "--expected-document",
        &document,
        "--expected-revision",
        "1",
        "new",
    ])
    .expect("new");
    for needs_the_app in [&["new"][..], &["open", &other_arg], &["save"]] {
        let arguments = [&["--expected-document", &document][..], needs_the_app].concat();
        let error = run_with(
            &cli(&["--project", &file_arg], &words(&arguments)),
            &live.socket,
        )
        .expect_err("needs --live")
        .to_string();
        assert!(error.contains("--live"), "{error}");
    }
}

/// 作業フォルダの下の、プロジェクトファイル (.aoto) とその中身。
pub(crate) fn workspace_files(workspace: &Workspace) -> Files {
    std::fs::read_dir(&workspace.dir)
        .expect("list")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "aoto")
        })
        .map(|path| (path.clone(), std::fs::read(&path).expect("read")))
        .collect()
}
