//! 仕事を、別のコマンドから見て、やめ、結果を読む。

use super::*;

/// 仕事が進んでいるあいだ、ほかのコマンドは答えを得られる。様子を見て、やめられる。始めたコマンドは終わりまで待ち、
/// 始めたコマンドと `job-status` は、同じ結果と同じ終了コードになる。
#[test]
fn a_job_can_be_seen_and_cancelled_from_another_command() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join(KICK);
    std::fs::write(&sound, wav(100)).expect("wav");
    let (jobs, works) = std::sync::mpsc::channel();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let app = app.with_worker(jobs);
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let socket = live.socket.clone();
    let run = move |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &socket)
            .map(|output| serde_json::from_str::<serde_json::Value>(&output).expect("json"))
            .map_err(|error| crate::report::failure_report(&error).1)
    };
    let import = ["asset-import", &*sound.to_string_lossy()].map(str::to_owned);
    let start = || {
        let (run, import) = (run.clone(), import.clone());
        let waiting = std::thread::spawn(move || run(&import.each_ref().map(String::as_str)));
        let work: aoto_app::Work = works
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the import starts a job");
        (waiting, work)
    };

    // やめる。
    let (waiting, work) = start();
    let job = work.job().to_string();
    assert_eq!(run(&["show"]).expect("show")["job"]["id"], job.as_str());
    let now = run(&["job-status", &job]).expect("status");
    assert_eq!(now["job"]["kind"], "import");
    assert_eq!(now["job"]["state"], "running");
    assert_eq!(run(&["asset-verify"]), Err(crate::report::EXIT_JOB_RUNNING));
    run(&["track-add", "T"]).expect("an edit during the job");
    let other = some_job().to_string();
    assert_eq!(
        run(&["job-cancel", &other]),
        Err(crate::report::EXIT_FAILED)
    );
    let now = run(&["job-cancel"]).expect("cancel");
    assert_eq!(now["job"]["state"], "cancelling");
    assert!(!waiting.is_finished(), "終わる前に答えが返りました");
    let _ = live.app().execute(work.run());
    assert_eq!(
        waiting.join().expect("join"),
        Err(crate::report::EXIT_CANCELLED)
    );
    assert_eq!(
        run(&["job-status", &job]),
        Err(crate::report::EXIT_CANCELLED)
    );
    let shown = run(&["show"]).expect("show");
    assert!(shown["job"].is_null(), "{shown}");
    assert!(shown["assets"].is_null(), "{shown}");

    // 終わりまで進める。
    let (waiting, work) = start();
    let job = work.job().to_string();
    live.app().execute(work.run()).expect("import");
    let imported = waiting.join().expect("join").expect("import");
    assert!(imported["job"].is_null(), "{imported}");
    assert_eq!(imported["assets"].as_array().map(Vec::len), Some(1));
    let shown = run(&["job-status", &job]).expect("status");
    assert_eq!(shown["assets"], imported["assets"]);
    assert_eq!(shown["revision"], imported["revision"]);
}

/// 端末に残る 1 行に書いてあるコマンドで、終わったあとの結果を読める (#120)。
#[test]
fn the_line_a_started_job_leaves_on_the_terminal_reads_its_result_later() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join(KICK);
    std::fs::write(&sound, wav(100)).expect("wav");
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let live = LiveApp::serving(workspace.dir.join("app.sock"), app);
    let mut written = String::new();
    let import = Request::AssetImport {
        path: sound,
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    };
    let answer = crate::live::run_live(&live.socket, &import, &mut |progress| {
        written.push_str(&progress.text());
    })
    .expect("import");
    let (note, rest) = written.split_once('\n').expect("a line of its own");
    assert!(!note.contains('\r') && !rest.contains('\n'), "{written:?}");
    let (_, command) = note.split_once("aoto --live ").expect("the command");
    let arguments: Vec<&str> = command.split(' ').collect();
    assert_eq!(arguments[0], "job-status");
    let later = run_with(&cli(&["--live"], &words(&arguments)), &live.socket).expect("status");
    let later: serde_json::Value = serde_json::from_str(&later).expect("json");
    assert_eq!(
        later["assets"],
        serde_json::to_value(&answer.view.project.assets).expect("json")
    );
}

/// 次に尋ねるまでに続いた頼みが 16 個までなら「代わられた」、それより多ければ「分からない」。ヘルプの言うとおり (#206)。
#[test]
fn an_outline_replaced_too_many_times_ends_as_unknown_as_its_help_says() {
    use clap::CommandFactory;
    let workspace = Workspace::new();
    let sounds = workspace.dir.join("found");
    std::fs::create_dir(&sounds).expect("dir");
    std::fs::write(sounds.join(KICK), wav(100)).expect("wav");
    let (reads, _held) = std::sync::mpsc::channel();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {})
        .with_sounds(Ok(SoundHome::at(&workspace.dir.join("index"))))
        .with_reader(reads);
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let expected = Expected::NOTHING;
    let add = Request::SoundFolderAdd {
        path: sounds,
        expected,
    };
    live.app().execute(&add).expect("add");
    live.app()
        .execute(&Request::SoundScan { expected })
        .expect("scan");
    let search = Request::SoundSearch {
        query: aoto_ipc::SoundQuery::default(),
        limit: None,
        after: None,
    };
    let found = live.app().execute(&search).expect("search");
    let page = found.sounds.and_then(|sounds| sounds.page).expect("a page");
    let outline = Request::SoundOutline {
        path: page.sounds[0].path.clone().into(),
        seen: page.sounds[0].seen.clone(),
    };
    let after = |newer: usize| {
        let ended = crate::live::run_live(&live.socket, &outline, &mut |progress| {
            if matches!(progress, crate::live::Progress::Begun(_)) {
                for _ in 0..newer {
                    live.app().execute(&outline).expect("a newer one");
                }
            }
        });
        let (text, code) = failure_report(&ended.expect_err("it never gets its turn"));
        let report: serde_json::Value = serde_json::from_str(&text).expect("json");
        (report["kind"].as_str().expect("a kind").to_owned(), code)
    };
    assert_eq!(
        after(16),
        ("replaced".to_owned(), crate::report::EXIT_FAILED)
    );
    assert_eq!(after(17), ("outcome_unknown".to_owned(), 3));

    let mut command = Cli::command();
    let help = command.find_subcommand_mut("sound-outline").expect("it");
    let help = help.render_long_help().to_string();
    for said in ["最後の 16 個", "outcome_unknown", "終了コード 3"] {
        assert!(help.contains(said), "{said}\n{help}");
    }
}

#[test]
fn the_tempo_of_a_clip_is_printed() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join("Loop 174bpm.wav");
    std::fs::write(&sound, wav(3)).expect("wav");
    let (asked, loads) = std::sync::mpsc::channel();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let app = app.with_loader(asked, aoto_app::SAMPLE_BUDGET_BYTES);
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let run = |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &live.socket)
            .map(|output| serde_json::from_str::<serde_json::Value>(&output).expect("json"))
            .map_err(|error| crate::report::failure_report(&error).1)
    };
    run(&["asset-import", &sound.to_string_lossy()]).expect("import");
    run(&["audio-track-add", "T"]).expect("track");
    run(&["scene-add", "S"]).expect("scene");
    run(&["clip-set-audio", "1", "1", "1"]).expect("clip");
    let ask = ["clip-tempo", "1", "1"];
    assert_eq!(run(&ask), Err(crate::report::EXIT_FAILED));
    let load = loads.try_recv().expect("a load");
    live.app().loaded(load.run());
    let told = run(&ask).expect("tempo")["clip_tempo"].clone();
    assert_eq!(told["named_bpm"], 174.0);
    assert_eq!(told["estimate"]["why"]["reason"], "too_short");
    assert!(told["beside_name"].is_null(), "{told}");
    let without = run(&["show"]).expect("show");
    assert!(without["clip_tempo"].is_null(), "{without}");
}

/// 上限に入らない音なら、仕事が終わるまで待って、同じ形で書き出す。使い方は出さない。
#[test]
fn the_tempo_of_a_streamed_clip_is_waited_for_and_printed() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join("Loop 174bpm.wav");
    std::fs::write(&sound, wav(3)).expect("wav");
    let (asked, loads) = std::sync::mpsc::channel();
    let (reader, reads) = std::sync::mpsc::channel::<aoto_app::Read>();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let app = app.with_loader(asked, 1).with_reader(reader);
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let run = |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &live.socket)
            .map(|output| serde_json::from_str::<serde_json::Value>(&output).expect("json"))
    };
    run(&["asset-import", &sound.to_string_lossy()]).expect("import");
    run(&["audio-track-add", "T"]).expect("track");
    run(&["scene-add", "S"]).expect("scene");
    run(&["clip-set-audio", "1", "1", "1"]).expect("clip");
    while let Ok(load) = loads.try_recv() {
        live.app().loaded(load.run());
    }
    let ask = Request::ClipTempo {
        track: 1.into(),
        scene: 1.into(),
    };
    let mut begun = None;
    let answer = crate::live::run_live(&live.socket, &ask, &mut |progress| {
        if let crate::live::Progress::Begun(job) = progress {
            begun = Some(job);
            let read = reads.try_recv().expect("a read");
            assert_eq!(read.job(), job);
            live.app().execute(read.run()).expect("heard");
        }
    });
    assert!(begun.is_some(), "仕事にならなかった");
    let told = serde_json::to_value(answer.expect("an answer")).expect("json");
    let told = &told["clip_tempo"];
    assert_eq!(told["estimate"]["why"]["reason"], "too_short", "{told}");
    assert_eq!(
        (&told["streamed"], &told["offers"]),
        (&true.into(), &serde_json::json!([]))
    );
}

#[test]
fn the_outline_of_a_loaded_sound_is_printed() {
    let workspace = Workspace::new();
    let sound = workspace.dir.join(KICK);
    std::fs::write(&sound, wav(3)).expect("wav");
    let (asked, loads) = std::sync::mpsc::channel();
    let app = App::with_recovery(Session::default(), &workspace.dir.join("recovery"), |_| {});
    let app = app.with_loader(asked, aoto_app::SAMPLE_BUDGET_BYTES);
    let live = LiveApp::with_works(workspace.dir.join("app.sock"), app);
    let run = |arguments: &[&str]| {
        run_with(&cli(&["--live"], &words(arguments)), &live.socket)
            .map(|output| serde_json::from_str::<serde_json::Value>(&output).expect("json"))
            .map_err(|error| crate::report::failure_report(&error).1)
    };
    run(&["asset-import", &sound.to_string_lossy()]).expect("import");
    run(&["track-add", "T"]).expect("track");
    assert_eq!(
        run(&["sample-outline", "1"]),
        Err(crate::report::EXIT_FAILED)
    );
    run(&["track-set-sample", "1", "1"]).expect("choose");
    let load = loads.try_recv().expect("a load");
    live.app().loaded(load.run());
    let shown = run(&["sample-outline", "1"]).expect("outline");
    let outline = &shown["sample_outline"];
    assert_eq!(
        outline["points"],
        serde_json::json!([[0, 0], [0, 0], [0, 0]])
    );
    assert_eq!(outline["asset"], shown["assets"][0]["id"]);
    // 無音には、打音がない。
    assert_eq!(outline["onsets"], serde_json::json!([]));
    assert_eq!(outline["onsets_left_out"], 0);
    let without = run(&["show"]).expect("show");
    assert!(without["sample_outline"].is_null(), "{without}");
    // 表にしたら、並んだ波形の絵。無音は、真ん中の高さが続く。
    assert_eq!(
        run(&["table-outline", "1"]),
        Err(crate::report::EXIT_FAILED)
    );
    let table = workspace.dir.join("table.wav");
    let file = std::fs::File::create(&table).expect("create");
    let format = aoto_audiofile::Format::F32;
    let mut writer = aoto_audiofile::WavWriter::new(file, 1, 48_000, format).expect("format");
    writer.write(&[0.0; 2 * 2_048]).expect("write");
    writer.finish().expect("finish");
    run(&["asset-import", &table.to_string_lossy()]).expect("import");
    run(&["track-set-table", "1", "2"]).expect("choose");
    let load = loads.try_recv().expect("a load");
    live.app().loaded(load.run());
    let shown = run(&["table-outline", "2"]).expect("outline");
    let flat = "V".repeat(256);
    assert_eq!(
        shown["table_outline"]["waves"],
        serde_json::json!([flat, flat])
    );
}
