//! 片付けの 2 度めの準備: 片付けるものを決めてから、移し終えるまで。

use std::collections::BTreeSet;
use std::ffi::OsStr;

use aoto_app::{refusal, Error, Work};
use aoto_core::{asset_file_name, Command, CommandError};
use aoto_file::{Identify, Identity};
use aoto_ipc::{JobState, Request};

use crate::jobs::{assert_no_leftovers, long_wav, tree, why, Kind, Scene, FOLDER};
use crate::placed::naming;
use crate::studio::*;

/// 使われていない音。[`Kind::Purge`] の場面に、もう 1 つあるものと合わせて、3 つ。
const MORE: [u8; 2] = [11, 12];

/// 片付けるものが決まって、移す準備を始めるところ。返すのは、使われていない音の名前も。
fn decided() -> (Scene, Work, BTreeSet<String>) {
    let mut scene = Scene::new(Kind::Purge, 5_000);
    let snare = std::fs::read(scene.workspace.at("snare.wav")).expect("read");
    let mut unused = BTreeSet::from([asset_file_name(&Identity::of(&snare))]);
    for seed in MORE {
        let bytes = long_wav(seed, 5_000);
        let name = asset_file_name(&Identity::of(&bytes));
        std::fs::write(scene.workspace.at(FOLDER).join(&name), bytes).expect("litter");
        unused.insert(name);
    }
    let (id, work) = scene.begin();
    let before = tree(&scene.workspace.dir);
    let view = scene.app.execute(work.run()).expect("decided");
    // 頼んだ者には、1 つの仕事が続いている。まだ何も動いていない。
    assert_eq!(view.started, Some(id));
    assert_eq!(view.job.expect("the job").id, id);
    assert!(view.asset_report.is_none());
    assert_eq!(tree(&scene.workspace.dir), before);
    let work = scene.works.try_recv().expect("the second work");
    assert_eq!(work.job(), id);
    (scene, work, unused)
}

/// フォルダのじかにある音のうち、`names` のもの。
fn still_there(scene: &Scene, names: &BTreeSet<String>) -> BTreeSet<String> {
    let folder = scene.workspace.at(FOLDER);
    let there = names.iter().filter(|name| folder.join(name).exists());
    there.cloned().collect()
}

/// 移しているどこでやめても、答えは、ディスクのとおり: 何も移していなければ「やめた」、1 つでも移していれば、移したものと残したもの。
/// 移したものは、書き付けと一緒に隔離にあって、戻せる。
#[test]
fn a_purge_stopped_half_way_says_what_it_moved_and_what_stayed() {
    let (mut nothing, mut half, mut whole) = (0, 0, 0);
    for at in 0.. {
        let (mut scene, work, unused) = decided();
        let Ok(parked) = scene.park(work, at) else {
            break;
        };
        let view = run(&mut scene.app, &Request::JobCancel { job: None });
        assert_eq!(view.job.expect("the job").state, JobState::Cancelling);
        let done = scene.app.execute(parked.finish());
        let stayed = still_there(&scene, &unused);
        if stayed.len() == unused.len() {
            assert_eq!(why(done), aoto_app::Stopped::Asked, "{at}");
            nothing += 1;
            continue;
        }
        let view = done.expect("it says what it did");
        let report = report(&view);
        let moved: BTreeSet<_> = report.unused.iter().map(|own| own.file.clone()).collect();
        assert_eq!(moved, &unused - &stayed, "{at}");
        let batch = report.moved_to.as_ref().expect("a quarantine");
        for name in &moved {
            let there = scene.workspace.at(FOLDER).join(batch).join(name);
            assert!(there.exists(), "{at}: {name}");
        }
        let left = report.left.iter().filter(|own| unused.contains(&own.file));
        let left: Vec<_> = left.collect();
        assert_eq!(left.len(), stayed.len(), "{at}: {:?}", report.left);
        assert!(left.iter().all(|own| own.reason.contains("stopped")));
        if stayed.is_empty() {
            whole += 1;
        } else {
            half += 1;
        }
        assert_no_leftovers(&tree(&scene.workspace.dir), "stopped");
        scene.ask(Request::AssetRestore {
            folder: None,
            expected: ANY,
        });
        let (_, work) = scene.begin();
        scene.app.execute(work.run()).expect("restored");
        assert_eq!(still_there(&scene, &unused), unused, "{at}");
    }
    assert!(
        nothing > 0 && half > 1 && whole > 0,
        "{nothing} {half} {whole}"
    );
}

/// 片付けると決めたら、移し終えるまで、それを指す編集は断る。使っている音を指すのも、ほかの編集も通る。済めば、指せる。
#[test]
fn what_was_decided_cannot_be_named_until_it_has_moved() {
    let (mut scene, work, unused) = decided();
    let folder = scene.workspace.at(FOLDER);
    let going: Vec<Command> = unused.iter().map(|own| naming(&folder.join(own))).collect();
    let refused = |scene: &mut Scene| {
        for command in &going {
            let error = scene.app.execute(&dispatch(command.clone()));
            let error = error.map(drop).expect_err("it is going");
            let Error::Command(CommandError::SoundLeaving { .. }) = error else {
                panic!("{error}");
            };
        }
    };
    refused(&mut scene);
    let kick = scene.workspace.at("kick.wav");
    run(&mut scene.app, &dispatch(naming(&kick)));
    run(&mut scene.app, &dispatch(Command::TempoSet { bpm: 91.0 }));
    let Ok(parked) = scene.park(work, 3) else {
        panic!("it never touched the disk");
    };
    refused(&mut scene);
    let view = scene.app.execute(parked.finish()).expect("purged");
    assert_eq!(report(&view).unused.len(), unused.len());
    run(&mut scene.app, &dispatch(going[0].clone()));
}

/// もう 1 度の準備を始められなければ、何も移さず、わけを言い、指せなくなったままにも、仕事が進んでいるままにもしない。
#[test]
fn a_purge_whose_second_half_cannot_start_moves_nothing() {
    let mut scene = Scene::new(Kind::Purge, 5_000);
    let snare = scene.workspace.at("snare.wav");
    let (id, work) = scene.begin();
    let finished = work.run();
    // 仕事を進めるスレッドが、もういない。
    drop(std::mem::replace(
        &mut scene.works,
        std::sync::mpsc::channel().1,
    ));
    let before = tree(&scene.workspace.dir);
    let error = scene.app.execute(finished).map(drop).expect_err("no one");
    assert!(refusal(&error).message.contains("could not be started"));
    assert!(scene.app.job().is_none());
    let status = Request::JobStatus { job: id };
    assert!(scene.app.execute(&status).is_err());
    assert_eq!(tree(&scene.workspace.dir), before);
    run(&mut scene.app, &dispatch(naming(&snare)));
    let locks = tree(&scene.workspace.at(FOLDER));
    assert!(locks
        .keys()
        .all(|own| own.extension() != Some(OsStr::new("json"))));
}
