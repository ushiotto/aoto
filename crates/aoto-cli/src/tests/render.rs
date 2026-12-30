//! 書き出し。

use super::*;

#[test]
fn render_writes_a_float_wav_and_reports_levels() {
    let dir = std::env::temp_dir();
    let project = dir.join(format!("aoto-render-{}.aoto", std::process::id()));
    let wav = dir.join(format!("aoto-render-{}.wav", std::process::id()));
    let _ = std::fs::remove_file(&project);
    let cli = |args: &[&str]| Cli {
        project: project.clone(),
        live: false,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    run(&cli(&["track-add", "Bass"])).expect("add");
    run(&cli(&["scene-add", "Drop"])).expect("scene");
    run(&cli(&["clip-set", "1", "1", "Riff"])).expect("clip");
    run(&cli(&["note-add", "1", "1", "41", "0", "2"])).expect("note");
    let wav_arg = wav.to_string_lossy().into_owned();
    let saved = std::fs::read(&project).expect("project");

    // ファイルは何が鳴っているかを持たないので、何を鳴らすかを言わない書き出しは断る。
    let error = run(&cli(&["render", &wav_arg, "--bars", "1"]))
        .expect_err("nothing to play")
        .to_string();
    assert!(
        error.contains("--scene <SCENE>") && error.contains("--clip <TRACK> <SCENE>"),
        "{error}"
    );
    assert!(!wav.exists());
    for bad in [
        &["--scene", "2"][..],
        &["--clip", "2", "1"],
        &["--clip", "1", "clip:999"],
        &["--clip", "x", "1"],
    ] {
        let args = [&["render", &wav_arg][..], bad].concat();
        assert!(run(&cli(&args)).is_err(), "{bad:?}");
        assert!(!wav.exists(), "{bad:?}");
    }

    let stats = run(&cli(&["render", &wav_arg, "--bars", "1", "--scene", "1"])).expect("render");
    let bytes = std::fs::read(&wav).expect("wav");
    // クリップを 1 つずつ指しても、ID で指しても、同じ音。書き出しはファイルを変えない。
    let clip = serde_json::from_str::<serde_json::Value>(&run(&cli(&["show"])).expect("show"))
        .expect("json")["tracks"][0]["clips"][0]["id"]
        .as_u64()
        .expect("clip id");
    for same in [
        &["--clip", "1", "1"][..],
        &["--clip", "1", &format!("clip:{clip}")],
        &["--scene", "id:7", "--clip", "id:1", "id:7"],
    ] {
        let args = [&["render", &wav_arg, "--bars", "1"][..], same].concat();
        assert_eq!(run(&cli(&args)).expect("render"), stats, "{same:?}");
        assert_eq!(std::fs::read(&wav).expect("wav"), bytes, "{same:?}");
    }
    assert_eq!(std::fs::read(&project).expect("project"), saved);
    for (format, bits) in [("f32", 32u16), ("i24", 24), ("i16", 16)] {
        let levels = run(&cli(&[
            "render", &wav_arg, "--bars", "1", "--scene", "1", "--format", format,
        ]))
        .unwrap();
        assert_eq!(levels, stats);
        let encoded = std::fs::read(&wav).unwrap();
        assert_eq!(&encoded[34..36], &bits.to_le_bytes());
        assert_eq!(encoded.len(), 44 + 96_000 * 2 * usize::from(bits / 8));
        if format == "f32" {
            assert!(encoded == bytes);
        }
    }
    let _ = std::fs::remove_file(&project);
    let _ = std::fs::remove_file(&wav);
    // 120 BPM の 1 小節 = 2 秒 = 96000 フレーム
    assert_eq!(bytes.len(), 44 + 96_000 * 8);
    assert_eq!(&bytes[..4], b"RIFF");
    assert!(
        stats.contains("\"frames\": 96000") && stats.contains("peak_db"),
        "{stats}"
    );
    assert!(!stats.contains("\"peak_db\": null"), "{stats}");
}

/// 書き出しは、選んだサンプルを読んで鳴らす。起動中のアプリのものも、答えにあるフォルダから。読めなければ、無音で書き出し、
/// どの音が鳴らないかを言う。
#[test]
fn a_render_plays_the_chosen_sample_and_names_the_ones_it_could_not_read() {
    let dir = temp("render-sample");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let project = dir.join("song.aoto");
    let tone: Vec<f32> = (0..24_000).map(|n| (n as f32 * 0.05).sin() * 0.5).collect();
    let file = std::fs::File::create(dir.join("tone.wav")).expect("create");
    let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
    writer.write(&tone).expect("write");
    writer.finish().expect("finish");
    let cli = |live: bool, args: &[&str]| Cli {
        project: project.clone(),
        live,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    let tone = dir.join("tone.wav").to_string_lossy().into_owned();
    for args in [
        &["track-add", "Keys"][..],
        &["scene-add", "A"],
        &["clip-set", "1", "1", "Riff"],
        &["note-add", "1", "1", "60", "0", "1"],
        &["asset-import", &tone],
        &["track-set-sample", "1", "1"],
    ] {
        run(&cli(false, args)).unwrap_or_else(|error| panic!("{args:?}: {error}"));
    }
    let wav = dir.join("out.wav").to_string_lossy().into_owned();
    let render = ["render", &wav, "--bars", "1", "--scene", "1"];
    let json = |text: String| serde_json::from_str::<serde_json::Value>(&text).expect("json");
    let from_file = json(run(&cli(false, &render)).expect("render"));
    assert_eq!(from_file["samples"][0]["state"], "ready");
    let peak = from_file["peak_db"].as_f64().expect("a sound");
    assert!((-20.0..0.0).contains(&peak), "{peak}");
    let sound = std::fs::read(&wav).expect("wav");

    // 起動中のアプリに頼んでも、同じ。
    let folder = dir.join("song.aoto.assets");
    let app = app_with("render-sample", &project);
    let live = run_with(&cli(true, &render), &app.socket).expect("live render");
    assert_eq!(json(live), from_file);
    assert_eq!(std::fs::read(&wav).expect("wav"), sound);

    std::fs::remove_dir_all(&folder).expect("remove");
    let silent = json(run(&cli(false, &render)).expect("render"));
    assert_eq!(silent["samples"][0]["state"], "missing");
    assert!(silent["peak_db"].is_null());
    let _ = std::fs::remove_dir_all(&dir);
}

// 独立レビュー (#77): `aoto --project x.aoto render x.aoto --scene 3` が成功し、
// プロジェクトが履歴ごと WAV に置き換わっていた。
#[test]
fn render_never_writes_over_the_project_it_renders() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../aoto-file/tests/fixtures/v3-history.aoto");
    let dir = temp("render-over");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).expect("dir");
    let project = dir.join("song.aoto");
    std::fs::copy(&fixture, &project).expect("copy");
    let saved = std::fs::read(&project).expect("read");
    let symlink = dir.join("symlink.wav");
    std::os::unix::fs::symlink(&project, &symlink).expect("symlink");
    let hard_link = dir.join("hard-link.wav");
    std::fs::hard_link(&project, &hard_link).expect("hard link");
    let roundabout = dir.join("sub").join("..").join("song.aoto");
    let elsewhere = dir.join("out.wav");

    let app = app_with("render-over", &project);
    let render = |is_live: bool, out: &Path| {
        let out = out.to_string_lossy();
        let args = ["render", &*out, "--scene", "3", "--bars", "0.01"];
        let cli = if is_live {
            live(&args)
        } else {
            Cli {
                project: project.clone(),
                live: false,
                expected_revision: None,
                expected_document: None,
                gesture: None,
                action: parse(&args),
            }
        };
        run_with(&cli, &app.socket)
    };
    for is_live in [false, true] {
        for out in [&project, &symlink, &hard_link, &roundabout] {
            let error = render(is_live, out)
                .expect_err("プロジェクトの上に書き出しました")
                .to_string();
            assert!(
                error.contains("Choose another output file"),
                "live {is_live}, {}: {error}",
                out.display()
            );
            for file in [&project, &symlink, &hard_link] {
                assert_eq!(
                    std::fs::read(file).expect("read"),
                    saved,
                    "live {is_live}: {} に書き出そうとして、{} が変わりました",
                    out.display(),
                    file.display()
                );
            }
        }
        // ほかの場所へは書き出せる。プロジェクトは変わらない。
        render(is_live, &elsewhere).expect("render");
        assert_eq!(&std::fs::read(&elsewhere).expect("wav")[..4], b"RIFF");
        assert_eq!(std::fs::read(&project).expect("read"), saved);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 種が同じなら同じ演奏で、省けば 0。違う種は、別の演奏になる。
#[test]
fn render_takes_the_seed_of_the_follow_actions() {
    let dir = std::env::temp_dir().join(format!("aoto-render-seed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let project = dir.join("seed.aoto");
    let wav = dir.join("seed.wav").to_string_lossy().into_owned();
    let cli = |args: &[&str]| Cli {
        project: project.clone(),
        live: false,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    for args in [&["track-add", "Bass"][..], &["tempo-set", "240"]] {
        run(&cli(args)).expect("setup");
    }
    for (scene, pitch) in [("1", "36"), ("2", "48"), ("3", "60"), ("4", "72")] {
        for args in [
            &["scene-add", scene][..],
            &["clip-set", "1", scene, scene],
            &["clip-set-length", "1", scene, "1"],
            &["note-add", "1", scene, pitch, "0", "0.5"],
            &["clip-set-follow", "1", scene, "1", "loops", "any"],
        ] {
            run(&cli(args)).expect("setup");
        }
    }
    let render = |more: &[&str]| {
        let args = [&["render", &wav, "--scene", "1", "--bars", "4"][..], more].concat();
        run(&cli(&args)).expect("render");
        std::fs::read(&wav).expect("wav")
    };
    let plain = render(&[]);
    assert_eq!(render(&["--seed", "0"]), plain);
    let other = render(&["--seed", "7"]);
    assert_eq!(render(&["--seed", "7"]), other);
    assert!(other != plain, "別の種なのに、同じ演奏です");

    // 起動中のアプリで鳴っているものは、鳴っている演奏と同じになるよう、省けばアプリの種。渡せば、それ。
    // 場面を選んだ書き出しは、アプリが鳴らしているものとは別なので、アプリに頼んでも、省けば 0。
    let app = app_with("render-seed", &project);
    for command in [
        Command::FollowSetSeed { seed: 7 },
        Command::SceneLaunch { scene: 1.into() },
    ] {
        let mut app = app.app.lock().expect("lock");
        app.execute(&Request::dispatch(command)).expect("launch");
    }
    let live_render = |more: &[&str]| {
        let args = [&["render", &wav, "--bars", "4"][..], more].concat();
        run_with(&live(&args), &app.socket).expect("render");
        std::fs::read(&wav).expect("wav")
    };
    assert_eq!(live_render(&[]), other);
    assert_eq!(live_render(&["--seed", "0"]), plain);
    assert_eq!(live_render(&["--scene", "1"]), plain);
    std::fs::remove_dir_all(&dir).expect("clean up");
}

#[test]
fn render_launches_the_scene_first_and_then_each_clip_in_the_order_given() {
    // トラック 1 はシーン 1・2 に別々のクリップ、トラック 2 はシーン 1 だけ。
    const SETUP: [&[&str]; 10] = [
        &["track-add", "Bass"],
        &["track-add", "Lead"],
        &["scene-add", "A"],
        &["scene-add", "B"],
        &["clip-set", "1", "1", "a"],
        &["note-add", "1", "1", "41", "0", "2"],
        &["clip-set", "1", "2", "b"],
        &["note-add", "1", "2", "53", "0", "2"],
        &["clip-set", "2", "1", "c"],
        &["note-add", "2", "1", "60", "0", "2"],
    ];
    let project = temp("render-order").with_extension("aoto");
    let wav = temp("render-order").with_extension("wav");
    let _ = std::fs::remove_file(&project);
    let file = |args: &[&str]| Cli {
        project: project.clone(),
        live: false,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    for args in SETUP {
        run(&file(args)).expect("setup");
    }
    let saved = std::fs::read(&project).expect("project");
    let wav_arg = wav.to_string_lossy().into_owned();
    let rendered = |cli: &dyn Fn(&[&str]) -> Cli, socket: &Path, selection: &[&str]| {
        let args = [&["render", &wav_arg, "--bars", "1"][..], selection].concat();
        run_with(&cli(&args), socket).unwrap_or_else(|error| panic!("{selection:?}: {error}"));
        std::fs::read(&wav).expect("wav")
    };
    let nowhere = temp("render-order-nowhere").with_extension("sock");
    let of = |selection: &[&str]| rendered(&file, &nowhere, selection);

    let scene_1 = of(&["--scene", "1"]);
    let scene_2 = of(&["--scene", "2"]);
    let bass_a = of(&["--clip", "1", "1"]);
    let lead = of(&["--clip", "2", "1"]);
    let distinct = [&scene_1, &scene_2, &bass_a, &lead];
    for (i, a) in distinct.iter().enumerate() {
        for b in distinct.iter().skip(i + 1) {
            assert_ne!(a, b, "別のものを鳴らしたのに、同じ音です");
        }
    }
    // シーン 2 の行にはトラック 1 のクリップしかない (トラック 2 は鳴らない)。
    assert_eq!(of(&["--clip", "1", "2"]), scene_2);
    // --clip は --scene のあと。書いた順には関係なく、そのトラックだけを置き換える。
    let b_and_lead = of(&["--clip", "1", "2", "--clip", "2", "1"]);
    assert_ne!(b_and_lead, scene_1);
    assert_ne!(b_and_lead, scene_2);
    assert_eq!(of(&["--scene", "1", "--clip", "1", "2"]), b_and_lead);
    assert_eq!(of(&["--clip", "1", "2", "--scene", "1"]), b_and_lead);
    assert_eq!(of(&["--scene", "2", "--clip", "2", "1"]), b_and_lead);
    // 同じトラックを 2 度指したら、あとのほう。
    assert_eq!(of(&["--clip", "1", "1", "--clip", "1", "2"]), scene_2);
    assert_eq!(of(&["--clip", "1", "2", "--clip", "1", "1"]), bass_a);
    assert_eq!(std::fs::read(&project).expect("project"), saved);
    // toggle のクリップも、シーンと同じものを指しても、止まらずに鳴る。
    run(&file(&["clip-set-launch-mode", "1", "1", "toggle"])).expect("toggle");
    assert_eq!(of(&["--scene", "1", "--clip", "1", "1"]), scene_1);

    // 起動中のアプリ (シーン 1 を再生中) に対して。
    run(&file(&["clip-set-launch-mode", "1", "1", "trigger"])).expect("trigger");
    let app = app_with("render-order", &project);
    let launch = Request::dispatch(Command::SceneLaunch { scene: 1.into() });
    let playing = app
        .app
        .lock()
        .expect("lock")
        .execute(&launch)
        .expect("launch");
    let on_app = |selection: &[&str]| rendered(&live, &app.socket, selection);
    // 指さなければ、いま鳴っているもの。
    assert_eq!(on_app(&[]), scene_1);
    // 指せば、それだけ (いま鳴っているものに重ねない)。ファイルに対するのと同じ音。
    assert_eq!(on_app(&["--scene", "2"]), scene_2);
    assert_eq!(on_app(&["--clip", "2", "1"]), lead);
    assert_eq!(on_app(&["--scene", "1", "--clip", "1", "2"]), b_and_lead);
    // アプリの再生は変えない。
    let now = app.app.lock().expect("lock").view();
    assert_eq!(
        (now.runtime, now.sequence),
        (playing.runtime, playing.sequence)
    );
    let _ = std::fs::remove_file(&project);
    let _ = std::fs::remove_file(&wav);
}
