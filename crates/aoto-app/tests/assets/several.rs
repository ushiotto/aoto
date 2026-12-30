//! まとめて取り込む依頼: 1 つずつ取り込んだのと同じ結果が、1 つの編集で入る。入らなければ、何も残らない。
//!
//! どこで止めても・落ちても残らないことは、`jobs.rs` (`Kind::Several`) も見る。

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use aoto_app::{App, Error, SeveralError, Stopped};
use aoto_core::{Command, ParamId, ParamValue, Project};
use aoto_file::{AssetError, FileError};
use aoto_ipc::{ImportTarget, Imported, Request, Spread};
use proptest::prelude::*;

use crate::jobs::{cause, tree, why, Kind, Scene, FOLDER};
use crate::studio::*;

const SCENES: usize = 6;
/// パッドを試す、はじめのノート。
const LOW: u8 = 36;

fn slots(scene: usize) -> Spread {
    Spread::Slots {
        track: 1.into(),
        scene: scene.into(),
    }
}

fn pads(note: u8) -> Spread {
    Spread::Pads {
        track: 2.into(),
        note,
    }
}

fn pad_add(note: u8) -> Command {
    Command::PadAdd {
        track: 2.into(),
        note,
        asset: Some(1.into()),
        low: Some(100),
        high: None,
        name: None,
    }
}

fn clip_set(scene: usize) -> Command {
    Command::ClipSetAudio {
        track: 1.into(),
        scene: scene.into(),
        asset: 1.into(),
        name: None,
    }
}

/// 1 番めがオーディオトラック、2 番めがふつうのトラック、シーンが `scenes` 個。`filled` のシーンと、`taken` のノートは埋まっている。
fn furnish(app: &mut App, scenes: usize, filled: &[usize], taken: &[u8]) {
    let name = || "L".to_owned();
    run(app, &dispatch(Command::AudioTrackAdd { name: name() }));
    run(app, &dispatch(Command::TrackAdd { name: name() }));
    for _ in 0..scenes {
        run(app, &dispatch(Command::SceneAdd { name: name() }));
    }
    for scene in filled {
        run(app, &dispatch(clip_set(*scene)));
    }
    for note in taken {
        run(app, &dispatch(pad_add(*note)));
    }
}

/// 音声ファイルを 1 つ使い、[`furnish`] した曲。
fn studio(filled: &[usize], taken: &[u8]) -> (Workspace, App) {
    studio_of(SCENES, filled, taken)
}

fn studio_of(scenes: usize, filled: &[usize], taken: &[u8]) -> (Workspace, App) {
    let workspace = Workspace::new("several");
    let mut app = workspace.app();
    run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
    run(&mut app, &import(workspace.at("kick.wav")));
    furnish(&mut app, scenes, filled, taken);
    (workspace, app)
}

fn refused(app: &mut App, request: &Request) -> SeveralError {
    match app.execute(request).map(|view| view.sequence) {
        Err(Error::Several(error)) => error,
        other => panic!("{other:?}"),
    }
}

/// `files` を、契約のとおりのところに 1 つずつ取り込んだ結果。入りきらなければ `None`。
fn one_by_one(
    app: &mut App,
    files: &[PathBuf],
    into: Option<Spread>,
    filled: &[usize],
    taken: &[u8],
) -> Option<Vec<Imported>> {
    let spots: Vec<Option<ImportTarget>> = match into {
        None => vec![None; files.len()],
        Some(Spread::Slots { scene, .. }) => (first(scene)..=SCENES)
            .filter(|it| !filled.contains(it))
            .map(|it| {
                Some(ImportTarget::Slot {
                    track: 1.into(),
                    scene: it.into(),
                })
            })
            .collect(),
        Some(Spread::Pads { note, .. }) => (note..=127)
            .filter(|it| !taken.contains(it))
            .map(|note| {
                Some(ImportTarget::NewPad {
                    track: 2.into(),
                    note,
                })
            })
            .collect(),
    };
    let spots = spots.get(..files.len())?;
    let each = files.iter().zip(spots).map(|(file, spot)| {
        let request = spot
            .clone()
            .map_or_else(|| import(file.clone()), |it| import_into(file.clone(), it));
        run(app, &request).imported.expect("an import")
    });
    Some(each.collect())
}

fn first(scene: aoto_core::SceneRef) -> usize {
    match scene {
        aoto_core::Ref::Position(at) => at,
        aoto_core::Ref::Id { .. } => panic!("a position"),
    }
}

fn spread() -> impl Strategy<Value = Option<Spread>> {
    prop_oneof![
        1 => Just(None),
        3 => (1..=SCENES).prop_map(|scene| Some(slots(scene))),
        2 => (LOW..LOW + 6).prop_map(|note| Some(pads(note))),
        1 => (122_u8..=127).prop_map(|note| Some(pads(note))),
    ]
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// まとめて取り込むと、同じ順に 1 つずつ取り込んだのと、ID まで同じ曲になる。Undo 1 回で、すべて戻る。
    /// 1 つずつでは入りきらないなら、断って、何も変えない。
    #[test]
    fn several_files_land_as_they_would_one_by_one(
        into in spread(),
        files in proptest::collection::vec(0_usize..3, 1..6),
        filled in proptest::sample::subsequence((1..=SCENES).collect::<Vec<_>>(), 0..4),
        taken in proptest::sample::subsequence((LOW..LOW + 8).collect::<Vec<_>>(), 0..5),
    ) {
        let (workspace, mut app) = studio(&filled, &taken);
        let (elsewhere, mut single) = studio(&filled, &taken);
        let named = |workspace: &Workspace| -> Vec<PathBuf> {
            let names = ["kick.wav", "hat.wav", "snare.wav"];
            files.iter().map(|it| workspace.at(names[*it])).collect()
        };
        let before = app.view();
        let stored = workspace.wavs(FOLDER);
        let expected = one_by_one(&mut single, &named(&elsewhere), into, &filled, &taken);
        let request = import_several(named(&workspace), into);
        let Some(expected) = expected else {
            let error = refused(&mut app, &request);
            let few = matches!(error, SeveralError::TooFewSlots { .. } | SeveralError::TooFewPads { .. });
            prop_assert!(few, "{}", error);
            prop_assert_eq!(app.view().project, before.project);
            prop_assert_eq!(workspace.wavs(FOLDER), stored);
            return Ok(());
        };
        let view = run(&mut app, &request);
        prop_assert_eq!(view.imported_together.as_ref(), Some(&expected));
        prop_assert_eq!(&view.project, &single.view().project);
        prop_assert_eq!(workspace.wavs(FOLDER), elsewhere.wavs(FOLDER));
        let back = run(&mut app, &dispatch(Command::Undo));
        prop_assert_eq!(back.project, before.project);
    }
}

fn as_note(number: usize) -> u8 {
    u8::try_from(number).expect("a note")
}

/// 画面が落とす前に見せる行き先と、同じ表 (`apps/desktop/src/logic/spread.test.ts` も読む)。
#[test]
fn files_land_where_the_table_shared_with_the_window_says() {
    let table = include_str!("../fixtures/spread.json");
    let table: serde_json::Value = serde_json::from_str(table).expect("the table");
    let numbers = |value: &serde_json::Value| -> Vec<usize> {
        serde_json::from_value(value.clone()).expect("a list of numbers")
    };
    let number = |value: &serde_json::Value| -> usize {
        serde_json::from_value(value.clone()).expect("a number")
    };
    let mut seen = 0;
    for kind in ["slots", "pads"] {
        for case in table[kind].as_array().expect("cases") {
            let from = number(&case["from"]);
            let is_slots = kind == "slots";
            let ((workspace, mut app), into, held) = if is_slots {
                let held = numbers(&case["filled"]);
                let studio = studio_of(number(&case["scenes"]), &held, &[]);
                (studio, slots(from), held)
            } else {
                let held = numbers(&case["taken"]);
                let notes: Vec<u8> = held.iter().map(|it| as_note(*it)).collect();
                (studio(&[], &notes), pads(as_note(from)), held)
            };
            let files = vec![workspace.at("hat.wav"); number(&case["files"])];
            let request = import_several(files, Some(into));
            if case["lands"].is_null() {
                let free = match refused(&mut app, &request) {
                    SeveralError::TooFewSlots { free, .. }
                    | SeveralError::TooFewPads { free, .. } => free,
                    other => panic!("{case}: {other}"),
                };
                assert_eq!(free, number(&case["free"]), "{case}");
            } else {
                let project = run(&mut app, &request).project;
                let mut filled = if is_slots {
                    let clips = project.tracks[0].clips.iter().enumerate();
                    clips
                        .filter(|(_, clip)| clip.is_some())
                        .map(|(index, _)| index + 1)
                        .collect::<Vec<_>>()
                } else {
                    let pads = project.tracks[1].pads.iter();
                    pads.map(|pad| usize::from(pad.note)).collect()
                };
                filled.retain(|it| !held.contains(it));
                filled.sort_unstable();
                assert_eq!(filled, numbers(&case["lands"]), "{case}");
            }
            seen += 1;
        }
    }
    assert!(seen >= 13, "{seen}");
}

/// 取り込めないファイルは、1 つずつ見つけさせずに、すべてを名前で言う。何も写さず、フォルダにも触らない。
#[test]
fn every_file_that_cannot_be_imported_is_named_at_once() {
    let (workspace, mut app) = studio(&[], &[]);
    let (files, before) = (tree(&workspace.dir), app.view());
    let paths = ["hat.wav", "broken.wav", "snare.wav", "gone.wav"].map(|name| workspace.at(name));
    let error = app
        .execute(&import_several(paths.to_vec(), Some(slots(1))))
        .map(|view| view.sequence)
        .expect_err("two of them are no sounds");
    let Error::File(FileError::Asset(AssetError::Several { of: 4, refused })) = cause(&error)
    else {
        panic!("{error}");
    };
    assert_eq!(refused.len(), 2);
    let text = error.to_string();
    assert!(
        text.starts_with("2 of 4 files cannot be imported"),
        "{text}"
    );
    for (name, named) in [
        ("broken.wav", true),
        ("gone.wav", true),
        ("hat.wav", false),
        ("snare.wav", false),
    ] {
        assert_eq!(text.contains(name), named, "{name}: {text}");
    }
    assert_eq!(app.view().project, before.project);
    assert_eq!(app.view().revision, before.revision);
    assert_eq!(tree(&workspace.dir), files);
}

/// 数が合わないものは、ファイルを見る前に断り、いくつ足りないかを言う。
#[test]
fn too_many_files_are_refused_before_any_is_read() {
    let (_workspace, mut app) = studio(&[2], &[]);
    let gone = |count: usize| vec![PathBuf::from("/nowhere/at-all.wav"); count];
    let mut ask = |count, into| refused(&mut app, &import_several(gone(count), into)).to_string();
    assert!(ask(0, None).contains("no file"));
    assert!(ask(65, None).contains("65 files"));
    let few = ask(7, Some(slots(1)));
    assert!(
        few.contains("has 5") && few.contains("2 more scene"),
        "{few}"
    );
    let few = ask(3, Some(pads(126)));
    assert!(few.contains("room for 2"), "{few}");
}

/// 64 個でも 1 つの編集で入り、1 つのトラックのパッドがちょうど埋まる。もう 1 つは入らない。
#[test]
fn a_track_of_pads_is_filled_at_once() {
    let (workspace, mut app) = studio(&[], &[]);
    let hats = |count: usize| vec![workspace.at("hat.wav"); count];
    let before = app.view().project;
    let view = run(&mut app, &import_several(hats(64), Some(pads(20))));
    let notes: Vec<u8> = view.project.tracks[1]
        .pads
        .iter()
        .map(|pad| pad.note)
        .collect();
    assert_eq!(notes, (20..84).collect::<Vec<u8>>());
    // 同じ中身は、いくつ取り込んでも、ファイルは 1 つ。
    assert_eq!(workspace.wavs(FOLDER), 2);
    let full = refused(&mut app, &import_several(hats(1), Some(pads(100))));
    assert!(
        matches!(full, SeveralError::TooFewPads { found: 1, free: 0 }),
        "{full}"
    );
    assert_eq!(run(&mut app, &dispatch(Command::Undo)).project, before);
}

/// 頼めないトラックなら、そのわけを言う (数の話にしない)。
#[test]
fn a_track_that_cannot_take_them_is_refused_by_name() {
    let (workspace, mut app) = studio(&[], &[]);
    let files = || vec![workspace.at("hat.wav")];
    let wrong = [
        Spread::Slots {
            track: 2.into(),
            scene: 1.into(),
        },
        Spread::Slots {
            track: 9.into(),
            scene: 1.into(),
        },
        Spread::Slots {
            track: 1.into(),
            scene: 9.into(),
        },
        Spread::Pads {
            track: 1.into(),
            note: 40,
        },
        Spread::Pads {
            track: 9.into(),
            note: 40,
        },
    ];
    for into in wrong {
        let error = app.execute(&import_several(files(), Some(into)));
        let error = error.map(|view| view.sequence).expect_err("no such place");
        assert!(matches!(error, Error::Command(_)), "{into:?}: {error}");
    }
}

fn scene(into: Spread) -> Scene {
    let mut scene = Scene::new(Kind::Several, 5_000);
    furnish(&mut scene.app, SCENES, &[2], &[LOW + 1]);
    let files = ["snare.wav", "hat.wav"].map(|name| scene.workspace.at(name));
    scene.ask(import_several(files.to_vec(), Some(into)));
    scene
}

type Edit = Box<dyn Fn(&App) -> Command>;

/// 写しているあいだに、どれか 1 つでも入れられなくなったら、何も入れない。
#[test]
fn a_landing_that_is_taken_meanwhile_ends_the_whole_import() {
    let instrument = |app: &App| Command::DeviceSetParam {
        track: 2.into(),
        device: app.view().project.tracks[1]
            .source()
            .expect("one")
            .id
            .into(),
        param: ParamId::Instrument,
        value: ParamValue::Instrument(aoto_core::Instrument::Kick),
    };
    let cases: [(Spread, Edit, Stopped); 6] = [
        (slots(1), Box::new(|_| clip_set(1)), Stopped::SlotLost),
        // 2 番めは埋まっているので、2 つめの行き先は 3 番め。
        (slots(1), Box::new(|_| clip_set(3)), Stopped::SlotLost),
        (pads(LOW), Box::new(|_| pad_add(LOW)), Stopped::PadTaken),
        (pads(LOW), Box::new(|_| pad_add(LOW + 2)), Stopped::PadTaken),
        (pads(LOW), Box::new(instrument), Stopped::SamplerChanged),
        (
            pads(LOW),
            Box::new(|_| Command::TrackRemove { track: 2.into() }),
            Stopped::TrackLost,
        ),
    ];
    for (into, edit, stopped) in cases {
        let mut scene = scene(into);
        let (_, work) = scene.begin();
        let edit = edit(&scene.app);
        let edited = run(&mut scene.app, &dispatch(edit.clone())).project;
        let stored = scene.workspace.wavs(FOLDER);
        assert_eq!(
            why(scene.app.execute(work.run())),
            stopped,
            "{into:?} {edit:?}"
        );
        assert_eq!(scene.app.view().project, edited);
        assert_eq!(scene.workspace.wavs(FOLDER), stored);
    }
}

/// 行き先でないところの編集では、やめない。トラックの番号が変わっても、頼んだトラックに入る。
#[test]
fn an_import_goes_on_through_edits_elsewhere() {
    for into in [slots(1), pads(LOW)] {
        let mut scene = scene(into);
        let (_, work) = scene.begin();
        run(&mut scene.app, &dispatch(clip_set(4)));
        run(&mut scene.app, &dispatch(pad_add(LOW + 5)));
        run(
            &mut scene.app,
            &dispatch(Command::TrackAdd {
                name: "Z".to_owned(),
            }),
        );
        let last = scene.project().tracks.len();
        run(
            &mut scene.app,
            &dispatch(Command::TrackMove {
                track: last.into(),
                position: 1,
            }),
        );
        let view = scene.app.execute(work.run()).expect("it lands");
        let landed = view.imported_together.expect("an import");
        let spots: Vec<_> = landed.iter().map(|it| spot(&view.project, it)).collect();
        let expected = match into {
            Spread::Slots { .. } => [(1, 1), (1, 3)],
            Spread::Pads { .. } => [(2, usize::from(LOW)), (2, usize::from(LOW) + 2)],
        };
        assert_eq!(spots, expected);
    }
}

/// 入ったトラック (0 始まり) と、シーンの番号かノート。
fn spot(project: &Project, landed: &Imported) -> (usize, usize) {
    let track = project
        .tracks
        .iter()
        .position(|it| Some(it.id) == landed.track);
    let track = track.expect("the track");
    let own = &project.tracks[track];
    let scene = project
        .scenes
        .iter()
        .position(|it| Some(it.id) == landed.scene);
    let Some(scene) = scene else {
        let pad = own
            .pads
            .iter()
            .find(|it| Some(it.id) == landed.pad)
            .expect("the pad");
        assert_eq!(pad.sample, Some(landed.asset));
        return (track, usize::from(pad.note));
    };
    assert!(own.clips[scene].is_some());
    (track, scene + 1)
}

/// 配れる ID が足りなければ、音声ファイルを置く前に断る。ちょうど足りれば、入る。
#[test]
fn several_files_without_enough_ids_leave_no_file() {
    for (into, needed) in [(None, 2), (Some(slots(1)), 4), (Some(pads(LOW)), 4)] {
        for (room, lands) in [(needed, true), (needed - 1, false)] {
            let (workspace, mut app) = studio(&[], &[]);
            run(&mut app, &save(None));
            let song = workspace.at("songs/one.aoto");
            let text = std::fs::read_to_string(&song).expect("read");
            let mut file: serde_json::Value = serde_json::from_str(&text).expect("json");
            file["payload"]["next_id"] = (aoto_core::MAX_COUNTER + 1 - room).into();
            std::fs::write(&song, file.to_string()).expect("write");
            run(&mut app, &open(song));
            let files = ["hat.wav", "snare.wav"].map(|name| workspace.at(name));
            let landed = app.execute(&import_several(files.to_vec(), into));
            assert_eq!(landed.is_ok(), lands, "{into:?} {room}");
            assert_eq!(workspace.wavs(FOLDER), if lands { 3 } else { 1 });
        }
    }
}

/// ディスクが、どの操作で 1 度失敗しても、すべて入るか、何も変わらないか。先に名前の付いた音声ファイルも残らない。
#[test]
fn a_failing_disk_leaves_all_of_them_or_none() {
    let (mut at, mut refused) = (0, 0);
    loop {
        let workspace = Workspace::new("several");
        let files = Dying {
            heals: true,
            ..Dying::healthy()
        };
        let mut app = workspace.app_on(files.clone());
        run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
        run(&mut app, &import(workspace.at("kick.wav")));
        furnish(&mut app, SCENES, &[], &[]);
        let before = app.view();
        let paths = ["hat.wav", "kick.wav", "snare.wav"].map(|name| workspace.at(name));
        let request = import_several(paths.to_vec(), Some(slots(1)));
        files.left.store(at, Ordering::SeqCst);
        let done = app.execute(&request).is_ok();
        let untouched = files.left.swap(usize::MAX, Ordering::SeqCst) < usize::MAX / 2;
        if !done {
            refused += 1;
            assert_eq!(app.view().project, before.project, "{at}");
            assert_eq!(app.view().revision, before.revision, "{at}");
            assert_eq!(workspace.wavs(FOLDER), 1, "{at}");
            // 同じ依頼が、そのまま通る。
            run(&mut app, &request);
        }
        assert_eq!(app.view().project.assets.len(), 4, "{at}");
        assert_eq!(workspace.wavs(FOLDER), 3, "{at}");
        if untouched {
            break;
        }
        at += 1;
    }
    assert!(refused > 4, "失敗するところがありません");
}
