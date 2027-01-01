//! まだ取り込んでいない音のテンポ: 読み込んだ音と同じ答えであること、2 度めは音を読まないこと、絵の控えと混ざらないこと、
//! 見たファイルのものだけを答えること。開く・変わった・控えの決まりは、絵と同じ道 (`sounds_outlines.rs`)。

use std::cell::Cell;
use std::path::PathBuf;

use aoto_file::assets::Task;
use aoto_file::sounds::Tempo;
use aoto_file::{AssetError, Disk, FileError, Files, Progress, SoundError, LOCK_WAIT};
use aoto_pcm::NoBeat;

use crate::assets::wav;
use crate::sounds::{put, with, Midway};
use crate::sounds_outlines::Listed;
use crate::sounds_safety::{everything, midway};

const RATE: u32 = 48_000;

/// 150 BPM で 8 小節の、短い打音。はじめの拍は `lead` フレームめ。4 つに 1 つが強い。
fn clicks(lead: u32) -> Vec<u8> {
    let beat = RATE * 60 / 150;
    let samples: Vec<i16> = (0..beat * 32)
        .map(|frame| {
            let Some(at) = frame.checked_sub(lead) else {
                return 0;
            };
            let (number, at) = (at / beat, at % beat);
            let size = if number % 4 == 0 { 30_000 } else { 15_000 };
            if at < 480 && at / 24 % 2 == 0 {
                size
            } else {
                0
            }
        })
        .collect();
    let mut bytes = wav(0, 0)[..44].to_vec();
    let data = u32::try_from(samples.len() * 2).expect("short");
    bytes[4..8].copy_from_slice(&(36 + data).to_le_bytes());
    bytes[40..44].copy_from_slice(&data.to_le_bytes());
    bytes.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    bytes
}

fn tempo(listed: &Listed, files: impl Files) -> Result<Tempo, SoundError> {
    let seen = listed.seen();
    let found = with(files, |task| {
        listed.shelf.home.tempo(&task, &listed.path, &seen)
    });
    found.map(|(tempo, _)| tempo)
}

fn unread() -> impl Files {
    Midway(|| Err(std::io::Error::other("the sound was read")))
}

fn kept(listed: &Listed, kind: &str) -> Vec<PathBuf> {
    let all = std::fs::read_dir(listed.shelf.app()).expect("list");
    let all = all.map(|entry| entry.expect("entry").path());
    all.filter(|path| {
        let name = path.file_name().expect("name").to_string_lossy();
        name.starts_with(kind)
    })
    .collect()
}

#[test]
fn the_tempo_is_found_once_and_then_told_without_reading_the_sound() {
    let listed = Listed::of("tempo", &clicks(4_800));
    let before = everything(&listed.root);
    let found = tempo(&listed, Disk).expect("tempo");
    let beat = found.beat.expect("a beat");
    assert!((beat.bpm - 150.0).abs() < 0.5, "{beat:?}");
    let first = beat.first.expect("a place");
    assert!(first.abs_diff(4_800) < 480, "{beat:?}");
    assert_eq!((found.sample_rate, &found.not_kept), (RATE, &None));
    assert_eq!(tempo(&listed, unread()).expect("kept"), found);
    assert_eq!(everything(&listed.root), before);
    assert_eq!(kept(&listed, "tempos-").len(), 1);
}

/// 「分からない」も答え: わけごと控えて、2 度は読まない。
#[test]
fn not_knowing_is_kept_too() {
    let listed = Listed::of("tempo-none", &wav(480, 1));
    let found = tempo(&listed, Disk).expect("tempo");
    assert_eq!(found.beat, Err(NoBeat::TooShort));
    assert_eq!(tempo(&listed, unread()).expect("kept"), found);
}

/// 絵とテンポは別に控える。片方を作っても壊しても、もう片方は読み直さない。
#[test]
fn the_tempo_and_the_outline_do_not_disturb_each_other() {
    let listed = Listed::of("tempo-outline", &clicks(0));
    let outline = listed.draw(Disk).expect("outline");
    assert_eq!(kept(&listed, "tempos-"), [] as [PathBuf; 0]);
    let found = tempo(&listed, Disk).expect("tempo");
    assert_eq!(listed.draw(unread()).expect("kept"), outline);
    for place in kept(&listed, "tempos-") {
        std::fs::write(place, b"aoto-sound-tempos 1\nbroken").expect("write");
    }
    assert_eq!(listed.draw(unread()).expect("kept"), outline);
    assert!(tempo(&listed, unread()).is_err());
    assert_eq!(tempo(&listed, Disk).expect("made again"), found);
    assert_eq!(tempo(&listed, unread()).expect("kept again"), found);
}

#[test]
fn a_changed_sound_and_a_cancelled_one_get_no_tempo() {
    let listed = Listed::of("tempo-changed", &clicks(0));
    let changing = midway(|| {
        let file = std::fs::File::options().append(true).open(&listed.path);
        std::io::Write::write_all(&mut file.expect("open"), b"more").expect("write");
    });
    let error = tempo(&listed, changing).expect_err("it changed");
    let changed = matches!(
        error,
        SoundError::File(FileError::Asset(AssetError::SoundChanged { .. }))
    );
    assert!(changed, "{error}");
    put(&listed.path, &clicks(0));
    listed.shelf.scan();
    let (progress, reads) = (Progress::default(), Cell::new(0));
    let task = Task {
        files: Midway(|| {
            reads.set(reads.get() + 1);
            assert!(progress.cancel());
            Ok(())
        }),
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let stopped = listed.shelf.home.tempo(&task, &listed.path, &listed.seen());
    assert!(matches!(stopped, Err(SoundError::Cancelled)), "{stopped:?}");
    assert_eq!(reads.get(), 1, "やめると言われたあとも読んだ");
    assert_eq!(kept(&listed, "tempos-"), [] as [PathBuf; 0]);
}
