//! 音の読み込み ([`AssetFolder::load`]): 参照が言うとおりの音だけを返し、そうでなければ理由を言う。

#![cfg(test)]

use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs::File;
use std::path::PathBuf;
use std::time::SystemTime;

use aoto_audiofile::{Format, WavWriter};
use aoto_core::{asset_file_name, AssetSource};
use aoto_file::removal::Permit;
use aoto_file::{AssetFolder, Dir, Disk, Files, Identify, Identity, Progress, Replace, Unloaded};
use aoto_pcm::Pcm;

struct Folder {
    root: PathBuf,
}

impl Folder {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("aoto-load-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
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
        let folder = AssetFolder::of_project(&self.root.join("song.aoto")).expect("folder");
        folder.load(files, source, &Progress::default())
    }

    fn load(&self, source: &AssetSource) -> Result<Pcm, Unloaded> {
        self.load_with(&Disk, source)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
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

impl Files for Meddling<'_> {
    fn read(&self, file: &mut File, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut state = self.0.borrow_mut();
        state.0 = state.0.wrapping_sub(1);
        if state.0 == 0 {
            (state.1)()?;
        }
        Disk.read(file, buffer)
    }
    fn create(&self, _: &Dir, _: &OsStr, _: u32) -> std::io::Result<File> {
        panic!("読み込みは、何も書かない")
    }
    fn write(&self, _: &mut File, _: &[u8]) -> std::io::Result<()> {
        panic!("読み込みは、何も書かない")
    }
    fn sync(&self, _: &File) -> std::io::Result<()> {
        panic!("読み込みは、何も書かない")
    }
    fn rename(&self, _: &Dir, _: &OsStr, _: &OsStr, _: Replace) -> std::io::Result<()> {
        panic!("読み込みは、何も書かない")
    }
    fn sync_dir(&self, _: &Dir) -> std::io::Result<()> {
        panic!("読み込みは、何も書かない")
    }
    fn relocate(&self, _: &Dir, _: &OsStr, _: &Dir, _: &OsStr) -> std::io::Result<()> {
        panic!("読み込みは、何も書かない")
    }
    fn unlink(&self, _: &Dir, _: &OsStr, _: Permit) -> std::io::Result<()> {
        panic!("読み込みは、何も書かない")
    }
    fn now(&self) -> SystemTime {
        SystemTime::now()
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
    let of = AssetFolder::of_project(&folder.root.join("song.aoto")).expect("folder");
    refused(of.load(&Disk, &source, &progress), Unloaded::Cancelled);
    // 進み具合は、終わりに合計へ届く。
    let progress = Progress::default();
    of.load(&Disk, &source, &progress).expect("load");
    let (done, total) = progress.bytes();
    assert_eq!(Some(done), total);
    assert_eq!(done, source.content.bytes());
}
