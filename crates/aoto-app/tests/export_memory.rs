//! 書き出しに使うメモリは、長さによらない。
//!
//! 確保された量は、このテストのプロセス全体のもの (`cap`)。だから、このファイルのテストは 1 つだけ。

#![cfg(test)]

use std::alloc::System;
use std::ffi::OsStr;
use std::fs::File;
use std::sync::Arc;

use aoto_app::{Disk, Rendering, Span, WavFormat};
use aoto_core::{Command, Session};
use aoto_file::removal::Permit;
use aoto_file::{Before, Dir, Files, Replace};
use aoto_ipc::ExportTail;
use aoto_pcm::Samples;
use cap::Cap;

#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

/// 書かれた音を捨てるディスク: 1 時間ぶんを、テストのたびに書かない。
struct Nowhere;

impl Files for Nowhere {
    fn write(&self, _: &mut File, _: &[u8]) -> std::io::Result<()> {
        Ok(())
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

#[test]
fn an_hour_takes_no_more_memory_than_ten_seconds() {
    let mut session = Session::default();
    for command in [
        Command::TrackAdd {
            name: "T".to_owned(),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "C".to_owned(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 41,
            start: 0.0,
            length: 3.0,
            velocity: 100,
        },
        Command::ClipLaunch {
            track: 1.into(),
            scene: 1.into(),
        },
    ] {
        session.dispatch(&command).expect("setup");
    }
    let out = std::env::temp_dir().join(format!("aoto-export-hour-{}.wav", std::process::id()));
    // 120 BPM の 1 小節は 2 秒。返すのは、書き出した秒数と、このプロセスがここまでに持った量のいちばん大きい値。
    let render = |bars: f64| {
        let order = Rendering {
            out: &out,
            span: Span::Launched { bars },
            tail: ExportTail::NONE,
            click: false,
            sample_rate: 8_000,
            format: WavFormat::F32,
        };
        let from = (session.project(), None);
        let done = order.write(
            Nowhere,
            from,
            session.runtime(),
            &Samples::NONE,
            (&Arc::default(), Before::at(order.out)),
        );
        let stats = done.expect("render").stats;
        assert!(stats.rms_db.is_some_and(|db| db > -60.0), "鳴り続けている");
        (stats.seconds, HEAP.max_allocated())
    };
    let (short, least) = render(5.0);
    let (long, most) = render(1_800.0);
    let _ = std::fs::remove_file(&out);
    assert_eq!((short, long), (10.0, 3_600.0));
    // 1 秒ぶんの音でも 64,000 バイト。
    assert!(
        most <= least + 1_024,
        "10 秒では {least} バイト、1 時間では {most} バイト"
    );
}
