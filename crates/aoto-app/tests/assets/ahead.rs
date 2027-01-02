//! 開く・取り戻すファイルは、錠を取る前に読む。読んでいるあいだに文書が変わっていたら、替えない。

use aoto_app::{Ahead, App, Error, Fetched, Order};
use aoto_core::Command;
use aoto_ipc::{AssetStatus, Expected, FailureKind, Request, View};
use proptest::prelude::*;

use crate::studio::*;
use crate::touches::{export, midi_export};

/// 読んでおく。
fn fetch(app: &App, request: &Request) -> Fetched {
    app.ahead(request).map(Ahead::read).expect("read")
}

/// 読んでおいたものを添えて、実行する。
fn land(app: &mut App, request: &Request, fetched: Fetched) -> Result<View, Error> {
    app.execute(Order::with(request, Some(fetched)))
}

fn tempo(bpm: f64) -> Request {
    dispatch(Command::TempoSet { bpm })
}

/// `songs/<name>` に、テンポだけの違う曲を保存する。
fn write_song(workspace: &Workspace, name: &str, bpm: f64) -> std::path::PathBuf {
    let path = workspace.at(&format!("songs/{name}"));
    let mut app = App::new(aoto_core::Session::default(), |_| {});
    run(&mut app, &tempo(bpm));
    run(&mut app, &save(Some(path.clone())));
    path
}

/// 編集が失われないことを、断りの言葉も言う。もう 1 度頼めば、開く。
#[test]
fn an_edit_made_while_a_project_is_read_is_kept_and_opening_again_works() {
    let workspace = Workspace::new("ahead-edit");
    let request = open(write_song(&workspace, "a.aoto", 90.0));
    let mut app = workspace.app();
    let fetched = fetch(&app, &request);
    let before = run(&mut app, &tempo(99.0));
    let error = land(&mut app, &request, fetched).expect_err("overtaken");
    assert!(error.to_string().contains("nothing was lost"), "{error}");
    let refusal = aoto_app::refusal(&error);
    assert_eq!(refusal.kind, FailureKind::Rejected);
    assert_eq!(
        refusal.app.as_deref(),
        Some(&aoto_ipc::AppReason::Overtaken)
    );
    assert_eq!(run(&mut app, &Request::Show), before);
    let opened = run(&mut app, &request);
    assert!((opened.project.tempo_at_start() - 90.0).abs() < f64::EPSILON);
}

/// 開いているファイルを開き直すあいだに保存したら、読めたものは古い。替えない。
#[test]
fn a_save_made_while_the_same_file_is_read_is_not_undone_by_the_older_content() {
    let workspace = Workspace::new("ahead-save");
    let request = open(write_song(&workspace, "a.aoto", 90.0));
    let mut app = workspace.app();
    run(&mut app, &request);
    run(&mut app, &tempo(99.0));
    let fetched = fetch(&app, &request);
    let saved = run(&mut app, &save(None));
    let late = land(&mut app, &request, fetched);
    assert!(matches!(late, Err(Error::Overtaken)));
    assert_eq!(run(&mut app, &Request::Show), saved);
}

/// 続けて 2 つ開いて、先のものがあとから読めても、あとに開いたものが残る。
#[test]
fn the_older_of_two_opens_does_not_replace_the_newer_one() {
    let workspace = Workspace::new("ahead-two");
    let [older, newer] = [("a.aoto", 90.0), ("b.aoto", 80.0)]
        .map(|(name, bpm)| open(write_song(&workspace, name, bpm)));
    let mut app = workspace.app();
    let slow = fetch(&app, &older);
    let fast = fetch(&app, &newer);
    let shown = land(&mut app, &newer, fast).expect("opened");
    let late = land(&mut app, &older, slow);
    assert!(matches!(late, Err(Error::Overtaken)));
    assert_eq!(run(&mut app, &Request::Show), shown);
}

/// 見ていた文書がもう違う依頼は、読みもしない。前と同じ理由で断る。
#[test]
fn a_stale_open_is_refused_before_anything_is_read() {
    let workspace = Workspace::new("ahead-stale");
    let path = write_song(&workspace, "a.aoto", 90.0);
    let mut app = workspace.app();
    let revision = Some(app.document().session().revision());
    run(&mut app, &tempo(99.0));
    let document = Some(app.document().id());
    let expected = Expected { document, revision };
    let request = Request::Open { path, expected };
    assert!(app.ahead(&request).is_none());
    assert!(app.execute(&request).expect_err("stale").is_stale());
}

/// 取り戻すのも、同じ。断っても、前の起動の作業は残る。
#[test]
fn an_edit_made_while_previous_work_is_read_is_kept() {
    let workspace = Workspace::new("ahead-recover");
    let path = write_song(&workspace, "a.aoto", 90.0);
    let mut crashed = workspace.app();
    run(&mut crashed, &open(path));
    run(&mut crashed, &tempo(70.0));
    crashed.flush();
    drop(crashed);
    let mut app = workspace.app();
    let journal = app.view().recovery[0].journal;
    let request = Request::Recover {
        journal,
        force: false,
        expected: ANY,
    };
    let fetched = fetch(&app, &request);
    let edited = run(&mut app, &tempo(99.0));
    let late = land(&mut app, &request, fetched);
    assert!(matches!(late, Err(Error::Overtaken)));
    assert_eq!(run(&mut app, &Request::Show), edited);
    let back = run(&mut app, &request);
    assert!((back.project.tempo_at_start() - 70.0).abs() < f64::EPSILON);
}

/// 書き出す先と保存先は、依頼を受ける前に見たときのもの。そのあいだに編集しても断らず、書くのは、受けたときの曲。
#[test]
fn an_edit_made_while_the_target_is_looked_at_is_written_too() {
    let workspace = Workspace::new("ahead-target");
    let mut app = workspace.app();
    let target = workspace.at("songs/new.aoto");
    let request = save(Some(target.clone()));
    let fetched = fetch(&app, &request);
    run(&mut app, &tempo(99.0));
    land(&mut app, &request, fetched).expect("saved");
    let mut reader = App::new(aoto_core::Session::default(), |_| {});
    let stored = run(&mut reader, &open(target));
    assert!((stored.project.tempo_at_start() - 99.0).abs() < f64::EPSILON);
}

/// 保存先に、見たあとで置かれたファイルは、置き換えない。写す音があっても、なくても。
#[test]
fn a_file_placed_after_the_target_was_looked_at_is_not_replaced_by_a_save() {
    for with_sound in [false, true] {
        let workspace = Workspace::new("ahead-placed");
        let mut app = workspace.app();
        run(&mut app, &save(Some(workspace.at("songs/own.aoto"))));
        if with_sound {
            let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
            std::fs::write(workspace.at("kick.wav"), sound).expect("a sound");
            run(&mut app, &import(workspace.at("kick.wav")));
        }
        let target = workspace.at("songs/new.aoto");
        let request = save(Some(target.clone()));
        let fetched = fetch(&app, &request);
        std::fs::write(&target, "somebody's").expect("placed");
        land(&mut app, &request, fetched).expect_err("taken");
        assert_eq!(std::fs::read(&target).expect("kept"), b"somebody's");
    }
}

/// 見ているあいだに、いまの文書がはじめて保存されて、音のフォルダが移っても、音は新しい場所から写す。
#[test]
fn sounds_are_copied_from_where_they_are_when_the_save_begins() {
    let workspace = Workspace::new("ahead-moved");
    let mut app = workspace.app();
    for (name, level) in [("kick.wav", 1), ("snare.wav", 2)] {
        let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[level; 100]);
        std::fs::write(workspace.at(name), sound).expect("a sound");
    }
    run(&mut app, &import(workspace.at("kick.wav")));
    let request = save(Some(workspace.at("songs/two.aoto")));
    let fetched = fetch(&app, &request);
    run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
    // 前のフォルダには、ない音。
    run(&mut app, &import(workspace.at("snare.wav")));
    let view = land(&mut app, &request, fetched).expect("saved");
    assert_eq!(states(&view), [AssetStatus::Ok; 2]);
    assert!(view.left_behind.is_none());
}

/// 保存先が答えなければ、始めずに断り、何も変えない。いまのフォルダだけが答えないなら、そこは見えないものとして、保存先に書く:
/// 答えないドライブから逃げる保存は、そのドライブを待たない。
#[test]
fn a_silent_place_is_refused_and_a_silent_folder_of_sounds_does_not_hold_up_a_save() {
    for with_sound in [false, true] {
        let workspace = Workspace::new("ahead-silent");
        let mut app = workspace.app();
        run(&mut app, &save(Some(workspace.at("songs/own.aoto"))));
        if with_sound {
            let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
            std::fs::write(workspace.at("kick.wav"), sound).expect("a sound");
            run(&mut app, &import(workspace.at("kick.wav")));
        }
        let before = run(&mut app, &tempo(99.0));
        let target = workspace.at("songs/new.aoto");
        let request = save(Some(target.clone()));
        // `answers` 回めまでは答えるディスク。返すのは、見られた回数も。
        let look = |app: &App, answers: usize| {
            let looks = std::cell::Cell::new(0);
            let ahead = app.ahead(&request).expect("something to look at");
            let fetched = ahead.read_by(|look| {
                looks.set(looks.get() + 1);
                let answered = looks.get() <= answers;
                if answered {
                    look.run();
                }
                answered
            });
            (fetched, looks.get())
        };

        let (fetched, looks) = look(&app, 0);
        assert_eq!(looks, 1, "保存先が答えなければ、ほかは待たない");
        let refused = land(&mut app, &request, fetched).expect_err("silent");
        assert!(
            matches!(&refused, Error::PlaceNotAnswering { path } if *path == target),
            "{refused}"
        );
        assert_eq!(aoto_app::refusal(&refused).kind, FailureKind::Rejected);
        assert_eq!(run(&mut app, &Request::Show), before);
        assert!(!target.exists());

        let (fetched, _) = look(&app, 1);
        let view = land(&mut app, &request, fetched).expect("saved");
        assert!(!view.dirty && view.path.as_ref() == Some(&target.to_string_lossy().into_owned()));
        let missing = vec![AssetStatus::Missing; usize::from(with_sound)];
        assert_eq!(states(&view), missing);
        // 写せなかった音の数と、残っているところを言い、ドライブが戻れば、そこから集められる。
        let Some(left) = view.left_behind else {
            assert!(!with_sound);
            continue;
        };
        assert_eq!(left.files.len(), 1);
        assert_eq!(
            left.from,
            workspace.at("songs/own.aoto.assets").to_string_lossy()
        );
        let collect = Request::AssetCollect {
            folder: left.from.into(),
            expected: Expected::NOTHING,
        };
        let view = run(&mut app, &collect);
        assert_eq!(states(&view), [AssetStatus::Ok]);
        assert!(view.left_behind.is_none());
    }
}

/// まだ保存していなかった文書の音のフォルダが答えなかったときも、残した音は、次の起動が片付けない: あとから集められる。錠の中で書いても、
/// 外で書いても、同じ。
#[test]
fn sounds_left_by_the_first_save_survive_the_next_start() {
    for apart in [false, true] {
        let workspace = Workspace::new("ahead-left");
        let mut app = workspace.app();
        let (sender, stores) = std::sync::mpsc::channel();
        if apart {
            app = app.with_storer(sender);
        }
        let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
        std::fs::write(workspace.at("kick.wav"), sound).expect("a sound");
        run(&mut app, &import(workspace.at("kick.wav")));
        let target = workspace.at("songs/new.aoto");
        let request = save(Some(target.clone()));
        let looks = std::cell::Cell::new(0);
        let fetched = app.ahead(&request).expect("a look").read_by(|look| {
            looks.set(looks.get() + 1);
            if looks.get() == 1 {
                look.run();
            }
            looks.get() == 1
        });
        let mut view = land(&mut app, &request, fetched).expect("saved");
        if apart {
            let written = stores.recv().expect("a save").run();
            view = app.execute(written).expect("saved");
        }
        let left = view.left_behind.expect("left");
        drop(app);

        let mut app = workspace.app();
        // 隔離もしない: 隔離したものは、期限が来ると消える。
        let kept = workspace.staging();
        assert_eq!(workspace.wavs(&kept.to_string_lossy()), 1, "{apart}");
        run(&mut app, &open(target));
        let collect = Request::AssetCollect {
            folder: left.from.into(),
            expected: Expected::NOTHING,
        };
        let view = run(&mut app, &collect);
        assert_eq!(states(&view), [AssetStatus::Ok], "{apart}");
    }
}

/// 書き出せるもの: 音の 1 つあるクリップ。
fn one_note(app: &mut App) {
    for command in [
        Command::TrackAdd { name: "T".into() },
        Command::SceneAdd { name: "S".into() },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "C".into(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        },
    ] {
        run(app, &dispatch(command));
    }
}

/// 書き出しも、同じ。見たのは頼んだときで、仕事が書き始めるときではない。
#[test]
fn a_file_placed_after_the_target_was_looked_at_is_not_replaced_by_an_export() {
    let workspace = Workspace::new("ahead-export");
    let mut app = workspace.app();
    one_note(&mut app);
    for (name, request) in [
        ("mix.wav", {
            let order = export(workspace.at("mix.wav"));
            Request::Export { order }
        }),
        ("song.mid", midi_export(&workspace)),
    ] {
        let fetched = fetch(&app, &request);
        let target = workspace.at(name);
        std::fs::write(&target, "somebody's").expect("placed");
        land(&mut app, &request, fetched).expect_err(name);
        assert_eq!(std::fs::read(&target).expect("kept"), b"somebody's");
    }
}

/// アプリ本体は、見ておいたものがなければ、錠の中で見ずに断る。見てから頼めば通る。答えを待たせてよい依頼は、その場で見る。
#[test]
fn the_app_refuses_a_target_that_nobody_looked_at_instead_of_looking_under_its_lock() {
    let workspace = Workspace::new("ahead-unseen");
    let mut app = workspace.app();
    one_note(&mut app);
    let order = export(workspace.at("mix.wav"));
    for (name, request) in [
        ("mix.wav", Request::Export { order }),
        ("song.mid", midi_export(&workspace)),
        ("song.aoto", save(Some(workspace.at("song.aoto")))),
    ] {
        let before = app.view().document;
        let unseen = app.execute_apart(&request).wait();
        assert!(
            matches!(unseen, Err(Error::Overtaken)),
            "{name}: {unseen:?}"
        );
        assert!(!workspace.at(name).exists(), "{name}");
        assert_eq!(app.view().document, before, "{name}");

        let fetched = fetch(&app, &request);
        let seen = app.execute_apart(Order::with(&request, Some(fetched)));
        seen.wait().expect(name);
        assert!(workspace.at(name).exists(), "{name}");

        std::fs::remove_file(workspace.at(name)).expect("removed");
        run(&mut app, &request);
        assert!(workspace.at(name).exists(), "{name}");
    }
}

/// 読んでいるものがいくつあって、どの順に届いても、起きること 1 つ。
#[derive(Debug, Clone)]
enum Step {
    /// 2 つの曲のどちらかを、読みはじめる。
    Read(bool),
    /// 読めたもののうち、`usize` 番めを当てる。
    Land(usize),
    Edit(u8),
    Undo,
    Play,
    Stop,
    Save,
    New,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => any::<bool>().prop_map(Step::Read),
        3 => (0..4_usize).prop_map(Step::Land),
        2 => (60..180_u8).prop_map(Step::Edit),
        1 => Just(Step::Undo),
        1 => Just(Step::Play),
        1 => Just(Step::Stop),
        1 => Just(Step::Save),
        1 => Just(Step::New),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// 替わるのは、読みはじめてから編集も取り替えもなかったときだけ。替えなければ、何も変わらない。
    #[test]
    fn a_project_is_replaced_only_when_nothing_changed_while_the_other_was_read(
        steps in prop::collection::vec(step(), 1..24),
    ) {
        let workspace = Workspace::new("ahead-any");
        let songs = [("a.aoto", 90.0), ("b.aoto", 80.0)]
            .map(|(name, bpm)| open(write_song(&workspace, name, bpm)));
        // いまファイルにあるテンポ。開いて、変えて、保存すれば、変わる。
        let stored = |request: &Request| {
            let mut reader = App::new(aoto_core::Session::default(), |_| {});
            run(&mut reader, request).project.tempo_at_start()
        };
        let mut app = workspace.app();
        run(&mut app, &save(Some(workspace.at("songs/own.aoto"))));
        // 編集か取り替えのたびに進む。
        let mut turn = 0;
        let mut waiting = Vec::new();
        for step in steps {
            match step {
                Step::Read(which) => {
                    let request = &songs[usize::from(which)];
                    waiting.push((turn, request, stored(request), fetch(&app, request)));
                }
                Step::Land(at) if at < waiting.len() => {
                    let (since, request, bpm, fetched) = waiting.remove(at);
                    let before = run(&mut app, &Request::Show);
                    let answer = land(&mut app, request, fetched);
                    if since == turn {
                        let tempo = answer.expect("opened").project.tempo_at_start();
                        prop_assert!((tempo - bpm).abs() < f64::EPSILON);
                        turn += 1;
                    } else {
                        prop_assert!(matches!(answer, Err(Error::Overtaken)));
                        prop_assert_eq!(run(&mut app, &Request::Show), before);
                    }
                }
                Step::Land(_) => {}
                Step::Edit(bpm) => {
                    let before = app.document().session().revision();
                    run(&mut app, &tempo(f64::from(bpm)));
                    turn += usize::from(app.document().session().revision() != before);
                }
                Step::Undo => turn += usize::from(app.execute(&dispatch(Command::Undo)).is_ok()),
                Step::Play => drop(run(&mut app, &dispatch(Command::TransportStart))),
                Step::Stop => drop(run(&mut app, &dispatch(Command::TransportStop))),
                // 中身も場所も同じ保存は、何も変えない。
                Step::Save => {
                    let path = app.document().path().map(ToOwned::to_owned);
                    let on_disk = || path.as_deref().and_then(|path| std::fs::read(path).ok());
                    let before = on_disk();
                    if path.is_some() {
                        run(&mut app, &save(None));
                        turn += usize::from(on_disk() != before);
                    }
                }
                Step::New => {
                    run(&mut app, &Request::New { expected: ANY });
                    turn += 1;
                }
            }
        }
    }
}

/// 保存を書いているあいだに片付けても、その保存がこれから指す音は、隔離されない: 取り消して、やり直せなくして、もう誰も使っていないように見えても。
/// その文書を捨てて、同じファイルをリンクから開き直しても (音のフォルダは、リンクの先のもの)。
/// `tests/saving.rs` の性質テストも片付けるが、この順 (保存・取り消し・別の編集・片付け) は、めったに出ない: 代わりにならない。
#[test]
fn a_purge_during_a_save_keeps_the_sounds_that_the_save_will_point_to() {
    for (elsewhere, reopened) in [(false, false), (true, false), (false, true)] {
        let workspace = Workspace::new("ahead-purge");
        let (sender, stores) = std::sync::mpsc::channel();
        let mut app = workspace.app().with_storer(sender);
        let own = workspace.at("songs/own.aoto");
        let store = |app: &mut App, path: Option<std::path::PathBuf>| {
            run(app, &save(path));
            stores.recv().expect("a save")
        };
        let first = store(&mut app, Some(own.clone())).run();
        app.execute(first).expect("saved");
        let sound = aoto_cases::wav(aoto_cases::Shape::MONO, &[1; 100]);
        std::fs::write(workspace.at("kick.wav"), sound).expect("a sound");
        run(&mut app, &import(workspace.at("kick.wav")));

        let waiting = store(&mut app, None);
        run(&mut app, &dispatch(Command::Undo));
        run(&mut app, &tempo(99.0));
        if elsewhere {
            // 代わられた保存も、書くかもしれない。
            let other = store(&mut app, Some(workspace.at("songs/other.aoto"))).run();
            app.execute(other).expect("saved");
        }
        if reopened {
            let link = workspace.at("link.aoto");
            std::os::unix::fs::symlink(&own, &link).expect("a link");
            run(&mut app, &open(link));
        }
        let purge = Request::AssetPurge {
            expected: Expected::NOTHING,
        };
        let purged = app.execute(&purge);
        let written = waiting.run();
        let landed = app.execute(written).is_ok();
        assert_ne!(landed, elsewhere);
        let mut reader = App::new(aoto_core::Session::default(), |_| {});
        let states = states(&run(&mut reader, &open(own)));
        let wanted: &[AssetStatus] = if landed { &[AssetStatus::Ok] } else { &[] };
        assert_eq!(states, wanted, "{elsewhere} {reopened} {purged:?}");
    }
}
