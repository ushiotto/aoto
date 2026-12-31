//! 取り込んだ音の行き先 (サンプラー、新しいオーディオトラック、スロット)。どれも 1 つの編集で入り、入らなければ、何も残らない。
//!
//! スロットだけのことは `jobs.rs`。

use std::sync::atomic::Ordering;

use aoto_app::{App, Error, Stopped};
use aoto_core::{
    AssetSlot, ClipContent, Command, Instrument, ParamId, ParamValue, Project, Ref, TrackRole,
    MAX_TRACKS,
};
use aoto_ipc::{ImportTarget, JobState, Request, SliceBy};

use crate::jobs::{tree, why, Kind, Scene, FOLDER};
use crate::studio::*;

const SLOT: ImportTarget = ImportTarget::Slot {
    track: aoto_core::Ref::Position(1),
    scene: aoto_core::Ref::Position(2),
};
const SAMPLER: ImportTarget = ImportTarget::Sampler {
    track: aoto_core::Ref::Position(2),
};
const TABLE: ImportTarget = ImportTarget::Table {
    track: aoto_core::Ref::Position(2),
};
const NEW_TRACK: ImportTarget = ImportTarget::NewAudioTrack {
    scene: aoto_core::Ref::Position(2),
};
/// 3 番めのトラックの 1 枚め (前の音が選んである)。
const PAD: ImportTarget = ImportTarget::Pad {
    track: Ref::Position(3),
    pad: Ref::Position(1),
};
/// 2 番めのトラックは、まだドラムではない。
const NEW_PAD: ImportTarget = ImportTarget::NewPad {
    track: Ref::Position(2),
    note: 40,
};

/// 音の途中の 1 か所で切る (2 枚)。
fn sliced(scene: usize) -> ImportTarget {
    ImportTarget::Sliced {
        scene: scene.into(),
        by: SliceBy::At { frames: vec![25] },
    }
}

fn targets() -> [ImportTarget; 7] {
    [SLOT, SAMPLER, TABLE, NEW_TRACK, PAD, NEW_PAD, sliced(2)]
}

fn pad_add(track: usize, note: u8) -> Command {
    Command::PadAdd {
        track: track.into(),
        note,
        asset: Some(1.into()),
        low: None,
        high: None,
        name: None,
    }
}

/// 1 番めがオーディオトラック、2 番めが、音を作り込んで前の音も選んであるサンプラーでないトラック、3 番めが、パッドが 2 枚のドラム、シーンが 2 つの曲。
fn furnish(app: &mut App) {
    let name = || "L".to_owned();
    for command in [
        Command::AudioTrackAdd { name: name() },
        Command::TrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::TrackSetSample {
            track: 2.into(),
            asset: 1.into(),
        },
        Command::TrackAdd { name: name() },
        pad_add(3, 36),
        pad_add(3, 38),
    ] {
        run(app, &dispatch(command));
    }
    let source = app.view().project.tracks[1]
        .source()
        .expect("an instrument")
        .id;
    for (param, value) in [
        (ParamId::SmpStart, ParamValue::Number(0.125)),
        (
            ParamId::Instrument,
            ParamValue::Instrument(Instrument::Kick),
        ),
        (ParamId::SmpDecayMs, ParamValue::Number(321.0)),
    ] {
        run(
            app,
            &dispatch(Command::DeviceSetParam {
                track: 2.into(),
                device: source.into(),
                param,
                value,
            }),
        );
    }
}

fn scene(target: &ImportTarget) -> Scene {
    let mut scene = Scene::new(Kind::Import, 4_096);
    furnish(&mut scene.app);
    let path = scene.workspace.at("snare.wav");
    scene.ask(import_into(path, target.clone()));
    scene
}

/// `target` に入ったあとの `project` が、頼んだとおりか。
fn landed(target: &ImportTarget, before: &Project, project: &Project) {
    let asset = project.assets.last().expect("an asset");
    assert_eq!(project.assets.len(), before.assets.len() + 1);
    assert_eq!(asset.source.name, "snare.wav");
    let (track, old) = match target {
        ImportTarget::Sampler { .. } => {
            let own = project.tracks[1].source().expect("the instrument");
            let old = before.tracks[1].source().expect("the instrument");
            assert_eq!(own.id, old.id, "同じデバイスのまま");
            assert_eq!(own.settings.asset(AssetSlot::Sample), Some(asset.id));
            assert_eq!(project.tracks[1].instrument(), Instrument::Sampler);
            assert_eq!(project.tracks.len(), before.tracks.len());
            return;
        }
        ImportTarget::Table { .. } => {
            let own = project.tracks[1].source().expect("the instrument");
            let old = before.tracks[1].source().expect("the instrument");
            assert_eq!(own.id, old.id, "同じデバイスのまま");
            assert_eq!(own.settings.asset(AssetSlot::Table), Some(asset.id));
            assert_eq!(project.tracks[1].instrument(), Instrument::Wavetable);
            assert_eq!(
                own.settings.asset(AssetSlot::Sample),
                old.settings.asset(AssetSlot::Sample),
                "サンプラーの音は、覚えたまま"
            );
            return;
        }
        ImportTarget::Pad { .. } => {
            let mut expected = before.tracks.clone();
            expected[2].pads[0].sample = Some(asset.id);
            assert_eq!(project.tracks, expected, "音のほかは、どれも同じ");
            return;
        }
        ImportTarget::NewPad { note, .. } => {
            let own = &project.tracks[1];
            assert_eq!(own.instrument(), Instrument::Drums);
            let [pad] = own.pads.as_slice() else {
                panic!("{:?}", own.pads);
            };
            assert_eq!((pad.note, pad.low, pad.high), (*note, 1, 127));
            assert_eq!(
                (pad.name.as_str(), pad.sample),
                ("snare.wav", Some(asset.id))
            );
            assert_eq!(project.tracks[2], before.tracks[2]);
            return;
        }
        ImportTarget::Sliced { .. } => {
            let track = project.tracks.last().expect("a track");
            assert_eq!(track.name, "snare (sliced)");
            assert_eq!(project.tracks[..before.tracks.len()], before.tracks);
            assert_eq!(project.tracks.len(), before.tracks.len() + 1);
            let pads = track.pads.iter();
            let pads: Vec<_> = pads.map(|pad| (pad.note, pad.sample)).collect();
            assert_eq!(pads, [(36, Some(asset.id)), (37, Some(asset.id))]);
            let [None, Some(clip)] = track.clips.as_slice() else {
                panic!("{:?}", track.clips);
            };
            assert_eq!(clip.name, "snare.wav");
            return;
        }
        ImportTarget::Slot { .. } => (&project.tracks[0], before.tracks.len()),
        ImportTarget::NewAudioTrack { .. } => {
            let track = project.tracks.last().expect("a track");
            assert_eq!(
                (track.name.as_str(), track.role),
                ("snare", TrackRole::Audio)
            );
            assert_eq!(project.tracks[..before.tracks.len()], before.tracks);
            (track, before.tracks.len() + 1)
        }
    };
    assert_eq!(project.tracks.len(), old);
    let [None, Some(clip)] = track.clips.as_slice() else {
        panic!("{:?}", track.clips);
    };
    assert_eq!(clip.name, "snare.wav");
    let content = &clip.content;
    assert!(matches!(content, ClipContent::Audio(audio) if audio.asset == asset.id));
}

/// どの行き先も、Undo 1 回で、音源の種類・値・前の音まで元に戻り、Redo で、同じ ID で入る。
#[test]
fn every_target_is_filled_as_one_edit() {
    for target in &targets() {
        let mut stage = scene(target);
        let before = stage.app.view();
        let (job, work) = stage.begin();
        assert_eq!(stage.app.view().project, before.project, "始めただけ");
        let view = stage.app.execute(work.run()).expect("landed");
        landed(target, &before.project, &view.project);
        // 入れたところは、あとの編集で似たものが増えても、入れたときのまま。
        let project = &view.project;
        let (track, scene) = match target {
            ImportTarget::Slot { .. } => (&project.tracks[0], Some(project.scenes[1].id)),
            ImportTarget::Sampler { .. }
            | ImportTarget::Table { .. }
            | ImportTarget::NewPad { .. } => (&project.tracks[1], None),
            ImportTarget::Pad { .. } => (&project.tracks[2], None),
            ImportTarget::NewAudioTrack { .. } | ImportTarget::Sliced { .. } => (
                project.tracks.last().expect("it"),
                Some(project.scenes[1].id),
            ),
        };
        let imported = aoto_ipc::Imported {
            asset: project.assets.last().expect("an asset").id,
            track: Some(track.id),
            scene,
            pad: matches!(
                target,
                ImportTarget::Pad { .. } | ImportTarget::NewPad { .. }
            )
            .then(|| track.pads[0].id),
            slices: matches!(target, ImportTarget::Sliced { .. }).then_some(2),
        };
        assert_eq!(view.imported, Some(imported), "{target:?}");
        let another = Command::AudioTrackAdd { name: "L".into() };
        let later = run(&mut stage.app, &dispatch(another));
        assert_eq!(later.imported, None, "ほかの依頼への答えには、ない");
        let asked = run(&mut stage.app, &Request::JobStatus { job });
        assert_eq!(asked.imported, Some(imported), "{target:?}");
        run(&mut stage.app, &dispatch(Command::Undo));
        assert_eq!(view.revision.get(), before.revision.get() + 1);
        let undone = run(&mut stage.app, &dispatch(Command::Undo));
        assert_eq!(undone.project, before.project, "{target:?}");
        let redone = run(&mut stage.app, &dispatch(Command::Redo));
        assert_eq!(redone.project, view.project, "{target:?}");
    }
}

/// もうサンプラーのトラックに入れると、前の音だけが替わり、作り込んだ値は残る。
#[test]
fn a_sampler_keeps_its_values_and_gets_its_former_sound_back() {
    let mut scene = scene(&SAMPLER);
    let sampler = Command::TrackSetSample {
        track: 2.into(),
        asset: 2.into(),
    };
    run(&mut scene.app, &dispatch(sampler));
    let before = scene.project();
    let (_, work) = scene.begin();
    let view = scene.app.execute(work.run()).expect("landed");
    let own = view.project.tracks[1].source().expect("it");
    let old = before.tracks[1].source().expect("it");
    assert_ne!(
        own.settings.asset(AssetSlot::Sample),
        old.settings.asset(AssetSlot::Sample)
    );
    // 音のほかは、どの値も同じ。
    let back = Command::TrackSetSample {
        track: 2.into(),
        asset: 2.into(),
    };
    let with_old_sound = run(&mut scene.app, &dispatch(back));
    let own = with_old_sound.project.tracks[1].source().expect("it");
    assert_eq!(own, old);
    run(&mut scene.app, &dispatch(Command::Undo));
    let undone = run(&mut scene.app, &dispatch(Command::Undo));
    assert_eq!(*undone.project, before);
}

/// 入れられない行き先は、ファイルを読む前に断る。
#[test]
fn a_target_that_cannot_take_the_sound_reads_nothing() {
    let mut scene = scene(&NEW_TRACK);
    for command in [
        Command::ReturnAdd { name: "R".into() },
        Command::GroupAdd { name: "G".into() },
    ] {
        run(&mut scene.app, &dispatch(command));
    }
    let sampler = |track: usize| ImportTarget::Sampler {
        track: track.into(),
    };
    let new_track = |scene: usize| ImportTarget::NewAudioTrack {
        scene: scene.into(),
    };
    let refuse = |scene: &mut Scene, target| {
        let before = scene.app.view();
        let request = import_into(scene.workspace.at("nowhere.wav"), target);
        let error = scene.app.execute(&request).map(|view| view.sequence);
        let error = error.expect_err("refused");
        assert!(matches!(error, Error::Command(_)), "{request:?}: {error}");
        assert_eq!(scene.app.view(), before);
    };
    let pad = |track: usize, pad: usize| ImportTarget::Pad {
        track: track.into(),
        pad: pad.into(),
    };
    let new_pad = |track: usize, note| ImportTarget::NewPad {
        track: track.into(),
        note,
    };
    // オーディオトラック、リターン、グループ、ないトラック、ないシーン。
    for target in [
        sampler(1),
        sampler(4),
        sampler(5),
        sampler(9),
        new_track(3),
        sliced(3),
        pad(1, 1),
        pad(2, 1),
        pad(3, 0),
        pad(3, 3),
        pad(9, 1),
        new_pad(1, 40),
        new_pad(9, 40),
        // もう鳴るパッドがあるノート、ないノート。
        new_pad(3, 36),
        new_pad(3, 128),
    ] {
        refuse(&mut scene, target);
    }
    for note in (0..128).filter(|note| ![36, 38].contains(note)).take(62) {
        run(&mut scene.app, &dispatch(pad_add(3, note)));
    }
    refuse(&mut scene, new_pad(3, 127));
    while scene.project().tracks.len() < MAX_TRACKS {
        run(
            &mut scene.app,
            &dispatch(Command::AudioTrackAdd { name: "T".into() }),
        );
    }
    refuse(&mut scene, NEW_TRACK);
    refuse(&mut scene, sliced(1));
}

/// 行き先と、それをなくす編集と、やめる理由。
type Case<'a> = (ImportTarget, &'a dyn Fn(&mut App), Stopped);

/// 写しているあいだに行き先がなくなったら、理由を言ってやめる。準備が済んでいても、いなくても。元に戻しても、入らない。
#[test]
fn a_target_that_goes_away_meanwhile_ends_the_import() {
    let fill = |app: &mut App| {
        while app.view().project.tracks.len() < MAX_TRACKS {
            run(app, &dispatch(Command::AudioTrackAdd { name: "T".into() }));
        }
    };
    let track = |app: &mut App| {
        run(app, &dispatch(Command::TrackRemove { track: 2.into() }));
    };
    let row = |app: &mut App| {
        run(app, &dispatch(Command::Undo));
    };
    let last_row = ImportTarget::NewAudioTrack { scene: 3.into() };
    let pad = |app: &mut App| {
        let command = Command::PadRemove {
            track: 3.into(),
            pad: 1.into(),
        };
        run(app, &dispatch(command));
    };
    let note = |app: &mut App| {
        run(app, &dispatch(pad_add(2, 40)));
    };
    let cases: [Case; 8] = [
        (PAD, &pad, Stopped::PadLost),
        (NEW_PAD, &note, Stopped::PadTaken),
        (NEW_PAD, &track, Stopped::TrackLost),
        (SAMPLER, &track, Stopped::TrackLost),
        (last_row, &row, Stopped::SceneLost),
        (NEW_TRACK, &fill, Stopped::TracksFull),
        (sliced(3), &row, Stopped::SceneLost),
        (sliced(2), &fill, Stopped::TracksFull),
    ];
    for (target, edit, reason) in cases {
        for (prepared, undone) in [(false, false), (true, false), (true, true)] {
            let mut scene = scene(&target);
            run(
                &mut scene.app,
                &dispatch(Command::SceneAdd { name: "S".into() }),
            );
            let files = scene.workspace.wavs(FOLDER);
            let (_, work) = scene.begin();
            let mut work = Some(work);
            let mut prepare = || work.take().expect("once").run();
            let ready = prepared.then(&mut prepare);
            edit(&mut scene.app);
            let job = scene.app.view().job.expect("still there");
            assert_eq!(job.state, JobState::Cancelling, "{target:?}");
            if undone {
                let back = if reason == Stopped::SceneLost {
                    Command::Redo
                } else {
                    Command::Undo
                };
                run(&mut scene.app, &dispatch(back));
            }
            let before = scene.app.view();
            let finished = ready.unwrap_or_else(prepare);
            assert_eq!(why(scene.app.execute(finished)), reason);
            let after = scene.app.view();
            assert_eq!(after.project, before.project);
            assert_eq!(after.revision, before.revision);
            assert_eq!(scene.workspace.wavs(FOLDER), files, "{target:?}");
        }
    }
}

/// 写しているあいだにシーンを動かしたら、動いた先に入る。消したら、入らない。
#[test]
fn an_import_follows_its_scene() {
    let slot = ImportTarget::Slot {
        track: 1.into(),
        scene: 2.into(),
    };
    for target in [slot.clone(), NEW_TRACK, sliced(2)] {
        let mut own = scene(&target);
        let (_, work) = own.begin();
        let id = own.project().scenes[1].id;
        let up = Command::SceneMove {
            scene: 2.into(),
            position: 1,
        };
        run(&mut own.app, &dispatch(up));
        let view = own.app.execute(work.run()).expect("landed");
        assert_eq!(view.imported.expect("where").scene, Some(id));
        let into = if target == slot {
            0
        } else {
            view.project.tracks.len() - 1
        };
        let clip = view.project.tracks[into].clips[0].as_ref();
        assert_eq!(clip.expect("in the moved row").name, "snare.wav");

        let mut own = scene(&target);
        let (_, work) = own.begin();
        let gone = Command::SceneRemove { scene: 2.into() };
        run(&mut own.app, &dispatch(gone));
        let before = own.project();
        let lost = if target == slot {
            Stopped::SlotLost
        } else {
            Stopped::SceneLost
        };
        assert_eq!(why(own.app.execute(work.run())), lost);
        assert_eq!(own.project(), before);
    }
}

/// 切り分けるのは、写し終えたときのテンポで。写しているあいだにほかのトラックを足しても、いちばん後ろに入る。
#[test]
fn a_sound_is_sliced_at_the_tempo_of_the_end() {
    for prepared in [false, true] {
        let mut own = scene(&sliced(2));
        run(&mut own.app, &dispatch(Command::TempoSet { bpm: 60.0 }));
        let (_, work) = own.begin();
        let mut work = Some(work);
        let mut prepare = || work.take().expect("once").run();
        let ready = prepared.then(&mut prepare);
        run(&mut own.app, &dispatch(Command::TempoSet { bpm: 200.0 }));
        let name = || "T".to_owned();
        run(&mut own.app, &dispatch(Command::TrackAdd { name: name() }));
        let before = own.project();
        let finished = ready.unwrap_or_else(prepare);
        let view = own.app.execute(finished).expect("landed");
        landed(&sliced(2), &before, &view.project);
        let track = view.project.tracks.last().expect("a track");
        let clip = track.clips[1].as_ref().expect("a clip");
        let ClipContent::Notes(notes) = &clip.content else {
            panic!("notes");
        };
        let beats = 25.0 / 48_000.0 * 200.0 / 60.0;
        assert!((notes[1].start - beats).abs() < 1e-6, "{notes:?}");
    }
}

/// 写しているあいだにトラックを動かし、複製しても (#369)、頼んだトラックに入る。写しには入らない。
#[test]
fn an_import_follows_its_track() {
    let slot = ImportTarget::Slot {
        track: 1.into(),
        scene: 2.into(),
    };
    let mut own = scene(&slot);
    let host = own.project().tracks[0].id;
    let (_, work) = own.begin();
    let last = own.project().tracks.len() + 1;
    for command in [
        Command::TrackDuplicate { track: 1.into() },
        Command::TrackMove {
            track: 1.into(),
            position: last,
        },
    ] {
        run(&mut own.app, &dispatch(command));
    }
    let before = own.project();
    let project = own.app.execute(work.run()).expect("landed").project;
    let changed = project.tracks.iter().zip(&before.tracks);
    let changed: Vec<_> = changed.filter(|(now, was)| now != was).collect();
    assert_eq!(changed.len(), 1);
    assert_eq!((changed[0].0.id, project.tracks[last - 1].id), (host, host));
    let clip = changed[0].0.clips[1].as_ref().expect("in the slot");
    assert_eq!(clip.name, "snare.wav");
}

/// 編集と、そのあとでも音が入るか。
type Edit<'a> = (&'a dyn Fn(&mut App), bool);

/// 写しているあいだに、そのトラックの音か音源を選んだら、あとから選んだほうが残る。つまみを動かしただけなら、入る。
#[test]
fn what_was_chosen_for_the_sampler_meanwhile_wins() {
    let set = |param, value| {
        move |app: &mut App| {
            let device = app.view().project.tracks[1].source().expect("it").id;
            let command = Command::DeviceSetParam {
                track: 2.into(),
                device: device.into(),
                param,
                value,
            };
            run(app, &dispatch(command));
        }
    };
    let pick = |app: &mut App| {
        let command = Command::TrackSetSample {
            track: 2.into(),
            asset: 2.into(),
        };
        run(app, &dispatch(command));
    };
    let clear = |app: &mut App| {
        run(
            app,
            &dispatch(Command::TrackClearSample { track: 2.into() }),
        );
    };
    let instrument = set(
        ParamId::Instrument,
        ParamValue::Instrument(Instrument::Sampler),
    );
    let knob = set(ParamId::SmpDecayMs, ParamValue::Number(99.0));
    let edits: [Edit; 4] = [
        (&pick, false),
        (&clear, false),
        (&instrument, false),
        (&knob, true),
    ];
    for (at, (edit, lands)) in edits.into_iter().enumerate() {
        for prepared in [false, true] {
            let mut scene = scene(&SAMPLER);
            let files = scene.workspace.wavs(FOLDER);
            let (_, work) = scene.begin();
            let mut work = Some(work);
            let mut prepare = || work.take().expect("once").run();
            let ready = prepared.then(&mut prepare);
            edit(&mut scene.app);
            let before = scene.app.view();
            let finished = scene.app.execute(ready.unwrap_or_else(prepare));
            let after = scene.app.view();
            if lands {
                landed(
                    &SAMPLER,
                    &before.project,
                    &finished.expect("landed").project,
                );
            } else {
                assert_eq!(why(finished), Stopped::SamplerChanged, "{at}");
                assert_eq!(after.project, before.project, "{at}");
                assert_eq!(after.revision, before.revision);
                assert_eq!(scene.workspace.wavs(FOLDER), files, "{at}");
            }
        }
    }
}

/// パッドも同じ: 写しているあいだに選んだ音と音源が残る。ほかのパッドの編集なら、番号がずれても、頼んだパッドに入る。
#[test]
fn what_was_chosen_for_the_pad_meanwhile_wins() {
    let pick = |app: &mut App| {
        let command = Command::PadSetSample {
            track: 3.into(),
            pad: 1.into(),
            asset: Some(2.into()),
        };
        run(app, &dispatch(command));
    };
    let instrument = |track: usize| {
        move |app: &mut App| {
            let source = app.view().project.tracks[track - 1]
                .source()
                .expect("it")
                .id;
            let command = Command::DeviceSetParam {
                track: track.into(),
                device: source.into(),
                param: ParamId::Instrument,
                value: ParamValue::Instrument(Instrument::Saw),
            };
            run(app, &dispatch(command));
        }
    };
    let (played, struck) = (instrument(3), instrument(2));
    let before_it = |app: &mut App| {
        run(app, &dispatch(pad_add(3, 20)));
    };
    let edits: [(ImportTarget, Edit); 4] = [
        (PAD, (&pick, false)),
        (PAD, (&played, false)),
        (NEW_PAD, (&struck, false)),
        (PAD, (&before_it, true)),
    ];
    for (at, (target, (edit, lands))) in edits.into_iter().enumerate() {
        let mut scene = scene(&target);
        let own = scene.project().tracks[2].pads[0].id;
        let (_, work) = scene.begin();
        edit(&mut scene.app);
        let before = scene.app.view();
        let finished = scene.app.execute(work.run());
        if lands {
            let view = finished.expect("landed");
            let pads = &view.project.tracks[2].pads;
            let asset = view.project.assets.last().expect("it").id;
            let filled = pads.iter().filter(|pad| pad.sample == Some(asset));
            let filled: Vec<_> = filled.map(|pad| pad.id).collect();
            assert_eq!(filled, [own]);
        } else {
            assert_eq!(why(finished), Stopped::SamplerChanged, "{at}");
            assert_eq!(scene.app.view().project, before.project, "{at}");
        }
    }
}

/// ほかの編集で番号がずれても、頼んだトラックと、足したばかりのトラックに入る。
#[test]
fn a_target_is_found_after_the_numbers_changed() {
    for target in [SAMPLER, NEW_TRACK] {
        let mut scene = scene(&target);
        let host = scene.project().tracks[1].id;
        let row = scene.project().scenes[1].id;
        let (_, work) = scene.begin();
        for command in [
            Command::TrackRemove { track: 1.into() },
            Command::AudioTrackAdd { name: "T".into() },
            Command::AssetRemove { asset: 2.into() },
        ] {
            run(&mut scene.app, &dispatch(command));
        }
        let project = scene.app.execute(work.run()).expect("landed").project;
        let asset = project.assets.last().expect("an asset").id;
        let holds = |clip: &aoto_core::Clip| matches!(&clip.content, ClipContent::Audio(audio) if audio.asset == asset);
        let sampled = project.tracks.iter().filter(|it| {
            let sample = it
                .source()
                .and_then(|own| own.settings.asset(AssetSlot::Sample));
            sample == Some(asset)
        });
        let sampled: Vec<_> = sampled.map(|it| it.id).collect();
        let clips = project.tracks.iter().enumerate().flat_map(|(at, track)| {
            let clips = track.clips.iter().zip(&project.scenes);
            clips.filter_map(move |(clip, row)| Some((at, row.id, clip.as_ref()?)))
        });
        let clips: Vec<_> = clips
            .filter(|(_, _, clip)| holds(clip))
            .map(|(at, row, _)| (at, row))
            .collect();
        if target == SAMPLER {
            assert_eq!((sampled, clips), (vec![host], vec![]));
        } else {
            assert_eq!(sampled, []);
            assert_eq!(clips, [(project.tracks.len() - 1, row)]);
        }
    }
}

/// 表にならない長さなら、音声ファイルを置く前に断り、合う長さを言う。
#[test]
fn a_table_of_a_wrong_length_leaves_no_file() {
    for (frames, near) in [(3_000, "2048 or 4096"), (15, "16")] {
        let mut scene = Scene::new(Kind::Import, 5_000);
        furnish(&mut scene.app);
        let path = scene.workspace.at("long.wav");
        let file = std::fs::File::create(&path).expect("create");
        let mut writer =
            aoto_audiofile::WavWriter::new(file, 1, 48_000, aoto_audiofile::Format::F32)
                .expect("format");
        writer.write(&vec![0.5; frames]).expect("write");
        writer.finish().expect("finish");
        scene.ask(import_into(path, TABLE));
        let (files, before) = (scene.workspace.wavs(FOLDER), scene.app.view());
        let (_, work) = scene.begin();
        let error = scene.app.execute(work.run()).expect_err("a wrong length");
        assert!(error.to_string().contains(near), "{error}");
        assert_eq!(scene.workspace.wavs(FOLDER), files);
        assert_eq!(scene.app.view().project, before.project);
        assert_eq!(scene.app.view().revision, before.revision);
    }
}

/// 配れる ID が足りなければ、音声ファイルを置く前に断る。ちょうど足りれば、入る。
#[test]
fn a_target_without_enough_ids_leaves_no_file() {
    for (target, needed) in [
        (SAMPLER, 1),
        (TABLE, 1),
        (NEW_TRACK, 3),
        (PAD, 1),
        (NEW_PAD, 2),
    ] {
        for (room, lands) in [(needed, true), (needed - 1, false)] {
            let mut scene = scene(&target);
            run(&mut scene.app, &save(None));
            let song = scene.workspace.at("songs/one.aoto");
            let text = std::fs::read_to_string(&song).expect("read");
            let mut file: serde_json::Value = serde_json::from_str(&text).expect("json");
            file["payload"]["next_id"] = (aoto_core::MAX_COUNTER + 1 - room).into();
            std::fs::write(&song, file.to_string()).expect("write");
            run(&mut scene.app, &open(song));
            let (files, before) = (scene.workspace.wavs(FOLDER), scene.project());
            let (_, work) = scene.begin();
            let landed = scene.app.execute(work.run());
            assert_eq!(landed.is_ok(), lands, "{target:?} {room}");
            let added = scene.workspace.wavs(FOLDER) - files;
            assert_eq!(added, usize::from(lands), "{target:?} {room}");
            assert_eq!(scene.project() == before, !lands);
        }
    }
}

/// 準備の前でも、済んでからでも、やめれば、作業フォルダは 1 バイトも変わらない。
#[test]
fn a_cancelled_import_leaves_nothing_at_its_target() {
    for target in &targets() {
        for prepared in [false, true] {
            let mut scene = scene(target);
            let (files, before) = (tree(&scene.workspace.dir), scene.app.view());
            let (id, work) = scene.begin();
            let mut work = Some(work);
            let mut prepare = || work.take().expect("once").run();
            let ready = prepared.then(&mut prepare);
            run(&mut scene.app, &Request::JobCancel { job: Some(id) });
            let finished = ready.unwrap_or_else(prepare);
            assert_eq!(why(scene.app.execute(finished)), Stopped::Asked);
            let after = scene.app.view();
            assert_eq!(after.project, before.project);
            assert_eq!(after.revision, before.revision);
            assert_eq!(tree(&scene.workspace.dir), files, "{target:?}");
        }
    }
}

/// ディスクが、どの操作で 1 度失敗しても、すべて入るか、何も変わらないか。参照・トラック・音のどれかだけが残ることはなく、
/// 入らなかった音声ファイルも残らない。
#[test]
fn a_failing_disk_leaves_all_of_it_or_nothing() {
    for target in &targets() {
        let (mut at, mut refused) = (0, 0);
        loop {
            let workspace = Workspace::new("targets");
            let files = Dying {
                heals: true,
                ..Dying::healthy()
            };
            let mut app = workspace.app_on(files.clone());
            run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
            run(&mut app, &import(workspace.at("kick.wav")));
            furnish(&mut app);
            let before = app.view();
            files.left.store(at, Ordering::SeqCst);
            let done = app.execute(&import_into(workspace.at("snare.wav"), target.clone()));
            let untouched = files.left.swap(usize::MAX, Ordering::SeqCst) < usize::MAX / 2;
            let (after, stored) = (app.view(), workspace.wavs(FOLDER));
            let label = format!("{target:?} の {at} 番めの操作");
            if done.is_ok() {
                landed(target, &before.project, &after.project);
                assert_eq!(stored, 2, "{label}");
            } else {
                refused += 1;
                assert_eq!(after.project, before.project, "{label}");
                assert_eq!(after.revision, before.revision, "{label}");
                assert_eq!(stored, 1, "{label}");
                // 同じ依頼が、そのまま通る。
                let again = run(
                    &mut app,
                    &import_into(workspace.at("snare.wav"), target.clone()),
                );
                landed(target, &before.project, &again.project);
            }
            if untouched {
                break;
            }
            at += 1;
        }
        assert!(refused > 2, "{target:?}: 失敗するところがありません");
    }
}

/// 写しているあいだに、同じ音源の表を選び直したら、あとから選んだほうが残り、何も取り込まない。
#[test]
fn a_table_chosen_meanwhile_wins() {
    let choose = |asset: usize| {
        dispatch(Command::TrackSetTable {
            track: 2.into(),
            asset: asset.into(),
        })
    };
    let mut scene = Scene::new(Kind::Import, 4_096);
    furnish(&mut scene.app);
    run(&mut scene.app, &choose(1));
    let path = scene.workspace.at("snare.wav");
    scene.ask(import_into(path, TABLE));
    let files = scene.workspace.wavs(FOLDER);
    let (_, work) = scene.begin();
    run(&mut scene.app, &choose(2));
    let before = scene.app.view();
    let finished = scene.app.execute(work.run());
    assert_eq!(why(finished), Stopped::SamplerChanged);
    assert_eq!(scene.app.view().project, before.project);
    assert_eq!(scene.workspace.wavs(FOLDER), files);
}
