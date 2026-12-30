//! 複数の `aoto` が、同じライブラリに同時に書いたときのこと。実際のバイナリを別々のプロセスとして起こす。

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }

    /// `AOTO_LIBRARY` も `HOME` も、このフォルダの中。
    fn aoto(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_aoto"));
        command.arg("--project").arg(self.0.join("song.aoto"));
        command.args(args).env("HOME", &self.0);
        command.env("AOTO_LIBRARY", self.0.join("library"));
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }

    fn run(&self, args: &[&str]) -> Value {
        let output = self.aoto(args).output().expect("run");
        let text = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{args:?}: {text}");
        serde_json::from_slice(&output.stdout).expect("json")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn visible(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir).expect("list").flatten();
    let names = names.map(|entry| entry.file_name().to_string_lossy().into_owned());
    names.filter(|name| !name.starts_with('.')).collect()
}

#[test]
fn of_many_processes_saving_one_name_exactly_one_wins_and_the_rest_are_told() {
    let folder = Folder::new("preset-race");
    folder.run(&["track-add", "Voice"]);
    let writers: Vec<_> = (0..8)
        .map(|_| {
            folder
                .aoto(&["preset-save", "Same", "1"])
                .spawn()
                .expect("spawn")
        })
        .collect();
    let outputs: Vec<Output> = writers
        .into_iter()
        .map(|writer| writer.wait_with_output().expect("wait"))
        .collect();
    let won = outputs
        .iter()
        .filter(|output| output.status.success())
        .count();
    assert_eq!(won, 1);
    for lost in outputs.iter().filter(|output| !output.status.success()) {
        let text = String::from_utf8_lossy(&lost.stderr);
        assert!(
            text.contains("already a preset") || text.contains("in use"),
            "{text}"
        );
    }
    assert_eq!(
        visible(&folder.0.join("library/presets")),
        ["Same.aotopreset"]
    );
    let loaded = folder.run(&["preset-load", "Same", "1"]);
    assert_eq!(loaded["presets"]["done"]["did"], "loaded");
}

/// 16 bit モノラル 48 kHz、`level` の続く 100 フレーム。
fn wav(level: i16) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend(236_u32.to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(48_000_u32.to_le_bytes());
    out.extend(96_000_u32.to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(200_u32.to_le_bytes());
    out.extend((0..100).flat_map(|_| level.to_le_bytes()));
    out
}

/// 同じ音を使うキットを、別々のプロセスが同時に保存しても、音は中身ごとに 1 つで、どのキットも別のプロジェクトで使える。
#[test]
fn kits_saved_by_many_processes_at_once_share_their_sounds() {
    let folder = Folder::new("kit-race");
    folder.run(&["track-add", "Kit"]);
    for (number, (name, note)) in (1_i16..).zip([("Kick", "36"), ("Snare", "38")]) {
        let file = folder.0.join(format!("{name}.wav"));
        std::fs::write(&file, wav(number * 100)).expect("wav");
        let file = file.to_string_lossy().into_owned();
        folder.run(&["asset-import", &file]);
        let asset = number.to_string();
        folder.run(&["pad-add", "1", note, &asset, "--name", name]);
    }
    let names: Vec<_> = (0..6).map(|n| format!("Kit {n}")).collect();
    let writers: Vec<_> = names
        .iter()
        .map(|name| folder.aoto(&["preset-save", name, "1"]).spawn())
        .collect();
    for writer in writers {
        let output = writer.expect("spawn").wait_with_output().expect("wait");
        let text = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{text}");
    }
    assert_eq!(visible(&folder.0.join("library/presets")).len(), 6);
    assert_eq!(visible(&folder.0.join("library/sounds")).len(), 2);

    // もとのプロジェクトは、もうない。
    std::fs::remove_file(folder.0.join("song.aoto")).expect("remove");
    std::fs::remove_dir_all(folder.0.join("song.aoto.assets")).expect("remove");
    folder.run(&["track-add", "Other"]);
    for name in &names {
        folder.run(&["preset-load", name, "1"]);
        let shown = folder.run(&["show"]);
        let pads = shown["tracks"][0]["pads"].as_array();
        let pads = pads.expect("pads").iter();
        let kit: Vec<_> = pads.map(|pad| (&pad["name"], &pad["note"])).collect();
        assert_eq!(
            serde_json::json!(kit),
            serde_json::json!([["Kick", 36], ["Snare", 38]])
        );
    }
    // どのキットの音も、同じ 2 つ。
    assert_eq!(visible(&folder.0.join("song.aoto.assets")).len(), 2);
}

#[test]
fn the_folder_is_the_one_in_the_setting_unless_the_environment_says_otherwise() {
    let folder = Folder::new("preset-home");
    std::fs::create_dir_all(folder.0.join("Library/Application Support")).expect("dir");
    let without = |args: &[&str]| {
        let mut command = folder.aoto(args);
        let command = command.env_remove("AOTO_LIBRARY").current_dir(&folder.0);
        let output = command.output().expect("run");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("json")["presets"]["folder"].clone()
    };
    let place = |name: &str| {
        let root = std::fs::canonicalize(&folder.0).expect("root");
        root.join(name).to_string_lossy().into_owned()
    };
    let same = |found: Value, wanted: &str| {
        let found = PathBuf::from(found.as_str().expect("a path"));
        let parent = std::fs::canonicalize(found.parent().expect("parent"));
        let name = found.file_name().expect("name").to_owned();
        parent.map_or(found, |parent| parent.join(name)) == Path::new(&place(wanted))
    };
    std::fs::create_dir(folder.0.join("Music")).expect("music");
    assert!(same(without(&["preset-list"]), "Music/aoto"));
    assert!(same(without(&["library-set", "mine"]), "mine"));
    assert!(same(without(&["preset-list"]), "mine"));
    let forced = folder.run(&["preset-list"]);
    assert!(same(forced["presets"]["folder"].clone(), "library"));
    let refused = folder.aoto(&["library-set", "mine"]).output().expect("run");
    assert_eq!(refused.status.code(), Some(1));
    // リンクのフォルダは、選べない。
    std::os::unix::fs::symlink(folder.0.join("mine"), folder.0.join("link")).expect("link");
    let mut command = folder.aoto(&["library-set", "link"]);
    let command = command.env_remove("AOTO_LIBRARY").current_dir(&folder.0);
    let refused = command.output().expect("run");
    assert_eq!(refused.status.code(), Some(1));
    assert!(same(without(&["preset-list"]), "mine"));
}

/// 見てから打つまでに、同じ名前の別のものに替わっていたら、消さない。しるしを書かなければ、どこで見るかを言う。
#[test]
fn a_preset_is_only_deleted_as_the_one_that_was_listed() {
    let folder = Folder::new("preset-seen");
    folder.run(&["track-add", "Voice"]);
    folder.run(&["preset-save", "Warm", "1"]);
    let seen = || {
        let listed = folder.run(&["preset-list"]);
        let presets = listed["presets"]["presets"].as_array().expect("a list");
        let mut own = presets.iter().filter(|it| it["name"] == "Warm");
        let token = own.next().and_then(|it| it["seen"].as_str());
        token.expect("one's own").to_owned()
    };
    let refused = |args: &[&str]| {
        let output = folder.aoto(args).output().expect("run");
        assert!(!output.status.success(), "{args:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let before = seen();
    folder.run(&["preset-save", "Warm", "1", "--overwrite", &before]);
    let gone = refused(&["preset-delete", "Warm", "--seen", &before]);
    assert!(gone.contains("not the one that was listed"), "{gone}");
    let taken = refused(&["preset-save", "Warm", "1"]);
    assert!(taken.contains("preset-list"), "{taken}");
    let unsaid = refused(&["preset-delete", "Warm"]);
    assert!(unsaid.contains("aoto preset-list"), "{unsaid}");
    folder.run(&["preset-delete", "Warm", "--seen", &seen()]);
    assert_eq!(visible(&folder.0.join("library/presets")), [""; 0]);
}
