//! ジェスチャー (`--gesture KEY`) を、プロジェクトファイルに対して 1 コマンドずつ実行したときのこと。
//! 実際のバイナリを起こす: コマンドのたびに別のプロセスがファイルを読み、編集し、保存する。
//!
//! 独立レビュー (#82) が実機で再現した並び。どちらも編集は成功するのに、まとめた段が壊れていて、
//! 次のコマンドがファイルを読めなくなっていた。

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("aoto-cli-gesture-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("directory");
        Self(directory.join("song.aoto"))
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// `aoto --project <ファイル> <args>` を実行して、返ってきたプロジェクトを読む。失敗したら、その出力で落ちる。
    fn run(&self, args: &[&str]) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_aoto"))
            .arg("--project")
            .arg(self.path())
            .args(args)
            .output()
            .expect("run aoto");
        let (out, err) = (
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        assert!(output.status.success(), "aoto {args:?}\n{out}\n{err}");
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"))
    }

    /// いまのプロジェクト (revision を除く)。`show` は何も変えない。
    fn state(&self) -> Value {
        let mut view = self.run(&["show"]);
        view.as_object_mut().expect("object").remove("revision");
        view
    }

    /// 端まで Undo し、端まで Redo する。通る状態が、`states` (古い順。最後がいまの状態) と同じであること。
    fn walk(&self, states: &[Value]) {
        assert_eq!(&self.state(), states.last().expect("states"));
        for expected in states.iter().rev().skip(1) {
            self.run(&["undo"]);
            assert_eq!(&self.state(), expected, "undo");
        }
        for expected in states.iter().skip(1) {
            self.run(&["redo"]);
            assert_eq!(&self.state(), expected, "redo");
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        if let Some(directory) = self.0.parent() {
            let _ = std::fs::remove_dir_all(directory);
        }
    }
}

// レビュー (#82) の P0: 次の `aoto undo` が "the tempo is not 110" で読み込みに失敗していた。
#[test]
fn a_batch_that_sets_the_tempo_twice_and_then_the_same_key_again_stays_loadable() {
    let project = Project::new("tempo");
    let mut states = vec![project.state()];
    project.run(&[
        "--gesture",
        "k",
        "batch",
        r#"[{"type":"tempo_set","bpm":100},{"type":"tempo_set","bpm":110}]"#,
    ]);
    states.push(project.state());
    assert_eq!(states[1]["tempo"], 110.0);
    project.run(&["--gesture", "k", "tempo-set", "130"]);
    states.push(project.state());
    assert_eq!(states[2]["tempo"], 130.0);
    // バッチ (変更が 2 つ) には、あとの編集をまとめない: 2 段。
    project.walk(&states);
}

// レビュー (#82) の P0: 次の Undo が "notes beyond 4 beats" で読み込みに失敗していた。
#[test]
fn a_batch_that_moves_a_note_and_resizes_its_clip_and_then_the_same_key_again_stays_loadable() {
    let project = Project::new("clip");
    let mut states = vec![project.state()];
    project.run(&[
        "batch",
        r#"[{"type":"scene_add","name":"A"},{"type":"track_add","name":"T"},
            {"type":"clip_set","track":1,"scene":1,"name":"C"},
            {"type":"note_add","track":1,"scene":1,"pitch":60,"start":3,"length":1}]"#,
    ]);
    states.push(project.state());
    project.run(&[
        "--gesture",
        "k",
        "batch",
        r#"[{"type":"note_move","track":1,"scene":1,"note":1,"pitch":60,"start":1},
            {"type":"clip_set_length","track":1,"scene":1,"beats":8}]"#,
    ]);
    states.push(project.state());
    project.run(&["--gesture", "k", "note-move", "1", "1", "1", "60", "6"]);
    states.push(project.state());
    let clip = &states[3]["tracks"][0]["clips"][0];
    assert_eq!(clip["length_beats"], 8.0);
    assert_eq!(clip["notes"][0]["start"], 6.0);
    project.walk(&states);
}

// 同じ合言葉を、別々のプロセスが続けて付けると、1 段にまとまる (続いている合言葉はファイルに入る。そういう決まり)。
// パラメータが違えば、別の段 (レビュー #82: Gain → Drive が 1 段にまとまり、Undo 1 回で両方が戻っていた)。
#[test]
fn separate_processes_continue_a_gesture_on_the_same_parameter_and_not_across_parameters() {
    let project = Project::new("parameters");
    project.run(&["track-add", "T"]);
    let mut states = vec![project.state()];
    project.run(&[
        "--gesture",
        "k",
        "device-set-param",
        "1",
        "5",
        "gain_db",
        "2",
    ]);
    project.run(&[
        "--gesture",
        "k",
        "device-set-param",
        "1",
        "5",
        "gain_db",
        "4",
    ]);
    states.push(project.state());
    project.run(&[
        "--gesture",
        "k",
        "device-set-param",
        "1",
        "2",
        "drive_db",
        "3",
    ]);
    project.run(&[
        "--gesture",
        "k",
        "device-set-param",
        "1",
        "2",
        "drive_db",
        "6",
    ]);
    states.push(project.state());
    let devices = &states[2]["tracks"][0]["devices"];
    assert_eq!(
        (&devices[4]["gain_db"], &devices[1]["drive_db"]),
        (&4.0.into(), &6.0.into())
    );
    // Gain の 2 回で 1 段、Drive の 2 回で 1 段。
    project.walk(&states);
    project.run(&["undo"]);
    project.run(&["undo"]);
    project.run(&["undo"]);
    assert_eq!(project.state()["tracks"], Value::Array(Vec::new()));
}
