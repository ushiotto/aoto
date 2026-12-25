//! 同じプロジェクトファイルを、複数の `aoto` が同時に書き換えたときのこと。
//! 実際のバイナリを別々のプロセスとして同時に起こす (プロセスの中のスレッドでは、ファイルの取り合いにならない)。

#![cfg(test)]

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use aoto_core::{Command as CoreCommand, Session};
use serde_json::Value;

const WRITERS: usize = 12;

fn aoto(project: &PathBuf, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aoto"));
    command.arg("--project").arg(project).args(args);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

fn json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(bytes)))
}

// 独立レビュー (#68): 同じ revision を前提にした 4 つの track-add がすべて成功し、3 つが黙って消えた。
#[test]
fn of_writers_racing_from_the_same_revision_exactly_one_wins_and_the_file_is_its_answer() {
    let directory = std::env::temp_dir().join(format!("aoto-cli-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("directory");
    let project = directory.join("song.aoto");
    // 読んで保存するのに時間がかかる大きさにする (ノート 1000 個の状態が、履歴に 100 個ある)。
    // 小さなファイルでは、後から起きたプロセスが読む前に、先のプロセスが保存し終えてしまう。
    let mut session = Session::default();
    let mut setup = vec![
        CoreCommand::SceneAdd {
            name: "A".to_owned(),
        },
        CoreCommand::TrackAdd {
            name: "Base".to_owned(),
        },
        CoreCommand::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "Busy".to_owned(),
        },
    ];
    setup.extend((0..1000u16).map(|n| CoreCommand::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 60,
        start: f64::from(n) / 250.0,
        length: 0.25,
        velocity: 100,
    }));
    setup.extend((0..100u8).map(|n| CoreCommand::TempoSet {
        bpm: 100.0 + f64::from(n),
    }));
    for command in &setup {
        session.dispatch(command).expect("setup");
    }
    aoto_file::save(&project, &session, aoto_file::Belief::Unchecked).expect("save");

    for round in 0..3 {
        let shown = aoto(&project, &["show"]).output().expect("show");
        let revision = json(&shown.stdout)["revision"].as_u64().expect("revision");
        let expected = revision.to_string();
        // 全員を起こしてから、結果を待つ。
        let writers: Vec<_> = (0..WRITERS)
            .map(|writer| {
                let name = format!("W{round}-{writer}");
                aoto(
                    &project,
                    &["--expected-revision", &expected, "track-add", &name],
                )
                .spawn()
                .expect("spawn")
            })
            .collect();
        let outputs: Vec<Output> = writers
            .into_iter()
            .map(|writer| writer.wait_with_output().expect("wait"))
            .collect();

        let (won, lost): (Vec<&Output>, Vec<&Output>) =
            outputs.iter().partition(|output| output.status.success());
        assert_eq!(
            won.len(),
            1,
            "revision {revision} を前提にした {WRITERS} 個の書き込みのうち、{} 個が成功しました。\
             成功は 1 つだけのはずです (ほかは、読み直した revision が違うので断られる)。\
             読んでから保存し終えるまで、aoto_file::edit でファイルを排他してください",
            won.len()
        );
        for output in lost {
            let error = json(&output.stderr)["error"]
                .as_str()
                .expect("error")
                .to_owned();
            assert!(
                error.contains(&format!("expected revision {revision}")),
                "負けた書き込みは、古い revision を理由に断られるはずです: {error}"
            );
        }
        // ファイルの中身は、成功した 1 つが受け取った答えそのもの。
        let after = aoto(&project, &["show"]).output().expect("show");
        assert_eq!(json(&after.stdout), json(&won[0].stdout));
        assert_eq!(json(&after.stdout)["revision"], revision + 1);
    }
    let mut names: Vec<String> = std::fs::read_dir(&directory)
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(
        names,
        [".song.aoto.lock", "song.aoto"],
        "プロジェクトファイルと lock ファイルのほかに、書きかけのファイルが残っています"
    );
}
