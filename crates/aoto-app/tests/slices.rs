//! スライス (`Request::ClipSlice`): 切ったものが、もとのクリップと同じ音を出すこと、1 段で戻ること、尋ねるだけなら何も変えないこと、断り方。

#![cfg(test)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Error, Load, SampleLoader, SliceError, SAMPLE_BUDGET_BYTES};
use aoto_core::{
    AssetSource, ClipContent, ClipParam, Command, Identity, LaunchMode, LaunchQuantize, Note,
    Project, Session, Track,
};
use aoto_ipc::{
    Expected, ExportClip, ExportFormat, ExportOrder, ExportReport, ExportTail, ExportWhat,
    FailureKind, ImportTarget, Request, RequestClass, SliceBy, SliceOrder, SliceReport, View,
};
use proptest::prelude::*;

/// 1 秒の音の中の打音 (1/80 秒ごとの番号)。
const HITS: [u32; 5] = [0, 20, 40, 50, 60];

struct Loads(Sender<Load>);

impl SampleLoader for Loads {
    fn load(&mut self, load: Load) -> Result<(), String> {
        self.0.send(load).map_err(|error| error.to_string())
    }
}

struct Desk {
    app: App,
    loads: Receiver<Load>,
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `seconds` 秒のブレイク (16 bit ステレオ)。打音は、減っていく低い音と雑音を代わりばんこに。
fn wav(rate: u32, seconds: u32) -> Vec<u8> {
    let frames = rate * seconds;
    let mut noise = 1_u32;
    let mut data = Vec::new();
    for frame in 0..frames {
        let mut sum = 0.0;
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        for second in 0..seconds {
            for (index, hit) in HITS.iter().enumerate() {
                let start = second * rate + hit * rate / 80;
                let Some(since) = frame.checked_sub(start) else {
                    continue;
                };
                let time = f64::from(since) / f64::from(rate);
                sum += if index % 2 == 0 {
                    0.5 * (time * 700.0).cos() * (-time * 25.0).exp()
                } else {
                    0.3 * (f64::from(noise) / f64::from(u32::MAX) - 0.5) * (-time * 30.0).exp()
                };
            }
        }
        for side in [1.0, 0.7] {
            #[expect(clippy::cast_possible_truncation, reason = "-1 から 1 の値")]
            let value = (sum * side * 30_000.0).clamp(-32_000.0, 32_000.0) as i16;
            data.extend(value.to_le_bytes());
        }
    }
    let size = u32::try_from(data.len()).expect("short");
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(2_u16.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((rate * 4).to_le_bytes());
    file.extend(4_u16.to_le_bytes());
    file.extend(16_u16.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(data);
    file
}

impl Desk {
    /// テンポ `bpm` のプロジェクトの、トラック 1・シーン 1 に、ブレイクのクリップ。音は、まだ読み込んでいない。
    fn unloaded(rate: u32, bpm: f64) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-slices-{}-{own}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("break.wav"), wav(rate, 2)).expect("wav");
        let (loads, received) = channel();
        let app = App::with_recovery(Session::default(), &dir.join("recovery"), |_| {})
            .with_loader(Loads(loads), SAMPLE_BUDGET_BYTES);
        let mut desk = Self {
            app,
            loads: received,
            dir,
        };
        desk.edit(Command::TempoSet { bpm });
        desk.edit(Command::SceneAdd {
            name: "S".to_owned(),
        });
        desk.run(&Request::AssetImport {
            path: desk.dir.join("break.wav"),
            into: Some(ImportTarget::NewAudioTrack { scene: 1.into() }),
            seen: None,
            expected: Expected::NOTHING,
        });
        desk
    }

    fn with(rate: u32, bpm: f64) -> Self {
        let mut desk = Self::unloaded(rate, bpm);
        while let Ok(load) = desk.loads.try_recv() {
            desk.app.execute(load.run()).expect("loaded");
        }
        desk
    }

    fn run(&mut self, request: &Request) -> View {
        let done = self.app.execute(request);
        done.unwrap_or_else(|error| panic!("{request:?}: {error}"))
    }

    fn edit(&mut self, command: Command) {
        self.run(&Request::dispatch(command));
    }

    fn set(&mut self, param: ClipParam, value: f32) {
        self.edit(Command::ClipSetSound {
            track: 1.into(),
            scene: 1.into(),
            param,
            value,
        });
    }

    fn length(&mut self, beats: f64) {
        self.edit(Command::ClipSetLength {
            track: 1.into(),
            scene: 1.into(),
            beats,
        });
    }

    fn slice(&mut self, by: SliceBy) -> SliceReport {
        let view = self.run(&slice(by, false));
        *view.sliced.expect("a report")
    }

    fn refused(&mut self, by: SliceBy) -> SliceError {
        let before = self.app.document().clone();
        let dry = self.app.execute(&slice(by.clone(), true)).err();
        let error = self.app.execute(&slice(by, false)).err();
        assert_eq!(self.app.document(), &before);
        assert_eq!(
            dry.map(|error| error.to_string()),
            error.as_ref().map(ToString::to_string),
            "尋ねただけでも、同じ理由で断る"
        );
        match error {
            Some(Error::Slice(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    fn project(&self) -> &Project {
        self.app.document().session().project()
    }

    /// トラック `track` の、シーン 1 のクリップだけを、`bars` 小節書き出す。
    fn render(&mut self, track: usize, rate: u32, bars: f64) -> (Vec<f32>, ExportReport) {
        let out = self.dir.join(format!("{track}.wav"));
        let view = self.run(&Request::Export {
            order: ExportOrder {
                out: out.clone(),
                what: ExportWhat::Launched {
                    scene: None,
                    clips: vec![ExportClip {
                        track: track.into(),
                        scene: 1.into(),
                    }],
                    bars,
                },
                tail: ExportTail::NONE,
                click: false,
                sample_rate: rate,
                format: ExportFormat::F32,
                seed: None,
                stems: false,
                normalize: None,
                lufs: None,
                true_peak: None,
                dither: false,
            },
        });
        let report = *view.exported.expect("exported");
        let file = std::fs::read(out).expect("read");
        let data = file
            .windows(4)
            .position(|own| own == b"data")
            .expect("data")
            + 8;
        let (samples, _) = file[data..].as_chunks::<4>();
        let samples = samples.iter().map(|own| f32::from_le_bytes(*own));
        (samples.collect(), report)
    }

    /// 切ったトラック 2 と、もとのトラック 1 の音の、違うフレームと、その差。
    fn differing(&mut self, rate: u32, bars: f64) -> (Vec<(usize, f32)>, [ExportReport; 2]) {
        let (clip, heard) = self.render(1, rate, bars);
        let (kit, sliced) = self.render(2, rate, bars);
        assert!(heard.peak_db.is_some_and(|peak| peak > -20.0), "{heard:?}");
        assert_eq!(clip.len(), kit.len());
        let pairs = clip.iter().zip(&kit).enumerate();
        let differing = pairs.filter(|(_, (clip, kit))| clip.to_bits() != kit.to_bits());
        let differing = differing.map(|(at, (clip, kit))| (at / 2, (clip - kit).abs()));
        (differing.collect(), [heard, sliced])
    }

    /// 切ったトラック 2 が、もとのトラック 1 と 1 ビットも違わない音を出す。
    fn same_sound(&mut self, rate: u32, bars: f64) -> [ExportReport; 2] {
        let (differing, reports) = self.differing(rate, bars);
        assert_eq!(differing, [], "{rate} Hz: {reports:?}");
        reports
    }

    /// 音の途中から鳴るクリップは、鳴り始めより手前の音も補間に使い、パッドは使わない。違うのは、立ち上がる途中だけ。
    fn same_but_the_first_frames(&mut self, rate: u32, bars: f64) {
        let (differing, reports) = self.differing(rate, bars);
        let near = |(at, by): &(usize, f32)| *at < 40 && *by < 0.01;
        assert!(differing.iter().all(near), "{differing:?} {reports:?}");
    }
}

fn slice(by: SliceBy, dry_run: bool) -> Request {
    Request::ClipSlice {
        order: SliceOrder {
            track: 1.into(),
            scene: 1.into(),
            by,
            dry_run,
        },
        expected: Expected::NOTHING,
    }
}

fn notes(track: &Track) -> &[Note] {
    let clip = track.clips.first().and_then(Option::as_ref).expect("clip");
    match &clip.content {
        ClipContent::Notes(notes) => notes,
        ClipContent::Audio(_) => panic!("notes"),
    }
}

fn frames(report: &SliceReport) -> Vec<u64> {
    report.cuts.iter().map(|cut| cut.frame).collect()
}

/// 本物の依頼を通した、頭から終わりまで: 取り込み、読み込み、切る、書き出す。
#[test]
fn a_sliced_break_is_the_break_bit_for_bit() {
    for file in [44_100, 48_000] {
        let mut desk = Desk::with(file, 120.0);
        let report = desk.slice(SliceBy::Hits);
        let expected: Vec<u64> = (0..2)
            .flat_map(|second| HITS.map(|hit| u64::from(second * file + hit * file / 80)))
            .collect();
        for (found, expected) in frames(&report).iter().zip(&expected) {
            assert!(
                found.abs_diff(*expected) < u64::from(file) / 500,
                "{report:?}"
            );
        }
        assert_eq!(report.cuts.len(), expected.len());
        assert!(report.doubled);
        assert_eq!(report.track, desk.project().tracks.last().map(|own| own.id));
        for out in [44_100, 48_000] {
            let [clip, kit] = desk.same_sound(out, 1.0);
            println!("file {file} out {out}\nclip {clip:?}\nkit  {kit:?}");
        }
        // 次の周からは、クリップが前の周と混ぜる、頭の 1 ms まで (2 秒で 1 周) のほか、同じ。
        let (differing, _) = desk.differing(48_000, 2.5);
        assert!(
            differing.iter().all(|(at, _)| at % 96_000 < 48),
            "{differing:?}"
        );
    }
}

#[test]
fn a_slice_is_one_undo_and_a_dry_run_changes_nothing() {
    let mut desk = Desk::with(48_000, 120.0);
    let before = desk.app.document().clone();
    let ask = slice(SliceBy::Hits, true);
    assert_eq!(ask.class(), RequestClass::Read);
    let asked = *desk.run(&ask).sliced.expect("a report");
    assert_eq!(desk.app.document(), &before);
    assert_eq!(asked.track, None);
    let was = desk.project().clone();
    let made = desk.slice(SliceBy::Hits);
    assert_eq!(made.cuts, asked.cuts);
    let done = desk.project().clone();
    assert_eq!(done.tracks.len(), 2);
    assert_eq!(done.tracks[0], was.tracks[0]);
    assert_eq!(done.assets, was.assets);
    let pads = &done.tracks[1].pads;
    assert_eq!(pads.len(), made.cuts.len());
    assert!(pads
        .iter()
        .all(|pad| pad.settings.pad_choke.to_bits() == 1.0_f32.to_bits()));
    desk.edit(Command::Undo);
    assert_eq!(desk.project(), &was);
    desk.edit(Command::Redo);
    assert_eq!(desk.project(), &done);
    desk.edit(Command::TrackSetMute {
        track: 1.into(),
        muted: true,
    });
    let quiet = desk.run(&slice(SliceBy::Hits, true)).sliced;
    assert_eq!(quiet.map(|own| own.doubled), Some(false));
}

/// 高さ・音量を変えたクリップも、途中から鳴るクリップも、短く切ったクリップも。
#[test]
fn the_settings_of_the_clip_go_with_the_slices() {
    let mut desk = Desk::with(44_100, 137.0);
    desk.set(ClipParam::GainDb, -4.5);
    desk.set(ClipParam::Transpose, 3.0);
    desk.set(ClipParam::Fine, -20.0);
    desk.edit(Command::ClipSetStart {
        track: 1.into(),
        scene: 1.into(),
        frame: 20_000,
    });
    desk.slice(SliceBy::Hits);
    desk.same_but_the_first_frames(48_000, 1.0);
    desk.edit(Command::Undo);
    desk.length(2.0);
    let report = desk.slice(SliceBy::Grid { beats: 0.5 });
    assert_eq!(report.cuts.len(), 4, "{report:?}");
    desk.same_but_the_first_frames(44_100, 0.4999);
}

/// 高さの端数は、基準の音と微調整に分ける。
#[test]
fn a_pitch_between_two_keys_is_kept() {
    for (transpose, fine) in [
        (0.4, 80.0),
        (-0.4, -80.0),
        (0.5, 80.0),
        (-48.0, -100.0),
        (48.0, 100.0),
    ] {
        let mut desk = Desk::with(48_000, 120.0);
        desk.set(ClipParam::Transpose, transpose);
        desk.set(ClipParam::Fine, fine);
        desk.slice(SliceBy::At {
            frames: vec![9_000],
        });
        let own = &desk.project().tracks[1].pads[0].sampler;
        let cents = (60.0 - own.smp_root) * 100.0 + own.smp_fine;
        assert!((cents - transpose * 100.0 - fine).abs() < 0.01, "{own:?}");
    }
}

/// 折り返すクリップは、同じパッドをもう 1 度弾くノートになる。
#[test]
fn a_loop_plays_its_pads_again() {
    let mut desk = Desk::with(48_000, 120.0);
    desk.edit(Command::ClipSetLoop {
        track: 1.into(),
        scene: 1.into(),
        start: 24_000,
        end: 72_000,
    });
    desk.edit(Command::ClipSetLoopEnabled {
        track: 1.into(),
        scene: 1.into(),
        enabled: true,
    });
    desk.length(5.0);
    let report = desk.slice(SliceBy::Grid { beats: 1.0 });
    assert_eq!(frames(&report), [0, 24_000, 48_000]);
    let track = &desk.project().tracks[1];
    let played: Vec<(u8, f64)> = notes(track)
        .iter()
        .map(|own| (own.pitch, own.start))
        .collect();
    assert_eq!(
        played,
        [(36, 0.0), (37, 1.0), (38, 2.0), (37, 3.0), (38, 4.0)]
    );
}

/// 折り返す先は、頼まなくても切れ目になる。
#[test]
fn a_loop_is_cut_where_it_turns_back() {
    let mut desk = Desk::with(48_000, 120.0);
    desk.edit(Command::ClipSetLoop {
        track: 1.into(),
        scene: 1.into(),
        start: 20_000,
        end: 60_000,
    });
    desk.edit(Command::ClipSetLoopEnabled {
        track: 1.into(),
        scene: 1.into(),
        enabled: true,
    });
    let report = desk.slice(SliceBy::At {
        frames: vec![40_000],
    });
    assert_eq!(frames(&report), [0, 20_000, 40_000]);
    let ends = desk.project().tracks[1].pads.iter();
    let ends: Vec<f32> = ends
        .map(|pad| (pad.sampler.smp_end * 96_000.0).round())
        .collect();
    assert_eq!(ends, [20_000.0, 40_000.0, 60_000.0]);
}

/// 鳴り始めのすぐあとの打音では、切らない。
#[test]
fn a_hit_right_after_the_start_makes_no_crumb() {
    let mut desk = Desk::with(48_000, 120.0);
    let all = frames(&desk.slice(SliceBy::Hits));
    desk.edit(Command::Undo);
    let start = |frame| Command::ClipSetStart {
        track: 1.into(),
        scene: 1.into(),
        frame,
    };
    desk.edit(start(all[1] - 479));
    assert_eq!(
        frames(&desk.slice(SliceBy::Hits))[..2],
        [all[1] - 479, all[2]]
    );
    desk.edit(Command::Undo);
    desk.edit(start(all[1] - 480));
    assert_eq!(
        frames(&desk.slice(SliceBy::Hits))[..2],
        [all[1] - 480, all[1]]
    );
}

#[test]
fn the_slices_are_launched_like_the_clip() {
    let mut desk = Desk::with(48_000, 120.0);
    desk.edit(Command::ClipSetLaunchMode {
        track: 1.into(),
        scene: 1.into(),
        mode: LaunchMode::Toggle,
    });
    desk.edit(Command::ClipSetLaunchQuantize {
        track: 1.into(),
        scene: 1.into(),
        quantize: Some(LaunchQuantize::None),
    });
    desk.slice(SliceBy::Hits);
    let launch = |track: usize| {
        let clip = desk.project().tracks[track].clips[0].as_ref();
        clip.expect("clip").launch
    };
    assert_eq!(launch(1), launch(0));
    assert_eq!(launch(1).mode, LaunchMode::Toggle);
}

/// 長い音では、パッドの値が指せないフレームがある。ずれた切り方はせずに、断る。
#[test]
fn a_cut_that_a_pad_cannot_name_is_refused() {
    // 1,024 拍 (クリップの長さの上限) に収まるテンポで。
    let mut desk = Desk::with(48_000, 60.0);
    let frames = 40_000_001;
    for command in [
        Command::AssetAdd {
            source: Box::new(AssetSource {
                name: "long.wav".to_owned(),
                content: Identity::from_digest(frames * 4 + 44, [7; 32]),
                channels: 2,
                sample_rate: 48_000,
                frames,
            }),
        },
        Command::ClipClear {
            track: 1.into(),
            scene: 1.into(),
        },
        Command::ClipSetAudio {
            track: 1.into(),
            scene: 1.into(),
            asset: 2.into(),
            name: None,
        },
    ] {
        desk.edit(command);
    }
    let mut refused = 0;
    for frame in 33_333_333..33_333_353 {
        let by = SliceBy::At {
            frames: vec![frame],
        };
        match desk.app.execute(&slice(by, false)) {
            Ok(_) => {
                let pads = &desk.project().tracks[1].pads;
                #[expect(clippy::cast_precision_loss, reason = "2^53 より小さい")]
                let place = f64::from(pads[1].sampler.smp_start) * frames as f64;
                #[expect(clippy::cast_precision_loss, reason = "2^53 より小さい")]
                let wanted = frame as f64;
                assert!((place - wanted).abs() < 0.5, "{place} {wanted}");
                desk.edit(Command::Undo);
            }
            Err(Error::Slice(SliceError::Inexact { frame: found })) => {
                assert_eq!(found, frame);
                refused += 1;
            }
            Err(other) => panic!("{other}"),
        }
    }
    assert!((1..20).contains(&refused), "{refused}");
}

/// ワープしたクリップは、いまのテンポの拍に並ぶ。
#[test]
fn a_warped_clip_is_cut_along_its_beats() {
    let mut desk = Desk::with(48_000, 120.0);
    desk.edit(Command::ClipSetWarpTempo {
        track: 1.into(),
        scene: 1.into(),
        bpm: 120.0,
    });
    let same = desk.slice(SliceBy::Hits);
    assert_eq!(same.cuts.len(), 10);
    desk.same_sound(48_000, 1.0);
    desk.edit(Command::Undo);
    desk.edit(Command::TempoSet { bpm: 90.0 });
    let report = desk.slice(SliceBy::Grid { beats: 1.0 });
    assert_eq!(frames(&report), [0, 24_000, 48_000, 72_000]);
    let starts: Vec<f64> = notes(&desk.project().tracks[1])
        .iter()
        .map(|own| own.start)
        .collect();
    assert_eq!(starts, [0.0, 1.0, 2.0, 3.0]);
}

/// ワープしたクリップの約束: どのテンポでも、どのスライスも、クリップが同じところを鳴らす拍で始まる。マーカーが 3 つあって、途中で傾きが
/// 変わっても。間は、空くか切れる (パッドは伸び縮みしない)。
#[test]
fn the_slices_of_a_warped_clip_stay_on_their_beats_at_any_tempo() {
    for bpm in [70.0, 120.0, 171.3] {
        let mut desk = Desk::with(44_100, bpm);
        // 端のマーカーは、フレーム 0 が拍 0、フレーム 88,200 が拍 4。
        desk.edit(Command::ClipSetWarpTempo {
            track: 1.into(),
            scene: 1.into(),
            bpm: 120.0,
        });
        desk.edit(Command::WarpMarkerAdd {
            track: 1.into(),
            scene: 1.into(),
            frame: 44_100,
            beat: Some(2.5),
        });
        desk.length(4.0);
        let report = desk.slice(SliceBy::Hits);
        assert_eq!(report.cuts.len(), 10);
        #[expect(clippy::cast_precision_loss, reason = "2 秒の音")]
        let on_beat = |frame: u64| {
            let frame = frame as f64;
            if frame <= 44_100.0 {
                frame / 44_100.0 * 2.5
            } else {
                2.5 + (frame - 44_100.0) / 44_100.0 * 1.5
            }
        };
        let played = notes(&desk.project().tracks[1]);
        assert_eq!(played.len(), 10);
        for (note, cut) in played.iter().zip(&report.cuts) {
            assert_eq!(Some(note.pitch), cut.note);
            let late = on_beat(cut.frame) - note.start;
            // 1 tick より近い。
            assert!((-1e-9..2e-7).contains(&late), "{bpm}: {cut:?} {note:?}");
        }
    }
}

/// パッドの数より多い切れ目は、切れないが、尋ねれば、すべて答える: 見て、減らせるように。
#[test]
fn too_many_slices_are_shown_but_not_made() {
    let mut desk = Desk::with(48_000, 120.0);
    let by = SliceBy::Grid { beats: 1.0 / 32.0 };
    let before = desk.app.document().clone();
    let asked = desk.run(&slice(by.clone(), true)).sliced.expect("shown");
    assert_eq!((asked.cuts.len(), asked.track), (128, None));
    let notes: Vec<_> = asked.cuts.iter().map(|cut| cut.note).collect();
    let pads: Vec<_> = (36..100).map(Some).collect();
    assert_eq!(notes[..64], pads);
    assert!(notes[64..].iter().all(Option::is_none));
    let error = desk.app.execute(&slice(by, false)).expect_err("refused");
    assert!(
        matches!(error, Error::Slice(SliceError::TooMany { found: 128 })),
        "{error}"
    );
    assert_eq!(desk.app.document(), &before);
    // 64 本まで減らせば、切れる。
    let frames: Vec<u64> = asked.cuts[64..].iter().map(|cut| cut.frame).collect();
    let made = desk.slice(SliceBy::At {
        frames: frames[..63].to_vec(),
    });
    assert_eq!(made.cuts.len(), 64);
}

/// クリップに入るノートの数より多く切るときも、言うのは切れ目の数。くり返しが短すぎるのとは、別のこと。
#[test]
fn more_cuts_than_a_clip_has_notes_are_counted_too() {
    let mut desk = Desk::with(48_000, 120.0);
    // 2 周めの途中まで。
    desk.length(6.0);
    for enabled in [false, true] {
        desk.edit(Command::ClipSetLoopEnabled {
            track: 1.into(),
            scene: 1.into(),
            enabled,
        });
        let frames = (1..5_000).map(|line| line * 4).collect();
        let many = desk.refused(SliceBy::At { frames });
        let is_counted = matches!(many, SliceError::TooMany { found: 5_000 });
        assert!(is_counted, "{enabled}: {many}");
    }
}

/// 見えている線のままで切れば、尋ねたとおりになる。線の場所で頼んでも、切り方で頼んでも、同じ曲。
#[test]
fn what_was_asked_is_what_is_cut_either_way() {
    for by in [SliceBy::Hits, SliceBy::Grid { beats: 0.5 }] {
        let mut desk = Desk::with(44_100, 120.0);
        desk.edit(Command::ClipSetLoop {
            track: 1.into(),
            scene: 1.into(),
            start: 30_000,
            end: 80_000,
        });
        let asked = desk.run(&slice(by.clone(), true)).sliced.expect("shown");
        let fixed = asked.cuts.iter().filter(|cut| cut.fixed);
        let fixed: Vec<u64> = fixed.map(|cut| cut.frame).collect();
        assert_eq!(fixed, [0]);
        let made = desk.slice(by);
        assert_eq!(made.cuts, asked.cuts);
        let cut = desk.project().clone();
        desk.run(&Request::dispatch(Command::Undo));
        let frames = asked.cuts.iter().map(|cut| cut.frame).collect();
        desk.slice(SliceBy::At { frames });
        let plain = |project: &Project| {
            let own = project.tracks.last().expect("a track").clone();
            let sounds: Vec<_> = own
                .pads
                .iter()
                .map(|pad| format!("{:?} {:?}", pad.settings, pad.sampler))
                .collect();
            {
                let own = notes(&own).iter();
                let own = own.map(|own| (own.pitch, own.start, own.length, own.velocity));
                (sounds, own.collect::<Vec<_>>())
            }
        };
        assert_eq!(plain(desk.project()), plain(&cut));
    }
}

/// 答えの `start` から `end` の手前まで、どこでも切れて、鳴る。そこから先の線は、鳴らない。外せない線は、答えに出る。
#[test]
fn a_cut_inside_the_room_is_always_heard() {
    let mut desk = Desk::with(48_000, 120.0);
    for (beats, looped, end, fixed) in [
        (4.0, false, 96_000, vec![0]),
        (1.0, false, 24_000, vec![0]),
        (0.3, false, 7_200, vec![0]),
        (4.0, true, 60_000, vec![0, 20_000]),
        (1.0, true, 24_000, vec![0]),
    ] {
        desk.length(beats);
        for command in [
            Command::ClipSetLoop {
                track: 1.into(),
                scene: 1.into(),
                start: 20_000,
                end: 60_000,
            },
            Command::ClipSetLoopEnabled {
                track: 1.into(),
                scene: 1.into(),
                enabled: looped,
            },
        ] {
            desk.edit(command);
        }
        let mut ask = |frame: u64| {
            let by = SliceBy::At {
                frames: vec![frame],
            };
            *desk.run(&slice(by, true)).sliced.expect("shown")
        };
        let shown = ask(end - 1);
        assert_eq!((shown.start, shown.end), (0, end), "{beats} {looped}");
        assert!(shown.cuts.iter().any(|cut| cut.frame == end - 1));
        let own = shown.cuts.iter().filter(|cut| cut.fixed);
        let own: Vec<u64> = own.map(|cut| cut.frame).collect();
        // ループの頭まで鳴らないクリップでは、頭の線もない。
        let heard: Vec<u64> = fixed.into_iter().collect();
        assert_eq!(
            own.iter().filter(|at| heard.contains(at)).count(),
            heard.len(),
            "{own:?}"
        );
        if end < 60_000 {
            assert!(ask(end).cuts.iter().all(|cut| cut.frame != end));
        }
    }
}

#[test]
fn what_cannot_be_sliced_is_refused_and_changes_nothing() {
    let mut desk = Desk::unloaded(48_000, 120.0);
    assert!(matches!(desk.refused(SliceBy::Hits), SliceError::NotLoaded));
    // 切るところを言えば、読み込んでいなくても切れる。
    desk.slice(SliceBy::Grid { beats: 1.0 });
    let mut desk = Desk::with(48_000, 120.0);
    let many = desk.refused(SliceBy::At {
        frames: (1..1_100).collect(),
    });
    assert!(
        matches!(many, SliceError::TooMany { found: 1_100 }),
        "{many}"
    );
    for beats in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e-9] {
        let grid = desk.refused(SliceBy::Grid { beats });
        assert!(matches!(grid, SliceError::Grid { .. }), "{grid}");
    }
    let none = desk.refused(SliceBy::At { frames: Vec::new() });
    assert!(matches!(none, SliceError::NoFrames), "{none}");
    let frames = vec![5, 96_000];
    let outside = desk.refused(SliceBy::At { frames });
    assert!(
        matches!(
            outside,
            SliceError::Outside {
                found: 96_000,
                start: 0,
                end: 96_000
            }
        ),
        "{outside}"
    );
    desk.set(ClipParam::FadeOutMs, 5.0);
    let fades = desk.refused(SliceBy::Hits);
    let ClipParam::FadeOutMs = (match fades {
        SliceError::Fades { param, .. } => param,
        other => panic!("{other}"),
    }) else {
        panic!("the fade out");
    };
    desk.set(ClipParam::FadeOutMs, 0.0);
    desk.edit(Command::ClipSetRegion {
        track: 1.into(),
        scene: 1.into(),
        start: 1_000,
        end: 3_000,
    });
    assert!(matches!(desk.refused(SliceBy::Hits), SliceError::NoHits));
    // 折り返しが短すぎるもの。
    desk.edit(Command::ClipSetLoop {
        track: 1.into(),
        scene: 1.into(),
        start: 1_000,
        end: 1_010,
    });
    desk.edit(Command::ClipSetLoopEnabled {
        track: 1.into(),
        scene: 1.into(),
        enabled: true,
    });
    let frames = vec![1_005];
    let notes = desk.refused(SliceBy::At { frames });
    assert!(matches!(notes, SliceError::TooManyNotes), "{notes}");
    desk.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    desk.edit(Command::ClipSet {
        track: 2.into(),
        scene: 1.into(),
        name: "C".to_owned(),
    });
    let on_notes = Request::ClipSlice {
        order: SliceOrder {
            track: 2.into(),
            scene: 1.into(),
            by: SliceBy::Hits,
            dry_run: false,
        },
        expected: Expected::NOTHING,
    };
    let error = desk.app.execute(&on_notes).err();
    assert!(matches!(error, Some(Error::Slice(SliceError::NoSound))));
}

/// `dir` の `name` を、取り込みながら切る依頼。
fn slice_file(desk: &Desk, name: &str, by: SliceBy) -> Request {
    Request::AssetImport {
        path: desk.dir.join(name),
        into: Some(ImportTarget::Sliced {
            scene: 1.into(),
            by,
        }),
        seen: None,
        expected: Expected::NOTHING,
    }
}

/// 足したドラムのトラックの、ID のほかのすべて。
fn kit(project: &Project) -> serde_json::Value {
    fn forget(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(own) => {
                own.remove("id");
                if let Some(sound) = own.get_mut("sample").filter(|own| !own.is_null()) {
                    *sound = "the sound".into();
                }
                own.values_mut().for_each(forget);
            }
            serde_json::Value::Array(own) => own.iter_mut().for_each(forget),
            _ => {}
        }
    }
    let own = project.tracks.last().expect("a track");
    let mut own = serde_json::to_value(own).expect("json");
    forget(&mut own);
    own
}

/// プロジェクトの隣と、復旧用のフォルダにある音声ファイルの数。
fn stored(desk: &Desk) -> usize {
    let mut todo = vec![desk.dir.join("recovery")];
    let mut found = 0;
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else {
                found += usize::from(path.extension().is_some_and(|own| own == "wav"));
            }
        }
    }
    found
}

/// 同じ中身の音がもうあれば、それを使う: 参照も、ファイルも増えない。
#[test]
fn a_sound_the_project_has_is_not_added_again() {
    let mut desk = Desk::with(48_000, 120.0);
    std::fs::copy(desk.dir.join("break.wav"), desk.dir.join("copy.wav")).expect("copy");
    desk.edit(Command::AssetAdd {
        source: Box::new(AssetSource {
            content: Identity::from_digest(1_000_000, [9; 32]),
            ..desk.project().assets[0].source.clone()
        }),
    });
    let (was, files) = (desk.project().clone(), stored(&desk));
    let request = slice_file(&desk, "copy.wav", SliceBy::Hits);
    let view = desk.run(&request);
    assert_eq!(view.project.assets, was.assets);
    assert_eq!(stored(&desk), files);
    let made = view.imported.expect("where");
    assert_eq!(made.asset, was.assets[0].id);
    let track = view.project.tracks.last().expect("a track");
    assert_eq!((made.track, made.slices), (Some(track.id), Some(10)));
    assert!(track.pads.iter().all(|pad| pad.sample == Some(made.asset)));
    assert_eq!(track.name, "copy (sliced)");
    desk.edit(Command::Undo);
    assert_eq!(desk.project(), &was);
}

/// 音を読んではじめて分かる断り。どれも、何をすればよいかを言い、参照も、音声ファイルも残さない。
#[test]
fn a_file_that_cannot_be_sliced_leaves_nothing_behind() {
    let mut desk = Desk::with(48_000, 120.0);
    let whole = wav(48_000, 1);
    let quiet = |from: usize| {
        let mut own = whole.clone();
        own[44 + from * 4..].fill(0);
        own
    };
    // 1 つめの打音だけ、無音、4 秒 (打音は 20 個) を 5 つ。
    std::fs::write(desk.dir.join("one.wav"), quiet(11_000)).expect("wav");
    std::fs::write(desk.dir.join("silence.wav"), quiet(0)).expect("wav");
    std::fs::write(desk.dir.join("long.wav"), wav(48_000, 14)).expect("wav");
    let (before, files) = (desk.app.document().clone(), stored(&desk));
    let (nothing, many) = (FailureKind::NothingToSlice, FailureKind::TooManySlices);
    for (name, by, words, kind) in [
        (
            "one.wav",
            SliceBy::Hits,
            "asset-import FILE --drums",
            nothing,
        ),
        ("silence.wav", SliceBy::Hits, "it is silent", nothing),
        ("long.wav", SliceBy::Hits, "70 slices", many),
        ("long.wav", SliceBy::Hits, "--new-track", many),
        (
            "long.wav",
            SliceBy::Grid { beats: 0.25 },
            "112 slices",
            many,
        ),
        (
            "one.wav",
            SliceBy::At {
                frames: vec![48_000],
            },
            "frame 48000",
            FailureKind::Rejected,
        ),
        (
            "one.wav",
            SliceBy::At { frames: Vec::new() },
            "--at",
            FailureKind::Rejected,
        ),
        (
            "one.wav",
            SliceBy::Grid { beats: 0.0 },
            "the grid",
            FailureKind::Rejected,
        ),
    ] {
        let request = slice_file(&desk, name, by);
        let error = desk.app.execute(&request).expect_err("refused");
        assert!(matches!(error, Error::Slice(_)), "{name}: {error}");
        assert!(error.to_string().contains(words), "{name}: {error}");
        assert_eq!(aoto_app::refusal(&error).kind, kind, "{name}");
        assert_eq!(desk.app.document(), &before, "{name}");
        assert_eq!(stored(&desk), files, "{name}");
    }
    // 打音が 1 つでも、切るところを言えば切れる。
    let at = SliceBy::At {
        frames: vec![5_000],
    };
    let request = slice_file(&desk, "one.wav", at);
    assert_eq!(
        desk.run(&request).imported.and_then(|own| own.slices),
        Some(2)
    );
}

/// オーディオトラックを足す場所が 1 本ぶんしかなくても、切れる: オーディオトラックは作らない。
#[test]
fn the_last_free_track_is_enough() {
    let mut desk = Desk::with(48_000, 120.0);
    while desk.project().tracks.len() + 1 < aoto_core::MAX_TRACKS {
        desk.edit(Command::AudioTrackAdd {
            name: "T".to_owned(),
        });
    }
    let request = slice_file(&desk, "break.wav", SliceBy::Hits);
    let view = desk.run(&request);
    assert_eq!(view.project.tracks.len(), aoto_core::MAX_TRACKS);
}

proptest! {
    #![proptest_config(aoto_cases::usual(32))]

    /// 取り込みながら切ったものは、オーディオトラックに置いてから切ったものと、同じ。1 段で戻り、やり直せる。
    #[test]
    fn a_file_is_sliced_just_as_its_clip(
        file in prop::sample::select(vec![32_000_u32, 44_100, 48_000]),
        bpm in 40.0..260.0_f64,
        by in prop_oneof![
            Just(SliceBy::Hits),
            (0.125..3.0_f64).prop_map(|beats| SliceBy::Grid { beats }),
            prop::collection::vec(0_u64..64_000, 1..70).prop_map(|frames| SliceBy::At { frames }),
        ],
    ) {
        let mut desk = Desk::with(file, bpm);
        let by_hand = desk.app.execute(&slice(by.clone(), false));
        let by_hand = by_hand.map(|view| kit(&view.project)).map_err(|error| match error {
            Error::Slice(why) => why,
            other => panic!("{other}"),
        });
        if by_hand.is_ok() {
            desk.edit(Command::Undo);
        }
        desk.edit(Command::TrackRemove { track: 1.into() });
        desk.edit(Command::AssetRemove { asset: 1.into() });
        let was = desk.project().clone();
        let request = slice_file(&desk, "break.wav", by);
        match (desk.app.execute(&request), by_hand) {
            (Ok(view), Ok(by_hand)) => {
                prop_assert_eq!(kit(&view.project), by_hand);
                let done = desk.project().clone();
                desk.edit(Command::Undo);
                prop_assert_eq!(desk.project(), &was);
                desk.edit(Command::Redo);
                prop_assert_eq!(desk.project(), &done);
            }
            (Err(Error::Slice(SliceError::TooManyInFile { found })), Err(SliceError::TooMany { found: by_hand })) => {
                prop_assert_eq!(found, by_hand);
                prop_assert_eq!(desk.project(), &was);
            }
            (made, by_hand) => prop_assert!(false, "{:?} {:?}", made.map(|_| ()), by_hand),
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(48))]

    /// でたらめな切れ目・テンポ・レート・鳴り始めで、もとの音に戻る。
    #[test]
    fn any_cuts_give_the_clip_back(
        file in prop::sample::select(vec![32_000_u32, 44_100, 48_000]),
        out in prop::sample::select(vec![44_100_u32, 48_000, 96_000]),
        bpm in 60.0..200.0_f64,
        start in prop_oneof![Just(0_u64), 1_u64..30_000],
        cuts in prop::collection::btree_set(0_u64..500, 1..30),
        // クリップを、音より短くするか。
        length in prop::option::of(1.0..2.0_f64),
    ) {
        let mut desk = Desk::with(file, bpm);
        desk.edit(Command::ClipSetStart { track: 1.into(), scene: 1.into(), frame: start });
        if let Some(beats) = length {
            desk.length(beats);
        }
        // 1 ms のフェードより長いスライスだけ。
        let cuts = cuts.into_iter().map(|cut| start + 100 + cut * 61);
        desk.slice(SliceBy::At { frames: cuts.collect() });
        let clip = desk.project().tracks[0].clips[0].as_ref().expect("clip");
        // 次の周の頭のフレームが入らないように、わずかに短く。
        let bars = clip.length_beats / 4.0 - 1e-4;
        if start == 0 {
            desk.same_sound(out, bars);
        } else {
            desk.same_but_the_first_frames(out, bars);
        }
    }
}
