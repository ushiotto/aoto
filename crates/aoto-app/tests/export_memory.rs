//! 書き出しに使うメモリは、長さによらない。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;
use std::ffi::OsStr;
use std::fs::File;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_app::{Disk, Leveling, Rendering, Span, WavFormat};
use aoto_core::{Command, Session, MAX_TRACKS};
use aoto_file::removal::Permit;
use aoto_file::{Before, Dir, Files, Replace};
use aoto_ipc::ExportTail;
use aoto_pcm::Samples;
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

/// 書かれた音を捨てるディスク: 何十分ぶんを、テストのたびに書かない。
struct Nowhere;

impl Files for Nowhere {
    fn write(&self, _: &mut File, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn create(&self, dir: &Dir, name: &OsStr, mode: u32) -> std::io::Result<File> {
        let file = Disk.create(dir, name, mode);
        OPEN.fetch_max(open_files(), Ordering::Relaxed);
        file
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

/// 同時に開いていたファイルの、いちばん多い数 (このプロセスがほかに持つものも)。
static OPEN: AtomicUsize = AtomicUsize::new(0);

fn open_files() -> usize {
    std::fs::read_dir("/dev/fd").expect("list").count()
}

/// `tracks` 本が鳴り続けるセッション。
fn ringing(tracks: usize) -> Session {
    let mut session = Session::default();
    let mut run = |command: Command| {
        session.dispatch(&command).expect("setup");
    };
    run(Command::SceneAdd {
        name: "A".to_owned(),
    });
    for track in 1..=tracks {
        let track = track.into();
        run(Command::TrackAdd {
            name: "T".to_owned(),
        });
        run(Command::ClipSet {
            track,
            scene: 1.into(),
            name: "C".to_owned(),
        });
        run(Command::NoteAdd {
            track,
            scene: 1.into(),
            pitch: 41,
            start: 0.0,
            length: 3.0,
            velocity: 100,
        });
        run(Command::ClipLaunch {
            track,
            scene: 1.into(),
        });
    }
    session
}

/// 書き出した秒数と、このプロセスがここまでに持った量のいちばん大きい値。120 BPM の 1 小節は 2 秒。
fn render(session: &Session, bars: f64, stems: bool, normalize: Option<f64>) -> (f64, usize) {
    let out = std::env::temp_dir().join(format!("aoto-export-long-{}", std::process::id()));
    let order = Rendering {
        out: &out,
        span: Span::Launched { bars },
        tail: ExportTail::NONE,
        click: false,
        sample_rate: 8_000,
        format: WavFormat::F32,
        stems,
        aim: Leveling {
            peak: normalize,
            ..Leveling::default()
        },
        dither: false,
    };
    let from = (session.project(), None);
    let own = (&Arc::default(), Before::at(order.out));
    let done = order.write(Nowhere, from, session.runtime(), &Samples::NONE, own);
    let stats = done.expect("render").mix.stats;
    assert!(stats.rms_db.is_some_and(|db| db > -60.0), "鳴り続けている");
    let most = HEAP.max_allocated();
    if stems {
        std::fs::remove_dir_all(&out).expect("the folder");
    } else {
        std::fs::remove_file(&out).expect("the file");
    }
    (stats.seconds, most)
}

#[test]
fn a_quarter_of_an_hour_takes_no_more_memory_than_ten_seconds() {
    let one = ringing(1);
    let (short, least) = render(&one, 5.0, false, None);
    let (long, most) = render(&one, 450.0, false, None);
    assert_eq!((short, long), (10.0, 900.0));
    // 1 秒ぶんの音でも 64,000 バイト。長さにつれて少しずつ増えるものは、1 時間で 1,024 バイトになる速さでも見つかる。
    assert!(
        most <= least + 256,
        "10 秒では {least} バイト、15 分では {most} バイト"
    );

    // 正規化しても同じ。
    let (_, least) = render(&one, 5.0, false, Some(-1.0));
    let (_, most) = render(&one, 90.0, false, Some(-1.0));
    assert!(most <= least + 512, "{least} {most}");

    // 正規化したステムも同じ。いちばん多いトラックで、ファイルは 65。最適化なしでも動かすので、短く済ませる。
    let all = ringing(MAX_TRACKS);
    let before = open_files();
    let (short, least) = render(&all, 1.0, true, Some(-1.0));
    let (long, most) = render(&all, 5.0, true, Some(-1.0));
    assert_eq!((short, long), (2.0, 10.0));
    assert!(
        most <= least + 1_024,
        "2 秒のステムでは {least} バイト、10 秒では {most} バイト"
    );
    // 全部を同時に開く。macOS がアプリに許すのは、ふつう 256 まで: アプリが持つぶんを、3 分の 2 は残す。
    let open = OPEN.load(Ordering::Relaxed) - before;
    assert!(
        (MAX_TRACKS + 1..85).contains(&open),
        "{open} 個のファイルを開いた"
    );
}
