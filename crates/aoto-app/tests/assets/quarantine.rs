//! 使われていない音声を隔離し、戻し、期限が来たら消すこと。何が使われているか言い切れないときは、何もしないこと。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;

use aoto_app::App;
use aoto_core::{asset_file_name, Command, Session};
use aoto_file::{Identify, Identity};
use aoto_ipc::AssetDepth::{Content, Length};
use aoto_ipc::AssetStatus::{Changed, Missing, Ok as Present};
use aoto_ipc::Request;

use crate::studio::*;

const RESTORE: Request = Request::AssetRestore {
    folder: None,
    expected: ANY,
};

fn collect(folder: PathBuf) -> Request {
    Request::AssetCollect {
        folder,
        expected: ANY,
    }
}

fn name_of(seed: u8) -> String {
    asset_file_name(&Identity::of(&wav(seed)))
}

/// `dir` の下のファイルすべて (場所と中身)。
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(tree(&path));
        } else if path.is_file() {
            found.insert(path.clone(), std::fs::read(path).expect("read"));
        }
    }
    found
}

/// 保存した曲 `song.aoto` に、どこからも使われていない kick (やり直しもできない) と、使っている hat がある。
fn with_an_unused_kick(workspace: &Workspace, files: Dying) -> App {
    let mut app = workspace.app_on(files);
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    run(&mut app, &dispatch(Command::Undo));
    run(&mut app, &import(workspace.at("hat.wav")));
    run(&mut app, &save(None));
    app
}

#[test]
fn a_purge_moves_the_unused_files_and_one_command_puts_them_back() {
    let workspace = Workspace::new("round-trip");
    let mut app = with_an_unused_kick(&workspace, Dying::healthy());
    let folder = workspace.at("song.aoto.assets");
    let view = run(&mut app, &PURGE);
    let done = report(&view).clone();
    assert_eq!(done.unused.len(), 1);
    assert_eq!(done.unused[0].file, name_of(1));
    assert!(done.removed.is_empty() && done.left.is_empty(), "{done:?}");
    assert_eq!(states(&view), [Present]);
    let batch = folder.join(done.moved_to.clone().expect("a folder"));
    assert_eq!(
        std::fs::read(batch.join(name_of(1))).expect("moved"),
        wav(1)
    );
    assert!(!folder.join(name_of(1)).exists());
    // 書き付けに、何を・いつ・なぜ。答えの一覧にも同じことが出る。
    let manifest = std::fs::read_to_string(batch.join("manifest.json")).expect("manifest");
    let listed = &done.quarantine[0];
    for part in [name_of(1), listed.at.clone(), listed.why.clone()] {
        assert!(!part.is_empty() && manifest.contains(&part), "{manifest}");
    }
    assert_eq!((&listed.files, &listed.problem), (&done.unused, &None));

    let view = run(&mut app, &RESTORE);
    assert_eq!(report(&view).restored, done.unused);
    assert_eq!(
        std::fs::read(folder.join(name_of(1))).expect("back"),
        wav(1)
    );
    assert!(!batch.exists());
}

/// 同じ日の 2 つめの隔離は、別のフォルダに入る。戻すのは、名前を言ったものだけにもできる。
#[test]
fn two_purges_on_one_day_never_share_a_folder() {
    let workspace = Workspace::new("same-day");
    let mut app = with_an_unused_kick(&workspace, Dying::healthy());
    let purge = |app: &mut App| report(&run(app, &PURGE)).moved_to.clone().expect("moved");
    let first = purge(&mut app);
    std::fs::write(workspace.at("song.aoto.assets").join(name_of(3)), wav(3)).expect("another");
    let second = purge(&mut app);
    assert_ne!(first, second);
    let one = Request::AssetRestore {
        folder: Some(second),
        expected: ANY,
    };
    let restored = report(&run(&mut app, &one)).restored.clone();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].file, name_of(3));
    app.execute(&one).expect_err("that folder is gone");
}

#[test]
fn a_quarantined_file_is_removed_only_after_its_term_and_only_if_still_unused() {
    let workspace = Workspace::new("term");
    let files = Dying::healthy();
    let mut app = with_an_unused_kick(&workspace, files.clone());
    let folder = workspace.at("song.aoto.assets");
    let snare = folder.join(name_of(3));
    std::fs::write(&snare, wav(3)).expect("snare");
    let batch = report(&run(&mut app, &PURGE)).moved_to.clone();
    let batch = folder.join(batch.expect("moved"));

    files.days.store(29, Ordering::SeqCst);
    let view = run(&mut app, &PURGE);
    assert_eq!(report(&view).removed, []);
    assert!(batch.join(name_of(1)).exists());

    // 期限が来ても、いままた使われているものと、中身が変わったものは残る。
    run(&mut app, &import(workspace.at("kick.wav")));
    std::fs::write(batch.join(name_of(3)), wav(9)).expect("change");
    files.days.store(31, Ordering::SeqCst);
    assert_eq!(report(&run(&mut app, &PURGE)).removed, []);
    assert_eq!(std::fs::read(batch.join(name_of(1))).expect("kept"), wav(1));
    assert_eq!(std::fs::read(batch.join(name_of(3))).expect("kept"), wav(9));

    // どこからも使われなくなれば、消える。
    std::fs::write(batch.join(name_of(3)), wav(3)).expect("as it was");
    run(&mut app, &dispatch(Command::Undo));
    run(&mut app, &dispatch(Command::TempoSet { bpm: 99.0 }));
    let view = run(&mut app, &PURGE);
    assert_eq!(report(&view).removed.len(), 2);
    assert!(!batch.exists());
    // いま隔離したばかりのものは、まだある。
    let now = report(&view).moved_to.clone().expect("moved");
    assert!(folder.join(now).join(name_of(1)).exists());
}

/// 読めない書き付けのものは、いつ移したか分からないので、消さない。
#[test]
fn a_quarantine_without_a_readable_manifest_is_never_removed() {
    let workspace = Workspace::new("no-manifest");
    let files = Dying::healthy();
    let mut app = with_an_unused_kick(&workspace, files.clone());
    let batch = report(&run(&mut app, &PURGE)).moved_to.clone();
    let batch = workspace.at("song.aoto.assets").join(batch.expect("moved"));
    std::fs::write(batch.join("manifest.json"), "{}").expect("break");
    files.days.store(400, Ordering::SeqCst);
    let view = run(&mut app, &PURGE);
    assert_eq!(report(&view).removed, []);
    assert!(report(&view).quarantine[0].problem.is_some());
    assert!(batch.join(name_of(1)).exists());
    assert_eq!(report(&run(&mut app, &RESTORE)).restored.len(), 1);
}

/// 何が使われているか言い切れない理由の、1 つずつ。どれも、理由を言って断り、アセットのフォルダは変わらない。
#[test]
fn a_purge_that_cannot_know_what_is_used_says_why_and_changes_nothing() {
    type Break = fn(&Workspace, &Dying, &mut App);
    let cases: [(&str, &str, Break); 6] = [
        ("torn", "cut short", |workspace, _, _| {
            let path = other_journal(workspace);
            let bytes = std::fs::read(&path).expect("read");
            std::fs::write(&path, &bytes[..bytes.len() - 5]).expect("tear");
        }),
        (
            "unreadable",
            "cannot be read to its end",
            |workspace, _, _| {
                std::fs::write(other_journal(workspace), "garbage").expect("break");
            },
        ),
        ("not-a-file", "it is not a file", |workspace, _, _| {
            let path = other_journal(workspace);
            std::fs::remove_file(&path).expect("remove");
            std::fs::create_dir(path).expect("dir");
        }),
        ("moved-recovery", "moved or replaced", |workspace, _, _| {
            std::fs::rename(workspace.at("recovery"), workspace.at("away")).expect("move");
        }),
        ("not-protected", "not being journalled", |_, files, app| {
            files.left.store(0, Ordering::SeqCst);
            run(app, &dispatch(Command::TempoSet { bpm: 99.0 }));
            files.left.store(usize::MAX, Ordering::SeqCst);
        }),
        ("missing-asset", "missing or changed", |workspace, _, _| {
            let hat = workspace.at("song.aoto.assets").join(name_of(2));
            std::fs::remove_file(hat).expect("remove");
        }),
    ];
    for (name, reason, damage) in cases {
        let workspace = Workspace::new(name);
        let files = Dying::healthy();
        let mut app = with_an_unused_kick(&workspace, files.clone());
        damage(&workspace, &files, &mut app);
        let before = tree(&workspace.at("song.aoto.assets"));
        let error = app.execute(&PURGE).expect_err(name);
        assert!(is_not_purged(&error), "{name}: {error}");
        assert!(error.to_string().contains(reason), "{name}: {error}");
        assert_eq!(tree(&workspace.at("song.aoto.assets")), before, "{name}");
    }
}

/// 復旧用のフォルダを使えない起動 (ほかのアプリが使っている) は、片付けない。
#[test]
fn an_app_without_a_recovery_folder_does_not_purge() {
    let workspace = Workspace::new("no-recovery");
    drop(with_an_unused_kick(&workspace, Dying::healthy()));
    let _first = workspace.app();
    let mut second = workspace.app();
    run(&mut second, &open(workspace.at("song.aoto")));
    let error = second.execute(&PURGE).expect_err("no recovery folder");
    assert!(is_not_purged(&error), "{error}");
    assert!(error.to_string().contains("unsaved work"), "{error}");
}

/// 別の書き手がファイルを変えて、もうファイルは使っていない。開いている文書だけが使っている (保存してあるので、記録もない)。
#[test]
fn a_purge_spares_what_only_the_open_document_uses() {
    let workspace = Workspace::new("only-open");
    let song = workspace.at("song.aoto");
    let mut app = workspace.app();
    run(&mut app, &save(Some(song.clone())));
    run(&mut app, &import(workspace.at("kick.wav")));
    run(&mut app, &save(None));
    for command in [Command::Undo, Command::TempoSet { bpm: 99.0 }] {
        aoto_app::execute_on_file(&song, &dispatch(command)).expect("the other writer");
    }
    let view = run(&mut app, &PURGE);
    assert_eq!(report(&view).unused, []);
    assert_eq!(states(&view), [Present]);
}

/// 名前の合わないファイルの中身が、使っている素材と同じでも、どちらにも触らない。
#[test]
fn a_misnamed_copy_of_a_used_file_moves_neither_of_them() {
    let workspace = Workspace::new("misnamed-copy");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    let folder = workspace.at("song.aoto.assets");
    std::fs::write(folder.join(name_of(2)), wav(1)).expect("misnamed");
    let before = tree(&folder);
    let view = run(&mut app, &PURGE);
    assert_eq!(states(&view), [Present]);
    let done = report(&view);
    assert_eq!((done.unused.len(), done.left.len()), (0, 1), "{done:?}");
    assert_eq!(tree(&folder), before);
}

/// 片付けたあとも、フォルダは押さえたまま。ほかのアプリが離れれば、片付けられる。
#[test]
fn the_folder_stays_held_after_a_purge_and_is_free_when_the_other_app_leaves() {
    let workspace = Workspace::new("held");
    let song = workspace.at("song.aoto");
    let mut first = with_an_unused_kick(&workspace, Dying::healthy());
    run(&mut first, &PURGE);
    let elsewhere = workspace.at("other-recovery");
    let mut second = App::with_recovery(Session::default(), &elsewhere, |_| {});
    run(&mut second, &open(song));
    second
        .execute(&PURGE)
        .expect_err("the first app is still there");
    // 断られても、自分の押さえは残っている。
    first
        .execute(&PURGE)
        .expect_err("the second app is still there");
    run(&mut first, &Request::New { expected: ANY });
    run(&mut second, &PURGE);
}

/// 何をどこまで見たのかを、状態と一緒に言う。
#[test]
fn a_status_says_whether_the_length_or_the_whole_content_was_checked() {
    let workspace = Workspace::new("depth");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    let view = run(&mut app, &import(workspace.at("kick.wav")));
    assert_eq!(
        (view.assets[0].state, view.assets[0].checked),
        (Present, Length)
    );
    let file = workspace.at("song.aoto.assets").join(name_of(1));
    std::fs::write(file, wav(9)).expect("same length");
    let asset = |view: aoto_ipc::View| (view.assets[0].state, view.assets[0].checked);
    assert_eq!(asset(run(&mut app, &Request::Show)), (Present, Length));
    // 中身まで読んだ結果は、確かめた依頼への答えの中だけ。いまの状態には混ぜない。
    let verified = run(&mut app, &Request::AssetVerify);
    let read = report(&verified).verified.as_ref().expect("verified");
    assert_eq!((read[0].state, read[0].checked), (Changed, Content));
    assert_eq!(asset(verified), (Present, Length));
}

/// 中身の名前の場所にフォルダがあれば、よけずに断る。中のものには触らない。
#[test]
fn a_locate_refuses_a_directory_in_its_way() {
    let workspace = Workspace::new("folder-in-the-way");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    let there = workspace.at("song.aoto.assets").join(name_of(1));
    std::fs::remove_file(&there).expect("remove");
    std::fs::create_dir(&there).expect("dir");
    std::fs::write(there.join("notes.txt"), "mine").expect("notes");
    let before = tree(&workspace.at("song.aoto.assets"));
    let error = app.execute(&locate(workspace.at("kick.wav"), false));
    let error = error.expect_err("a folder is there").to_string();
    assert!(error.contains("a folder"), "{error}");
    assert_eq!(tree(&workspace.at("song.aoto.assets")), before);
}

/// プロジェクトファイルの名前だけを変えた。探したフォルダと戻し方を言い、1 つの命令で前のフォルダから写せる。
#[test]
fn a_renamed_project_names_the_folder_it_expects_and_collects_from_the_old_one() {
    let workspace = Workspace::new("renamed");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    let view = run(&mut app, &save(None));
    assert_eq!(view.asset_help, None);
    run(&mut app, &Request::New { expected: ANY });
    std::fs::rename(workspace.at("song.aoto"), workspace.at("take 2.aoto")).expect("rename");
    let view = run(&mut app, &open(workspace.at("take 2.aoto")));
    assert_eq!(states(&view), [Missing]);
    let help = view.asset_help.expect("help");
    for part in ["take 2.aoto.assets", "asset-collect", "rename"] {
        assert!(help.contains(part), "{help}");
    }
    assert!(!help.contains("/./"), "{help}");
    let view = run(&mut app, &collect(workspace.at("song.aoto.assets")));
    assert_eq!(
        (states(&view), view.asset_help, view.left_behind),
        (vec![Present], None, None)
    );
    assert_eq!(states(&run(&mut app, &Request::AssetVerify)), [Present]);
    // 前のフォルダは、そのまま。
    assert!(workspace.at("song.aoto.assets").join(name_of(1)).exists());
    app.execute(&collect(workspace.at("nowhere")))
        .expect_err("no folder");
}

/// 見つかったフォルダのものでも、中身が違えば写さない。隔離にあるものは、隔離から写す。
#[test]
fn collecting_takes_only_the_right_content_and_looks_in_the_quarantine_too() {
    let workspace = Workspace::new("collect");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    let file = workspace.at("song.aoto.assets").join(name_of(1));
    std::fs::remove_file(&file).expect("lose it");
    let found = workspace.at("found");
    let batch = found.join("quarantine-2026-01-01");
    std::fs::create_dir_all(&batch).expect("dir");
    std::fs::write(found.join(name_of(1)), wav(9)).expect("wrong");
    let view = run(&mut app, &collect(found.clone()));
    assert_eq!(states(&view), [Missing]);
    let left = view.left_behind.expect("a report");
    assert_eq!(left.files[0].file, name_of(1));
    assert!(left.files[0].reason.contains("changed"), "{left:?}");
    std::fs::write(batch.join(name_of(1)), wav(1)).expect("right");
    let view = run(&mut app, &collect(found));
    assert_eq!((states(&view), view.left_behind), (vec![Present], None));
    assert_eq!(std::fs::read(file).expect("back"), wav(1));
}

/// 足りないものが隔離にあれば、それも言う。
#[test]
fn missing_files_that_are_in_the_quarantine_are_named_with_the_way_back() {
    let workspace = Workspace::new("help-quarantine");
    let mut app = with_an_unused_kick(&workspace, Dying::healthy());
    run(&mut app, &PURGE);
    let folder = workspace.at("song.aoto.assets");
    let batch = tree(&folder)
        .into_keys()
        .find(|path| path.ends_with(name_of(1)));
    let batch = batch.expect("moved").with_file_name(name_of(2));
    std::fs::rename(folder.join(name_of(2)), batch).expect("into the quarantine");
    let help = run(&mut app, &Request::Show).asset_help.expect("help");
    assert!(help.contains("asset-restore"), "{help}");
    let view = run(&mut app, &RESTORE);
    assert_eq!((states(&view), view.asset_help), (vec![Present], None));
}

/// 写せなかったものは、答えに出る (保存でも、取り戻すときでも)。
#[test]
fn what_could_not_be_transferred_is_reported() {
    let workspace = Workspace::new("reported");
    let mut app = workspace.app();
    run(&mut app, &import(workspace.at("kick.wav")));
    let staging = workspace.staging();
    std::fs::write(staging.join(name_of(1)), wav(9)).expect("change");
    drop(app);
    let mut app = workspace.app();
    let request = recover_first(&app);
    let left = run(&mut app, &request).left_behind.expect("a report");
    assert_eq!(Path::new(&left.from), staging);
    assert_eq!(left.files[0].file, name_of(1));
    let view = run(&mut app, &save(Some(workspace.at("song.aoto"))));
    assert_eq!(view.left_behind.expect("a report").files.len(), 1);
}

/// 保存・取り戻すときに読めなかったものは、あとで読めるようになっても、次の起動が動かさない。
#[test]
fn a_file_left_behind_stays_where_the_answer_said_it_is() {
    let mode = |path: &Path, mode| {
        let permissions = std::os::unix::fs::PermissionsExt::from_mode(mode);
        std::fs::set_permissions(path, permissions).expect("mode");
    };
    for way in ["save", "recover"] {
        let workspace = Workspace::new(way);
        let mut app = workspace.app();
        run(&mut app, &import(workspace.at("kick.wav")));
        run(&mut app, &import(workspace.at("hat.wav")));
        let staging = workspace.staging();
        let kick = staging.join(name_of(1));
        mode(&kick, 0o000);
        let request = if way == "save" {
            save(Some(workspace.at("song.aoto")))
        } else {
            drop(app);
            app = workspace.app();
            recover_first(&app)
        };
        let view = run(&mut app, &request);
        assert_eq!(states(&view), [Missing, Present], "{way}");
        assert_eq!(view.left_behind.expect("a report").files.len(), 1, "{way}");
        mode(&kick, 0o600);
        drop(app);
        drop(workspace.app());
        assert_eq!(std::fs::read(&kick).expect("still there"), wav(1), "{way}");
        // 写し終えたほうは、隔離に移る。
        assert!(!staging.join(name_of(2)).exists(), "{way}");
    }
}

/// 残すという書き付けを置けなければ、記録を消さずに残す。
#[test]
fn a_file_left_behind_keeps_the_journal_when_the_note_cannot_be_written() {
    let workspace = Workspace::new("no-note");
    let mut app = workspace.app();
    run(&mut app, &import(workspace.at("kick.wav")));
    let staging = workspace.staging();
    std::fs::write(staging.join(name_of(1)), wav(9)).expect("change");
    std::fs::set_permissions(
        &staging,
        std::os::unix::fs::PermissionsExt::from_mode(0o500),
    )
    .expect("read only");
    run(&mut app, &save(Some(workspace.at("song.aoto"))));
    std::fs::set_permissions(
        &staging,
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .expect("writable");
    let journals = tree(&workspace.at("recovery"));
    let mut journals = journals
        .keys()
        .filter(|path| path.extension().is_some_and(|e| e == "journal"));
    assert!(journals.next().is_some());
}

/// 前の起動が残した、別の作業の記録を、いまの起動のフォルダに置く。
fn other_journal(workspace: &Workspace) -> PathBuf {
    let mut old = App::with_recovery(Session::default(), &workspace.at("spare"), |_| {});
    run(&mut old, &import(workspace.at("snare.wav")));
    run(&mut old, &dispatch(Command::TempoSet { bpm: 88.0 }));
    drop(old);
    let found = tree(&workspace.at("spare"));
    let mut journals = found
        .keys()
        .filter(|path| path.extension().is_some_and(|e| e == "journal"));
    let path = journals.next().expect("a journal");
    let to = workspace
        .at("recovery")
        .join(path.file_name().expect("name"));
    std::fs::copy(path, &to).expect("copy");
    to
}

/// 片付けられない曲にして、返したものを持っているあいだ、そのままにする。
type Spoil = fn(&Workspace) -> Option<App>;

const SPOILS: [(&str, Spoil); 3] = [
    ("missing", |workspace| {
        let hat = workspace.at("song.aoto.assets").join(name_of(2));
        std::fs::remove_file(hat).expect("remove");
        None
    }),
    ("elsewhere", |workspace| {
        let elsewhere = workspace.at("other-recovery");
        let mut other = App::with_recovery(Session::default(), &elsewhere, |_| {});
        run(&mut other, &open(workspace.at("song.aoto")));
        Some(other)
    }),
    ("project", |workspace| {
        std::fs::write(workspace.at("song.aoto"), "garbage").expect("break");
        None
    }),
];

/// 起動中のアプリでは、断るのは準備の中。始めるところで断っていたときと、同じ断りになる: 仕事に分けないアプリの答えと比べる。
#[test]
fn a_purge_refused_by_its_job_says_what_a_purge_without_a_job_says() {
    for (name, spoil) in SPOILS {
        let workspace = Workspace::new(&format!("same-words-{name}"));
        let mut app = with_an_unused_kick(&workspace, Dying::healthy());
        let _held = spoil(&workspace);
        let folder = workspace.at("song.aoto.assets");
        let before = tree(&folder);
        let at_once = app.execute(&PURGE).map(drop).expect_err(name);
        let (works, received) = channel();
        let mut app = app.with_worker(works);
        let started = run(&mut app, &PURGE).started;
        assert!(started.is_some(), "{name}");
        let finished = received.try_recv().expect("work").run();
        let ended = app.execute(finished).map(drop).expect_err(name);
        assert_eq!(
            aoto_app::refusal(&ended),
            aoto_app::refusal(&at_once),
            "{name}"
        );
        assert_eq!(
            tree(&folder),
            before,
            "{name}: 断った片付けは、何も置かない"
        );
    }
}

/// 準備で確かめたことは、最後の守りではない: そのあとで片付けられなくなったら、確定が断り、何も動かさない。
#[test]
fn a_purge_that_became_unsafe_after_its_preparation_moves_nothing() {
    for (name, spoil) in SPOILS {
        let workspace = Workspace::new(&format!("late-{name}"));
        let (works, received) = channel();
        let app = with_an_unused_kick(&workspace, Dying::healthy());
        let mut app = app.with_worker(works);
        run(&mut app, &PURGE);
        let finished = received.try_recv().expect("work").run();
        let _held = spoil(&workspace);
        let error = through(&mut app, &received, finished).map(drop);
        let error = error.expect_err(name);
        let aoto_app::Error::Job(cause) = &error else {
            panic!("{name}: {error}");
        };
        assert!(is_not_purged(cause), "{name}: {error}");
        let kick = workspace.at("song.aoto.assets").join(name_of(1));
        assert_eq!(std::fs::read(kick).expect("still there"), wav(1), "{name}");
    }
}

/// 準備のあとで、また使われるようになったものは、隔離しない。
#[test]
fn a_sound_used_again_after_the_preparation_of_a_purge_stays() {
    let workspace = Workspace::new("used-again");
    let app = with_an_unused_kick(&workspace, Dying::healthy());
    let (works, received) = channel();
    let mut app = app.with_worker(works);
    run(&mut app, &PURGE);
    let finished = received.try_recv().expect("work").run();
    let source = aoto_core::AssetSource {
        name: "kick.wav".to_owned(),
        content: Identity::of(&wav(1)),
        channels: 1,
        sample_rate: 48_000,
        frames: 50,
    };
    let source = Box::new(source);
    run(&mut app, &dispatch(Command::AssetAdd { source }));
    let view = through(&mut app, &received, finished).expect("purged");
    assert_eq!(report(&view).unused, []);
    assert_eq!(states(&view), [Present; 2]);
}
