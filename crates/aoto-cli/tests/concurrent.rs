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

/// フォルダに残っているファイルの名前。
fn names(directory: &PathBuf) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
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
    names
}

/// 前提を付けない書き込みは、同時に起こしても 1 つも消えない: 順に進み、あとの書き込みは、先の書き込みが保存した中身に足す。
/// 待ちきれなかった書き込みがあれば、終了コード 6 でそう言われ、ファイルには入っていない (黙って消える書き込みはない)。
#[test]
fn writers_that_expect_nothing_all_land_one_after_another_and_none_is_lost_or_left_untold() {
    let directory = std::env::temp_dir().join(format!("aoto-cli-queue-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("directory");
    let project = directory.join("song.aoto");
    aoto_file::save(&project, &Session::default(), aoto_file::Belief::Unchecked).expect("save");

    let writers: Vec<_> = (0..WRITERS)
        .map(|writer| {
            let name = format!("W{writer}");
            (
                name.clone(),
                aoto(&project, &["track-add", &name])
                    .spawn()
                    .expect("spawn"),
            )
        })
        .collect();
    let mut landed = Vec::new();
    let mut revisions = Vec::new();
    for (name, writer) in writers {
        let output = writer.wait_with_output().expect("wait");
        if output.status.success() {
            revisions.push(json(&output.stdout)["revision"].as_u64().expect("revision"));
            landed.push(name);
        } else {
            let report = json(&output.stderr);
            assert_eq!(
                (output.status.code(), report["kind"].as_str()),
                (Some(6), Some("locked")),
                "通らなかった書き込みは、待ちきれなかったと言われるはずです: {report}"
            );
        }
    }
    // 通った書き込みは、それぞれ別の revision を受け取っている (同じ中身から書いた 2 つはない)。
    revisions.sort_unstable();
    let count = u64::try_from(landed.len()).expect("fits");
    assert_eq!(revisions, (1..=count).collect::<Vec<_>>());
    // ファイルにあるのは、通った書き込みのすべてで、それだけ。
    let after = aoto_file::load(&project).expect("最後のファイルは読める");
    let mut tracks: Vec<String> = after
        .project()
        .tracks
        .iter()
        .map(|track| track.name.clone())
        .collect();
    tracks.sort();
    landed.sort();
    assert_eq!(
        tracks, landed,
        "成功と言われた書き込みが、ファイルにありません (あとの書き込みが、先の書き込みを読まずに上書きした)。\
         読んでから保存し終えるまで、aoto_file::edit でファイルを排他してください"
    );
    assert_eq!(after.revision().get(), count);
    assert!(count > 0, "1 つも通りませんでした");
    let left = names(&directory);
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(left, [".song.aoto.lock", "song.aoto"]);
}

/// ほかの aoto がファイルを握ったままなら、決まった時間だけ待って、終了コード 6 で断る。何も変えない。
#[test]
fn a_writer_that_cannot_get_the_file_gives_up_with_the_locked_code_and_changes_nothing() {
    let directory = std::env::temp_dir().join(format!("aoto-cli-held-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("directory");
    let project = directory.join("song.aoto");
    aoto_file::save(&project, &Session::default(), aoto_file::Belief::Unchecked).expect("save");
    let before = std::fs::read(&project).expect("read");
    let holder = std::fs::File::options()
        .write(true)
        .open(directory.join(".song.aoto.lock"))
        .expect("lock file");
    holder.lock().expect("lock");

    let output = aoto(&project, &["track-add", "Late"])
        .output()
        .expect("run");
    let report = json(&output.stderr);
    assert_eq!(
        (output.status.code(), report["kind"].as_str()),
        (Some(6), Some("locked")),
        "{report}"
    );
    assert_eq!(std::fs::read(&project).expect("read"), before);
    // 読むだけの依頼は、待たない。
    assert!(aoto(&project, &["show"])
        .output()
        .expect("show")
        .status
        .success());
    // 手を放せば、通る。
    drop(holder);
    let output = aoto(&project, &["track-add", "Late"])
        .output()
        .expect("run");
    assert!(output.status.success(), "{}", json(&output.stderr));
    let _ = std::fs::remove_dir_all(&directory);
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
    let names = names(&directory);
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(
        names,
        [".song.aoto.lock", "song.aoto"],
        "プロジェクトファイルと lock ファイルのほかに、書きかけのファイルが残っています"
    );
}

/// 別々のプロセスが同時に取り込んでも、参照は 1 つも消えず、どのファイルもそろう。同じ中身は 1 つのファイルになる。
#[test]
fn processes_that_import_at_the_same_time_keep_every_reference_and_every_file() {
    let directory = std::env::temp_dir().join(format!("aoto-cli-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("directory");
    let project = directory.join("song.aoto");
    let importers: Vec<_> = (0_u8..8)
        .map(|n| {
            let source = directory.join(format!("{n}.wav"));
            let file = std::fs::File::create(&source).expect("create");
            let format = aoto_audiofile::Format::F32;
            let mut wav = aoto_audiofile::WavWriter::new(file, 1, 48_000, format).expect("wav");
            wav.write(&vec![f32::from(n / 2) / 8.0; 5000])
                .expect("write");
            wav.finish().expect("finish");
            let source = source.to_string_lossy().into_owned();
            aoto(&project, &["asset-import", &source])
                .spawn()
                .expect("spawn")
        })
        .collect();
    for importer in importers {
        let output = importer.wait_with_output().expect("wait");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let output = aoto(&project, &["asset-verify"]).output().expect("verify");
    let states = json(&output.stdout)["asset_files"].clone();
    let states = states.as_array().expect("asset_files");
    assert_eq!(states.len(), 8);
    assert!(
        states.iter().all(|asset| asset["state"] == "ok"),
        "{states:?}"
    );
    let kept = names(&directory.join("song.aoto.assets"));
    assert_eq!(kept.len(), 5, "4 つの中身と .import.lock: {kept:?}");
    let _ = std::fs::remove_dir_all(&directory);
}
