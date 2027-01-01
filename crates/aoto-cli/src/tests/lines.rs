//! 1 行が、どの依頼になるか。

use super::*;

/// 読むだけの行に前提を書いたら、黙って捨てずに断る。変える行では、依頼に入る。
#[test]
fn a_premise_on_a_line_that_only_reads_is_refused() {
    for (line, reads) in [
        ("midi-read a.mid", true),
        ("render a.wav --song", true),
        ("midi-export a.mid --song", true),
        ("show", true),
        ("sound-play a.wav", true),
        ("sound-stop", true),
        ("audio-restart", true),
        ("midi-import a.mid 1 1 --from 1", false),
    ] {
        let words = ["aoto", "--expected-revision", "5"].into_iter();
        let cli = Cli::try_parse_from(words.chain(line.split(' '))).expect("a line");
        let refused = matches!(
            request(&cli, std::io::empty()),
            Err(CliError::NothingToExpect)
        );
        assert_eq!(refused, reads, "{line}");
    }
}

#[test]
fn subcommands_map_to_core_commands() {
    assert_eq!(
        parse(&["clip-launch", "2", "3"]),
        Action::Command(Command::ClipLaunch {
            track: 2.into(),
            scene: 3.into()
        })
    );
    assert_eq!(
        parse(&["device-set-param", "1", "5", "gain_db", "-6.5"]),
        Action::Command(Command::tune(1, ParamId::GainDb, -6.5))
    );
    assert_eq!(
        parse(&["device-set-param", "2", "1", "instrument", "kick"]),
        Action::Command(Command::tune(
            2,
            ParamId::Instrument,
            aoto_core::Instrument::Kick
        ))
    );
    assert_eq!(
        parse(&["device-set-param", "1", "4", "filter", "highpass"]),
        Action::Command(Command::tune(
            1,
            ParamId::Filter,
            aoto_core::Filter::Highpass
        ))
    );
    assert_eq!(parse(&["undo"]), Action::Command(Command::Undo));
}

#[test]
fn every_line_the_gui_shows_reproduces_its_request() {
    const FIX: &str = "apps/desktop/src/logic/cli.ts (行を作る関数) を直すか、\
        apps/desktop/src/logic/cli.test.ts の EXAMPLES に例を足して、\
        apps/desktop で `npx vitest run src/logic/cli.test.ts -u` を実行してください \
        (crates/aoto-cli/fixtures/gui-cli-lines.json が書き直されます)。";
    let entries: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../fixtures/gui-cli-lines.json")).expect("fixture");
    let mut seen = std::collections::BTreeSet::new();
    for entry in entries {
        let line = entry["line"].as_str().expect("line");
        let request: Request = serde_json::from_value(entry["request"].clone())
            .unwrap_or_else(|error| panic!("{line}: 依頼として読めません: {error}\n{FIX}"));
        assert_eq!(
            request_from_line(line),
            request,
            "画面に出る行を実行しても、画面の操作と同じ依頼になりません: {line}\n{FIX}"
        );
        let name = match &entry["request"]["command"]["type"] {
            serde_json::Value::String(kind) => kind.replace('_', "-"),
            _ if entry["request"]["op"] == "export" => "render".to_owned(),
            _ if entry["request"]["keys"] == serde_json::json!([]) => "keys-clear".to_owned(),
            _ if entry["request"]["into"]["type"] == "sliced" => "sound-slice".to_owned(),
            _ => entry["request"]["op"]
                .as_str()
                .expect("op")
                .replace('_', "-"),
        };
        seen.insert(name);
    }
    let missing: Vec<String> = Cli::command()
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        .filter(|name| !seen.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "画面に出る行の例が無いサブコマンドがあります: {missing:?}\n{FIX}"
    );
}

#[test]
fn file_actions_need_the_running_app() {
    assert_eq!(
        parse(&["save"]),
        Action::File(FileAction::Save {
            path: None,
            overwrite: None
        })
    );
    // 上書きは、置き換える版の指紋を書く。「何があっても」という書き方はない。
    let identity = format!("sha256:{}:1234", "ab".repeat(32));
    assert_eq!(
        parse(&["save", "--overwrite", &identity, "song.aoto"]),
        Action::File(FileAction::Save {
            path: Some(PathBuf::from("song.aoto")),
            overwrite: Some(FileIdentity {
                bytes: 1234,
                sha256: "ab".repeat(32)
            })
        })
    );
    for bad in [
        &["save", "--overwrite"][..],
        &["save", "song.aoto", "--overwrite"],
        &["save", "--overwrite", "yes", "song.aoto"],
        &["save", "--overwrite", "sha256:abc:1", "song.aoto"],
    ] {
        let args = std::iter::once("aoto").chain(bad.iter().copied());
        assert!(Cli::try_parse_from(args).is_err(), "{bad:?}");
    }
    assert_eq!(
        parse(&["open", "song.aoto"]),
        Action::File(FileAction::Open {
            path: PathBuf::from("song.aoto")
        })
    );
    let folder = aoto_cases::Folder::new("nolive");
    let path = folder.join("song.aoto");
    assert_eq!(
        parse(&["quit"]),
        Action::File(FileAction::Quit { discard: false })
    );
    assert_eq!(
        parse(&["quit", "--discard"]),
        Action::File(FileAction::Quit { discard: true })
    );
    for args in [
        &["new"][..],
        &["save", "x.aoto"],
        &["open", "x.aoto"],
        &["quit"],
        &["quit", "--discard"],
    ] {
        let cli = Cli {
            project: path.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        let error = run(&cli).expect_err("needs --live").to_string();
        assert!(error.contains("--live"), "{error}");
    }
    assert!(!path.exists());
}

#[test]
fn playback_commands_are_refused_on_a_project_file_and_point_to_live_and_render() {
    let folder = aoto_cases::Folder::new("playback");
    let path = folder.join("song.aoto");
    let cli = |args: &[&str]| Cli {
        project: path.clone(),
        live: false,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    run(&cli(&["track-add", "Bass"])).expect("add");
    run(&cli(&["scene-add", "Drop"])).expect("scene");
    run(&cli(&["clip-set", "1", "1", "Riff"])).expect("clip");
    let saved = std::fs::read(&path).expect("read");
    for args in [
        &["clip-launch", "1", "1"][..],
        &["scene-launch", "1"],
        &["track-stop", "1"],
        // 指したものがなくても、同じ理由で断る (ファイルを読む前に分かる)。
        &["scene-launch", "9"],
    ] {
        let error = run(&cli(args)).expect_err("refused").to_string();
        for part in [args[0], "--live", "aoto render", "--scene <SCENE>"] {
            assert!(error.contains(part), "{args:?}: {error:?} lacks {part:?}");
        }
        assert_eq!(std::fs::read(&path).expect("read"), saved, "{args:?}");
    }

    // ファイルがまだなければ、作りもしない。
    std::fs::remove_file(&path).expect("remove");
    assert!(run(&cli(&["scene-launch", "1"])).is_err());
    assert!(!path.exists());

    // --live なら、そのまま依頼になる。
    assert_eq!(
        request(&cli(&["--live", "scene-launch", "1"]), std::io::empty()).expect("request"),
        Request::Dispatch {
            command: Command::SceneLaunch { scene: 1.into() },
            expected: Expected::NOTHING,
            gesture: None,
        }
    );
}

#[test]
fn batch_reads_its_commands_from_the_argument_or_from_standard_input() {
    const COMMANDS: &str = r#"[{"type":"track_add","name":"Bass"},
        {"type":"device_set_param","track":1,"device":5,"param":"gain_db","value":-6},
        {"type":"note_move","track":1,"scene":{"clip":15},"note":{"id":20},"pitch":60,"start":1.5}]"#;
    let expected = Request::Batch {
        commands: vec![
            Command::TrackAdd {
                name: "Bass".to_owned(),
            },
            Command::tune(1, ParamId::GainDb, -6.0),
            Command::NoteMove {
                track: 1.into(),
                scene: "clip:15".parse().expect("clip id"),
                note: "id:20".parse().expect("note id"),
                pitch: 60,
                start: 1.5,
            },
        ],
        expected: Expected::NOTHING,
        gesture: None,
    };
    assert_eq!(request_of(&["batch", COMMANDS], ""), Ok(expected.clone()));
    assert_eq!(request_of(&["batch"], COMMANDS), Ok(expected.clone()));
    assert_eq!(request_of(&["batch", "-"], COMMANDS), Ok(expected.clone()));
    // 引数があれば、標準入力は読まない。
    assert_eq!(
        request_of(&["batch", COMMANDS], "not json"),
        Ok(expected.clone())
    );
    let Request::Batch { commands, .. } = expected else {
        panic!("a batch")
    };
    assert_eq!(
        request_of(
            &[
                "--expected-revision",
                "7",
                "--gesture",
                "drag",
                "batch",
                COMMANDS
            ],
            ""
        ),
        Ok(Request::Batch {
            commands,
            expected: Expected::revision(7.into()),
            gesture: Some("drag".to_owned()),
        })
    );
    // 読めないものは、形の例つきで断る。
    for (argument, input) in [
        (Some("{}"), ""),
        (Some("[{\"type\":\"nope\"}]"), ""),
        (Some("[{\"type\":\"tempo_set\"}]"), ""),
        (None, ""),
        (Some("-"), "tempo-set 120"),
    ] {
        let args: Vec<&str> = std::iter::once("batch").chain(argument).collect();
        let error = request_of(&args, input).expect_err("not commands");
        assert!(
            error.contains("batch needs a JSON array of commands") && error.contains("tempo_set"),
            "{args:?}: {error}"
        );
    }
}

#[test]
fn a_gesture_goes_with_edits_only() {
    assert_eq!(
        request_of(&["--gesture", "tempo", "tempo-set", "140"], ""),
        Ok(Request::Dispatch {
            command: Command::TempoSet { bpm: 140.0 },
            expected: Expected::NOTHING,
            gesture: Some("tempo".to_owned()),
        })
    );
    // オプションは、サブコマンドのあとにも書ける。
    assert_eq!(
        request_of(&["tempo-set", "140", "--gesture", "tempo"], ""),
        request_of(&["--gesture", "tempo", "tempo-set", "140"], "")
    );
    for args in [
        &["--gesture", "k", "show"][..],
        &["--gesture", "k", "new"],
        &["--gesture", "k", "save"],
        &["--gesture", "k", "open", "a.aoto"],
        &["--gesture", "k", "render", "out.wav", "--scene", "1"],
    ] {
        let error = request_of(args, "").expect_err("nothing to merge");
        assert!(
            error.contains("--gesture goes with a command that edits"),
            "{args:?}: {error}"
        );
    }
}

#[test]
fn selectors_are_a_number_or_an_id() {
    let track: aoto_core::TrackRef = "id:7".parse().expect("track id");
    assert_eq!(
        parse(&["track-remove", "id:7"]),
        Action::Command(Command::TrackRemove { track })
    );
    assert_eq!(
        parse(&["note-move", "2", "clip:15", "id:20", "60", "1.5"]),
        Action::Command(Command::NoteMove {
            track: 2.into(),
            scene: "clip:15".parse().expect("clip id"),
            note: "id:20".parse().expect("note id"),
            pitch: 60,
            start: 1.5,
        })
    );
    for bad in [
        &["track-remove", "0x1"][..],
        &["track-remove", "clip:1"],
        &["scene-launch", "clip:1"],
        &["clip-launch", "1", "id:"],
    ] {
        let error = Cli::try_parse_from(std::iter::once("aoto").chain(bad.iter().copied()))
            .expect_err("accepted")
            .to_string();
        assert!(error.contains("id:<n>"), "{error}");
    }
}
