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
