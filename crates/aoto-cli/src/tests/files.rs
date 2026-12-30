//! プロジェクトファイルに対して。

use super::*;

/// `asset-import --track --scene` は、参照とクリップを 1 つの編集で足す。空でないスロットなら、参照も足さない。
#[test]
fn an_import_can_fill_an_empty_slot_in_one_step() {
    let dir = temp("import-slot");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let project = dir.join("song.aoto");
    let file = std::fs::File::create(dir.join("tone.wav")).expect("create");
    let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
    writer.write(&[0.5; 100]).expect("write");
    writer.finish().expect("finish");
    let run = |args: &[&str]| {
        let line = Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        let output = run(&line).map_err(|error| error.to_string())?;
        serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
    };
    run(&["audio-track-add", "Loops"]).expect("track");
    run(&["scene-add", "A"]).expect("scene");
    let tone = dir.join("tone.wav").to_string_lossy().into_owned();
    let import = ["asset-import", &*tone, "--track", "1", "--scene", "1"];
    let placed = run(&import).expect("import");
    let clip = &placed["tracks"][0]["clips"][0];
    assert_eq!(clip["audio"]["asset"], placed["assets"][0]["id"]);
    let refused = run(&import).expect_err("the slot is taken");
    assert!(refused.contains("already"), "{refused}");
    assert_eq!(run(&["show"]).expect("show")["assets"], placed["assets"]);
    let undone = run(&["undo"]).expect("undo");
    assert!(undone["assets"].is_null(), "{undone}");
    assert!(undone["tracks"][0]["clips"][0].is_null(), "{undone}");
    for half in ["--track", "--scene"] {
        let line = ["aoto", "asset-import", &*tone, half, "1"];
        assert!(Cli::try_parse_from(line).is_err(), "{half}");
    }
}

/// `--new-track` と `--sampler` も、1 つの編集。行き先は 1 つしか書けない。
#[test]
fn an_import_can_fill_a_new_track_or_a_sampler_in_one_step() {
    let dir = temp("import-into");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let project = dir.join("song.aoto");
    let file = std::fs::File::create(dir.join("Break 1.wav")).expect("create");
    let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
    writer.write(&[0.5; 100]).expect("write");
    writer.finish().expect("finish");
    let run = |args: &[&str]| {
        let line = Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        let output = run(&line).map_err(|error| error.to_string())?;
        serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
    };
    run(&["track-add", "Synth"]).expect("track");
    let before = run(&["scene-add", "A"]).expect("scene");
    let tone = dir.join("Break 1.wav").to_string_lossy().into_owned();
    let placed = run(&["asset-import", &*tone, "--new-track", "--scene", "1"]);
    let placed = placed.expect("a new track");
    let (asset, track) = (&placed["assets"][0]["id"], &placed["tracks"][1]);
    assert_eq!(track["name"], "Break 1");
    assert_eq!(&track["clips"][0]["audio"]["asset"], asset);
    assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

    let sampled = run(&["asset-import", &*tone, "--sampler", "1"]).expect("a sampler");
    let devices = sampled["tracks"][0]["devices"].as_array().expect("devices");
    let own = devices.iter().find(|own| own["kind"] == "instrument");
    let own = own.expect("the instrument");
    assert_eq!(own["instrument"], "sampler");
    assert_eq!(own["sample"], sampled["assets"][0]["id"]);
    assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

    let hit = run(&["asset-import", &*tone, "--drums", "1", "--note", "38"]).expect("a pad");
    let pad = &hit["tracks"][0]["pads"][0];
    assert_eq!(
        (&pad["note"], &pad["name"]),
        (&38.into(), &"Break 1.wav".into())
    );
    assert_eq!(pad["sample"], hit["assets"][0]["id"]);
    let again = run(&["asset-import", &*tone, "--drums", "1", "--pad", "1"]).expect("a pad");
    assert_eq!(
        again["tracks"][0]["pads"][0]["sample"],
        again["assets"][1]["id"]
    );
    // ファイルに対しては、鳴らす相手がいない。
    let error = run(&["pad-play", "1", "1"]).expect_err("needs the app");
    assert!(error.contains("--live"), "{error}");
    run(&["undo"]).expect("undo");
    assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

    for wrong in [
        &["--drums", "1"][..],
        &["--note", "38"],
        &["--pad", "1"],
        &["--drums", "1", "--pad", "1", "--note", "38"],
        &["--drums", "1", "--note", "38", "--sampler", "1"],
        &["--drums", "1", "--note", "38", "--scene", "1"],
        &["--new-track"],
        &["--new-track", "--track", "1", "--scene", "1"],
        &["--sampler", "1", "--scene", "1"],
        &["--sampler", "1", "--track", "1", "--scene", "1"],
        &["--sampler", "1", "--new-track", "--scene", "1"],
    ] {
        let line = ["aoto", "asset-import", &*tone];
        let line = line.iter().chain(wrong);
        assert!(Cli::try_parse_from(line).is_err(), "{wrong:?}");
    }
    let mut help = command();
    let help = help.find_subcommand_mut("asset-import").expect("it");
    let help = help.render_long_help().to_string();
    assert!(
        help.contains("トラックの音源はサンプラーに替わり"),
        "{help}"
    );
}

/// `assets-import` は、いくつものファイルを 1 つの編集で入れ、FILE の順に、どこへ入ったかを答える。行き先は 1 つしか書けない。
#[test]
fn several_files_are_imported_in_one_step() {
    let dir = temp("import-several");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let project = dir.join("song.aoto");
    let sound = |name: &str, level: f32| {
        let file = std::fs::File::create(dir.join(name)).expect("create");
        let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
        writer.write(&[level; 100]).expect("write");
        writer.finish().expect("finish");
        dir.join(name).to_string_lossy().into_owned()
    };
    let (kick, hat) = (sound("Kick.wav", 0.5), sound("Hat.wav", 0.25));
    let run = |args: &[&str]| {
        let line = Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        let output = run(&line).map_err(|error| error.to_string())?;
        serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
    };
    run(&["audio-track-add", "Loops"]).expect("track");
    run(&["track-add", "Drums"]).expect("track");
    run(&["scene-add", "A"]).expect("scene");
    let before = run(&["scene-add", "B"]).expect("scene");

    let placed = run(&["assets-import", &kick, &hat, "--track", "1", "--scene", "1"]);
    let placed = placed.expect("two clips");
    for (at, name) in ["Kick.wav", "Hat.wav"].iter().enumerate() {
        assert_eq!(placed["assets"][at]["source"]["name"], *name);
        let landed = &placed["imported_together"][at];
        assert_eq!(landed["asset"], placed["assets"][at]["id"]);
        assert_eq!(landed["scene"], placed["scenes"][at]["id"]);
        let clip = &placed["tracks"][0]["clips"][at];
        assert_eq!(clip["audio"]["asset"], landed["asset"]);
    }
    assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

    let hit = run(&["assets-import", "--drums", "2", "--note", "36", &kick, &hat]);
    let hit = hit.expect("two pads");
    let pads = &hit["tracks"][1]["pads"];
    assert_eq!(
        (&pads[0]["note"], &pads[1]["note"]),
        (&36.into(), &37.into())
    );
    assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

    let refused = run(&["assets-import", &kick, "missing.wav"]).expect_err("no such file");
    assert!(
        refused.contains("1 of 2") && refused.contains("missing.wav"),
        "{refused}"
    );

    for wrong in [
        &["assets-import"][..],
        &["assets-import", "a.wav", "--track", "1"],
        &["assets-import", "a.wav", "--scene", "1"],
        &["assets-import", "a.wav", "--drums", "1"],
        &["assets-import", "a.wav", "--note", "36"],
        &[
            "assets-import",
            "a.wav",
            "--drums",
            "1",
            "--note",
            "36",
            "--track",
            "1",
            "--scene",
            "1",
        ],
    ] {
        let line = ["aoto"].iter().chain(wrong);
        assert!(Cli::try_parse_from(line).is_err(), "{wrong:?}");
    }
}

/// `sound-slice` は、アプリが動いていなくても、打音の頭を見つけて切る。Undo 1 回で戻る。
#[test]
fn a_sound_is_sliced_without_the_running_app() {
    let dir = temp("sound-slice");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let file = std::fs::File::create(dir.join("Break.wav")).expect("create");
    let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
    let hits = |at: usize| if at / 12_000 % 2 == 1 { 0.5 } else { 0.0 };
    let samples: Vec<f32> = (0..48_000).map(hits).collect();
    writer.write(&samples).expect("write");
    writer.finish().expect("finish");
    let run = |args: &[&str]| {
        let line = Cli {
            project: dir.join("song.aoto"),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        let output = run(&line).map_err(|error| error.to_string())?;
        serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
    };
    let before = run(&["scene-add", "A"]).expect("scene");
    let sound = dir.join("Break.wav").to_string_lossy().into_owned();
    // 鳴り始めと、12,000・24,000・36,000 フレームの段差。
    for (args, slices) in [
        (&["sound-slice", &*sound, "1"][..], 4),
        (&["sound-slice", &*sound, "1", "--grid", "1"], 2),
        (&["sound-slice", &*sound, "1", "--at", "9", "--at", "99"], 3),
    ] {
        let made = run(args).expect("a kit");
        let track = &made["tracks"][0];
        assert_eq!(track["name"], "Break (sliced)");
        assert_eq!(track["pads"].as_array().map(Vec::len), Some(slices));
        assert_eq!(made["imported"]["slices"], slices, "{made}");
        assert_eq!(made["imported"]["track"], track["id"]);
        let undone = run(&["undo"]).expect("undo");
        assert_eq!(undone["tracks"], before["tracks"]);
        assert_eq!(undone["assets"], before["assets"]);
    }
    let both = [
        "aoto",
        "sound-slice",
        &sound,
        "1",
        "--grid",
        "1",
        "--at",
        "9",
    ];
    assert!(Cli::try_parse_from(both).is_err());
}

#[test]
fn on_a_file_a_batch_is_one_step_and_a_failing_one_leaves_the_file_alone() {
    let path = std::env::temp_dir().join(format!("aoto-batch-{}.aoto", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let run_on_file = |args: &[&str]| {
        let mut cli = Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
            .expect("parse");
        cli.project.clone_from(&path);
        run(&cli)
    };
    let shown = |text: String| -> serde_json::Value { serde_json::from_str(&text).expect("json") };
    let made = run_on_file(&[
        "batch",
        r#"[{"type":"scene_add","name":"A"},{"type":"track_add","name":"Bass"},
            {"type":"clip_set","track":1,"scene":1,"name":"Line"},
            {"type":"note_add","track":1,"scene":1,"pitch":36,"start":0,"length":1}]"#,
    ])
    .expect("batch");
    let made = shown(made);
    assert_eq!(made["revision"], 1, "コマンド 4 つで、revision は 1 つ");
    assert_eq!(made["tracks"][0]["clips"][0]["notes"][0]["pitch"], 36);
    let saved = std::fs::read(&path).expect("read");

    // 3 つ目が通らない。何番目かを言って、ファイルはそのまま。
    let error = run_on_file(&[
        "batch",
        r#"[{"type":"tempo_set","bpm":90},{"type":"track_add","name":"Lead"},
            {"type":"track_remove","track":9}]"#,
    ])
    .expect_err("no track 9")
    .to_string();
    assert!(error.contains("command 3 of the batch"), "{error}");
    assert!(error.contains("nothing was changed"), "{error}");
    assert_eq!(std::fs::read(&path).expect("read"), saved);
    for refused in [
        "[]",
        r#"[{"type":"undo"}]"#,
        r#"[{"type":"scene_launch","scene":1}]"#,
    ] {
        assert!(run_on_file(&["batch", refused]).is_err(), "{refused}");
        assert_eq!(std::fs::read(&path).expect("read"), saved, "{refused}");
    }

    // Undo 1 回で、4 つとも戻る。
    let undone = shown(run_on_file(&["undo"]).expect("undo"));
    assert_eq!(undone["tracks"], serde_json::json!([]));
    assert_eq!(undone["scenes"], serde_json::json!([]));
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_file_name(format!(
        ".{}.lock",
        path.file_name().and_then(|name| name.to_str()).expect("name")
    )));
}

#[test]
fn show_exposes_ids_and_the_revision_and_commands_can_use_them() {
    let path = std::env::temp_dir().join(format!("aoto-ids-{}.aoto", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let run_with = |revision: Option<&str>, args: &[&str]| {
        run(&Cli {
            project: path.clone(),
            live: false,
            expected_revision: revision.map(|r| r.parse().expect("revision")),
            expected_document: None,
            gesture: None,
            action: parse(args),
        })
    };
    let shown = |text: String| -> serde_json::Value { serde_json::from_str(&text).expect("json") };
    run_with(None, &["track-add", "Kick"]).expect("add");
    run_with(None, &["track-add", "Bass"]).expect("add");
    let before = shown(run_with(None, &["show"]).expect("show"));
    assert_eq!(before["revision"], 2);
    let bass = before["tracks"][1]["id"].as_u64().expect("id");

    // 番号 1 を消すと Bass は番号 1 になるが、id はそのまま。
    run_with(Some("2"), &["track-remove", "1"]).expect("remove");
    let renamed = run_with(None, &["track-rename", &format!("id:{bass}"), "Sub"]).expect("rename");
    let after = shown(renamed);
    assert_eq!(after["revision"], 4);
    assert_eq!(after["tracks"][0]["name"], "Sub");
    assert_eq!(after["tracks"][0]["id"], bass);

    // 古い revision を前提にしたコマンドは、ファイルを書き換えない。
    let text = std::fs::read_to_string(&path).expect("read");
    let error = run_with(Some("2"), &["track-remove", "1"])
        .expect_err("stale")
        .to_string();
    assert!(
        error.contains("revision 4") && error.contains("expected revision 2"),
        "{error}"
    );
    let error = run_with(Some("4"), &["show"])
        .expect_err("show")
        .to_string();
    assert!(error.contains("--expected-revision"), "{error}");
    let unchanged = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    assert_eq!(unchanged, text);
}

#[test]
fn commands_persist_between_invocations() {
    let path = std::env::temp_dir().join(format!("aoto-test-{}.aoto", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let cli = |args: &[&str]| Cli {
        project: path.clone(),
        live: false,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    run(&cli(&["track-add", "Bass"])).expect("add");
    run(&cli(&["tempo-set", "174"])).expect("tempo");
    assert!(run(&cli(&["clip-set", "1", "1", "Riff"])).is_err());
    run(&cli(&["undo"])).expect("undo");
    let shown = run(&cli(&["show"])).expect("show");
    let _ = std::fs::remove_file(&path);
    assert!(
        shown.contains("\"Bass\"") && shown.contains("120.0"),
        "{shown}"
    );
}

/// 音の終わりが切れるクリップは、コマンドの結果と `show` に出る。鳴りきるようにすれば、出ない。
#[test]
fn the_answer_names_the_clips_whose_sound_is_cut() {
    let directory = std::env::temp_dir().join(format!("aoto-cli-cut-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("directory");
    let project = directory.join("song.aoto");
    let aoto = |args: &[&str]| {
        let named = ["aoto", "--project", project.to_str().expect("path")];
        let cli = Cli::try_parse_from(named.into_iter().chain(args.iter().copied()));
        let answer = run(&cli.expect("parse")).expect("ok");
        serde_json::from_str::<serde_json::Value>(&answer).expect("json")["cut_clips"].clone()
    };
    let content = aoto_core::Identity::from_digest(1 << 20, [1; 32]).token();
    aoto(&["asset-add", "a.wav", &content, "1", "48000", "24240"]);
    aoto(&["audio-track-add", "L"]);
    aoto(&["scene-add", "A"]);
    // 1.01 拍: 1 拍に切り捨てる。
    let cut = aoto(&["clip-set-audio", "1", "1", "1"]);
    assert_eq!(cut[0]["length_beats"], 1.0);
    assert_eq!(cut[0]["sound_beats"], 1.01);
    assert_eq!(aoto(&["show"]), cut);
    assert!(aoto(&["clip-set-length", "1", "1", "2"]).is_null());
    assert!(
        aoto(&["tempo-set", "240"]).is_array(),
        "速くすれば、また切れる"
    );
    let _ = std::fs::remove_dir_all(&directory);
}
