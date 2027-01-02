//! 置いた音を、参照を足せなかったので取り下げるところ。
//!
//! 音は、錠の外で先に置き、錠の中で参照を足す。だから、そのあいだに、ほかの依頼が同じ中身を指すことがある: そうなった音は、取り下げない。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aoto_app::{App, Work};
use aoto_core::{AssetSource, Command};
use aoto_file::{Disk, Identify, Identity};
use aoto_ipc::{AssetStatus, JobId, Request};
use aoto_props::Locked;

use crate::jobs::Scene;
use crate::studio::*;
use crate::touches::{ask, drafts, set, Setting, SETTINGS};

/// 音を置く依頼。
const PLACING: [&str; 8] = [
    "AssetImport",
    "AssetsImport",
    "AssetLocate",
    "AssetCollect",
    "Bounce",
    "TableCut",
    "TakeRecover",
    "PresetLoad",
];

/// 準備の済んだ仕事。まだ確定していない。
struct Put {
    scene: Scene<Disk>,
    locked: Locked,
    job: JobId,
    finished: aoto_app::Finished,
    song: PathBuf,
    /// この仕事が置いた音。
    placed: BTreeSet<PathBuf>,
}

/// `song` のフォルダの、中身の名前の付いたファイル。
fn sounds(song: &Path) -> BTreeSet<PathBuf> {
    let folder = song.with_extension("aoto.assets");
    let Ok(list) = std::fs::read_dir(folder) else {
        return BTreeSet::new();
    };
    let paths = list.map(|entry| entry.expect("entry").path());
    paths
        .filter(|path| path.extension().is_some_and(|own| own == "wav"))
        .collect()
}

/// 場面の仕事を、準備し終えたところ。尋ねるだけの仕事なら `None`。
fn put(setting: Setting) -> Option<Put> {
    let (mut scene, locked, request) = set(setting);
    let mut song = scene.workspace.at("songs/one.aoto");
    if setting.0 == "PresetLoad" {
        // プリセットの音を、まだ持っていない曲。
        run(&mut scene.app, &Request::New { expected: ANY });
        song = scene.workspace.at("songs/fresh.aoto");
        let track = Command::TrackAdd { name: "P".into() };
        run(&mut scene.app, &dispatch(track));
    }
    run(&mut scene.app, &save(Some(song.clone())));
    if matches!(&request, Request::TableCut { order, .. } if order.dry_run) {
        return None;
    }
    let before = sounds(&song);
    let (answer, _) = ask(&mut scene.app, &locked, &request);
    let job = answer.wait().expect("begun").started.expect("a job");
    let work: Work = scene.works.try_recv().expect("the work");
    let finished = work.run();
    let placed = sounds(&song).difference(&before).cloned().collect();
    Some(Put {
        scene,
        locked,
        job,
        finished,
        song,
        placed,
    })
}

/// `path` の中身を指す、アセットの追加。
fn naming(path: &Path) -> Command {
    Command::AssetAdd {
        source: Box::new(AssetSource {
            name: "named.wav".to_owned(),
            content: Identity::of(&std::fs::read(path).expect("read")),
            channels: 1,
            sample_rate: 48_000,
            frames: 1,
        }),
    }
}

/// 仕事を確定させない依頼の並び。どれも、いまの曲は保存してある。
fn stops(app: &App, elsewhere: PathBuf, job: JobId) -> [Vec<Request>; 3] {
    assert!(app.document().path().is_some());
    [
        vec![Request::JobCancel { job: Some(job) }],
        vec![Request::New { expected: ANY }],
        vec![save(Some(elsewhere))],
    ]
}

/// 置いてから確定するまでに、ほかの依頼が同じ中身を指したら、確定しなくても、その音は残る。やめたときも、ほかの曲にしたときも、
/// 別の場所に保存したときも。
#[test]
fn a_sound_named_meanwhile_is_never_taken_from_under_its_reference() {
    let mut placing = BTreeSet::new();
    for setting in SETTINGS {
        if !PLACING.contains(&setting.0) {
            continue;
        }
        for way in 0..3 {
            let Some(mut put) = put(setting) else {
                break;
            };
            if put.placed.is_empty() {
                continue;
            }
            placing.insert(setting.0);
            let app = &mut put.scene.app;
            for path in &put.placed {
                run(app, &dispatch(naming(path)));
            }
            run(app, &save(None));
            let elsewhere = put.scene.workspace.at("songs/two.aoto");
            for stop in &stops(app, elsewhere, put.job)[way] {
                run(app, stop);
                // 音を写す保存は、仕事になるので、いまの仕事のあいだは断られる。
            }
            let (answer, _) = put.locked.run(|| app.execute_apart(put.finished));
            answer.wait().expect_err("not committed");
            let view = run(app, &open(put.song.clone()));
            let fine = |own: &AssetStatus| *own == AssetStatus::Ok;
            assert!(
                states(&view).iter().all(fine),
                "{} ({way}): {:?}",
                setting.0,
                states(&view)
            );
            assert!(drafts(&put.scene.workspace).is_empty());
        }
    }
    assert_eq!(placing, BTreeSet::from(PLACING));
}
