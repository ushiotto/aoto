//! 音から表を切る依頼 ([`Request::TableCut`])。切り方そのものは `aoto-pcm/tests/cutter.rs`、どこでやめても何も残らないことは
//! [`crate::jobs`] (`Kind::Cut`・`Kind::CutOwn`) が見る。

use std::f64::consts::TAU;
use std::fs::File;
use std::path::PathBuf;

use aoto_app::{App, Error, Stopped, TableCutError};
use aoto_audiofile::WavReader;
use aoto_cases::Shape;
use aoto_core::{AssetSlot, Command, CommandClass, Instrument};
use aoto_ipc::{
    FailureKind, JobKind, JobState, Request, RequestClass, TableCutOrder, TableCutReport,
    TableCycle, TableSource, View,
};

use crate::jobs::{cause, tree, why, Kind, Scene, FOLDER, KINDS};
use crate::studio::*;

/// 1 周期 2,048 フレームの、中身の違う波形を 4 つ、続けて並べた音 (16 bit)。
fn four_waves() -> Vec<i16> {
    let one = |wave: usize| {
        (0..2_048_u32).map(move |at| {
            let turn = TAU * f64::from(at) / 2_048.0;
            let own = 0.5 * turn.sin() + 0.3 * (turn * (wave as f64 + 2.0)).sin();
            #[expect(clippy::cast_possible_truncation, reason = "1 より小さい")]
            let sample = (own * 32_767.0) as i16;
            sample
        })
    };
    (0..4).flat_map(one).collect()
}

fn write(workspace: &Workspace, name: &str, shape: Shape, samples: &[i16]) -> PathBuf {
    let bytes: Vec<u8> = samples.iter().flat_map(|own| own.to_le_bytes()).collect();
    let path = workspace.at(name);
    std::fs::write(&path, aoto_cases::wav(shape, &bytes)).expect("wav");
    path
}

/// トラックが 1 本の、保存した曲と、切る音。
fn stage() -> (Workspace, App, PathBuf) {
    let workspace = Workspace::new("cuts");
    let mut app = workspace.app();
    run(&mut app, &dispatch(Command::TrackAdd { name: "T".into() }));
    run(&mut app, &save(Some(workspace.at("songs/one.aoto"))));
    let path = write(&workspace, "voice.wav", Shape::MONO, &four_waves());
    (workspace, app, path)
}

fn order(path: PathBuf) -> TableCutOrder {
    TableCutOrder {
        source: TableSource::File { path, seen: None },
        track: 1.into(),
        start: None,
        end: None,
        cycle: TableCycle::Frames { frames: 2_048 },
        waves: 4,
        fade: 0.0,
        dry_run: false,
        outline: false,
    }
}

const fn ask(order: TableCutOrder) -> Request {
    Request::TableCut {
        order,
        expected: ANY,
    }
}

fn cuts(view: &View) -> TableCutReport {
    *view.table_cut.clone().expect("the cuts")
}

/// いちばん新しい音声ファイルの中身 (チャンネルの数と、サンプル)。
fn newest(workspace: &Workspace, view: &View) -> (u16, Vec<f64>) {
    let source = &view.project.assets.last().expect("an asset").source;
    let name = aoto_core::asset_file_name(&source.content);
    let file = File::open(workspace.at(FOLDER).join(name)).expect("the file");
    let mut wav = WavReader::new(std::io::BufReader::new(file)).expect("a WAV");
    let channels = wav.channels();
    let mut samples =
        vec![0.0; usize::try_from(wav.frames()).expect("small") * usize::from(channels)];
    let read = wav.read(&mut samples).expect("read");
    assert_eq!(read, samples.len());
    (channels, samples)
}

/// 決まった長さで、つなぎ目を開いたまま切れば、もとの波形がそのまま表になる。編集は 1 つで、もとの音は取り込まれない。
#[test]
fn a_known_table_comes_back_through_the_whole_job() {
    let (workspace, mut app, path) = stage();
    let before = app.view();
    let view = run(&mut app, &ask(order(path)));
    let made = cuts(&view);
    let starts: Vec<_> = made
        .waves
        .iter()
        .map(|own| (own.start, own.frames))
        .collect();
    assert_eq!(
        starts,
        [(0, 2_048), (2_048, 2_048), (4_096, 2_048), (6_144, 2_048)]
    );
    assert_eq!((made.start, made.end, made.sample_rate), (0, 8_192, 48_000));
    assert_eq!((made.name.as_str(), made.mixed), ("voice.wav", false));

    let (channels, samples) = newest(&workspace, &view);
    assert_eq!((channels, samples.len()), (2, 4 * 2_048 * 2));
    for (both, was) in samples.chunks(2).zip(four_waves()) {
        assert!(
            (both[0] - f64::from(was) / 32_768.0).abs() < 1e-6,
            "{both:?} {was}"
        );
        assert_eq!(both[0].to_bits(), both[1].to_bits());
    }

    let track = &view.project.tracks[0];
    assert_eq!(track.instrument(), Instrument::Wavetable);
    let table = track
        .source()
        .expect("the source")
        .settings
        .asset(AssetSlot::Table);
    assert_eq!((table, made.track), (made.asset, Some(track.id)));
    let names: Vec<_> = view
        .project
        .assets
        .iter()
        .map(|own| own.source.name.as_str())
        .collect();
    assert_eq!(names, ["voice table.wav"]);

    assert_eq!(view.revision.get(), before.revision.get() + 1);
    let undone = run(&mut app, &dispatch(Command::Undo));
    assert_eq!(undone.project, before.project);
    let redone = run(&mut app, &dispatch(Command::Redo));
    assert_eq!(redone.project, view.project);
}

/// 尋ねた答えは、本当に切ったときの答えと同じで、何も変えない。答えに書いてある値で切れば、同じ中身のファイルになる。
#[test]
fn asking_first_says_what_the_cut_does_and_the_report_repeats_it() {
    let (workspace, mut app, path) = stage();
    let asked = |cycle, start, waves, fade, dry_run| TableCutOrder {
        cycle,
        start,
        waves,
        fade,
        dry_run,
        ..order(path.clone())
    };
    for (cycle, start, waves, fade) in [
        (TableCycle::Pitch, None, 7, 0.125),
        (TableCycle::Note { note: 45 }, Some(300), 5, 0.5),
        (TableCycle::Frames { frames: 777 }, Some(1), 9, 0.0),
    ] {
        let (before, files) = (app.view(), tree(&workspace.dir));
        let dry = ask(asked(cycle, start, waves, fade, true));
        // 尋ねるだけなら、プロジェクトファイルに対しても、編集として扱わない。
        assert_eq!(dry.class(), RequestClass::Check);
        let dry = run(&mut app, &dry);
        let told = cuts(&dry);
        assert_eq!((told.asset, told.track), (None, None));
        assert_eq!(told.waves.len(), usize::from(waves));
        assert_eq!(
            (&dry.project, dry.revision),
            (&before.project, before.revision)
        );
        assert_eq!(tree(&workspace.dir), files);

        let real = ask(asked(cycle, start, waves, fade, false));
        assert_eq!(real.class(), RequestClass::Command(CommandClass::Edit));
        let view = run(&mut app, &real);
        let made = cuts(&view);
        let without = TableCutReport {
            asset: None,
            track: None,
            ..made.clone()
        };
        assert_eq!(without, told);

        let again = TableCutOrder {
            start: Some(made.start),
            end: Some(made.end),
            cycle: made.cycle,
            waves: u16::try_from(made.waves.len()).expect("few"),
            fade: made.fade,
            ..order(path.clone())
        };
        let repeated = run(&mut app, &ask(again));
        let content = |view: &View| view.project.assets.last().expect("it").source.content;
        assert_eq!(content(&repeated), content(&view), "{cycle:?}");
    }
}

/// ノートの長さは、鳴らす高さの 1 周期。2 チャンネルの音は、平均して切ったと言う。
#[test]
fn a_note_gives_its_period_and_two_channels_are_averaged_openly() {
    let (workspace, mut app, _) = stage();
    let both: Vec<i16> = four_waves().iter().flat_map(|own| [*own, 0]).collect();
    let shape = Shape {
        channels: 2,
        ..Shape::MONO
    };
    let path = write(&workspace, "wide.wav", shape, &both);
    let view = run(&mut app, &ask(order(path.clone())));
    assert!(cuts(&view).mixed);
    let (_, samples) = newest(&workspace, &view);
    for (own, was) in samples.chunks(2).zip(four_waves()) {
        assert!((own[0] - f64::from(was) / 65_536.0).abs() < 1e-6);
    }
    // 48 kHz の A4 (440 Hz) は、109.09 フレーム。
    let note = TableCutOrder {
        cycle: TableCycle::Note { note: 69 },
        dry_run: true,
        ..order(path)
    };
    let told = cuts(&run(&mut app, &ask(note)));
    assert!(told.waves.iter().all(|own| own.frames == 109), "{told:?}");
}

/// 絵は、頼んだときだけ、範囲によらず音の全体のもの。切るときには載せない。
#[test]
fn the_picture_of_the_whole_sound_comes_with_the_answer_when_it_is_asked_for() {
    let (_workspace, mut app, path) = stage();
    let samples = four_waves();
    let asked = |dry_run, outline| {
        ask(TableCutOrder {
            start: Some(2_048),
            end: Some(6_000),
            waves: 1,
            dry_run,
            outline,
            ..order(path.clone())
        })
    };
    let told = cuts(&run(&mut app, &asked(true, true)));
    assert_eq!((told.frames, told.start, told.end), (8_192, 2_048, 6_000));
    let points = told.outline.expect("the picture");
    assert_eq!(points.len(), 1_024);
    for ([low, high], own) in points.iter().zip(samples.chunks(8)) {
        let least = f64::from(*own.iter().min().expect("8")) / 32.768;
        let most = f64::from(*own.iter().max().expect("8")) / 32.768;
        assert!((f64::from(*low) - least).abs() <= 1.0, "{low} {least}");
        assert!((f64::from(*high) - most).abs() <= 1.0, "{high} {most}");
    }
    assert_eq!(cuts(&run(&mut app, &asked(true, false))).outline, None);
    assert_eq!(cuts(&run(&mut app, &asked(false, true))).outline, None);
}

type Refused = fn(&Error) -> bool;

#[test]
fn a_refused_cut_changes_nothing_and_leaves_no_file() {
    let (workspace, mut app, path) = stage();
    let silent = write(&workspace, "silent.wav", Shape::MONO, &vec![0; 9_000]);
    // 中身のない、メモリに入らない長さの WAV (書かれていないところは、ディスクを使わない)。
    let long = workspace.at("long.wav");
    let bytes = 600 << 20;
    let mut head = aoto_cases::wav(Shape::MONO, &[]);
    head[4..8].copy_from_slice(&(bytes + 36_u32).to_le_bytes());
    head[40..44].copy_from_slice(&bytes.to_le_bytes());
    std::fs::write(&long, head).expect("head");
    let sparse = File::options().write(true).open(&long).expect("open");
    sparse.set_len(u64::from(bytes) + 44).expect("sparse");

    let base = || order(path.clone());
    let cases: Vec<(TableCutOrder, Refused)> = vec![
        (TableCutOrder { waves: 0, ..base() }, |e| {
            matches!(e, Error::TableCut(TableCutError::Waves { found: 0 }))
        }),
        (
            TableCutOrder {
                waves: 257,
                ..base()
            },
            |e| matches!(e, Error::TableCut(TableCutError::Waves { found: 257 })),
        ),
        (
            TableCutOrder {
                fade: 1.5,
                ..base()
            },
            |e| matches!(e, Error::TableCut(TableCutError::Fade { .. })),
        ),
        (
            TableCutOrder {
                cycle: TableCycle::Frames { frames: 1 },
                ..base()
            },
            |e| matches!(e, Error::TableCut(TableCutError::Length { found: 1 })),
        ),
        (
            TableCutOrder {
                start: Some(8_000),
                ..base()
            },
            |e| matches!(e, Error::TableCut(TableCutError::Short { frames: 192, .. })),
        ),
        // 終わりのあとから始めても、空の範囲。
        (
            TableCutOrder {
                start: Some(u64::MAX),
                end: Some(5),
                ..base()
            },
            |e| matches!(e, Error::TableCut(TableCutError::Short { frames: 0, .. })),
        ),
        (order(silent), |e| {
            matches!(e, Error::TableCut(TableCutError::Silent))
        }),
        (order(long), |e| {
            matches!(e, Error::TableCut(TableCutError::NoMemory))
        }),
        (order(workspace.at("broken.wav")), |e| {
            matches!(e, Error::File(_))
        }),
        (order(workspace.at("none.wav")), |e| {
            matches!(e, Error::File(_))
        }),
        (
            TableCutOrder {
                source: TableSource::File {
                    path: path.clone(),
                    seen: Some("0".to_owned().into()),
                },
                ..base()
            },
            |e| matches!(e, Error::File(_)),
        ),
        (
            TableCutOrder {
                track: 2.into(),
                ..base()
            },
            |e| matches!(e, Error::Command(_)),
        ),
        (
            TableCutOrder {
                source: TableSource::Asset { asset: 1.into() },
                ..base()
            },
            |e| matches!(e, Error::Command(_)),
        ),
    ];
    let (before, files) = (app.view(), tree(&workspace.dir));
    for (own, is_it) in cases {
        for dry_run in [true, false] {
            let own = TableCutOrder {
                dry_run,
                ..own.clone()
            };
            let error = app
                .execute(&ask(own.clone()))
                .map(drop)
                .expect_err("refused");
            assert!(is_it(cause(&error)), "{own:?}: {error:?}");
            assert_eq!(app.view().project, before.project);
            assert_eq!(app.view().revision, before.revision);
            assert_eq!(tree(&workspace.dir), files, "{own:?}");
        }
    }
}

/// 読んでいるあいだに書き換えられた音は、切らない。どこで替わっても、混ざった表も、書きかけも残さない。
#[test]
fn a_sound_that_changes_while_it_is_read_is_not_cut() {
    let mut refused = 0;
    for at in 0..12 {
        let mut scene = Scene::new(Kind::Cut, 400_000);
        let before = scene.project();
        let made = scene.workspace.wavs(FOLDER);
        let path = scene.workspace.at("snare.wav");
        let old = std::fs::read(&path).expect("read");
        let (_, work) = scene.begin();
        let Ok(parked) = scene.park(work, at) else {
            break;
        };
        // 長さは同じで、中身だけが違う。
        let mut new = old.clone();
        new[300_000..].fill(1);
        std::fs::write(&path, &new).expect("write");
        match scene.app.execute(parked.finish()) {
            // 読む前か、読み終えたあと。
            Ok(view) => assert!(view.table_cut.is_some()),
            Err(error) => {
                refused += 1;
                assert!(matches!(cause(&error), Error::File(_)), "{at}: {error:?}");
                assert_eq!(scene.project(), before);
                assert_eq!(scene.workspace.wavs(FOLDER), made);
            }
        }
    }
    assert!(refused > 1, "{refused}");
}

/// 切っているあいだに、表が選ばれていたら、そちらが勝つ。ファイルも残さない。
#[test]
fn a_table_chosen_while_it_is_cut_wins() {
    let mut scene = Scene::new(Kind::Cut, 4_096);
    let files = scene.workspace.wavs(FOLDER);
    let (_, work) = scene.begin();
    let choose = Command::TrackSetTable {
        track: 1.into(),
        asset: 2.into(),
    };
    run(&mut scene.app, &dispatch(choose));
    let before = scene.project();
    let finished = scene.app.execute(work.run());
    assert_eq!(why(finished), Stopped::SamplerChanged);
    assert_eq!(scene.project(), before);
    assert_eq!(scene.workspace.wavs(FOLDER), files);
}

/// 切るところを尋ねる依頼。
fn asking(path: PathBuf) -> Request {
    let order = TableCutOrder {
        dry_run: true,
        ..order(path)
    };
    Request::TableCut {
        order,
        expected: ANY,
    }
}

/// 尋ねているものは、仕事が始まれば譲る: どの仕事も断られず、尋ねたほうには、譲ったと分かる答えが残り、あとから返っても何も変えない。
#[test]
fn a_question_gives_way_to_every_kind_of_job_that_starts() {
    for kind in KINDS {
        let mut scene = Scene::new(kind, 4_096);
        // 開いた曲を編集すると、取り戻す仕事は頼めない。
        if kind == Kind::Recover {
            continue;
        }
        if scene.project().tracks.is_empty() {
            let add = Command::TrackAdd { name: "T".into() };
            run(&mut scene.app, &dispatch(add));
        }
        let asked = run(&mut scene.app, &asking(scene.workspace.at("hat.wav")));
        let question = asked.started.expect("a job");
        assert_eq!(asked.job.expect("a job").kind, JobKind::TableAsk);
        let late = scene.works.try_recv().expect("the work");

        let (id, work) = scene.begin();
        assert_eq!(scene.app.job().expect("a job").id, id, "{kind:?}");
        let status = Request::JobStatus { job: question };
        let error = scene.app.execute(&status).map(drop).expect_err("gave way");
        assert!(matches!(cause(&error), Error::QuestionGaveWay), "{error:?}");
        assert_eq!(aoto_app::refusal(&error).kind, FailureKind::Replaced);

        // 尋ねていたほうが先に返る。進んでいる仕事には触らない。
        let before = scene.project();
        let error = scene.app.execute(late.run()).map(drop);
        let error = error.expect_err("gave way");
        assert!(matches!(cause(&error), Error::QuestionGaveWay), "{error:?}");
        assert_eq!(scene.project(), before);
        assert_eq!(scene.app.job().expect("a job").id, id);
        through(&mut scene.app, &scene.works, work.run()).expect("the job");
        assert!(scene.app.job().is_none());
    }
}

/// 断られた依頼は、尋ねているものをやめさせない。切る仕事は、尋ねるだけのものと違って、譲らない。
#[test]
fn a_refused_request_leaves_the_question_and_a_cut_gives_way_to_nothing() {
    let (workspace, app, path) = stage();
    let (works, received) = std::sync::mpsc::channel();
    let mut app = app.with_worker(works);
    let asked = run(&mut app, &asking(path.clone()));
    let question = received.try_recv().expect("the work");
    let mut nowhere = order(path.clone());
    nowhere.track = 9.into();
    let refused = Request::TableCut {
        order: nowhere,
        expected: ANY,
    };
    app.execute(&refused).map(drop).expect_err("no such track");
    assert_eq!(app.job().map(|job| job.id), asked.started);
    let view = app.execute(question.run()).expect("the answer");
    assert_eq!(cuts(&view).waves.len(), 4);

    let cut = Request::TableCut {
        order: order(path.clone()),
        expected: ANY,
    };
    let id = run(&mut app, &cut).started.expect("a job");
    for request in [asking(path), import(workspace.at("voice.wav"))] {
        let error = app.execute(&request).map(drop).expect_err("busy");
        assert!(matches!(error, Error::JobRunning { job, .. } if job == id));
    }
}

/// 答えのしるしを添えて頼めば、答えたときと同じ中身のときだけ切る。
#[test]
fn a_file_that_changed_after_the_answer_is_not_cut_with_its_token() {
    let (workspace, mut app, path) = stage();
    let answer = cuts(&run(&mut app, &asking(path.clone())));
    assert!(answer.seen.is_some());
    let with_token = Request::TableCut {
        order: TableCutOrder {
            source: TableSource::File {
                path: path.clone(),
                seen: answer.seen.clone(),
            },
            ..order(path.clone())
        },
        expected: ANY,
    };
    let made = cuts(&run(&mut app, &with_token));
    assert_eq!((made.waves, made.seen), (answer.waves, answer.seen.clone()));

    let mut samples = four_waves();
    samples.truncate(3 * 2_048);
    write(&workspace, "voice.wav", Shape::MONO, &samples);
    let (before, files) = (app.view().project, workspace.wavs(FOLDER));
    let error = app.execute(&with_token).map(drop).expect_err("changed");
    assert_eq!(aoto_app::refusal(&error).kind, FailureKind::SoundChanged);
    assert_eq!(
        (app.view().project, workspace.wavs(FOLDER)),
        (before, files)
    );
    let again = cuts(&run(&mut app, &asking(path)));
    assert_ne!(again.seen, answer.seen);
}

/// 尋ねているスレッドが、読むところで止まっていても、代わった仕事をやめられる: すぐ「やめている」と見え、スレッドが返れば、何も変えずに終わる。
#[test]
fn a_job_that_waits_behind_a_question_that_hangs_can_be_cancelled() {
    let mut scene = Scene::new(Kind::Import, 4_096);
    let add = Command::TrackAdd { name: "T".into() };
    run(&mut scene.app, &dispatch(add.clone()));
    let ask = asking(scene.workspace.at("hat.wav"));
    run(&mut scene.app, &ask);
    let question = scene.works.try_recv().expect("the work");
    let parked = scene.park(question, 0);
    let Ok(parked) = parked else {
        panic!("the question reads the sound");
    };
    let (id, waiting) = scene.begin();
    let (before, files) = (scene.project(), scene.workspace.wavs(FOLDER));
    let view = run(&mut scene.app, &Request::JobCancel { job: Some(id) });
    let job = view.job.expect("a job");
    assert_eq!((job.id, job.state), (id, JobState::Cancelling));
    // 編集は、待たされない。
    run(&mut scene.app, &dispatch(add));
    let tracks = scene.project().tracks.len();

    scene
        .app
        .execute(parked.finish())
        .map(drop)
        .expect_err("gave way");
    assert_eq!(why(scene.app.execute(waiting.run())), Stopped::Asked);
    assert!(scene.app.job().is_none());
    assert_eq!(scene.project().assets, before.assets);
    assert_eq!(scene.project().tracks.len(), tracks);
    assert_eq!(scene.workspace.wavs(FOLDER), files);
}
