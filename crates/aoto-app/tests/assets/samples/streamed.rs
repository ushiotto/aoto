//! 上限に入らない長い音の書き出し: まるごと置けるときと同じファイルになり、どの音のことかを言う。読めなくなれば、何も書かない。

use std::path::Path;
use std::sync::Arc;

use aoto_app::{Error, Gathered, Leveling, RenderError, Rendering, Span, Stopped, WavFormat};
use aoto_core::Runtime;
use aoto_file::{Before, Disk, Progress, Unloaded};
use aoto_ipc::{BounceOrder, BounceWhat, ExportReport, SampleState};
use aoto_pcm::{resident_bytes, PIECE_FRAMES};

use super::*;

const FRAMES: usize = 9 * PIECE_FRAMES + 1_234;

/// 4 つめのアセットが、塊 10 個ぶんの雑音。1 本めのオーディオトラックの、シーン 1 に置いてある。
fn desk(name: &str, budget: u64) -> Desk {
    let mut desk = Desk::with_song_within(name, 0, budget);
    let mut state = 7_u32;
    let noise = (0..FRAMES).map(|_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 17) as i16 / 2
    });
    let data: Vec<u8> = noise.flat_map(i16::to_le_bytes).collect();
    let wav = aoto_cases::wav(aoto_cases::Shape::MONO, &data);
    std::fs::write(desk.workspace.at("long.wav"), wav).expect("write");
    desk.run(&import(desk.workspace.at("long.wav")));
    for command in loops() {
        desk.edit(command);
    }
    desk.edit(place(1, 1, 4));
    desk.settle();
    desk
}

/// 長い音は入らず、短い 3 つは入る上限。
fn small() -> u64 {
    resident_bytes(FRAMES as u64, 1) - 1
}

fn order(out: PathBuf, what: ExportWhat, stems: bool, normalize: Option<f64>) -> Request {
    Request::Export {
        order: ExportOrder {
            out,
            what,
            tail: ExportTail::NONE,
            click: false,
            seed: None,
            sample_rate: 44_100,
            format: ExportFormat::F32,
            stems,
            normalize,
            lufs: None,
            true_peak: None,
            dither: false,
        },
    }
}

fn scene() -> ExportWhat {
    ExportWhat::Launched {
        scene: Some(1.into()),
        clips: Vec::new(),
        bars: 3.5,
    }
}

const SONG: ExportWhat = ExportWhat::Song {
    from: None,
    to: None,
};

fn state_of(states: &[SampleState], view: &View, asset: usize) -> SampleStatus {
    let id = view.project.assets[asset - 1].id;
    let found = states.iter().find(|own| own.asset == id);
    found.expect("used").state
}

#[test]
fn an_export_of_a_sound_past_the_budget_is_the_same_file_and_says_so() {
    let mut told = Vec::new();
    for budget in [SAMPLE_BUDGET_BYTES, small()] {
        let mut desk = desk("streamed-export", budget);
        for start in [0.0, 9.0] {
            desk.edit(Command::ArrangeAdd {
                track: 1.into(),
                scene: 1.into(),
                start: start.into(),
                length: Some(5.0),
            });
        }
        let view = desk.app.view();
        let live = state_of(&view.samples, &view, 4);
        let out = desk.workspace.at("out.wav");
        let mut files = Vec::new();
        let mut export = |what, normalize| -> ExportReport {
            let view = desk.run(&order(out.clone(), what, false, normalize));
            files.push(std::fs::read(&out).expect("the file"));
            std::fs::remove_file(&out).expect("remove");
            *view.exported.expect("a report")
        };
        let mut reports = vec![
            export(scene(), None),
            export(SONG, None),
            export(SONG, Some(-1.0)),
        ];
        // ステムも。
        let stems = desk.workspace.at("stems");
        let view = desk.run(&order(stems.clone(), SONG, true, None));
        reports.push(*view.exported.clone().expect("a report"));
        files.push(std::fs::read(stems.join("01 L.wav")).expect("the stem"));
        let states: Vec<_> = reports
            .iter_mut()
            .map(|own| std::mem::take(&mut own.samples))
            .collect();
        let states = states
            .iter()
            .map(|own| state_of(own, &view, 4))
            .collect::<Vec<_>>();
        assert!(reports
            .iter()
            .all(|own| own.peak_db.is_some_and(|peak| peak > -20.0)));
        told.push((live, states, reports, files));
    }
    let [whole, long] = &told[..] else { panic!() };
    assert_eq!(
        (whole.0, long.0),
        (SampleStatus::Ready, SampleStatus::Streamed)
    );
    assert_eq!(whole.1, [SampleStatus::Ready; 4]);
    assert_eq!(long.1, [SampleStatus::Streamed; 4]);
    assert_eq!(whole.2, long.2);
    assert!(whole.3 == long.3, "ファイルの中身が違う");
}

/// 鳴らしているあいだに中身が変わるか、消えれば、音の名前を言ってやめる。ファイルは、できない。
#[test]
fn a_sound_that_goes_wrong_during_the_export_leaves_no_file() {
    type Harm = fn(&Path);
    let harms: [(Harm, Unloaded); 2] = [
        (
            |path| {
                let mut bytes = std::fs::read(path).expect("read");
                // 塊 2 つめより先。頭から鳴らし始めてから気づく。
                let at = bytes.len() / 2;
                bytes[at] ^= 1;
                std::fs::write(path, bytes).expect("write");
            },
            Unloaded::Damaged,
        ),
        (
            |path| std::fs::remove_file(path).expect("remove"),
            Unloaded::Missing,
        ),
    ];
    let mut desk = desk("streamed-harm", small());
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    let view = desk.edit(launch);
    let runtime: Runtime = desk.app.document().session().runtime().clone();
    let stored = desk.stored("long.wav");
    let bytes = std::fs::read(&stored).expect("read");
    let out = desk.workspace.at("out.wav");
    for (harm, expected) in harms {
        for stems in [false, true] {
            let out = if stems {
                desk.workspace.at("stems")
            } else {
                out.clone()
            };
            let folder = view.asset_folder.as_deref().map(Path::new);
            let sounds: Gathered = aoto_app::gather(&view.project, folder, small());
            assert_eq!(state_of(sounds.states(), &view, 4), SampleStatus::Streamed);
            harm(&stored);
            let rendering = Rendering {
                out: &out,
                span: Span::Launched { bars: 3.5 },
                tail: ExportTail::NONE,
                click: false,
                sample_rate: 48_000,
                format: WavFormat::F32,
                stems,
                aim: Leveling::default(),
                dither: false,
            };
            let own = (&Arc::<Progress>::default(), Before::at(&Disk, &out));
            let done = rendering.write(Disk, (&view.project, None), &runtime, &sounds, own);
            let Err(RenderError::SoundNotRead { name, why }) = done else {
                panic!("{done:?}")
            };
            assert_eq!((name.as_str(), why), ("long.wav", expected));
            assert!(!out.exists(), "書きかけが残った");
            std::fs::write(&stored, &bytes).expect("restore");
        }
    }
    // 始める前から違えば、その音は無音で、そう言う。
    std::fs::write(&stored, vec![0; bytes.len()]).expect("write");
    let view = desk.run(&order(out, scene(), false, None));
    let report = view.exported.as_deref().expect("a report");
    assert_eq!(state_of(&report.samples, &view, 4), SampleStatus::Damaged);
    assert_eq!(report.peak_db, None);
}

fn bounce() -> Request {
    Request::Bounce {
        order: BounceOrder {
            track: 1.into(),
            what: BounceWhat::Clip {
                scene: 1.into(),
                turns: 1,
                settled: false,
            },
            sample_rate: None,
            replace: false,
        },
        expected: ANY,
    }
}

/// バウンスも、少しずつ読む音を使え、その名前を言う。まるごと要る音が入らなければ、断る。
#[test]
fn a_bounce_reads_a_long_sound_and_names_it() {
    let bounce = bounce();
    let mut made = Vec::new();
    for budget in [SAMPLE_BUDGET_BYTES, small()] {
        let mut desk = desk("streamed-bounce", budget);
        let view = desk.run(&bounce);
        let report = view.bounced.as_ref().expect("a report");
        let asset = view
            .project
            .assets
            .iter()
            .find(|own| own.id == report.asset);
        made.push((report.streamed.clone(), asset.expect("made").source.content));
    }
    assert_eq!(made[0].0, [] as [&str; 0]);
    assert_eq!(made[1].0, ["long.wav"]);
    assert_eq!(made[0].1, made[1].1, "できた音が違う");

    let mut desk = desk("streamed-warped", small());
    desk.edit(Command::ClipSetWarpTempo {
        track: 1.into(),
        scene: 1.into(),
        bpm: 100.0,
    });
    let refused = desk.app.execute(&bounce).map(drop).expect_err("warped");
    assert!(refused.to_string().contains("long.wav"), "{refused}");
    assert!(!matches!(refused, Error::Render(_)), "{refused}");
}

/// 音をそろえているあいだにやめた仕事は、「やめた」と答える。そろわなかった音の名前を、断りの理由にしない。何も書かない。
#[test]
fn a_job_cancelled_while_it_gathers_its_sounds_says_cancelled() {
    let is_cancelled = |error: &Error| {
        let Error::Job(why) = error else {
            return false;
        };
        let asked = Stopped::Asked;
        matches!(&**why, Error::Cancelled { why } if *why == asked)
    };
    let mut desk = desk("streamed-cancel", small());
    let (works, work) = channel();
    let (exports, export) = channel();
    desk.app = desk.app.with_worker(works).with_exporter(exports);
    let before = desk.app.view();
    let stored = desk.workspace.wavs("songs/one.aoto.assets");

    desk.run(&bounce());
    desk.run(&Request::JobCancel { job: None });
    let finished = work.try_recv().expect("the bounce").run();
    let error = desk.app.execute(finished).map(drop).expect_err("cancelled");
    assert!(is_cancelled(&error), "{error:?}");
    assert_eq!(desk.app.view().project, before.project);
    assert_eq!(desk.workspace.wavs("songs/one.aoto.assets"), stored);

    let out = desk.workspace.at("out.wav");
    std::fs::write(&out, "before").expect("write");
    desk.run(&order(out.clone(), scene(), false, None));
    let job = desk.app.export().expect("running").id;
    desk.run(&Request::JobCancel { job: Some(job) });
    let finished = export.try_recv().expect("the export").run();
    let error = desk.app.execute(finished).map(drop).expect_err("cancelled");
    assert!(is_cancelled(&error), "{error:?}");
    assert_eq!(std::fs::read(&out).expect("read"), b"before");
}

/// 長い音の絵は、まるごと置けたときと同じ。拡大した絵は、それより狭くはならない (粗いぶん、外へ広がるだけ)。
#[test]
fn the_wave_of_a_long_sound_is_drawn() {
    let [whole, long] = [SAMPLE_BUDGET_BYTES, small()].map(|budget| {
        let mut desk = desk("streamed-wave", budget);
        let mut draw = |part| {
            let asset = 4.into();
            let view = desk.run(&Request::SampleOutline { asset, part });
            view.sample_outline.expect("an outline")
        };
        let part = aoto_ipc::OutlinePart {
            start: 100_000,
            end: 110_000,
            points: 20,
        };
        (draw(None), draw(Some(part)))
    });
    assert_eq!(whole.0, long.0);
    for (own, rough) in whole.1.points.iter().zip(&long.1.points) {
        assert!(
            rough[0] <= own[0] && own[1] <= rough[1],
            "{own:?} {rough:?}"
        );
    }
}

/// 少しずつ読む音は、パッドにできない: 打音でも、拍でも、わけを言って断り、何も変えない。まるごと置ければ、切れる。
#[test]
fn a_long_sound_is_not_sliced_into_pads_that_cannot_play() {
    for (budget, streamed) in [(SAMPLE_BUDGET_BYTES, false), (small(), true)] {
        let mut desk = desk("streamed-slice", budget);
        let tracks = desk.run(&Request::Show).project.tracks.len();
        for dry_run in [true, false] {
            let request = Request::ClipSlice {
                order: aoto_ipc::SliceOrder {
                    track: 1.into(),
                    scene: 1.into(),
                    by: aoto_ipc::SliceBy::Grid { beats: 1.0 },
                    dry_run,
                },
                expected: aoto_ipc::Expected::default(),
            };
            let answer = desk.app.execute(&request);
            assert_eq!(answer.is_err(), streamed, "{dry_run}");
            if let Err(error) = answer {
                let why = aoto_app::refusal(&error).app.map(|why| *why);
                assert_eq!(why, Some(aoto_ipc::AppReason::StreamedSound));
                assert_eq!(desk.run(&Request::Show).project.tracks.len(), tracks);
            }
        }
    }
}
