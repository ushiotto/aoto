//! 要るかもしれない音声を、aoto が消さないこと。独立レビュー (#101) が再現した失い方を、1 つずつ。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_core::{asset_file_name, Command};
use aoto_file::{Identify, Identity};
use aoto_ipc::AssetStatus::{Missing, Ok as Present};
use aoto_ipc::Request;

use crate::studio::*;

const QUIT: Request = Request::Quit {
    discard: true,
    expected: ANY,
};

/// `dir` の下のどこかに、中身が `wav(seed)` のファイルがあるか。
fn somewhere(dir: &std::path::Path, seed: u8) -> bool {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).any(|path| {
        if path.is_dir() {
            somewhere(&path, seed)
        } else {
            std::fs::read(&path).is_ok_and(|bytes| bytes == wav(seed))
        }
    })
}

/// 指摘 1。空きがないあいだに Undo して、やり直せなくした。ディスクに残っている記録だけが、取り込んだものを指している。
#[test]
fn a_purge_refuses_while_a_journal_on_disk_may_say_more_than_the_live_session() {
    let workspace = Workspace::new("stale-journal");
    let left = Arc::new(AtomicUsize::new(usize::MAX));
    let mut app = workspace.app_on(Dying {
        left: left.clone(),
        ..Dying::default()
    });
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    left.store(0, Ordering::SeqCst);
    run(&mut app, &dispatch(Command::Undo));
    run(&mut app, &dispatch(Command::TempoSet { bpm: 99.0 }));
    left.store(usize::MAX, Ordering::SeqCst);
    let error = app.execute(&PURGE).expect_err("the journal is not trusted");
    assert!(is_not_purged(&error), "{error}");
    drop(app);

    let mut app = workspace.app();
    let request = recover_first(&app);
    assert_eq!(states(&run(&mut app, &request)), [Present]);
}

/// 指摘 2。別のアプリが、同じ曲を開いて取り込んだ。保存していないので、こちらからは見えない。
#[test]
fn a_purge_refuses_while_another_app_has_the_project_open() {
    let workspace = Workspace::new("two-apps");
    let song = workspace.at("song.aoto");
    let mut first = workspace.app();
    run(&mut first, &save(Some(song.clone())));
    // 同じ復旧先 (排他を取れない) でも、別の復旧先 (どちらも守られている) でも。
    let elsewhere = aoto_app::App::with_recovery(
        aoto_core::Session::default(),
        &workspace.at("other-recovery"),
        |_| {},
    );
    for mut second in [workspace.app(), elsewhere] {
        run(&mut second, &open(song.clone()));
        run(&mut first, &import(workspace.at("kick.wav")));
        let error = second.execute(&PURGE).expect_err("open elsewhere");
        assert!(is_not_purged(&error), "{error}");
        assert_eq!(states(&run(&mut first, &Request::AssetVerify)), [Present]);
        run(&mut first, &dispatch(Command::Undo));
    }
}

/// 指摘 3。名前がアセットの形でも、中身が合わないものは、aoto が置いたものではない。
#[test]
fn a_purge_leaves_a_file_whose_content_is_not_what_its_name_says() {
    let workspace = Workspace::new("theirs");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    let folder = workspace.at("song.aoto.assets");
    std::fs::create_dir(&folder).expect("dir");
    let theirs = folder.join(format!("{}.wav", "a".repeat(64)));
    std::fs::write(&theirs, "someone's").expect("theirs");
    run(&mut app, &PURGE);
    assert_eq!(std::fs::read(&theirs).expect("kept"), b"someone's");
}

/// 指摘 4。仮に置いたものが書き換わっていて、最初の保存が写せなかった。もとを消さない。
#[test]
fn a_first_save_keeps_the_staged_file_it_could_not_transfer() {
    let workspace = Workspace::new("not-transferred");
    let mut app = workspace.app();
    let file = run(&mut app, &import(workspace.at("kick.wav"))).assets[0]
        .file
        .clone();
    let staged = workspace.staging().join(file);
    std::fs::write(&staged, wav(9)).expect("change");
    let view = run(&mut app, &save(Some(workspace.at("song.aoto"))));
    assert_eq!(states(&view), [Missing]);
    assert_eq!(std::fs::read(&staged).expect("kept"), wav(9));
    // 次の起動も、片付けない。
    drop(app);
    drop(workspace.app());
    assert_eq!(std::fs::read(&staged).expect("kept"), wav(9));
}

/// 指摘 4。復旧用の領域と、アセットのフォルダには保存しない (音声の置き場所が、aoto が片付ける場所と重なる)。
#[test]
fn a_save_into_the_recovery_area_or_an_asset_folder_is_refused() {
    let workspace = Workspace::new("managed");
    let mut app = workspace.app();
    let view = run(&mut app, &import(workspace.at("kick.wav")));
    let document = view.document.to_string();
    let assets = workspace.at("song.aoto.assets");
    std::fs::create_dir_all(assets.join("deep")).expect("dir");
    std::os::unix::fs::symlink(workspace.at("recovery"), workspace.at("link")).expect("link");
    for target in [
        workspace.at("recovery").join(&document),
        workspace.at("link").join(&document),
        workspace.staging().join("song.aoto"),
        assets.join("song.aoto"),
        assets.join("deep/song.aoto"),
    ] {
        app.execute(&save(Some(target.clone())))
            .expect_err("a folder that aoto manages");
        assert!(!target.exists(), "{}", target.display());
    }
    assert_eq!(states(&run(&mut app, &Request::AssetVerify)), [Present]);
}

/// 指摘 4 と同じことを、取り戻す道で。写せなかったものは、もとのまま残る。
#[test]
fn recovering_keeps_the_staged_file_it_could_not_transfer() {
    let workspace = Workspace::new("recover-not-transferred");
    let mut app = workspace.app();
    let file = run(&mut app, &import(workspace.at("kick.wav"))).assets[0]
        .file
        .clone();
    let staged = workspace.staging().join(file);
    drop(app);
    std::fs::write(&staged, wav(9)).expect("change");
    let mut app = workspace.app();
    let request = recover_first(&app);
    assert_eq!(states(&run(&mut app, &request)), [Missing]);
    assert_eq!(std::fs::read(&staged).expect("kept"), wav(9));
}

/// 指摘 5。終えるのをやめたら、取り込んだものは、そのままある。
#[test]
fn a_quit_that_was_cancelled_finds_every_import() {
    let workspace = Workspace::new("resume");
    let mut app = workspace.app();
    run(&mut app, &import(workspace.at("kick.wav")));
    run(&mut app, &QUIT);
    app.resume();
    assert_eq!(states(&run(&mut app, &Request::AssetVerify)), [Present]);
    // 落ちても、始め直した記録から戻る。
    drop(app);
    let mut app = workspace.app();
    let request = recover_first(&app);
    assert_eq!(states(&run(&mut app, &request)), [Present]);
}

/// 指摘 5。記録を消せなかったら、その記録が指す音声も残る。
#[test]
fn a_journal_that_could_not_be_deleted_keeps_its_audio() {
    let workspace = Workspace::new("undeleted");
    let left = Arc::new(AtomicUsize::new(usize::MAX));
    let mut app = workspace.app_on(Dying {
        left: left.clone(),
        ..Dying::default()
    });
    run(&mut app, &import(workspace.at("kick.wav")));
    left.store(0, Ordering::SeqCst);
    run(&mut app, &QUIT);
    drop(app);
    let mut app = workspace.app();
    let request = recover_first(&app);
    assert_eq!(states(&run(&mut app, &request)), [Present]);
}

/// 新しい曲にする・別の曲を開く・捨てる・終えるのどれも、その場では音声を消さない。次の起動が隔離する。
#[test]
fn no_way_out_of_an_unsaved_project_destroys_its_audio() {
    let discard = |app: &aoto_app::App| Request::RecoveryDiscard {
        journal: app.view().recovery[0].journal,
        expected: ANY,
    };
    for way in ["new", "open", "quit", "discard"] {
        let workspace = Workspace::new(way);
        let song = workspace.at("song.aoto");
        aoto_app::execute_on_file(&song, &dispatch(Command::TempoSet { bpm: 99.0 })).expect("song");
        let mut app = workspace.app();
        run(&mut app, &import(workspace.at("kick.wav")));
        let name = asset_file_name(&Identity::of(&wav(1)));
        let staged = workspace.staging().join(&name);
        match way {
            "new" => drop(run(&mut app, &Request::New { expected: ANY })),
            "open" => drop(run(&mut app, &open(song))),
            "quit" => drop(run(&mut app, &QUIT)),
            _ => {
                drop(app);
                app = workspace.app();
                let request = discard(&app);
                run(&mut app, &request);
            }
        }
        assert!(staged.exists(), "{way}");
        drop(app);
        drop(workspace.app());
        assert!(!staged.exists(), "{way}: 次の起動が隔離します");
        assert!(somewhere(&workspace.at("recovery"), 1), "{way}");
    }
}

/// #355。「別名で保存」がどこで失敗しても、そのあとに取り込んだ音と編集は、落ちても取り戻せる。
///
/// 置き換えは済んだがフォルダを書き出せなかった保存では、文書はもう新しい場所にいる。復旧用の記録も始め直せなければ、前の記録は
/// 「まだ保存していない」と言ったままで、そこに書き足すと、音は曲の隣に、取り戻す側が見るのは記録の隣になる。記録を置き換えたが書き出せなかった
/// ときは、書き足した行が、もうフォルダにないファイルへ入る。
#[test]
fn what_is_done_after_a_save_that_failed_anywhere_survives_a_crash() {
    // 保存先のファイルはあるのに、保存は失敗と言った失敗の場所。
    let moved: Vec<usize> = (0..12).filter(|left| survives(*left, 0)).collect();
    assert_ne!(moved, Vec::<usize>::new());
    // そこでは、記録を始め直すあいだにも、もう 1 度失敗する。
    for left in moved {
        for again in 1..12 {
            survives(left, again);
        }
    }
}

/// 「別名で保存」が、`left` 回の書き込みのあとで失敗し、そのあとに取り込んで、編集して、落ちて、取り戻す。`again` が 0 なら、空きは保存が終わるまで
/// 戻らない。0 でなければ、すぐに戻り、`again` - 1 回のあと、もう 1 度だけ失敗する。返すのは、失敗と言われたのに、ファイルが置かれていたか。
fn survives(left: usize, again: usize) -> bool {
    let name = format!("failed-save-{left}-{again}");
    let workspace = Workspace::new(&name);
    let song = workspace.at("one.aoto");
    let files = Dying {
        heals: again > 0,
        ..Dying::healthy()
    };
    let mut app = workspace.app_on(files.clone());
    run(&mut app, &dispatch(Command::TempoSet { bpm: 60.0 }));
    files.again.store(again, Ordering::SeqCst);
    files.left.store(left, Ordering::SeqCst);
    let saved = app.execute(&save(Some(song.clone())));
    files.left.store(usize::MAX, Ordering::SeqCst);
    let moved = saved.is_err() && song.exists();

    run(&mut app, &import(workspace.at("kick.wav")));
    run(&mut app, &dispatch(Command::TempoSet { bpm: 99.0 }));
    drop(app);
    let mut app = workspace.app();
    let request = recover_first(&app);
    let view = run(&mut app, &request);
    assert_eq!(states(&view), [Present], "{name}");
    assert!(
        (view.project.tempo_at_start() - 99.0).abs() < 1e-9,
        "{name}"
    );
    moved
}
