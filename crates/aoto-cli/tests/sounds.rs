//! 音のフォルダを、実際のバイナリで: 足す・調べる・探す・取り込む。設定と索引は、別々のプロセスのあいだで残る。

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Samples/Drums")).expect("dir");
        // どの Mac にもあるフォルダ。
        for name in ["Application Support", "Caches"] {
            std::fs::create_dir_all(dir.join("Library").join(name)).expect("dir");
        }
        let home = Self(std::fs::canonicalize(&dir).expect("real"));
        for name in ["Drums/Kick.wav", "Drums/Snare.wav", "Pad.wav"] {
            std::fs::write(home.0.join("Samples").join(name), wav()).expect("wav");
        }
        home
    }

    /// `HOME` は、この一時フォルダ。
    fn aoto(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_aoto"));
        command.arg("--project").arg(self.0.join("song.aoto"));
        command.args(args).env("HOME", &self.0).current_dir(&self.0);
        command.env_remove("AOTO_SOUNDS").env_remove("AOTO_LIBRARY");
        let output = command.output().expect("run");
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("text");
        (
            output.status.code(),
            text(output.stdout),
            text(output.stderr),
        )
    }

    fn run(&self, args: &[&str]) -> Value {
        let (code, out, err) = self.aoto(args);
        assert_eq!(code, Some(0), "{args:?}: {err}");
        serde_json::from_str(&out).expect("json")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wav() -> Vec<u8> {
    let mut wav = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x08\0\0\0".to_vec();
    wav.extend([7; 8]);
    wav
}

fn names(answer: &Value) -> Vec<&str> {
    let sounds = answer["sounds"]["page"]["sounds"].as_array();
    let paths = sounds.expect("sounds").iter();
    let paths = paths.map(|sound| Path::new(sound["path"].as_str().expect("path")));
    paths
        .map(|path| path.file_name().and_then(|it| it.to_str()).expect("name"))
        .collect()
}

#[test]
fn a_folder_is_added_scanned_searched_page_by_page_and_a_sound_of_it_imported() {
    let home = Home::new("sound-folders");
    home.run(&["track-add", "Voice"]);
    home.run(&["sound-folder-add", "Samples"]);
    let scanned = home.run(&["sound-scan"]);
    assert_eq!(scanned["sounds"]["opened"], 3);
    assert_eq!(scanned["sounds"]["folders"][0]["found"]["sounds"], 3);
    assert!(home
        .0
        .join("Library/Application Support/dev.aoto.app/sounds.json")
        .is_file());
    assert!(home
        .0
        .join("Library/Caches/dev.aoto.app/sounds.index")
        .is_file());

    let first = home.run(&["sound-search", "--limit", "2"]);
    assert_eq!(names(&first), ["Kick.wav", "Pad.wav"]);
    assert_eq!(first["sounds"]["page"]["matched"], 3);
    let next = first["sounds"]["page"]["next"].as_str().expect("next");
    let second = home.run(&["sound-search", "--limit", "2", "--after", next]);
    assert_eq!(names(&second), ["Snare.wav"]);
    let (code, _, error) = home.aoto(&["sound-search", "drums", "--after", next]);
    assert_eq!(code, Some(1), "{error}");
    assert!(error.contains("Start the search again"), "{error}");

    let drum = home.run(&["sound-search", "DRUMS", "kick"]);
    let sound = &drum["sounds"]["page"]["sounds"][0];
    let (path, seen) = (sound["path"].as_str(), sound["seen"].as_str());
    let (path, seen) = (path.expect("path"), seen.expect("seen"));
    for _ in 0..2 {
        let drawn = home.run(&["sound-outline", path, "--seen", seen]);
        let outline = &drawn["sounds"]["outline"];
        assert_eq!(outline["points"], serde_json::json!(vec![[54, 55]; 4]));
        assert!(outline["not_kept"].is_null(), "{outline}");
    }
    let (code, _, error) = home.aoto(&["sound-outline", path, "--seen", "0"]);
    assert_eq!(code, Some(1), "{error}");
    let import = |sound: &Value| {
        home.aoto(&[
            "asset-import",
            sound["path"].as_str().expect("path"),
            "--seen",
            sound["seen"].as_str().expect("seen"),
        ])
    };
    let (code, _, error) = import(sound);
    assert_eq!(code, Some(0), "{error}");
    let snare = &second["sounds"]["page"]["sounds"][0];
    std::fs::remove_file(snare["path"].as_str().expect("path")).expect("remove");
    let (code, _, error) = import(snare);
    assert_eq!(code, Some(1), "{error}");
    assert_eq!(
        home.run(&["show"])["assets"].as_array().map(Vec::len),
        Some(1)
    );
}

/// `nan` は、起動中のアプリへは「条件なし」としか送れない。送る前に断るので、どちらでも同じ答えになる。
#[test]
fn a_length_that_is_not_a_number_is_refused_before_it_is_sent() {
    let home = Home::new("sound-nan");
    for odd in ["nan", "inf", "-inf"] {
        for flag in ["--min-seconds", "--max-seconds"] {
            let (code, _, err) = home.aoto(&["sound-search", flag, odd]);
            assert_eq!(code, Some(2), "{flag} {odd}: {err}");
            let (code, _, err) = home.aoto(&["--live", "sound-search", flag, odd]);
            assert_eq!(code, Some(2), "{flag} {odd}: {err}");
        }
    }
}

/// 2 つのプロセスが、同じ控えのファイルに、同時に別の絵を足しても、どちらも残る。
#[test]
fn two_processes_keep_their_outlines_in_one_cache_file() {
    let home = Home::new("sound-outlines");
    // 控えのファイルは 16 個なので、17 個あれば、同じファイルに入る 2 つがある。
    for at in 0..17 {
        std::fs::write(home.0.join(format!("Samples/{at}.wav")), wav()).expect("wav");
    }
    home.run(&["sound-folder-add", "Samples"]);
    home.run(&["sound-scan"]);
    let all = home.run(&["sound-search"]);
    let all = all["sounds"]["page"]["sounds"].as_array().expect("sounds");
    let text = |sound: &Value, key: &str| sound[key].as_str().expect(key).to_owned();
    let mut files = std::collections::BTreeMap::<char, Vec<(String, String)>>::new();
    for sound in all {
        let seen = text(sound, "seen");
        let digit = seen.chars().next().expect("a digit");
        files
            .entry(digit)
            .or_default()
            .push((text(sound, "path"), seen));
    }
    let shared = files.iter().find(|(_, sounds)| sounds.len() > 1);
    let (digit, sounds) = shared.expect("two in one file");
    let place = format!("Library/Caches/dev.aoto.app/outlines-{digit}.index");
    let place = home.0.join(place);
    for round in 0..5 {
        let _ = std::fs::remove_file(&place);
        std::thread::scope(|scope| {
            for (path, seen) in &sounds[..2] {
                let home = &home;
                scope.spawn(move || {
                    let drawn = home.run(&["sound-outline", path, "--seen", seen]);
                    let outline = &drawn["sounds"]["outline"];
                    assert!(outline["not_kept"].is_null(), "{outline}");
                });
            }
        });
        let kept = std::fs::read(&place).expect("read");
        for (_, seen) in &sounds[..2] {
            let found = kept.windows(seen.len()).any(|own| own == seen.as_bytes());
            assert!(found, "{round}: {seen}");
        }
    }
}
