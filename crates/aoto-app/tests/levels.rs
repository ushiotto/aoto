//! 書き出しの正規化とディザー ([`aoto_app::Rendering`] の `aim` と `dither`)。

#![cfg(test)]

use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_app::{Disk, Leveling, RenderError, Rendered, Rendering, Span, WavFormat};
use aoto_core::{
    Command, EnvelopeTarget, FollowDeed, FollowUnit, HostRef, LaunchQuantize, LfoRate, LfoShape,
    LineHome, MixParam, Session,
};
use aoto_engine::loudness::{Loudness, LoudnessMeter};
use aoto_file::removal::Permit;
use aoto_file::{Before, Dir, ExportError, Files, Progress, Replace};
use aoto_ipc::ExportTail;
use aoto_pcm::Samples;

/// テスト 1 つぶんの、空のフォルダ。
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-levels-{}-{own}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }

    fn entries(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.0).expect("list").flatten();
        entries
            .map(|own| own.file_name().to_string_lossy().into_owned())
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 何も鳴らない `tracks` 本。
fn silent(tracks: usize) -> Session {
    let mut session = Session::default();
    let mut run = |command| session.dispatch(&command).map(drop).expect("setup");
    run(Command::LaunchSetQuantize {
        quantize: LaunchQuantize::None,
    });
    for name in ["A", "B"] {
        run(Command::SceneAdd {
            name: name.to_owned(),
        });
    }
    for _ in 0..tracks {
        run(Command::TrackAdd {
            name: "T".to_owned(),
        });
    }
    session
}

/// 2 本のトラック。1 本めは、重みで選ぶフォローアクションと、時間で回る LFO で、鳴り方が種と時計で決まる。
fn chancy() -> Session {
    let mut session = silent(2);
    let mut run = |command: Command| {
        let done = session.dispatch(&command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    };
    for (track, scene, pitch) in [(1, 1, 36), (1, 2, 55), (2, 1, 43)] {
        let (track, clip) = (track.into(), scene.into());
        run(Command::ClipSet {
            track,
            scene: scene.into(),
            name: "C".to_owned(),
        });
        run(Command::ClipSetLength {
            track,
            scene: clip,
            beats: 0.5,
        });
        run(Command::NoteAdd {
            track,
            scene: clip,
            pitch,
            start: 0.0,
            length: 0.4,
            velocity: 100,
        });
    }
    for scene in [1, 2] {
        run(Command::ClipSetFollow {
            track: 1.into(),
            scene: scene.into(),
            count: 1,
            unit: FollowUnit::Loops,
            a: FollowDeed::Again,
            chance_a: 50,
            b: FollowDeed::Any,
            chance_b: 50,
        });
    }
    for (shape, rate) in [(LfoShape::Sine, 3.3), (LfoShape::SampleHold, 7.1)] {
        run(Command::LfoAdd {
            track: 1.into(),
            shape,
            rate: LfoRate::Hz(rate),
        });
    }
    for lfo in [1, 2] {
        run(Command::LfoSetDepth {
            track: 1.into(),
            lfo: lfo.into(),
            target: EnvelopeTarget::TrackMix {
                param: MixParam::VolumeDb,
            },
            depth: -0.2,
        });
    }
    // どちらの回も、マスターの線のとおりに鳴る。
    run(Command::EnvelopeSet {
        track: HostRef::Master,
        scene: LineHome::Song,
        target: "track_mix/volume_db".parse().expect("a target"),
        points: ["0:-20", "3:0:hold", "5:-9"]
            .map(|own| own.parse().expect("a point"))
            .to_vec(),
    });
    for track in [1, 2] {
        run(Command::ClipLaunch {
            track: track.into(),
            scene: 1.into(),
        });
    }
    session
}

fn order(out: &Path) -> Rendering<'_> {
    Rendering {
        out,
        span: Span::Launched { bars: 2.0 },
        tail: ExportTail::Silent { limit: 1.0 },
        click: true,
        sample_rate: 8_000,
        format: WavFormat::F32,
        stems: false,
        aim: Leveling::default(),
        dither: false,
    }
}

/// サンプルのピークだけをそろえる。
fn on_peak(peak: Option<f64>) -> Leveling {
    Leveling {
        peak,
        ..Leveling::default()
    }
}

fn run(session: &Session, order: Rendering<'_>) -> Result<Rendered, RenderError> {
    run_on(Disk, session, order, &Arc::default())
}

fn run_on(
    disk: impl Files,
    session: &Session,
    order: Rendering<'_>,
    progress: &Arc<Progress>,
) -> Result<Rendered, RenderError> {
    let from = (session.project(), None);
    let own = (progress, Before::at(order.out));
    order.write(disk, from, session.runtime(), &Samples::NONE, own)
}

/// WAV の音のところ。
fn sound(path: &Path) -> Vec<u8> {
    std::fs::read(path).expect("the file").split_off(44)
}

fn floats(path: &Path) -> Vec<f32> {
    let bytes = sound(path);
    let (samples, rest) = bytes.as_chunks();
    assert_eq!(rest, [0; 0]);
    samples.iter().map(|own| f32::from_le_bytes(*own)).collect()
}

/// `f32` のサンプルに丸めたもの。
#[expect(
    clippy::cast_possible_truncation,
    reason = "ファイルのサンプルは f32: 丸めたものどうしを比べる"
)]
fn rounded(sample: f64) -> f32 {
    sample as f32
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, own| peak.max(own.abs()))
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} {b}");
}

/// 種を省いても、選び方と LFO のある曲でも、2 度めに鳴る音は、測った音と 1 ビットも違わない: 正規化したファイルは、どのサンプルも、
/// 正規化しないファイルに、そのファイルのピークから決まる倍率を掛けたもの。
#[test]
fn every_sample_is_raised_by_the_one_gain_that_brings_the_peak_to_the_target() {
    let folder = Folder::new();
    let (plain, raised) = (folder.0.join("plain.wav"), folder.0.join("raised.wav"));
    let session = chancy();
    let before = run(&session, order(&plain)).expect("plain");
    assert_eq!(before.gain_db, None);
    let quiet = floats(&plain);
    for target in [0.0, -1.0, -33.3, -60.0] {
        let normalize = Some(target);
        let done = run(
            &session,
            Rendering {
                aim: on_peak(normalize),
                ..order(&raised)
            },
        );
        let done = done.expect("raised");
        let ratio = 10.0_f64.powf(target / 20.0) / f64::from(peak(&quiet));
        let expected: Vec<u32> = quiet
            .iter()
            .map(|own| rounded(f64::from(*own) * ratio).to_bits())
            .collect();
        let written = floats(&raised);
        assert!(written.iter().map(|own| own.to_bits()).eq(expected));
        assert_eq!(peak(&written), rounded(10.0_f64.powf(target / 20.0)));
        // レポートの大きさは、掛けたあとのもの。
        close(done.mix.stats.peak_db.expect("a peak"), target);
        close(done.gain_db.expect("a gain"), 20.0 * ratio.log10());
        let rms = before.mix.stats.rms_db.expect("sound") + 20.0 * ratio.log10();
        close(done.mix.stats.rms_db.expect("sound"), rms);
        assert_eq!(done.mix.stats.samples_over_0db, 0);
        assert_eq!(done.mix.stats.frames, before.mix.stats.frames);
    }
}

/// どのステムにも、ミックスから決めた同じ倍率。マスターを絞ってあると、ステムだけが 0 dB を超え、レポートに出る。
#[test]
fn stems_take_the_gain_of_the_mix() {
    let folder = Folder::new();
    let mut session = chancy();
    // 絞るのは、つまみではなく線 (`chancy` の線を替える)。
    let quiet = Command::EnvelopeSet {
        track: HostRef::Master,
        scene: LineHome::Song,
        target: "track_mix/volume_db".parse().expect("a target"),
        points: ["0:-30", "4:-36"]
            .map(|own| own.parse().expect("a point"))
            .to_vec(),
    };
    session.dispatch(&quiet).expect("the master");
    let (plain, raised) = (folder.0.join("plain"), folder.0.join("raised"));
    let stems = |out, normalize| Rendering {
        stems: true,
        aim: on_peak(normalize),
        // クリックは、マスターのあとで足す: 入れると、ミックスのピークがクリックで決まる。
        click: false,
        ..order(out)
    };
    run(&session, stems(&plain, None)).expect("plain");
    let done = run(&session, stems(&raised, Some(-3.0))).expect("raised");
    let mix = peak(&floats(&plain.join("00 Master.wav")));
    let ratio = 10.0_f64.powf(-3.0 / 20.0) / f64::from(mix);
    for name in ["00 Master.wav", "01 T.wav", "02 T.wav"] {
        let expected = floats(&plain.join(name));
        let expected = expected.iter().map(|own| rounded(f64::from(*own) * ratio));
        assert!(
            floats(&raised.join(name)).into_iter().eq(expected),
            "{name}"
        );
    }
    assert_eq!(done.mix.stats.samples_over_0db, 0);
    assert!(done.stems.iter().any(|own| own.stats.samples_over_0db > 0));
}

/// どの組み合わせでも、頼んだどれも超えない、いちばん大きいゲイン。LUFS に届かなければ、足りないぶんを言う。
#[test]
fn the_lowest_gain_wins_and_what_is_missing_is_told() {
    let folder = Folder::new();
    let session = chancy();
    let make = |name: &str, aim, stems| {
        let out = folder.0.join(name);
        let order = Rendering {
            span: Span::Launched { bars: 6.0 },
            aim,
            stems,
            ..order(&out)
        };
        run(&session, order).expect("written")
    };
    let plain = make("plain.wav", Leveling::default(), false);
    assert_eq!((plain.gain_db, plain.short_lu), (None, None));
    let own = (
        plain.mix.stats.peak_db.expect("sound"),
        plain.mix.loudness.lufs.expect("sound"),
        plain.mix.loudness.true_peak_db.expect("sound"),
    );
    let targets = |all: [f64; 3]| all.map(Some).into_iter().chain([None]);
    let mut limited = 0;
    for peak in targets([-3.0, 0.0, -40.0]) {
        for lufs in targets([-14.0, 0.0, -45.0]) {
            for true_peak in targets([-1.0, 0.0, -42.0]) {
                let aim = Leveling {
                    peak,
                    lufs,
                    true_peak,
                };
                let done = make("aimed.wav", aim, false);
                let away = |target: Option<f64>, own: f64| target.map(|target| target - own);
                let on_lufs = away(lufs, own.1);
                let gains = [away(peak, own.0), on_lufs, away(true_peak, own.2)];
                let least = gains.into_iter().flatten().reduce(f64::min);
                let Some(least) = least else {
                    assert_eq!(done, plain);
                    continue;
                };
                close(done.gain_db.expect("a gain"), least);
                close(done.mix.stats.peak_db.expect("sound"), own.0 + least);
                // 測り直した値も、頼んだどれも超えない。LUFS は、かたまりを数える境が 0.01 LU の箱なので、そのぶん違いうる。
                let told = done.mix.loudness;
                assert!(
                    (told.lufs.expect("sound") - own.1 - least).abs() < 0.02,
                    "{aim:?}"
                );
                assert!(
                    (told.true_peak_db.expect("sound") - own.2 - least).abs() < 0.005,
                    "{aim:?}"
                );
                match (on_lufs, done.short_lu) {
                    (Some(wanted), Some(short)) => {
                        limited += 1;
                        close(short, wanted - least);
                        assert!(short > 0.0);
                    }
                    (wanted, None) => assert!(wanted.is_none_or(|own| own <= least), "{aim:?}"),
                    (None, Some(short)) => panic!("{aim:?}: {short}"),
                }
            }
        }
    }
    assert!(limited > 5);
    // ステムにも、ミックスから決めた同じゲイン。
    let aim = Leveling {
        lufs: Some(-14.0),
        true_peak: Some(-1.0),
        ..Leveling::default()
    };
    let [mix, stems] = [make("mix.wav", aim, false), make("stems", aim, true)];
    assert_eq!((&mix.mix, mix.gain_db), (&stems.mix, stems.gain_db));
    let unaimed = make("unaimed", Leveling::default(), true);
    for (own, before) in stems.stems.iter().zip(&unaimed.stems) {
        let moved = own.stats.peak_db.expect("sound") - before.stats.peak_db.expect("sound");
        close(moved, stems.gain_db.expect("a gain"));
    }
}

/// LUFS だけなら、ピークは 0 dB を超えうる。抑えずに、超えたことを言う。
#[test]
fn a_loudness_alone_may_go_over_0_db_and_says_so() {
    let folder = Folder::new();
    let out = folder.0.join("loud.wav");
    let aim = Leveling {
        lufs: Some(0.0),
        ..Leveling::default()
    };
    let done = run(&chancy(), Rendering { aim, ..order(&out) }).expect("written");
    assert!(done.mix.stats.samples_over_0db > 0);
    assert!(done.mix.loudness.true_peak_db > Some(0.0));
    assert_eq!(done.short_lu, None);
    assert!(floats(&out).iter().any(|own| own.abs() > 1.0));
}

/// 大きさを測れない音 (0.4 秒より短い) は、LUFS では変えない。ピークは、短くてもそろえる。
#[test]
fn a_sound_too_short_for_its_loudness_is_not_moved_by_it() {
    let folder = Folder::new();
    let out = folder.0.join("short.wav");
    let session = chancy();
    let make = |lufs, true_peak| {
        let order = Rendering {
            span: Span::Launched { bars: 0.125 },
            tail: ExportTail::NONE,
            aim: Leveling {
                lufs,
                true_peak,
                peak: None,
            },
            ..order(&out)
        };
        run(&session, order).expect("written")
    };
    let plain = make(None, None);
    assert_eq!(plain.mix.loudness.lufs, None);
    let alone = make(Some(-14.0), None);
    assert_eq!((alone.gain_db, alone.short_lu), (Some(0.0), None));
    assert_eq!(alone.mix, plain.mix);
    let both = make(Some(-14.0), Some(-1.0));
    let peak = both.mix.loudness.true_peak_db.expect("sound");
    assert!((peak + 1.0).abs() < 0.005, "{peak}");
    assert_eq!(both.short_lu, None);
}

/// 書いた float のファイルを読んで測ったもの。
fn measured(path: &Path) -> Loudness {
    let mut meter = LoudnessMeter::new(8_000);
    meter.add(&floats(path));
    meter.finish()
}

/// レポートの LUFS・幅・True Peak は、ファイルに入った全部 (範囲の頭の無音も、余韻も、掛けたゲインも) を測ったものと同じ。ミックスもステムも。
/// 整数の形式でも、丸める前の音のもの。
#[test]
fn the_loudness_told_is_the_one_of_the_whole_file() {
    let folder = Folder::new();
    let session = chancy();
    let all = |name: &str, normalize, format| {
        let out = folder.0.join(name);
        let order = Rendering {
            span: Span::Launched { bars: 6.0 },
            stems: true,
            aim: on_peak(normalize),
            format,
            ..order(&out)
        };
        (out.clone(), run(&session, order).expect("written"))
    };
    let (_, plain) = all("plain", None, WavFormat::F32);
    for normalize in [None, Some(0.0), Some(-20.0)] {
        let name = format!("{normalize:?}");
        let (out, done) = all(&name, normalize, WavFormat::F32);
        let files = ["00 Master.wav", "01 T.wav", "02 T.wav"].map(|own| out.join(own));
        let told: Vec<_> = std::iter::once(&done.mix).chain(&done.stems).collect();
        assert_eq!(told.len(), files.len());
        for (own, file) in told.iter().zip(&files) {
            assert_eq!(own.loudness, measured(file), "{}", file.display());
            assert!(own.loudness.lufs.is_some() && own.loudness.range_lu.is_some());
            assert!(own.loudness.true_peak_db >= own.stats.peak_db);
        }
        let moved = done.mix.loudness.lufs.expect("loud") - plain.mix.loudness.lufs.expect("loud");
        assert!(
            (moved - done.gain_db.unwrap_or(0.0)).abs() < 0.02,
            "{moved}"
        );
        let (_, coarse) = all(&format!("{name} i16"), normalize, WavFormat::I16);
        assert_eq!(coarse.mix, done.mix);
    }
}

/// 無音には、ピークがない: 何も変えず、書ける。
#[test]
fn silence_stays_silence() {
    let folder = Folder::new();
    let out = folder.0.join("silence.wav");
    let order = Rendering {
        aim: on_peak(Some(0.0)),
        click: false,
        ..order(&out)
    };
    let done = run(&silent(1), order).expect("written");
    assert_eq!((done.gain_db, done.mix.stats.peak_db), (Some(0.0), None));
    assert_eq!(done.mix.loudness, Loudness::default());
    assert!(sound(&out).iter().all(|own| *own == 0));
}

/// 音を書き始めたところで、やめると言われるディスク。
struct Stopping(Arc<Progress>);

impl Files for Stopping {
    fn write(&self, file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
        if bytes.starts_with(b"RIFF") {
            self.0.cancel();
        }
        Disk.write(file, bytes)
    }
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        Disk.create(dir, name, mode)
    }
    fn sync(&self, file: &File) -> std::io::Result<()> {
        Disk.sync(file)
    }
    fn rename(&self, dir: &Dir, from: &OsStr, to: &OsStr, replace: Replace) -> std::io::Result<()> {
        Disk.rename(dir, from, to, replace)
    }
    fn sync_dir(&self, dir: &Dir) -> std::io::Result<()> {
        Disk.sync_dir(dir)
    }
    fn relocate(&self, from: &Dir, name: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
        Disk.relocate(from, name, to, new)
    }
    fn unlink(&self, dir: &Dir, name: &OsStr, permit: Permit) -> std::io::Result<()> {
        Disk.unlink(dir, name, permit)
    }
}

/// 進み具合は、測るぶんも数える。測っているあいだも、書き始めたところでも、やめれば、前のファイルのほかには何も残らない。
#[test]
fn both_passes_count_and_can_be_cancelled() {
    let folder = Folder::new();
    let out = folder.0.join("mix.wav");
    std::fs::write(&out, "the old one").expect("write");
    let session = chancy();
    let order = Rendering {
        aim: on_peak(Some(0.0)),
        ..order(&out)
    };
    // 120 BPM の 2 小節と、余韻の上限の 1 秒。測るのと書くのとで、2 度。
    let half = 5 * 8_000 * 8;
    let total = 2 * half + 44;

    let progress = Arc::new(Progress::default());
    assert!(progress.cancel());
    let done = run_on(Disk, &session, order, &progress);
    let is_cancelled = matches!(done, Err(RenderError::File(ExportError::Cancelled)));
    assert!(is_cancelled, "{done:?}");
    assert_eq!(progress.bytes(), (0, Some(total)));

    let progress = Arc::new(Progress::default());
    let disk = Stopping(Arc::clone(&progress));
    run_on(disk, &session, order, &progress).expect_err("cancelled");
    let (done, _) = progress.bytes();
    assert!((half..total).contains(&done), "{done}");
    assert_eq!(std::fs::read(&out).expect("the old one"), b"the old one");
    assert_eq!(folder.entries(), ["mix.wav"]);

    let progress = Arc::new(Progress::default());
    run_on(Disk, &session, order, &progress).expect("written");
    // 余韻が早く鳴り終わったぶんは、書かない。測るぶんは、数え終えてある。頭の長さ 2 つ (8 バイト) は、終わりに書き直す。
    let written = std::fs::metadata(&out).expect("the file").len();
    assert_eq!(progress.bytes(), (half + written + 8, Some(total)));
}

/// 同じ注文なら、いつも同じ雑音。ステムどうしは、違う雑音。聞こえないと分かっているステムは、ちょうど 0 のまま。
#[test]
fn dither_repeats_differs_between_stems_and_leaves_muted_ones_alone() {
    let folder = Folder::new();
    let mut session = silent(3);
    let mute = Command::TrackSetMute {
        track: 3.into(),
        muted: true,
    };
    session.dispatch(&mute).expect("mute");
    for format in [WavFormat::I16, WavFormat::I24] {
        let write = |name: &str, stems| {
            let out = folder.0.join(name);
            let order = Rendering {
                dither: true,
                click: false,
                format,
                stems,
                ..order(&out)
            };
            run(&session, order).expect("written");
            out
        };
        let (one, two) = (write("one", true), write("two", true));
        let read = |of: &Path, name: &str| sound(&of.join(name));
        let names = ["00 Master.wav", "01 T.wav", "02 T.wav"];
        for (at, name) in names.iter().enumerate() {
            let own = read(&one, name);
            assert!(own.iter().any(|byte| *byte != 0), "{name}");
            assert!(own == read(&two, name), "{name}");
            for other in names.iter().skip(at + 1) {
                assert!(own != read(&one, other), "{name} {other}");
            }
        }
        assert!(read(&one, "03 T.wav").iter().all(|byte| *byte == 0));
        assert!(sound(&write("mix.wav", false)) == read(&one, "00 Master.wav"));
        for own in [one, two] {
            std::fs::remove_dir_all(own).expect("the folder");
        }
    }
}

/// 鳴らす前に断る。
#[test]
fn a_wrong_peak_and_dither_without_rounding_are_refused() {
    let folder = Folder::new();
    let out = folder.0.join("mix.wav");
    for peak in [0.1, -60.1, f64::NAN, f64::NEG_INFINITY] {
        let order = Rendering {
            aim: on_peak(Some(peak)),
            ..order(&out)
        };
        let done = run(&chancy(), order);
        assert!(matches!(done, Err(RenderError::Peak)), "{peak}: {done:?}");
    }
    for wrong in [0.1, -60.1, f64::NAN] {
        let refused = |aim| run(&chancy(), Rendering { aim, ..order(&out) });
        let lufs = refused(Leveling {
            lufs: Some(wrong),
            ..Leveling::default()
        });
        assert!(matches!(lufs, Err(RenderError::Lufs)), "{wrong}: {lufs:?}");
        let between = refused(Leveling {
            true_peak: Some(wrong),
            ..Leveling::default()
        });
        assert!(
            matches!(between, Err(RenderError::TruePeak)),
            "{wrong}: {between:?}"
        );
    }
    let order = Rendering {
        dither: true,
        ..order(&out)
    };
    let done = run(&chancy(), order);
    assert!(matches!(done, Err(RenderError::FloatDither)), "{done:?}");
    assert_eq!(folder.entries(), [""; 0]);
}
