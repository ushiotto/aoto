//! 音の読み込み ([`AssetFolder::load`]): 参照が言うとおりの音だけを返し、そうでなければ理由を言う。

#![cfg(test)]

use std::cell::RefCell;
use std::fs::File;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use aoto_audiofile::{Format, WavWriter};
use aoto_core::{asset_file_name, AssetSource};
use aoto_file::{AssetFolder, Disk, Files, Identify, Identity, Progress, Unloaded};
use aoto_pcm::{Beat, NoBeat, Pcm, Piece, Survey, PAD_FRAMES, PIECE_FRAMES};
use aoto_props::{Op, Over};

struct Folder {
    root: aoto_cases::Folder,
}

impl Folder {
    fn new(name: &str) -> Self {
        let root = aoto_cases::Folder::new(&format!("load-{name}"));
        std::fs::create_dir_all(root.join("song.aoto.assets")).expect("dir");
        Self { root }
    }

    fn at(&self, source: &AssetSource) -> PathBuf {
        let folder = self.root.join("song.aoto.assets");
        folder.join(asset_file_name(&source.content))
    }

    /// `samples` (チャンネル交互) の WAV を、アセットとして置く。
    fn put(&self, samples: &[f32], channels: u16, rate: u32, format: Format) -> AssetSource {
        let mut writer = WavWriter::new(std::io::Cursor::new(Vec::new()), channels, rate, format)
            .expect("format");
        writer.write(samples).expect("write");
        let bytes = writer.finish().expect("finish").into_inner();
        let source = AssetSource {
            name: "a.wav".to_owned(),
            content: Identity::of(&bytes),
            channels,
            sample_rate: rate,
            frames: (samples.len() / usize::from(channels)) as u64,
        };
        std::fs::write(self.at(&source), bytes).expect("put");
        source
    }

    fn load_with(&self, files: &impl Files, source: &AssetSource) -> Result<Pcm, Unloaded> {
        let folder = AssetFolder::of_project(&Disk, &self.root.join("song.aoto")).expect("folder");
        folder.load(files, source, &Progress::default())
    }

    /// まるごと読む。音を持たずに聞いた答え ([`AssetFolder::survey`]) も、断る理由まで同じ。
    fn load(&self, source: &AssetSource) -> Result<Pcm, Unloaded> {
        let loaded = self.load_with(&Disk, source);
        let whole = loaded.as_ref().map(|pcm| {
            let hits = pcm.onsets().to_vec();
            (pcm.frames(), pcm.broken_samples(), hits)
        });
        let survey = self.survey_with(&Disk, source);
        let survey = survey.as_ref().map(|own| {
            let hits = own.onsets().to_vec();
            (own.frames(), own.broken_samples(), hits)
        });
        assert_eq!(survey, whole);
        loaded
    }

    fn survey_with(&self, files: &impl Files, source: &AssetSource) -> Result<Survey, Unloaded> {
        let folder = AssetFolder::of_project(&Disk, &self.root.join("song.aoto")).expect("folder");
        folder.survey(files, source, &Progress::default())
    }

    fn piece_with(
        &self,
        files: &impl Files,
        source: &AssetSource,
        piece: (&Survey, usize),
    ) -> Result<Piece, Unloaded> {
        let folder = AssetFolder::of_project(&Disk, &self.root.join("song.aoto")).expect("folder");
        folder.piece(files, source, piece, &Progress::default())
    }
}

/// どれも、16 bit でもちょうど表せる値。
const SAMPLES: [f32; 6] = [0.0, 0.5, -0.5, 0.25, -1.0, 0.125];

#[test]
fn every_format_loads_as_the_same_sound() {
    let folder = Folder::new("formats");
    for format in [Format::F32, Format::I24, Format::I16] {
        for (channels, rate) in [(1, 44_100), (2, 48_000), (1, 96_000)] {
            let source = folder.put(&SAMPLES, channels, rate, format);
            let pcm = folder.load(&source).expect("load");
            assert_eq!(pcm.frames() as u64, source.frames);
            assert_eq!(pcm.rate().hz(), rate);
            assert_eq!(pcm.is_stereo(), channels == 2);
            assert_eq!(pcm.broken_samples(), 0);
            let read: Vec<f32> = (0..pcm.frames())
                .flat_map(|n| pcm.frame(n).into_iter().take(usize::from(channels)))
                .collect();
            assert_eq!(read, SAMPLES);
        }
    }
    // 1 フレームの音も、読む単位をまたぐ長さの音も。
    for frames in [1_usize, 8_191, 8_192, 40_001] {
        let long: Vec<f32> = (0..frames).map(|n| (n % 100) as f32 / 128.0).collect();
        let source = folder.put(&long, 1, 48_000, Format::F32);
        let pcm = folder.load(&source).expect("load");
        assert!(long
            .iter()
            .enumerate()
            .all(|(n, x)| pcm.frame(n) == [*x; 2]));
        assert_eq!(pcm.frames(), frames);
    }
}

#[test]
fn values_that_are_not_numbers_load_as_silence_and_are_counted() {
    let folder = Folder::new("nan");
    let bad = [f32::NAN, 0.5, f32::INFINITY, f32::NEG_INFINITY];
    let source = folder.put(&bad, 1, 48_000, Format::F32);
    // 書き手が直していないこと (直していたら、このテストは何も見ていない)。
    let written = std::fs::read(folder.at(&source)).expect("read");
    assert!(written.windows(4).any(|x| x == f32::NAN.to_le_bytes()));
    let pcm = folder.load(&source).expect("load");
    assert_eq!(pcm.broken_samples(), 3);
    assert_eq!([0, 1, 2, 3].map(|n| pcm.frame(n)[0]), [0.0, 0.5, 0.0, 0.0]);
}

/// 期待どおりに断ったか (`Pcm` は比べられない)。
fn refused(result: Result<Pcm, Unloaded>, why: Unloaded) {
    assert_eq!(result.map(|pcm| pcm.frames()), Err(why));
}

#[test]
fn a_file_that_is_not_what_the_project_says_is_never_played() {
    let folder = Folder::new("wrong");
    let source = folder.put(&SAMPLES, 2, 48_000, Format::F32);
    let path = folder.at(&source);
    let good = std::fs::read(&path).expect("read");
    // 長さは同じで、中身が 1 ビット違う。
    let mut flipped = good.clone();
    *flipped.last_mut().expect("byte") ^= 1;
    std::fs::write(&path, &flipped).expect("write");
    refused(folder.load(&source), Unloaded::Damaged);
    // 短い、長い。
    for other in [
        &good[..good.len() - 4],
        &[good.as_slice(), &[0; 4]].concat(),
    ] {
        std::fs::write(&path, other).expect("write");
        refused(folder.load(&source), Unloaded::Damaged);
    }
    std::fs::write(&path, &good).expect("write");
    folder.load(&source).expect("the file itself is fine");
    // 中身は合っているが、参照の言う形式と違う。
    for wrong in [
        AssetSource {
            channels: 1,
            frames: 6,
            ..source.clone()
        },
        AssetSource {
            sample_rate: 44_100,
            ..source.clone()
        },
        AssetSource {
            frames: 2,
            ..source.clone()
        },
    ] {
        refused(folder.load(&wrong), Unloaded::Damaged);
    }
    // WAV ではないものの参照 (手で書いたプロジェクト)。
    let text = AssetSource {
        content: Identity::of(b"not a wav"),
        ..source.clone()
    };
    std::fs::write(folder.at(&text), b"not a wav").expect("write");
    refused(folder.load(&text), Unloaded::Damaged);
    // リンクは、たどらない。
    let real = folder.root.join("elsewhere.wav");
    std::fs::rename(&path, &real).expect("rename");
    std::os::unix::fs::symlink(&real, &path).expect("link");
    refused(folder.load(&source), Unloaded::Damaged);
    std::fs::remove_file(&path).expect("remove");
    refused(folder.load(&source), Unloaded::Missing);
    std::fs::remove_dir_all(folder.root.join("song.aoto.assets")).expect("remove");
    refused(folder.load(&source), Unloaded::Missing);
}

/// 決めた回数めの読み取りの前に、1 度だけ何かをするファイルシステム。
struct Meddling<'a>(RefCell<(usize, &'a dyn Fn() -> std::io::Result<()>)>);

aoto_props::files!(Meddling<'_>);
impl Over for Meddling<'_> {
    fn around<T>(&self, _: Op, _act: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        panic!("読み込みは、何も書かない")
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut state = self.0.borrow_mut();
        state.0 = state.0.wrapping_sub(1);
        if state.0 == 0 {
            (state.1)()?;
        }
        Disk.read(file, buffer)
    }
}

/// 指紋を取ったあとで書き換えられたファイルの音を、もとの指紋の音として返さない。どこで書き換わっても。
#[test]
fn a_file_rewritten_while_it_is_read_is_never_returned_as_the_sound_it_was() {
    let folder = Folder::new("rewritten");
    let sound = vec![0.5_f32; 60_000];
    let source = folder.put(&sound, 1, 48_000, Format::F32);
    let path = folder.at(&source);
    let good = std::fs::read(&path).expect("read");
    let mut other = good.clone();
    other[44..].fill(0);
    let mut refusals = 0;
    for at in 1..12 {
        std::fs::write(&path, &good).expect("write");
        // 時刻の刻みより近い書き換えでも、変わったと分かるように、前の時刻を昔にしておく。
        let old = SystemTime::now() - std::time::Duration::from_secs(60);
        let file = File::options().write(true).open(&path).expect("open");
        file.set_modified(old).expect("time");
        // 長さも、更新時刻も、元どおりに見える書き換え。
        let rewrite = || {
            std::fs::write(&path, &other)?;
            File::options().write(true).open(&path)?.set_modified(old)
        };
        let files = Meddling(RefCell::new((at, &rewrite)));
        match folder.load_with(&files, &source) {
            Ok(pcm) => assert!((0..60_000).all(|n| pcm.frame(n) == [0.5; 2]), "{at}"),
            Err(why) => {
                assert!(matches!(why, Unloaded::Damaged | Unloaded::Unreadable));
                refusals += 1;
            }
        }
    }
    assert!(refusals > 2, "{refusals}");
}

#[test]
fn a_failing_disk_is_not_called_damage_and_a_cancel_is_not_a_failure() {
    let folder = Folder::new("failing");
    let source = folder.put(&vec![0.5; 60_000], 1, 48_000, Format::F32);
    let fail = || Err(std::io::Error::other("the disk failed"));
    for at in [1, 2, 4] {
        let files = Meddling(RefCell::new((at, &fail)));
        refused(folder.load_with(&files, &source), Unloaded::Unreadable);
    }
    let progress = Progress::default();
    progress.cancel();
    let of = AssetFolder::of_project(&Disk, &folder.root.join("song.aoto")).expect("folder");
    refused(of.load(&Disk, &source, &progress), Unloaded::Cancelled);
    // 進み具合は、終わりに合計へ届く。
    let progress = Progress::default();
    of.load(&Disk, &source, &progress).expect("load");
    let (done, total) = progress.bytes();
    assert_eq!(Some(done), total);
    assert_eq!(done, source.content.bytes());
}

/// 塊 2 つと半端の長さの、場所ごとに違う音。
fn long(channels: u16) -> Vec<f32> {
    let frames = 2 * PIECE_FRAMES + 100;
    (0..frames * usize::from(channels))
        .map(|n| ((n * 7_919) % 4_001) as f32 / 4_096.0 - 0.5)
        .collect()
}

#[test]
fn every_piece_read_from_the_file_is_that_part_of_the_whole_sound() {
    let folder = Folder::new("pieces");
    for (format, channels) in [(Format::F32, 2), (Format::I24, 2), (Format::I16, 1)] {
        let source = folder.put(&long(channels), channels, 44_100, format);
        let pcm = folder.load(&source).expect("load");
        let survey = folder.survey_with(&Disk, &source).expect("survey");
        assert_eq!(survey.outline(), pcm.outline());
        assert_eq!(survey.pieces(), 3);
        let (left, right) = pcm.padded();
        // 逆の順でも、2 度めでも、同じ。
        for index in [2, 0, 1, 1] {
            let piece = folder.piece_with(&Disk, &source, (&survey, index));
            let piece = piece.expect("piece");
            let from = index * PIECE_FRAMES;
            let to = pcm.frames().min(from + PIECE_FRAMES) + 2 * PAD_FRAMES;
            assert_eq!(piece.index(), index);
            assert_eq!(
                piece.padded(),
                (&left[from..to], right.map(|own| &own[from..to]))
            );
        }
        let none = folder.piece_with(&Disk, &source, (&survey, 3));
        assert_eq!(none, Err(Unloaded::Damaged));
    }
}

/// 確かめたあとで、ファイルの中身が替わっても、鳴るのは確かめたものだけ。戻せば、また読める。
#[test]
fn a_piece_that_is_no_longer_what_was_checked_is_never_returned() {
    let folder = Folder::new("replaced");
    let source = folder.put(&long(2), 2, 48_000, Format::F32);
    let survey = folder.survey_with(&Disk, &source).expect("survey");
    let path = folder.at(&source);
    let good = std::fs::read(&path).expect("read");
    let piece = |index| folder.piece_with(&Disk, &source, (&survey, index));
    let states = || [0, 1, 2].map(|index| piece(index).map(|own| own.index()));
    let (fine, damaged) = ([Ok(0), Ok(1), Ok(2)], Err(Unloaded::Damaged));
    assert_eq!(states(), fine);
    // その場で、音の頭から `frame` フレームめの左か右を、1 ビットだけ替える。読めなくなるのは、そのフレームを読む塊だけ。
    let header = good.len() - long(2).len() * 4;
    for (frame, hurt) in [
        (0, [true, false, false]),
        (PIECE_FRAMES / 2, [true, false, false]),
        (PIECE_FRAMES - 1, [true, true, false]),
        (PIECE_FRAMES + PAD_FRAMES, [false, true, false]),
        (2 * PIECE_FRAMES + 50, [false, true, true]),
    ] {
        for side in [0, 4] {
            let mut other = good.clone();
            other[header + frame * 8 + side] ^= 1;
            std::fs::write(&path, other).expect("write");
            for (index, hurt) in hurt.into_iter().enumerate() {
                let wanted = if hurt { damaged } else { Ok(index) };
                let found = piece(index).map(|own| own.index());
                assert_eq!(found, wanted, "{frame} {side}");
            }
        }
    }
    // 長さの同じ別の音、短いもの、形式だけが違うもの、WAV でないもの。
    let mut silent = good.clone();
    silent[header..].fill(0);
    let mut faster = good.clone();
    faster[24..28].copy_from_slice(&96_000_u32.to_le_bytes());
    faster[28..32].copy_from_slice(&768_000_u32.to_le_bytes());
    for other in [
        &silent,
        &good[..good.len() - 8],
        &faster,
        &vec![7; good.len()],
    ] {
        std::fs::write(&path, other).expect("write");
        assert_eq!(states(), [damaged; 3]);
    }
    std::fs::remove_file(&path).expect("remove");
    assert_eq!(states(), [Err(Unloaded::Missing); 3]);
    std::fs::write(&path, &good).expect("write");
    assert_eq!(states(), fine);
}

/// 聞いている途中、塊を読んでいる途中のどこで書き換わっても、失敗しても、渡るのは確かめたものだけ。
#[test]
fn a_change_or_a_failure_in_the_middle_gives_no_wrong_piece() {
    let folder = Folder::new("meddled");
    let source = folder.put(&long(1), 1, 48_000, Format::F32);
    let path = folder.at(&source);
    let good = std::fs::read(&path).expect("read");
    let mut other = good.clone();
    other[44..].fill(0);
    let rewrite = || std::fs::write(&path, &other);
    let fail = || Err(std::io::Error::other("the disk failed"));
    let survey = folder.survey_with(&Disk, &source).expect("survey");
    let whole = folder.piece_with(&Disk, &source, (&survey, 1));
    let whole = whole.expect("piece");
    let mut refusals = [0; 2];
    for at in 1..8 {
        std::fs::write(&path, &good).expect("write");
        let files = Meddling(RefCell::new((at, &rewrite)));
        match folder.survey_with(&files, &source) {
            Ok(own) => assert_eq!(own, survey, "{at}"),
            Err(why) => {
                assert_eq!(why, Unloaded::Damaged, "{at}");
                refusals[0] += 1;
            }
        }
        std::fs::write(&path, &good).expect("write");
        let files = Meddling(RefCell::new((at, &rewrite)));
        match folder.piece_with(&files, &source, (&survey, 1)) {
            Ok(own) => assert_eq!(own, whole, "{at}"),
            Err(why) => {
                assert_eq!(why, Unloaded::Damaged, "{at}");
                refusals[1] += 1;
            }
        }
    }
    assert!(refusals.iter().all(|count| *count > 1), "{refusals:?}");
    std::fs::write(&path, &good).expect("write");
    for at in [1, 2, 3] {
        let files = Meddling(RefCell::new((at, &fail)));
        let failed = folder.piece_with(&files, &source, (&survey, 1));
        assert_eq!(failed, Err(Unloaded::Unreadable), "{at}");
    }
    let cancelled = Progress::default();
    cancelled.cancel();
    let of = AssetFolder::of_project(&Disk, &folder.root.join("song.aoto")).expect("folder");
    let survey = of.survey(&Disk, &source, &cancelled);
    assert_eq!(survey, Err(Unloaded::Cancelled));
    let progress = Progress::default();
    of.survey(&Disk, &source, &progress).expect("survey");
    assert_eq!(
        progress.bytes(),
        (source.content.bytes(), Some(source.content.bytes()))
    );
}

/// 120 BPM の打音と、左右で違う小さな雑音。塊 10 個ぶんほど。
fn beats(channels: u16) -> Vec<f32> {
    let mut state = 7_u32;
    let frames = 0..10 * PIECE_FRAMES + 1_234;
    let samples = frames.flat_map(|frame| (0..channels).map(move |_| frame));
    samples
        .map(|frame| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f32::from((state >> 16) as u16) / 65_536.0 - 0.5;
            if frame % 24_000 < 2_000 {
                noise * 1.5
            } else {
                noise * 0.001
            }
        })
        .collect()
}

type Heard = Result<Result<Beat, NoBeat>, Unloaded>;

fn beat(
    folder: &Folder,
    files: &impl Files,
    (source, survey, part): (&AssetSource, &Survey, &Range<usize>),
    progress: &Arc<Progress>,
) -> Heard {
    let of = AssetFolder::of_project(&Disk, &folder.root.join("song.aoto")).expect("folder");
    of.beat(files, source, (survey, part), progress)
}

/// 塊ごとに読んで聞いた拍は、まるごと置いた音のものと同じ。どこからどこまででも。進み具合は、聞くぶんの終わりに届く。
#[test]
fn the_beat_heard_piece_by_piece_is_the_beat_of_the_whole() {
    for channels in [1, 2] {
        let folder = Folder::new(&format!("beat-{channels}"));
        let source = folder.put(&beats(channels), channels, 48_000, Format::F32);
        let whole = folder.load(&source).expect("whole");
        let survey = folder.survey_with(&Disk, &source).expect("survey");
        let frames = whole.frames();
        let parts = [
            0..frames,
            0..frames + 999,
            PIECE_FRAMES..9 * PIECE_FRAMES,
            PIECE_FRAMES - 1..8 * PIECE_FRAMES + 1,
            12_345..frames - 54_321,
            100..200,
            5..5,
        ];
        let mut found = 0;
        for part in parts {
            let progress = Arc::new(Progress::default());
            let own = beat(&folder, &Disk, (&source, &survey, &part), &progress);
            let expected = whole.beat(&part);
            found += usize::from(expected.is_ok());
            assert_eq!(own, Ok(expected), "{part:?}");
            let (done, total) = progress.bytes();
            assert_eq!(done, total.unwrap_or(0), "{part:?}");
            assert!(done <= source.content.bytes());
        }
        assert!(found >= 4, "拍の見つかる範囲が {found} しかない");
    }
}

/// 途中で中身が変わっても、読めなくなっても、やめると言われても、答えない。やめたあとは、次の塊を読まない。
#[test]
fn a_beat_is_not_told_of_a_sound_that_goes_wrong_half_way() {
    let folder = Folder::new("beat-harm");
    let source = folder.put(&beats(1), 1, 48_000, Format::F32);
    let survey = folder.survey_with(&Disk, &source).expect("survey");
    let path = folder.at(&source);
    let good = std::fs::read(&path).expect("read");
    let part = 0..survey.frames();
    let progress = Arc::new(Progress::default());
    let rewrite = || {
        let mut other = good.clone();
        other[44..].fill(0);
        std::fs::write(&path, other)
    };
    let remove = || std::fs::remove_file(&path);
    let fail = || Err(std::io::Error::other("the disk failed"));
    let cancel = || {
        assert!(progress.cancel());
        Ok(())
    };
    let harms: [(&dyn Fn() -> std::io::Result<()>, Unloaded); 4] = [
        (&rewrite, Unloaded::Damaged),
        (&remove, Unloaded::Missing),
        (&fail, Unloaded::Unreadable),
        (&cancel, Unloaded::Cancelled),
    ];
    for (harm, expected) in harms {
        std::fs::write(&path, &good).expect("write");
        let files = Meddling(RefCell::new((12, harm)));
        let heard = beat(&folder, &files, (&source, &survey, &part), &progress);
        assert_eq!(heard, Err(expected));
    }
    let (done, total) = progress.bytes();
    assert!(done < total.expect("a total") * 4, "途中で止まっていない");
}
