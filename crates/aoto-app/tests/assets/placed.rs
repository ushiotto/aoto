//! 置いた音を、参照を足せなかったので取り下げるところ。
//!
//! 音は、錠の外で先に置き、錠の中で参照を足す。だから、そのあいだに、ほかの依頼が同じ中身を指すことがある: そうなった音は、取り下げない。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aoto_app::{Error, Work};
use aoto_core::{AssetSource, Command, CommandError, MAX_ASSETS};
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
pub fn naming(path: &Path) -> Command {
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

/// 仕事を確定させない依頼。
fn stops(job: JobId) -> [Request; 2] {
    [
        Request::JobCancel { job: Some(job) },
        Request::New { expected: ANY },
    ]
}

/// 置いてから確定するまでに、ほかの依頼が同じ中身を指したら、確定しなくても、その音は残る。やめたときも、ほかの曲にしたときも。
#[test]
fn a_sound_named_meanwhile_is_never_taken_from_under_its_reference() {
    let mut placing = BTreeSet::new();
    for setting in SETTINGS {
        if !PLACING.contains(&setting.0) {
            continue;
        }
        for way in 0..2 {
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
            run(app, &stops(put.job)[way]);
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
            assert_eq!(drafts(&put.scene.workspace), [] as [PathBuf; 0]);
        }
    }
    assert_eq!(placing, BTreeSet::from(PLACING));
}

/// 参照を足さなかった仕事の音は、答えを取り出すとき (錠の外) に消える。消し終えるまでは、それを指す編集を、そのわけを言って断る:
/// 1 つでも、まとめても。ほかの編集は通る。
#[test]
fn a_sound_being_put_away_cannot_be_named_until_it_is_gone() {
    for setting in SETTINGS {
        if !PLACING.contains(&setting.0) {
            continue;
        }
        let Some(mut put) = put(setting) else {
            continue;
        };
        let app = &mut put.scene.app;
        let commands: Vec<Command> = put.placed.iter().map(|path| naming(path)).collect();
        assert!(!commands.is_empty(), "{} put nothing", setting.0);
        run(app, &Request::JobCancel { job: Some(put.job) });
        let before = app.document().session().clone();
        let (answer, seen) = put.locked.run(|| app.execute_apart(put.finished));
        assert_eq!(seen, [], "{}", setting.0);
        assert!(put.placed.iter().all(|path| path.exists()));
        for command in &commands {
            let batch = Request::Batch {
                commands: vec![Command::TempoSet { bpm: 77.0 }, command.clone()],
                expected: ANY,
                gesture: None,
            };
            for request in [dispatch(command.clone()), batch] {
                let error = app.execute(&request).expect_err("it is going");
                let Error::Command(why) = error else {
                    panic!("{error}");
                };
                let why = match why {
                    CommandError::InBatch { source, .. } => *source,
                    why => why,
                };
                let name = "named.wav".to_owned();
                assert_eq!(why, CommandError::SoundLeaving { name });
                assert_eq!(app.document().session(), &before);
            }
        }
        run(app, &dispatch(Command::TempoSet { bpm: 91.0 }));
        answer.wait().expect_err("cancelled");
        assert!(
            put.placed.iter().all(|path| !path.exists()),
            "{}",
            setting.0
        );
        assert_eq!(drafts(&put.scene.workspace), [] as [PathBuf; 0]);
        // 済んだので、指せる (ファイルは、もうない)。
        run(app, &dispatch(commands[0].clone()));
    }
}

/// 仕事の確定を、編集が断ることもある。そのときも、仕事のあいだに指された音は残る。
#[test]
fn a_refused_edit_does_not_take_a_sound_from_under_its_reference() {
    let setting = SETTINGS.iter().find(|own| own.0 == "AssetImport");
    let mut put = put(*setting.expect("one")).expect("a job");
    let app = &mut put.scene.app;
    let path = put.placed.first().expect("one").clone();
    run(app, &dispatch(naming(&path)));
    // 音の数を、上限まで増やす。
    let held = app.document().session().project().assets.len();
    let more = (held..MAX_ASSETS).map(|_| naming(&path)).collect();
    run(
        app,
        &Request::Batch {
            commands: more,
            expected: ANY,
            gesture: None,
        },
    );
    let before = app.document().session().clone();
    let (answer, _) = put.locked.run(|| app.execute_apart(put.finished));
    let error = answer.wait().expect_err("no room").to_string();
    assert!(error.contains("at most"), "{error}");
    assert_eq!(app.document().session(), &before);
    assert!(path.exists());
}
