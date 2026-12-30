//! 曲の書き出しと、説明にある行。

use super::*;
use crate::args::render::RenderArgs;

/// 曲の書き出しは、同じクリップを場面で起動した書き出しと、同じファイルになる。長さは最後の配置の終わりまでと `--tail`。
#[test]
fn render_song_plays_the_placements_to_their_end_and_the_tail() {
    let dir = std::env::temp_dir().join(format!("aoto-render-song-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let project = dir.join("song.aoto");
    let wav = dir.join("song.wav").to_string_lossy().into_owned();
    let cli = |args: &[&str]| Cli {
        project: project.clone(),
        live: false,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    // 120 BPM: 1 拍は 24,000 フレーム。
    for args in [
        &["track-add", "Bass"][..],
        &["scene-add", "A"],
        &["clip-set", "1", "1", "Riff"],
        &["note-add", "1", "1", "41", "0", "3.5"],
    ] {
        run(&cli(args)).expect("setup");
    }
    let render = |more: &[&str]| {
        let args = [&["render", &wav][..], more].concat();
        let said = run(&cli(&args))?;
        let said: serde_json::Value = serde_json::from_str(&said).expect("json");
        Ok::<_, CliError>((said, std::fs::read(&wav).expect("wav")))
    };
    let refused = |more: &[&str]| render(more).expect_err("refused").to_string();
    assert!(refused(&["--song"]).contains("arrange-add"));
    assert!(!Path::new(&wav).exists());

    run(&cli(&["arrange-add", "1", "1", "0", "--length", "8"])).expect("place");
    let (scene, launched) = render(&["--scene", "1", "--bars", "2"]).expect("scene");
    let (song, placed) = render(&["--song"]).expect("song");
    assert_eq!(song["frames"], 8 * 24_000);
    assert!(placed == launched, "場面の書き出しと違います");
    assert!(scene.get("cut_off_db").is_none() && song.get("cut_off_db").is_none());

    // 曲の時間の線は、曲の書き出しにだけ効く: 起動したクリップの書き出しは、1 ビットも変わらない。
    let line = ["1", "song", "track_mix/volume_db", "0:-60", "8:0"];
    run(&cli(&[&["envelope-set"][..], &line].concat())).expect("a line");
    let (lined, faded) = render(&["--song"]).expect("song");
    assert_eq!(lined["frames"], song["frames"]);
    let level = |own: &serde_json::Value| own["rms_db"].as_f64().expect("a level");
    assert!(level(&lined) < level(&song) - 6.0, "{lined} {song}");
    assert!(faded != placed);
    // つまみの値が聞こえないことを、`show` が言う。クリップの線ではないので、`clip` はない。
    let shown = run(&cli(&["show"])).expect("show");
    let shown: serde_json::Value = serde_json::from_str(&shown).expect("json");
    let driven = shown["driven"].as_array().expect("driven");
    assert_eq!(driven.len(), 1, "{shown}");
    assert_eq!(driven[0]["stored"], 0.0);
    assert!(driven[0].get("clip").is_none());
    // ステムにも、同じ線が入る。
    let folder = format!("{wav}-stems");
    let stems = run(&cli(&["render", &folder, "--song", "--stems"])).expect("stems");
    let stems: serde_json::Value = serde_json::from_str(&stems).expect("json");
    let own = &stems["stems"]["files"][0];
    assert!(level(own) < level(&song) - 6.0, "{own} {song}");
    let mix = std::fs::read(format!("{folder}/00 Master.wav")).expect("the mix");
    assert!(mix == faded);
    std::fs::remove_dir_all(&folder).expect("clean up");
    let (_, still) = render(&["--scene", "1", "--bars", "2"]).expect("scene");
    assert!(still == launched);
    run(&cli(&[
        "envelope-clear",
        "1",
        "song",
        "track_mix/volume_db",
    ]))
    .expect("clear");

    // ノートの途中で終わる曲: 終わりが半端なら、それを含むフレームまで。切れたことを知らせ、`--tail` で消える。
    run(&cli(&["arrange-trim", "1", "1", "0", "2.00001"])).expect("trim");
    let (cut, _) = render(&["--song"]).expect("song");
    assert_eq!(cut["frames"], 2 * 24_000 + 1);
    assert!(
        cut["cut_off_db"].as_f64().is_some_and(|db| db > -60.0),
        "{cut}"
    );
    let (whole, _) = render(&["--song", "--tail", "2"]).expect("tail");
    assert_eq!(whole["frames"], 2 * 24_000 + 1 + 96_000);
    assert!(whole.get("cut_off_db").is_none(), "{whole}");

    // 範囲は、全体の切り出し。つながる 2 つは、書き出しても、すき間も重なりもない (44 バイトの頭のうしろを比べる)。
    let sound = |more: &[&str]| render(more).expect("a range").1.split_off(44);
    let all = sound(&["--song"]);
    let parts = [
        sound(&["--song", "--to", "0.70001"]),
        sound(&["--song", "--from", "0.70001", "--to", "1:2"]),
        sound(&["--song", "--from", "1:2"]),
    ];
    assert!(parts.iter().all(|part| !part.is_empty()) && parts.concat() == all);

    // 鳴り終わるまで。範囲の終わりで切れるはずの音も、折り返す次の回も、同じところで止まる。
    let (rung, heard) = render(&["--song", "--to", "2", "--tail", "silent"]).expect("silent");
    assert!(rung.get("cut_off_db").is_none(), "{rung}");
    assert!(rung["frames"]
        .as_u64()
        .is_some_and(|own| (48_001..60_000).contains(&own)));
    let bars = ["--scene", "1", "--bars", "0.5", "--tail"];
    let bar = |tail| render(&[&bars[..], tail].concat()).expect("a bar");
    assert!(
        bar(&["silent"]).1 == heard,
        "起動したものと、曲で、終わりが違う"
    );
    let (cut, _) = bar(&["silent", "--tail-limit", "0.001"]);
    assert_eq!(cut["frames"], 48_000 + 48);
    assert!(cut["cut_off_db"].as_f64().is_some(), "{cut}");

    let before = std::fs::read(&wav).expect("wav");
    for tail in ["-1", "nan", "inf"] {
        assert!(
            refused(&["--song", &format!("--tail={tail}")]).contains("tail"),
            "{tail}"
        );
    }
    // 1 つの WAV に入らない長さは、何も書かずに断る (32-bit float のステレオ、48 kHz で 11,184.8 秒)。
    let long = refused(&["--song", "--tail", "11184"]);
    assert!(
        long.contains("11185.0 seconds") && long.contains("11184.8"),
        "{long}"
    );
    assert!(refused(&["--song", "--tail", "1e300"]).contains("4 GiB"));
    assert!(refused(&["--song", "--tail", "silent", "--tail-limit=-1"]).contains("tail"));
    assert!(refused(&["--song", "--tail", "1", "--tail-limit", "1"]).contains("silent"));
    assert!(refused(&["--song", "--from", "3"]).contains("starts at 3 and ends at 2"));
    assert!(refused(&["--song", "--from", "1", "--to", "1"]).contains("empty"));
    assert!(refused(&["--song", "--from=-1"]).contains("position"));
    assert_eq!(std::fs::read(&wav).expect("wav"), before);
    // 曲と、起動するものは、一緒には頼めない。
    for more in [
        &["--song", "--scene", "1"][..],
        &["--song", "--clip", "1", "1"],
        &["--song", "--bars", "1"],
        &["--song", "--seed", "1"],
        &["--scene", "1", "--from", "1"],
        &["--scene", "1", "--to", "1"],
        &["--from", "1"],
        &["--song", "--tail", "quiet"],
    ] {
        let args = [&["aoto", "render", "out.wav"][..], more].concat();
        assert!(Cli::try_parse_from(args).is_err(), "{more:?}");
    }
    std::fs::remove_dir_all(&dir).expect("clean up");
}

/// 書かれるバイト列は、エンジンの出す音をそのまま符号化したものと、どの形式でも同じ。0 dB を超える値も残る。
#[test]
fn a_rendered_file_holds_exactly_what_the_engine_plays() {
    use aoto_engine::{render_blocks, Export};
    let dir = temp("render-bytes");
    std::fs::create_dir_all(&dir).expect("dir");
    let project = dir.join("loud.aoto");
    let cli = |args: &[&str]| Cli {
        project: project.clone(),
        live: false,
        expected_revision: None,
        expected_document: None,
        gesture: None,
        action: parse(args),
    };
    for args in [
        &["track-add", "Bass"][..],
        &["scene-add", "A"],
        &["clip-set", "1", "1", "Riff"],
        &["note-add", "1", "1", "41", "0", "3.5"],
        &["track-set-mix", "1", "volume_db", "6"],
        &["device-insert", "1", "2", "gain"],
        &["device-set-param", "1", "2", "gain_db", "24"],
    ] {
        run(&cli(args)).expect("setup");
    }
    let session = aoto_file::load(&project).expect("load");
    let launched = [aoto_core::Launch::Scene(1.into())];
    let runtime = aoto_core::Runtime::launching(session.project(), &launched).expect("launch");
    for (name, format) in [
        ("f32", Format::F32),
        ("i24", Format::I24),
        ("i16", Format::I16),
    ] {
        let mut own = std::io::Cursor::new(Vec::new());
        let mut writer = WavWriter::new(&mut own, 2, 44_100, format).expect("header");
        let write = |block: &[f32]| writer.write(block);
        // 120 BPM の 1.3 小節 = 2.6 秒。ブロックの区切りとは合わない長さ。
        let frames = 114_660;
        let (project, plain) = (session.project(), Export::PLAIN);
        let stats = render_blocks(project, &runtime, 44_100, frames, plain, write);
        assert!(stats.expect("render").samples_over_0db > 0);
        writer.finish().expect("finish");
        let wav = dir.join("out.wav");
        let args = [
            "render",
            &wav.to_string_lossy(),
            "--scene",
            "1",
            "--bars",
            "1.3",
        ];
        let args = [&args[..], &["--sample-rate", "44100", "--format", name]].concat();
        run(&cli(&args)).expect("render");
        assert!(
            std::fs::read(&wav).expect("wav") == own.into_inner(),
            "{name}"
        );
    }
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("list")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    names.sort();
    assert_eq!(names, [".loud.aoto.lock", "loud.aoto", "out.wav"]);
    std::fs::remove_dir_all(&dir).expect("clean up");
}

/// 行に書かれた `aoto ... render ...` の例。`` `...` `` で囲んだものと、コードの行そのもの。
/// `aoto render` とだけ書いたものは、名前を挙げただけなので除く。
fn render_examples(line: &str) -> Vec<String> {
    let spans: Vec<&str> = if line.contains('`') {
        line.split('`').skip(1).step_by(2).collect()
    } else {
        vec![line]
    };
    spans
        .into_iter()
        .map(|span| span.split(" #").next().unwrap_or(span).trim())
        .filter(|span| {
            span.starts_with("aoto ")
                && span.split_whitespace().any(|word| word == "render")
                && *span != "aoto render"
        })
        .map(str::to_owned)
        .collect()
}

// 独立レビュー (#77): --scene / --clip が要るようになったあとも、README などに `aoto render out.wav` が残っていた。
#[test]
fn every_documented_render_line_says_what_to_play() {
    const FIX: &str = "ファイルに対する render は、何を鳴らすかを言わないと断られます。\
        例を `aoto render out.wav --scene 1` のように直してください \
        (置き換えてよい記号は <SCENE>・<TRACK>・<out.wav>)。";
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    documents(&root, &mut files);
    let mut with_examples = std::collections::BTreeSet::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("read");
        let name = file
            .strip_prefix(&root)
            .expect("prefix")
            .to_string_lossy()
            .into_owned();
        for (number, line) in text.lines().enumerate() {
            for example in render_examples(line) {
                let at = format!("{name}:{}: `{example}`", number + 1);
                let words = example
                    .replace("<SCENE>", "1")
                    .replace("<TRACK>", "1")
                    .replace("<out.wav>", "out.wav");
                let cli = Cli::try_parse_from(words.split_whitespace())
                    .unwrap_or_else(|error| panic!("{at} を CLI が読めません: {error}\n{FIX}"));
                let Action::Render(RenderArgs {
                    scene, clip, song, ..
                }) = &cli.action
                else {
                    panic!("{at} は render ではありません");
                };
                assert!(
                    cli.live || *song || scene.is_some() || !clip.is_empty(),
                    "{at} は、何を鳴らすかを言っていません。\n{FIX}"
                );
                with_examples.insert(name.clone());
            }
        }
    }
    // 探し方が壊れて、何も見つけなくなっていないこと。
    for expected in [
        "CLAUDE.md",
        "README.md",
        ".github/pull_request_template.md",
        "scripts/check-pr-body.sh",
        "docs/development.md",
    ] {
        assert!(
            with_examples.contains(expected),
            "{expected} に render の例が見つかりません (見つけたのは {with_examples:?})"
        );
    }
}
