//! 作った音をアセットにする準備 (`aoto_file::assets::prepare_made`) が、どこで失敗しても・止まっても、半端なものを残さないこと。

use std::sync::atomic::{AtomicBool, Ordering};

use aoto_core::AssetSource;
use aoto_file::assets::{prepare_made, AssetError, AssetFolder, Held, Task};
use aoto_file::{Disk, FileError, Files, Identify as _, Identity, Progress, LOCK_WAIT};

use super::faults::{Fault, Faulty, Folder};

const RATE: u32 = 44_100;

/// 0 dB を超えるものも入った、`frames` フレーム。
fn sound(frames: u16) -> Vec<f32> {
    (0..frames)
        .flat_map(|at| [f32::from(at) * 0.75, -f32::from(at)])
        .collect()
}

/// `parts` を順に書き、確定する。`most` は、始める前に言う長さの上限。
fn make(
    files: impl Files,
    folder: &Folder,
    parts: &[&[f32]],
    most: u64,
    progress: &Progress,
) -> Result<AssetSource, FileError> {
    let assets = AssetFolder::of_project(&Disk, &folder.song())?;
    let task = Task {
        files,
        wait: LOCK_WAIT,
        progress,
    };
    let what = ("Bass.wav", RATE, most);
    let (source, ready) = prepare_made(task, &assets, Held::default(), what, |making| {
        parts.iter().try_for_each(|part| making.write(part))
    })?;
    ready.commit(&assets)?;
    Ok(source)
}

/// フォルダの、中身の名前のついたファイル。
fn assets(folder: &Folder) -> Vec<Vec<u8>> {
    let dir = folder.dir.join("song.aoto.assets");
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let wavs = entries.filter(|own| own.file_name().to_string_lossy().ends_with(".wav"));
    wavs.map(|own| std::fs::read(own.path()).expect("read"))
        .collect()
}

/// 書きかけと、書き留め。
fn leftovers(folder: &Folder) -> Vec<String> {
    let dir = folder.dir.join("song.aoto.assets");
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let names = entries.map(|own| own.file_name().to_string_lossy().into_owned());
    names
        .filter(|name| name.contains("aoto-tmp") || name.contains("aoto-note"))
        .collect()
}

/// 渡した音が、ビットまで同じに入る。上限より早く終わってよく、進み具合は、いつも合計に着く。
#[test]
fn a_made_sound_becomes_an_asset_bit_for_bit() {
    let folder = Folder::new("made");
    let all = sound(300);
    let progress = Progress::default();
    let source = make(Disk, &folder, &[&all[..100], &all[100..]], 1_000, &progress).expect("made");
    assert_eq!(
        (source.channels, source.sample_rate, source.frames),
        (2, RATE, 300)
    );
    assert_eq!(source.name, "Bass.wav");
    assert_eq!(progress.bytes(), (16_000, Some(16_000)));
    let [file] = &assets(&folder)[..] else {
        panic!("one asset");
    };
    assert_eq!(Identity::of(file), source.content);
    let bytes: Vec<u8> = all.iter().flat_map(|x| x.to_le_bytes()).collect();
    assert!(file[file.len() - bytes.len()..] == bytes);
    // 同じ音は、同じファイル。
    let again = make(Disk, &folder, &[&all], 300, &Progress::default()).expect("again");
    assert_eq!(again, source);
    assert_eq!(assets(&folder).len(), 1);
    assert_eq!(leftovers(&folder), [""; 0]);
}

#[test]
fn a_failure_at_any_step_leaves_no_half_of_a_sound() {
    let all = sound(300);
    let run = |fault| {
        let folder = Folder::new("made-fault");
        let files = Faulty::new(fault);
        let parts = [&all[..100], &all[100..]];
        let done = make(&files, &folder, &parts, 300, &Progress::default());
        (folder, done.map(drop), files.log().len())
    };
    let (fine, done, steps) = run(Fault::None);
    done.expect("no fault");
    let [whole] = &assets(&fine)[..] else {
        panic!("one asset");
    };
    for at in 0..steps {
        for fault in [
            Fault::Fail { at, after: false },
            Fault::Fail { at, after: true },
            Fault::Full { at },
            Fault::Crash { at, after: false },
            Fault::Crash { at, after: true },
        ] {
            let (folder, done, _) = run(fault);
            // 中身の名前にあるのは、いつも全部。できたと言ったなら、ある。
            let there = assets(&folder);
            assert!(there.iter().all(|own| own == whole), "{fault:?}");
            assert!(done.is_err() || there.len() == 1, "{fault:?}");
            // 次に書く人が、残りを片付けて、同じものを作れる。
            let parts = [&all[..]];
            let next = make(Disk, &folder, &parts, 300, &Progress::default());
            next.unwrap_or_else(|error| panic!("{fault:?}: {error}"));
            assert!(assets(&folder)[..] == [whole.clone()], "{fault:?}");
        }
    }
}

/// 長すぎるものは、作り始めない。やめる・作るほうの失敗は、何も残さない。
#[test]
fn a_refused_cancelled_or_broken_sound_leaves_nothing() {
    let folder = Folder::new("made-refused");
    let assets_folder = AssetFolder::of_project(&Disk, &folder.song()).expect("folder");
    let started = AtomicBool::new(false);
    let attempt = |most, cancels: bool| {
        let progress = Progress::default();
        let task = Task {
            files: Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let what = ("Bass.wav", RATE, most);
        let made = prepare_made(task, &assets_folder, Held::default(), what, |making| {
            started.store(true, Ordering::SeqCst);
            making.write(&sound(100))?;
            if cancels {
                assert!(progress.cancel());
                return making.write(&sound(100));
            }
            Err(FileError::from(AssetError::NoFolder))
        });
        made.map(drop).expect_err("refused")
    };
    let too_long = attempt(1 << 28, false);
    assert!(
        matches!(too_long, FileError::Asset(AssetError::TooLarge { .. })),
        "{too_long:?}"
    );
    assert!(!started.load(Ordering::SeqCst));
    assert_eq!(folder.names(), [""; 0]);
    attempt(1_000, true);
    attempt(1_000, false);
    assert!(started.load(Ordering::SeqCst));
    assert_eq!(assets(&folder).len(), 0);
    assert_eq!(leftovers(&folder), [""; 0]);
}

/// 0 でない音が来るまでは、フォルダも、排他のファイルも作らない。来たら、先頭の無音も、そのまま書く。
#[test]
fn nothing_is_made_before_the_first_sound() {
    let folder = Folder::new("made-silent");
    let assets_folder = AssetFolder::of_project(&Disk, &folder.song()).expect("folder");
    let progress = Progress::default();
    let task = Task {
        files: Disk,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let dir = folder.dir.join("song.aoto.assets");
    let what = ("Bass.wav", RATE, 5_000);
    let silent = prepare_made(task, &assets_folder, Held::default(), what, |making| {
        making.write(&[0.0; 3_000])?;
        making.write(&[-0.0; 200])?;
        making.pass()?;
        assert!(!dir.exists());
        Err(FileError::from(AssetError::NoFolder))
    });
    assert!(silent.is_err());
    assert!(!dir.exists());

    let loud = sound(100);
    let progress = Progress::default();
    let source = make(
        Disk,
        &folder,
        &[&[0.0; 3_000], &loud, &[0.0; 6], &loud],
        5_000,
        &progress,
    );
    let source = source.expect("made");
    assert_eq!(source.frames, 1_500 + 100 + 3 + 100);
    let mut wanted = vec![0.0; 3_000];
    wanted.extend(&loud);
    wanted.extend([0.0; 6]);
    wanted.extend(&loud);
    let made = assets(&folder);
    let wanted: Vec<u8> = wanted.iter().flat_map(|x: &f32| x.to_le_bytes()).collect();
    assert!(made.len() == 1 && made[0].ends_with(&wanted));

    // 無音だけの音も、作ると言われれば、作る。
    let source = make(Disk, &folder, &[&[0.0; 3_000]], 5_000, &Progress::default());
    assert_eq!(source.expect("made").frames, 1_500);
    assert_eq!(assets(&folder).len(), 2);
    assert_eq!(leftovers(&folder), [""; 0]);
}
