//! 仕事の結果と確定が、頼まれた文書・確かめたファイル・自分で作った書きかけに、結び付いていること (#118 のレビュー)。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

use aoto_core::{asset_file_name, Command};
use aoto_file::{AssetError, FileError, Identify, Identity};
use aoto_ipc::{AssetDepth, AssetStatus, FileIdentity, JobId, Request, Shown};

use crate::jobs::{assert_no_leftovers, cause, long_wav, tree, Kind, Scene, FOLDER};
use crate::studio::*;

/// `dir` の中の書きかけ。
fn temporaries(dir: &Path) -> Vec<PathBuf> {
    let files = tree(dir).into_keys();
    let is_temporary = |path: &PathBuf| {
        let name = path.file_name().map(OsStr::to_string_lossy);
        name.is_some_and(|name| name.contains("aoto-tmp"))
    };
    files.filter(is_temporary).collect()
}

/// 指摘 1: 写し終えた書きかけの名前に、ほかの誰かのファイルが来たら、正式な名前を付けないし、消しもしない。
#[test]
fn a_file_put_in_the_place_of_a_copy_is_neither_given_its_name_nor_removed() {
    for kind in [Kind::Import, Kind::Locate, Kind::Collect, Kind::SaveAs] {
        for same_length in [false, true] {
            for cancel in [false, true] {
                let mut scene = Scene::new(kind, 5_000);
                let before = scene.project();
                let (id, work) = scene.begin();
                let copied = work.prepare();
                let mine = temporaries(&scene.workspace.dir);
                assert!(!mine.is_empty(), "{kind:?}");
                let theirs = if same_length {
                    long_wav(9, 5_000)
                } else {
                    b"someone's".to_vec()
                };
                for path in &mine {
                    std::fs::remove_file(path).expect("remove");
                    std::fs::write(path, &theirs).expect("theirs");
                }
                let label = format!("{kind:?} {same_length} {cancel}");
                if cancel {
                    run(&mut scene.app, &Request::JobCancel { job: Some(id) });
                }
                scene
                    .app
                    .execute(copied.placed())
                    .map(drop)
                    .expect_err(&label);
                for path in &mine {
                    let now = std::fs::read(path).expect("消しました");
                    assert_eq!(now, theirs, "{label}");
                }
                assert_eq!(scene.project(), before, "{label}");
                assert!(!scene.workspace.at("songs/two.aoto").exists(), "{label}");
                let named = tree(&scene.workspace.dir);
                let wrong = named.iter().find(|(path, bytes)| {
                    **bytes == theirs && path.extension() == Some(OsStr::new("wav"))
                });
                assert_eq!(wrong, None, "{label}: 正式な名前を付けました");
            }
        }
    }
}

/// 指摘 3: 保存先にだけあった音声ファイルも、保存が頼っている。確かめたあとで変わったら、プロジェクトファイルを書かない。
#[test]
fn an_asset_found_only_at_the_destination_is_checked_again_before_the_project_is_written() {
    for source_folder_exists in [true, false] {
        for change in ["none", "changed", "removed"] {
            let mut scene = Scene::new(Kind::SaveAs, 5_000);
            let kick = asset_file_name(&Identity::of(&long_wav(1, 5_000)));
            let from = scene.workspace.at(FOLDER);
            let to = scene.workspace.at("songs/two.aoto.assets");
            // もとのフォルダになく、保存先にだけある。
            if source_folder_exists {
                std::fs::create_dir(&to).expect("dir");
                std::fs::rename(from.join(&kick), to.join(&kick)).expect("rename");
            } else {
                std::fs::rename(&from, &to).expect("rename");
            }
            let (_, work) = scene.begin();
            let finished = work.run();
            match change {
                "changed" => std::fs::write(to.join(&kick), long_wav(9, 5_000)).expect("write"),
                "removed" => std::fs::remove_file(to.join(&kick)).expect("remove"),
                _ => {}
            }
            let label = format!("{source_folder_exists} {change}");
            let saved = scene.app.execute(finished);
            let two = scene.workspace.at("songs/two.aoto");
            if change == "none" {
                let view = saved.expect("saved");
                assert_eq!(view.left_behind, None, "{label}");
                assert_eq!(states(&view), [AssetStatus::Ok; 2], "{label}");
                assert!(two.exists());
                continue;
            }
            let error = saved.map(drop).expect_err(&label);
            assert!(
                matches!(
                    cause(&error),
                    aoto_app::Error::File(FileError::Asset(AssetError::DestinationChanged { .. }))
                ),
                "{label}: {error}"
            );
            assert!(!two.exists(), "{label}: 足りない曲を書きました");
        }
    }
}

/// 指摘 4: 終わった仕事の結果は、そのときの文書・場所・revision のもの。いまの文書の状態には混ざらない。
#[test]
fn an_old_result_names_its_document_and_never_colours_the_current_one() {
    let mut scene = Scene::new(Kind::Verify, 5_000);
    let (id, work) = scene.begin();
    let old = scene.app.execute(work.run()).expect("verified");
    let of = old.result_of.clone().expect("what it is about");
    assert_eq!(
        (of.document, &of.path, of.revision),
        (old.document, &old.path, old.revision)
    );
    let verified = report(&old).verified.clone().expect("verified");
    assert_eq!(verified.len(), 2);
    assert!(verified
        .iter()
        .all(|asset| (asset.state, asset.checked) == (AssetStatus::Ok, AssetDepth::Content)));

    // 確かめたあとで、同じ長さの別の中身に替わり、同じ中身を使う別の文書が開かれた。
    let kick = scene.workspace.at(FOLDER).join(&verified[0].file);
    std::fs::write(kick, long_wav(9, 5_000)).expect("write");
    let status = Request::JobStatus { job: id };
    let asked = run(&mut scene.app, &status);
    assert_eq!(asked.result_of.as_ref(), Some(&of));
    // CLI が書き出すのは、結果といまの文書が違うときだけ。
    let printed = |view: &aoto_ipc::View| {
        let aoto_ipc::Response::Ok(answer) = aoto_app::response(&Ok(view.clone())) else {
            panic!("an answer");
        };
        answer.of_finished_job().files.result_of
    };
    assert_eq!(printed(&asked), None);
    let lengths = |view: &aoto_ipc::View| {
        let mut assets = view.assets.iter();
        assets.all(|asset| asset.checked == AssetDepth::Length)
    };
    assert!(lengths(&old) && lengths(&asked));
    let edited = run(&mut scene.app, &dispatch(Command::TempoSet { bpm: 77.0 }));
    run(
        &mut scene.app,
        &open(scene.workspace.at("songs/other.aoto")),
    );
    let asked = run(&mut scene.app, &status);
    assert_eq!(asked.result_of.as_ref(), Some(&of));
    assert_eq!(printed(&asked).as_ref(), Some(&of));
    assert_ne!(asked.document, of.document);
    assert_ne!(edited.revision, of.revision);
    assert_eq!(report(&asked).verified.as_ref(), Some(&verified));
    assert!(lengths(&asked));
}

/// 指摘 5: 保存先にもうあるファイルと比べるのは、準備の中。始めるところでは読まず、確定では、変わっていなければ読まない。
#[test]
fn a_save_over_another_file_compares_it_outside_the_app() {
    let bulky = |scene: &Scene| {
        // 保存先にある、大きなプロジェクトファイル (空白で太らせた、ほかの曲)。
        let two = scene.workspace.at("songs/two.aoto");
        let mut text = std::fs::read(scene.workspace.at("songs/other.aoto")).expect("read");
        text.resize(3_000_000, b' ');
        std::fs::write(&two, &text).expect("write");
        (two, Identity::of(&text))
    };
    for has_assets in [true, false] {
        for change in [false, true] {
            let mut scene = Scene::new(Kind::SaveAs, 5_000);
            let (two, there) = bulky(&scene);
            if !has_assets {
                run(&mut scene.app, &Request::New { expected: ANY });
            }
            let request = Request::Save {
                path: Some(two.clone()),
                overwrite: Some(FileIdentity {
                    bytes: there.bytes(),
                    sha256: there.sha256(),
                }),
                expected: ANY,
            };
            scene.files.spent();
            scene.ask(request);
            let (_, work) = scene.begin();
            assert_eq!(scene.files.spent(), (0, 0), "始めるところで読みました");
            let finished = work.run();
            scene.files.spent();
            if change {
                std::fs::write(&two, "a third version").expect("write");
                let error = scene.app.execute(finished).map(drop).expect_err("conflict");
                assert!(error.is_conflict(), "{error}");
                assert_eq!(std::fs::read(&two).expect("read"), b"a third version");
            } else {
                scene.app.execute(finished).expect("saved");
                // 比べたときのままなら、確定では読み直さない (入れ替えて出てきたものを、消す前に確かめる 1 度だけ)。
                let (bytes, _) = scene.files.spent();
                assert!(bytes < 3_200_000, "確定が {bytes} バイトを読み書きしました");
                assert!(aoto_file::load(&two).is_ok());
            }
            assert_no_leftovers(&tree(&scene.workspace.dir), "over");
        }
    }
}

/// 仕事の名前は 1 つずつ違い、結果は、新しいほうから 16 個だけ覚えている。
#[test]
fn every_job_has_its_own_name_and_the_last_sixteen_results_are_kept() {
    let mut scene = Scene::new(Kind::Unused, 100);
    let mut ids: Vec<JobId> = Vec::new();
    for _ in 0..17 {
        let (id, work) = scene.begin();
        assert!(!ids.contains(&id), "同じ名前の仕事が 2 つあります");
        ids.push(id);
        scene.app.execute(work.run()).expect("done");
    }
    let mut known = |job: JobId| scene.app.execute(&Request::JobStatus { job }).is_ok();
    assert!(!known(ids[0]), "17 個前の結果まで覚えています");
    for id in &ids[1..] {
        assert!(known(*id));
    }
}

/// CLI の書き出す JSON の `path` と `dirty` は、いまの文書のもの。
#[test]
fn what_the_cli_prints_says_whether_there_are_unsaved_changes() {
    let workspace = Workspace::new("shown");
    let mut app = workspace.app();
    let shown = |view: &aoto_ipc::View| {
        let aoto_ipc::Response::Ok(answer) = aoto_app::response(&Ok(view.clone())) else {
            panic!("an answer");
        };
        let json = serde_json::to_value(Shown::from(*answer)).expect("json");
        (json["path"].clone(), json["dirty"].clone())
    };
    let edit = dispatch(Command::TempoSet { bpm: 77.0 });
    let unsaved = run(&mut app, &edit);
    assert_eq!(shown(&unsaved), (serde_json::Value::Null, true.into()));
    let song = workspace.at("song.aoto");
    let path = serde_json::json!(song);
    let saved = run(&mut app, &save(Some(song)));
    assert_eq!(shown(&saved), (path.clone(), false.into()));
    let edited = run(&mut app, &dispatch(Command::TempoSet { bpm: 78.0 }));
    assert_eq!(shown(&edited), (path, true.into()));
}

/// 仕事を渡す先がなくても (ファイルモード)、確かめた結果は答えに入る。
#[test]
fn a_verification_without_a_worker_answers_with_what_it_read() {
    let workspace = Workspace::new("verify-inline");
    let (works, _received) = channel();
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    let view = run(&mut app, &Request::AssetVerify);
    assert_eq!(view.result_of, None, "いまの文書のことなので、書かない");
    assert_eq!(report(&view).verified.as_ref().map(Vec::len), Some(1));
    // 音声ファイルのない文書では、読むものがないので、仕事にならずに答える。
    let mut app = app.with_worker(works);
    run(&mut app, &Request::New { expected: ANY });
    let view = run(&mut app, &Request::AssetVerify);
    assert_eq!(view.started, None);
    assert_eq!(report(&view).verified.as_deref(), Some(&[][..]));
}
