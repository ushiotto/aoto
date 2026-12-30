//! 音が 100,000 個あるときの、索引の大きさと、開く・探すのに使うメモリ。調べるときに読むバイト数と使うメモリは、
//! ほんもののファイルで見る。
//!
//! 時間は、検査せずに書き出す (`cargo test --release -p aoto-file --test sounds_size -- --nocapture`)。ほんもののファイルの数は、
//! 環境変数 `AOTO_SOUND_FILES` で変えられる。確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルの
//! テストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::time::Instant;

use aoto_file::assets::{self, AssetFolder, Held, Task};
use aoto_file::sounds::{IndexState, Query, SoundHome};
use aoto_file::{Disk, Progress, LOCK_WAIT};
use cap::Cap;
use sha2::{Digest as _, Sha256};

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

const ENTRIES: usize = 100_000;
const MIB: usize = 1024 * 1024;

/// ありそうな長さの場所。名前の順に並ぶ。
fn place(number: usize) -> String {
    let word = ["Kick", "Snare", "Hat", "Pad"][number % 4];
    format!(
        "Vendor {:02}/Pack of drums and synths {:03}/One shots/A{number:06} {word} 124 bpm Cmin.wav",
        number % 40,
        number % 900,
    )
}

/// aoto が書くのと同じ形の索引を、1 行ずつ書く。返すのは、その長さ。
fn write_index(path: &Path, folder: &Path) -> usize {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).expect("index"));
    let mut hasher = Sha256::new();
    let mut length = 0;
    let mut put = |line: &str| {
        hasher.update(line);
        length += line.len();
        file.write_all(line.as_bytes()).expect("write");
    };
    put("{\"format\":\"aoto-sound-index\",\"version\":1}\n");
    for number in 0..ENTRIES {
        let time = 1_700_000_000 + number;
        put(&format!(
            "{{\"f\":0,\"p\":\"{}\",\"m\":{{\"inode\":{},\"bytes\":{},\"modified\":[{time},123456789],\
             \"changed\":[{time},987654321]}},\"s\":{{\"Ok\":{{\"c\":2,\"r\":44100,\"n\":{}}}}}}}\n",
            place(number),
            90_000_000 + number,
            200_044 + number * 4,
            50_000 + number,
        ));
    }
    put(&format!(
        "{{\"folders\":[{{\"path\":{:?},\"tally\":{{}}}}]}}\n",
        folder.to_string_lossy()
    ));
    let mut seal = String::new();
    for byte in hasher.finalize() {
        write!(seal, "{byte:02x}").expect("text");
    }
    let seal = format!("{{\"sha256\":\"{seal}\"}}\n");
    file.write_all(seal.as_bytes()).expect("write");
    file.flush().expect("write");
    length + seal.len()
}

/// `frames` フレームの、16 bit・モノラルの WAV。
fn wav(frames: u32) -> Vec<u8> {
    let size = frames * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(48_000_u32.to_le_bytes());
    wav.extend(96_000_u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(size.to_le_bytes());
    wav.resize(44 + size as usize, 1);
    wav
}

#[test]
fn a_hundred_thousand_sounds_stay_small_in_the_index_and_in_memory() {
    let dir = std::env::temp_dir().join(format!("aoto-sounds-size-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).expect("dir");
    let dir = std::fs::canonicalize(&dir).expect("real");
    let folder = dir.join("Samples");
    std::fs::create_dir(&folder).expect("dir");
    let progress = Progress::default();
    let task = Task {
        files: &Disk,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let home = SoundHome::at(&dir.join("app"));
    home.add(&task, &folder).expect("add");

    // 開く。
    let size = write_index(&dir.join("app/sounds.index"), &folder);
    let before = HEAP.allocated();
    let started = Instant::now();
    let overview = home.overview().expect("overview");
    let opening = started.elapsed();
    assert_eq!(overview.index, IndexState::Ready(ENTRIES));
    let (held, peak) = (HEAP.allocated() - before, HEAP.max_allocated() - before);
    println!("index {size} bytes, opened in {opening:?}, holds {held} bytes, peak {peak} bytes");
    assert!(size < 32 * MIB, "{size}");
    assert!(held < 48 * MIB, "{held}");
    assert!(peak < 80 * MIB, "{peak}");

    // 探す。索引は、もう開いてある。
    let page = |words: &str, after: Option<String>| {
        let query = Query {
            words: words.to_owned(),
            after,
            ..Query::default()
        };
        let started = Instant::now();
        let page = home.search(&query, &progress).expect("search").0;
        println!("page of {words:?}: {:?}", started.elapsed());
        page
    };
    let all = page("", None);
    assert_eq!((all.matched, all.sounds.len()), (ENTRIES, 100));
    let next = page("", all.next);
    assert!(next.sounds[0].path.ends_with(place(100)));
    assert_eq!(page("vendor kick 124 CMIN", None).matched, ENTRIES / 4);
    assert_eq!(page("no such sound", None).matched, 0);
    // 覚えるのは、最後の探し方に合ったものの位置だけ。いくつ探しても、増えていかない。
    for words in 0..10 {
        assert_eq!(page(&" ".repeat(words), None).matched, ENTRIES);
        assert!(page(&words.to_string(), None).matched > 0);
    }
    page("", None);
    let kept = HEAP.allocated() - before - held;
    assert!(kept < MIB / 2, "{kept}");
    drop(home);

    // 調べる。
    let files = std::env::var("AOTO_SOUND_FILES").map_or(2_000, |it| it.parse().expect("a number"));
    for number in 0..files {
        let at = folder.join(place(number));
        std::fs::create_dir_all(at.parent().expect("a folder")).expect("dir");
        std::fs::write(at, wav(2_000)).expect("wav");
    }
    std::fs::remove_file(dir.join("app/sounds.index")).expect("remove");
    let home = SoundHome::at(&dir.join("app"));
    let before = HEAP.allocated();
    for expected in [files as u64, 0] {
        let progress = Progress::default();
        let task = Task {
            files: &Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let started = Instant::now();
        assert_eq!(home.scan(&task).expect("scan").0, expected);
        let (read, _) = progress.bytes();
        println!(
            "scan that opened {expected}: {:?}, read {read} bytes, peak {} bytes",
            started.elapsed(),
            HEAP.max_allocated().saturating_sub(before),
        );
        assert!(read <= expected * 128, "音 1 つに {read} バイトを読んだ");
    }
    outline_of_a_long_sound(&home, &folder);
    hits_of_a_long_sound(&dir, &folder);
    std::fs::remove_dir_all(&dir).expect("clean");
}

/// 絵を作るのに使うメモリは、音の長さによらない。時間は、2 度めと比べて書き出す。
fn outline_of_a_long_sound(home: &SoundHome, folder: &Path) {
    let mib = std::env::var("AOTO_OUTLINE_MIB").map_or(8, |it| it.parse().expect("a number"));
    let path = folder.join("Long.wav");
    std::fs::write(&path, wav(mib * 512 * 1024)).expect("wav");
    let progress = Progress::default();
    let task = Task {
        files: &Disk,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    home.scan(&task).expect("scan");
    let query = Query {
        words: "long".to_owned(),
        ..Query::default()
    };
    let page = home.search(&query, &progress).expect("search").0;
    let before = HEAP.allocated();
    let highest = HEAP.max_allocated();
    // ここまでの最大より多く使わないと、測れない。その差だけ、先に持っておく。
    let ballast = vec![0_u8; highest.saturating_sub(before)];
    let base = HEAP.allocated();
    for _ in 0..2 {
        let progress = Progress::default();
        let task = Task {
            files: &Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let started = Instant::now();
        let drawn = home.outline(&task, &path, &page.sounds[0].seen);
        assert_eq!(drawn.expect("outline").0.points.len(), 1024);
        let peak = HEAP.max_allocated().saturating_sub(base);
        println!(
            "outline of {mib} MiB: {:?}, peak {peak} bytes",
            started.elapsed()
        );
        assert!(peak < 4 * MIB, "{peak}");
    }
    drop(ballast);
}

/// 取り込みながら打音の頭を探すのに使うメモリも、音の長さによらない。時間は、探さない取り込みと比べて書き出す。
fn hits_of_a_long_sound(dir: &Path, folder: &Path) {
    let path = folder.join("Long.wav");
    let bytes = std::fs::metadata(&path).expect("the sound").len();
    let ballast = vec![0_u8; HEAP.max_allocated().saturating_sub(HEAP.allocated())];
    let base = HEAP.allocated();
    for (round, with_hits) in [false, true, false, true].into_iter().enumerate() {
        let assets = AssetFolder::of_project(&dir.join(format!("{round}.aoto"))).expect("folder");
        let progress = Progress::default();
        let task = Task {
            files: Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let held = Held::default();
        let started = Instant::now();
        if with_hits {
            let made = assets::prepare_import_with_hits(task, &assets, held, &path, None);
            let (_, hits, ready) = made.expect("import");
            assert_eq!(hits, [0]);
            ready.commit(&assets).expect("commit");
        } else {
            let (_, ready) =
                assets::prepare_import(task, &assets, held, &path, None).expect("import");
            ready.commit(&assets).expect("commit");
        }
        let peak = HEAP.max_allocated().saturating_sub(base);
        println!(
            "import of {bytes} bytes, hits {with_hits}: {:?}, peak {peak} bytes",
            started.elapsed()
        );
        assert!(peak < 4 * MIB, "{peak}");
        assert_eq!(
            progress.bytes(),
            (
                bytes * (1 + u64::from(with_hits)),
                Some(bytes * (1 + u64::from(with_hits)))
            )
        );
    }
    drop(ballast);

    // 写し終えて、頭を探しているところでやめる。かかった時間を書き出すだけ (どこでやめても残らないことは、
    // `aoto-app/tests/assets/jobs.rs` が見る)。
    let assets = AssetFolder::of_project(&dir.join("cancelled.aoto")).expect("folder");
    let progress = Progress::default();
    let task = Task {
        files: Disk,
        wait: LOCK_WAIT,
        progress: &progress,
    };
    let (ended, waited) = std::thread::scope(|threads| {
        let import = threads.spawn(|| {
            assets::prepare_import_with_hits(task, &assets, Held::default(), &path, None).err()
        });
        while progress.bytes().0 <= bytes && !import.is_finished() {
            std::thread::yield_now();
        }
        let started = Instant::now();
        progress.cancel();
        (import.join().expect("join"), started.elapsed())
    });
    println!("cancelled while looking for hits: {waited:?}, {ended:?}");
}
